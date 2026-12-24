//! Reproducible application bundle generation for Qorvexa UI applications.
//!
//! The current builder compiles each declared route handler from a sibling
//! .qvx component source file and emits typed page manifests plus a route
//! manifest. Platform hosting/runtime packaging remains a separate backend.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::{framework, qx_ui, ui_compile, ui_dsl};

/// Browser adapters are shipped with the compiler, not copied into every
/// application repository. They are generated target assets; application
/// authors continue to write Qorvexa source (.qvx).
const EMBEDDED_BROWSER_RUNTIME: &[(&str, &str)] = &[
    ("qorvexa-web.js", include_str!("../website/runtime/qorvexa-web.js")),
    ("qorvexa-web.css", include_str!("../website/runtime/qorvexa-web.css")),
    ("qorvexa-navigation.js", include_str!("../website/runtime/qorvexa-navigation.js")),
    ("qorvexa-pages.js", include_str!("../website/runtime/qorvexa-pages.js")),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildReport {
    pub application: String,
    pub output_dir: PathBuf,
    pub page_count: usize,
    pub route_count: usize,
    pub files: Vec<PathBuf>,
}

fn write_atomic(path: &Path, contents: &str) -> Result<(), String> {
    let parent = path.parent().ok_or_else(|| format!("output path '{}' has no parent", path.display()))?;
    fs::create_dir_all(parent).map_err(|error| format!("cannot create '{}': {error}", parent.display()))?;
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".tmp");
    let temporary = PathBuf::from(temporary);
    fs::write(&temporary, contents).map_err(|error| format!("cannot write '{}': {error}", temporary.display()))?;
    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(format!("cannot finalize '{}': {error}", path.display()));
    }
    Ok(())
}

/// Compile an application declaration and every route's sibling UI component
/// into a deterministic, host-neutral bundle directory.
pub fn build_application(
    app: &framework::ApplicationDefinition,
    app_source_path: &Path,
    output_dir: &Path,
) -> Result<BuildReport, String> {
    app.validate().map_err(|error| error.to_string())?;
    let source_dir = app_source_path.parent().unwrap_or_else(|| Path::new("."));
    let pages_dir = output_dir.join("pages");
    fs::create_dir_all(&pages_dir).map_err(|error| format!("cannot create '{}': {error}", pages_dir.display()))?;

    let mut seen_pages = HashSet::new();
    let mut routes = Vec::new();
    let mut files = Vec::new();

    let mut api_routes = Vec::new();
    for route in &app.routes {
        if is_api_route_path(&route.path) {
            api_routes.push(serde_json::json!({
                "method": route.method.as_str(),
                "path": route.path,
                "handler": route.handler,
            }));
            continue;
        }
        routes.push(serde_json::json!({
            "method": route.method.as_str(),
            "path": route.path,
            "page": route.handler,
        }));
        if !seen_pages.insert(route.handler.clone()) { continue; }

        let source_path = source_dir.join(format!("{}.qvx", route.handler));
        let source = fs::read_to_string(&source_path)
            .map_err(|error| format!("cannot read route component '{}': {error}", source_path.display()))?;
        ui_compile::compile_component_source(&source)
            .map_err(|error| format!("{}: component compilation failed: {error}", source_path.display()))?;
        let component = ui_dsl::parse_component_source(&source)
            .map_err(|error| format!("{}:{}:{}: {}", source_path.display(), error.line, error.column, error.message))?;
        let document = qx_ui::lower_component(&component);
        let manifest = qx_ui::document_to_json(&document)
            .map_err(|error| format!("{}: manifest export failed: {error}", source_path.display()))?;
        let manifest_path = pages_dir.join(format!("{}.manifest.json", route.handler));
        write_atomic(&manifest_path, &manifest)?;
        files.push(manifest_path);
    }

    let page_route_count = routes.len();
    let api_route_count = api_routes.len();
    let routes_manifest = serde_json::json!({
        "schemaVersion": 1,
        "application": app.name,
        "routes": &routes,
        "apiRoutes": &api_routes,
    });
    let routes_path = output_dir.join("routes.json");
    write_atomic(&routes_path, &serde_json::to_string_pretty(&routes_manifest).map_err(|error| error.to_string())?)?;
    files.push(routes_path);

    let relative_files = files.iter().map(|path| {
        path.strip_prefix(output_dir).unwrap_or(path).to_string_lossy().replace('\\', "/")
    }).collect::<Vec<_>>();
    let build_manifest = serde_json::json!({
        "schemaVersion": 1,
        "builder": "qorvexa",
        "sourceLanguage": "Qorvexa",
        "sourceExtension": ".qvx",
        "application": app.name,
        "source": app_source_path.to_string_lossy(),
        "artifacts": relative_files,
        "pageCount": seen_pages.len(),
        "routeCount": page_route_count,
        "apiRouteCount": api_route_count,
    });
    let build_path = output_dir.join("build.json");
    write_atomic(&build_path, &serde_json::to_string_pretty(&build_manifest).map_err(|error| error.to_string())?)?;
    files.push(build_path);

    Ok(BuildReport {
        application: app.name.clone(),
        output_dir: output_dir.to_path_buf(),
        page_count: seen_pages.len(),
        route_count: page_route_count,
        files,
    })
}

