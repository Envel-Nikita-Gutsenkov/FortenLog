//! Central policy for outbound HTTP requests (uptime monitors and integrations).
//!
//! By default only public IPv4/IPv6 destinations are permitted. Administrators
//! may explicitly allow internal ranges (for legitimate intranet monitoring) via
//! `FORTENLOG_OUTBOUND_ALLOWED_CIDRS` (comma-separated IP/CIDR list).
//! Redirects are limited and every hop is re-validated. TLS verification is
//! never disabled.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

pub const MAX_OUTBOUND_REDIRECTS: usize = 3;
pub const MAX_OUTBOUND_RESPONSE_BYTES: u64 = 64 * 1024;

/// Classify addresses that must not be reached by default: loopback, private,
/// link-local/metadata, CGNAT, documentation, benchmarking, multicast, etc.
pub fn is_internal_ip(ip: IpAddr) -> bool {
    let ip = crate::middleware::client_ip::normalize_ip(ip);
    match ip {
        IpAddr::V4(v4) => is_internal_v4(v4),
        IpAddr::V6(v6) => is_internal_v6(v6),
    }
}

fn is_internal_v4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_multicast()
        || ip.is_unspecified()
        || o[0] == 0
        || (o[0] == 100 && (o[1] & 0xc0) == 64) // 100.64.0.0/10 CGNAT
        || (o[0] == 192 && o[1] == 0 && o[2] == 0) // 192.0.0.0/24 IETF
        || (o[0] == 198 && (o[1] == 18 || o[1] == 19)) // benchmarking
        || o[0] >= 240 // reserved
}

fn is_internal_v6(ip: Ipv6Addr) -> bool {
    let seg = ip.segments();
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || (seg[0] & 0xfe00) == 0xfc00 // unique local fc00::/7
        || (seg[0] & 0xffc0) == 0xfe80 // link-local fe80::/10
        || (seg[0] == 0x2001 && seg[1] == 0x0db8) // documentation
        || (seg[0] == 0x2002) // 6to4 embedding possible private v4
        || (seg[0] & 0xff00) == 0xff00
}

fn allowed_internal_cidrs() -> Vec<crate::middleware::client_ip::Cidr> {
    std::env::var("FORTENLOG_OUTBOUND_ALLOWED_CIDRS")
        .map(|v| {
            v.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .filter_map(crate::middleware::client_ip::Cidr::parse)
                .collect()
        })
        .unwrap_or_default()
}

fn destination_allowed(ip: IpAddr, allow_internal: &[crate::middleware::client_ip::Cidr]) -> bool {
    if !is_internal_ip(ip) {
        return true;
    }
    crate::middleware::client_ip::ip_in_cidrs(ip, allow_internal)
}

/// Validates scheme, absence of credentials, and literal IP restrictions.
pub fn validate_outbound_url(raw: &str) -> Result<reqwest::Url, String> {
    let url = reqwest::Url::parse(raw.trim()).map_err(|_| "Invalid URL".to_string())?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("Only http and https URLs are allowed".into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("URLs with embedded credentials are not allowed".into());
    }
    if url.host_str().is_none() {
        return Err("URL must contain a host".into());
    }
    if let Some(host) = url.host_str() {
        if let Ok(ip) = host.trim_matches(|c| c == '[' || c == ']').parse::<IpAddr>() {
            let allow = allowed_internal_cidrs();
            if !destination_allowed(ip, &allow) {
                return Err("Destination address is not permitted".into());
            }
        }
    }
    Ok(url)
}

/// Resolves DNS and validates every candidate address, returning a pinned
/// socket address for the first allowed result.
pub async fn resolve_validated_target(url: &reqwest::Url) -> Result<(String, SocketAddr), String> {
    let host = url.host_str().ok_or_else(|| "Missing host".to_string())?.to_string();
    let port = url.port_or_known_default().ok_or_else(|| "Missing port".to_string())?;

    if let Ok(ip) = host.trim_matches(|c| c == '[' || c == ']').parse::<IpAddr>() {
        let allow = allowed_internal_cidrs();
        if !destination_allowed(ip, &allow) {
            return Err("Destination address is not permitted".into());
        }
        return Ok((host, SocketAddr::new(ip, port)));
    }

    let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), port))
        .await
        .map_err(|_| "DNS resolution failed".to_string())?
        .collect();
    if addrs.is_empty() {
        return Err("DNS resolution returned no addresses".into());
    }
    let allow = allowed_internal_cidrs();
    if addrs.iter().any(|a| !destination_allowed(a.ip(), &allow)) {
        return Err("Destination resolves to a forbidden address".into());
    }
    Ok((host, addrs[0]))
}

/// Performs a single monitored request with policy enforcement and bounded
/// redirects. Response bodies are not read, protecting the host from large
/// downloads; only the status code is returned.
pub async fn monitored_get(raw_url: &str) -> Result<(u16, u64), String> {
    let mut current = validate_outbound_url(raw_url)?;

    for _hop in 0..=MAX_OUTBOUND_REDIRECTS {
        let (host, pinned) = resolve_validated_target(&current).await?;
        let mut client_builder = reqwest::Client::builder()
            .user_agent("FortenLog-Uptime-Bot/1.0")
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(10));
        if pinned.ip().to_string() != host {
            client_builder = client_builder.resolve(&host, pinned);
        }
        let client = client_builder
            .build()
            .map_err(|_| "Failed to build HTTP client".to_string())?;

        let started = std::time::Instant::now();
        let response = client
            .get(current.clone())
            .send()
            .await
            .map_err(|_| "Request failed".to_string())?;
        let status = response.status();
        let latency_ms = started.elapsed().as_millis() as u64;

        if response.content_length().unwrap_or(0) > MAX_OUTBOUND_RESPONSE_BYTES {
            return Err("Response too large".into());
        }

        if status.is_redirection() {
            if let Some(location) = response.headers().get("location").and_then(|v| v.to_str().ok()) {
                let next = current
                    .join(location)
                    .map_err(|_| "Invalid redirect target".to_string())?;
                current = validate_outbound_url(next.as_str())?;
                continue;
            }
        }
        return Ok((status.as_u16(), latency_ms));
    }

    Err("Too many redirects".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_http_schemes_and_userinfo() {
        assert!(validate_outbound_url("file:///etc/passwd").is_err());
        assert!(validate_outbound_url("gopher://example.com").is_err());
        assert!(validate_outbound_url("https://user:pass@example.com").is_err());
        assert!(validate_outbound_url("https://example.com/health").is_ok());
    }

    #[test]
    fn rejects_internal_literal_destinations_by_default() {
        for url in [
            "http://127.0.0.1/",
            "http://169.254.169.254/latest/meta-data",
            "http://10.0.0.1/",
            "http://192.168.1.1/",
            "http://[::1]/",
            "http://[fc00::1]/",
        ] {
            assert!(validate_outbound_url(url).is_err(), "{url}");
        }
    }

    #[test]
    fn classifies_internal_ranges() {
        assert!(is_internal_ip("127.0.0.1".parse().unwrap()));
        assert!(is_internal_ip("169.254.169.254".parse().unwrap()));
        assert!(is_internal_ip("100.64.0.1".parse().unwrap()));
        assert!(is_internal_ip("fd00::1".parse().unwrap()));
        assert!(!is_internal_ip("93.184.216.34".parse().unwrap()));
    }
}
