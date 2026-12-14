/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

pub mod cert;
pub mod proxy;

pub use cert::{CaCertificate, CaManager, LeafCertificate, TrustStoreCommand};
pub use proxy::{
    apply_hosts_redirect_block, build_hosts_redirect_entries, remove_hosts_redirect_block,
    MitmProxy, MitmProxyHandle, ProxyConfig, ProxyStats,
};

pub fn version() -> &'static str {
    "1.0.1"
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    use ring::signature::Ed25519KeyPair;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    #[test]
    fn test_version() {
        assert_eq!(version(), "1.0.1");
    }

    #[test]
    fn test_ca_generation() {
        let cert = CaManager::generate_self_signed("Dardcor Code Local CA");
        assert_eq!(cert.common_name, "Dardcor Code Local CA");
        assert!(cert.cert_pem.contains("BEGIN CERTIFICATE"));
        assert!(cert.key_pem.contains("BEGIN PRIVATE KEY"));
    }

    #[test]
    fn test_ca_pem_is_real_x509_and_ed25519_key() {
        let cert1 = CaManager::generate_self_signed("Dardcor Root CA");
        let cert2 = CaManager::generate_self_signed("Dardcor Root CA");
        assert_ne!(cert1.key_pem, cert2.key_pem);
        assert_ne!(cert1.cert_pem, cert2.cert_pem);

        let key_b64: String = cert1
            .key_pem
            .lines()
            .filter(|l| !l.starts_with("-----"))
            .collect();
        let key_der = STANDARD.decode(key_b64).unwrap();
        assert!(Ed25519KeyPair::from_pkcs8(&key_der).is_ok());

        let cert_b64: String = cert1
            .cert_pem
            .lines()
            .filter(|l| !l.starts_with("-----"))
            .collect();
        let cert_der = STANDARD.decode(cert_b64).unwrap();
        assert_eq!(cert_der[0], 0x30);
        assert!(cert_der.windows(15).any(|w| w == b"Dardcor Root CA"));
    }

    #[test]
    fn test_proxy_interception_rules() {
        let proxy = MitmProxy::new(ProxyConfig::default());
        assert!(proxy.should_intercept("api.openai.com"));
        assert!(proxy.should_intercept("api.anthropic.com:443"));
        assert!(proxy.should_intercept("api.deepseek.com"));
        assert!(!proxy.should_intercept("github.com"));

        let redirect = proxy.get_redirect_target("api.openai.com");
        assert_eq!(redirect, Some("http://127.0.0.1:25128".to_string()));

        let no_redirect = proxy.get_redirect_target("example.com");
        assert_eq!(no_redirect, None);
    }

    #[test]
    fn test_proxy_lifecycle() {
        let proxy = MitmProxy::new(ProxyConfig::default());
        assert!(!proxy.is_active());
        proxy.start();
        assert!(proxy.is_active());
        proxy.stop();
        assert!(!proxy.is_active());
    }

    #[tokio::test]
    async fn test_proxy_serves_real_http_redirect() {
        let mock_router = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let router_port = mock_router.local_addr().unwrap().port();

        tokio::spawn(async move {
            if let Ok((mut sock, _)) = mock_router.accept().await {
                let mut buf = [0u8; 4096];
                let _ = sock.read(&mut buf).await;
                let resp = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 23\r\nConnection: close\r\n\r\n{\"intercepted\": \"true\"}";
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });

        let cfg = ProxyConfig {
            bind_port: 0,
            router_target_port: router_port,
            ..Default::default()
        };
        let proxy = std::sync::Arc::new(MitmProxy::new(cfg));
        let bound_addr = proxy.serve_background().await.unwrap();

        let mut client = TcpStream::connect(bound_addr).await.unwrap();
        let req = "GET http://api.openai.com/v1/models HTTP/1.1\r\nHost: api.openai.com\r\nConnection: close\r\n\r\n";
        client.write_all(req.as_bytes()).await.unwrap();

        let mut resp = Vec::new();
        client.read_to_end(&mut resp).await.unwrap();
        let resp_str = String::from_utf8_lossy(&resp);
        assert!(resp_str.contains("200 OK"), "got: {}", resp_str);
        assert!(
            resp_str.contains("\"intercepted\": \"true\""),
            "got: {}",
            resp_str
        );
        assert_eq!(proxy.stats().intercepted_requests, 1);
        proxy.stop();
    }

    #[test]
    fn test_leaf_cert_generation_and_san() {
        let ca = CaManager::generate_self_signed("Dardcor Test Root CA");
        let leaf = CaManager::generate_leaf_cert(&ca, "api.openai.com").unwrap();
        assert_eq!(leaf.host, "api.openai.com");
        assert!(leaf.cert_pem.contains("BEGIN CERTIFICATE"));
        assert!(leaf.key_pem.contains("BEGIN PRIVATE KEY"));
        assert!(leaf
            .cert_der
            .windows(b"api.openai.com".len())
            .any(|w| w == b"api.openai.com"));
        assert!(Ed25519KeyPair::from_pkcs8(&leaf.key_der).is_ok());
    }

    #[test]
    fn test_trust_store_install_command_per_os() {
        let path = std::path::Path::new("ca.crt");
        let win = CaManager::trust_store_install_command(path, "windows");
        assert_eq!(win.program, "certutil");
        assert!(win.args.contains(&"-addstore".to_string()));
        assert!(win.args.contains(&"Root".to_string()));

        let mac = CaManager::trust_store_install_command(path, "macos");
        assert_eq!(mac.program, "security");
        assert!(mac.args.contains(&"add-trusted-cert".to_string()));

        let lin = CaManager::trust_store_install_command(path, "linux");
        assert_eq!(lin.program, "update-ca-certificates");
    }

    #[test]
    fn test_hosts_redirect_block_apply_and_remove() {
        let hosts = vec![
            "api.openai.com".to_string(),
            "api.anthropic.com".to_string(),
        ];
        let applied =
            proxy::apply_hosts_redirect_block("127.0.0.1 localhost\n", &hosts, "127.0.0.1");
        assert!(applied.contains("127.0.0.1 localhost"));
        assert!(applied.contains("127.0.0.1 api.openai.com"));
        assert!(applied.contains("127.0.0.1 api.anthropic.com"));

        let reapplied = proxy::apply_hosts_redirect_block(&applied, &hosts, "127.0.0.1");
        assert_eq!(applied, reapplied);

        let removed = proxy::remove_hosts_redirect_block(&applied);
        assert!(removed.contains("127.0.0.1 localhost"));
        assert!(!removed.contains("api.openai.com"));
    }

    #[tokio::test]
    async fn test_mitm_proxy_connect_tls_termination() {
        let mock_router = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let router_port = mock_router.local_addr().unwrap().port();

        tokio::spawn(async move {
            if let Ok((mut sock, _)) = mock_router.accept().await {
                let mut buf = [0u8; 4096];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req_str = String::from_utf8_lossy(&buf[..n]);
                let body = if req_str.contains("GET /v1/models") {
                    "{\"tls\":\"ok\"}"
                } else {
                    "{\"tls\":\"unexpected\"}"
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });

        let cfg = ProxyConfig {
            bind_port: 0,
            router_target_port: router_port,
            ..Default::default()
        };
        let proxy = std::sync::Arc::new(MitmProxy::new(cfg));
        let ca_der = proxy.ca_certificate().cert_der().unwrap();
        let bound_addr = proxy.serve_background().await.unwrap();

        let mut tcp = TcpStream::connect(bound_addr).await.unwrap();
        tcp.write_all(b"CONNECT api.openai.com:443 HTTP/1.1\r\nHost: api.openai.com:443\r\n\r\n")
            .await
            .unwrap();
        let mut connect_buf = [0u8; 512];
        let n = tcp.read(&mut connect_buf).await.unwrap();
        let connect_resp = String::from_utf8_lossy(&connect_buf[..n]);
        assert!(
            connect_resp.contains("200 Connection Established"),
            "got: {}",
            connect_resp
        );

        let mut root_store = rustls::RootCertStore::empty();
        root_store
            .add(rustls_pki_types::CertificateDer::from(ca_der))
            .unwrap();
        let client_cfg = rustls::ClientConfig::builder_with_provider(std::sync::Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(root_store)
        .with_no_client_auth();
        let connector = tokio_rustls::TlsConnector::from(std::sync::Arc::new(client_cfg));
        let server_name =
            rustls_pki_types::ServerName::try_from("api.openai.com".to_string()).unwrap();
        let mut tls_stream = connector.connect(server_name, tcp).await.unwrap();

        tls_stream
            .write_all(
                b"GET /v1/models HTTP/1.1\r\nHost: api.openai.com\r\nConnection: close\r\n\r\n",
            )
            .await
            .unwrap();
        let mut resp = Vec::new();
        tls_stream.read_to_end(&mut resp).await.unwrap();
        let resp_str = String::from_utf8_lossy(&resp);
        assert!(resp_str.contains("200 OK"), "got: {}", resp_str);
        assert!(resp_str.contains("{\"tls\":\"ok\"}"), "got: {}", resp_str);
        assert_eq!(proxy.stats().intercepted_requests, 1);
        proxy.stop();
    }
}
