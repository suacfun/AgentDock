//! Filter complete CLI records before they enter history or a UI cache.
use std::borrow::Cow;
use std::sync::LazyLock;

use regex::Regex;

const MASK: &str = "[redacted]";
static CONTROL: LazyLock<Result<Regex, regex::Error>> = LazyLock::new(|| {
    Regex::new(r"\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07]*(?:\x07|$))|[\x00-\x08\x0b-\x1f\x7f]")
});
static CREDENTIAL: LazyLock<Result<Regex, regex::Error>> = LazyLock::new(|| {
    Regex::new(concat!(
        r#"(?i)(?:authorization|cookie|api[-_]?key|access[-_]?key(?:[-_]?id)?|secret(?:[-_]?key)?|token|password|passwd|private[-_]?key|credential|session[-_]?id)["']?\s*[:=]"#,
        r"|\b(?:basic|bearer)\s+\S{4,}|--(?:api[-_]?key|password|token|secret|access[-_]?token)\s+\S+",
        r"|\b(?:sk-|gh[pousr]_|github_pat_|xox[baprs]-|AIza|AKIA)[a-z0-9_.-]{8,}",
        r"|\beyJ[a-z0-9_-]{5,}\.[a-z0-9_-]+\.[a-z0-9_-]+",
        r"|://[^\s/@]+@[^\s/]+|-----BEGIN [A-Z ]*PRIVATE KEY-----",
    ))
});

/// Mask the entire record since values may contain quotes or whitespace.
pub fn display_text(text: &str) -> Cow<'_, str> {
    let (Ok(control), Ok(credential)) = (&*CONTROL, &*CREDENTIAL) else {
        return Cow::Borrowed(MASK);
    };
    let clean = control.replace_all(text, "");
    if credential.is_match(&clean) {
        Cow::Borrowed(MASK)
    } else {
        clean
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_complete_credentials_including_colored_headers() {
        for line in [
            "Authorization: Bearer hidden",
            "API_\x1b[31mKEY\x1b[0m=hidden",
            "url https://name:hidden@example.test/",
            r#"{"accessToken": "hidden value with spaces"}"#,
            "git --token hidden",
            "SET COOKIE: hidden",
            "code sk-1234567890",
            "https://example.test?token=hidden",
        ] {
            assert_eq!(display_text(line), MASK, "{line}");
        }
        assert_eq!(display_text("分析任务 \x1b[32mdone\x1b[0m"), "分析任务 done");
    }
}
