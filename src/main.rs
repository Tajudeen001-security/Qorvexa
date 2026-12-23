mod checker;
mod interpreter;
mod ir;
mod lexer;
mod parser;
mod security;
mod type_checker;
mod target;
mod project;
mod package;
mod stdlib;
mod ui;
mod style;
mod reactive;
mod ui_dsl;
mod ui_compile;
mod qx_ui;
mod qx_native_ffi;
mod qx_text;
mod qx_raster;
mod ui_library;
mod form_validation;
mod framework;
mod network;
mod json;
mod data_model;
mod persistence;
mod migration;
mod database;
mod config;
mod vm;
mod playground;
mod build;
mod server;

use checker::Checker;
use interpreter::Interpreter;
use ir::{validate, Lowerer};
use lexer::Lexer;
use parser::Parser;
use type_checker::TypeChecker;
use vm::Vm;
use std::env;
use std::fs;
use std::io::{self, Read};
use std::process::ExitCode;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const MAX_SOURCE_BYTES: u64 = 4 * 1024 * 1024;

struct CheckedPackageApplication {
    graph: package::PackageGraph,
    modules: Vec<package::ResolvedModule>,
    link_plan: package::PackageLinkPlan,
    package_declarations: Vec<(String, Vec<parser::Stmt>)>,
    root_statements: Vec<parser::Stmt>,
}

/// Load every local package source and perform the exact semantic/type validation
/// used by pkg-run and pkg-vm, without executing application code.
fn check_package_application(manifest: &std::path::Path) -> Result<CheckedPackageApplication, String> {
    let (graph, modules) = package::load_modules(manifest)?;
    let root_source = graph.root.source_path.as_ref().ok_or_else(|| {
        "root package manifest must declare a .qvx source entrypoint for source validation".to_string()
    })?;
    let link_plan = package::link_loaded_modules(&graph, &modules)?;
    let source = read_source(root_source.to_str().ok_or_else(|| {
        "root source path is not valid UTF-8".to_string()
    })?)?;
    let tokens = Lexer::new(&source).scan_tokens().map_err(|error| {
        format!("{}:{}:{}: {}", root_source.display(), error.line, error.column, error.message)
    })?;
    let mut parser = Parser::new(tokens);
    let root_statements = parser.parse().map_err(|error| {
        format!("{}:{}:{}: {}", root_source.display(), error.line, error.column, error.message)
    })?;
    package::validate_imports(&link_plan, &root_statements, parser.imports())
        .map_err(|error| format!("{}: package validation failed: {error}", root_source.display()))?;

    // The package loader already parsed every dependency. Keep the same AST and
    // import table for checking, linking and interpreter execution.
    let package_declarations = modules.iter()
        .map(|module| (module.package_name.clone(), module.declarations.clone()))
        .collect::<Vec<_>>();
    for module in &modules {
        package::validate_package_imports(
            &link_plan,
            &module.package_name,
            &module.declarations,
            &module.imports,
        ).map_err(|error| {
            format!("package '{}': package validation failed: {error}", module.package_name)
        })?;
    }

    for (package_name, declarations) in &package_declarations {
        let mut checker = Checker::new();
        checker.register_package_modules(&package_declarations)
            .map_err(|error| {
                format!("package '{package_name}': export registration failed: {}", error.message)
            })?;
        checker.check(declarations)
            .map_err(|error| {
                format!("package '{package_name}': semantic error: {}", error.message)
            })?;
    }
    TypeChecker::check_package_modules(&package_declarations)
        .map_err(|error| format!("{}: package type error: {}", root_source.display(), error.message))?;

    let mut root_checker = Checker::new();
    root_checker.register_package_modules(&package_declarations)
        .map_err(|error| format!("{}: package export registration failed: {}", root_source.display(), error.message))?;
    root_checker.check(&root_statements)
        .map_err(|error| format!("{}: semantic error: {}", root_source.display(), error.message))?;

    let mut root_type_checker = TypeChecker::new();
    root_type_checker.register_package_modules(&package_declarations)
        .map_err(|error| format!("{}: package type registration failed: {}", root_source.display(), error.message))?;
    root_type_checker.check(&root_statements)
        .map_err(|error| format!("{}: type error: {}", root_source.display(), error.message))?;

    Ok(CheckedPackageApplication {
        graph,
        modules,
        link_plan,
        package_declarations,
        root_statements,
    })
}

fn usage(program: &str) {
    eprintln!("Qorvexa {VERSION} — experimental language prototype");
    eprintln!("Usage:");
    eprintln!("  {program} lex <source.qvx>   Tokenize source");
    eprintln!("  {program} check <source.qvx> Parse and type-check source");
    eprintln!("  {program} ir <source.qvx>    Show lowered intermediate representation");
    eprintln!("  {program} vm <source.qvx>    Execute lowered IR in the bytecode VM");
    eprintln!("  {program} run <source.qvx>   Execute supported language subset");
    eprintln!("  {program} playground-run <source.qvx> Run through the real language pipeline and emit JSON");
    eprintln!("  {program} playground-stdin       Read one bounded UTF-8 program from stdin and emit JSON");
    eprintln!("  {program} security <file>    Scan source/config for common security risks");
    eprintln!("  {program} security-json <file> Emit machine-readable JSON security findings");
    eprintln!("  {program} trace <logfile>    Triage a local security log/trace file");
    eprintln!("  {program} trace-json <file>  Emit machine-readable JSON trace findings");
    eprintln!("  {program} framework           Inspect Qorvexa full-stack framework modules");
    eprintln!("  {program} stdlib              List available Qorvexa standard-library modules");
    eprintln!("  {program} app-check <app.qvx> [handlers.qvx] Parse app declarations and optionally bind routes to Qorvexa functions");
    eprintln!("  {program} build <app.qvx> <output-dir> Compile route components into a reproducible application bundle");
    eprintln!("  {program} build-browser <app.qvx> <output-dir> [runtime-dir] Build a deployable static browser application");
    eprintln!("  {program} build-web <app.qvx> <output-dir> [runtime-dir] Build a deployable Qorvexa web application");
    eprintln!("  {program} app-route <app.qvx> <METHOD> <PATH> Resolve an exact framework route");
    eprintln!("  {program} app-exec <app.qvx> <handlers.qvx> <METHOD> <PATH> [BODY] Execute one in-process route handler");
    eprintln!("  {program} serve <app.qvx> <handlers.qvx> [address] Run the experimental HTTP server (default 127.0.0.1:3000)");
    eprintln!("  {program} ui-library          List Qorvexa standard UI components");
    eprintln!("  {program} ui-check <source.qvx> Parse and validate a component source file");
    eprintln!("  {program} ui-tree <source.qvx>  Lower a component into native Qorvexa UI IR");
    eprintln!("  {program} ui-render-ppm <source.qvx> <output.ppm> <width> <height> Render a component to a binary PPM image");
    eprintln!("  {program} ui-manifest <source.qvx> Export a typed JSON manifest for the Qorvexa Web Runtime");
    eprintln!("  {program} page-manifest <page.qvx> Compile a Qorvexa page component into a browser manifest");
    eprintln!("  {program} ui-event <source.qvx> <element-index> <click|input|change|submit> Dispatch an event through the Qorvexa UI runtime");
    eprintln!("  {program} ui-html <source.qvx>  Compile a component and render initial HTML");
    eprintln!("  {program} ui-css <source.qvx>   Emit responsive light-theme component CSS");
    eprintln!("  {program} ui-css-dark <source.qvx> Emit responsive dark-theme component CSS");
    eprintln!("  {program} targets           List planned compilation targets");
    eprintln!("  {program} target-plan <web,android,ios,desktop,server> Validate a shared-source multi-platform build plan");
    eprintln!("  {program} pkg-check <qorvexa.package.json> Validate a local package dependency graph");
    eprintln!("  {program} pkg-lock <qorvexa.package.json> Resolve local packages and write a deterministic lockfile");
    eprintln!("  {program} pkg-verify-lock <qorvexa.package.json> Verify the committed package lockfile");
    eprintln!("  {program} pkg-modules <qorvexa.package.json> Safely load and list declared local .qvx module sources");
    eprintln!("  {program} pkg-link <qorvexa.package.json> Build a deterministic package-qualified symbol/link plan");
    eprintln!("  {program} pkg-run <qorvexa.package.json> Execute linked packages in the interpreter");
    eprintln!("  {program} pkg-vm <qorvexa.package.json> Execute linked packages in the bytecode VM");
    eprintln!("  {program} project-check <qorvexa.project.json> Validate one shared-source application project");
    eprintln!("  {program} project-build-web <qorvexa.project.json> <output-dir> Build the web target from a shared project manifest");
    eprintln!("  {program} project-serve <qorvexa.project.json> [address] Run the manifest backend on loopback by default");
    eprintln!("  {program} dev <qorvexa.project.json> [web-address] [api-address] Build web assets and run both local servers");
    eprintln!("  {program} new <project-name> Create a runnable Qorvexa starter project");
    eprintln!("  {program} --version         Show version");
}

