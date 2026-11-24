//! TLS for HTTPS and WSS: rustls with the operating system's certificate verifier, one
//! configuration for every client: the match server's lobby and sockets (`canopy-net`), the
//! game's updater and release gallery, and the release tool's checks of the release host.
//!
//! The platform verifier checks certificates against the system trust store
//! (Security.framework on macOS, CryptoAPI on Windows), so enterprise roots, revocation and
//! the user's trust settings apply as for any other app. The match server presents a publicly
//! trusted Let's Encrypt certificate for its IP address. Certificate checks are never
//! disabled.

use std::sync::Arc;

use rustls::ClientConfig;
use rustls_platform_verifier::BuilderVerifierExt;

/// The client configuration (ring, safe default protocol versions, the platform verifier).
pub fn client_config() -> Result<Arc<ClientConfig>, rustls::Error> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .with_platform_verifier()?
        .with_no_client_auth();
    Ok(Arc::new(config))
}
