use futures_util::StreamExt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

static OFFLINE_MODE: AtomicBool = AtomicBool::new(false);

/// Enables or disables Mango's strict airplane / offline mode (blocks all outbound HTTP).
pub fn set_offline_mode(offline: bool) {
    OFFLINE_MODE.store(offline, Ordering::Relaxed);
}

pub fn is_offline_mode() -> bool {
    OFFLINE_MODE.load(Ordering::Relaxed)
}

/// Returns `Err("OFFLINE_MODE")` whenever strict offline mode is active.
pub fn ensure_online() -> Result<(), String> {
    if is_offline_mode() {
        Err("OFFLINE_MODE".into())
    } else {
        Ok(())
    }
}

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
                // Benchmarking 198.18.0.0/15, special uses 192.0.0.0/24 & reserved 240.0.0.0/4
                || (o[0] == 198 && (o[1] & 0xFE) == 18)
                || o[..3] == [192, 0, 0]
                || o[0] >= 240
        }
        IpAddr::V6(v6) => {
            if v6.is_loopback() || v6.is_unspecified() {
                return true;
            }
            if let Some(v4) = ipv4_in(v6) {
                return is_disallowed_ip(IpAddr::V4(v4));
            }
            let s = v6.segments();
            v6.is_multicast()
                // Unique local fc00::/7, link-local fe80::/10 & the site-local fec0::/10 of old
                || (s[0] & 0xfe00) == 0xfc00
                || matches!(s[0] & 0xffc0, 0xfe80 | 0xfec0)
                // Teredo, documentation & addresses that lead nowhere
                || s[..2] == [0x2001, 0]
                || s[..2] == [0x2001, 0xdb8]
                || s[..4] == [0x100, 0, 0, 0]
        }
    }
}

/// The IPv4 address an IPv6 one stands for, which tells where it leads: written in it (`::ffff:a.b.c.d`,
/// `::a.b.c.d`), behind a 6to4 relay (2002::/16), or on a network without IPv4, whose names all
/// answer with 64:ff9b::/96 (NAT64).
fn ipv4_in(v6: Ipv6Addr) -> Option<Ipv4Addr> {
    let s = v6.segments();
    let from = |high: u16, low: u16| Ipv4Addr::from((u32::from(high) << 16) | u32::from(low));
    match s {
        [0, 0, 0, 0, 0, 0 | 0xffff, high, low] | [0, 0, 0, 0, 0xffff, 0, high, low] => Some(from(high, low)),
        [0x64, 0xff9b, 0, 0, 0, 0, high, low] | [0x64, 0xff9b, 1, _, _, _, high, low] => Some(from(high, low)),
        [0x2002, high, low, ..] => Some(from(high, low)),
        _ => None,
    }
}

/// An address a host *name* resolved to: like `is_disallowed_ip`, except for 198.18.0.0/15.
/// "Fake-IP" proxies (Clash, sing-box, Surge in TUN mode) answer every DNS query from that range
/// and forward the connection to the real host by name: refusing it cut every request of the
/// players who use one. A literal 198.18.x.x in a URL is still refused.
pub fn is_disallowed_resolved_ip(ip: IpAddr) -> bool {
    let v4 = match ip {
        IpAddr::V4(v4) => Some(v4),
        IpAddr::V6(v6) => ipv4_in(v6),
    };
    let fake_ip = v4.is_some_and(|v4| v4.octets()[0] == 198 && (v4.octets()[1] & 0xFE) == 18);
    !fake_ip && is_disallowed_ip(ip)
}

/// Synchronous URL syntax, HTTPS scheme, and literal host/IP check (also used on redirects).
/// Its errors are coded (`URL_NOT_HTTPS`...), worded by the interface.
pub fn check_https_url(raw: &str) -> Result<reqwest::Url, String> {
    let invalid = || format!("URL_INVALID|{}", raw.trim());
    let parsed = reqwest::Url::parse(raw.trim()).map_err(|_| invalid())?;
    if parsed.scheme() != "https" {
        return Err("URL_NOT_HTTPS".into());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("URL_CREDENTIALS".into());
    }
    let host = parsed.host_str().ok_or_else(invalid)?;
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
        return Err(format!("URL_NOT_PUBLIC|{}", host));
    }
    if let Ok(ip) = host_lc.parse::<IpAddr>() {
        if is_disallowed_ip(ip) {
            return Err(format!("URL_NOT_PUBLIC|{}", host));
        }
    } else if !host_lc.contains('.') {
        return Err(format!("URL_NOT_PUBLIC|{}", host));
    }
    Ok(parsed)
}

