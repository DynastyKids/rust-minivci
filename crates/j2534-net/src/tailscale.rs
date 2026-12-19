//! Tailscale helpers: find this machine's tailnet addresses and list peers.
use crate::cidr::{Cidr, TAILSCALE_V4, TAILSCALE_V6};
use serde::Serialize;
use std::net::IpAddr;
use std::process::Command;

/// Local addresses inside the Tailscale ranges (IPv4 first).
pub fn local_addrs() -> Vec<IpAddr> {
    let v4: Cidr = TAILSCALE_V4.parse().unwrap();
    let v6: Cidr = TAILSCALE_V6.parse().unwrap();
    let mut v: Vec<IpAddr> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .map(|i| i.ip())
        .filter(|ip| v4.contains(*ip) || v6.contains(*ip))
        .collect();
    v.sort_by_key(|ip| ip.is_ipv6());
    v.dedup();
    v
}

#[derive(Debug, Clone, Serialize)]
pub struct Peer {
    pub host_name: String,
    pub dns_name: String,
    pub os: String,
    pub ips: Vec<String>,
    pub online: bool,
}

fn cli_candidates() -> Vec<String> {
    let mut v = vec!["tailscale".to_string()];
    if cfg!(windows) {
        v.push(r"C:\Program Files\Tailscale\tailscale.exe".into());
    }
    if cfg!(target_os = "macos") {
        v.push("/Applications/Tailscale.app/Contents/MacOS/Tailscale".into());
        v.push("/usr/local/bin/tailscale".into());
        v.push("/opt/homebrew/bin/tailscale".into());
    }
    v
}

/// Peers from `tailscale status --json`.
pub fn peers() -> Result<Vec<Peer>, String> {
    let mut last = String::from("tailscale CLI not found");
    for exe in cli_candidates() {
        let mut cmd = Command::new(&exe);
        cmd.args(["status", "--json"]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        match cmd.output() {
            Ok(o) if o.status.success() => return parse_status(&o.stdout),
            Ok(o) => last = String::from_utf8_lossy(&o.stderr).trim().to_string(),
            Err(e) => last = format!("{exe}: {e}"),
        }
    }
    Err(last)
}

fn parse_status(json: &[u8]) -> Result<Vec<Peer>, String> {
    let v: serde_json::Value = serde_json::from_slice(json).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    if let Some(map) = v.get("Peer").and_then(|p| p.as_object()) {
        for p in map.values() {
            let s = |k: &str| p.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
            out.push(Peer {
                host_name: s("HostName"),
                dns_name: s("DNSName").trim_end_matches('.').to_string(),
                os: s("OS"),
                ips: p
                    .get("TailscaleIPs")
                    .and_then(|a| a.as_array())
                    .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
                    .unwrap_or_default(),
                online: p.get("Online").and_then(|x| x.as_bool()).unwrap_or(false),
            });
        }
    }
    out.sort_by(|a, b| b.online.cmp(&a.online).then(a.host_name.cmp(&b.host_name)));
    Ok(out)
}

#[cfg(test)]
mod t {
    #[test]
    fn parse() {
        let j = br#"{"Peer":{"nodekey:1":{"HostName":"pi-car","DNSName":"pi-car.tail1.ts.net.","OS":"linux","TailscaleIPs":["100.90.1.2","fd7a:115c:a1e0::1"],"Online":true}}}"#;
        let p = super::parse_status(j).unwrap();
        assert_eq!(p[0].host_name, "pi-car");
        assert_eq!(p[0].ips[0], "100.90.1.2");
        assert_eq!(p[0].dns_name, "pi-car.tail1.ts.net");
    }
}
