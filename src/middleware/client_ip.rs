//! Centralized client IP extraction with explicit trusted reverse-proxy support.
//!
//! Forwarded headers are only honoured when the immediate TCP peer address is
//! contained in the configured trusted proxy list (`FORTENLOG_TRUSTED_PROXIES`).
//! When the list is empty (default) only the socket peer address is used.

use axum::http::HeaderMap;
use std::net::IpAddr;

/// A parsed CIDR network (or a single IP address as /32 or /128).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cidr {
    pub addr: IpAddr,
    pub prefix: u8,
}

impl Cidr {
    pub fn parse(entry: &str) -> Option<Self> {
        let entry = entry.trim();
        if entry.is_empty() {
            return None;
        }
        if let Some((addr, prefix)) = entry.split_once('/') {
            let addr: IpAddr = addr.trim().parse().ok()?;
            let prefix: u8 = prefix.trim().parse().ok()?;
            let max = match addr {
                IpAddr::V4(_) => 32,
                IpAddr::V6(_) => 128,
            };
            if prefix > max {
                return None;
            }
            Some(Cidr { addr, prefix })
        } else {
            let addr: IpAddr = entry.parse().ok()?;
            let prefix = match addr {
                IpAddr::V4(_) => 32,
                IpAddr::V6(_) => 128,
            };
            Some(Cidr { addr, prefix })
        }
    }

    pub fn contains(&self, ip: IpAddr) -> bool {
        match (normalize_ip(self.addr), normalize_ip(ip)) {
            (IpAddr::V4(net), IpAddr::V4(candidate)) => {
                if self.prefix == 0 {
                    return true;
                }
                let bits = (self.prefix as u32).min(32);
                let mask = u32::MAX << (32 - bits);
                (u32::from(net) & mask) == (u32::from(candidate) & mask)
            }
            (IpAddr::V6(net), IpAddr::V6(candidate)) => {
                if self.prefix == 0 {
                    return true;
                }
                let bits = (self.prefix as u32).min(128);
                let mask = u128::MAX << (128 - bits);
                (u128::from(net) & mask) == (u128::from(candidate) & mask)
            }
            _ => false,
        }
    }
}
/// Normalise IPv4-mapped IPv6 addresses to plain IPv4 addresses.
pub fn normalize_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            None => IpAddr::V6(v6),
        },
        other => other,
    }
}

/// Parse a comma-separated list of IPs/CIDRs.
pub fn parse_cidr_list(raw: &str) -> Vec<Cidr> {
    raw.split(',')
        .filter_map(Cidr::parse)
        .collect()
}

/// Trusted reverse proxies from `FORTENLOG_TRUSTED_PROXIES` (comma separated IPs/CIDRs).
/// Empty by default: no forwarded header is trusted.
pub fn trusted_proxies() -> Vec<Cidr> {
    std::env::var("FORTENLOG_TRUSTED_PROXIES")
        .map(|v| parse_cidr_list(&v))
        .unwrap_or_default()
}

/// Optional IP/CIDR allowlist restricting the administrative panel.
/// `FORTENLOG_ADMIN_ALLOWED_IPS`; empty or `*` means unrestricted.
/// Parse `FORTENLOG_ADMIN_ALLOWED_IPS`.
///
/// * `None` means the setting is absent, empty, or explicitly `*` (unrestricted).
/// * `Some(list)` means restriction is enabled. Invalid tokens are ignored, but
///   if every token is invalid the list is empty and the caller must fail closed
///   (deny every request) rather than silently disabling the allowlist.
pub fn parse_admin_allowlist(raw: &str) -> Option<Vec<Cidr>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "*" {
        return None;
    }
    let tokens: Vec<&str> = trimmed
        .split(',')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    if tokens.is_empty() || tokens.iter().all(|s| *s == "*") {
        return None;
    }
    Some(
        tokens
            .into_iter()
            .filter(|s| *s != "*")
            .filter_map(Cidr::parse)
            .collect(),
    )
}