/// Validates `https://` syntax and verifies via DNS lookup that no resolved IP is private/local.
pub async fn validate_public_https_url(raw: &str) -> Result<reqwest::Url, String> {
    ensure_online()?;
    validate_resolving(raw, !behind_a_proxy()).await
}

/// Without `resolving` the name here: a proxy does, and this PC's DNS may not know it at all.
async fn validate_resolving(raw: &str, resolving: bool) -> Result<reqwest::Url, String> {
    let parsed = check_https_url(raw)?;
    let host = parsed
        .host_str()
        .ok_or_else(|| format!("URL_INVALID|{}", raw.trim()))?
        .trim_matches(['[', ']'])
        .to_string();
    if let Ok(ip) = host.parse::<IpAddr>() {
        if is_disallowed_ip(ip) {
            return Err(format!("URL_NOT_PUBLIC|{}", host));
        }
        return Ok(parsed);
    }
    if !resolving {
        return Ok(parsed);
    }
    let port = parsed.port_or_known_default().unwrap_or(443);
    let addrs = tokio::time::timeout(
        Duration::from_secs(6),
        tokio::net::lookup_host((host.as_str(), port)),
    )
    .await
    .map_err(|_| format!("DNS_FAILED|{}", host))?
    .map_err(|_| format!("DNS_FAILED|{}", host))?;

    let mut count = 0usize;
    for sock in addrs {
        count += 1;
        if is_disallowed_resolved_ip(sock.ip()) {
            return Err(format!("URL_NOT_PUBLIC|{}", host));
        }
    }
    if count == 0 {
        return Err(format!("DNS_FAILED|{}", host));
    }
    Ok(parsed)
}

/// Resolves the host names of every connection Mango makes, and refuses a name that leads to a
/// non-public address (NET-08). The redirect policy runs synchronously and can only check a
/// target's syntax: `127.0.0.1.nip.io` or `printer.lan` pass it, and are refused here. The
/// check is made on the very addresses connected to, so a name that answers otherwise between
/// `validate_public_https_url` and the connection (DNS rebinding) is refused too. Literal IP
/// addresses are never resolved: `check_https_url` covers them, redirects included.
struct PublicOnlyResolver {
    /// When an explicit HTTP(S) proxy is configured, its own hostname may legitimately resolve to
    /// a LAN/loopback address while all direct (`NO_PROXY`) destinations still require public IPs.
    allowed_proxy_host: Option<String>,
}

