//! Lightweight, dependency-free security checks for Qorvexa source and config files.
//! This is a heuristic scanner, not a substitute for review or a full SAST engine.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    High,
    Medium,
    Low,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::High => "HIGH",
            Severity::Medium => "MEDIUM",
            Severity::Low => "LOW",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub rule: &'static str,
    pub severity: Severity,
    pub line: usize,
    pub message: &'static str,
    pub remediation: &'static str,
}

/// Inspect source text for common security mistakes. Findings intentionally
/// omit the matched text so a scan does not echo a detected credential.
pub fn scan(source: &str) -> Vec<Finding> {
    let mut findings = Vec::new();

    for (index, line) in source.lines().enumerate() {
        let line_number = index + 1;
        let lower = line.to_ascii_lowercase();
        let trimmed = lower.trim();

        // Ignore comments for most rules to reduce obvious false positives.
        let active = !trimmed.starts_with("//") && !trimmed.starts_with('#');

        if active && looks_like_hardcoded_secret(trimmed) {
            findings.push(Finding {
                rule: "QXSEC001",
                severity: Severity::High,
                line: line_number,
                message: "Possible hard-coded credential or secret",
                remediation: "Load secrets from environment variables or a secret manager; rotate any real exposed credential.",
            });
        }

        if active && (lower.contains("danger_accept_invalid_certs")
            || lower.contains("verify_tls = false")
            || lower.contains("tls_verify=false")
            || lower.contains("ssl_verify=false")
            || lower.contains("curl -k ")
            || lower.contains("curl --insecure"))
        {
            findings.push(Finding {
                rule: "QXSEC002",
                severity: Severity::High,
                line: line_number,
                message: "TLS certificate verification may be disabled",
                remediation: "Keep certificate verification enabled and fix the trust configuration instead.",
            });
        }

        if active && lower.contains("http://")
            && !lower.contains("localhost")
            && !lower.contains("127.0.0.1")
            && !lower.contains("example.com")
        {
            findings.push(Finding {
                rule: "QXSEC003",
                severity: Severity::Medium,
                line: line_number,
                message: "Plain HTTP URL may expose traffic to interception",
                remediation: "Prefer HTTPS for network traffic; use HTTP only where transport security is not required.",
            });
        }

        if active && (lower.contains("chmod 777")
            || lower.contains("permissions = \"*\"")
            || lower.contains("allow_all = true")
            || lower.contains("allow-all: true"))
        {
            findings.push(Finding {
                rule: "QXSEC004",
                severity: Severity::High,
                line: line_number,
                message: "Potentially over-broad permissions",
                remediation: "Apply least privilege and grant only the specific access required.",
            });
        }

        if active && (lower.contains("eval(")
            || lower.contains("eval (")
            || lower.contains("exec(")
            || lower.contains("shell=true")
            || lower.contains("shell = true"))
        {
            findings.push(Finding {
                rule: "QXSEC005",
                severity: Severity::Medium,
                line: line_number,
                message: "Dynamic evaluation or shell execution may enable injection",
                remediation: "Avoid evaluating untrusted strings; use structured APIs and validate inputs.",
            });
        }

        if active && (line.contains("-----BEGIN PRIVATE KEY-----")
            || line.contains("-----BEGIN RSA PRIVATE KEY-----")
            || line.contains("-----BEGIN OPENSSH PRIVATE KEY-----"))
        {
            findings.push(Finding {
                rule: "QXSEC006",
                severity: Severity::High,
                line: line_number,
                message: "Private-key material appears in source",
                remediation: "Remove the key from source control, rotate it, and use a secure secret store.",
            });
        }

        if active && (lower.contains("bind(\"0.0.0.0\"")
            || lower.contains("host = \"0.0.0.0\"")
            || lower.contains("listen(\"0.0.0.0\""))
        {
            findings.push(Finding {
                rule: "QXSEC007",
                severity: Severity::Low,
                line: line_number,
                message: "Service may listen on every network interface",
                remediation: "Confirm public exposure is intentional and enforce firewall and authentication controls.",
            });
        }

        if active && (lower.contains("access-control-allow-origin: *")
            || lower.contains("allow_origins = [\"*\"]")
            || lower.contains("cors = \"*\"")
            || lower.contains("allow_origin = \"*\""))
        {
            findings.push(Finding {
                rule: "QXSEC008",
                severity: Severity::Medium,
                line: line_number,
                message: "Wildcard cross-origin policy may expose an API to unintended browser origins",
                remediation: "Allow only the specific trusted origins required by the application and review credentialed requests.",
            });
        }

        if active && (lower.contains("auth_enabled = false")
            || lower.contains("authentication_enabled = false")
            || lower.contains("require_auth = false")
            || lower.contains("verify_auth = false"))
        {
            findings.push(Finding {
                rule: "QXSEC009",
                severity: Severity::High,
                line: line_number,
                message: "Authentication appears to be disabled",
                remediation: "Require authentication on protected routes and add an explicit, reviewed exception only for intentionally public endpoints.",
            });
        }

        if active && (lower.contains("debug = true")
            || lower.contains("debug=true")
            || lower.contains("debug_mode = true")
            || lower.contains("debug_mode=true"))
        {
            findings.push(Finding {
                rule: "QXSEC010",
                severity: Severity::Medium,
                line: line_number,
                message: "Debug mode appears to be enabled",
                remediation: "Disable debug mode in production and ensure errors do not disclose secrets or internal details.",
            });
        }

        if active && (lower.contains("md5(")
            || lower.contains("md5::")
            || lower.contains("sha1(")
            || lower.contains("sha1::"))
        {
            findings.push(Finding {
                rule: "QXSEC011",
                severity: Severity::Medium,
                line: line_number,
                message: "MD5 or SHA-1 use detected; these hashes are unsuitable for security-sensitive collision resistance",
                remediation: "For passwords use a dedicated password-hashing scheme; for signatures or integrity-sensitive uses select a modern, context-appropriate algorithm.",
            });
        }
    }

    findings
}

