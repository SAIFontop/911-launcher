//! Endpoint classification (SYSTEM.md 2.1.3): `direct` / `relay` / `cdn_proxy` / `private`.
//!
//! Only classifies the address it is given (announced by the API or connected to by this client).
//! It never resolves a host name or probes anything to find an address behind a relay or proxy.

use crate::geo::Geo;
use crate::model::{Endpoint, EndpointSource};
use crate::rules::ProxyRules;
use l911_core::events::EndpointKind;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// A parsed endpoint string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Address {
    /// `1.2.3.4:30120`, `[::1]:30120`
    Ip(IpAddr, u16),
    /// `https://host[:port]/…` (an HTTP front announced by the server)
    Url { host: String, port: Option<u16>, https: bool },
    /// `cfx.re/join/<code>`
    CfxJoin(String),
    /// `name.example:30120`
    Host(String, u16),
}

impl Address {
    pub fn parse(s: &str) -> Option<Address> {
        let s = s.trim();
        if let Some(code) = s.strip_prefix("cfx.re/join/").or_else(|| s.strip_prefix("https://cfx.re/join/")) {
            let code = code.trim_end_matches('/');
            return (!code.is_empty() && code.bytes().all(|b| b.is_ascii_alphanumeric())).then(|| Address::CfxJoin(code.to_ascii_lowercase()));
        }
        if let Some((scheme, rest)) = s.split_once("://") {
            let https = scheme.eq_ignore_ascii_case("https");
            if !https && !scheme.eq_ignore_ascii_case("http") {
                return None;
            }
            let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
            let authority = authority.rsplit('@').next().unwrap_or(authority);
            let (host, port) = split_host_port(authority)?;
            if host.is_empty() {
                return None;
            }
            return Some(Address::Url { host: host.to_ascii_lowercase(), port, https });
        }
        let (host, port) = split_host_port(s)?;
        let port = port?;
        if let Ok(ip) = host.parse::<IpAddr>() {
            return Some(Address::Ip(ip, port));
        }
        let valid = !host.is_empty() && host.split('.').all(|l| !l.is_empty() && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
        valid.then(|| Address::Host(host.to_ascii_lowercase(), port))
    }

    /// The IP, when the address is a literal IP (plain or inside a URL).
    pub fn ip(&self) -> Option<IpAddr> {
        match self {
            Address::Ip(ip, _) => Some(*ip),
            Address::Url { host, .. } => host.trim_matches(['[', ']']).parse().ok(),
            _ => None,
        }
    }

    /// `host:port` for a TCP ping, when the address can be reached directly.
    pub fn tcp_target(&self) -> Option<(String, u16)> {
        match self {
            Address::Ip(ip, p) => Some((ip.to_string(), *p)),
            Address::Host(h, p) => Some((h.clone(), *p)),
            Address::Url { host, port, https } => Some((host.trim_matches(['[', ']']).to_string(), port.unwrap_or(if *https { 443 } else { 80 }))),
            Address::CfxJoin(_) => None,
        }
    }

    /// Base URL for `info.json` / `dynamic.json` / `players.json`.
    pub fn http_base(&self) -> Option<String> {
        match self {
            Address::Ip(IpAddr::V4(ip), p) => Some(format!("http://{ip}:{p}/")),
            Address::Ip(IpAddr::V6(ip), p) => Some(format!("http://[{ip}]:{p}/")),
            Address::Host(h, p) => Some(format!("http://{h}:{p}/")),
            Address::Url { host, port, https } => {
                let scheme = if *https { "https" } else { "http" };
                Some(match port {
                    Some(p) => format!("{scheme}://{host}:{p}/"),
                    None => format!("{scheme}://{host}/"),
                })
            }
            Address::CfxJoin(_) => None,
        }
    }

    /// A join target accepted by core (`host:port`, `[ipv6]:port`, `cfx.re/join/<code>`).
    pub fn join_target(&self) -> Option<String> {
        match self {
            Address::Ip(IpAddr::V4(ip), p) => Some(format!("{ip}:{p}")),
            Address::Ip(IpAddr::V6(ip), p) => Some(format!("[{ip}]:{p}")),
            Address::Host(h, p) => Some(format!("{h}:{p}")),
            Address::CfxJoin(code) => Some(format!("cfx.re/join/{code}")),
            Address::Url { .. } => None,
        }
    }
}

fn split_host_port(s: &str) -> Option<(&str, Option<u16>)> {
    if let Some(rest) = s.strip_prefix('[') {
        let (h, after) = rest.split_once(']')?;
        let port = match after.strip_prefix(':') {
            Some(p) => Some(p.parse().ok()?),
            None if after.is_empty() => None,
            None => return None,
        };
        return Some((h, port));
    }
    match s.rsplit_once(':') {
        Some((h, p)) if !h.contains(':') => Some((h, Some(p.parse().ok()?))),
        Some(_) => None, // bare IPv6 without brackets
        None => Some((s, None)),
    }
}

/// LAN / loopback / link-local / CGNAT / unique-local.
pub fn is_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || in_v4(v4, Ipv4Addr::new(100, 64, 0, 0), 10)
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_private(IpAddr::V4(v4));
            }
            v6.is_loopback() || v6.is_unspecified() || (v6.segments()[0] & 0xfe00) == 0xfc00 || (v6.segments()[0] & 0xffc0) == 0xfe80 || v6 == Ipv6Addr::LOCALHOST
        }
    }
}