/// Returns `None` when the environment variable is unset/disabled.
pub fn admin_allowlist_from_env() -> Option<Vec<Cidr>> {
    std::env::var("FORTENLOG_ADMIN_ALLOWED_IPS")
        .ok()
        .and_then(|v| parse_admin_allowlist(&v))
}

/// Backwards-compatible parsing (invalid entries ignored).
pub fn admin_allowed_ips() -> Vec<Cidr> {
    admin_allowlist_from_env().unwrap_or_default()
}

pub fn stealth_mode_enabled() -> bool {
    std::env::var("FORTENLOG_STEALTH_MODE")
        .map(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
}

pub fn ip_in_cidrs(ip: IpAddr, cidrs: &[Cidr]) -> bool {
    let ip = normalize_ip(ip);
    cidrs.iter().any(|c| c.contains(ip))
}

pub fn ip_str_in_list(ip: &str, entries: &[String]) -> bool {
    let parsed: Option<IpAddr> = ip.trim().parse().ok();
    for entry in entries {
        let entry = entry.trim();
        if entry == "*" {
            return true;
        }
        if entry.eq_ignore_ascii_case(ip.trim()) {
            return true;
        }
        if let (Some(client), Some(net)) = (parsed, Cidr::parse(entry)) {
            if net.contains(client) {
                return true;
            }
        }
    }
    false
}

fn parse_ip_token(raw: &str) -> Option<IpAddr> {
    let mut s = raw.trim().trim_matches('"');
    if s.is_empty() || s.eq_ignore_ascii_case("unknown") || s.eq_ignore_ascii_case("_hidden") {
        return None;
    }
    // Strip brackets and optional port for IPv6: [::1]:1234
    if let Some(rest) = s.strip_prefix('[') {
        if let Some((inside, after)) = rest.split_once(']') {
            s = inside;
            let _ = after;
        }
    } else if let Some((host, port)) = s.rsplit_once(':') {
        // Only strip :port when it is not part of an IPv6 literal.
        if host.matches(':').count() == 0 && host.contains('.') {
            if let Ok(p) = port.parse::<u16>() {
                let _ = p;
                s = host;
            }
        } else if host.contains('.') && port.chars().all(|c| c.is_ascii_digit()) {
            s = host;
        }
    }
    s.parse::<IpAddr>().ok().map(normalize_ip)
}

/// Extract the `for=` entries from the RFC 7239 `Forwarded` header.
fn parse_forwarded_header(value: &str) -> Vec<IpAddr> {
    let mut out = Vec::new();
    for element in value.split(',') {
        for pair in element.split(';') {
            let pair = pair.trim();
            if let Some((key, val)) = pair.split_once('=') {
                if key.trim().eq_ignore_ascii_case("for") {
                    if let Some(ip) = parse_ip_token(val) {
                        out.push(ip);
                    }
                }
            }
        }
    }
    out
}

fn extract_from_xff(headers: &HeaderMap, peer: IpAddr, trusted: &[Cidr]) -> Option<IpAddr> {
    let values = headers.get_all("x-forwarded-for");
    let mut chain: Vec<IpAddr> = Vec::new();
    for v in values.iter() {
        if let Ok(s) = v.to_str() {
            for part in s.split(',') {
                if let Some(ip) = parse_ip_token(part) {
                    chain.push(ip);
                }
            }
        }
    }
    if chain.is_empty() {
        return None;
    }
    // Walk from the closest hop (right) to the furthest (left). Skip trusted
    // proxies; the first untrusted address is the real client.
    for ip in chain.iter().rev() {
        if !ip_in_cidrs(*ip, trusted) {
            return Some(*ip);
        }
    }
    // If every hop is trusted, fall back to the left-most entry.
    chain.first().copied().or(Some(peer))
}

/// Public entry point: resolve the effective client IP.
pub fn client_ip_from_parts(headers: &HeaderMap, peer: Option<IpAddr>) -> IpAddr {
    let trusted = trusted_proxies();
    client_ip_with_trusted(headers, peer, &trusted)
}

pub fn client_ip_with_trusted(headers: &HeaderMap, peer: Option<IpAddr>, trusted: &[Cidr]) -> IpAddr {
    let peer_norm = peer.map(normalize_ip);
    let fallback = peer_norm.unwrap_or(IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED));
    let Some(peer_ip) = peer_norm else {
        return fallback;
    };
    if trusted.is_empty() || !ip_in_cidrs(peer_ip, trusted) {
        return peer_ip;
    }

    if let Some(ip) = extract_from_xff(headers, peer_ip, trusted) {
        return normalize_ip(ip);
    }
    if let Some(v) = headers.get("x-real-ip").and_then(|v| v.to_str().ok()) {
        if let Some(ip) = parse_ip_token(v) {
            return ip;
        }
    }
    if let Some(v) = headers.get("forwarded").and_then(|v| v.to_str().ok()) {
        let fwd = parse_forwarded_header(v);
        for ip in fwd.iter().rev() {
            if !ip_in_cidrs(*ip, trusted) {
                return *ip;
            }
        }
        if let Some(ip) = fwd.first() {
            return *ip;
        }
    }
    if let Some(v) = headers.get("cf-connecting-ip").and_then(|v| v.to_str().ok()) {
        if let Some(ip) = parse_ip_token(v) {
            return ip;
        }
    }
    peer_ip
}

