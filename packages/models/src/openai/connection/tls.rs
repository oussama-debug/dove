//! One TLS setup for every connection to the provider: the system's trusted roots, read once.

use std::sync::{Arc, OnceLock};

use rustls::crypto::aws_lc_rs;
use rustls::{ClientConfig, RootCertStore};

pub const HOST: &str = "api.openai.com";

static CONFIG: OnceLock<Arc<ClientConfig>> = OnceLock::new();

/// `None` when the system gave no root that can be read; the next call looks again.
pub fn config() -> Option<Arc<ClientConfig>> {
    if let Some(config) = CONFIG.get() {
        return Some(Arc::clone(config));
    }
    let built = build()?;
    Some(Arc::clone(CONFIG.get_or_init(|| built)))
}

fn build() -> Option<Arc<ClientConfig>> {
    let mut roots = RootCertStore::empty();
    let (added, _) =
        roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
    if added == 0 {
        return None;
    }
    let config = ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .ok()?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Some(Arc::new(config))
}
