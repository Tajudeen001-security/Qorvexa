//! Shared-source Qorvexa project manifest loading and validation.
//!
//! A project manifest is the single entry point for selecting shared app,
//! backend and platform sources. Paths are constrained to the project root.

use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::{framework, target};

const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
const MAX_PROJECT_SOURCE_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectManifest {
    pub name: String,
    pub version: String,
    pub app_source: PathBuf,
    pub handlers_source: Option<PathBuf>,
    pub runtime_dir: Option<PathBuf>,
    pub targets: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedProject {
    pub manifest_path: PathBuf,
    pub manifest: ProjectManifest,
    pub application_name: String,
    pub route_count: usize,
    pub target_plan: target::UniversalBuildPlan,
}

fn required_string<'a>(value: &'a serde_json::Value, key: &str) -> Result<&'a str, String> {
    value.get(key).and_then(serde_json::Value::as_str)
        .map(str::trim).filter(|value| !value.is_empty())
        .ok_or_else(|| format!("project manifest field '{key}' must be a non-empty string"))
}

fn safe_relative_path(value: &str, field: &str) -> Result<PathBuf, String> {
    let path = Path::new(value);
    if path.as_os_str().is_empty() || path.is_absolute()
        || path.components().any(|part| matches!(part, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
    {
        return Err(format!("project manifest field '{field}' must be a safe relative path inside the project"));
    }
    Ok(path.to_path_buf())
}

fn resolve_project_file(root: &Path, relative: &Path, field: &str) -> Result<PathBuf, String> {
    let root = fs::canonicalize(root)
        .map_err(|error| format!("cannot resolve project directory '{}': {error}", root.display()))?;
    let candidate = root.join(relative);
    let resolved = fs::canonicalize(&candidate)
        .map_err(|error| format!("cannot resolve project {field} '{}': {error}", candidate.display()))?;
    if !resolved.starts_with(&root) {
        return Err(format!("project {field} '{}' resolves outside the project directory", relative.display()));
    }
    if !resolved.is_file() && field != "runtime directory" {
        return Err(format!("project {field} '{}' is not a file", resolved.display()));
    }
    Ok(resolved)
}

fn read_bounded(path: &Path, limit: u64, label: &str) -> Result<String, String> {
    let metadata = fs::metadata(path)
        .map_err(|error| format!("cannot inspect {label} '{}': {error}", path.display()))?;
    if metadata.len() > limit {
        return Err(format!("{label} '{}' exceeds the {} byte limit", path.display(), limit));
    }
    fs::read_to_string(path)
        .map_err(|error| format!("cannot read {label} '{}': {error}", path.display()))
}

/// Load a JSON project manifest, resolve its source files, and validate the
/// app declaration, optional backend handlers, and requested target plan.
pub fn load_and_validate(path: &Path) -> Result<ValidatedProject, String> {
    let manifest_path = fs::canonicalize(path)
        .map_err(|error| format!("cannot resolve project manifest '{}': {error}", path.display()))?;
    let manifest_text = read_bounded(&manifest_path, MAX_MANIFEST_BYTES, "project manifest")?;
    let json: serde_json::Value = serde_json::from_str(&manifest_text)
        .map_err(|error| format!("invalid project manifest JSON: {error}"))?;
    if json.get("schemaVersion").and_then(serde_json::Value::as_u64) != Some(1) {
        return Err("project manifest schemaVersion must be 1".into());
    }

    let name = required_string(&json, "name")?.to_owned();
    let version = required_string(&json, "version")?.to_owned();
    let app_relative = safe_relative_path(required_string(&json, "appSource")?, "appSource")?;
    let handlers_relative = json.get("handlersSource")
        .and_then(serde_json::Value::as_str)
        .map(|value| safe_relative_path(value, "handlersSource"))
        .transpose()?;

    let targets_json = json.get("targets").and_then(serde_json::Value::as_array)
        .ok_or_else(|| "project manifest field 'targets' must be an array of target names".to_string())?;
    let mut targets = Vec::with_capacity(targets_json.len());
    for (index, value) in targets_json.iter().enumerate() {
        let target_name = value.as_str().map(str::trim).filter(|value| !value.is_empty())
            .ok_or_else(|| format!("project target at index {index} must be a non-empty string"))?;
        targets.push(target_name.to_owned());
    }
    let target_names = targets.iter().map(String::as_str).collect::<Vec<_>>();
    let target_plan = target::plan_targets(&target_names)?;

    // Browser runtime assets are bundled with the Qorvexa compiler by default.
    // Projects may provide runtimeDir only when intentionally overriding them.
    let runtime_relative = json.get("runtimeDir").and_then(serde_json::Value::as_str)
        .map(|value| safe_relative_path(value, "runtimeDir"))
        .transpose()?;

    let root = manifest_path.parent().ok_or_else(|| "project manifest has no parent directory".to_string())?;
    let app_source = resolve_project_file(root, &app_relative, "app source")?;
    let handlers_source = handlers_relative.as_ref()
        .map(|relative| resolve_project_file(root, relative, "handlers source"))
        .transpose()?;
    let runtime_dir = runtime_relative.as_ref().map(|relative| -> Result<PathBuf, String> {
        let candidate = root.join(relative);
        let resolved = fs::canonicalize(&candidate)
            .map_err(|error| format!("cannot resolve project runtime directory '{}': {error}", candidate.display()))?;
        let canonical_root = fs::canonicalize(root).map_err(|error| error.to_string())?;
        if !resolved.starts_with(&canonical_root) || !resolved.is_dir() {
            return Err("project runtime directory must be an existing directory inside the project".into());
        }
        Ok(resolved)
    }).transpose()?;

    let app_text = read_bounded(&app_source, MAX_PROJECT_SOURCE_BYTES, "app source")?;
    let application = framework::parse_application_source(&app_text)
        .map_err(|error| format!("{}: application declaration: {error}", app_source.display()))?;
    application.validate().map_err(|error| error.to_string())?;

    if let Some(handlers_path) = &handlers_source {
        let handlers_text = read_bounded(handlers_path, MAX_PROJECT_SOURCE_BYTES, "handlers source")?;
        framework::validate_application_handlers(&application, &handlers_text)
            .map_err(|error| format!("{}: backend handlers: {error}", handlers_path.display()))?;
    }

    Ok(ValidatedProject {
        manifest_path,
        manifest: ProjectManifest {
            name,
            version,
            app_source,
            handlers_source,
            runtime_dir,
            targets,
        },
        application_name: application.name.clone(),
        route_count: application.routes.len(),
        target_plan,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_absolute_and_parent_traversal_paths() {
        assert!(safe_relative_path("../outside.qvx", "appSource").is_err());
        assert!(safe_relative_path("/tmp/outside.qvx", "appSource").is_err());
        assert!(safe_relative_path("", "appSource").is_err());
        assert!(safe_relative_path("src/app.qvx", "appSource").is_ok());
    }

    #[test]
    fn web_project_uses_compiler_bundled_runtime_when_runtime_dir_is_omitted() {
        let base = std::env::temp_dir().join(format!("qorvexa-project-runtime-default-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("src")).unwrap();
        fs::write(
            base.join("qorvexa.project.json"),
            r#"{"schemaVersion":1,"name":"demo","version":"1.0.0","appSource":"src/app.qvx","targets":["web"]}"#,
        ).unwrap();
        fs::write(
            base.join("src/app.qvx"),
            "application Demo {\n route GET \"/\" => home\n}",
        ).unwrap();

        let project = load_and_validate(&base.join("qorvexa.project.json")).unwrap();
        assert!(project.manifest.runtime_dir.is_none());
        assert_eq!(project.application_name, "Demo");
        assert_eq!(project.route_count, 1);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn required_fields_must_be_non_empty_strings() {
        let value = serde_json::json!({"name": "  ", "version": 3});
        assert!(required_string(&value, "name").is_err());
        assert!(required_string(&value, "version").is_err());
    }

    #[test]
    fn social_platform_routes_execute_and_return_valid_json() {
        let manifest_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("examples/social-platform/qorvexa.project.json");
        let project = load_and_validate(&manifest_path).unwrap();
        assert_eq!(project.application_name, "JagXSocial");
        assert_eq!(project.route_count, 8);

        let app_source = fs::read_to_string(&project.manifest.app_source).unwrap();
        let handlers_path = project.manifest.handlers_source.as_ref().unwrap();
        let handlers_source = fs::read_to_string(handlers_path).unwrap();
        let application = framework::parse_application_source(&app_source).unwrap();

        for route in &application.routes {
            let request = framework::HttpRequest::new(route.method, route.path.clone());
            let response = framework::execute_application_request(
                &application, &handlers_source, &request
            ).unwrap_or_else(|error| panic!("{} {} failed: {error}", route.method.as_str(), route.path));
            assert_eq!(response.status, 200, "{} {}", route.method.as_str(), route.path);
            assert!(
                response.headers.iter().any(|(name, value)| {
                    name.eq_ignore_ascii_case("content-type")
                        && value.starts_with("application/json")
                }),
                "{} {} must return JSON",
                route.method.as_str(),
                route.path
            );
            serde_json::from_str::<serde_json::Value>(&response.body)
                .unwrap_or_else(|error| panic!("{} {} returned invalid JSON: {error}", route.method.as_str(), route.path));
        }
    }
}
