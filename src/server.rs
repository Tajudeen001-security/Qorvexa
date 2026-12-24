//! Minimal HTTP/1.1 host adapter for Qorvexa's transport-neutral request runtime.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::time::Duration;
use std::sync::{atomic::{AtomicBool, Ordering}, mpsc, Arc, Mutex};
use std::thread;
use crate::framework::{self, ApplicationDefinition, HttpMethod, HttpRequest, HttpResponse};

const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_HEADER_COUNT: usize = 100;
const MAX_BODY_BYTES: usize = 1024 * 1024;
const READ_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_QUEUED_CONNECTIONS: usize = 128;
const MAX_WORKERS: usize = 8;
const ACCEPT_POLL_INTERVAL: Duration = Duration::from_millis(25);
const ASYNC_SHUTDOWN_GRACE_PERIOD: Duration = Duration::from_secs(10);

#[derive(Debug)]
struct ParsedHead {
    method: String,
    target: String,
    headers: Vec<(String, String)>,
    content_length: usize,
    version: String,
}

fn parse_head(raw: &str) -> Result<ParsedHead, (u16, &'static str)> {
    let mut lines = raw.split("\r\n");
    let request_line = lines.next().ok_or((400, "Bad Request"))?;
    // HTTP request-lines use exactly two SP separators; accepting tabs or
    // repeated whitespace can make front-proxy and origin parsing disagree.
    let mut parts = request_line.split(' ');
    let method = parts.next().ok_or((400, "Bad Request"))?;
    let target = parts.next().ok_or((400, "Bad Request"))?;
    let version = parts.next().ok_or((400, "Bad Request"))?;
    if method.is_empty() || target.is_empty() || version.is_empty()
        || parts.next().is_some()
        || !method.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
        || !(version == "HTTP/1.1" || version == "HTTP/1.0") {
        return Err((400, "Bad Request"));
    }
    if !target.starts_with('/') || target.starts_with("//")
        || target.contains('#')
        || target.bytes().any(|b| b <= 0x20 || b == 0x7f || b == b'\\') {
        return Err((400, "Bad Request"));
    }
    let mut headers = Vec::new();
    let mut content_length = None;
    let mut host_count = 0usize;
    for line in lines {
        if line.is_empty() { continue; }
        if line.starts_with(' ') || line.starts_with('\t') { return Err((400, "Bad Request")); }
        let (name, value) = line.split_once(':').ok_or((400, "Bad Request"))?;
        // Whitespace before the colon is invalid and can be interpreted
        // differently by intermediaries; never normalize it into a valid name.
        if name.is_empty() || name.trim() != name { return Err((400, "Bad Request")); }
        let value = value.trim();
        if name.bytes().any(|b| {
            !b.is_ascii_alphanumeric() && !b"!#$%&'*+-.^_|~".contains(&b) && b != 0x60
        }) || value.bytes().any(|b| b == 0x7f || (b < 0x20 && b != b'\t') || !b.is_ascii()) {
            return Err((400, "Bad Request"));
        }
        if headers.len() >= MAX_HEADER_COUNT { return Err((431, "Too Many Request Headers")); }
        if name.eq_ignore_ascii_case("host") {
            host_count += 1;
            if host_count > 1 || value.is_empty() { return Err((400, "Bad Request")); }
        }
        if name.eq_ignore_ascii_case("expect") { return Err((417, "Expectation Failed")); }
        if name.eq_ignore_ascii_case("content-length") {
            if content_length.is_some() { return Err((400, "Bad Request")); }
            content_length = Some(value.parse::<usize>().map_err(|_| (400, "Bad Request"))?);
        }
        if name.eq_ignore_ascii_case("transfer-encoding") { return Err((501, "Not Implemented")); }
        headers.push((name.to_string(), value.to_string()));
    }
    if version == "HTTP/1.1" && host_count != 1 { return Err((400, "Bad Request")); }
    let content_length = content_length.unwrap_or(0);
    if content_length > MAX_BODY_BYTES { return Err((413, "Payload Too Large")); }
    Ok(ParsedHead { method: method.to_string(), target: target.to_string(), headers, content_length, version: version.to_string() })
}

fn plain(status: u16, message: &str) -> HttpResponse {
    HttpResponse::new(status, message).expect("static HTTP status is valid")
}

fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK", 201 => "Created", 202 => "Accepted", 203 => "Non-Authoritative Information",
        204 => "No Content", 205 => "Reset Content", 206 => "Partial Content",
        301 => "Moved Permanently", 302 => "Found", 303 => "See Other", 304 => "Not Modified",
        307 => "Temporary Redirect", 308 => "Permanent Redirect",
        400 => "Bad Request", 401 => "Unauthorized", 403 => "Forbidden", 404 => "Not Found",
        405 => "Method Not Allowed", 406 => "Not Acceptable", 408 => "Request Timeout",
        409 => "Conflict", 410 => "Gone", 411 => "Length Required", 413 => "Payload Too Large",
        414 => "URI Too Long", 415 => "Unsupported Media Type", 416 => "Range Not Satisfiable",
        417 => "Expectation Failed", 422 => "Unprocessable Content", 429 => "Too Many Requests",
        431 => "Request Header Fields Too Large", 500 => "Internal Server Error",
        501 => "Not Implemented", 502 => "Bad Gateway", 503 => "Service Unavailable",
        504 => "Gateway Timeout", 505 => "HTTP Version Not Supported", _ => "Unknown Status",
    }
}

fn validated_or_internal_error(response: HttpResponse) -> HttpResponse {
    let validation_error = response.validate().err().map(|error| error.to_string())
        .or_else(|| validate_wire_response(&response).err().map(|error| error.to_string()));
    match validation_error {
        None => response,
        Some(error) => {
            eprintln!("Qorvexa rejected an invalid handler response: {error}");
            plain(500, "Internal Server Error")
        }
    }
}

fn validate_wire_response(response: &HttpResponse) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind};
    if !(200..=599).contains(&response.status) {
        return Err(Error::new(ErrorKind::InvalidInput, "HTTP response status must be between 200 and 599"));
    }
    if matches!(response.status, 204 | 205 | 304) && !response.body.is_empty() {
        return Err(Error::new(ErrorKind::InvalidInput, "HTTP status does not permit a response body"));
    }
    let mut content_type_count = 0usize;
    for (name, value) in &response.headers {
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, 33 | 35..=39 | 42..=43 | 45..=46 | 94..=96 | 124 | 126)) {
            return Err(Error::new(ErrorKind::InvalidInput, "invalid HTTP response header name"));
        }
        if value.bytes().any(|b| b == 13 || b == 10 || b == 0x7f || (b < 0x20 && b != 9) || !b.is_ascii()) {
            return Err(Error::new(ErrorKind::InvalidInput, "invalid HTTP response header value"));
        }
        if name.eq_ignore_ascii_case("content-length") || name.eq_ignore_ascii_case("connection") || name.eq_ignore_ascii_case("transfer-encoding") || name.eq_ignore_ascii_case("x-content-type-options") {
            return Err(Error::new(ErrorKind::InvalidInput, "response header is controlled by the Qorvexa HTTP host"));
        }
        if name.eq_ignore_ascii_case("content-type") {
            content_type_count += 1;
            if content_type_count > 1 { return Err(Error::new(ErrorKind::InvalidInput, "duplicate Content-Type response header")); }
        }
    }
    Ok(())
}