fn validate_new_project_name(name: &str) -> Result<(), String> {
    if name.is_empty()
        || name.len() > 64
        || !name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
        || name == "." || name == ".."
    {
        return Err("project name must be 1-64 ASCII letters, digits, hyphens or underscores".into());
    }
    let upper = name.to_ascii_uppercase();
    if matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (upper.len() == 4 && (upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.as_bytes()[3].is_ascii_digit()
            && upper.as_bytes()[3] != b'0')
    {
        return Err("project name is reserved on Windows; choose another name".into());
    }
    Ok(())
}

fn create_project_at(base: &std::path::Path, name: &str) -> Result<std::path::PathBuf, String> {
    validate_new_project_name(name)?;
    let project_dir = base.join(name);
    fs::create_dir(&project_dir).map_err(|error| {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            format!("project directory '{}' already exists; choose another name", project_dir.display())
        } else {
            format!("cannot create project directory '{}': {error}", project_dir.display())
        }
    })?;

    let create_files = || -> Result<(), String> {
        let source_dir = project_dir.join("src");
        fs::create_dir(&source_dir)
            .map_err(|error| format!("cannot create source directory: {error}"))?;

        let manifest = format!(
            "{{\n  \"schemaVersion\": 1,\n  \"name\": \"{name}\",\n  \"version\": \"0.1.0\",\n  \"source\": \"src/main.qvx\",\n  \"dependencies\": {{}}\n}}\n"
        );
        let source = format!(
            "// Your first Qorvexa application.\n// Run with: qorvexa pkg-run qorvexa.package.json\n\nfn square(value: integer) -> integer {{\n    return value * value\n}}\n\nprint(\"Welcome to {name}!\")\nprint(square(12))\n"
        );
        let readme = format!(
            "# {name}\n\nA Qorvexa application.\n\n## Run\n\n    qorvexa pkg-check qorvexa.package.json\n    qorvexa pkg-run qorvexa.package.json\n    qorvexa pkg-vm qorvexa.package.json\n\nThe interpreter and bytecode VM are experimental. Review the Qorvexa support-status documentation before using this project in production.\n"
        );
        for (path, content) in [
            (project_dir.join("qorvexa.package.json"), manifest),
            (source_dir.join("main.qvx"), source),
            (project_dir.join("README.md"), readme),
            (project_dir.join(".gitignore"), "/target/\n.qorvexa-cache/\n".to_string()),
        ] {
            use std::io::Write;
            let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&path)
                .map_err(|error| format!("cannot create '{}': {error}", path.display()))?;
            file.write_all(content.as_bytes())
                .map_err(|error| format!("cannot write '{}': {error}", path.display()))?;
            file.sync_all()
                .map_err(|error| format!("cannot finish writing '{}': {error}", path.display()))?;
        }
        package::write_lockfile(&project_dir.join("qorvexa.package.json"))?;
        Ok(())
    };

    if let Err(error) = create_files() {
        let _ = fs::remove_dir_all(&project_dir);
        return Err(error);
    }
    Ok(project_dir)
}

fn read_source(path: &str) -> Result<String, String> {
    let metadata = fs::metadata(path)
        .map_err(|error| format!("cannot inspect {path}: {error}"))?;
    if metadata.len() > MAX_SOURCE_BYTES {
        return Err(format!(
            "source file {path} is {} bytes; Qorvexa currently limits each input file to {} bytes",
            metadata.len(),
            MAX_SOURCE_BYTES
        ));
    }
    fs::read_to_string(path).map_err(|error| format!("cannot read {path}: {error}"))
}

/// Escape a string as a JSON string value without external dependencies.
fn json_string(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len() + 2);
    escaped.push('"');
    for ch in value.chars() {
        match ch {
            '"' => escaped.push_str("\\\""),
            '\\' => escaped.push_str("\\\\"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            ch if ch <= '\u{1f}' => escaped.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => escaped.push(ch),
        }
    }
    escaped.push('"');
    escaped
}

fn findings_json(scanner: &str, path: &str, findings: &[security::Finding]) -> String {
    let mut output = format!(
        "{{\n  \"scanner\": {},\n  \"file\": {},\n  \"findings\": [",
        json_string(scanner),
        json_string(path)
    );
    for (index, finding) in findings.iter().enumerate() {
        if index > 0 { output.push(','); }
        output.push_str(&format!(
            "\n    {{\"rule\": {}, \"severity\": {}, \"line\": {}, \"message\": {}, \"remediation\": {}}}",
            json_string(finding.rule),
            json_string(finding.severity.as_str()),
            finding.line,
            json_string(finding.message),
            json_string(finding.remediation)
        ));
    }
    let high = findings.iter().filter(|finding| finding.severity == security::Severity::High).count();
    output.push_str(&format!(
        "\n  ],\n  \"summary\": {{\"count\": {}, \"high\": {}}}\n}}",
        findings.len(), high
    ));
    output
}

#[cfg(test)]
mod json_tests {
    use super::*;