fn in_v4(ip: Ipv4Addr, net: Ipv4Addr, prefix: u8) -> bool {
    let mask = u32::MAX << (32 - prefix);
    (u32::from(ip) & mask) == (u32::from(net) & mask)
}

/// Classifies `address` and attaches offline geo/ASN for literal IPs.
pub fn classify(address: &str, source: EndpointSource, rules: &ProxyRules, geo: Option<&Geo>) -> Endpoint {
    let mut ep = Endpoint {
        address: address.to_string(),
        kind: EndpointKind::Direct,
        country: None,
        asn: None,
        asn_org: None,
        provider: None,
        source,
    };
    let Some(parsed) = Address::parse(address) else {
        ep.kind = rules.url_default;
        return ep;
    };
    if let Address::CfxJoin(_) = parsed {
        ep.kind = EndpointKind::Relay;
        ep.provider = Some("cfx.re".into());
        return ep;
    }
    if let Some(ip) = parsed.ip() {
        if is_private(ip) {
            ep.kind = EndpointKind::Private;
            return ep;
        }
        let info = geo.map(|g| g.lookup(ip)).unwrap_or_default();
        ep.country = info.country;
        ep.asn = info.asn.map(|a| format!("AS{a}"));
        ep.asn_org = info.asn_org;
        if let Some(name) = info.asn.and_then(|a| rules.asns.get(&a)) {
            ep.kind = EndpointKind::CdnProxy;
            ep.provider = Some(name.clone());
        } else if rules.proxy_cidr(ip) {
            ep.kind = EndpointKind::CdnProxy;
            ep.provider = Some("Cloudflare".into());
        } else {
            ep.kind = EndpointKind::Direct;
        }
        return ep;
    }
    let host = match &parsed {
        Address::Url { host, .. } | Address::Host(host, _) => host.as_str(),
        _ => unreachable!(),
    };
    if let Some(h) = rules.relay_host(host) {
        ep.kind = EndpointKind::Relay;
        ep.provider = Some(h.to_string());
    } else if let Some(h) = rules.proxy_host(host) {
        ep.kind = EndpointKind::CdnProxy;
        ep.provider = Some(h.to_string());
    } else if matches!(parsed, Address::Url { .. }) {
        ep.kind = rules.url_default;
    } else {
        ep.kind = EndpointKind::Direct;
    }
    ep
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::Rules;

    fn kind(a: &str) -> EndpointKind {
        classify(a, EndpointSource::Api, &Rules::builtin().proxies, None).kind
    }

    #[test]
    fn parses_addresses() {
        assert_eq!(Address::parse("203.0.113.10:30120"), Some(Address::Ip("203.0.113.10".parse().unwrap(), 30120)));
        assert_eq!(Address::parse("[2001:db8::1]:30120"), Some(Address::Ip("2001:db8::1".parse().unwrap(), 30120)));
        assert_eq!(
            Address::parse("https://relay-1.users.cfx.re/"),
            Some(Address::Url { host: "relay-1.users.cfx.re".into(), port: None, https: true })
        );
        assert_eq!(Address::parse("cfx.re/join/AbC123"), Some(Address::CfxJoin("abc123".into())));
        assert_eq!(Address::parse("play.example.net:30120"), Some(Address::Host("play.example.net".into(), 30120)));
        assert_eq!(Address::parse("ftp://x"), None);
        assert_eq!(Address::parse("no port"), None);
        assert_eq!(Address::parse("https://203.0.113.7:30120/").unwrap().ip(), Some("203.0.113.7".parse().unwrap()));
        assert_eq!(Address::parse("203.0.113.10:30120").unwrap().http_base().as_deref(), Some("http://203.0.113.10:30120/"));
        assert_eq!(Address::parse("https://node1.shieldcore.io/").unwrap().join_target(), None);
    }

    #[test]
    fn classifies_endpoints() {
        // direct: ordinary public IP
        assert_eq!(kind("203.0.113.10:30120"), EndpointKind::Direct);
        // private
        assert_eq!(kind("192.168.1.20:30120"), EndpointKind::Private);
        assert_eq!(kind("10.0.0.5:30120"), EndpointKind::Private);
        assert_eq!(kind("100.72.1.1:30120"), EndpointKind::Private);
        assert_eq!(kind("127.0.0.1:30120"), EndpointKind::Private);
        assert_eq!(kind("[fd00::1]:30120"), EndpointKind::Private);
        // relay: cfx.re relays and join codes
        assert_eq!(kind("https://relay-ddbb93d6.users.cfx.re/"), EndpointKind::Relay);
        assert_eq!(kind("cfx.re/join/abc123"), EndpointKind::Relay);
        // cdn_proxy: Cloudflare ranges and protection providers
        assert_eq!(kind("104.16.5.5:30120"), EndpointKind::CdnProxy);
        assert_eq!(kind("[2606:4700::1]:30120"), EndpointKind::CdnProxy);
        assert_eq!(kind("https://node2ae1.shieldcore.io/"), EndpointKind::CdnProxy);
        assert_eq!(kind("https://a.cdn-playflare.net/"), EndpointKind::CdnProxy);
        // a URL on the community's own domain: an HTTP front, origin not announced
        assert_eq!(kind("https://srv-f66465.example.net:30120/"), EndpointKind::Relay);
        // a lookalike domain is not the provider
        assert_eq!(kind("https://notshieldcore.io/"), EndpointKind::Relay);
        // IP inside a URL is classified as that IP
        assert_eq!(kind("https://203.0.113.7:30120/"), EndpointKind::Direct);
    }

    #[test]
    fn geo_and_asn_attached_for_ips_only() {
        let dir = tempfile::tempdir().unwrap();
        let geo = Geo::open(dir.path()).unwrap();
        let rules = Rules::builtin().proxies;
        let ep = classify("8.8.8.8:30120", EndpointSource::Log, &rules, Some(&geo));
        assert_eq!(ep.kind, EndpointKind::Direct);
        assert_eq!(ep.country.as_deref(), Some("US"));
        assert_eq!(ep.asn.as_deref(), Some("AS15169"));
        assert_eq!(ep.source, EndpointSource::Log);
        // ASN rule: a Cloudflare address outside the listed CIDRs is still cdn_proxy
        let cf = classify("1.1.1.1:30120", EndpointSource::Api, &rules, Some(&geo));
        assert_eq!(cf.kind, EndpointKind::CdnProxy);
        assert_eq!(cf.provider.as_deref(), Some("Cloudflare"));
        let relay = classify("https://relay-1.users.cfx.re/", EndpointSource::Api, &rules, Some(&geo));
        assert_eq!((relay.country, relay.asn), (None, None));
    }
}
