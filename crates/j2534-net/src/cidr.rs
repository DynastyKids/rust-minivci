//! Minimal CIDR matcher for the server allow list.
use std::fmt;
use std::net::IpAddr;
use std::str::FromStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cidr {
    pub addr: IpAddr,
    pub prefix: u8,
}

/// Tailscale IPv4 range (CGNAT 100.64.0.0/10).
pub const TAILSCALE_V4: &str = "100.64.0.0/10";
/// Tailscale IPv6 ULA range.
pub const TAILSCALE_V6: &str = "fd7a:115c:a1e0::/48";

impl Cidr {
    pub fn contains(&self, ip: IpAddr) -> bool {
        let ip = match ip {
            IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(ip),
            v4 => v4,
        };
        match (self.addr, ip) {
            (IpAddr::V4(n), IpAddr::V4(a)) => {
                let m = if self.prefix == 0 { 0 } else { u32::MAX << (32 - self.prefix.min(32)) };
                (u32::from(n) & m) == (u32::from(a) & m)
            }
            (IpAddr::V6(n), IpAddr::V6(a)) => {
                let m = if self.prefix == 0 { 0 } else { u128::MAX << (128 - self.prefix.min(128) as u32) };
                (u128::from(n) & m) == (u128::from(a) & m)
            }
            _ => false,
        }
    }

    /// Tailscale ranges plus loopback: the safe default.
    pub fn defaults() -> Vec<Cidr> {
        [TAILSCALE_V4, TAILSCALE_V6, "127.0.0.0/8", "::1/128"]
            .iter()
            .map(|s| s.parse().unwrap())
            .collect()
    }
}

impl FromStr for Cidr {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let (a, p) = s.split_once('/').unwrap_or((s, ""));
        let addr: IpAddr = a.trim().parse().map_err(|e| format!("{s}: {e}"))?;
        let max = if addr.is_ipv4() { 32 } else { 128 };
        let prefix = if p.is_empty() { max } else { p.trim().parse().map_err(|e| format!("{s}: {e}"))? };
        if prefix > max {
            return Err(format!("{s}: prefix too long"));
        }
        Ok(Cidr { addr, prefix })
    }
}

impl fmt::Display for Cidr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.addr, self.prefix)
    }
}

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn matches() {
        let ts: Cidr = TAILSCALE_V4.parse().unwrap();
        assert!(ts.contains("100.101.2.3".parse().unwrap()));
        assert!(!ts.contains("100.128.0.1".parse().unwrap()));
        assert!(!ts.contains("192.168.1.2".parse().unwrap()));
        let v6: Cidr = TAILSCALE_V6.parse().unwrap();
        assert!(v6.contains("fd7a:115c:a1e0:ab12::1".parse().unwrap()));
        assert!(ts.contains("::ffff:100.64.0.9".parse().unwrap()));
    }
}
