//! Reproducible application bundle generation for Qorvexa UI applications.
//!
//! The current builder compiles each declared route handler from a sibling
//! .qvx component source file and emits typed page manifests plus a route
//! manifest. Platform hosting/runtime packaging remains a separate backend.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::{framework, qx_ui, ui_compile, ui_dsl};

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

    for route in &app.routes {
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

    let routes_manifest = serde_json::json!({
        "schemaVersion": 1,
        "application": app.name,
        "routes": routes,
    });
    let routes_path = output_dir.join("routes.json");
    write_atomic(&routes_path, &serde_json::to_string_pretty(&routes_manifest).map_err(|error| error.to_string())?)?;
    files.push(routes_path);

    let relative_files = files.iter().map(|path| {
        path.strip_prefix(output_dir).unwrap_or(path).to_string_lossy().replace('\\\\', "/")
    }).collect::<Vec<_>>();
    let build_manifest = serde_json::json!({
        "schemaVersion": 1,
        "builder": "qorvexa",
        "application": app.name,
        "source": app_source_path.to_string_lossy(),
        "artifacts": relative_files,
        "pageCount": seen_pages.len(),
        "routeCount": app.routes.len(),
    });
    let build_path = output_dir.join("build.json");
    write_atomic(&build_path, &serde_json::to_string_pretty(&build_manifest).map_err(|error| error.to_string())?)?;
    files.push(build_path);

    Ok(BuildReport {
        application: app.name.clone(),
        output_dir: output_dir.to_path_buf(),
        page_count: seen_pages.len(),
        route_count: app.routes.len(),
        files,
    })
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
        let home: serde_json::Value = serde_json::from_str(&fs::read_to_string(output.join("pages/academy_home.manifest.json")).unwrap()).unwrap();
        assert_eq!(home["component"], "AcademyHome");
        let metadata: serde_json::Value = serde_json::from_str(&fs::read_to_string(output.join("build.json")).unwrap()).unwrap();
        assert_eq!(metadata["pageCount"], 3);
        let _ = fs::remove_dir_all(output);
    }

    #[test]
    fn builder_rejects_missing_route_component_without_reporting_success() {
        let app = framework::parse_application_source("application Missing { route GET \\\"/\\\" => missing_page }").unwrap();
        let base = std::env::temp_dir().join(format!("qorvexa-build-missing-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let result = build_application(&app, &base.join("app.qvx"), &base.join("out"));
        assert!(result.unwrap_err().contains("missing_page.qvx"));
        let _ = fs::remove_dir_all(base);
    }
}
