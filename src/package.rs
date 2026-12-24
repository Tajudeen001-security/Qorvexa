//! Local-first Qorvexa package graph and deterministic lockfile support.
//! Registry downloads and remote publishing are deliberately not implemented yet.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use crate::lexer::Lexer;
use crate::parser::{Expr, Parser, Stmt};
use crate::ir::{validate as validate_ir, Instruction, Lowerer};
use std::fs;
use std::path::{Component, Path, PathBuf};

const MANIFEST: &str = "qorvexa.package.json";
const LOCKFILE: &str = "qorvexa.lock.json";
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
const MAX_PACKAGES: usize = 512;
const MAX_MODULE_SOURCE_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedPackage { pub name: String, pub version: String, pub manifest_path: PathBuf, pub source_path: Option<PathBuf>, pub dependencies: Vec<String> }

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedModule {
    pub package_name: String,
    pub package_version: String,
    pub source_path: PathBuf,
    pub source: String,
    pub functions: Vec<String>,
    pub structures: Vec<String>,
    pub function_arities: BTreeMap<String, usize>,
    pub structure_fields: BTreeMap<String, Vec<String>>,
    /// Parsed declarations and import aliases retained for the rest of the build.
    pub declarations: Vec<Stmt>,
    pub imports: HashMap<String, Vec<String>>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageGraph { pub root: ResolvedPackage, pub packages: Vec<ResolvedPackage>, pub lockfile_path: PathBuf }

fn valid_name(value: &str) -> bool { !value.is_empty() && value.len() <= 128 && value.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.') && value != "." && value != ".." }
fn safe_relative(value: &str) -> Result<PathBuf, String> {
    let path = Path::new(value);
    if value.trim().is_empty() || path.is_absolute() || path.components().any(|part| matches!(part, Component::ParentDir | Component::RootDir | Component::Prefix(_))) { return Err(format!("package dependency path '{value}' must be relative and remain inside its package")); }
    Ok(path.to_path_buf())
}
fn read_manifest(path: &Path) -> Result<(String, String, Option<String>, BTreeMap<String, (String, String)>), String> {
    let metadata = fs::metadata(path).map_err(|error| format!("cannot inspect package manifest '{}': {error}", path.display()))?;
    if !metadata.is_file() || metadata.len() > MAX_MANIFEST_BYTES { return Err(format!("package manifest '{}' must be a file no larger than {MAX_MANIFEST_BYTES} bytes", path.display())); }
    let text = fs::read_to_string(path).map_err(|error| format!("cannot read package manifest '{}': {error}", path.display()))?;
    let value: serde_json::Value = serde_json::from_str(&text).map_err(|error| format!("invalid package manifest '{}': {error}", path.display()))?;
    if value.get("schemaVersion").and_then(serde_json::Value::as_u64) != Some(1) { return Err(format!("package manifest '{}' must use schemaVersion 1", path.display())); }
    let name = value.get("name").and_then(serde_json::Value::as_str).unwrap_or("").trim().to_string();
    let version = value.get("version").and_then(serde_json::Value::as_str).unwrap_or("").trim().to_string();
    if !valid_name(&name) || version.is_empty() || version.len() > 128 { return Err(format!("package manifest '{}' has an invalid name or version", path.display())); }
    let source = match value.get("source") {
        None => None,
        Some(serde_json::Value::String(source)) if !source.trim().is_empty() => Some(source.trim().to_string()),
        Some(_) => return Err(format!("package manifest '{}' field 'source' must be a non-empty relative .qvx path string", path.display())),
    };
    let mut dependencies = BTreeMap::new();
    if let Some(entries) = value.get("dependencies") {
        let object = entries.as_object().ok_or_else(|| "package dependencies must be a JSON object".to_string())?;
        if object.len() > MAX_PACKAGES { return Err(format!("package dependency count exceeds {MAX_PACKAGES}")); }
        for (dependency_name, spec) in object {
            if !valid_name(dependency_name) { return Err(format!("invalid dependency package name '{dependency_name}'")); }
            let path = spec.get("path").and_then(serde_json::Value::as_str).ok_or_else(|| format!("dependency '{dependency_name}' requires a local 'path'"))?;
            let version = spec.get("version").and_then(serde_json::Value::as_str).ok_or_else(|| format!("dependency '{dependency_name}' requires an exact 'version'"))?;
            if version.trim().is_empty() || version.len() > 128 { return Err(format!("dependency '{dependency_name}' has an invalid exact version")); }
            dependencies.insert(dependency_name.clone(), (path.to_string(), version.to_string()));
        }
    }
    Ok((name, version, source, dependencies))
}
fn visit(manifest_path: &Path, expected: Option<(&str, &str)>, root_dir: &Path, visiting: &mut BTreeSet<PathBuf>, visited: &mut BTreeMap<PathBuf, ResolvedPackage>) -> Result<ResolvedPackage, String> {
    let canonical = fs::canonicalize(manifest_path).map_err(|error| format!("cannot resolve package manifest '{}': {error}", manifest_path.display()))?;
    if !canonical.starts_with(root_dir) { return Err(format!("package '{}' resolves outside the root package directory", canonical.display())); }
    if let Some(package) = visited.get(&canonical) { if let Some((name, version)) = expected { if package.name != name || package.version != version { return Err(format!("dependency expected {name}@{version}, found {}@{}", package.name, package.version)); } } return Ok(package.clone()); }
    if !visiting.insert(canonical.clone()) { return Err(format!("cyclic local package dependency detected at '{}'", canonical.display())); }
    if visited.len() + visiting.len() > MAX_PACKAGES { return Err(format!("package graph exceeds the {MAX_PACKAGES} package limit")); }
    let (name, version, source, dependencies) = read_manifest(&canonical)?;
    if let Some((expected_name, expected_version)) = expected { if name != expected_name || version != expected_version { return Err(format!("dependency expected {expected_name}@{expected_version}, found {name}@{version}")); } }
    let package_root = canonical.parent().ok_or_else(|| "package manifest has no parent directory".to_string())?;
    let source_path = source.as_deref().map(|value| resolve_module_source(package_root, value)).transpose()?;
    let mut resolved_names = Vec::new();
    for (dependency_name, (relative, dependency_version)) in dependencies {
        let relative = safe_relative(&relative)?;
        let dependency_manifest = package_root.join(relative).join(MANIFEST);
        let dependency = visit(&dependency_manifest, Some((&dependency_name, &dependency_version)), root_dir, visiting, visited)?;
        resolved_names.push(dependency.name);
    }
    visiting.remove(&canonical);
    let package = ResolvedPackage { name, version, manifest_path: canonical.clone(), source_path, dependencies: resolved_names };
    visited.insert(canonical, package.clone());
    Ok(package)
}
pub fn resolve(manifest: &Path) -> Result<PackageGraph, String> {
    let manifest = fs::canonicalize(manifest).map_err(|error| format!("cannot resolve package manifest '{}': {error}", manifest.display()))?;
    let root_dir = manifest.parent().ok_or_else(|| "root package manifest has no parent".to_string())?.to_path_buf();
    let mut visiting = BTreeSet::new(); let mut visited = BTreeMap::new();
    let root = visit(&manifest, None, &root_dir, &mut visiting, &mut visited)?;
    let mut packages = visited.into_values().collect::<Vec<_>>();
    packages.sort_by(|a, b| a.name.cmp(&b.name).then(a.version.cmp(&b.version)));
    for pair in packages.windows(2) {
        if pair[0].name == pair[1].name {
            return Err(format!(
                "package namespace '{}' resolves to multiple local packages; Qorvexa package namespaces must be unique",
                pair[0].name
            ));
        }
    }
    Ok(PackageGraph { root, packages, lockfile_path: root_dir.join(LOCKFILE) })
}
const LOCKFILE_VERSION: u64 = 2;

#[derive(Debug, Clone)]
struct PackageFingerprint {
    manifest: String,
    source: Option<String>,
    build: String,
}

/// Stable, non-cryptographic content fingerprint. It is only an incremental
/// invalidation key; it must never be treated as a signature or trust proof.
fn content_fingerprint(bytes: &[u8]) -> String {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("fnv1a64:{hash:016x}")
}

fn package_fingerprint(
    package: &ResolvedPackage,
    packages: &[ResolvedPackage],
    memo: &mut HashMap<PathBuf, PackageFingerprint>,
    visiting: &mut BTreeSet<PathBuf>,
) -> Result<PackageFingerprint, String> {
    if let Some(existing) = memo.get(&package.manifest_path) {
        return Ok(existing.clone());
    }
    if !visiting.insert(package.manifest_path.clone()) {
        return Err(format!("cannot fingerprint cyclic package '{}'", package.name));
    }

    let result = (|| {
        let manifest_bytes = fs::read(&package.manifest_path)
            .map_err(|error| format!("cannot fingerprint package manifest '{}': {error}", package.manifest_path.display()))?;
        if manifest_bytes.len() as u64 > MAX_MANIFEST_BYTES {
            return Err(format!("package manifest '{}' exceeds the fingerprint size limit", package.manifest_path.display()));
        }
        let manifest = content_fingerprint(&manifest_bytes);

        let source = if let Some(path) = &package.source_path {
            let metadata = fs::metadata(path)
                .map_err(|error| format!("cannot inspect package source '{}' for fingerprinting: {error}", path.display()))?;
            if !metadata.is_file() || metadata.len() > MAX_MODULE_SOURCE_BYTES {
                return Err(format!("package source '{}' exceeds the fingerprint size limit", path.display()));
            }
            let bytes = fs::read(path)
                .map_err(|error| format!("cannot read package source '{}' for fingerprinting: {error}", path.display()))?;
            Some(content_fingerprint(&bytes))
        } else {
            None
        };

        let mut dependency_fingerprints = Vec::with_capacity(package.dependencies.len());
        for dependency_name in &package.dependencies {
            let mut matches = packages.iter().filter(|candidate| candidate.name == *dependency_name);
            let dependency = matches.next().ok_or_else(|| {
                format!("package '{}' references unresolved dependency '{}'", package.name, dependency_name)
            })?;
            if matches.next().is_some() {
                return Err(format!(
                    "package name '{}' resolves to more than one version; package namespaces must be unique",
                    dependency_name
                ));
            }
            let fingerprint = package_fingerprint(dependency, packages, memo, visiting)?;
            dependency_fingerprints.push((dependency_name.clone(), fingerprint.build));
        }
        dependency_fingerprints.sort_by(|left, right| left.0.cmp(&right.0));

        let mut build_input = format!(
            "qorvexa-package-build-v1\n{}\n{}\n{}\n{}\n",
            package.name,
            package.version,
            manifest,
            source.as_deref().unwrap_or("no-source"),
        );
        for (name, fingerprint) in dependency_fingerprints {
            build_input.push_str(&name.len().to_string());
            build_input.push(':');
            build_input.push_str(&name);
            build_input.push_str(&fingerprint);
            build_input.push('\n');
        }
        Ok(PackageFingerprint {
            manifest,
            source,
            build: content_fingerprint(build_input.as_bytes()),
        })
    })();

    visiting.remove(&package.manifest_path);
    let fingerprint = result?;
    memo.insert(package.manifest_path.clone(), fingerprint.clone());
    Ok(fingerprint)
}

fn package_fingerprints(graph: &PackageGraph) -> Result<HashMap<PathBuf, PackageFingerprint>, String> {
    let mut memo = HashMap::new();
    let mut visiting = BTreeSet::new();
    for package in &graph.packages {
        package_fingerprint(package, &graph.packages, &mut memo, &mut visiting)?;
    }
    Ok(memo)
}

fn lock_json(graph: &PackageGraph) -> Result<String, String> {
    let fingerprints = package_fingerprints(graph)?;
    let mut packages = Vec::with_capacity(graph.packages.len());
    for package in &graph.packages {
        let relative = package.manifest_path
            .strip_prefix(graph.lockfile_path.parent().unwrap_or(Path::new(".")))
            .unwrap_or(&package.manifest_path)
            .to_string_lossy()
            .replace('\\', "/");
        let fingerprint = fingerprints.get(&package.manifest_path)
            .ok_or_else(|| format!("missing fingerprint for package '{}'", package.name))?;
        packages.push(serde_json::json!({
            "name": package.name,
            "version": package.version,
            "manifest": relative,
            "source": package.source_path.as_ref()
                .and_then(|path| path.strip_prefix(package.manifest_path.parent().unwrap_or(Path::new("."))).ok())
                .map(|path| path.to_string_lossy().replace('\\', "/")),
            "dependencies": package.dependencies,
            "manifestFingerprint": fingerprint.manifest,
            "sourceFingerprint": fingerprint.source,
            "buildFingerprint": fingerprint.build
        }));
    }
    serde_json::to_string_pretty(&serde_json::json!({
        "lockVersion": LOCKFILE_VERSION,
        "root": {"name": graph.root.name, "version": graph.root.version},
        "packages": packages
    }))
    .map(|json| json + "\n")
    .map_err(|error| format!("cannot encode package lockfile: {error}"))
}

fn resolve_module_source(package_root: &Path, relative: &str) -> Result<PathBuf, String> {
    let relative_path = safe_relative(relative)?;
    if relative_path.extension().and_then(|value| value.to_str()) != Some("qvx") {
        return Err(format!("package source '{relative}' must use the .qvx extension"));
    }
    let root = fs::canonicalize(package_root).map_err(|error| format!("cannot resolve package directory: {error}"))?;
    let candidate = root.join(relative_path);
    let resolved = fs::canonicalize(&candidate).map_err(|error| format!("cannot resolve package source '{}': {error}", candidate.display()))?;
    if !resolved.starts_with(&root) || !resolved.is_file() {
        return Err(format!("package source '{}' must be a file inside its package directory", candidate.display()));
    }
    let metadata = fs::metadata(&resolved).map_err(|error| format!("cannot inspect package source: {error}"))?;
    if metadata.len() > MAX_MODULE_SOURCE_BYTES {
        return Err(format!("package source '{}' exceeds the {MAX_MODULE_SOURCE_BYTES} byte limit", resolved.display()));
    }
    Ok(resolved)
}

/// Resolve the local dependency graph and load each dependency's declared Qorvexa source module.
/// This safely discovers and indexes exports; execution is handled by the interpreter linker.
pub fn load_modules(manifest: &Path) -> Result<(PackageGraph, Vec<ResolvedModule>), String> {
    let graph = resolve(manifest)?;
    let mut modules = Vec::new();
    for package in &graph.packages {
        // The root source is the application entrypoint, not a dependency module.
        if package.manifest_path == graph.root.manifest_path { continue; }
        if let Some(source_path) = &package.source_path {
            let metadata = fs::metadata(source_path).map_err(|error| format!("cannot inspect package source '{}': {error}", source_path.display()))?;
            if !metadata.is_file() || metadata.len() > MAX_MODULE_SOURCE_BYTES {
                return Err(format!("package source '{}' is not a file within the size limit", source_path.display()));
            }
            let source = fs::read_to_string(source_path).map_err(|error| format!("cannot read package source '{}': {error}", source_path.display()))?;
            let tokens = Lexer::new(&source).scan_tokens().map_err(|error| format!("{}: lexical error: {}", source_path.display(), error.message))?;
            let mut parser = Parser::new(tokens);
            let statements = parser.parse().map_err(|error| format!("{}:{}:{}: syntax error: {}", source_path.display(), error.line, error.column, error.message))?;
            let imports = parser.imports().clone();
            let mut functions = Vec::new();
            let mut structures = Vec::new();
            let mut function_arities = BTreeMap::new();
            let mut structure_fields: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for statement in &statements {
                match statement {
                    Stmt::Function { name, parameters, .. } => {
                        function_arities.insert(name.clone(), parameters.len());
                        functions.push(name.clone());
                    }
                    Stmt::Struct { name, fields } => {
                        structure_fields.insert(name.clone(), fields.iter().map(|(field, _)| field.clone()).collect::<Vec<String>>());
                        structures.push(name.clone());
                    }
                    _ => return Err(format!("package module '{}' may export only top-level functions and structures", source_path.display())),
                }
            }
            functions.sort();
            structures.sort();
            if functions.windows(2).any(|pair| pair[0] == pair[1]) || structures.windows(2).any(|pair| pair[0] == pair[1]) {
                return Err(format!("package module '{}' contains duplicate exported declarations", source_path.display()));
            }
            modules.push(ResolvedModule {
                package_name: package.name.clone(),
                package_version: package.version.clone(),
                source_path: source_path.clone(),
                source,
                functions,
                structures,
                function_arities,
                structure_fields,
                declarations: statements,
                imports,
            });
        }
    }
    modules.sort_by(|a, b| a.package_name.cmp(&b.package_name).then(a.package_version.cmp(&b.package_version)));
    Ok((graph, modules))
}

pub fn check(manifest: &Path) -> Result<PackageGraph, String> { resolve(manifest) }
fn replace_lockfile(temporary: &Path, destination: &Path) -> Result<(), String> {
    #[cfg(not(windows))]
    {
        fs::rename(temporary, destination)
            .map_err(|error| format!("cannot atomically replace package lockfile: {error}"))?;
    }

    #[cfg(windows)]
    {
        // std::fs::rename cannot replace an existing destination on Windows.
        // Move the old file aside first and restore it if installing the new
        // lockfile fails, so users never lose a valid lockfile on write errors.
        let backup = destination.with_extension(format!("json.{}.bak", std::process::id()));
        match fs::rename(destination, &backup) {
            Ok(()) => {
                if let Err(error) = fs::rename(temporary, destination) {
                    let restore = fs::rename(&backup, destination);
                    let _ = fs::remove_file(temporary);
                    return match restore {
                        Ok(()) => Err(format!("cannot install new package lockfile: {error}; previous lockfile restored")),
                        Err(restore_error) => Err(format!(
                            "cannot install new package lockfile: {error}; cannot restore previous lockfile: {restore_error}; previous copy remains at '{}'",
                            backup.display()
                        )),
                    };
                }
                // The new lockfile is safely installed. A stale backup is
                // harmless if the filesystem refuses its cleanup.
                let _ = fs::remove_file(&backup);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fs::rename(temporary, destination)
                    .map_err(|install_error| format!("cannot install package lockfile: {install_error}"))?;
            }
            Err(error) => {
                return Err(format!("cannot preserve the existing package lockfile before replacement: {error}"));
            }
        }
    }
    Ok(())
}

pub fn write_lockfile(manifest: &Path) -> Result<PackageGraph, String> {
    use std::io::Write;

    let graph = resolve(manifest)?;
    let content = lock_json(&graph)?;
    let temporary = graph.lockfile_path.with_extension(format!("json.{}.tmp", std::process::id()));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|error| format!("cannot safely create temporary package lockfile '{}': {error}", temporary.display()))?;
    if let Err(error) = file.write_all(content.as_bytes()).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(&temporary);
        return Err(format!("cannot finish writing temporary package lockfile: {error}"));
    }
    drop(file);
    if let Err(error) = replace_lockfile(&temporary, &graph.lockfile_path) {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    Ok(graph)
}
pub fn verify_lockfile(manifest: &Path) -> Result<PackageGraph, String> {
    let graph = resolve(manifest)?;
    let actual = fs::read_to_string(&graph.lockfile_path).map_err(|error| format!("cannot read lockfile '{}': {error}; run qorvexa pkg-lock {}", graph.lockfile_path.display(), manifest.display()))?;
    if actual != lock_json(&graph)? { return Err(format!("package lockfile '{}' is stale or modified; run qorvexa pkg-lock {}", graph.lockfile_path.display(), manifest.display())); }
    Ok(graph)
}
#[cfg(test)] mod tests {
    use super::*;
    fn temp_root(label: &str) -> PathBuf { let path = std::env::temp_dir().join(format!("qorvexa-pkg-{label}-{}", std::process::id())); let _ = fs::remove_dir_all(&path); fs::create_dir_all(&path).unwrap(); path }
    fn package(path: &Path, name: &str, version: &str, dependencies: &str) { fs::create_dir_all(path).unwrap(); fs::write(path.join(MANIFEST), format!("{{\"schemaVersion\":1,\"name\":\"{name}\",\"version\":\"{version}\",\"dependencies\":{dependencies}}}")).unwrap(); }
    #[test] fn resolves_local_dependencies_and_writes_deterministic_lockfile() { let root=temp_root("graph"); package(&root,"demo","1.0.0",r#"{"math":{"path":"packages/math","version":"2.0.0"}}"#); package(&root.join("packages/math"),"math","2.0.0","{}"); let manifest=root.join(MANIFEST); let graph=write_lockfile(&manifest).unwrap(); assert_eq!(graph.packages.len(),2); assert!(verify_lockfile(&manifest).is_ok()); fs::remove_dir_all(root).unwrap(); }
    #[test]
    fn rejects_duplicate_package_names_across_dependency_branches() {
        let root = temp_root("duplicate-package-names");
        package(&root, "demo", "1.0.0", r#"{"left":{"path":"packages/left","version":"1.0.0"},"right":{"path":"packages/right","version":"1.0.0"}}"#);
        package(&root.join("packages/left"), "left", "1.0.0", r#"{"math":{"path":"deps/math","version":"1.0.0"}}"#);
        package(&root.join("packages/right"), "right", "1.0.0", r#"{"math":{"path":"deps/math","version":"2.0.0"}}"#);
        package(&root.join("packages/left/deps/math"), "math", "1.0.0", "{}");
        package(&root.join("packages/right/deps/math"), "math", "2.0.0", "{}");
        let error = resolve(&root.join(MANIFEST)).unwrap_err();
        assert!(error.contains("package namespace 'math'"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test] fn rejects_parent_traversal() { let root=temp_root("unsafe"); package(&root,"demo","1.0.0",r#"{"math":{"path":"../outside","version":"2.0.0"}}"#); assert!(resolve(&root.join(MANIFEST)).unwrap_err().contains("relative")); fs::remove_dir_all(root).unwrap(); }
    #[test] fn rejects_parent_traversal_in_dependency_paths() { let root=temp_root("traversal"); package(&root,"demo","1.0.0",r#"{"math":{"path":"../outside","version":"2.0.0"}}"#); assert!(resolve(&root.join(MANIFEST)).unwrap_err().contains("relative")); fs::remove_dir_all(root).unwrap(); }
    #[cfg(unix)] #[test] fn rejects_cyclic_dependencies_through_internal_symlinks() { use std::os::unix::fs::symlink; let root=temp_root("cycle"); package(&root,"demo","1.0.0",r#"{"math":{"path":"packages/math","version":"2.0.0"}}"#); package(&root.join("packages/math"),"math","2.0.0",r#"{"demo":{"path":"back-to-root","version":"1.0.0"}}"#); symlink(&root, root.join("packages/math/back-to-root")).unwrap(); assert!(resolve(&root.join(MANIFEST)).unwrap_err().contains("cyclic")); fs::remove_dir_all(root).unwrap(); }
    #[test]
    fn load_modules_retains_parsed_declarations_and_import_aliases() {
        let root = temp_root("parsed-module-cache");
        package(&root, "demo", "1.0.0", r#"{"math":{"path":"packages/math","version":"2.0.0"}}"#);
        package(&root.join("packages/math"), "math", "2.0.0", "{}");
        fs::write(root.join("main.qvx"), "print(1)").unwrap();
        fs::write(root.join("packages/math/lib.qvx"), "use std.math as arithmetic; fn twice(x: integer) -> integer { return arithmetic.checked_mul(x, 2) }").unwrap();
        let root_manifest = fs::read_to_string(root.join(MANIFEST)).unwrap()
            .replace("\"dependencies\"", "\"source\":\"main.qvx\",\"dependencies\"");
        fs::write(root.join(MANIFEST), root_manifest).unwrap();
        let dependency_manifest_path = root.join("packages/math").join(MANIFEST);
        let dependency_manifest = fs::read_to_string(&dependency_manifest_path).unwrap()
            .replace("\"dependencies\"", "\"source\":\"lib.qvx\",\"dependencies\"");
        fs::write(dependency_manifest_path, dependency_manifest).unwrap();

        let (_, modules) = load_modules(&root.join(MANIFEST)).unwrap();
        assert_eq!(modules.len(), 1);
        assert_eq!(modules[0].imports.get("arithmetic").unwrap(), &vec!["std".to_string(), "math".to_string()]);
        assert!(modules[0].declarations.iter().any(|statement| matches!(statement, Stmt::Function { name, .. } if name == "twice")));
        fs::remove_dir_all(root).unwrap();
    }

    #[test] fn loads_declared_qorvexa_module_sources() { let root=temp_root("module"); package(&root,"demo","1.0.0",r#"{"math":{"path":"packages/math","version":"2.0.0"}}"#); package(&root.join("packages/math"),"math","2.0.0","{}"); fs::write(root.join("main.qvx"), "print(1)").unwrap(); fs::write(root.join("packages/math/lib.qvx"), "fn double(x) { return x * 2 }").unwrap(); let manifest_text=fs::read_to_string(root.join(MANIFEST)).unwrap().replace("\"dependencies\"","\"source\":\"main.qvx\",\"dependencies\""); fs::write(root.join(MANIFEST),manifest_text).unwrap(); let dep_manifest=root.join("packages/math").join(MANIFEST); let dep_text=fs::read_to_string(&dep_manifest).unwrap().replace("\"dependencies\"","\"source\":\"lib.qvx\",\"dependencies\""); fs::write(dep_manifest,dep_text).unwrap(); let (_, modules)=load_modules(&root.join(MANIFEST)).unwrap(); assert_eq!(modules.len(),1); assert!(modules.iter().any(|module| module.package_name=="math" && module.functions==vec!["double".to_string()])); fs::remove_dir_all(root).unwrap(); }
    #[test] fn rejects_escaping_or_non_qvx_module_sources() { let root=temp_root("badmodule"); package(&root,"demo","1.0.0","{}"); let text=fs::read_to_string(root.join(MANIFEST)).unwrap().replace("\"dependencies\"","\"source\":\"../outside.qvx\",\"dependencies\""); fs::write(root.join(MANIFEST),text).unwrap(); assert!(resolve(&root.join(MANIFEST)).is_err()); fs::remove_dir_all(root).unwrap(); }
    #[test]
    fn lockfile_fingerprints_detect_root_source_changes() {
        let root = temp_root("source-fingerprint");
        package(&root, "demo", "1.0.0", "{}");
        fs::write(root.join("main.qvx"), "print(1)").unwrap();
        let manifest_text = fs::read_to_string(root.join(MANIFEST)).unwrap()
            .replace("\"dependencies\"", "\"source\":\"main.qvx\",\"dependencies\"");
        fs::write(root.join(MANIFEST), manifest_text).unwrap();
        let manifest = root.join(MANIFEST);
        write_lockfile(&manifest).unwrap();
        assert!(verify_lockfile(&manifest).is_ok());
        fs::write(root.join("main.qvx"), "print(2)").unwrap();
        assert!(verify_lockfile(&manifest).unwrap_err().contains("stale or modified"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn dependency_source_changes_invalidate_transitive_build_fingerprints() {
        let root = temp_root("dependency-fingerprint");
        package(&root, "demo", "1.0.0", r#"{"math":{"path":"packages/math","version":"1.0.0"}}"#);
        package(&root.join("packages/math"), "math", "1.0.0", "{}");
        fs::write(root.join("main.qvx"), "print(1)").unwrap();
        fs::write(root.join("packages/math/lib.qvx"), "fn double(value) { return value * 2 }").unwrap();
        let root_manifest = fs::read_to_string(root.join(MANIFEST)).unwrap()
            .replace("\"dependencies\"", "\"source\":\"main.qvx\",\"dependencies\"");
        fs::write(root.join(MANIFEST), root_manifest).unwrap();
        let math_manifest_path = root.join("packages/math").join(MANIFEST);
        let math_manifest = fs::read_to_string(&math_manifest_path).unwrap()
            .replace("\"dependencies\"", "\"source\":\"lib.qvx\",\"dependencies\"");
        fs::write(&math_manifest_path, math_manifest).unwrap();
        let manifest = root.join(MANIFEST);

        write_lockfile(&manifest).unwrap();
        let before: serde_json::Value = serde_json::from_str(&fs::read_to_string(root.join(LOCKFILE)).unwrap()).unwrap();
        let before_root = before["packages"].as_array().unwrap().iter()
            .find(|package| package["name"] == "demo").unwrap()["buildFingerprint"].as_str().unwrap().to_string();

        fs::write(root.join("packages/math/lib.qvx"), "fn double(value) { return value * 3 }").unwrap();
        assert!(verify_lockfile(&manifest).unwrap_err().contains("stale or modified"));
        write_lockfile(&manifest).unwrap();
        let after: serde_json::Value = serde_json::from_str(&fs::read_to_string(root.join(LOCKFILE)).unwrap()).unwrap();
        let after_root = after["packages"].as_array().unwrap().iter()
            .find(|package| package["name"] == "demo").unwrap()["buildFingerprint"].as_str().unwrap();
        assert_ne!(before_root, after_root);
        fs::remove_dir_all(root).unwrap();
    }


    #[test] fn detects_modified_lockfile() { let root=temp_root("modified"); package(&root,"demo","1.0.0","{}"); let manifest=root.join(MANIFEST); write_lockfile(&manifest).unwrap(); fs::write(root.join(LOCKFILE),"{}").unwrap(); assert!(verify_lockfile(&manifest).is_err()); fs::remove_dir_all(root).unwrap(); }
}
/// A deterministic, validated symbol table for a package dependency graph.
/// Symbols are assigned package-qualified names so separate packages may export
/// the same local function or structure name without colliding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkedSymbol { pub package_name: String, pub package_version: String, pub local_name: String, pub qualified_name: String, pub kind: String, pub source_path: PathBuf, pub parameter_count: Option<usize>, pub fields: Vec<String> }
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkedPackage { pub name: String, pub version: String, pub direct_dependencies: Vec<String> }
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageLinkPlan { pub root_name: String, pub root_version: String, pub packages: Vec<LinkedPackage>, pub symbols: Vec<LinkedSymbol> }

/// Build a stable symbol/link plan from package metadata that has already been loaded.
/// Reusing this function avoids resolving manifests and parsing every module a second time.
pub fn link_loaded_modules(graph: &PackageGraph, modules: &[ResolvedModule]) -> Result<PackageLinkPlan, String> {
    let mut packages = graph.packages.iter().map(|package| LinkedPackage {
        name: package.name.clone(),
        version: package.version.clone(),
        direct_dependencies: package.dependencies.clone(),
    }).collect::<Vec<_>>();
    packages.sort_by(|a, b| a.name.cmp(&b.name).then(a.version.cmp(&b.version)));

    for package in &graph.packages {
        if package.manifest_path == graph.root.manifest_path || package.source_path.is_none() {
            continue;
        }
        let matches = modules.iter().filter(|module| module.package_name == package.name && module.package_version == package.version).count();
        if matches != 1 {
            return Err(format!("package '{}@{}' must have exactly one loaded source module; found {matches}", package.name, package.version));
        }
    }

    let mut symbols = Vec::new();
    for module in modules {
        let Some(package) = graph.packages.iter().find(|package| package.name == module.package_name) else {
            return Err(format!("loaded module '{}' is not part of the resolved package graph", module.package_name));
        };
        if package.version != module.package_version
            || package.manifest_path == graph.root.manifest_path
            || package.source_path.as_ref() != Some(&module.source_path)
        {
            return Err(format!(
                "loaded module '{}' does not match its resolved package name, version and source path",
                module.package_name
            ));
        }
        for name in &module.functions {
            let parameter_count = module.function_arities.get(name).copied();
            symbols.push(LinkedSymbol {
                package_name: module.package_name.clone(),
                package_version: module.package_version.clone(),
                qualified_name: format!("{}.{}", module.package_name, name),
                local_name: name.clone(),
                kind: "function".into(),
                source_path: module.source_path.clone(),
                parameter_count,
                fields: Vec::new(),
            });
        }
        for name in &module.structures {
            let fields = module.structure_fields.get(name).cloned().unwrap_or_default();
            symbols.push(LinkedSymbol {
                package_name: module.package_name.clone(),
                package_version: module.package_version.clone(),
                qualified_name: format!("{}.{}", module.package_name, name),
                local_name: name.clone(),
                kind: "structure".into(),
                source_path: module.source_path.clone(),
                parameter_count: None,
                fields,
            });
        }
    }
    symbols.sort_by(|a, b| a.qualified_name.cmp(&b.qualified_name).then(a.kind.cmp(&b.kind)));
    let mut seen = BTreeSet::new();
    for symbol in &symbols {
        let key = (symbol.package_name.clone(), symbol.local_name.clone(), symbol.kind.clone());
        if !seen.insert(key) {
            return Err(format!("duplicate linked {} symbol '{}.{}'", symbol.kind, symbol.package_name, symbol.local_name));
        }
    }
    Ok(PackageLinkPlan {
        root_name: graph.root.name.clone(),
        root_version: graph.root.version.clone(),
        packages,
        symbols,
    })
}

/// Build a stable symbol/link plan by resolving the manifest exactly once.
pub fn link_modules(manifest: &Path) -> Result<PackageLinkPlan, String> {
    let (graph, modules) = load_modules(manifest)?;
    link_loaded_modules(&graph, &modules)
}




/// Lower package modules and the root application into one VM program.
/// Package functions, local helper calls and package-local structure constructors
/// are rewritten to package-qualified names before their bytecode is combined.
pub fn lower_linked_program(
    package_modules: &[(String, Vec<Stmt>)],
    root_statements: &[Stmt],
) -> Result<Vec<Instruction>, String> {
    let mut program = Vec::new();
    let mut next_label = 0usize;

    fn offset_labels(code: &mut [Instruction], next_label: &mut usize) -> Result<(), String> {
        let max_label: Option<usize> = code.iter().filter_map(|instruction| match instruction {
            Instruction::Label(label) | Instruction::Jump(label) | Instruction::JumpIfFalse(label) => Some(*label),
            _ => None,
        }).max();
        let Some(max_label) = max_label else { return Ok(()); };
        let span = max_label.checked_add(1).ok_or_else(|| "package bytecode label range overflowed".to_string())?;
        for instruction in code {
            match instruction {
                Instruction::Label(label) | Instruction::Jump(label) | Instruction::JumpIfFalse(label) => {
                    *label = (*label).checked_add(*next_label)
                        .ok_or_else(|| "package bytecode label offset overflowed".to_string())?;
                }
                _ => {}
            }
        }
        *next_label = (*next_label).checked_add(span)
            .ok_or_else(|| "combined package bytecode label range overflowed".to_string())?;
        Ok(())
    }

    for (package, statements) in package_modules {
        if package.is_empty() || package == "std" {
            return Err(format!("invalid package namespace '{package}' in VM linker"));
        }
        let functions: HashSet<String> = statements.iter().filter_map(|statement| match statement {
            Stmt::Function { name, .. } => Some(name.clone()),
            _ => None,
        }).collect();
        let structures: HashSet<String> = statements.iter().filter_map(|statement| match statement {
            Stmt::Struct { name, .. } => Some(name.clone()),
            _ => None,
        }).collect();
        if statements.iter().any(|statement| !matches!(statement, Stmt::Function { .. } | Stmt::Struct { .. })) {
            return Err(format!("package '{package}' contains executable top-level statements; VM packages may export only functions and structures"));
        }

        let mut code = Lowerer::new().lower(statements)
            .map_err(|error| format!("cannot lower package '{package}': {}", error.message))?;
        let mut inside_function = false;
        for instruction in &mut code {
            match instruction {
                Instruction::Function(name, _) => {
                    if !functions.contains(name.as_str()) {
                        return Err(format!("package '{package}' has inconsistent function metadata for '{name}'"));
                    }
                    *name = format!("{package}.{name}");
                    inside_function = true;
                }
                Instruction::EndFunction => inside_function = false,
                Instruction::Call(name, _) if inside_function && functions.contains(name.as_str()) => {
                    *name = format!("{package}.{name}");
                }
                Instruction::MakeStruct(name, _) if inside_function && structures.contains(name.as_str()) => {
                    *name = format!("{package}.{name}");
                }
                _ => {}
            }
        }
        offset_labels(&mut code, &mut next_label)?;
        program.extend(code);
    }

    let mut root_code = Lowerer::new().lower(root_statements)
        .map_err(|error| format!("cannot lower root application: {}", error.message))?;
    offset_labels(&mut root_code, &mut next_label)?;
    program.extend(root_code);

    validate_ir(&program).map_err(|error| {
        format!("combined package VM IR is invalid at instruction {}: {}", error.instruction, error.message)
    })?;
    Ok(program)
}

/// Validate root-module package imports and references against the linked export table.
/// Only direct dependencies may be imported; package calls and structure initializers
/// are checked before any application code is executed.
pub fn validate_imports(
    plan: &PackageLinkPlan,
    statements: &[Stmt],
    imports: &HashMap<String, Vec<String>>,
) -> Result<(), String> {
    validate_package_imports(plan, &plan.root_name, statements, imports)
}

/// Validate imports and qualified package references from one module in the graph.
/// Each module may import only its own direct dependencies, even when another
/// package elsewhere in the graph also depends on that package.
pub fn validate_package_imports(
    plan: &PackageLinkPlan,
    owner_package: &str,
    statements: &[Stmt],
    imports: &HashMap<String, Vec<String>>,
) -> Result<(), String> {
    let owner = plan.packages.iter().find(|package| package.name == owner_package)
        .ok_or_else(|| format!("link plan does not contain package '{owner_package}'"))?;
    let direct: HashSet<String> = owner.direct_dependencies.iter().cloned().collect();
    let all_packages: HashSet<String> = plan.packages.iter()
        .filter(|package| package.name != owner_package)
        .map(|package| package.name.clone())
        .collect();
    let mut imported = HashSet::new();

    for (alias, path) in imports {
        if path.first().map(String::as_str) == Some("std") { continue; }
        if path.len() != 1 {
            return Err(format!("package import alias '{alias}' must resolve to one package namespace"));
        }
        let package = &path[0];
        if !all_packages.contains(package) {
            return Err(format!("import '{alias}' refers to unknown package '{package}'"));
        }
        if !direct.contains(package) {
            return Err(format!("package '{package}' is not a direct dependency of '{owner_package}'; declare it in that package's manifest"));
        }
        imported.insert(package.clone());
    }

    fn check_package_access(
        qualified: &str,
        all_packages: &HashSet<String>,
        direct: &HashSet<String>,
        imported: &HashSet<String>,
        owner_package: &str,
    ) -> Result<Option<String>, String> {
        let Some((namespace, _)) = qualified.split_once('.') else { return Ok(None); };
        if namespace == "std" { return Ok(None); }
        if !all_packages.contains(namespace) {
            return Err(format!("unknown package namespace '{namespace}' referenced by '{owner_package}'"));
        }
        if !direct.contains(namespace) {
            return Err(format!("package '{namespace}' is not a direct dependency of '{owner_package}' and cannot be referenced by this module"));
        }
        if !imported.contains(namespace) {
            return Err(format!("package '{namespace}' must be imported by '{owner_package}' with 'use {namespace}' before its exports can be used"));
        }
        Ok(Some(namespace.to_string()))
    }

    fn expression_name(expression: &Expr) -> Option<String> {
        match expression {
            Expr::Variable(name) => Some(name.clone()),
            Expr::Get { object, name } => Some(format!("{}.{}", expression_name(object)?, name)),
            _ => None,
        }
    }

    fn check_expr(
        expression: &Expr,
        plan: &PackageLinkPlan,
        all_packages: &HashSet<String>,
        direct: &HashSet<String>,
        imported: &HashSet<String>,
        owner_package: &str,
    ) -> Result<(), String> {
        match expression {
            Expr::Assign { value, .. } | Expr::Unary { right: value, .. } |
            Expr::Grouping(value) => check_expr(value, plan, all_packages, direct, imported, owner_package)?,
            Expr::SetField { value, .. } => check_expr(value, plan, all_packages, direct, imported, owner_package)?,
            Expr::Binary { left, right, .. } => {
                check_expr(left, plan, all_packages, direct, imported, owner_package)?;
                check_expr(right, plan, all_packages, direct, imported, owner_package)?;
            }
            Expr::Call { callee, arguments } => {
                for argument in arguments { check_expr(argument, plan, all_packages, direct, imported, owner_package)?; }
                if let Some(name) = expression_name(callee) {
                    if check_package_access(&name, all_packages, direct, imported, owner_package)?.is_some() {
                        let symbol = plan.symbols.iter().find(|symbol| symbol.qualified_name == name && symbol.kind == "function");
                        match symbol {
                            Some(symbol) => {
                                let expected = symbol.parameter_count.unwrap_or(0);
                                if expected != arguments.len() {
                                    return Err(format!("package function '{name}' expects {expected} argument(s), received {}", arguments.len()));
                                }
                            }
                            None if plan.symbols.iter().any(|symbol| symbol.qualified_name == name && symbol.kind == "structure") =>
                                return Err(format!("'{}' is a structure, not a callable function", name)),
                            None => return Err(format!("package does not export function '{name}'")),
                        }
                    }
                }
                check_expr(callee, plan, all_packages, direct, imported, owner_package)?;
            }
            Expr::List(items) => for item in items { check_expr(item, plan, all_packages, direct, imported, owner_package)?; },
            Expr::Index { collection, index } => {
                check_expr(collection, plan, all_packages, direct, imported, owner_package)?;
                check_expr(index, plan, all_packages, direct, imported, owner_package)?;
            }
            Expr::Get { object, .. } => check_expr(object, plan, all_packages, direct, imported, owner_package)?,
            Expr::StructInit { name, fields } => {
                if check_package_access(name, all_packages, direct, imported, owner_package)?.is_some() {
                    let symbol = plan.symbols.iter().find(|symbol| symbol.qualified_name == *name && symbol.kind == "structure");
                    let structure = match symbol {
                        Some(symbol) => symbol,
                        None if plan.symbols.iter().any(|symbol| symbol.qualified_name == *name && symbol.kind == "function") =>
                            return Err(format!("'{}' is a function, not a structure", name)),
                        None => return Err(format!("package does not export structure '{name}'")),
                    };
                    let mut provided: HashSet<&str> = HashSet::new();
                    for (field, value) in fields {
                        if !provided.insert(field.as_str()) {
                            return Err(format!("field '{field}' is provided more than once to '{name}'"));
                        }
                        if !structure.fields.iter().any(|expected| expected == field) {
                            return Err(format!("structure '{name}' has no field '{field}'"));
                        }
                        check_expr(value, plan, all_packages, direct, imported, owner_package)?;
                    }
                    for expected in &structure.fields {
                        if !provided.contains(expected.as_str()) {
                            return Err(format!("missing field '{expected}' in initializer for '{name}'"));
                        }
                    }
                } else {
                    for (_, value) in fields { check_expr(value, plan, all_packages, direct, imported, owner_package)?; }
                }
            }
            Expr::Integer(_) | Expr::Decimal(_) | Expr::String(_) | Expr::Boolean(_) |
            Expr::Null | Expr::Variable(_) => {}
        }
        Ok(())
    }

    fn check_type_name(
        annotation: &str,
        all_packages: &HashSet<String>,
        direct: &HashSet<String>,
        imported: &HashSet<String>,
        owner_package: &str,
    ) -> Result<(), String> {
        if let Some(element) = annotation.strip_prefix("list<").and_then(|value| value.strip_suffix('>')) {
            if element.is_empty() { return Err("list type annotation requires an element type".into()); }
            return check_type_name(element, all_packages, direct, imported, owner_package);
        }
        if annotation.contains('.') {
            check_package_access(annotation, all_packages, direct, imported, owner_package)?;
        }
        Ok(())
    }

    fn check_stmt(
        statement: &Stmt,
        plan: &PackageLinkPlan,
        all_packages: &HashSet<String>,
        direct: &HashSet<String>,
        imported: &HashSet<String>,
        owner_package: &str,
    ) -> Result<(), String> {
        match statement {
            Stmt::Let { initializer, type_annotation, .. } => {
                if let Some(annotation) = type_annotation {
                    check_type_name(annotation, all_packages, direct, imported, owner_package)?;
                }
                check_expr(initializer, plan, all_packages, direct, imported, owner_package)?;
            }
            Stmt::Print(expression) | Stmt::Expression(expression) =>
                check_expr(expression, plan, all_packages, direct, imported, owner_package)?,
            Stmt::Block(items) => for item in items { check_stmt(item, plan, all_packages, direct, imported, owner_package)?; },
            Stmt::If { condition, then_branch, else_branch } => {
                check_expr(condition, plan, all_packages, direct, imported, owner_package)?;
                check_stmt(then_branch, plan, all_packages, direct, imported, owner_package)?;
                if let Some(branch) = else_branch { check_stmt(branch, plan, all_packages, direct, imported, owner_package)?; }
            }
            Stmt::While { condition, body } => {
                check_expr(condition, plan, all_packages, direct, imported, owner_package)?;
                check_stmt(body, plan, all_packages, direct, imported, owner_package)?;
            }
            Stmt::Function { parameter_types, return_type, body, .. } => {
                for annotation in parameter_types.iter().flatten() {
                    check_type_name(annotation, all_packages, direct, imported, owner_package)?;
                }
                if let Some(annotation) = return_type {
                    check_type_name(annotation, all_packages, direct, imported, owner_package)?;
                }
                for item in body { check_stmt(item, plan, all_packages, direct, imported, owner_package)?; }
            }
            Stmt::Return(value) => if let Some(value) = value { check_expr(value, plan, all_packages, direct, imported, owner_package)?; },
            Stmt::Struct { fields, .. } => {
                for (_, annotation) in fields {
                    check_type_name(annotation, all_packages, direct, imported, owner_package)?;
                }
            }
        }
        Ok(())
    }

    for statement in statements {
        check_stmt(statement, plan, &all_packages, &direct, &imported, owner_package)?;
    }
    Ok(())
}


#[cfg(test)] mod linker_tests {
    use super::*;
    #[test]
    fn builds_link_plan_from_preloaded_package_graph_without_reloading_sources() {
        let root = std::env::temp_dir().join(format!("qorvexa-preloaded-link-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("packages/math")).unwrap();
        fs::write(root.join(MANIFEST), r#"{"schemaVersion":1,"name":"demo","version":"1.0.0","source":"main.qvx","dependencies":{"math":{"path":"packages/math","version":"1.0.0"}}}"#).unwrap();
        fs::write(root.join("main.qvx"), "print(1)").unwrap();
        fs::write(root.join("packages/math").join(MANIFEST), r#"{"schemaVersion":1,"name":"math","version":"1.0.0","source":"lib.qvx"}"#).unwrap();
        fs::write(root.join("packages/math/lib.qvx"), "fn double(x) { return x * 2 }").unwrap();

        let (graph, modules) = load_modules(&root.join(MANIFEST)).unwrap();
        let preloaded = link_loaded_modules(&graph, &modules).unwrap();
        let resolved = link_modules(&root.join(MANIFEST)).unwrap();
        assert_eq!(preloaded, resolved);

        let error = link_loaded_modules(&graph, &[]).unwrap_err();
        assert!(error.contains("exactly one loaded source module"));

        let mut tampered_modules = modules.clone();
        tampered_modules[0].source_path = root.join("main.qvx");
        let error = link_loaded_modules(&graph, &tampered_modules).unwrap_err();
        assert!(error.contains("source path"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test] fn creates_stable_package_qualified_symbol_table() {
        let root = std::env::temp_dir().join(format!("qorvexa-link-{}", std::process::id())); let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("packages/math")).unwrap();
        fs::write(root.join(MANIFEST), r#"{"schemaVersion":1,"name":"demo","version":"1.0.0","source":"main.qvx","dependencies":{"math":{"path":"packages/math","version":"1.0.0"}}}"#).unwrap();
        fs::write(root.join("main.qvx"), "fn main() { return 0 }").unwrap();
        fs::write(root.join("packages/math").join(MANIFEST), r#"{"schemaVersion":1,"name":"math","version":"1.0.0","source":"lib.qvx"}"#).unwrap();
        fs::write(root.join("packages/math/lib.qvx"), "fn double(x) { return x * 2 } struct Point { x: integer }").unwrap();
        let plan = link_modules(&root.join(MANIFEST)).unwrap();
        assert!(plan.symbols.iter().any(|s| s.qualified_name == "math.double" && s.kind == "function"));
        assert!(plan.symbols.iter().any(|s| s.qualified_name == "math.Point" && s.kind == "structure"));
        assert!(plan.packages.iter().any(|p| p.name == "demo" && p.direct_dependencies == vec!["math"]));
        fs::remove_dir_all(root).unwrap();
    }
}


#[cfg(test)]
mod import_validation_tests {
    use super::*;

    fn fixture(label: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("qorvexa-import-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("packages/math")).unwrap();
        fs::write(
            root.join(MANIFEST),
            r#"{"schemaVersion":1,"name":"demo","version":"1.0.0","source":"main.qvx","dependencies":{"math":{"path":"packages/math","version":"1.0.0"}}}"#,
        ).unwrap();
        fs::write(root.join("main.qvx"), "print(1)").unwrap();
        fs::write(
            root.join("packages/math").join(MANIFEST),
            r#"{"schemaVersion":1,"name":"math","version":"1.0.0","source":"lib.qvx"}"#,
        ).unwrap();
        fs::write(
            root.join("packages/math/lib.qvx"),
            "fn double(value: integer) { return value * 2 } struct Point { x: integer, y: integer }",
        ).unwrap();
        root
    }

    fn parse_app(source: &str) -> (Vec<Stmt>, HashMap<String, Vec<String>>) {
        let tokens = Lexer::new(source).scan_tokens().unwrap();
        let mut parser = Parser::new(tokens);
        let statements = parser.parse().unwrap();
        (statements, parser.imports().clone())
    }

    #[test]
    fn validates_imported_function_arity_and_structure_fields() {
        let root = fixture("valid");
        let plan = link_modules(&root.join(MANIFEST)).unwrap();
        let (statements, imports) = parse_app(
            "use math as arithmetic; let point = arithmetic.Point { x: 1, y: 2 }; print(arithmetic.double(3))",
        );
        assert!(validate_imports(&plan, &statements, &imports).is_ok());
        let function = plan.symbols.iter().find(|symbol| symbol.qualified_name == "math.double").unwrap();
        assert_eq!(function.parameter_count, Some(1));
        let structure = plan.symbols.iter().find(|symbol| symbol.qualified_name == "math.Point").unwrap();
        assert_eq!(structure.fields, vec!["x", "y"]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rejects_unknown_export_and_wrong_argument_count() {
        let root = fixture("bad-call");
        let plan = link_modules(&root.join(MANIFEST)).unwrap();
        let (unknown, unknown_imports) = parse_app("use math; print(math.missing(1))");
        assert!(validate_imports(&plan, &unknown, &unknown_imports).unwrap_err().contains("does not export function"));
        let (wrong_arity, arity_imports) = parse_app("use math; print(math.double())");
        assert!(validate_imports(&plan, &wrong_arity, &arity_imports).unwrap_err().contains("expects 1 argument"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rejects_package_references_without_import_and_invalid_structure_fields() {
        let root = fixture("bad-structure");
        let plan = link_modules(&root.join(MANIFEST)).unwrap();
        let (not_imported, imports) = parse_app("print(math.double(2))");
        assert!(validate_imports(&plan, &not_imported, &imports).unwrap_err().contains("must be imported"));
        let (bad_field, bad_imports) = parse_app("use math; let point = math.Point { z: 1 }");
        let error = validate_imports(&plan, &bad_field, &bad_imports).unwrap_err();
        assert!(error.contains("has no field 'z'") || error.contains("missing field 'x'"));
        fs::remove_dir_all(root).unwrap();
    }
}


#[cfg(test)]
mod vm_link_tests {
    use super::*;
    use crate::lexer::Lexer;
    use crate::vm::Vm;

    #[test]
    fn links_package_functions_helpers_structures_and_root_calls_for_vm() {
        let dependency_tokens = Lexer::new(
            "struct Point { x: integer, y: integer } fn double(value: integer) -> integer { return value * 2 } fn create(value: integer) -> Point { return Point { x: value, y: 7 } } fn quadruple(value: integer) -> integer { return double(double(value)) }",
        ).scan_tokens().unwrap();
        let dependency = Parser::new(dependency_tokens).parse().unwrap();
        let root_tokens = Lexer::new(
            "use math as arithmetic; let point = arithmetic.Point { x: 5, y: 6 }; print(arithmetic.double(point.x)); print(arithmetic.create(9).y); print(arithmetic.quadruple(3))",
        ).scan_tokens().unwrap();
        let root = Parser::new(root_tokens).parse().unwrap();

        let program = lower_linked_program(&[("math".into(), dependency)], &root).unwrap();
        let output = Vm::new().run(&program).unwrap();
        assert_eq!(output, vec!["10", "7", "12"]);
    }

    #[test]
    fn executes_cross_package_calls_and_imported_structures_in_vm() {
        let text = Parser::new(Lexer::new(
            "struct Point { x: integer } fn double(value: integer) -> integer { return value * 2 }",
        ).scan_tokens().unwrap()).parse().unwrap();
        let math = Parser::new(Lexer::new(
            "use text as words; fn quadruple(value: integer) -> integer { return words.double(words.double(value)) } fn make(value: integer) -> words.Point { return words.Point { x: value } }",
        ).scan_tokens().unwrap()).parse().unwrap();
        let root = Parser::new(Lexer::new(
            "use math; print(math.quadruple(3)); print(math.make(8).x)",
        ).scan_tokens().unwrap()).parse().unwrap();

        let program = lower_linked_program(
            &[("math".into(), math), ("text".into(), text)],
            &root,
        ).unwrap();
        assert_eq!(Vm::new().run(&program).unwrap(), vec!["12", "8"]);
    }

    #[test]
    fn offsets_labels_across_multiple_package_modules_for_vm() {
        let first = Parser::new(Lexer::new(
            "fn twice(value: integer) -> integer { if (value > 0) { return value * 2 } else { return 0 } }",
        ).scan_tokens().unwrap()).parse().unwrap();
        let second = Parser::new(Lexer::new(
            "fn thrice(value: integer) -> integer { if (value > 0) { return value * 3 } else { return 0 } }",
        ).scan_tokens().unwrap()).parse().unwrap();
        let root = Parser::new(Lexer::new(
            "use first; use second; print(first.twice(4)); print(second.thrice(4))",
        ).scan_tokens().unwrap()).parse().unwrap();
        let program = lower_linked_program(
            &[("first".into(), first), ("second".into(), second)],
            &root,
        ).unwrap();
        assert_eq!(Vm::new().run(&program).unwrap(), vec!["8", "12"]);
    }
}


#[cfg(test)]
mod dependency_import_tests {
    use super::*;

    fn write_package(path: &Path, name: &str, dependencies: &str) {
        fs::create_dir_all(path).unwrap();
        fs::write(
            path.join(MANIFEST),
            format!(r#"{{"schemaVersion":1,"name":"{name}","version":"1.0.0","dependencies":{dependencies}}}"#),
        ).unwrap();
    }

    fn dependency_fixture(label: &str, root_has_text: bool, math_has_text: bool) -> PathBuf {
        let root = std::env::temp_dir().join(format!("qorvexa-dependency-import-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let root_deps = if root_has_text {
            r#"{"math":{"path":"packages/math","version":"1.0.0"},"text":{"path":"packages/text","version":"1.0.0"}}"#
        } else {
            r#"{"math":{"path":"packages/math","version":"1.0.0"}}"#
        };
        let math_deps = if math_has_text {
            r#"{"text":{"path":"deps/text","version":"1.0.0"}}"#
        } else {
            "{}"
        };
        write_package(&root, "demo", root_deps);
        write_package(&root.join("packages/math"), "math", math_deps);
        fs::write(root.join("main.qvx"), "print(1)").unwrap();
        fs::write(root.join("packages/math/math.qvx"), "use text as words; fn doubled(value: integer) -> integer { return words.double(value) }").unwrap();

        let text_dir = if math_has_text {
            root.join("packages/math/deps/text")
        } else {
            root.join("packages/text")
        };
        write_package(&text_dir, "text", "{}");
        fs::write(text_dir.join("text.qvx"), "struct Point { x: integer } fn double(value: integer) -> integer { return value * 2 }").unwrap();

        for (directory, source) in [("packages/math", "math.qvx")] {
            let manifest = root.join(directory).join(MANIFEST);
            let value = fs::read_to_string(&manifest).unwrap();
            fs::write(manifest, value.replace("\"schemaVersion\":1,", &format!("\"schemaVersion\":1,\"source\":\"{source}\","))).unwrap();
        }
        let text_manifest = text_dir.join(MANIFEST);
        let value = fs::read_to_string(&text_manifest).unwrap();
        fs::write(text_manifest, value.replace("\"schemaVersion\":1,", "\"schemaVersion\":1,\"source\":\"text.qvx\",")).unwrap();

        let root_manifest = root.join(MANIFEST);
        let value = fs::read_to_string(&root_manifest).unwrap();
        fs::write(root_manifest, value.replace("\"schemaVersion\":1,", "\"schemaVersion\":1,\"source\":\"main.qvx\",")).unwrap();
        root
    }

    #[test]
    fn allows_a_package_to_import_its_declared_dependency() {
        let root = dependency_fixture("allowed", false, true);
        let plan = link_modules(&root.join(MANIFEST)).unwrap();
        let source = fs::read_to_string(root.join("packages/math/math.qvx")).unwrap();
        let mut parser = Parser::new(Lexer::new(&source).scan_tokens().unwrap());
        let statements = parser.parse().unwrap();
        assert!(validate_package_imports(&plan, "math", &statements, parser.imports()).is_ok());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rejects_an_import_that_is_only_a_sibling_dependency() {
        let root = dependency_fixture("sibling", true, false);
        let plan = link_modules(&root.join(MANIFEST)).unwrap();
        let source = fs::read_to_string(root.join("packages/math/math.qvx")).unwrap();
        let mut parser = Parser::new(Lexer::new(&source).scan_tokens().unwrap());
        let statements = parser.parse().unwrap();
        let error = validate_package_imports(&plan, "math", &statements, parser.imports()).unwrap_err();
        assert!(error.contains("not a direct dependency of 'math'"));
        fs::remove_dir_all(root).unwrap();
    }



    #[test]
    fn validates_package_type_import_visibility_and_aliases() {
        let root = dependency_fixture("type-import", false, true);
        let plan = link_modules(&root.join(MANIFEST)).unwrap();

        let source = "fn needs(value: text.Point) { return value }";
        let mut parser = Parser::new(Lexer::new(source).scan_tokens().unwrap());
        let statements = parser.parse().unwrap();
        let error = validate_package_imports(&plan, "math", &statements, parser.imports()).unwrap_err();
        assert!(error.contains("must be imported by 'math'"));

        let source = "use text as words; fn needs(value: words.Point) { return value }";
        let mut parser = Parser::new(Lexer::new(source).scan_tokens().unwrap());
        let statements = parser.parse().unwrap();
        assert!(validate_package_imports(&plan, "math", &statements, parser.imports()).is_ok());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rejects_unknown_package_namespaces() {
        let root = dependency_fixture("unknown-package", false, true);
        let plan = link_modules(&root.join(MANIFEST)).unwrap();
        let source = "fn bad(value: integer) { return phantom.double(value) }";
        let mut parser = Parser::new(Lexer::new(source).scan_tokens().unwrap());
        let statements = parser.parse().unwrap();
        let error = validate_package_imports(&plan, "math", &statements, parser.imports()).unwrap_err();
        assert!(error.contains("unknown package namespace 'phantom'"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rejects_references_to_a_dependency_that_was_not_imported() {
        let root = dependency_fixture("missing-import", false, true);
        let plan = link_modules(&root.join(MANIFEST)).unwrap();
        let source = "fn bad(value: integer) { return text.double(value) }";
        let mut parser = Parser::new(Lexer::new(source).scan_tokens().unwrap());
        let statements = parser.parse().unwrap();
        let error = validate_package_imports(&plan, "math", &statements, parser.imports()).unwrap_err();
        assert!(error.contains("must be imported by 'math'"));
        fs::remove_dir_all(root).unwrap();
    }
}