    #[test]
    fn new_project_scaffold_has_a_valid_executable_manifest() {
        let base = std::env::temp_dir().join(format!("qorvexa-new-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir(&base).unwrap();
        let project = create_project_at(&base, "hello_world").unwrap();
        assert!(project.join("qorvexa.package.json").is_file());
        assert!(project.join("qorvexa.lock.json").is_file());
        assert!(project.join("src/main.qvx").is_file());
        let manifest = project.join("qorvexa.package.json");
        let (graph, modules) = package::load_modules(&manifest).unwrap();
        assert_eq!(graph.root.name, "hello_world");
        let root_source = graph.root.source_path.as_ref().unwrap();
        assert!(root_source.ends_with("src/main.qvx"));
        let link_plan = package::link_loaded_modules(&graph, &modules).unwrap();
        let source = fs::read_to_string(root_source).unwrap();
        let mut parser = Parser::new(Lexer::new(&source).scan_tokens().unwrap());
        let statements = parser.parse().unwrap();
        package::validate_imports(&link_plan, &statements, parser.imports()).unwrap();
        Checker::new().check(&statements).unwrap();
        TypeChecker::new().check(&statements).unwrap();

        let interpreted = Interpreter::new().run(&statements).unwrap();
        assert_eq!(interpreted, vec!["Welcome to hello_world!".to_string(), "144".to_string()]);
        let bytecode = package::lower_linked_program(&[], &statements).unwrap();
        let vm_output = Vm::new().run(&bytecode).unwrap();
        assert_eq!(vm_output, interpreted);
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn new_project_rejects_path_traversal_and_existing_directories() {
        let base = std::env::temp_dir().join(format!("qorvexa-new-invalid-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir(&base).unwrap();
        assert!(create_project_at(&base, "../escape").is_err());
        assert!(create_project_at(&base, "bad/name").is_err());
        fs::create_dir(base.join("taken")).unwrap();
        assert!(create_project_at(&base, "taken").is_err());
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn json_string_escapes_quotes_slashes_and_control_characters() {
        assert_eq!(json_string("a\"b\\c\n\t"), "\"a\\\"b\\\\c\\n\\t\"");
        assert_eq!(json_string("x\u{0001}y"), "\"x\\u0001y\"");
    }

    #[test]
    fn findings_json_keeps_stable_fields_and_summary() {
        let findings = security::scan("require_auth = false");
        let report = findings_json("qorvexa-security", "app config.qvx", &findings);
        assert!(report.contains("\"scanner\": \"qorvexa-security\""));
        assert!(report.contains("\"file\": \"app config.qvx\""));
        assert!(report.contains("\"rule\": \"QXSEC009\""));
        assert!(report.contains("\"summary\": {\"count\": 1, \"high\": 1}"));
    }

    #[test]
    fn dev_reload_installs_polling_client_and_version_file() {
        let output = std::env::temp_dir().join(format!("qorvexa-live-reload-{}", std::process::id()));
        let _ = fs::remove_dir_all(&output);
        fs::create_dir_all(&output).unwrap();
        fs::write(output.join("index.html"), "<html><body>app</body></html>").unwrap();
        prepare_dev_reload(&output).unwrap();
        let html = fs::read_to_string(output.join("index.html")).unwrap();
        let token: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(output.join(".qorvexa-reload.json")).unwrap()
        ).unwrap();
        assert!(html.contains("fetch('/.qorvexa-reload.json'"));
        assert!(html.contains("location.reload()"));
        assert!(token["version"].as_str().is_some());
        let _ = fs::remove_dir_all(output);
    }
}

fn run_playground_stdin() -> Result<(), String> {
    let mut source = Vec::new();
    io::stdin()
        .take((playground::MAX_PLAYGROUND_SOURCE_BYTES + 1) as u64)
        .read_to_end(&mut source)
        .map_err(|error| format!("cannot read playground source from stdin: {error}"))?;

    if source.len() > playground::MAX_PLAYGROUND_SOURCE_BYTES {
        let result = playground::PlaygroundResult {
            success: false,
            phase: "input",
            output: Vec::new(),
            error: Some(format!(
                "source exceeds the {} byte playground limit",
                playground::MAX_PLAYGROUND_SOURCE_BYTES
            )),
            steps_used: 0,
        };
        println!("{}", result.to_json());
        return Err("playground input limit exceeded".into());
    }

    let source = match String::from_utf8(source) {
        Ok(source) => source,
        Err(_) => {
            let result = playground::PlaygroundResult {
                success: false,
                phase: "input",
                output: Vec::new(),
                error: Some("playground source must be valid UTF-8".into()),
                steps_used: 0,
            };
            println!("{}", result.to_json());
            return Err("invalid UTF-8 playground source".into());
        }
    };
    let limits = interpreter::ExecutionLimits {
        max_steps: 50_000,
        max_call_depth: 32,
        max_output_bytes: 64 * 1024,
    };
    let result = playground::run_source(&source, limits);
    println!("{}", result.to_json());
    if result.success { Ok(()) } else { Err("playground execution failed; see JSON diagnostic on stdout".into()) }
}


fn run_http_server(
    address: &str,
    app: &framework::ApplicationDefinition,
    handlers_source: &str,
) -> Result<(), String> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("cannot start Qorvexa Tokio runtime: {error}"))?;
    let shutdown_signal = async {
        #[cfg(unix)]
        {
            use tokio::signal::unix::{signal, SignalKind};
            let mut terminate = match signal(SignalKind::terminate()) {
                Ok(signal) => signal,
                Err(error) => {
                    eprintln!("cannot register Qorvexa SIGTERM handler: {error}");
                    return;
                }
            };
            tokio::select! {
                result = tokio::signal::ctrl_c() => {
                    if let Err(error) = result {
                        eprintln!("Qorvexa Ctrl-C signal listener failed: {error}");
                    }
                }
                _ = terminate.recv() => {}
            }
        }
        #[cfg(not(unix))]
        {
            if let Err(error) = tokio::signal::ctrl_c().await {
                eprintln!("Qorvexa Ctrl-C signal listener failed: {error}");
            }
        }
        println!("Qorvexa shutdown signal received; draining active requests...");
    };
    let result = runtime.block_on(server::serve_async_with_shutdown(
        address, app, handlers_source, shutdown_signal
    ));
    runtime.shutdown_timeout(std::time::Duration::from_secs(1));
    result
}



fn dev_file_stamp(path: &std::path::Path) -> Option<(u64, std::time::SystemTime)> {
    let metadata = std::fs::metadata(path).ok()?;
    Some((metadata.len(), metadata.modified().unwrap_or(std::time::UNIX_EPOCH)))
}

fn prepare_dev_reload(output_dir: &std::path::Path) -> Result<(), String> {
    let token = format!("{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default().as_nanos());
    fs::write(output_dir.join(".qorvexa-reload.json"),
        serde_json::json!({"version": token}).to_string())
        .map_err(|error| format!("cannot write live-reload version: {error}"))?;
    let index_path = output_dir.join("index.html");
    let html = fs::read_to_string(&index_path)
        .map_err(|error| format!("cannot read generated index for live reload: {error}"))?;
    let script = r#"<script>
(()=>{let version=null;const poll=async()=>{try{const response=await fetch('/.qorvexa-reload.json',{cache:'no-store'});if(!response.ok)return;const data=await response.json();if(version===null){version=data.version;return;}if(data.version!==version){location.reload();return;}}catch(_){}setTimeout(poll,700);};poll();})();
</script>"#;
    let updated = if let Some(position) = html.rfind("</body>") {
        format!("{}{}\n{}", &html[..position], script, &html[position..])
    } else { format!("{html}\n{script}\n") };
    fs::write(&index_path, updated)
        .map_err(|error| format!("cannot install browser live-reload client: {error}"))
}

async fn watch_project_dev(
    app_source_path: std::path::PathBuf,
    handlers_path: std::path::PathBuf,
    runtime_dir: std::path::PathBuf,
    output_dir: std::path::PathBuf,
    backend_state: server::ReloadableApplication,
    shutdown: tokio::sync::watch::Receiver<bool>,
) {
    use std::collections::BTreeMap;
    let mut watched = vec![app_source_path.clone(), handlers_path.clone()];
    for name in ["qorvexa-web.js", "qorvexa-web.css", "qorvexa-navigation.js", "qorvexa-pages.js"] {
        watched.push(runtime_dir.join(name));
    }
    if let Ok(source) = fs::read_to_string(&app_source_path) {
        if let Ok(app) = framework::parse_application_source(&source) {
            if let Some(parent) = app_source_path.parent() {
                for route in app.routes { watched.push(parent.join(format!("{}.qvx", route.handler))); }
            }
        }
    }
    watched.sort();
    watched.dedup();
    let mut stamps: BTreeMap<std::path::PathBuf, Option<(u64, std::time::SystemTime)>> =
        watched.iter().map(|path| (path.clone(), dev_file_stamp(path))).collect();
    let mut interval = tokio::time::interval(std::time::Duration::from_millis(500));
    let mut shutdown = shutdown;
    loop {
        tokio::select! {
            _ = interval.tick() => {},
            changed = shutdown.changed() => {
                if changed.is_err() || *shutdown.borrow() { break; }
                continue;
            }
        }
        if *shutdown.borrow() { break; }
        let mut changed_paths = Vec::new();
        for path in &watched {
            let current = dev_file_stamp(path);
            if stamps.get(path) != Some(&current) {
                stamps.insert(path.clone(), current);
                changed_paths.push(path.clone());
            }
        }
        if changed_paths.is_empty() { continue; }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        let app_source = match read_source(&app_source_path.to_string_lossy()) {
            Ok(source) => source,
            Err(error) => { eprintln!("Qorvexa live reload: {error}; keeping last successful build."); continue; }
        };
        let app = match framework::parse_application_source(&app_source) {
            Ok(app) => app,
            Err(error) => { eprintln!("Qorvexa live reload compile error: {error}; keeping last successful build."); continue; }
        };
        let handlers_source = match read_source(&handlers_path.to_string_lossy()) {
            Ok(source) => source,
            Err(error) => {
                eprintln!("Qorvexa backend hot reload: {error}; keeping the last active API handlers.");
                continue;
            }
        };
        if let Err(error) = framework::validate_application_handlers(&app, &handlers_source) {
            eprintln!("Qorvexa backend hot reload validation error: {error}; keeping the last active API handlers.");
            continue;
        }
        if !app.services.is_empty() {
            eprintln!("Qorvexa backend hot reload: declared external services are not supported by this HTTP host; keeping the last active API handlers.");
            continue;
        }
        match backend_state.write() {
            Ok(mut state) => {
                *state = (app.clone(), handlers_source);
                println!("Qorvexa backend hot reload: validated application and handlers activated without restarting the API listener.");
            }
            Err(_) => {
                eprintln!("Qorvexa backend hot reload failed: shared API state is unavailable.");
                continue;
            }
        }
        match build::build_browser_application(&app, &app_source_path, &output_dir, &runtime_dir)
            .and_then(|_| prepare_dev_reload(&output_dir)) {
            Ok(()) => {
                println!("Qorvexa live reload: rebuilt browser application after {} file change(s).", changed_paths.len());
                if let Some(parent) = app_source_path.parent() {
                    for route in &app.routes {
                        let path = parent.join(format!("{}.qvx", route.handler));
                        if !watched.contains(&path) {
                            stamps.insert(path.clone(), dev_file_stamp(&path));
                            watched.push(path);
                        }
                    }
                }
            }
            Err(error) => eprintln!("Qorvexa live reload build error: {error}; keeping last successful build."),
        }
    }
}

async fn wait_for_dev_shutdown(mut receiver: tokio::sync::watch::Receiver<bool>) {
    while !*receiver.borrow() {
        if receiver.changed().await.is_err() { break; }
    }
}

fn run_project_dev(
    project_path: &std::path::Path,
    web_address: &str,
    api_address: &str,
) -> Result<(), String> {
    let project = project::load_and_validate(project_path)?;
    if !project.target_plan.targets.iter().any(|target| target.name == "web" || target.name == "browser") {
        return Err("qorvexa dev requires the 'web' target in the project manifest".into());
    }
    if !project.target_plan.targets.iter().any(|target| target.name == "server") {
        return Err("qorvexa dev requires the 'server' target in the project manifest".into());
    }
    let handlers_path = project.manifest.handlers_source.as_ref()
        .ok_or_else(|| "qorvexa dev requires 'handlersSource' in the project manifest".to_string())?;
    let runtime_dir = project.manifest.runtime_dir.as_ref()
        .ok_or_else(|| "qorvexa dev requires a browser runtime directory".to_string())?;
    let root = project.manifest_path.parent()
        .ok_or_else(|| "project manifest has no parent directory".to_string())?;
    let output_dir = root.join(".qorvexa/dev-web");
    fs::create_dir_all(&output_dir)
        .map_err(|error| format!("cannot create development output '{}': {error}", output_dir.display()))?;
    let canonical_root = std::fs::canonicalize(root).map_err(|error| error.to_string())?;
    let canonical_output = std::fs::canonicalize(&output_dir)
        .map_err(|error| format!("cannot resolve development output: {error}"))?;
    if !canonical_output.starts_with(&canonical_root) {
        return Err("Qorvexa development output resolves outside the project directory".into());
    }

    let app_source = read_source(&project.manifest.app_source.to_string_lossy())?;
    let handlers_source = read_source(&handlers_path.to_string_lossy())?;
    let app = framework::parse_application_source(&app_source)
        .map_err(|error| format!("{}: framework application error: {error}", project.manifest.app_source.display()))?;
    let report = build::build_browser_application(
        &app, &project.manifest.app_source, &canonical_output, runtime_dir
    )?;
    prepare_dev_reload(&canonical_output)?;
    println!("Qorvexa development build ready: {}", project.manifest.name);
    println!("Web assets: {}", report.output_dir.display());
    println!("Frontend: http://{web_address}");
    println!("Backend:  http://{api_address}");
    println!("Live reload is active for app, page-component and browser-runtime changes.");
    println!("Backend handler and application changes are validated and hot-reloaded.");
    println!("Press Ctrl-C to stop both servers.");

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("cannot start Qorvexa Tokio runtime: {error}"))?;
    runtime.block_on(async move {
        let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
        let backend_state: server::ReloadableApplication =
            std::sync::Arc::new(std::sync::RwLock::new((app.clone(), handlers_source.clone())));
        let backend_address = api_address.to_owned();
        let backend_shutdown = wait_for_dev_shutdown(shutdown_rx.clone());
        let frontend_root = report.output_dir.clone();
        let watcher = watch_project_dev(
            project.manifest.app_source.clone(), handlers_path.to_path_buf(), runtime_dir.to_path_buf(),
            canonical_output.clone(), backend_state.clone(), shutdown_rx.clone()
        );
        let frontend_address = web_address.to_owned();
        let frontend_shutdown = wait_for_dev_shutdown(shutdown_rx);
        let backend = server::serve_async_with_reload(
            &backend_address, backend_state, backend_shutdown
        );
        let frontend = server::serve_static_async_with_shutdown(
            &frontend_address, &frontend_root, frontend_shutdown
        );
        let signal = async move {
            #[cfg(unix)]
            {
                use tokio::signal::unix::{signal, SignalKind};
                let mut terminate = signal(SignalKind::terminate())
                    .map_err(|error| format!("cannot register Qorvexa SIGTERM handler: {error}"))?;
                tokio::select! {
                    result = tokio::signal::ctrl_c() => {
                        result.map_err(|error| format!("Qorvexa Ctrl-C listener failed: {error}"))?;
                    }
                    _ = terminate.recv() => {}
                }
            }
            #[cfg(not(unix))]
            {
                tokio::signal::ctrl_c().await
                    .map_err(|error| format!("Qorvexa Ctrl-C listener failed: {error}"))?;
            }
            let _ = shutdown_tx.send(true);
            Ok::<(), String>(())
        };
        tokio::try_join!(backend, frontend, signal, watcher)?;
        Ok::<(), String>(())
    })?;
    runtime.shutdown_timeout(std::time::Duration::from_secs(1));
    Ok(())
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().collect();
    if args.len() == 2 && args[1] == "playground-stdin" {
        return run_playground_stdin();
    }

    if args.len() == 2 && (args[1] == "--version" || args[1] == "-V") {
        println!("Qorvexa {VERSION}");
        return Ok(());
    }

    if args.len() == 3 && ["pkg-check", "pkg-lock", "pkg-verify-lock"].contains(&args[1].as_str()) {
        let manifest = std::path::Path::new(&args[2]);
        let graph = match args[1].as_str() {
            "pkg-check" => package::check(manifest)?,
            "pkg-lock" => package::write_lockfile(manifest)?,
            "pkg-verify-lock" => package::verify_lockfile(manifest)?,
            _ => unreachable!(),
        };
        println!("Qorvexa package graph {}@{}: {} package(s)", graph.root.name, graph.root.version, graph.packages.len());
        for item in &graph.packages { println!("  {}@{} — {} direct dependency(ies)", item.name, item.version, item.dependencies.len()); }
        if args[1] == "pkg-lock" { println!("Lockfile written: {}", graph.lockfile_path.display()); }
        else if args[1] == "pkg-verify-lock" { println!("Lockfile verified: {}", graph.lockfile_path.display()); }
        else { println!("Package graph valid. No packages were downloaded or executed."); }
        return Ok(());
    }
    if args.len() == 3 && args[1] == "pkg-modules" {
        let (graph, modules) = package::load_modules(std::path::Path::new(&args[2]))?;
        println!("Qorvexa local modules for {}@{}: {}", graph.root.name, graph.root.version, modules.len());
        for module in &modules {
            println!("  {}@{} — {}", module.package_name, module.package_version, module.source_path.display());
            println!("    {} bytes parsed", module.source.len());
            println!("    functions: {}", if module.functions.is_empty() { "(none)".to_string() } else { module.functions.join(", ") });
            println!("    structures: {}", if module.structures.is_empty() { "(none)".to_string() } else { module.structures.join(", ") });
        }
        println!("Module sources were parsed and their public top-level declarations indexed. Use pkg-run or pkg-vm to validate and execute a package application.");
        return Ok(());
    }

    if args.len() == 3 && args[1] == "pkg-link" {
        let plan = package::link_modules(std::path::Path::new(&args[2]))?;
        println!("Qorvexa link plan for {}@{}", plan.root_name, plan.root_version);
        println!("Packages: {}", plan.packages.len());
        for item in &plan.packages { println!("  {}@{} imports direct dependencies: {}", item.name, item.version, if item.direct_dependencies.is_empty() { "(none)".to_string() } else { item.direct_dependencies.join(", ") }); }
        println!("Qualified symbols: {}", plan.symbols.len());
        for symbol in &plan.symbols {
            match symbol.kind.as_str() {
                "function" => println!("  function {}@{} -> {} ({} parameter(s))", symbol.package_name, symbol.package_version, symbol.qualified_name, symbol.parameter_count.unwrap_or(0)),
                "structure" => println!("  structure {}@{} -> {} (fields: {})", symbol.package_name, symbol.package_version, symbol.qualified_name, if symbol.fields.is_empty() { "(none)".to_string() } else { symbol.fields.join(", ") }),
                _ => println!("  {} {}@{} -> {}", symbol.kind, symbol.package_name, symbol.package_version, symbol.qualified_name),
            }
        }
        println!("Link plan validated. Use pkg-run to validate imports, check package types, and execute the root application.");
        return Ok(());
    }
    if args.len() == 3 && (args[1] == "pkg-run" || args[1] == "pkg-vm") {
        let manifest = std::path::Path::new(&args[2]);
        let (graph, modules) = package::load_modules(manifest)?;
        let root_source = graph.root.source_path.as_ref().ok_or_else(|| "root package manifest must declare a .qvx source entrypoint for package execution".to_string())?;
        let use_vm = args[1] == "pkg-vm";
        let mut runtime = Interpreter::new();
        if !use_vm {
            for module in &modules {
                if module.package_name != graph.root.name {
                    runtime.load_package_module_statements(&module.package_name, &module.declarations)
                        .map_err(|error| format!("{}: {}", module.source_path.display(), error.message))?;
                }
            }
        }
        let link_plan = package::link_loaded_modules(&graph, &modules)?;
        let source = read_source(root_source.to_str().ok_or_else(|| "root source path is not valid UTF-8".to_string())?)?;
        let tokens = Lexer::new(&source).scan_tokens().map_err(|error| format!("{}:{}:{}: {}", root_source.display(), error.line, error.column, error.message))?;
        let mut parser = Parser::new(tokens);
        let statements = parser.parse().map_err(|error| format!("{}:{}:{}: {}", root_source.display(), error.line, error.column, error.message))?;
        package::validate_imports(&link_plan, &statements, parser.imports())
            .map_err(|error| format!("{}: package validation failed: {error}", root_source.display()))?;

        // Package sources were lexed and parsed once by load_modules. Reuse the
        // retained AST and import aliases for execution, checking and linking.
        let package_declarations = modules.iter()
            .map(|module| (module.package_name.clone(), module.declarations.clone()))
            .collect::<Vec<_>>();
        let package_imports = modules.iter()
            .map(|module| (module.package_name.clone(), module.imports.clone()))
            .collect::<Vec<_>>();
        for ((package_name, declarations), (import_owner, imports)) in package_declarations.iter().zip(&package_imports) {
            if package_name != import_owner {
                return Err("internal package import metadata mismatch".into());
            }
            package::validate_package_imports(&link_plan, package_name, declarations, imports)
                .map_err(|error| format!("package '{package_name}': package validation failed: {error}"))?;
        }
        // Check every dependency module independently while exposing only the
        // already-validated package graph's qualified signatures to each checker.
        for (package_name, declarations) in &package_declarations {
            let mut package_checker = Checker::new();
            package_checker.register_package_modules(&package_declarations)
                .map_err(|error| format!("package '{package_name}': export registration failed: {}", error.message))?;
            package_checker.check(declarations)
                .map_err(|error| format!("package '{package_name}': semantic error: {}", error.message))?;
        }
        TypeChecker::check_package_modules(&package_declarations)
            .map_err(|error| format!("{}: package type error: {}", root_source.display(), error.message))?;

        let mut root_checker = Checker::new();
        root_checker.register_package_modules(&package_declarations)
            .map_err(|error| format!("{}: package export registration failed: {}", root_source.display(), error.message))?;
        root_checker.check(&statements)
            .map_err(|error| format!("{}: semantic error: {}", root_source.display(), error.message))?;

        let mut package_type_checker = TypeChecker::new();
        package_type_checker.register_package_modules(&package_declarations)
            .map_err(|error| format!("{}: package type registration failed: {}", root_source.display(), error.message))?;
        package_type_checker.check(&statements)
            .map_err(|error| format!("{}: type error: {}", root_source.display(), error.message))?;

        if use_vm {
            let program = package::lower_linked_program(&package_declarations, &statements)?;
            let output = Vm::new().run(&program).map_err(|error| {
                format!("bytecode VM error at instruction {}: {}", error.instruction, error.message)
            })?;
            for line in output { println!("{line}"); }
        } else {
            let output = runtime.run_with_modules(&statements).map_err(|error| error.message)?;
            for line in output { println!("{line}"); }
        }
        return Ok(());
    }
    if args.len() == 3 && args[1] == "new" {
        let project_dir = create_project_at(std::path::Path::new("."), &args[2])?;
        println!("Created Qorvexa project: {}", project_dir.display());
        println!("Next steps:");
        println!("  cd {}", args[2]);
        println!("  qorvexa pkg-check qorvexa.package.json");
        println!("  qorvexa pkg-run qorvexa.package.json");
        return Ok(());
    }

    if args.len() == 2 && args[1] == "stdlib" {
        println!("Qorvexa Standard Library — first-party native foundations");
        println!("  strings      Unicode-scalar string operations, split, trim, replace, repeat");
        println!("  math         checked integer arithmetic, gcd/lcm, factorial, powers, float helpers");
        println!("  collections  QxList, deterministic ordered QxMap and QxSet");
        println!("  time         validated UTC date/time and Unix timestamp conversion");
        println!("  encoding     hexadecimal byte encoding and decoding");
        println!("Source imports: std.math, std.strings and std.encoding. Collections and time are currently host-library APIs.");
        return Ok(());
    }

    if args.len() == 2 && args[1] == "framework" {
        println!("Qorvexa Framework — first-party full-stack application modules:");
        for module in framework::CORE_MODULES {
            println!("  {:<16} {:?} — {}", module.name, module.domain, module.purpose);
        }
        println!("Framework contracts are experimental; platform services and backends are implemented incrementally.");
        return Ok(());
    }
    if args.len() == 2 && args[1] == "ui-library" {
        println!("Qorvexa standard UI component library:");
        for item in ui_library::standard_components() {
            let props = item.props.iter().map(|prop| format!("{}: {:?}", prop.name, prop.value_type)).collect::<Vec<_>>().join(", ");
            println!("  {}({}) slots: {}", item.name, props, item.slots.join(", "));
        }
        return Ok(());
    }
    if args.len() == 5 && args[1] == "ui-event" {
        let path = args[2].as_str();
        let element_index = args[3].parse::<usize>()
            .map_err(|_| "UI element index must be a non-negative integer".to_string())?;
        let event = match args[4].as_str() {
            "click" => qx_ui::QxEventKind::Activate,
            "input" => qx_ui::QxEventKind::Input,
            "change" => qx_ui::QxEventKind::Change,
            "submit" => qx_ui::QxEventKind::Submit,
            other => return Err(format!("unsupported UI event '{other}'")),
        };
        let source = read_source(path)?;
        let component = ui_dsl::parse_component_source(&source)
            .map_err(|error| format!("{path}:{}:{}: {}", error.line, error.column, error.message))?;
        let document = qx_ui::lower_component(&component);
        let mut runtime = qx_ui::QxUiRuntime::new(document)
            .map_err(|error| format!("{path}: UI runtime error: {error}"))?;
        let applied = runtime.dispatch(element_index, event)
            .map_err(|error| format!("{path}: UI event error: {error}"))?;
        let resolved = runtime.resolved_document()
            .map_err(|error| format!("{path}: UI binding error: {error}"))?;
        println!("Component: {}", runtime.component_name());
        println!("Event operations applied: {applied}");
        println!("Resolved Qorvexa UI tree:");
        println!("{resolved:#?}");
        return Ok(());
    }


    if args.len() == 6 && args[1] == "ui-render-ppm" {
        let source_path = args[2].as_str();
        let output_path = args[3].as_str();
        let width = args[4].parse::<u32>()
            .map_err(|_| "UI render width must be an integer from 1 to 4096".to_string())?;
        let height = args[5].parse::<u32>()
            .map_err(|_| "UI render height must be an integer from 1 to 4096".to_string())?;
        if width == 0 || height == 0 || width > 4096 || height > 4096 {
            return Err("UI render dimensions must be between 1 and 4096 pixels".into());
        }
        let source = read_source(source_path)?;
        let component = ui_dsl::parse_component_source(&source)
            .map_err(|error| format!("{source_path}:{}:{}: {}", error.line, error.column, error.message))?;
        let document = qx_ui::lower_component(&component);
        let runtime = qx_ui::QxUiRuntime::new(document)
            .map_err(|error| format!("{source_path}: UI runtime error: {error}"))?;
        let resolved = runtime.resolved_document()
            .map_err(|error| format!("{source_path}: UI binding error: {error}"))?;
        let viewport = qx_ui::QxRect {
            x: 0.0, y: 0.0, width: width as f32, height: height as f32,
        };
        let layout = qx_ui::layout_document(&resolved, viewport)
            .map_err(|error| format!("{source_path}: layout error: {error}"))?;
        let frame = qx_ui::build_render_frame(&resolved, &layout)
            .map_err(|error| format!("{source_path}: render frame error: {error}"))?;
        let mut renderer = qx_raster::QxRasterRenderer::default();
        qx_raster::QxRenderBackend::submit_frame(&mut renderer, &frame)
            .map_err(|error| format!("{source_path}: raster render error: {error}"))?;
        let image = renderer.image()
            .ok_or_else(|| "Qorvexa renderer did not produce an image".to_string())?;
        let ppm = image.to_ppm()?;
        fs::write(output_path, ppm)
            .map_err(|error| format!("cannot write rendered image {output_path}: {error}"))?;
        println!("Rendered {} ({}x{}) to {output_path}", runtime.component_name(), width, height);
        return Ok(());
    }

    if args.len() == 3 && args[1] == "target-plan" {
        let requested = args[2].split(',').map(str::trim).collect::<Vec<_>>();
        let plan = target::plan_targets(&requested)?;
        println!("Qorvexa universal build plan");
        println!("Shared Qorvexa source: {}", if plan.shared_qorvexa_source { "yes" } else { "no" });
        println!("Platform SDK adapters required: {}", if plan.platform_adapters_required { "yes" } else { "no" });
        for descriptor in plan.targets {
            println!("  {} — {:?}: {}", descriptor.name, descriptor.support, descriptor.backend_note);
            println!("    outputs: {}", descriptor.intended_outputs.join(", "));
        }
        if plan.has_planned_targets() {
            println!("Plan status: valid selection; one or more requested target backends are still planned, not buildable yet.");
        } else if plan.has_experimental_targets() {
            println!("Plan status: valid selection; requested backends are experimental and require validation.");
        } else {
            println!("Plan status: all selected backends are marked supported.");
        }
        return Ok(());
    }

    if args.len() == 4 && args[1] == "project-build-web" {
        let project_path = std::path::Path::new(&args[2]);
        let output_dir = std::path::Path::new(&args[3]);
        let project = project::load_and_validate(project_path)?;
        if !project.target_plan.targets.iter().any(|target| target.name == "web" || target.name == "browser") {
            return Err("project-build-web requires the 'web' target in the project manifest".into());
        }
        let runtime_dir = project.manifest.runtime_dir.as_ref()
            .ok_or_else(|| "web target has no configured browser runtime directory".to_string())?;
        let app_source = read_source(&project.manifest.app_source.to_string_lossy())?;
        let app = framework::parse_application_source(&app_source)
            .map_err(|error| format!("{}: application declaration: {error}", project.manifest.app_source.display()))?;
        let report = build::build_browser_application(
            &app,
            &project.manifest.app_source,
            output_dir,
            runtime_dir,
        )?;
        println!("Qorvexa manifest-driven web build complete: {}", project.manifest.name);
        println!("Application: {}", report.application);
        println!("Pages: {}; routes: {}", report.page_count, report.route_count);
        println!("Entry: {}", report.output_dir.join("index.html").display());
        println!("Output: {}", report.output_dir.display());
        for file in report.files { println!("  {}", file.display()); }
        println!("Note: this is the experimental Qorvexa browser target; other selected targets are not built by this command.");
        return Ok(());
    }

    if args.len() == 3 && args[1] == "project-check" {
        let project_path = std::path::Path::new(&args[2]);
        let project = project::load_and_validate(project_path)?;
        println!("Qorvexa project check OK: {}", project.manifest.name);
        println!("Version: {}", project.manifest.version);
        println!("Application: {}", project.application_name);
        println!("Routes: {}", project.route_count);
        println!("Shared source: yes");
        println!("App source: {}", project.manifest.app_source.display());
        if let Some(path) = &project.manifest.handlers_source {
            println!("Backend handlers: {}", path.display());
        } else {
            println!("Backend handlers: not configured");
        }
        if let Some(runtime_dir) = &project.manifest.runtime_dir {
            println!("Runtime directory: {}", runtime_dir.display());
        } else {
            println!("Runtime directory: not required for selected targets");
        }
        println!("Targets:");
        for target in &project.target_plan.targets {
            println!("  {} — {:?} — {}", target.name, target.support, target.intended_outputs.join(", "));
        }
        if project.target_plan.has_planned_targets() {
            println!("Build status: manifest is valid; one or more selected platform backends are planned, not yet buildable.");
        } else if project.target_plan.has_experimental_targets() {
            println!("Build status: manifest is valid; selected backends are experimental.");
        } else {
            println!("Build status: all selected backends are marked supported.");
        }
        return Ok(());
    }

    if args.len() == 2 && args[1] == "targets" {
        println!("Qorvexa compilation targets and implementation maturity:");
        for target in target::TARGETS {
            println!("  {:<10} {:?} — {}", target.name, target.support, target.intended_outputs.join(", "));
        }
        return Ok(());
    }

    if (args.len() >= 3 && args.len() <= 5 && args[1] == "dev") {
        let project_path = std::path::Path::new(&args[2]);
        let web_address = args.get(3).map(String::as_str).unwrap_or("127.0.0.1:4173");
        let api_address = args.get(4).map(String::as_str).unwrap_or("127.0.0.1:3000");
        return run_project_dev(project_path, web_address, api_address);
    }

    if (args.len() == 3 || args.len() == 4) && args[1] == "project-serve" {
        let project_path = std::path::Path::new(&args[2]);
        let address = args.get(3).map(String::as_str).unwrap_or("127.0.0.1:3000");
        let project = project::load_and_validate(project_path)?;
        if !project.target_plan.targets.iter().any(|target| target.name == "server") {
            return Err("project-serve requires the 'server' target in the project manifest".into());
        }
        let handlers_path = project.manifest.handlers_source.as_ref()
            .ok_or_else(|| "project-serve requires 'handlersSource' in the project manifest".to_string())?;
        let app_source = read_source(&project.manifest.app_source.to_string_lossy())?;
        let handlers_source = read_source(&handlers_path.to_string_lossy())?;
        let app = framework::parse_application_source(&app_source)
            .map_err(|error| format!("{}: framework application error: {error}", project.manifest.app_source.display()))?;
        println!("Starting Qorvexa project backend: {}", project.manifest.name);
        println!("Application: {}; routes: {}", project.application_name, project.route_count);
        println!("Listening on {address} (experimental HTTP host; loopback is the default)");
        return run_http_server(address, &app, &handlers_source);
    }

    if (args.len() == 4 || args.len() == 5) && args[1] == "serve" {
        let app_path = args[2].as_str();
        let handlers_path = args[3].as_str();
        let address = args.get(4).map(String::as_str).unwrap_or("127.0.0.1:3000");
        let app_source = read_source(app_path)?;
        let handlers_source = read_source(handlers_path)?;
        let app = framework::parse_application_source(&app_source)
            .map_err(|error| format!("{app_path}: framework application error: {error}"))?;
        return run_http_server(address, &app, &handlers_source);
    }

    if (args.len() == 6 || args.len() == 7) && args[1] == "app-exec" {
        let app_path = args[2].as_str();
        let handlers_path = args[3].as_str();
        let method = framework::HttpMethod::parse(&args[4])
            .map_err(|error| error.to_string())?;
        let route_path = args[5].as_str();
        let app_source = read_source(app_path)?;
        let handlers_source = read_source(handlers_path)?;
        let app = framework::parse_application_source(&app_source)
            .map_err(|error| format!("{app_path}: framework application error: {error}"))?;
        let mut request = framework::HttpRequest::new(method, route_path);
        if let Some(body) = args.get(6) { request.body = body.clone(); }
        let response = framework::execute_application_request(&app, &handlers_source, &request)
            .map_err(|error| format!("framework request execution failed: {error}"))?;
        println!("HTTP/1.1 {}", response.status);
        for (name, value) in response.headers { println!("{name}: {value}"); }
        println!();
        print!("{}", response.body);
        return Ok(());
    }

    if args.len() == 5 && args[1] == "app-route" {
        let path = args[2].as_str();
        let method = framework::HttpMethod::parse(&args[3])
            .map_err(|error| error.to_string())?;
        let route_path = args[4].as_str();
        let source = read_source(path)?;
        let app = framework::parse_application_source(&source)
            .map_err(|error| format!("{path}: framework application error: {error}"))?;
        match app.resolve_route(method, route_path) {
            Ok(route) => {
                println!("{} {} => {}", route.method.as_str(), route.path, route.handler);
                Ok(())
            }
            Err(error) => Err(format!("{} {}: {}", method.as_str(), route_path, error)),
        }?;
        return Ok(());
    }

    if (args.len() == 4 || args.len() == 5) && (args[1] == "build-browser" || args[1] == "build-web") {
        let app_path = args[2].as_str();
        let output_dir = std::path::Path::new(&args[3]);
        let runtime_dir = args.get(4).map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("website/runtime"));
        let app_source = read_source(app_path)?;
        let app = framework::parse_application_source(&app_source)
            .map_err(|error| format!("{app_path}: framework application error: {error}"))?;
        let report = build::build_browser_application(&app, std::path::Path::new(app_path), output_dir, &runtime_dir)?;
        println!("Qorvexa browser build complete: {}", report.application);
        println!("Pages: {}; routes: {}", report.page_count, report.route_count);
        println!("Entry: {}", report.output_dir.join("index.html").display());
        println!("Output: {}", report.output_dir.display());
        for file in report.files { println!("  {}", file.display()); }
        return Ok(());
    }

    if args.len() == 4 && args[1] == "build" {
        let app_path = args[2].as_str();
        let output_dir = std::path::Path::new(&args[3]);
        let app_source = read_source(app_path)?;
        let app = framework::parse_application_source(&app_source)
            .map_err(|error| format!("{app_path}: framework application error: {error}"))?;
        let report = build::build_application(&app, std::path::Path::new(app_path), output_dir)?;
        println!("Qorvexa build complete: {}", report.application);
        println!("Pages: {}; routes: {}", report.page_count, report.route_count);
        println!("Output: {}", report.output_dir.display());
        for file in report.files { println!("  {}", file.display()); }
        return Ok(());
    }

    if args.len() == 4 && args[1] == "app-check" {
        let app_path = args[2].as_str();
        let handlers_path = args[3].as_str();
        let app_source = read_source(app_path)?;
        let handlers_source = read_source(handlers_path)?;
        let app = framework::parse_application_source(&app_source)
            .map_err(|error| format!("{app_path}: framework application error: {error}"))?;
        framework::validate_application_handlers(&app, &handlers_source)
            .map_err(|error| format!("{handlers_path}: framework handler error: {error}"))?;
        println!("{}", framework::describe_application(&app));
        println!("Application and route handlers check OK: {app_path} + {handlers_path}");
        return Ok(());
    }

    if args.len() != 3 {
        usage(args.first().map(String::as_str).unwrap_or("qorvexa"));
        return Err("invalid command".into());
    }

    let command = args[1].as_str();
    let path = args[2].as_str();
    let source = read_source(path)?;

    if command == "playground-run" {
        let limits = interpreter::ExecutionLimits {
            max_steps: 50_000,
            max_call_depth: 32,
            max_output_bytes: 64 * 1024,
        };
        let result = playground::run_source(&source, limits);
        println!("{}", result.to_json());
        if result.success {
            return Ok(());
        }
        return Err("playground execution failed; see JSON diagnostic on stdout".into());
    }

    if command == "app-check" {
        let app = framework::parse_application_source(&source)
            .map_err(|error| format!("{path}: framework application error: {error}"))?;
        println!("{}", framework::describe_application(&app));
        println!("Application declaration check OK: {path}");
        return Ok(());
    }

    if command == "ui-check" || command == "ui-tree" || command == "ui-html" || command == "ui-css" || command == "ui-css-dark" || command == "ui-manifest" || command == "page-manifest" {
        let component = ui_compile::compile_component_source(&source)
            .map_err(|error| format!("{path}: component compilation error: {error}"))?;
        if command == "ui-tree" || command == "ui-manifest" || command == "page-manifest" {
            let document = qx_ui::lower_component(&ui_dsl::parse_component_source(&source)
                .map_err(|error| format!("{path}:{}:{}: {}", error.line, error.column, error.message))?);
            if command == "ui-manifest" || command == "page-manifest" {
                let manifest = qx_ui::document_to_json(&document)
                    .map_err(|error| format!("{path}: manifest export error: {error}"))?;
                println!("{manifest}");
            } else {
                println!("{document:#?}");
            }
        } else if command == "ui-css" || command == "ui-css-dark" {
            let css = ui_compile::component_stylesheet(command == "ui-css-dark")
                .map_err(|error| format!("{path}: stylesheet generation error: {error}"))?;
            println!("{css}");
        } else if command == "ui-html" {
            let html = component.render_html()
                .map_err(|error| format!("{path}: component rendering error: {error}"))?;
            println!("{html}");
        } else {
            println!("UI component check OK: {} ({path})", component.name());
        }
        return Ok(());
    }

    // Security scanners consume arbitrary source/log text; do not force it
    // through the Qorvexa lexer before scanning.
    let tokens = if command == "security" || command == "trace" || command == "security-json" || command == "trace-json" {
        Vec::new()
    } else {
        let mut lexer = Lexer::new(&source);
        lexer.scan_tokens().map_err(|error| format!(
            "{path}:{}:{}: lexical error: {}", error.line, error.column, error.message
        ))?
    };

    match command {
        "trace-json" => {
            let findings = security::scan_trace(&source);
            println!("{}", findings_json("qorvexa-trace", path, &findings));
            Ok(())
        }
        "security-json" => {
            let findings = security::scan(&source);
            println!("{}", findings_json("qorvexa-security", path, &findings));
            if findings.iter().any(|finding| finding.severity == security::Severity::High) {
                Err("high-severity security findings detected (JSON report emitted to stdout)".into())
            } else {
                Ok(())
            }
        }
        "trace" => {
            let findings = security::scan_trace(&source);
            if findings.is_empty() {
                println!("Trace scan: no supported indicators detected in {path}");
                println!("Note: heuristic triage only; absence of findings does not mean the system is secure.");
                return Ok(());
            }
            println!("Qorvexa Defensive Trace Triage — {path}");
            for finding in &findings {
                println!("{} {} line {}: {}", finding.severity.as_str(), finding.rule, finding.line, finding.message);
                println!("  Next step: {}", finding.remediation);
            }
            println!("{} finding(s). Validate each result against surrounding logs and telemetry.", findings.len());
            Ok(())
        }
        "security" => {
            let findings = security::scan(&source);
            if findings.is_empty() {
                println!("Security scan: no known patterns detected in {path}");
                println!("Note: heuristic scan only; this is not proof that the file is secure.");
                return Ok(());
            }
            println!("Qorvexa Security Scan — {path}");
            for finding in &findings {
                println!("{} {} line {}: {}", finding.severity.as_str(), finding.rule, finding.line, finding.message);
                println!("  Fix: {}", finding.remediation);
            }
            println!("{} finding(s). Heuristic results require human review.", findings.len());
            if findings.iter().any(|finding| finding.severity == security::Severity::High) {
                Err("high-severity security findings detected".into())
            } else {
                Ok(())
            }
        }
        "lex" => {
            for token in tokens {
                println!("{}:{}\t{:?}", token.line, token.column, token.kind);
            }
            Ok(())
        }
        "check" => {
            let statements = Parser::new(tokens).parse().map_err(|error| format!(
                "{path}:{}:{}: syntax error: {}", error.line, error.column, error.message
            ))?;
            Checker::new().check(&statements).map_err(|error| format!(
                "{path}: semantic error: {}", error.message
            ))?;
            TypeChecker::new().check(&statements).map_err(|error| format!(
                "{path}: type error: {}", error.message
            ))?;
            println!("Check OK: {path}");
            Ok(())
        }
        "ir" => {
            let statements = Parser::new(tokens).parse().map_err(|error| format!(
                "{path}:{}:{}: syntax error: {}", error.line, error.column, error.message
            ))?;
            Checker::new().check(&statements).map_err(|error| format!(
                "{path}: semantic error: {}", error.message
            ))?;
            TypeChecker::new().check(&statements).map_err(|error| format!(
                "{path}: type error: {}", error.message
            ))?;
            let instructions = Lowerer::new().lower(&statements).map_err(|error| format!(
                "{path}: IR lowering error: {}", error.message
            ))?;
            validate(&instructions).map_err(|error| format!(
                "{path}: IR validation error at instruction {}: {}", error.instruction, error.message
            ))?;
            for (index, instruction) in instructions.iter().enumerate() {
                println!("{index:04}  {instruction}");
            }
            Ok(())
        }
        "vm" => {
            let statements = Parser::new(tokens).parse().map_err(|error| format!(
                "{path}:{}:{}: syntax error: {}", error.line, error.column, error.message
            ))?;
            Checker::new().check(&statements).map_err(|error| format!(
                "{path}: semantic error: {}", error.message
            ))?;
            TypeChecker::new().check(&statements).map_err(|error| format!(
                "{path}: type error: {}", error.message
            ))?;
            let instructions = Lowerer::new().lower(&statements).map_err(|error| format!(
                "{path}: IR lowering error: {}", error.message
            ))?;
            validate(&instructions).map_err(|error| format!(
                "{path}: IR validation error at instruction {}: {}", error.instruction, error.message
            ))?;
            let mut vm = Vm::new();
            let output = vm.run(&instructions).map_err(|error| format!(
                "{path}: VM runtime error at instruction {}: {}", error.instruction, error.message
            ))?;
            for line in output { println!("{line}"); }
            Ok(())
        }
        "run" => {
            let statements = Parser::new(tokens).parse().map_err(|error| format!(
                "{path}:{}:{}: syntax error: {}", error.line, error.column, error.message
            ))?;
            Checker::new().check(&statements).map_err(|error| format!(
                "{path}: semantic error: {}", error.message
            ))?;
            TypeChecker::new().check(&statements).map_err(|error| format!(
                "{path}: type error: {}", error.message
            ))?;
            let mut interpreter = Interpreter::new();
            let output = interpreter.run(&statements).map_err(|error| format!("{path}: runtime error: {}", error.message))?;
            for line in output { println!("{line}"); }
            Ok(())
        }
        _ => {
            usage(args.first().map(String::as_str).unwrap_or("qorvexa"));
            Err(format!("unknown command '{command}'"))
        }
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}
