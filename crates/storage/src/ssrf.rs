// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! SSRF koruması: yalnızca http(s) ve public IP (SPEC 10). Yönlendirmeler adım adım yeniden doğrulanır;
//! bağlantı doğrulanan IP'ye sabitlenir (DNS rebinding'e karşı).
use bytes::Bytes;
use futures::StreamExt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;
use url::Url;

#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    #[error("URL reddedildi: {0}")]
    Blocked(String),
    #[error("indirme başarısız: {0}")]
    Http(String),
    #[error("dosya çok büyük (> {0} bayt)")]
    TooLarge(u64),
}

#[derive(Debug, Clone)]
pub struct FetchPolicy {
    /// Yalnızca testler/geliştirme: loopback/özel ağlara izin ver.
    pub allow_private: bool,
    /// Yalnızca testler: tam olarak bu `host:port` değerlerine özel ağ izni (ör. sahte sağlayıcı medya sunucusu).
    pub allow_hosts: Vec<String>,
    pub max_bytes: u64,
    pub timeout: Duration,
    pub max_redirects: u8,
}

impl Default for FetchPolicy {
    fn default() -> Self {
        FetchPolicy {
            allow_private: false,
            allow_hosts: vec![],
            max_bytes: 500 * 1024 * 1024,
            timeout: Duration::from_secs(300),
            max_redirects: 5,
        }
    }
}

pub fn is_public_v4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_multicast()
        || (o[0] == 100 && (64..=127).contains(&o[1])) // CGNAT
        || o[0] == 0
        || (o[0] == 192 && o[1] == 0 && o[2] == 0) // IETF protokol atamaları
        || (o[0] == 198 && (o[1] == 18 || o[1] == 19)) // benchmark
        || o[0] >= 240)
}

pub fn is_public_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_public_v4(v4);
    }
    let seg = ip.segments();
    !(ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || (seg[0] & 0xfe00) == 0xfc00 // ULA
        || (seg[0] & 0xffc0) == 0xfe80 // link-local
        || seg[0] == 0x2001 && seg[1] == 0x0db8 // dokümantasyon
        || (seg[0] == 0x0064 && seg[1] == 0xff9b)) // NAT64 (v4'e çevirir; güvenli tarafta kal)
}

pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => is_public_v4(v),
        IpAddr::V6(v) => is_public_v6(v),
    }
}

/// URL'yi doğrular ve çözümlenen (doğrulanmış) adresleri döndürür.
pub async fn validate_url(url: &Url, policy: &FetchPolicy) -> Result<Vec<SocketAddr>, FetchError> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err(FetchError::Blocked(format!(
            "şema izinli değil: {}",
            url.scheme()
        )));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(FetchError::Blocked("URL içinde kimlik bilgisi var".into()));
    }
    let host = url
        .host_str()
        .ok_or_else(|| FetchError::Blocked("host yok".into()))?;
    let port = url.port_or_known_default().unwrap_or(80);
    let addrs: Vec<SocketAddr> = match url.host() {
        Some(url::Host::Ipv4(ip)) => vec![SocketAddr::new(IpAddr::V4(ip), port)],
        Some(url::Host::Ipv6(ip)) => vec![SocketAddr::new(IpAddr::V6(ip), port)],
        _ => tokio::net::lookup_host((host, port))
            .await
            .map_err(|e| FetchError::Blocked(format!("DNS: {e}")))?
            .collect(),
    };
    if addrs.is_empty() {
        return Err(FetchError::Blocked("çözümlenemedi".into()));
    }
    let host_allowed = policy
        .allow_hosts
        .iter()
        .any(|h| *h == format!("{host}:{port}"));
    if !policy.allow_private && !host_allowed {
        for a in &addrs {
            if !is_public_ip(a.ip()) {
                return Err(FetchError::Blocked(format!(
                    "public olmayan adres: {}",
                    a.ip()
                )));
            }
        }
    }
    Ok(addrs)
}

