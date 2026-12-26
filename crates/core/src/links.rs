use serde::{Deserialize, Serialize};
use url::Url;

use crate::CoreError;

const ALLOWED_SCHEMES: &[&str] = &["http", "https", "mailto"];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ExternalUrlInfo {
    pub url: String,
    pub host: Option<String>,
    pub has_userinfo: bool,
}

fn is_forbidden_url_char(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{061C}'
                | '\u{180E}'
                | '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{2069}'
                | '\u{FEFF}'
        )
}

/// Validates and normalizes an external link URL, returning its display host and userinfo flag.
/// Only `http`, `https`, and `mailto` are permitted.
pub fn validate_external_url_info(raw: &str) -> Result<ExternalUrlInfo, CoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CoreError::BlockedUrl("empty URL"));
    }
    if trimmed.chars().any(is_forbidden_url_char) {
        return Err(CoreError::BlockedUrl(
            "URL contains control or invisible formatting characters",
        ));
    }

    let parsed = Url::parse(trimmed).map_err(|_| CoreError::BlockedUrl("invalid URL"))?;
    let scheme = parsed.scheme();
    if !ALLOWED_SCHEMES.contains(&scheme) {
        return Err(CoreError::BlockedUrl(
            "only http, https, and mailto links are allowed",
        ));
    }

    let host = parsed.host_str().map(ToString::to_string);
    if matches!(scheme, "http" | "https") && host.is_none() {
        return Err(CoreError::BlockedUrl("URL is missing a host"));
    }

    let normalized = parsed.to_string();
    if normalized.chars().any(is_forbidden_url_char) {
        return Err(CoreError::BlockedUrl(
            "URL contains control or invisible formatting characters",
        ));
    }

    let has_userinfo = !parsed.username().is_empty() || parsed.password().is_some();

    Ok(ExternalUrlInfo {
        url: normalized,
        host,
        has_userinfo,
    })
}

/// Validates and normalizes an external link URL.
/// Only `http`, `https`, and `mailto` are permitted.
pub fn validate_external_url(raw: &str) -> Result<String, CoreError> {
    validate_external_url_info(raw).map(|info| info.url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_http_https_and_mailto() {
        assert_eq!(
            validate_external_url("https://example.com/path?a=1").unwrap(),
            "https://example.com/path?a=1"
        );
        assert_eq!(
            validate_external_url("http://example.com").unwrap(),
            "http://example.com/"
        );
        assert_eq!(
            validate_external_url("mailto:hello@example.com").unwrap(),
            "mailto:hello@example.com"
        );
    }

    #[test]
    fn rejects_dangerous_and_unlisted_schemes() {
        for bad in [
            "",
            "javascript:alert(1)",
            "JaVaScRiPt:alert(1)",
            "vbscript:msgbox(1)",
            "data:text/html,<script>alert(1)</script>",
            "file:///etc/passwd",
            "tel:+15551234567",
            "ftp://example.com/file",
            "//evil.example/path",
            "https://example.com/\nnewline",
            "relative/path.md",
        ] {
            assert!(
                validate_external_url(bad).is_err(),
                "expected rejection for {bad:?}"
            );
        }
    }
}
