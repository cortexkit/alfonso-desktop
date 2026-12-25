use std::sync::Arc;

pub(crate) fn install_provider() {
    // Choose AWS-LC to offer hybrid key exchange. With both AWS-LC and ring
    // linked, rustls can't pick a process default on its own.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
}

pub(crate) fn internet_http() -> Result<reqwest::ClientBuilder, rustls::Error> {
    Ok(reqwest::Client::builder().use_preconfigured_tls(internet_config()?))
}

fn internet_config() -> Result<rustls::ClientConfig, rustls::Error> {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let mut config = cortexkit_tls::client_config(provider)?;
    // Reqwest leaves protocol negotiation to the supplied config; our build only supports HTTP/1.1.
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(config)
}

#[cfg(test)]
#[path = "tls_tests.rs"]
mod tests;