/// SSRF korumalı indirme: yönlendirmeleri elle izler, boyutu akış sırasında sınırlar.
pub async fn fetch(url_str: &str, policy: &FetchPolicy) -> Result<Bytes, FetchError> {
    let mut url =
        Url::parse(url_str).map_err(|e| FetchError::Blocked(format!("geçersiz URL: {e}")))?;
    for _ in 0..=policy.max_redirects {
        let addrs = validate_url(&url, policy).await?;
        let host = url.host_str().unwrap_or_default().to_string();
        let client = reqwest::Client::builder()
            // bazı CDN'ler User-Agent'sız istekleri 403 ile reddeder
            .user_agent(concat!("ayzek-studio/", env!("CARGO_PKG_VERSION")))
            .redirect(reqwest::redirect::Policy::none())
            .timeout(policy.timeout)
            .resolve(&host, addrs[0])
            .build()
            .map_err(|e| FetchError::Http(e.to_string()))?;
        let resp = client
            .get(url.clone())
            .send()
            .await
            .map_err(|e| FetchError::Http(e.to_string()))?;
        if resp.status().is_redirection() {
            let loc = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| FetchError::Http("yönlendirme Location yok".into()))?;
            url = url
                .join(loc)
                .map_err(|e| FetchError::Blocked(format!("yönlendirme: {e}")))?;
            continue;
        }
        if !resp.status().is_success() {
            return Err(FetchError::Http(format!("HTTP {}", resp.status())));
        }
        if let Some(len) = resp.content_length() {
            if len > policy.max_bytes {
                return Err(FetchError::TooLarge(policy.max_bytes));
            }
        }
        let mut buf: Vec<u8> = Vec::new();
        let mut stream = resp.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| FetchError::Http(e.to_string()))?;
            if (buf.len() + chunk.len()) as u64 > policy.max_bytes {
                return Err(FetchError::TooLarge(policy.max_bytes));
            }
            buf.extend_from_slice(&chunk);
        }
        return Ok(Bytes::from(buf));
    }
    Err(FetchError::Http("çok fazla yönlendirme".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_ranges_blocked() {
        for ip in [
            "127.0.0.1",
            "10.0.0.5",
            "192.168.1.1",
            "172.16.0.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "224.0.0.1",
            "255.255.255.255",
        ] {
            assert!(
                !is_public_ip(ip.parse().unwrap()),
                "{ip} public sayılmamalı"
            );
        }
        for ip in ["8.8.8.8", "1.1.1.1", "93.184.216.34"] {
            assert!(is_public_ip(ip.parse().unwrap()), "{ip}");
        }
        for ip in [
            "::1",
            "fc00::1",
            "fe80::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
        ] {
            assert!(!is_public_ip(ip.parse().unwrap()), "{ip}");
        }
        assert!(is_public_ip("2606:4700:4700::1111".parse().unwrap()));
    }

    #[tokio::test]
    async fn rejects_bad_schemes_and_creds() {
        let p = FetchPolicy::default();
        assert!(fetch("file:///etc/passwd", &p).await.is_err());
        assert!(fetch("ftp://example.com/x", &p).await.is_err());
        assert!(fetch("http://127.0.0.1:1/x", &p).await.is_err());
        assert!(fetch("http://user:pw@8.8.8.8/x", &p).await.is_err());
        assert!(fetch("http://[::1]/x", &p).await.is_err());
        assert!(fetch("http://169.254.169.254/latest/meta-data", &p)
            .await
            .is_err());
    }

    /// Bazı CDN'ler User-Agent'sız istekleri 403 ile reddeder (canlıda görüldü): istemci UA göndermeli.
    #[tokio::test]
    async fn fetch_sends_a_user_agent() {
        use axum::{http::HeaderMap, http::StatusCode, routing::get, Router};
        let app = Router::new().route(
            "/f",
            get(|h: HeaderMap| async move {
                if h.contains_key("user-agent") {
                    (StatusCode::OK, "ok")
                } else {
                    (StatusCode::FORBIDDEN, "no ua")
                }
            }),
        );
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        let policy = FetchPolicy {
            allow_hosts: vec![format!("127.0.0.1:{}", addr.port())],
            ..FetchPolicy::default()
        };
        let b = fetch(&format!("http://{addr}/f"), &policy).await.unwrap();
        assert_eq!(&b[..], b"ok");
    }
}
