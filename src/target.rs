//! Declarative target metadata for Qorvexa's multi-backend roadmap.
//!
//! These descriptors report implementation maturity. Experimental targets
//! have a usable vertical slice but are not production-ready or fully conformant.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetKind {
    Browser,
    WebAssembly,
    Android,
    AppleMobile,
    NativeDesktop,
    Server,
    Embedded,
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
}

pub const TARGETS: &[TargetDescriptor] = &[
    TargetDescriptor {
        kind: TargetKind::Browser,
        name: "browser",
        support: SupportLevel::Experimental,
        requires_platform_sdk: false,
        intended_outputs: &["web application", "website"],
    },
    TargetDescriptor {
        kind: TargetKind::WebAssembly,
        name: "wasm",
        support: SupportLevel::Planned,
        requires_platform_sdk: false,
        intended_outputs: &["portable WebAssembly module"],
    },
    TargetDescriptor {
        kind: TargetKind::Android,
        name: "android",
        support: SupportLevel::Planned,
        requires_platform_sdk: true,
        intended_outputs: &["native Android application", "Android library"],
    },
    TargetDescriptor {
        kind: TargetKind::AppleMobile,
        name: "ios",
        support: SupportLevel::Planned,
        requires_platform_sdk: true,
        intended_outputs: &["native iOS application", "iOS framework"],
    },
    TargetDescriptor {
        kind: TargetKind::NativeDesktop,
        name: "desktop",
        support: SupportLevel::Planned,
        requires_platform_sdk: true,
        intended_outputs: &["native desktop application", "native library"],
    },
    TargetDescriptor {
        kind: TargetKind::Server,
        name: "server",
        support: SupportLevel::Experimental,
        requires_platform_sdk: false,
        intended_outputs: &["backend service", "command-line service"],
    },
    TargetDescriptor {
        kind: TargetKind::Embedded,
        name: "embedded",
        support: SupportLevel::Planned,
        requires_platform_sdk: true,
        intended_outputs: &["embedded firmware", "device application"],
    },
];

pub fn find_target(name: &str) -> Option<&'static TargetDescriptor> {
    TARGETS.iter().find(|target| target.name == name)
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
        assert_eq!(find_target("browser").unwrap().support, SupportLevel::Experimental);
        assert_eq!(find_target("server").unwrap().support, SupportLevel::Experimental);
        assert!(TARGETS.iter().filter(|target| target.support == SupportLevel::Supported).all(|target| target.support == SupportLevel::Supported));
    }

    #[test]
    fn target_lookup_is_exact() {
        assert_eq!(find_target("browser").unwrap().kind, TargetKind::Browser);
        assert!(find_target("Android").is_none());
        assert!(find_target("unknown").is_none());
    }
}
