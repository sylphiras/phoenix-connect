//! Requests from this server to developers' servers: interactions endpoints and outgoing webhooks.
//! Like link previews, private and loopback addresses are refused unless the instance owner turns
//! on `[developers] allow_private_endpoints`.

use reqwest::Url;
use std::net::SocketAddr;
use std::time::Duration;

pub struct Reply {
    pub status: u16,
    pub headers: reqwest::header::HeaderMap,
    pub body: Vec<u8>,
}

/// POST a JSON body. No redirects are followed; the body read is capped at 1 MiB.
pub async fn post_json(
    url: &str,
    body: Vec<u8>,
    headers: &[(&str, String)],
    allow_private: bool,
    timeout: Duration,
) -> anyhow::Result<Reply> {
    send(reqwest::Method::POST, url, Some(body), headers, allow_private, timeout, 1024 * 1024).await
}

/// GET a URL, reading at most `max_bytes` of the reply (used by the Discord importer).
pub async fn get(
    url: &str,
    headers: &[(&str, String)],
    allow_private: bool,
    timeout: Duration,
    max_bytes: usize,
) -> anyhow::Result<Reply> {
    send(reqwest::Method::GET, url, None, headers, allow_private, timeout, max_bytes).await
}

async fn send(
    method: reqwest::Method,
    url: &str,
    body: Option<Vec<u8>>,
    headers: &[(&str, String)],
    allow_private: bool,
    timeout: Duration,
    max_bytes: usize,
) -> anyhow::Result<Reply> {
    let url = Url::parse(url)?;
    if !matches!(url.scheme(), "http" | "https") {
        anyhow::bail!("unsupported scheme");
    }
    let host = url.host_str().ok_or_else(|| anyhow::anyhow!("no host"))?.to_owned();
    let port = url.port_or_known_default().unwrap_or(443);
    let addrs: Vec<SocketAddr> = tokio::time::timeout(Duration::from_secs(3), tokio::net::lookup_host((host.as_str(), port)))
        .await??
        .collect();
    if addrs.is_empty() || (!allow_private && addrs.iter().any(|a| !crate::embeds::is_public_ip(a.ip()))) {
        anyhow::bail!("address not allowed (private addresses are off on this server)");
    }
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .resolve(&host, addrs[0])
        .timeout(timeout)
        .user_agent(concat!("PhoenixConnect (https://github.com/sylphiras/phoenix-connect, ", env!("CARGO_PKG_VERSION"), ")"))
        .build()?;
    let mut req = client.request(method, url);
    if let Some(body) = body {
        req = req.header("content-type", "application/json").body(body);
    }
    for (k, v) in headers {
        req = req.header(*k, v);
    }
    let res = req.send().await?;
    let status = res.status().as_u16();
    let headers = res.headers().clone();
    let mut out = Vec::new();
    let mut stream = res.bytes_stream();
    use futures::StreamExt;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        if out.len() + chunk.len() > max_bytes {
            anyhow::bail!("reply too large");
        }
        out.extend_from_slice(&chunk);
    }
    Ok(Reply { status, headers, body: out })
}