/// Determine whether the request arrived over HTTPS, considering a trusted
/// reverse proxy's `X-Forwarded-Proto` / RFC 7239 `Forwarded: proto=`.
pub fn request_is_https(headers: &HeaderMap, peer: Option<IpAddr>) -> bool {
    if let Ok(flag) = std::env::var("FORTENLOG_COOKIE_SECURE") {
        match flag.to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => return true,
            "false" | "0" | "no" => return false,
            _ => {}
        }
    }
    if let Ok(origin) = std::env::var("FORTENLOG_PUBLIC_ORIGIN") {
        if origin.to_ascii_lowercase().starts_with("https://") {
            return true;
        }
    }
    let trusted = trusted_proxies();
    if let Some(peer_ip) = peer.map(normalize_ip) {
        if ip_in_cidrs(peer_ip, &trusted) {
            if let Some(proto) = headers.get("x-forwarded-proto").and_then(|v| v.to_str().ok()) {
                if proto.split(',').next().map(|p| p.trim().eq_ignore_ascii_case("https")).unwrap_or(false) {
                    return true;
                }
            }
            if let Some(fwd) = headers.get("forwarded").and_then(|v| v.to_str().ok()) {
                for element in fwd.split(',') {
                    for pair in element.split(';') {
                        if let Some((k, v)) = pair.trim().split_once('=') {
                            if k.trim().eq_ignore_ascii_case("proto")
                                && v.trim().trim_matches('"').eq_ignore_ascii_case("https")
                            {
                                return true;
                            }
                        }
                    }
                }
            }
        }
    }
    false
}