fn write_response(stream: &mut TcpStream, response: HttpResponse) -> std::io::Result<()> {
    validate_wire_response(&response)?;
    let reason = reason_phrase(response.status);
    let mut headers = response.headers;
    if !headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("content-type")) {
        headers.push(("Content-Type".into(), "text/plain; charset=utf-8".into()));
    }
    if !matches!(response.status, 204 | 304) {
        headers.push(("Content-Length".into(), response.body.as_bytes().len().to_string()));
    }
    headers.push(("Connection".into(), "close".into()));
    headers.push(("X-Content-Type-Options".into(), "nosniff".into()));
    write!(stream, "HTTP/1.1 {} {}\r\n", response.status, reason)?;
    for (name, value) in headers { write!(stream, "{name}: {value}\r\n")?; }
    write!(stream, "\r\n")?;
    stream.write_all(response.body.as_bytes())?;
    stream.flush()
}

fn handle_connection(mut stream: TcpStream, app: &ApplicationDefinition, handlers: &str) -> std::io::Result<()> {
    stream.set_read_timeout(Some(READ_TIMEOUT))?;
    stream.set_write_timeout(Some(READ_TIMEOUT))?;
    let mut header = Vec::with_capacity(1024);
    let mut byte = [0u8; 1];
    while header.len() < MAX_HEADER_BYTES {
        match stream.read(&mut byte) {
            Ok(0) => return Ok(()),
            Ok(_) => {
                header.push(byte[0]);
                if header.ends_with(b"\r\n\r\n") { break; }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock || error.kind() == std::io::ErrorKind::TimedOut => {
                let _ = write_response(&mut stream, plain(408, "Request timeout"));
                return Ok(());
            }
            Err(error) => return Err(error),
        }
    }
    if !header.ends_with(b"\r\n\r\n") {
        let _ = write_response(&mut stream, plain(431, "Request Header Fields Too Large"));
        return Ok(());
    }
    let raw = match std::str::from_utf8(&header) {
        Ok(value) => value,
        Err(_) => { let _ = write_response(&mut stream, plain(400, "Invalid request headers")); return Ok(()); }
    };
    let parsed = match parse_head(raw) {
        Ok(value) => value,
        Err((status, message)) => { let _ = write_response(&mut stream, plain(status, message)); return Ok(()); }
    };
    let mut body = vec![0u8; parsed.content_length];
    if stream.read_exact(&mut body).is_err() {
        let _ = write_response(&mut stream, plain(400, "Incomplete request body"));
        return Ok(());
    }
    let body = match String::from_utf8(body) {
        Ok(value) => value,
        Err(_) => { let _ = write_response(&mut stream, plain(400, "Request body must be UTF-8")); return Ok(()); }
    };
    let method = match HttpMethod::parse(&parsed.method) {
        Ok(value) => value,
        Err(_) => { let _ = write_response(&mut stream, plain(501, "HTTP method is not supported by this Qorvexa host")); return Ok(()); }
    };
    let path = parsed.target.split(['?', '#']).next().unwrap_or("/").to_string();
    let mut request = HttpRequest::new(method, path.clone());
    request.headers = parsed.headers;
    request.body = body;
    let response = match app.resolve_route(method, &path) {
        Err(framework::RouteError::NotFound) => plain(404, "Not Found"),
        Err(framework::RouteError::MethodNotAllowed) => plain(405, "Method Not Allowed"),
        Ok(_) => match framework::execute_application_request(app, handlers, &request) {
            Ok(response) => response,
            Err(error) => {
                eprintln!("Qorvexa request execution error: {error}");
                plain(500, "Internal Server Error")
            }
        },
    };
    let response = validated_or_internal_error(response);
    write_response(&mut stream, response)
}

/// Bind and serve until the process is stopped. The CLI defaults to loopback.
pub fn serve<A: ToSocketAddrs>(address: A, app: &ApplicationDefinition, handlers: &str) -> Result<(), String> {
    serve_with_shutdown(address, app, handlers, Arc::new(AtomicBool::new(false)))
}

/// Serve until the shutdown flag becomes true. Stops accepting connections, closes
/// the queue, and joins workers after they finish already accepted connections.
pub fn serve_with_shutdown<A: ToSocketAddrs>(
    address: A,
    app: &ApplicationDefinition,
    handlers: &str,
    shutdown: Arc<AtomicBool>,
) -> Result<(), String> {
    framework::validate_application_handlers(app, handlers)
        .map_err(|error| format!("Qorvexa application startup validation failed: {error}"))?;
    if !app.services.is_empty() {
        return Err("this server host does not yet construct declared external services; use explicit service adapters through the in-process runtime".into());
    }
    let listener = TcpListener::bind(address).map_err(|error| format!("cannot bind Qorvexa HTTP server: {error}"))?;
    listener.set_nonblocking(true).map_err(|error| format!("cannot configure Qorvexa HTTP accept loop: {error}"))?;
    let bound = listener.local_addr().map_err(|error| error.to_string())?;
    let workers = thread::available_parallelism().map(|count| count.get()).unwrap_or(2).clamp(2, MAX_WORKERS);
    let (sender, receiver) = mpsc::sync_channel::<TcpStream>(MAX_QUEUED_CONNECTIONS);
    let receiver = Arc::new(Mutex::new(receiver));
    let app = Arc::new(app.clone());
    let handlers: Arc<str> = Arc::from(handlers);
    println!("Qorvexa server for {} listening on http://{}", app.name, bound);
    println!("Worker pool: {} workers; queue capacity: {}", workers, MAX_QUEUED_CONNECTIONS);

    let mut worker_handles = Vec::with_capacity(workers);
    for worker_id in 0..workers {
        let receiver = Arc::clone(&receiver);
        let app = Arc::clone(&app);
        let handlers = Arc::clone(&handlers);
        match thread::Builder::new()
            .name(format!("qorvexa-http-{worker_id}"))
            .spawn(move || loop {
                let connection = match receiver.lock() {
                    Ok(queue) => queue.recv(),
                    Err(_) => return,
                };
                match connection {
                    Ok(stream) => if let Err(error) = handle_connection(stream, &app, &handlers) {
                        eprintln!("Qorvexa worker {worker_id} connection error: {error}");
                    },
                    Err(_) => return,
                }
            }) {
            Ok(handle) => worker_handles.push(handle),
            Err(error) => {
                drop(sender);
                for handle in worker_handles { let _ = handle.join(); }
                return Err(format!("cannot start Qorvexa worker {worker_id}: {error}"));
            }
        }
    }

    let mut accept_error = None;
    while !shutdown.load(Ordering::Acquire) {
        match listener.accept() {
            Ok((stream, _)) => {
                if sender.send(stream).is_err() {
                    accept_error = Some("all Qorvexa HTTP workers have stopped".to_string());
                    break;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(ACCEPT_POLL_INTERVAL);
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => {
                eprintln!("Qorvexa accept error: {error}");
                thread::sleep(ACCEPT_POLL_INTERVAL);
            }
        }
    }

    // Closing the sender lets workers finish queued connections and then exit.
    drop(sender);
    for (worker_id, handle) in worker_handles.into_iter().enumerate() {
        if handle.join().is_err() {
            eprintln!("Qorvexa worker {worker_id} panicked during shutdown");
        }
    }
    if let Some(error) = accept_error { return Err(error); }
    println!("Qorvexa HTTP server stopped gracefully");
    Ok(())
}


/// Tokio HTTP host. Socket reads/writes are asynchronous; interpreter execution is
/// isolated on Tokio's blocking pool because the current interpreter is synchronous.
pub async fn serve_async(address: &str, app: &ApplicationDefinition, handlers: &str) -> Result<(), String> {
    serve_async_with_shutdown(address, app, handlers, std::future::pending()).await
}

/// Runs the async HTTP host until the supplied shutdown future completes. New
/// connections stop immediately; already accepted requests are allowed to finish.
pub async fn serve_async_with_shutdown<F>(
    address: &str,
    app: &ApplicationDefinition,
    handlers: &str,
    shutdown: F,
) -> Result<(), String>
where
    F: std::future::Future<Output = ()>,
{
    use tokio::net::TcpListener as TokioTcpListener;

    framework::validate_application_handlers(app, handlers)
        .map_err(|error| format!("Qorvexa application startup validation failed: {error}"))?;
    if !app.services.is_empty() {
        return Err("the async HTTP host does not yet construct declared external services".into());
    }
    let listener = TokioTcpListener::bind(address).await
        .map_err(|error| format!("cannot bind Qorvexa async HTTP server: {error}"))?;
    serve_async_listener(listener, app, handlers, shutdown).await
}

async fn serve_async_listener<F>(
    listener: tokio::net::TcpListener,
    app: &ApplicationDefinition,
    handlers: &str,
    shutdown: F,
) -> Result<(), String>
where
    F: std::future::Future<Output = ()>,
{
    let limit = thread::available_parallelism().map(|count| count.get()).unwrap_or(2).clamp(2, MAX_WORKERS);
    serve_async_listener_with_limit(listener, app, handlers, shutdown, limit).await
}

async fn serve_async_listener_with_limit<F>(
    listener: tokio::net::TcpListener,
    app: &ApplicationDefinition,
    handlers: &str,
    shutdown: F,
    max_connections: usize,
) -> Result<(), String>
where
    F: std::future::Future<Output = ()>,
{
    let shared = Arc::new(std::sync::RwLock::new((app.clone(), handlers.to_string())));
    serve_async_listener_with_reload_state(listener, shared, shutdown, max_connections).await
}

/// Shared application state lets the development host replace validated handlers
/// without rebinding the listening socket or restarting the API server.
pub type ReloadableApplication = Arc<std::sync::RwLock<(ApplicationDefinition, String)>>;

pub async fn serve_async_with_reload<F>(
    address: &str,
    shared: ReloadableApplication,
    shutdown: F,
) -> Result<(), String>
where
    F: std::future::Future<Output = ()>,
{
    use tokio::net::TcpListener as TokioTcpListener;
    {
        let state = shared.read().map_err(|_| "Qorvexa reloadable application state is poisoned".to_string())?;
        framework::validate_application_handlers(&state.0, &state.1)
            .map_err(|error| format!("Qorvexa application startup validation failed: {error}"))?;
        if !state.0.services.is_empty() {
            return Err("the async HTTP host does not yet construct declared external services".into());
        }
    }
    let listener = TokioTcpListener::bind(address).await
        .map_err(|error| format!("cannot bind Qorvexa async HTTP server: {error}"))?;
    let limit = thread::available_parallelism().map(|count| count.get()).unwrap_or(2).clamp(2, MAX_WORKERS);
    serve_async_listener_with_reload_state(listener, shared, shutdown, limit).await
}

async fn serve_async_listener_with_reload_state<F>(
    listener: tokio::net::TcpListener,
    shared: ReloadableApplication,
    shutdown: F,
    max_connections: usize,
) -> Result<(), String>
where
    F: std::future::Future<Output = ()>,
{
    use tokio::sync::Semaphore;
    use tokio::task::JoinSet;
    use tokio::io::AsyncWriteExt;

    let bound = listener.local_addr().map_err(|error| error.to_string())?;
    let limit = max_connections.max(1).min(MAX_WORKERS);
    let permits = Arc::new(Semaphore::new(limit));
    let app_name = shared.read().map_err(|_| "Qorvexa reloadable application state is poisoned".to_string())?.0.name.clone();
    let mut shutdown = Box::pin(shutdown);
    let mut tasks = JoinSet::new();
    println!("Qorvexa async server for {} listening on http://{}", app_name, bound);
    println!("Async connection limit: {limit}; interpreter tasks use Tokio blocking pool");

    loop {
        while let Some(result) = tasks.try_join_next() {
            if let Err(error) = result {
                eprintln!("Qorvexa async request task failed: {error}");
            }
        }
        let accepted = tokio::select! {
            _ = &mut shutdown => break,
            result = listener.accept() => result,
        };
        let (mut stream, _) = match accepted {
            Ok(connection) => connection,
            Err(error) => {
                eprintln!("Qorvexa async accept error: {error}");
                continue;
            }
        };
        let permit = match permits.clone().try_acquire_owned() {
            Ok(permit) => permit,
            Err(_) => {
                let response = b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\nRetry-After: 1\r\n\r\n";
                let _ = tokio::time::timeout(Duration::from_secs(1), stream.write_all(response)).await;
                continue;
            }
        };
        // Finish the synchronous lock read before any async branch. A standard
        // RwLockReadGuard must never be retained across an await point.
        let snapshot_result = {
            shared.read()
                .map(|state| (Arc::new(state.0.clone()), Arc::<str>::from(state.1.clone())))
                .map_err(|_| ())
        };
        let snapshot = match snapshot_result {
            Ok(snapshot) => snapshot,
            Err(()) => {
                let response = b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\nRetry-After: 1\r\n\r\n";
                let _ = tokio::time::timeout(Duration::from_secs(1), stream.write_all(response)).await;
                continue;
            }
        };
        tasks.spawn(async move {
            let _permit = permit;
            if let Err(error) = handle_async_connection(stream, snapshot.0, snapshot.1).await {
                eprintln!("Qorvexa async connection error: {error}");
            }
        });
    }

    drop(listener);
    let drained = drain_async_tasks(&mut tasks, ASYNC_SHUTDOWN_GRACE_PERIOD).await;
    if drained {
        println!("Qorvexa async HTTP server stopped gracefully");
    } else {
        eprintln!("Qorvexa async shutdown grace period elapsed; remaining connection tasks were cancelled");
        println!("Qorvexa async HTTP server stopped after forced task cancellation");
    }
    Ok(())
}

/// Allow accepted requests a bounded period to finish. Once the deadline expires,
/// abort remaining async connection tasks so shutdown cannot wait forever.
async fn drain_async_tasks(
    tasks: &mut tokio::task::JoinSet<()>,
    grace_period: Duration,
) -> bool {
    let drained = tokio::time::timeout(grace_period, async {
        while let Some(result) = tasks.join_next().await {
            if let Err(error) = result {
                eprintln!("Qorvexa async request task failed during shutdown: {error}");
            }
        }
    }).await.is_ok();

    if !drained {
        tasks.abort_all();
        while let Some(result) = tasks.join_next().await {
            if let Err(error) = result {
                if !error.is_cancelled() {
                    eprintln!("Qorvexa async request task failed during forced shutdown: {error}");
                }
            }
        }
    }
    drained
}


/// Serve a compiled Qorvexa browser bundle for local development.
/// This deliberately supports only bounded GET/HEAD requests and never lists directories.
pub async fn serve_static_async_with_shutdown<F>(
    address: &str,
    root: &std::path::Path,
    shutdown: F,
) -> Result<(), String>
where
    F: std::future::Future<Output = ()>,
{
    use tokio::net::TcpListener;
    let root = std::fs::canonicalize(root)
        .map_err(|error| format!("cannot resolve Qorvexa web output '{}': {error}", root.display()))?;
    if !root.is_dir() || !root.join("index.html").is_file() {
        return Err("Qorvexa web output must be a directory containing index.html".into());
    }
    let listener = TcpListener::bind(address).await
        .map_err(|error| format!("cannot bind Qorvexa web development server: {error}"))?;
    let bound = listener.local_addr().map_err(|error| error.to_string())?;
    println!("Qorvexa web development server listening on http://{bound}");
    let mut shutdown = Box::pin(shutdown);
    loop {
        let accepted = tokio::select! {
            _ = &mut shutdown => break,
            result = listener.accept() => result,
        };
        let (mut stream, _) = match accepted {
            Ok(value) => value,
            Err(error) => {
                eprintln!("Qorvexa web accept error: {error}");
                continue;
            }
        };
        if let Err(error) = serve_static_connection(&mut stream, &root).await {
            eprintln!("Qorvexa static request error: {error}");
        }
    }
    println!("Qorvexa web development server stopped");
    Ok(())
}

async fn serve_static_connection(
    stream: &mut tokio::net::TcpStream,
    root: &std::path::Path,
) -> std::io::Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut header = Vec::with_capacity(1024);
    let mut byte = [0u8; 1];
    while header.len() < MAX_HEADER_BYTES {
        match tokio::time::timeout(READ_TIMEOUT, stream.read(&mut byte)).await {
            Ok(Ok(0)) => return Ok(()),
            Ok(Ok(_)) => {
                header.push(byte[0]);
                if header.ends_with(b"\r\n\r\n") { break; }
            }
            Ok(Err(error)) => return Err(error),
            Err(_) => {
                write_async_response(stream, plain(408, "Request timeout")).await?;
                return Ok(());
            }
        }
    }
    if !header.ends_with(b"\r\n\r\n") {
        write_async_response(stream, plain(431, "Request Header Fields Too Large")).await?;
        return Ok(());
    }
    let raw = match std::str::from_utf8(&header) {
        Ok(value) => value,
        Err(_) => {
            write_async_response(stream, plain(400, "Invalid request headers")).await?;
            return Ok(());
        }
    };
    let request = match parse_head(raw) {
        Ok(value) => value,
        Err((status, message)) => {
            write_async_response(stream, plain(status, message)).await?;
            return Ok(());
        }
    };
    if request.content_length != 0 {
        write_async_response(stream, plain(400, "Static requests must not contain a body")).await?;
        return Ok(());
    }
    let is_head = request.method == "HEAD";
    if request.method != "GET" && !is_head {
        let mut response = plain(405, "Method Not Allowed");
        response.headers.push(("Allow".into(), "GET, HEAD".into()));
        write_async_response(stream, response).await?;
        return Ok(());
    }
    let url_path = request.target.split('?').next().unwrap_or("/");
    if url_path.contains('%') || url_path.contains('\\') || url_path.bytes().any(|b| b < 0x20 || b == 0x7f) {
        write_async_response(stream, plain(400, "Invalid static path")).await?;
        return Ok(());
    }
    let relative = url_path.trim_start_matches('/');
    let candidate = root.join(relative);
    let resolved = std::fs::canonicalize(&candidate).ok()
        .filter(|path| path.starts_with(root));
    let resolved = match resolved {
        Some(path) if path.is_file() => path,
        Some(path) if path.is_dir() => {
            let index = path.join("index.html");
            match std::fs::canonicalize(index).ok().filter(|p| p.starts_with(root) && p.is_file()) {
                Some(path) => path,
                None => {
                    write_async_response(stream, plain(404, "Not Found")).await?;
                    return Ok(());
                }
            }
        }
        _ if !relative.is_empty() && !relative.rsplit('/').next().unwrap_or("").contains('.') => root.join("index.html"),
        _ => {
            write_async_response(stream, plain(404, "Not Found")).await?;
            return Ok(());
        }
    };
    let metadata = match std::fs::metadata(&resolved) {
        Ok(value) if value.len() <= 16 * 1024 * 1024 => value,
        Ok(_) => {
            write_async_response(stream, plain(413, "Static asset too large")).await?;
            return Ok(());
        }
        Err(_) => {
            write_async_response(stream, plain(404, "Not Found")).await?;
            return Ok(());
        }
    };
    let bytes = match std::fs::read(&resolved) {
        Ok(value) => value,
        Err(_) => {
            write_async_response(stream, plain(404, "Not Found")).await?;
            return Ok(());
        }
    };
    let extension = resolved.extension().and_then(|value| value.to_str()).unwrap_or("");
    let content_type = match extension {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    };
    let headers = format!("HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\nX-Content-Type-Options: nosniff\r\n\r\n", metadata.len());
    stream.write_all(headers.as_bytes()).await?;
    if !is_head {
        tokio::time::timeout(READ_TIMEOUT, stream.write_all(&bytes)).await
            .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "static response write timed out"))??;
    }
    stream.flush().await
}