fn looks_like_hardcoded_secret(line: &str) -> bool {
    let assignment = line.contains('=');
    if !assignment {
        return false;
    }

    let secret_name = [
        "password", "passwd", "api_key", "apikey", "access_token",
        "auth_token", "client_secret", "secret_key", "private_key",
        "bearer_token",
    ].iter().any(|name| line.contains(name));

    let has_literal = line.contains('"') || line.contains('\'');
    let looks_placeholder = [
        "your_", "example", "placeholder", "changeme", "change_me",
        "redacted", "process.env", "env(", "secret://",
    ].iter().any(|placeholder| line.contains(placeholder));

    secret_name && has_literal && !looks_placeholder
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_secret_without_echoing_credential() {
        let findings = scan("let api_key = \"real-looking-value\";");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].rule, "QXSEC001");
        assert_eq!(findings[0].severity, Severity::High);
        assert!(!format!("{:?}", findings[0]).contains("real-looking-value"));
    }

    #[test]
    fn ignores_common_secret_placeholders_and_comments() {
        assert!(scan("// api_key = \"example\"").is_empty());
        assert!(scan("let api_key = \"YOUR_API_KEY\";").is_empty());
    }

    #[test]
    fn flags_disabled_tls_and_plain_http() {
        let findings = scan("verify_tls = false\nlet endpoint = \"http://service.internal\";");
        assert!(findings.iter().any(|f| f.rule == "QXSEC002"));
        assert!(findings.iter().any(|f| f.rule == "QXSEC003"));
    }

    #[test]
    fn flags_injection_and_overbroad_permissions() {
        let findings = scan("shell = true\nallow_all = true");
        assert!(findings.iter().any(|f| f.rule == "QXSEC004"));
        assert!(findings.iter().any(|f| f.rule == "QXSEC005"));
    }

    #[test]
    fn reports_line_numbers() {
        let findings = scan("# heading\nprint(1)\nlet password = \"something\";");
        assert_eq!(findings[0].line, 3);
    }

    #[test]
    fn detects_wildcard_cors_and_disabled_authentication() {
        let findings = scan("allow_origins = [\"*\"]\nrequire_auth = false");
        assert!(findings.iter().any(|finding| finding.rule == "QXSEC008"));
        assert!(findings.iter().any(|finding| finding.rule == "QXSEC009" && finding.severity == Severity::High));
    }

    #[test]
    fn detects_debug_mode_and_legacy_hashes() {
        let findings = scan("debug_mode = true\nlet digest = sha1(data)");
        assert!(findings.iter().any(|finding| finding.rule == "QXSEC010"));
        assert!(findings.iter().any(|finding| finding.rule == "QXSEC011"));
    }
}


