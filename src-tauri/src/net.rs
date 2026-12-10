use futures_util::StreamExt;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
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

/// An address a host *name* resolved to: like `is_disallowed_ip`, except for 198.18.0.0/15.
/// "Fake-IP" proxies (Clash, sing-box, Surge in TUN mode) answer every DNS query from that range
/// and forward the connection to the real host by name: refusing it cut every request of the
/// players who use one. A literal 198.18.x.x in a URL is still refused.
pub fn is_disallowed_resolved_ip(ip: IpAddr) -> bool {
    let fake_ip = match ip {
        IpAddr::V4(v4) => v4.octets()[0] == 198 && (v4.octets()[1] & 0xFE) == 18,
        IpAddr::V6(v6) => v6
            .to_ipv4_mapped()
            .is_some_and(|v4| v4.octets()[0] == 198 && (v4.octets()[1] & 0xFE) == 18),
    };
    !fake_ip && is_disallowed_ip(ip)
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
    // `localhost.` is `localhost`: a name may end with the dot of the DNS root
    let host_lc = host
        .trim_matches(['[', ']'])
        .trim_end_matches('.')
        .to_ascii_lowercase();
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
        if is_disallowed_resolved_ip(sock.ip()) {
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

/// Resolves the host names of every connection Mango makes, and refuses a name that leads to a
/// non-public address (NET-08). The redirect policy runs synchronously and can only check a
/// target's syntax: `127.0.0.1.nip.io` or `printer.lan` pass it, and are refused here. The
/// check is made on the very addresses connected to, so a name that answers otherwise between
/// `validate_public_https_url` and the connection (DNS rebinding) is refused too. Literal IP
/// addresses are never resolved: `check_https_url` covers them, redirects included.
struct PublicOnlyResolver;

impl reqwest::dns::Resolve for PublicOnlyResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_string();
        Box::pin(async move {
            let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0))
                .await?
                .collect();
            if addrs.is_empty() || addrs.iter().any(|a| is_disallowed_resolved_ip(a.ip())) {
                return Err(format!("Host {} resolves to a non-public IP address.", host).into());
            }
            Ok(Box::new(addrs.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

/// A proxy set in the environment resolves the names itself, and may well be on this PC or the
/// local network: the resolver above would only see the proxy, and refuse it.
fn proxy_in_environment() -> bool {
    ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"]
        .iter()
        .any(|key| std::env::var_os(key).is_some_and(|v| !v.is_empty()))
}

fn client_builder() -> reqwest::ClientBuilder {
    let builder = reqwest::Client::builder()
        .user_agent(concat!(
            "Mango-Recomp-Launcher/",
            env!("CARGO_PKG_VERSION")
        ))
        .connect_timeout(Duration::from_secs(10));
    if proxy_in_environment() {
        builder
    } else {
        builder.dns_resolver(Arc::new(PublicOnlyResolver))
    }
}

/// At most six redirects, each to an https URL that `check_https_url` accepts; the names they
/// lead to then go through `PublicOnlyResolver` like any other.
fn redirect_policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 6 {
            return attempt.error("Too many HTTP redirects");
        }
        match check_https_url(attempt.url().as_str()) {
            Ok(_) => attempt.follow(),
            Err(e) => attempt.error(e),
        }
    })
}

/// Builds an HTTP client with connect/request timeouts and redirect target validation.
pub fn http_client(timeout_secs: u64) -> Result<reqwest::Client, String> {
    client_builder()
        .timeout(Duration::from_secs(timeout_secs.max(5)))
        .redirect(redirect_policy())
        .build()
        .map_err(|e| e.to_string())
}

/// Same client, but redirects are returned as-is so their target can be read.
pub fn http_client_no_redirect(timeout_secs: u64) -> Result<reqwest::Client, String> {
    client_builder()
        .timeout(Duration::from_secs(timeout_secs.max(5)))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())
}

/// For release downloads: no overall deadline, which cut a big release that was still coming
/// on a slow line (NET-12), but a connection that stays silent for a minute is dropped.
pub fn http_client_download() -> Result<reqwest::Client, String> {
    client_builder()
        .read_timeout(Duration::from_secs(60))
        .redirect(redirect_policy())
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

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::dns::Resolve;

    /// An error's message followed by those of its causes.
    fn with_causes(err: &(dyn std::error::Error + 'static)) -> String {
        let mut text = err.to_string();
        let mut cause = err.source();
        while let Some(c) = cause {
            text.push_str(" | ");
            text.push_str(&c.to_string());
            cause = c.source();
        }
        text
    }

    #[test]
    fn a_name_ending_with_the_root_dot_is_the_same_name() {
        // NET-08: `localhost.` passed the check made on redirect targets
        for url in ["https://localhost./", "https://LOCALHOST./x", "https://nas.local./"] {
            assert!(check_https_url(url).is_err(), "{url}");
        }
        assert!(check_https_url("https://github.com./o/r").is_ok());
    }

    #[tokio::test]
    async fn names_are_only_resolved_to_public_addresses() {
        // NET-08: a redirect to `127.0.0.1.nip.io` or `printer.lan` reached this PC or the network
        let resolve = |host: &str| PublicOnlyResolver.resolve(host.parse().unwrap());
        assert!(resolve("1.1.1.1").await.is_ok());
        for host in ["127.0.0.1", "192.168.1.10", "localhost"] {
            let err = resolve(host).await.err().expect(host);
            assert!(err.to_string().contains("non-public"), "{host}: {err}");
        }
    }

    #[test]
    fn fake_ip_proxy_answers_are_accepted_for_names_only() {
        // Clash / sing-box in fake-IP mode answer every name from 198.18.0.0/15
        let fake: IpAddr = "198.18.0.42".parse().unwrap();
        assert!(!is_disallowed_resolved_ip(fake));
        assert!(!is_disallowed_resolved_ip("::ffff:198.19.1.1".parse().unwrap()));
        // ...but a literal one in a URL stays refused, like every other non-public address
        assert!(is_disallowed_ip(fake));
        assert!(check_https_url("https://198.18.0.42/").is_err());
        for ip in ["127.0.0.1", "10.0.0.1", "192.168.1.1", "169.254.1.1", "100.64.0.1", "::1"] {
            assert!(is_disallowed_resolved_ip(ip.parse().unwrap()), "{ip}");
        }
    }

    #[tokio::test]
    async fn every_client_refuses_a_name_that_leads_to_this_pc() {
        if proxy_in_environment() {
            return; // the proxy resolves the names
        }
        for client in [
            http_client(5).unwrap(),
            http_client_no_redirect(5).unwrap(),
            http_client_download().unwrap(),
        ] {
            let err = client.get("https://localhost:9/").send().await.unwrap_err();
            assert!(with_causes(&err).contains("non-public"), "{}", with_causes(&err));
        }
    }

    #[test]
    fn a_download_has_no_overall_deadline() {
        // NET-12: the 30-minute deadline cut big releases that were still coming
        let described = |client: reqwest::Client| format!("{:?}", client);
        assert!(described(http_client(30).unwrap()).contains("TotalTimeout"));
        let download = described(http_client_download().unwrap());
        assert!(!download.contains("TotalTimeout"), "{download}");
        assert!(download.contains("read_timeout"), "{download}");
    }
}
