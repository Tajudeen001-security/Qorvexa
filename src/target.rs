//! Declarative target metadata and shared-source build planning for Qorvexa.
//!
//! A target plan describes the backends a project requests. It does not claim
//! that a planned backend can already emit a production artifact.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetKind {
    Browser,
    WebAssembly,
    Android,
    AppleMobile,
    NativeDesktop,
    Server,
    Embedded,
    WasmComponent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupportLevel {
    Planned,
    Experimental,
    Supported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TargetDescriptor {
    pub kind: TargetKind,
    pub name: &'static str,
    pub support: SupportLevel,
    pub requires_platform_sdk: bool,
    pub intended_outputs: &'static [&'static str],
    pub backend_note: &'static str,
}

/// "web" is the programmer-facing name; "browser" remains a compatibility alias.
pub const TARGETS: &[TargetDescriptor] = &[
    TargetDescriptor {
        kind: TargetKind::Browser,
        name: "web",
        support: SupportLevel::Experimental,
        requires_platform_sdk: false,
        intended_outputs: &["website", "browser application", "progressive web application"],
        backend_note: "Qorvexa UI manifests and the first-party browser runtime",
    },
    TargetDescriptor {
        kind: TargetKind::Browser,
        name: "browser",
        support: SupportLevel::Experimental,
        requires_platform_sdk: false,
        intended_outputs: &["website", "browser application"],
        backend_note: "compatibility alias for the web target",
    },
    TargetDescriptor {
        kind: TargetKind::WebAssembly,
        name: "wasm",
        support: SupportLevel::Planned,
        requires_platform_sdk: false,
        intended_outputs: &["portable WebAssembly module", "browser compute module"],
        backend_note: "Qorvexa IR to WebAssembly compiler and host ABI",
    },
    TargetDescriptor {
        kind: TargetKind::WasmComponent,
        name: "wasm-component",
        support: SupportLevel::Planned,
        requires_platform_sdk: false,
        intended_outputs: &["WebAssembly component"],
        backend_note: "component model, WIT interfaces and capability imports",
    },
    TargetDescriptor {
        kind: TargetKind::Android,
        name: "android",
        support: SupportLevel::Planned,
        requires_platform_sdk: true,
        intended_outputs: &["native Android application", "Android library"],
        backend_note: "Qorvexa native UI renderer, Android SDK and JNI host",
    },
    TargetDescriptor {
        kind: TargetKind::AppleMobile,
        name: "ios",
        support: SupportLevel::Planned,
        requires_platform_sdk: true,
        intended_outputs: &["native iOS application", "iOS framework"],
        backend_note: "Qorvexa native UI renderer and Apple SDK host",
    },
    TargetDescriptor {
        kind: TargetKind::NativeDesktop,
        name: "desktop",
        support: SupportLevel::Planned,
        requires_platform_sdk: true,
        intended_outputs: &["Windows application", "macOS application", "Linux application", "native library"],
        backend_note: "Qorvexa desktop windowing, input, graphics and packaging adapters",
    },
    TargetDescriptor {
        kind: TargetKind::Server,
        name: "server",
        support: SupportLevel::Experimental,
        requires_platform_sdk: false,
        intended_outputs: &["backend service", "API service", "command-line service", "worker"],
        backend_note: "Qorvexa server runtime, HTTP host and backend framework",
    },
    TargetDescriptor {
        kind: TargetKind::Embedded,
        name: "embedded",
        support: SupportLevel::Planned,
        requires_platform_sdk: true,
        intended_outputs: &["embedded firmware", "device application"],
        backend_note: "no_std runtime profile, hardware abstraction and board support",
    },
];

pub fn find_target(name: &str) -> Option<&'static TargetDescriptor> {
    TARGETS.iter().find(|target| target.name == name)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UniversalBuildPlan {
    pub targets: Vec<&'static TargetDescriptor>,
    /// Qorvexa source modules are shared; target adapters are selected at build time.
    pub shared_qorvexa_source: bool,
    pub platform_adapters_required: bool,
}

impl UniversalBuildPlan {
    pub fn has_experimental_targets(&self) -> bool {
        self.targets.iter().any(|target| target.support != SupportLevel::Supported)
    }

    pub fn has_planned_targets(&self) -> bool {
        self.targets.iter().any(|target| target.support == SupportLevel::Planned)
    }
}

/// Validate a requested target set and preserve the caller's target order.
/// This is a planning API only; it does not emit platform binaries.
pub fn plan_targets(names: &[&str]) -> Result<UniversalBuildPlan, String> {
    if names.is_empty() {
        return Err("at least one Qorvexa build target must be selected".into());
    }
    let mut targets = Vec::with_capacity(names.len());
    for name in names {
        let name = name.trim();
        if name.is_empty() {
            return Err("build target names cannot be empty".into());
        }
        let target = find_target(name)
            .ok_or_else(|| format!("unknown Qorvexa build target '{name}'"))?;
        if targets.iter().any(|prior: &&TargetDescriptor| prior.kind == target.kind) {
            return Err(format!("build target '{name}' duplicates an already selected target or compatibility alias"));
        }
        targets.push(target);
    }
    let platform_adapters_required = targets.iter().any(|target| target.requires_platform_sdk);
    Ok(UniversalBuildPlan {
        targets,
        shared_qorvexa_source: true,
        platform_adapters_required,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_names_are_unique_and_non_empty() {
        for (index, target) in TARGETS.iter().enumerate() {
            assert!(!target.name.trim().is_empty());
            assert!(!target.intended_outputs.is_empty());
            assert!(!target.intended_outputs.iter().any(|output| output.trim().is_empty()));
            assert!(!TARGETS[..index].iter().any(|prior| prior.name == target.name));
        }
    }

    #[test]
    fn mobile_targets_require_real_platform_sdks() {
        assert!(find_target("android").unwrap().requires_platform_sdk);
        assert!(find_target("ios").unwrap().requires_platform_sdk);
    }

    #[test]
    fn implemented_vertical_slices_are_experimental_not_supported() {
        assert_eq!(find_target("web").unwrap().support, SupportLevel::Experimental);
        assert_eq!(find_target("server").unwrap().support, SupportLevel::Experimental);
        assert!(TARGETS.iter().all(|target| target.support != SupportLevel::Supported));
    }

    #[test]
    fn target_lookup_is_exact() {
        assert_eq!(find_target("web").unwrap().kind, TargetKind::Browser);
        assert_eq!(find_target("browser").unwrap().kind, TargetKind::Browser);
        assert!(find_target("Android").is_none());
        assert!(find_target("unknown").is_none());
    }

    #[test]
    fn universal_plan_preserves_one_shared_source_across_platforms() {
        let plan = plan_targets(&["web", "android", "ios", "desktop", "server"]).unwrap();
        assert!(plan.shared_qorvexa_source);
        assert!(plan.platform_adapters_required);
        assert_eq!(plan.targets.len(), 5);
        assert!(plan.has_planned_targets());
        assert!(plan.has_experimental_targets());
    }

    #[test]
    fn target_plan_rejects_empty_unknown_and_duplicate_targets() {
        assert!(plan_targets(&[]).is_err());
        assert!(plan_targets(&["web", ""]).is_err());
        assert!(plan_targets(&["web", "web"]).is_err());
        assert!(plan_targets(&["quantum"]).is_err());
    }

    #[test]
    fn server_and_web_do_not_require_mobile_sdks() {
        let plan = plan_targets(&["web", "server"]).unwrap();
        assert!(!plan.platform_adapters_required);
    }
}