/// Inspect local log/trace text for defensive incident-triage indicators.
/// Does not connect to hosts, execute commands, or print raw log lines.
pub fn scan_trace(source: &str) -> Vec<Finding> {
    use std::collections::HashMap;

    let mut findings = Vec::new();
    let mut auth_failures: HashMap<String, (usize, usize)> = HashMap::new();
    let mut threshold_reported = false;

    for (index, line) in source.lines().enumerate() {
        let line_number = index + 1;
        let lower = line.to_ascii_lowercase();
        let auth_failure = [
            "failed login", "login failed", "authentication failed",
            "invalid password", "invalid credentials", "login failure",
            "auth_failure", "authentication error",
        ].iter().any(|needle| lower.contains(needle));

        if auth_failure {
            if let Some(address) = ipv4_in_line(line) {
                let entry = auth_failures.entry(address).or_insert((0, line_number));
                entry.0 = entry.0.saturating_add(1);
                if entry.0 == 5 && !threshold_reported {
                    findings.push(Finding {
                        rule: "QXTRACE001",
                        severity: Severity::High,
                        line: line_number,
                        message: "At least five authentication failures from one IPv4 address; review for possible brute-force activity",
                        remediation: "Correlate with successful logins and account activity; apply rate limits or temporary blocks through your approved security controls.",
                    });
                    threshold_reported = true;
                } else if entry.0 == 5 {
                    findings.push(Finding {
                        rule: "QXTRACE001",
                        severity: Severity::High,
                        line: line_number,
                        message: "Another source address reached the authentication-failure threshold",
                        remediation: "Correlate with successful logins and account activity; apply rate limits or temporary blocks through your approved security controls.",
                    });
                }
            }
        }

        let indicators: [(&str, Severity, &str, &str); 4] = [
            ("../", Severity::Medium, "QXTRACE002", "Path traversal pattern appears in a log entry"),
            ("union select", Severity::High, "QXTRACE003", "Possible SQL-injection probe appears in a log entry"),
            ("<script", Severity::Medium, "QXTRACE004", "Possible script-injection probe appears in a log entry"),
            ("powershell -enc", Severity::Medium, "QXTRACE005", "Encoded PowerShell invocation appears in a log entry"),
        ];
        for (needle, severity, rule, message) in indicators {
            if lower.contains(needle) {
                let remediation = match rule {
                    "QXTRACE002" => "Check the affected route and ensure file paths are normalized and confined to an allowed directory.",
                    "QXTRACE003" => "Review the request and confirm database access uses parameterized queries.",
                    "QXTRACE004" => "Check input handling and output encoding; confirm the probe did not execute in a browser.",
                    _ => "Validate the host alert against endpoint telemetry and your approved incident-response procedure.",
                };
                findings.push(Finding {
                    rule,
                    severity,
                    line: line_number,
                    message,
                    remediation,
                });
                // Report one finding per rule per line, even if the pattern repeats.
            }
        }
    }
    findings
}

fn ipv4_in_line(line: &str) -> Option<String> {
    for token in line.split(|ch: char| !(ch.is_ascii_digit() || ch == '.')) {
        let octets: Vec<&str> = token.split('.').collect();
        if octets.len() != 4 || octets.iter().any(|part| part.is_empty() || part.len() > 3) {
            continue;
        }
        let mut valid = true;
        for part in &octets {
            match part.parse::<u16>() {
                Ok(value) if value <= 255 => {}
                _ => { valid = false; break; }
            }
        }
        if valid {
            return Some(token.to_string());
        }
    }
    None
}

#[cfg(test)]
mod trace_tests {
    use super::*;

    #[test]
    fn detects_repeated_auth_failures_without_echoing_ip_or_log() {
        let logs = (0..5)
            .map(|_| "2026-10-22 12:00:00 203.0.113.8 authentication failed")
            .collect::<Vec<_>>()
            .join("\n");
        let findings = scan_trace(&logs);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].rule, "QXTRACE001");
        assert_eq!(findings[0].line, 5);
        assert!(!format!("{:?}", findings).contains("203.0.113.8"));
    }

    #[test]
    fn detects_common_web_attack_probes() {
        let findings = scan_trace("GET /../../etc/passwd\nGET /search?q= UNION SELECT password FROM users\nGET /?x=<script>");
        assert!(findings.iter().any(|finding| finding.rule == "QXTRACE002"));
        assert!(findings.iter().any(|finding| finding.rule == "QXTRACE003"));
        assert!(findings.iter().any(|finding| finding.rule == "QXTRACE004"));
    }

    #[test]
    fn ignores_valid_single_auth_failure_below_threshold() {
        let findings = scan_trace("10.0.0.8 authentication failed");
        assert!(findings.is_empty());
    }

    #[test]
    fn ipv4_parser_rejects_invalid_addresses() {
        assert_eq!(ipv4_in_line("source 192.168.1.20 auth failed"), Some("192.168.1.20".into()));
        assert_eq!(ipv4_in_line("source 999.168.1.20 auth failed"), None);
    }
}
