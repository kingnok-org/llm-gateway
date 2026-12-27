//! Base URL validation and SSRF helpers for user-supplied provider URLs.

use std::net::IpAddr;

use url::Url;

/// A parsed upstream base URL.
#[derive(Debug, Clone)]
pub struct ValidatedBaseUrl {
    /// Parsed URL.
    pub url: Url,
    /// Normalized string with trailing slashes removed.
    pub normalized: String,
}

impl ValidatedBaseUrl {
    /// Host as a string. The URL has already been validated to contain one.
    pub fn host(&self) -> &str {
        self.url.host_str().unwrap_or_default()
    }

    /// Effective port, defaulting by scheme.
    pub fn port(&self) -> u16 {
        self.url
            .port_or_known_default()
            .unwrap_or(if self.url.scheme() == "https" {
                443
            } else {
                80
            })
    }
}

/// Validate the shape of a provider base URL.
///
/// Only `http`/`https` URLs without embedded credentials, query strings or
/// fragments are accepted. Network-level SSRF checks are performed by the
/// caller after DNS resolution.
pub fn validate_base_url_shape(raw: &str) -> Result<ValidatedBaseUrl, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Base URL 不能为空".to_owned());
    }
    if trimmed.len() > 2048 {
        return Err("Base URL 过长".to_owned());
    }
    let url = Url::parse(trimmed)
        .map_err(|_| "Base URL 格式不正确，请填写完整 http(s) 地址".to_owned())?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("Base URL 仅支持 http 或 https 协议".to_owned());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("Base URL 不能包含用户名或密码".to_owned());
    }
    if url.host_str().map(str::is_empty).unwrap_or(true) {
        return Err("Base URL 必须包含主机名".to_owned());
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err("Base URL 不能包含查询参数或锚点".to_owned());
    }
    let normalized = trimmed.trim_end_matches('/').to_owned();
    Ok(ValidatedBaseUrl { url, normalized })
}

/// Returns `true` for hostnames that always point at the local machine.
pub fn is_local_hostname(host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    host == "localhost" || host.ends_with(".localhost")
}

/// Check whether an IP address is loopback.
pub fn is_loopback_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6
                    .to_ipv4_mapped()
                    .map(|v4| v4.is_loopback())
                    .unwrap_or(false)
        }
    }
}

/// Returns `true` for private, link-local, CGNAT, unspecified, multicast,
/// documentation and other non-global IPv4/IPv6 ranges.
pub fn is_private_or_special_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let octets = v4.octets();
            v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_documentation()
                || v4.is_multicast()
                || v4.is_unspecified()
                || octets[0] == 0
                // 100.64.0.0/10 carrier-grade NAT
                || (octets[0] == 100 && (64..=127).contains(&octets[1]))
                // 192.0.0.0/24 IETF protocol assignments
                || (octets[0] == 192 && octets[1] == 0 && octets[2] == 0)
                // 198.18.0.0/15 benchmarking
                || (octets[0] == 198 && (octets[1] == 18 || octets[1] == 19))
                // 240.0.0.0/4 reserved
                || octets[0] >= 240
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_private_or_special_ip(IpAddr::V4(v4));
            }
            let segments = v6.segments();
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                // fc00::/7 unique local
                || (segments[0] & 0xfe00) == 0xfc00
                // fe80::/10 link-local
                || (segments[0] & 0xffc0) == 0xfe80
                // 2001:db8::/32 documentation
                || (segments[0] == 0x2001 && segments[1] == 0x0db8)
                // 64:ff9b::/96 NAT64 can embed private IPv4 addresses; block conservatively
                || (segments[0] == 0x0064 && segments[1] == 0xff9b && segments[2] == 0 && segments[3] == 0 && segments[4] == 0 && segments[5] == 0)
        }
    }
}

/// Validate the resolved targets of an upstream base URL against SSRF rules.
///
/// Loopback addresses are allowed only for [`ProviderKind::Ollama`]; every
/// other private/special range is rejected. Callers that explicitly opt in to
/// private upstreams (e.g. local development) skip this function.
pub fn validate_resolved_targets(
    kind: crate::model::ProviderKind,
    host: &str,
    addrs: &[IpAddr],
) -> Result<(), String> {
    validate_resolved_targets_with_loopback(host, addrs, kind.allows_loopback())
}

/// Validate resolved targets for an MCP server URL.
///
/// Local MCP servers commonly listen on loopback, so loopback targets are
/// allowed here; private networks, link-local and other special ranges stay
/// blocked unless private upstreams were explicitly enabled.
pub fn validate_resolved_targets_for_mcp(host: &str, addrs: &[IpAddr]) -> Result<(), String> {
    validate_resolved_targets_with_loopback(host, addrs, true)
}

