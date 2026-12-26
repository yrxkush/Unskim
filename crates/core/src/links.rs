use url::Url;

use crate::CoreError;

const ALLOWED_SCHEMES: &[&str] = &["http", "https", "mailto"];

/// Validates and normalizes an external link URL.
/// Only `http`, `https`, and `mailto` are permitted.
pub fn validate_external_url(raw: &str) -> Result<String, CoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CoreError::BlockedUrl("empty URL"));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(CoreError::BlockedUrl("URL contains control characters"));
    }

    let parsed = Url::parse(trimmed).map_err(|_| CoreError::BlockedUrl("invalid URL"))?;
    let scheme = parsed.scheme();
    if !ALLOWED_SCHEMES.contains(&scheme) {
        return Err(CoreError::BlockedUrl(
            "only http, https, and mailto links are allowed",
        ));
    }

    if matches!(scheme, "http" | "https") && parsed.host_str().is_none() {
        return Err(CoreError::BlockedUrl("URL is missing a host"));
    }

    Ok(parsed.to_string())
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