fn is_api_route_path(path: &str) -> bool {
    path == "/api" || path.starts_with("/api/")
}

fn html_escape(value: &str) -> String {
    value.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
        .replace('"', "&quot;").replace('\'', "&#39;")
}

/// Package a compiled Qorvexa application as a static browser application.
/// The output is host-neutral static assets; route fallback configuration is
/// emitted for common static hosts.
/// Package a compiled Qorvexa application as a static browser application.
/// The runtime is embedded in the compiler by default, so application
/// repositories do not need to contain handwritten JavaScript runtime files.
/// An explicit runtime directory remains available for framework developers
/// who intentionally need to override the bundled browser adapter.
pub fn build_browser_application(
    app: &framework::ApplicationDefinition,
    app_source_path: &Path,
    output_dir: &Path,
    runtime_dir: &Path,
) -> Result<BuildReport, String> {
    build_browser_application_with_runtime(app, app_source_path, output_dir, Some(runtime_dir))
}

/// Build with the compiler-bundled browser runtime or an explicit developer override.
pub fn build_browser_application_with_runtime(
    app: &framework::ApplicationDefinition,
    app_source_path: &Path,
    output_dir: &Path,
    runtime_dir: Option<&Path>,
) -> Result<BuildReport, String> {
    let mut report = build_application(app, app_source_path, output_dir)?;
    let runtime_out = output_dir.join("runtime");
    fs::create_dir_all(&runtime_out).map_err(|error| format!("cannot create '{}': {error}", runtime_out.display()))?;
    for (name, embedded_contents) in EMBEDDED_BROWSER_RUNTIME {
        let destination = runtime_out.join(name);
        if let Some(runtime_dir) = runtime_dir {
            let source = runtime_dir.join(name);
            fs::copy(&source, &destination)
                .map_err(|error| format!("cannot copy browser runtime '{}': {error}", source.display()))?;
        } else {
            write_atomic(&destination, embedded_contents)?;
        }
        report.files.push(destination);
    }

    let mut page_map = serde_json::Map::new();
    for route in &app.routes {
        if is_api_route_path(&route.path) { continue; }
        page_map.insert(route.handler.clone(), serde_json::Value::String(format!("/pages/{}.manifest.json", route.handler)));
    }
    let page_map_json = serde_json::to_string(&page_map).map_err(|error| error.to_string())?;
    let title = html_escape(&app.name);
    let index = format!(r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="theme-color" content="#090d18">
<meta name="generator" content="Qorvexa compiler">
        assert!(index.contains("name=\"qorvexa-source-language\" content=\"Qorvexa\""));
<title>{title}</title>
<link rel="stylesheet" href="/runtime/qorvexa-web.css">
</head>
<body>
<main id="qorvexa-app" data-qvx-page-host aria-live="polite"></main>
<script type="application/json" data-qvx-routes="/routes.json"></script>
<script type="application/json" data-qvx-page-map>{page_map_json}</script>
<script src="/runtime/qorvexa-web.js" defer></script>
<script src="/runtime/qorvexa-pages.js" defer></script>
<script src="/runtime/qorvexa-navigation.js" defer></script>
</body>
</html>
"##);
    let index_path = output_dir.join("index.html");
    write_atomic(&index_path, &index)?;
    report.files.push(index_path);

    let netlify = "[[redirects]]\n  from = \"/*\"\n  to = \"/index.html\"\n  status = 200\n";
    let netlify_path = output_dir.join("netlify.toml");
    write_atomic(&netlify_path, netlify)?;
    report.files.push(netlify_path);

    let vercel = serde_json::json!({
        "rewrites": [{ "source": "/(.*)", "destination": "/index.html" }]
    });
    let vercel_path = output_dir.join("vercel.json");
    write_atomic(&vercel_path, &serde_json::to_string_pretty(&vercel).map_err(|error| error.to_string())?)?;
    report.files.push(vercel_path);

    let browser_manifest = serde_json::json!({
        "schemaVersion": 1,
        "target": "browser",
        "sourceLanguage": "Qorvexa",
        "application": app.name,
        "entry": "index.html",
        "routeManifest": "routes.json",
        "pageDirectory": "pages/",
        "runtimeDirectory": "runtime/",
        "runtimeSource": if runtime_dir.is_some() { "project-override" } else { "compiler-embedded" },
        "historyFallback": ["netlify.toml", "vercel.json"],
    });
    let target_path = output_dir.join("browser.json");
    write_atomic(&target_path, &serde_json::to_string_pretty(&browser_manifest).map_err(|error| error.to_string())?)?;
    report.files.push(target_path);
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn academy_bundle_contains_compiled_pages_routes_and_build_metadata() {
        let app_path = Path::new("website/qorvexa/academy_app.qvx");
        let source = fs::read_to_string(app_path).unwrap();
        let app = framework::parse_application_source(&source).unwrap();
        let output = std::env::temp_dir().join(format!("qorvexa-build-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&output);
        let report = build_application(&app, app_path, &output).unwrap();
        assert_eq!(report.page_count, 3);
        assert_eq!(report.route_count, 3);
        let routes: serde_json::Value = serde_json::from_str(&fs::read_to_string(output.join("routes.json")).unwrap()).unwrap();
        assert_eq!(routes["application"], "QorvexaAcademy");
        assert_eq!(routes["routes"].as_array().unwrap().len(), 3);
        assert_eq!(routes["apiRoutes"].as_array().unwrap().len(), 0);
        let home: serde_json::Value = serde_json::from_str(&fs::read_to_string(output.join("pages/academy_home.manifest.json")).unwrap()).unwrap();
        assert_eq!(home["component"], "AcademyHome");
        let metadata: serde_json::Value = serde_json::from_str(&fs::read_to_string(output.join("build.json")).unwrap()).unwrap();
        assert_eq!(metadata["pageCount"], 3);
        let _ = fs::remove_dir_all(output);
    }

    #[test]
    fn browser_target_contains_entry_runtime_page_map_and_host_fallback() {
        let app_path = Path::new("website/qorvexa/academy_app.qvx");
        let source = fs::read_to_string(app_path).unwrap();
        let app = framework::parse_application_source(&source).unwrap();
        let output = std::env::temp_dir().join(format!("qorvexa-browser-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&output);
        let report = build_browser_application(&app, app_path, &output, Path::new("website/runtime")).unwrap();
        assert_eq!(report.page_count, 3);
        let index = fs::read_to_string(output.join("index.html")).unwrap();
        assert!(index.contains("data-qvx-routes=\"/routes.json\""));
        assert!(index.contains("\"academy_home\":\"/pages/academy_home.manifest.json\""));
        assert!(output.join("runtime/qorvexa-web.js").is_file());
        assert!(output.join("runtime/qorvexa-navigation.js").is_file());
        assert!(output.join("runtime/qorvexa-pages.js").is_file());
        assert!(output.join("runtime/qorvexa-web.css").is_file());
        assert!(fs::read_to_string(output.join("netlify.toml")).unwrap().contains("status = 200"));
        assert!(fs::read_to_string(output.join("vercel.json")).unwrap().contains("/index.html"));
        let target: serde_json::Value = serde_json::from_str(&fs::read_to_string(output.join("browser.json")).unwrap()).unwrap();
        assert_eq!(target["target"], "browser");
        let _ = fs::remove_dir_all(output);
    }

    #[test]
    fn web_build_uses_compiler_embedded_runtime_without_project_javascript_files() {
        let app_path = Path::new("website/qorvexa/academy_app.qvx");
        let source = fs::read_to_string(app_path).unwrap();
        let app = framework::parse_application_source(&source).unwrap();
        let output = std::env::temp_dir().join(format!("qorvexa-embedded-runtime-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&output);
        let report = build_browser_application_with_runtime(&app, app_path, &output, None).unwrap();
        assert_eq!(report.page_count, 3);
        assert_eq!(report.route_count, 3);

        let index = fs::read_to_string(output.join("index.html")).unwrap();
        assert!(index.contains("name=\"qorvexa-source-language\" content=\"Qorvexa\""));
        for name in ["qorvexa-web.js", "qorvexa-web.css", "qorvexa-navigation.js", "qorvexa-pages.js"] {
            assert!(output.join("runtime").join(name).is_file(), "missing bundled runtime asset {name}");
        }

        let metadata: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(output.join("browser.json")).unwrap()
        ).unwrap();
        assert_eq!(metadata["sourceLanguage"], "Qorvexa");
        assert_eq!(metadata["runtimeSource"], "compiler-embedded");
        let _ = fs::remove_dir_all(output);
    }

    #[test]
    fn web_build_separates_api_handlers_from_browser_page_components() {
        let base = std::env::temp_dir().join(format!("qorvexa-api-page-separation-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let source_dir = base.join("src");
        fs::create_dir_all(&source_dir).unwrap();

        let app_source = r#"application Mixed {
    route GET "/" => home
    route GET "/api/health" => health
}"#;
        let app_path = source_dir.join("app.qvx");
        fs::write(&app_path, app_source).unwrap();
        fs::write(
            source_dir.join("home.qvx"),
            "component Home { surface { text(\"Welcome\") } }",
        ).unwrap();
        fs::write(
            source_dir.join("health.qvx"),
            "fn health(request) { return \"ok\" }",
        ).unwrap();

        let app = framework::parse_application_source(app_source).unwrap();
        let output = base.join("dist");
        let report = build_application(&app, &app_path, &output).unwrap();
        assert_eq!(report.page_count, 1);
        assert_eq!(report.route_count, 1);
        assert!(output.join("pages/home.manifest.json").is_file());
        assert!(!output.join("pages/health.manifest.json").exists());

        let routes: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(output.join("routes.json")).unwrap()
        ).unwrap();
        assert_eq!(routes["routes"].as_array().unwrap().len(), 1);
        assert_eq!(routes["apiRoutes"].as_array().unwrap().len(), 1);
        assert_eq!(routes["apiRoutes"][0]["path"], "/api/health");

        let metadata: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(output.join("build.json")).unwrap()
        ).unwrap();
        assert_eq!(metadata["routeCount"], 1);
        assert_eq!(metadata["apiRouteCount"], 1);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn builder_rejects_missing_route_component_without_reporting_success() {
        let app = framework::parse_application_source(r#"application Missing {
 route GET "/" => missing_page
}"#).unwrap();
        let base = std::env::temp_dir().join(format!("qorvexa-build-missing-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let result = build_application(&app, &base.join("app.qvx"), &base.join("out"));
        assert!(result.unwrap_err().contains("missing_page.qvx"));
        let _ = fs::remove_dir_all(base);
    }
}