impl reqwest::dns::Resolve for PublicOnlyResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_string();
        let allowed_proxy = self.allowed_proxy_host.clone();
        Box::pin(async move {
            let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0))
                .await?
                .collect();
            if addrs.is_empty() {
                return Err(format!("URL_NOT_PUBLIC|{}", host).into());
            }
            let host_lc = host
                .trim_matches(['[', ']'])
                .trim_end_matches('.')
                .to_ascii_lowercase();
            let is_configured_proxy = allowed_proxy.as_deref() == Some(host_lc.as_str());
            if !is_configured_proxy && addrs.iter().any(|a| is_disallowed_resolved_ip(a.ip())) {
                return Err(format!("URL_NOT_PUBLIC|{}", host).into());
            }
            Ok(Box::new(addrs.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

/// A proxy resolves the names itself, and may well be on this PC or the local network: the
/// resolver above would only see the proxy, and refuse it.
fn behind_a_proxy() -> bool {
    proxy_in_environment() || windows_proxy().is_some()
}

/// Parses an environment proxy variable, accepting ONLY valid `http://` or `https://` URLs with a
/// host (since `reqwest` is built without SOCKS support, `socks5://` is ignored by reqwest and
/// must NEVER disable `PublicOnlyResolver`).
fn env_http_proxy_url() -> Option<String> {
    for key in ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"] {
        let Some(raw) = std::env::var_os(key) else {
            continue;
        };
        let trimmed = raw.to_string_lossy().trim().to_string();
        if trimmed.is_empty() {
            continue;
        }
        let candidate = if trimmed.contains("://") {
            trimmed
        } else {
            format!("http://{trimmed}")
        };
        if let Ok(url) = reqwest::Url::parse(&candidate) {
            if matches!(url.scheme(), "http" | "https") && url.has_host() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Read by reqwest itself (strictly valid HTTP/HTTPS proxy URLs).
fn proxy_in_environment() -> bool {
    env_http_proxy_url().is_some()
}

fn host_of_proxy_url(raw: &str) -> Option<String> {
    let url = reqwest::Url::parse(raw).ok()?;
    let host = url.host_str()?;
    Some(
        host.trim_matches(['[', ']'])
            .trim_end_matches('.')
            .to_ascii_lowercase(),
    )
}

/// The proxy set in Windows, which the browsers of this PC go through: Mango is alone offline
/// without it where a company, a school or Clash put one there.
#[cfg(windows)]
fn windows_proxy() -> Option<String> {
    use windows_sys::Win32::System::Registry::{
        RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
    };
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let key = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings");
    let read = |name: &str, kind: u32, into: *mut u16, length: usize| {
        let mut bytes = (length * 2) as u32;
        // SAFETY: both names end with a zero, and `into` has room for `length` units of 2 bytes
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                wide(name).as_ptr(),
                kind,
                std::ptr::null_mut(),
                into.cast(),
                &mut bytes,
            )
        };
        status == 0
    };
    let (mut enabled, mut server) = ([0u16; 2], [0u16; 1024]);
    if !read("ProxyEnable", RRF_RT_REG_DWORD, enabled.as_mut_ptr(), 2) || enabled == [0, 0] {
        return None;
    }
    read("ProxyServer", RRF_RT_REG_SZ, server.as_mut_ptr(), server.len()).then_some(())?;
    let end = server.iter().position(|&unit| unit == 0).unwrap_or(server.len());
    https_proxy_in(&String::from_utf16_lossy(&server[..end]))
}

#[cfg(not(windows))]
fn windows_proxy() -> Option<String> {
    None
}

/// The proxy of https addresses in what Windows keeps: `host:port`, or one for each protocol,
/// `http=host:port;https=host:port`. A SOCKS one is left out, as reqwest is built without it.
#[cfg(windows)]
fn https_proxy_in(setting: &str) -> Option<String> {
    let server = match setting.contains('=') {
        true => setting
            .split([';', ' '])
            .map(str::trim)
            .find_map(|one| {
                let (scheme, addr) = one.split_once('=')?;
                scheme.eq_ignore_ascii_case("https").then_some(addr.trim())
            })?,
        false => setting.trim(),
    };
    if server.is_empty() {
        return None;
    }
    let address = match server.contains("://") {
        true => server.to_string(),
        false => format!("http://{server}"),
    };
    let url = reqwest::Url::parse(&address).ok()?;
    (matches!(url.scheme(), "http" | "https") && url.has_host()).then_some(address)
}

fn client_builder() -> reqwest::ClientBuilder {
    let mut builder = reqwest::Client::builder()
        .user_agent(concat!(
            "Mango-Recomp-Launcher/",
            env!("CARGO_PKG_VERSION")
        ))
        .connect_timeout(Duration::from_secs(10));
    let proxy_url = if let Some(env_url) = env_http_proxy_url() {
        Some(env_url)
    } else if let Some(wp) = windows_proxy() {
        if let Ok(proxy) = reqwest::Proxy::all(&wp) {
            builder = builder.proxy(proxy);
            Some(wp)
        } else {
            None
        }
    } else {
        None
    };
    let allowed_proxy_host = proxy_url.as_deref().and_then(host_of_proxy_url);
    builder.dns_resolver(Arc::new(PublicOnlyResolver { allowed_proxy_host }))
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
    ensure_online()?;
    client_builder()
        .timeout(Duration::from_secs(timeout_secs.max(5)))
        .redirect(redirect_policy())
        .build()
        .map_err(|e| e.to_string())
}

/// Same client, but redirects are returned as-is so their target can be read.
pub fn http_client_no_redirect(timeout_secs: u64) -> Result<reqwest::Client, String> {
    ensure_online()?;
    client_builder()
        .timeout(Duration::from_secs(timeout_secs.max(5)))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())
}

/// For release downloads: no overall deadline, which cut a big release that was still coming
/// on a slow line (NET-12), but a connection that stays silent for a minute is dropped.
pub fn http_client_download() -> Result<reqwest::Client, String> {
    ensure_online()?;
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
            return Err("RESPONSE_TOO_LARGE".into());
        }
    }
    let mut buf = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| e.to_string())?;
        if buf.len().saturating_add(bytes.len()) > max_bytes {
            return Err("RESPONSE_TOO_LARGE".into());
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
        let resolve = |host: &str| {
            PublicOnlyResolver { allowed_proxy_host: None }.resolve(host.parse().unwrap())
        };
        assert!(resolve("1.1.1.1").await.is_ok());
        for host in ["127.0.0.1", "192.168.1.10", "localhost"] {
            let err = resolve(host).await.err().expect(host);
            assert!(err.to_string().contains("URL_NOT_PUBLIC"), "{host}: {err}");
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
    async fn behind_a_proxy_names_are_left_to_it() {
        // A company's DNS may know its own names only (`.invalid` is known to none): nothing could
        // be read, though the proxy was ready to
        let url = "https://github.invalid/o/r/releases/latest";
        assert_eq!(validate_resolving(url, false).await.unwrap().as_str(), url);
        for refused in ["https://192.168.1.1/", "https://localhost/", "http://github.com/"] {
            assert!(validate_resolving(refused, false).await.is_err(), "{refused}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn the_proxy_set_in_windows_is_read_as_windows_writes_it() {
        let read = |setting: &str| https_proxy_in(setting);
        for clash in [
            "127.0.0.1:7890",
            "http://127.0.0.1:7890",
            "http=127.0.0.1:1;https=127.0.0.1:7890",
            "HTTP=127.0.0.1:1; HTTPS=127.0.0.1:7890",
        ] {
            assert_eq!(read(clash).as_deref(), Some("http://127.0.0.1:7890"), "{clash}");
        }
        assert_eq!(
            read("proxy.company.local:8080").as_deref(),
            Some("http://proxy.company.local:8080")
        );
        for none in ["", "http=127.0.0.1:7890", "socks=127.0.0.1:1080", "socks5://127.0.0.1:1080"] {
            assert_eq!(read(none), None, "{none}");
        }
    }

    #[tokio::test]
    async fn every_client_refuses_a_name_that_leads_to_this_pc() {
        if behind_a_proxy() {
            return; // the proxy resolves the names
        }
        for client in [
            http_client(5).unwrap(),
            http_client_no_redirect(5).unwrap(),
            http_client_download().unwrap(),
        ] {
            let err = client.get("https://localhost:9/").send().await.unwrap_err();
            assert!(with_causes(&err).contains("URL_NOT_PUBLIC"), "{}", with_causes(&err));
        }
    }

    #[test]
    fn an_ipv6_address_leads_where_the_ipv4_one_it_holds_does() {
        let refused = |ip: &str| is_disallowed_ip(ip.parse().unwrap());
        for ip in [
            "::1", "::", "fe80::1", "fec0::1", "fd00::1", "ff02::1", "2001:db8::1", "2001:0:4136:e378::1", "100::1",
            "::ffff:127.0.0.1", "::192.168.1.1", "::ffff:0:10.0.0.1", "64:ff9b::192.168.1.1", "64:ff9b::7f00:1",
            "2002:c0a8:101::1", "192.0.0.8",
        ] {
            assert!(refused(ip), "{ip}");
        }
        // GitHub's, as a network without IPv4 gives it: Mango works there
        for ip in ["64:ff9b::140.82.121.4", "2606:50c0:8000::153", "::ffff:140.82.121.4", "2002:8c52:7904::1"] {
            assert!(!refused(ip) && !is_disallowed_resolved_ip(ip.parse().unwrap()), "{ip}");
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
