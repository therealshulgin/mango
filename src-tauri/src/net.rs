use futures_util::StreamExt;
use std::net::IpAddr;
use std::time::Duration;

pub fn is_disallowed_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_unspecified()
                || o[0] == 0
                || v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_multicast()
                || v4.is_documentation()
                // CGNAT 100.64.0.0/10
                || (o[0] == 100 && (o[1] & 0xC0) == 64)
                // Benchmarking 198.18.0.0/15 & reserved 240.0.0.0/4
                || (o[0] == 198 && (o[1] & 0xFE) == 18)
                || o[0] >= 240
        }
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_disallowed_ip(IpAddr::V4(mapped));
            }
            let seg0 = v6.segments()[0];
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                // Unique local fc00::/7 & link-local fe80::/10
                || (seg0 & 0xfe00) == 0xfc00
                || (seg0 & 0xffc0) == 0xfe80
        }
    }
}

/// Synchronous URL syntax, HTTPS scheme, and literal host/IP check (also used on redirects).
pub fn check_https_url(raw: &str) -> Result<reqwest::Url, String> {
    let parsed =
        reqwest::Url::parse(raw.trim()).map_err(|e| format!("Invalid URL: {}", e))?;
    if parsed.scheme() != "https" {
        return Err("Only https:// URLs are allowed.".into());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("Credentials in URLs are not allowed.".into());
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| "URL is missing a host.".to_string())?;
    let host_lc = host.trim_matches(['[', ']']).to_ascii_lowercase();
    if host_lc.is_empty()
        || host_lc == "localhost"
        || host_lc.ends_with(".localhost")
        || host_lc.ends_with(".local")
        || host_lc.ends_with(".internal")
    {
        return Err("Local or internal hostnames are not allowed.".into());
    }
    if let Ok(ip) = host_lc.parse::<IpAddr>() {
        if is_disallowed_ip(ip) {
            return Err("Private or loopback IP addresses are not allowed.".into());
        }
    } else if !host_lc.contains('.') {
        return Err("Single-label internal hostnames are not allowed.".into());
    }
    Ok(parsed)
}

/// Validates `https://` syntax and verifies via DNS lookup that no resolved IP is private/local.
pub async fn validate_public_https_url(raw: &str) -> Result<reqwest::Url, String> {
    let parsed = check_https_url(raw)?;
    let host = parsed
        .host_str()
        .ok_or_else(|| "URL is missing a host.".to_string())?
        .trim_matches(['[', ']'])
        .to_string();
    if let Ok(ip) = host.parse::<IpAddr>() {
        if is_disallowed_ip(ip) {
            return Err("Private or loopback IP addresses are not allowed.".into());
        }
        return Ok(parsed);
    }
    let port = parsed.port_or_known_default().unwrap_or(443);
    let addrs = tokio::time::timeout(
        Duration::from_secs(6),
        tokio::net::lookup_host((host.as_str(), port)),
    )
    .await
    .map_err(|_| format!("DNS lookup timed out for {}", host))?
    .map_err(|e| format!("DNS lookup failed for {}: {}", host, e))?;

    let mut count = 0usize;
    for sock in addrs {
        count += 1;
        if is_disallowed_ip(sock.ip()) {
            return Err(format!(
                "Host {} resolves to a non-public IP address.",
                host
            ));
        }
    }
    if count == 0 {
        return Err(format!("Host {} did not resolve to any address.", host));
    }
    Ok(parsed)
}

fn client_builder(timeout_secs: u64) -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .user_agent(concat!(
            "Mango-Recomp-Launcher/",
            env!("CARGO_PKG_VERSION")
        ))
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(timeout_secs.max(5)))
}

/// Builds an HTTP client with connect/request timeouts and redirect target validation.
pub fn http_client(timeout_secs: u64) -> Result<reqwest::Client, String> {
    let policy = reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 6 {
            return attempt.error("Too many HTTP redirects");
        }
        match check_https_url(attempt.url().as_str()) {
            Ok(_) => attempt.follow(),
            Err(e) => attempt.error(e),
        }
    });
    client_builder(timeout_secs)
        .redirect(policy)
        .build()
        .map_err(|e| e.to_string())
}

/// Same client, but redirects are returned as-is so their target can be read.
pub fn http_client_no_redirect(timeout_secs: u64) -> Result<reqwest::Client, String> {
    client_builder(timeout_secs)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())
}

/// Reads an HTTP response body while enforcing an upper byte limit across streamed chunks.
pub async fn read_body_limited(
    resp: reqwest::Response,
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    if let Some(len) = resp.content_length() {
        if len > max_bytes as u64 {
            return Err(format!(
                "Remote response too large ({} bytes, limit {} bytes)",
                len, max_bytes
            ));
        }
    }
    let mut buf = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| e.to_string())?;
        if buf.len().saturating_add(bytes.len()) > max_bytes {
            return Err(format!(
                "Remote response exceeded maximum size of {} bytes",
                max_bytes
            ));
        }
        buf.extend_from_slice(&bytes);
    }
    Ok(buf)
}
