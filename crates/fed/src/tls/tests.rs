use std::{
    error::Error,
    io::{self, BufRead, BufReader, Write},
    process::Command,
    sync::Arc,
    time::Duration,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use rustls::{
    CertificateError, ServerConfig, ServerConnection, StreamOwned,
    pki_types::{CertificateDer, PrivatePkcs8KeyDer},
};

const NAME: &str = "company.test";
const LIMIT: Duration = Duration::from_secs(8);
const CHILD: &str = "ALFONSO_TEST_COMPUTER_LIST";

#[tokio::test]
async fn internet_http_checks_the_computer_list_without_relaxing_validation() {
    let Some(list) = std::env::var_os(CHILD) else {
        // Like cortexkit-tls's public-interface test, use SSL_CERT_FILE to
        // stand in for the computer's list. The library caches it per process,
        // so the empty and company lists need separate test processes.
        let file = tempfile::NamedTempFile::new().unwrap();
        let test = concat!(
            module_path!(),
            "::internet_http_checks_the_computer_list_without_relaxing_validation"
        );
        let (_, test) = test.split_once("::").unwrap();
        for (trust, roots) in [("empty", ""), ("company", COMPANY_ROOT)] {
            std::fs::write(file.path(), roots).unwrap();
            let output = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", test])
                .env(CHILD, trust)
                .env_remove("SSL_CERT_DIR")
                .env("SSL_CERT_FILE", file.path())
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                output.status.success() && stdout.contains("1 passed"),
                "certificate checks with computer list {trust}:\n{stdout}{}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        return;
    };

    if list == "empty" {
        let error = request(NAME, VALID_CERT).await.unwrap_err();
        assert_eq!(
            certificate_error(&error),
            Some(&CertificateError::UnknownIssuer),
            "{error:?}"
        );
        return;
    }
    assert_eq!(list, "company");
    let answer = request(NAME, VALID_CERT).await;
    assert!(
        matches!(&answer, Ok(response) if response.status().is_success()),
        "HTTPS with the company's certificate should succeed: {answer:?}"
    );
    assert!(cortexkit_tls::used_computer_list());

    let wrong_name = request("wrong.test", VALID_CERT).await.unwrap_err();
    assert!(
        matches!(
            certificate_error(&wrong_name),
            Some(CertificateError::NotValidForNameContext { .. })
        ),
        "{wrong_name:?}"
    );

    let expired = request(NAME, EXPIRED_CERT).await.unwrap_err();
    assert!(
        matches!(
            certificate_error(&expired),
            Some(CertificateError::ExpiredContext { .. })
        ),
        "{expired:?}"
    );
}

async fn request(name: &str, cert: &str) -> Result<reqwest::Response, reqwest::Error> {
    let cert = CertificateDer::from(STANDARD.decode(cert).unwrap());
    let key = PrivatePkcs8KeyDer::from(STANDARD.decode(TEST_KEY).unwrap());
    let config = ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(vec![cert], key.into())
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let client = super::internet_http()
        .unwrap()
        .resolve(name, address)
        .no_proxy()
        .timeout(LIMIT)
        .build()
        .unwrap();
    let server = async {
        let (socket, _) = tokio::time::timeout(LIMIT, listener.accept())
            .await
            .unwrap()
            .unwrap();
        let socket = socket.into_std().unwrap();
        socket.set_nonblocking(false).unwrap();
        socket.set_read_timeout(Some(LIMIT)).unwrap();
        socket.set_write_timeout(Some(LIMIT)).unwrap();
        tokio::task::spawn_blocking(move || {
            let connection = ServerConnection::new(Arc::new(config)).unwrap();
            let mut stream = BufReader::new(StreamOwned::new(connection, socket));
            for line in (&mut stream).lines() {
                match line {
                    Ok(line) if line.is_empty() => break,
                    Ok(_) => (),
                    Err(_) => return, // A client refusing the certificate cannot send a request.
                }
            }
            let _ = stream
                .get_mut()
                .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n");
        })
        .await
        .unwrap();
    };
    let (answer, ()) = tokio::join!(
        client
            .get(format!("https://{name}:{}/", address.port()))
            .send(),
        server
    );
    answer
}

fn certificate_error(error: &reqwest::Error) -> Option<&CertificateError> {
    let mut cause: &(dyn Error + 'static) = error;
    loop {
        if let Some(rustls::Error::InvalidCertificate(cert)) = cause.downcast_ref::<rustls::Error>()
        {
            return Some(cert);
        }
        cause = cause
            .downcast_ref::<io::Error>()
            .and_then(io::Error::get_ref)
            .map(|inner| inner as &(dyn Error + 'static))
            .or_else(|| cause.source())?;
    }
}

// Test-only issuer and two certificates for company.test using the same leaf
// key. One leaf expired in 2021; the other is valid from 2020 through 2119.
const COMPANY_ROOT: &str = "-----BEGIN CERTIFICATE-----
MIIBWDCB/qADAgECAgkAggxLFZ5gvPQwCgYIKoZIzj0EAwIwHjEcMBoGA1UEAwwT
QWxmb25zbyBUTFMgdGVzdCBDQTAgFw0yNjEyMjQxMjA1NDdaGA8yMTI2MTEzMDEy
MDU0N1owHjEcMBoGA1UEAwwTQWxmb25zbyBUTFMgdGVzdCBDQTBZMBMGByqGSM49
AgEGCCqGSM49AwEHA0IABJsNE2NIbmkx6pWTfD7b8hO/VW5Z7NR6asqM7iGhaHd9
2tvBceKJYgRgy2XA/Rk3Mv3IHj9Ize0xlvwu76xETwOjIzAhMA8GA1UdEwEB/wQF
MAMBAf8wDgYDVR0PAQH/BAQDAgEGMAoGCCqGSM49BAMCA0kAMEYCIQDMx40w6ffv
k3pKiDIb6OR3KNQJrPYJYYcTaRjkPvWkpQIhAPMXKP6RkAzxJhhhW7ZYPuIYS3pF
m8J+eR5MQ0MhGk+R
-----END CERTIFICATE-----
";
const TEST_KEY: &str = "\
    MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgGk3v7cjJo/QdkNdo\
    BNd/umwVnyAamK2/FBr2YXmf/8ihRANCAATmdbVBnkzjrSivUsq9zvrepupzovQu\
    VOJJ/fVEAGLRRnT7sA83mxrOy9tzEnvmOAH0r0btS9YmWjLePhCUo1EW";
const VALID_CERT: &str = "\
    MIIBdDCCARqgAwIBAgIBATAKBggqhkjOPQQDAjAeMRwwGgYDVQQDDBNBbGZvbnNv\
    IFRMUyB0ZXN0IENBMCAXDTIwMDEwMTAwMDAwMFoYDzIxMjAwMTAxMDAwMDAwWjAX\
    MRUwEwYDVQQDDAxjb21wYW55LnRlc3QwWTATBgcqhkjOPQIBBggqhkjOPQMBBwNC\
    AATmdbVBnkzjrSivUsq9zvrepupzovQuVOJJ/fVEAGLRRnT7sA83mxrOy9tzEnvm\
    OAH0r0btS9YmWjLePhCUo1EWo04wTDAMBgNVHRMBAf8EAjAAMA4GA1UdDwEB/wQE\
    AwIHgDATBgNVHSUEDDAKBggrBgEFBQcDATAXBgNVHREEEDAOggxjb21wYW55LnRl\
    c3QwCgYIKoZIzj0EAwIDSAAwRQIgLZHvqfQQsZJJkeBY/8xCLjw9+ERJ/5gLyde6\
    xysLqwsCIQD/bz4CBVS3k5dTjtEw7XlQg1Lc3oFjgf3gaFvSap/LUg==";
const EXPIRED_CERT: &str = "\
    MIIBcTCCARigAwIBAgIBAjAKBggqhkjOPQQDAjAeMRwwGgYDVQQDDBNBbGZvbnNv\
    IFRMUyB0ZXN0IENBMB4XDTIwMDEwMTAwMDAwMFoXDTIxMDEwMTAwMDAwMFowFzEV\
    MBMGA1UEAwwMY29tcGFueS50ZXN0MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE\
    5nW1QZ5M460or1LKvc763qbqc6L0LlTiSf31RABi0UZ0+7APN5sazsvbcxJ75jgB\
    9K9G7UvWJloy3j4QlKNRFqNOMEwwDAYDVR0TAQH/BAIwADAOBgNVHQ8BAf8EBAMC\
    B4AwEwYDVR0lBAwwCgYIKwYBBQUHAwEwFwYDVR0RBBAwDoIMY29tcGFueS50ZXN0\
    MAoGCCqGSM49BAMCA0cAMEQCIFZ3VkJDjeKsQIExfIE1d6y1/rYwUyeyc7UR2F+4\
    w7WPAiBITj5XOedoU4t5iNA6w1RgVTx34pxJPOJ/uAmF8amxrQ==";
