use crate::domain::cache::MAX_SOURCE_BYTES;
use crate::domain::errors::ImageError;
use std::sync::Arc;
use std::time::Duration;
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig};

const TIMEOUT: Duration = Duration::from_secs(10);
const MAX_REDIRECTS: u32 = 3;

/// An agent that only speaks https, trusts the system certificate store and gives up after
/// ten seconds.
pub(super) fn build_agent() -> Agent {
    let tls = TlsConfig::builder()
        .root_certs(RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
        .build();
    Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .max_redirects(MAX_REDIRECTS)
        .https_only(true)
        .user_agent(concat!("cranky/", env!("CARGO_PKG_VERSION")))
        .tls_config(tls)
        .build()
        .new_agent()
}

/// The body of `url`, refusing one over [`MAX_SOURCE_BYTES`].
pub(super) fn get(agent: &Agent, url: &str) -> Result<Vec<u8>, ImageError> {
    let fetch_error = |error: ureq::Error| ImageError::Fetch {
        url: url.to_owned(),
        reason: error.to_string(),
    };
    let mut response = agent.get(url).call().map_err(fetch_error)?;
    response
        .body_mut()
        .with_config()
        .limit(MAX_SOURCE_BYTES)
        .read_to_vec()
        .map_err(fetch_error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unreachable_host_is_a_fetch_error() {
        let agent = build_agent();
        assert!(matches!(
            get(&agent, "https://127.0.0.1:1/x"),
            Err(ImageError::Fetch { .. })
        ));
    }

    #[test]
    fn plain_http_is_refused() {
        let agent = build_agent();
        assert!(matches!(
            get(&agent, "http://127.0.0.1:1/x"),
            Err(ImageError::Fetch { .. })
        ));
    }
}