/// Mask an IPv4 or IPv6 address for logging/audit (privacy-preserving).
pub fn mask_ip(ip: &str) -> String {
    if let Ok(parsed) = ip.trim().parse::<IpAddr>() {
        match normalize_ip(parsed) {
            IpAddr::V4(v4) => {
                let o = v4.octets();
                return format!("{}.{}.{}.0", o[0], o[1], o[2]);
            }
            IpAddr::V6(v6) => {
                let segs = v6.segments();
                return format!("{:x}:{:x}:{:x}::", segs[0], segs[1], segs[2]);
            }
        }
    }
    if let Some((ip_part, _port)) = ip.rsplit_once(':') {
        if let Ok(IpAddr::V4(v4)) = ip_part.parse::<IpAddr>() {
            let o = v4.octets();
            return format!("{}.{}.{}.0", o[0], o[1], o[2]);
        }
    }
    ip.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn peer(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn ignores_forwarded_headers_without_trusted_proxy() {
        let mut h = HeaderMap::new();
        h.insert("x-forwarded-for", HeaderValue::from_static("203.0.113.9"));
        h.insert("x-real-ip", HeaderValue::from_static("203.0.113.9"));
        let ip = client_ip_with_trusted(&h, Some(peer("198.51.100.5")), &[]);
        assert_eq!(ip, peer("198.51.100.5"));
    }

    #[test]
    fn trusts_xff_from_trusted_proxy_and_walks_chain() {
        let trusted = parse_cidr_list("127.0.0.1,10.0.0.0/8");
        let mut h = HeaderMap::new();
        h.insert(
            "x-forwarded-for",
            HeaderValue::from_static("203.0.113.7, 10.1.2.3, 127.0.0.1"),
        );
        let ip = client_ip_with_trusted(&h, Some(peer("127.0.0.1")), &trusted);
        assert_eq!(ip, peer("203.0.113.7"));
    }

    #[test]
    fn ignores_spoofed_xff_when_peer_untrusted() {
        let trusted = parse_cidr_list("10.0.0.0/8");
        let mut h = HeaderMap::new();
        h.insert("x-forwarded-for", HeaderValue::from_static("1.2.3.4"));
        let ip = client_ip_with_trusted(&h, Some(peer("203.0.113.50")), &trusted);
        assert_eq!(ip, peer("203.0.113.50"));
    }

    #[test]
    fn normalizes_ipv4_mapped_ipv6() {
        assert_eq!(normalize_ip(peer("::ffff:192.0.2.10")), peer("192.0.2.10"));
        let trusted = parse_cidr_list("::ffff:127.0.0.1");
        assert!(ip_in_cidrs(peer("127.0.0.1"), &trusted));
    }

    #[test]
    fn cidr_edge_cases() {
        let any = Cidr::parse("0.0.0.0/0").unwrap();
        assert!(any.contains(peer("203.0.113.1")));
        // /0 for IPv4 must not match an IPv6 address.
        assert!(!any.contains(peer("2001:db8::1")));
        let any6 = Cidr::parse("::/0").unwrap();
        assert!(any6.contains(peer("2001:db8::1")));
        assert!(!any6.contains(peer("203.0.113.1")));
        let single = Cidr::parse("198.51.100.7/32").unwrap();
        assert!(single.contains(peer("198.51.100.7")));
        assert!(!single.contains(peer("198.51.100.8")));
        let net6 = Cidr::parse("2001:db8::/32").unwrap();
        assert!(net6.contains(peer("2001:db8:abcd::1")));
        assert!(!net6.contains(peer("2001:db9::1")));
    }

    #[test]
    fn allowlist_handles_plain_and_cidr() {
        let entries = vec!["192.0.2.0/24".to_string(), "2001:db8::1".to_string()];
        assert!(ip_str_in_list("192.0.2.44", &entries));
        assert!(ip_str_in_list("2001:db8::1", &entries));
        assert!(!ip_str_in_list("198.51.100.1", &entries));
    }

    #[test]
    fn masks_ipv4_and_ipv6() {
        assert_eq!(mask_ip("203.0.113.9"), "203.0.113.0");
        assert_eq!(mask_ip("2001:db8:1234:5678::1"), "2001:db8:1234::");
    }

    #[test]
    fn admin_allowlist_parse_fails_closed_on_garbage() {
        assert!(parse_admin_allowlist("").is_none());
        assert!(parse_admin_allowlist("*").is_none());
        let parsed = parse_admin_allowlist("not-an-ip, 10.0.0.0/8").unwrap();
        assert_eq!(parsed.len(), 1);
        assert!(parsed[0].contains(peer("10.1.2.3")));
        // Configured but entirely invalid => Some(empty) so callers deny all.
        let invalid = parse_admin_allowlist("definitely-not-cidr").unwrap();
        assert!(invalid.is_empty());
    }

    #[test]
    fn parses_forwarded_rfc7239() {
        let trusted = parse_cidr_list("127.0.0.1");
        let mut h = HeaderMap::new();
        h.insert(
            "forwarded",
            HeaderValue::from_static("for=\"[2001:db8::5]:4711\";proto=https, for=127.0.0.1"),
        );
        let ip = client_ip_with_trusted(&h, Some(peer("127.0.0.1")), &trusted);
        assert_eq!(ip, peer("2001:db8::5"));
    }
}
