use std::sync::Arc;

use rustls::{ClientConnection, NamedGroup, server::Acceptor};

#[test]
fn internet_tls_prefers_hybrid_with_x25519_fallback() {
    let config = super::internet_config().expect("build internet TLS config");
    assert_eq!(config.alpn_protocols, [b"http/1.1".to_vec()]);
    let mut client = ClientConnection::new(Arc::new(config), "example.com".try_into().unwrap())
        .expect("build TLS client");
    let mut hello = Vec::new();
    client.write_tls(&mut hello).expect("write ClientHello");

    let mut acceptor = Acceptor::default();
    acceptor.read_tls(&mut hello.as_slice()).expect("read TLS");
    let accepted = acceptor.accept().expect("parse TLS").expect("ClientHello");
    let groups = accepted
        .client_hello()
        .named_groups()
        .expect("supported groups");
    assert_eq!(groups.first(), Some(&NamedGroup::X25519MLKEM768));
    assert!(groups.contains(&NamedGroup::X25519));
}
