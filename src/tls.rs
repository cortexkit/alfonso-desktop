use std::sync::Arc;

pub(crate) fn internet_http() -> Result<reqwest::ClientBuilder, rustls::Error> {
    Ok(reqwest::Client::builder()
        .use_preconfigured_tls(internet_config()?)
        .proxy(alfonso_fed::internet_proxy()))
}

/// Holds a read of a public address for good in a test build. Otherwise a
/// window test shows what that address answers today when the machine is
/// online, and something else when it isn't.
pub(crate) async fn no_internet_in_tests() {
    if cfg!(any(test, feature = "test-support")) {
        std::future::pending::<()>().await;
    }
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
