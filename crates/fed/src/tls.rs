use std::sync::Arc;

pub(crate) fn internet_http() -> Result<reqwest::ClientBuilder, rustls::Error> {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let mut config = cortexkit_tls::client_config(provider)?;
    // Reqwest leaves protocol negotiation to the supplied config; our build only supports HTTP/1.1.
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(reqwest::Client::builder()
        .use_preconfigured_tls(config)
        .proxy(internet_proxy()))
}

/// The proxy that the computer's settings name for each address, for an app
/// inside a company's network. This computer and the local network are always
/// reached directly.
pub fn internet_proxy() -> reqwest::Proxy {
    reqwest::Proxy::custom(|url| {
        let port = url.port_or_known_default()?;
        let proxy = cortexkit_tls::proxy::for_target(url.scheme(), url.host_str()?, port)?;
        Some(proxy.url())
    })
}

#[cfg(test)]
mod tests;
