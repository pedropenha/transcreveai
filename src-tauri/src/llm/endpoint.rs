//! Transport rule for AI provider endpoints (FR-011-06): HTTPS only, except
//! plain `http://` to this same computer (Ollama and other local servers).
//!
//! The custom provider's address is typed by the user, so it is checked twice:
//! when it is saved, and again by `llm_client::create_client` before any
//! request. The second check covers addresses stored before this rule existed.

use reqwest::Url;
use std::net::IpAddr;

/// Redirect hops followed before giving up (reqwest's own default).
const MAX_REDIRECTS: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(crate) enum EndpointError {
    #[error("the provider address is not a valid URL")]
    Invalid,
    #[error("the provider address must use https:// (http:// is only accepted for this computer)")]
    Insecure,
}

/// Accept `https://…`, or `http://` when the host is this computer. The error
/// never quotes the address: a pasted URL can carry credentials.
pub(crate) fn validate_base_url(raw: &str) -> Result<(), EndpointError> {
    let url = Url::parse(raw.trim()).map_err(|_| EndpointError::Invalid)?;
    if url.host_str().is_none_or(str::is_empty) {
        return Err(EndpointError::Invalid);
    }
    match url.scheme() {
        "https" => Ok(()),
        "http" if is_loopback(&url) => Ok(()),
        _ => Err(EndpointError::Insecure),
    }
}

/// Whether requests to `raw` stay on this computer.
pub(crate) fn is_local(raw: &str) -> bool {
    Url::parse(raw.trim()).is_ok_and(|url| is_loopback(&url))
}

/// A redirect may not leave TLS, nor send a remote provider's request (key and
/// text included) to a server on this computer. The other way around is refused
/// too: what the user keeps on this computer, offline mode included, stays here.
fn redirect_allowed(from: &Url, to: &Url) -> bool {
    let is_local = is_loopback(to);
    is_local == is_loopback(from)
        && match to.scheme() {
            "https" => true,
            "http" => is_local,
            _ => false,
        }
}

pub(crate) fn redirect_policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() > MAX_REDIRECTS {
            return attempt.error("too many redirects");
        }
        let allowed = attempt
            .previous()
            .last()
            .is_some_and(|from| redirect_allowed(from, attempt.url()));
        if allowed {
            attempt.follow()
        } else {
            attempt.error(EndpointError::Insecure)
        }
    })
}

/// `localhost`, `127.0.0.0/8` or `::1`. Compares the parsed host, so
/// `localhost.example.com` and `http://localhost@example.com` do not pass.
fn is_loopback(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    host.trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<IpAddr>()
        .is_ok_and(|ip| ip.is_loopback())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(raw: &str) -> Url {
        Url::parse(raw).unwrap()
    }

    /// AC-011-06.
    #[test]
    fn rejects_plain_http_to_a_remote_host() {
        for raw in [
            "http://api.exemplo.com",
            "http://192.168.0.10:11434/v1",
            "http://localhost.exemplo.com/v1",
            "http://localhost@exemplo.com/v1",
            "ftp://exemplo.com",
        ] {
            assert_eq!(
                validate_base_url(raw),
                Err(EndpointError::Insecure),
                "{raw}"
            );
        }
    }

    #[test]
    fn local_servers_are_recognized() {
        assert!(is_local(" http://localhost:11434/v1 "));
        assert!(is_local("https://127.0.0.1/v1"));
        assert!(!is_local("https://api.openai.com/v1"));
        assert!(!is_local("localhost"));
    }

    /// AC-011-06.
    #[test]
    fn accepts_https_and_http_on_this_computer() {
        for raw in [
            "https://api.openai.com/v1",
            " https://api.openai.com/v1 ",
            "http://localhost:11434/v1",
            "http://LOCALHOST:11434/v1",
            "http://127.0.0.1:8080",
            "http://[::1]:8080/v1",
        ] {
            assert_eq!(validate_base_url(raw), Ok(()), "{raw}");
        }
    }

    #[test]
    fn rejects_text_that_is_not_a_url() {
        for raw in ["", "   ", "api.openai.com/v1", "https://"] {
            assert_eq!(validate_base_url(raw), Err(EndpointError::Invalid), "{raw}");
        }
    }

    #[test]
    fn error_text_never_quotes_the_address() {
        let error = validate_base_url("http://user:segredo@exemplo.com").unwrap_err();
        assert!(!error.to_string().contains("segredo"));
    }

    #[test]
    fn redirects_cannot_leave_tls_nor_cross_the_border_of_this_computer() {
        let remote = url("https://api.exemplo.com/v1");
        let local = url("http://localhost:11434/v1");
        assert!(redirect_allowed(&remote, &url("https://outro.com/v1")));
        assert!(redirect_allowed(&local, &url("http://127.0.0.1:11434/api")));
        assert!(!redirect_allowed(
            &remote,
            &url("http://api.exemplo.com/v1")
        ));
        assert!(!redirect_allowed(&remote, &local));
        assert!(!redirect_allowed(&remote, &url("https://localhost/v1")));
        assert!(!redirect_allowed(&local, &remote));
        assert!(!redirect_allowed(&remote, &url("ftp://api.exemplo.com")));
    }
}
