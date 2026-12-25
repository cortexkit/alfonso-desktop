use std::sync::Arc;

/// Callosum's clients leave the provider to the process. With AWS-LC and ring
/// both linked, rustls can't choose one. The app installs the same provider
/// at startup, but this crate can also run on its own.
pub(crate) fn install_provider() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
}

pub(crate) fn internet_http() -> Result<reqwest::ClientBuilder, rustls::Error> {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let mut config = cortexkit_tls::client_config(provider)?;
    // Reqwest leaves protocol negotiation to the supplied config; our build only supports HTTP/1.1.
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(reqwest::Client::builder().use_preconfigured_tls(config))
}

#[cfg(test)]
mod tests;