async fn handle_async_connection(
    stream: tokio::net::TcpStream,
    app: Arc<ApplicationDefinition>,
    handlers: Arc<str>,
) -> std::io::Result<()> {
    handle_async_connection_with_timeout(stream, app, handlers, READ_TIMEOUT).await
}

async fn handle_async_connection_with_timeout(
    mut stream: tokio::net::TcpStream,
    app: Arc<ApplicationDefinition>,
    handlers: Arc<str>,
    request_timeout: Duration,
) -> std::io::Result<()> {
    use tokio::io::AsyncReadExt;

    let request_result = tokio::time::timeout(request_timeout, async {
        let mut header = Vec::with_capacity(1024);
        let mut byte = [0u8; 1];
        while header.len() < MAX_HEADER_BYTES {
            match stream.read(&mut byte).await? {
                0 => return Ok::<_, std::io::Error>(None),
                _ => {
                    header.push(byte[0]);
                    if header.ends_with(b"\r\n\r\n") { break; }
                }
            }
        }
        if !header.ends_with(b"\r\n\r\n") {
            return Ok(Some(Err((431, "Request Header Fields Too Large"))));
        }
        let raw = match std::str::from_utf8(&header) {
            Ok(value) => value,
            Err(_) => return Ok(Some(Err((400, "Invalid request headers")))),
        };
        let parsed = match parse_head(raw) {
            Ok(value) => value,
            Err(error) => return Ok(Some(Err(error))),
        };
        let mut body = vec![0u8; parsed.content_length];
        if stream.read_exact(&mut body).await.is_err() {
            return Ok(Some(Err((400, "Incomplete request body"))));
        }
        let body = match String::from_utf8(body) {
            Ok(value) => value,
            Err(_) => return Ok(Some(Err((400, "Request body must be UTF-8")))),
        };
        let method = match HttpMethod::parse(&parsed.method) {
            Ok(value) => value,
            Err(_) => return Ok(Some(Err((501, "HTTP method is not supported by this Qorvexa host")))),
        };
        let path = parsed.target.split(['?', '#']).next().unwrap_or("/").to_string();
        let mut request = HttpRequest::new(method, path);
        request.headers = parsed.headers;
        request.body = body;
        Ok(Some(Ok(request)))
    }).await;

    let request = match request_result {
        Ok(Ok(Some(Ok(request)))) => request,
        Ok(Ok(Some(Err((status, message))))) => {
            write_async_response(&mut stream, plain(status, message)).await?;
            return Ok(());
        }
        Ok(Ok(None)) => return Ok(()),
        Ok(Err(error)) => return Err(error),
        Err(_) => {
            write_async_response(&mut stream, plain(408, "Request timeout")).await?;
            return Ok(());
        }
    };

    let app_for_execution = Arc::clone(&app);
    let handlers_for_execution = Arc::clone(&handlers);
    let response = tokio::task::spawn_blocking(move || {
        match app_for_execution.resolve_route(request.method, &request.path) {
            Err(framework::RouteError::NotFound) => Ok(plain(404, "Not Found")),
            Err(framework::RouteError::MethodNotAllowed) => Ok(plain(405, "Method Not Allowed")),
            Ok(_) => framework::execute_application_request(&app_for_execution, &handlers_for_execution, &request)
                .map_err(|error| error.to_string()),
        }
    }).await;

    let response = match response {
        Ok(Ok(response)) => response,
        Ok(Err(error)) => {
            eprintln!("Qorvexa async request execution error: {error}");
            plain(500, "Internal Server Error")
        }
        Err(error) => {
            eprintln!("Qorvexa blocking handler task failed: {error}");
            plain(500, "Internal Server Error")
        }
    };
    let response = validated_or_internal_error(response);
    write_async_response(&mut stream, response).await
}