fn validate_resolved_targets_with_loopback(
    host: &str,
    addrs: &[IpAddr],
    allow_loopback: bool,
) -> Result<(), String> {
    if addrs.is_empty() {
        return Err(format!("无法解析 Base URL 的主机名 `{host}`"));
    }
    for addr in addrs {
        if addr.is_unspecified() || addr.is_multicast() {
            return Err("Base URL 指向不受允许的网络地址".to_owned());
        }
        if is_loopback_ip(*addr) {
            if allow_loopback {
                continue;
            }
            return Err(
                "出于 SSRF 防护，Base URL 不能指向本机回环地址（本地 Ollama 除外）".to_owned(),
            );
        }
        if is_private_or_special_ip(*addr) {
            return Err("出于 SSRF 防护，Base URL 不能指向内网、链路本地或保留地址".to_owned());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ProviderKind;
    use std::net::{Ipv4Addr, Ipv6Addr};

    fn ipv4(a: u8, b: u8, c: u8, d: u8) -> IpAddr {
        IpAddr::V4(Ipv4Addr::new(a, b, c, d))
    }

    #[test]
    fn accepts_normal_https_urls_and_trims_slash() {
        let parsed = validate_base_url_shape(" https://api.example.com/v1/ ").unwrap();
        assert_eq!(parsed.normalized, "https://api.example.com/v1");
        assert_eq!(parsed.host(), "api.example.com");
        assert_eq!(parsed.port(), 443);
    }

    #[test]
    fn rejects_bad_url_shapes() {
        assert!(validate_base_url_shape("").is_err());
        assert!(validate_base_url_shape("ftp://example.com").is_err());
        assert!(validate_base_url_shape("https://user:pass@example.com").is_err());
        assert!(validate_base_url_shape("https://example.com/v1?x=1").is_err());
        assert!(validate_base_url_shape("https://example.com/v1#frag").is_err());
        assert!(validate_base_url_shape("example.com/v1").is_err());
    }

    #[test]
    fn classifies_special_ip_ranges() {
        for addr in [
            ipv4(10, 0, 0, 1),
            ipv4(172, 16, 5, 4),
            ipv4(192, 168, 1, 1),
            ipv4(169, 254, 169, 254),
            ipv4(100, 64, 0, 1),
            ipv4(127, 0, 0, 1),
            ipv4(0, 0, 0, 0),
            ipv4(198, 18, 0, 1),
            ipv4(240, 0, 0, 1),
            IpAddr::V6(Ipv6Addr::LOCALHOST),
            "fc00::1".parse().unwrap(),
            "fe80::1".parse().unwrap(),
            "::ffff:10.0.0.1".parse().unwrap(),
        ] {
            assert!(is_private_or_special_ip(addr), "{addr} should be blocked");
        }
        assert!(!is_private_or_special_ip(ipv4(93, 184, 216, 34)));
        assert!(!is_private_or_special_ip(
            "2606:4700:4700::1111".parse().unwrap()
        ));
    }

    #[test]
    fn loopback_only_allowed_for_ollama() {
        let loopback = [ipv4(127, 0, 0, 1)];
        assert!(validate_resolved_targets(ProviderKind::Ollama, "localhost", &loopback).is_ok());
        assert!(
            validate_resolved_targets(ProviderKind::OpenAiCompatible, "localhost", &loopback)
                .is_err()
        );
        assert!(
            validate_resolved_targets(ProviderKind::OpenAi, "api.example.com", &loopback).is_err()
        );
        let private = [ipv4(192, 168, 1, 20)];
        assert!(validate_resolved_targets(ProviderKind::Ollama, "192.168.1.20", &private).is_err());
        assert!(
            validate_resolved_targets(ProviderKind::OpenAi, "api.example.com", &[ipv4(8, 8, 8, 8)])
                .is_ok()
        );
    }

    #[test]
    fn mcp_allows_loopback_but_blocks_private_ranges() {
        let loopback = [ipv4(127, 0, 0, 1)];
        assert!(validate_resolved_targets_for_mcp("localhost", &loopback).is_ok());
        let private = [ipv4(10, 0, 0, 5)];
        assert!(validate_resolved_targets_for_mcp("mcp.internal", &private).is_err());
        let link_local = [ipv4(169, 254, 169, 254)];
        assert!(validate_resolved_targets_for_mcp("metadata", &link_local).is_err());
    }
}