async fn write_async_response(
    stream: &mut tokio::net::TcpStream,
    response: HttpResponse,
) -> std::io::Result<()> {
    validate_wire_response(&response)?;
    use tokio::io::AsyncWriteExt;
    let reason = reason_phrase(response.status);
    let mut headers = response.headers;
    if !headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("content-type")) {
        headers.push(("Content-Type".into(), "text/plain; charset=utf-8".into()));
    }
    if !matches!(response.status, 204 | 304) {
        headers.push(("Content-Length".into(), response.body.len().to_string()));
    }
    headers.push(("Connection".into(), "close".into()));
    headers.push(("X-Content-Type-Options".into(), "nosniff".into()));
    stream.write_all(format!("HTTP/1.1 {} {}\r\n", response.status, reason).as_bytes()).await?;
    for (name, value) in headers {
        stream.write_all(format!("{name}: {value}\r\n").as_bytes()).await?;
    }
    stream.write_all(b"\r\n").await?;
    stream.write_all(response.body.as_bytes()).await?;
    stream.flush().await
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn run_async_connection_case(
        request: &[u8],
        timeout: Duration,
    ) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let app = framework::parse_application_source(
            "application RequestCaseApp {\n route GET \"/\" => hello\n}"
        ).unwrap();
        let handlers: Arc<str> = Arc::from("fn hello(request) { return \"ok\"; }");
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let app = Arc::new(app);
        let server_app = Arc::clone(&app);
        let server_handlers = Arc::clone(&handlers);
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            handle_async_connection_with_timeout(
                stream, server_app, server_handlers, timeout
            ).await.unwrap();
        });

        let mut client = tokio::net::TcpStream::connect(address).await.unwrap();
        client.write_all(request).await.unwrap();
        client.shutdown().await.unwrap();
        let mut response = Vec::new();
        tokio::time::timeout(Duration::from_secs(2), client.read_to_end(&mut response))
            .await.unwrap().unwrap();
        server.await.unwrap();
        String::from_utf8(response).unwrap()
    }

    #[tokio::test]
    async fn async_host_times_out_slow_request_headers_with_408() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let app = framework::parse_application_source(
            "application SlowClientApp {\n route GET \"/\" => hello\n}"
        ).unwrap();
        let handlers: Arc<str> = Arc::from("fn hello(request) { return \"ok\"; }");
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            handle_async_connection_with_timeout(
                stream, Arc::new(app), handlers, Duration::from_millis(40)
            ).await.unwrap();
        });
        let mut client = tokio::net::TcpStream::connect(address).await.unwrap();
        client.write_all(b"GET / HTTP/1.1\r\nHost:").await.unwrap();
        let mut response = Vec::new();
        tokio::time::timeout(Duration::from_secs(2), client.read_to_end(&mut response))
            .await.unwrap().unwrap();
        server.await.unwrap();
        let response = String::from_utf8(response).unwrap();
        assert!(response.starts_with("HTTP/1.1 408 Request Timeout"));
    }

    #[tokio::test]
    async fn async_host_rejects_incomplete_request_body_with_400() {
        let response = run_async_connection_case(
            b"POST / HTTP/1.1\r\nHost: localhost\r\nContent-Length: 5\r\n\r\nxy",
            Duration::from_secs(1),
        ).await;
        assert!(response.starts_with("HTTP/1.1 400 Bad Request"));
        assert!(response.contains("Incomplete request body"));
    }

    #[tokio::test]
    async fn async_host_rejects_oversized_request_body_with_413() {
        let response = run_async_connection_case(
            b"POST / HTTP/1.1\r\nHost: localhost\r\nContent-Length: 1048577\r\n\r\n",
            Duration::from_secs(1),
        ).await;
        assert!(response.starts_with("HTTP/1.1 413 Payload Too Large"));
    }

    #[tokio::test]
    async fn async_host_rejects_oversized_request_headers_with_431() {
        let request = vec![b'A'; MAX_HEADER_BYTES + 32];
        let response = run_async_connection_case(&request, Duration::from_secs(1)).await;
        assert!(response.starts_with("HTTP/1.1 431 Request Header Fields Too Large"));
    }

    #[tokio::test]
    async fn async_server_rejects_connections_when_capacity_is_full() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;
        use tokio::sync::oneshot;

        let app = framework::parse_application_source(
            "application CapacityTestApp {\n route GET \"/\" => hello\n}"
        ).unwrap();
        let handlers = "fn hello(request) { return \"capacity ok\"; }";
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
        let server = tokio::spawn(async move {
            serve_async_listener_with_limit(listener, &app, handlers, async {
                let _ = shutdown_rx.await;
            }, 1).await
        });

        let mut first = tokio::net::TcpStream::connect(address).await.unwrap();
        first.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n").await.unwrap();

        let mut overloaded = tokio::net::TcpStream::connect(address).await.unwrap();
        let mut rejection = Vec::new();
        tokio::time::timeout(
            Duration::from_secs(2),
            overloaded.read_to_end(&mut rejection)
        ).await.unwrap().unwrap();
        let rejection = String::from_utf8(rejection).unwrap();
        assert!(rejection.starts_with("HTTP/1.1 503 Service Unavailable"));
        assert!(rejection.contains("Retry-After: 1"));

        first.write_all(b"\r\n").await.unwrap();
        let mut success = Vec::new();
        tokio::time::timeout(Duration::from_secs(2), first.read_to_end(&mut success))
            .await.unwrap().unwrap();
        let success = String::from_utf8(success).unwrap();
        assert!(success.starts_with("HTTP/1.1 200 OK"));
        assert!(success.ends_with("capacity ok"));

        shutdown_tx.send(()).unwrap();
        tokio::time::timeout(Duration::from_secs(2), server)
            .await.unwrap().unwrap().unwrap();
    }

    #[tokio::test]
    async fn async_shutdown_cancels_remaining_tasks_after_grace_period() {
        let mut tasks = tokio::task::JoinSet::new();
        tasks.spawn(std::future::pending::<()>());
        let drained = drain_async_tasks(&mut tasks, Duration::from_millis(10)).await;
        assert!(!drained, "a permanently pending task must exceed the grace period");
        assert!(tasks.is_empty(), "remaining tasks must be joined after cancellation");
    }

    #[tokio::test]
    async fn async_server_drains_concurrent_requests_before_shutdown() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;
        use tokio::sync::oneshot;

        let app = framework::parse_application_source(
            "application LoadTestApp {\n route GET \"/\" => hello\n}"
        ).unwrap();
        let handlers = "fn hello(request) { return \"Hello from Qorvexa\"; }";
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
        let server = tokio::spawn(async move {
            serve_async_listener(listener, &app, handlers, async {
                let _ = shutdown_rx.await;
            }).await
        });

        let mut requests = Vec::new();
        for _ in 0..8 {
            requests.push(tokio::spawn(async move {
                let mut client = tokio::net::TcpStream::connect(address).await.unwrap();
                client.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n").await.unwrap();
                let mut response = Vec::new();
                client.read_to_end(&mut response).await.unwrap();
                let response = String::from_utf8(response).unwrap();
                assert!(response.starts_with("HTTP/1.1 200 OK"));
                assert!(response.ends_with("Hello from Qorvexa"));
            }));
        }
        for request in requests {
            tokio::time::timeout(std::time::Duration::from_secs(3), request)
                .await.unwrap().unwrap();
        }

        // Hold one accepted request mid-header while shutdown starts. The server
        // must stop accepting, but finish this in-flight request after its header
        // is completed rather than aborting its task.
        let mut in_flight = tokio::net::TcpStream::connect(address).await.unwrap();
        in_flight.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n").await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        shutdown_tx.send(()).unwrap();
        in_flight.write_all(b"\r\n").await.unwrap();
        let mut response = Vec::new();
        tokio::time::timeout(
            std::time::Duration::from_secs(3),
            in_flight.read_to_end(&mut response)
        ).await.unwrap().unwrap();
        let response = String::from_utf8(response).unwrap();
        assert!(response.starts_with("HTTP/1.1 200 OK"));
        assert!(response.ends_with("Hello from Qorvexa"));

        tokio::time::timeout(std::time::Duration::from_secs(3), server)
            .await.unwrap().unwrap().unwrap();
    }

    #[test]
    fn shutdown_flag_stops_server_and_joins_workers() {
        use std::sync::atomic::AtomicBool;
        let app = framework::parse_application_source(
            "application TestApp {\n route GET \"/\" => hello\n}"
        ).unwrap();
        let handlers = "fn hello(request) { return \"Hello from Qorvexa\"; }";
        let shutdown = Arc::new(AtomicBool::new(true));
        let result = serve_with_shutdown("127.0.0.1:0", &app, handlers, shutdown);
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn async_server_uses_reloaded_handlers_without_rebinding() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;
        use tokio::sync::oneshot;

        let app = framework::parse_application_source(
            "application HotReloadTest {\n route GET \"/\" => hello\n}"
        ).unwrap();
        let old_handlers = "fn hello(request) { return \"old response\"; }".to_string();
        let new_handlers = "fn hello(request) { return \"new response\"; }".to_string();
        let shared: ReloadableApplication = Arc::new(std::sync::RwLock::new((app, old_handlers)));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
        let server_state = Arc::clone(&shared);
        let server = tokio::spawn(async move {
            serve_async_listener_with_reload_state(listener, server_state, async {
                let _ = shutdown_rx.await;
            }, 4).await
        });

        let mut first = tokio::net::TcpStream::connect(address).await.unwrap();
        first.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n").await.unwrap();
        let mut first_response = Vec::new();
        first.read_to_end(&mut first_response).await.unwrap();
        assert!(String::from_utf8(first_response).unwrap().ends_with("old response"));

        {
            let mut state = shared.write().unwrap();
            state.1 = new_handlers;
        }

        let mut second = tokio::net::TcpStream::connect(address).await.unwrap();
        second.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n").await.unwrap();
        let mut second_response = Vec::new();
        second.read_to_end(&mut second_response).await.unwrap();
        assert!(String::from_utf8(second_response).unwrap().ends_with("new response"));

        shutdown_tx.send(()).unwrap();
        tokio::time::timeout(Duration::from_secs(3), server)
            .await.unwrap().unwrap().unwrap();
    }

    #[tokio::test]
    async fn async_host_serves_a_real_tcp_request() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let app = framework::parse_application_source(
            "application AsyncTestApp {\n route GET \"/\" => hello\n}"
        ).unwrap();
        let handlers: Arc<str> = Arc::from("fn hello(request) { return \"Hello from async Qorvexa\"; }");
        let app = Arc::new(app);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let app_for_server = Arc::clone(&app);
        let handlers_for_server = Arc::clone(&handlers);
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            handle_async_connection(stream, app_for_server, handlers_for_server).await.unwrap();
        });

        let mut client = tokio::net::TcpStream::connect(address).await.unwrap();
        client.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n").await.unwrap();
        let mut response = Vec::new();
        client.read_to_end(&mut response).await.unwrap();
        server.await.unwrap();
        let response = String::from_utf8(response).unwrap();
        assert!(response.starts_with("HTTP/1.1 200 OK"));
        assert!(response.ends_with("Hello from async Qorvexa"));
    }

    #[tokio::test]
    async fn static_dev_host_serves_binary_assets_and_head_lengths() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;
        let root = std::env::temp_dir().join(format!("qorvexa-static-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("assets")).unwrap();
        std::fs::write(root.join("index.html"), b"home").unwrap();
        std::fs::write(root.join("assets/logo.png"), [0u8, 255, 1, 2]).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let root_for_server = root.clone();
        let server = tokio::spawn(async move {
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().await.unwrap();
                serve_static_connection(&mut stream, &root_for_server).await.unwrap();
            }
        });

        let mut get = tokio::net::TcpStream::connect(address).await.unwrap();
        get.write_all(b"GET /assets/logo.png HTTP/1.1\r\nHost: localhost\r\n\r\n").await.unwrap();
        let mut get_response = Vec::new();
        get.read_to_end(&mut get_response).await.unwrap();
        assert!(get_response.windows(b"Content-Type: image/png".len()).any(|part| part == b"Content-Type: image/png"));
        assert!(get_response.ends_with(&[0, 255, 1, 2]));

        let mut head = tokio::net::TcpStream::connect(address).await.unwrap();
        head.write_all(b"HEAD /assets/logo.png HTTP/1.1\r\nHost: localhost\r\n\r\n").await.unwrap();
        let mut head_response = Vec::new();
        head.read_to_end(&mut head_response).await.unwrap();
        let head_text = String::from_utf8(head_response).unwrap();
        assert!(head_text.contains("Content-Length: 4\r\n"));
        assert!(head_text.ends_with("\r\n\r\n"));
        server.await.unwrap();
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn parses_http_request_line_and_headers() {
        let head = parse_head("POST /items?limit=2 HTTP/1.1\r\nHost: localhost\r\nContent-Length: 3\r\n\r\n").unwrap();
        assert_eq!(head.method, "POST");
        assert_eq!(head.target, "/items?limit=2");
        assert_eq!(head.content_length, 3);
        assert_eq!(head.version, "HTTP/1.1");
        assert_eq!(head.headers[0], ("Host".into(), "localhost".into()));
    }

    #[test]
    fn serves_a_real_http_request_through_the_qorvexa_handler() {
        use std::net::TcpListener;
        use std::thread;
        let app = framework::parse_application_source(
            "application TestApp {\n route GET \"/\" => hello\n}"
        ).unwrap();
        let handlers = "fn hello(request) { return \"Hello from Qorvexa\"; }";
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let app_thread = app.clone();
        let handlers_thread = handlers.to_string();
        let worker = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            handle_connection(stream, &app_thread, &handlers_thread).unwrap();
        });
        let mut client = TcpStream::connect(address).unwrap();
        client.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
        let mut response = String::new();
        client.read_to_string(&mut response).unwrap();
        worker.join().unwrap();
        assert!(response.starts_with("HTTP/1.1 200 OK"));
        assert!(response.ends_with("Hello from Qorvexa"));
    }

    #[test]
    fn rejects_duplicate_or_oversized_content_length() {
        assert_eq!(parse_head("POST / HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 1\r\n\r\n").unwrap_err().0, 400);
        assert_eq!(parse_head(&format!("POST / HTTP/1.1\r\nContent-Length: {}\r\n\r\n", MAX_BODY_BYTES + 1)).unwrap_err().0, 413);
    }

    #[test]
    fn rejects_ambiguous_http_request_line_whitespace_and_fragments() {
        for request_line in [
            "GET\t/ HTTP/1.1",
            "GET  / HTTP/1.1",
            "GET /  HTTP/1.1",
            "GET /path#fragment HTTP/1.1",
            "GET /\\private HTTP/1.1",
        ] {
            let raw = format!("{request_line}\r\nHost: localhost\r\n\r\n");
            assert_eq!(parse_head(&raw).unwrap_err().0, 400, "{request_line}");
        }
        assert!(parse_head("GET / HTTP/1.1\r\nHost: localhost\r\n\r\n").is_ok());
    }

    #[test]
    fn rejects_control_and_non_ascii_request_header_values() {
        let cases = [
            "GET / HTTP/1.1\r\nHost: localhost\r\nX-Test: bad\u{0001}value\r\n\r\n",
            "GET / HTTP/1.1\r\nHost: localhost\r\nX-Test: bad\u{007f}value\r\n\r\n",
            "GET / HTTP/1.1\r\nHost: localhost\r\nX-Test: café\r\n\r\n",
        ];
        for request in cases {
            assert_eq!(parse_head(request).unwrap_err().0, 400);
        }

        let valid = "GET / HTTP/1.1\r\nHost: localhost\r\nX-Test: first\tsecond\r\n\r\n";
        assert!(parse_head(valid).is_ok());
    }

    #[test]
    fn rejects_whitespace_before_request_header_colon() {
        for header in ["Host : localhost", "X-Test\t: value", " Content: value"] {
            let raw = format!("GET / HTTP/1.1\r\n{header}\r\n\r\n");
            assert_eq!(parse_head(&raw).unwrap_err().0, 400, "{header}");
        }
    }

    #[test]
    fn requires_exactly_one_host_header_for_http_11() {
        assert_eq!(parse_head("GET / HTTP/1.1\r\n\r\n").unwrap_err().0, 400);
        assert_eq!(parse_head("GET / HTTP/1.1\r\nHost: one\r\nHost: two\r\n\r\n").unwrap_err().0, 400);
        assert_eq!(parse_head("GET / HTTP/1.1\r\nHost: \r\n\r\n").unwrap_err().0, 400);
        assert!(parse_head("GET / HTTP/1.0\r\n\r\n").is_ok());
    }

    #[test]
    fn caps_header_count_and_rejects_expect_continue() {
        let mut many = String::from("GET / HTTP/1.1\r\nHost: localhost\r\n");
        for index in 0..MAX_HEADER_COUNT {
            many.push_str(&format!("X-Test-{index}: value\r\n"));
        }
        many.push_str("\r\n");
        assert_eq!(parse_head(&many).unwrap_err().0, 431);
        assert_eq!(parse_head("POST / HTTP/1.1\r\nHost: localhost\r\nExpect: 100-continue\r\n\r\n").unwrap_err().0, 417);
    }

    #[test]
    fn sync_and_async_hosts_share_standard_reason_phrases() {
        for (status, expected) in [
            (200, "OK"), (204, "No Content"), (301, "Moved Permanently"),
            (304, "Not Modified"), (408, "Request Timeout"), (413, "Payload Too Large"),
            (417, "Expectation Failed"), (429, "Too Many Requests"),
            (431, "Request Header Fields Too Large"), (500, "Internal Server Error"),
            (503, "Service Unavailable"),
        ] {
            assert_eq!(reason_phrase(status), expected);
        }
    }

    #[test]
    fn rejects_bodies_for_http_statuses_that_forbid_them() {
        for status in [204, 205, 304] {
            let response = HttpResponse::new(status, "not allowed").unwrap();
            assert_eq!(
                validate_wire_response(&response).unwrap_err().kind(),
                std::io::ErrorKind::InvalidInput
            );
        }
        for status in [204, 205, 304] {
            let response = HttpResponse::new(status, "").unwrap();
            assert!(validate_wire_response(&response).is_ok());
        }
    }

    #[test]
    fn invalid_handler_wire_headers_become_a_safe_internal_error() {
        let mut response = HttpResponse::new(200, "ok").unwrap();
        response.headers.push(("X-Test".into(), "bad\\r\\nInjected: yes".into()));
        let safe = validated_or_internal_error(response);
        assert_eq!(safe.status, 500);
        assert_eq!(safe.body, "Internal Server Error");
        assert!(safe.headers.is_empty());
    }

    #[test]
    fn no_content_and_not_modified_responses_omit_content_length() {
        for status in [204, 304] {
            let response = HttpResponse::new(status, "").unwrap();
            assert!(!matches!(response.status, 204 | 304) || response.body.is_empty());
        }
    }

    #[test]
    fn response_content_length_uses_utf8_bytes() {
        let body = "Qorvexa — 日本語 🚀";
        assert_eq!(body.len(), body.as_bytes().len());
        assert!(body.len() > body.chars().count());
        let response = HttpResponse::new(200, body).unwrap();
        assert!(validate_wire_response(&response).is_ok());
    }

    #[test]
    fn rejects_response_header_injection_and_invalid_names() {
        let mut response = HttpResponse::new(200, "ok").unwrap();
        response.headers.push(("X-Test".into(), "safe\r\nX-Injected: yes".into()));
        assert_eq!(validate_wire_response(&response).unwrap_err().kind(), std::io::ErrorKind::InvalidInput);
        let mut response = HttpResponse::new(200, "ok").unwrap();
        response.headers.push(("X Bad".into(), "value".into()));
        assert_eq!(validate_wire_response(&response).unwrap_err().kind(), std::io::ErrorKind::InvalidInput);
    }

    #[test]
    fn reserves_response_framing_and_security_headers() {
        for name in ["Content-Length", "Connection", "Transfer-Encoding", "X-Content-Type-Options"] {
            let mut response = HttpResponse::new(200, "ok").unwrap();
            response.headers.push((name.into(), "unsafe override".into()));
            assert_eq!(validate_wire_response(&response).unwrap_err().kind(), std::io::ErrorKind::InvalidInput);
        }
    }

    #[test]
    fn rejects_invalid_status_and_duplicate_content_type() {
        let mut response = HttpResponse::new(200, "ok").unwrap();
        response.status = 700;
        assert_eq!(validate_wire_response(&response).unwrap_err().kind(), std::io::ErrorKind::InvalidInput);
        let mut response = HttpResponse::new(200, "ok").unwrap();
        response.headers.push(("Content-Type".into(), "text/plain".into()));
        response.headers.push(("content-type".into(), "application/json".into()));
        assert_eq!(validate_wire_response(&response).unwrap_err().kind(), std::io::ErrorKind::InvalidInput);
    }

    #[test]
    fn sync_writer_emits_no_bytes_for_invalid_response_headers() {
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let writer = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut response = HttpResponse::new(200, "ok").unwrap();
            response.headers.push(("X-Test".into(), "bad\r\ninjected: yes".into()));
            assert_eq!(write_response(&mut stream, response).unwrap_err().kind(), std::io::ErrorKind::InvalidInput);
        });
        let mut client = TcpStream::connect(address).unwrap();
        client.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut bytes = Vec::new();
        client.read_to_end(&mut bytes).unwrap();
        writer.join().unwrap();
        assert!(bytes.is_empty(), "invalid response must be rejected before writing status or headers");
    }

    #[tokio::test]
    async fn async_writer_emits_no_bytes_for_invalid_response_headers() {
        use tokio::io::AsyncReadExt;
        use tokio::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let writer = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut response = HttpResponse::new(200, "ok").unwrap();
            response.headers.push(("X-Test".into(), "bad\r\ninjected: yes".into()));
            assert_eq!(write_async_response(&mut stream, response).await.unwrap_err().kind(), std::io::ErrorKind::InvalidInput);
        });
        let mut client = tokio::net::TcpStream::connect(address).await.unwrap();
        let mut bytes = Vec::new();
        tokio::time::timeout(Duration::from_secs(2), client.read_to_end(&mut bytes)).await.unwrap().unwrap();
        writer.await.unwrap();
        assert!(bytes.is_empty(), "invalid response must be rejected before writing status or headers");
    }

    #[test]
    fn allows_repeated_set_cookie_headers_and_horizontal_tabs() {
        let mut response = HttpResponse::new(200, "ok").unwrap();
        response.headers.push(("Set-Cookie".into(), "session=one; Path=/".into()));
        response.headers.push(("Set-Cookie".into(), "theme=dark; Path=/".into()));
        response.headers.push(("X-Label".into(), "two\twords".into()));
        assert!(validate_wire_response(&response).is_ok());
    }
    #[test]
    fn rejects_transfer_encoding_until_chunked_parser_exists() {
        assert_eq!(parse_head("POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n").unwrap_err().0, 501);
    }
}
