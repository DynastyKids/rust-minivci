//! mvci-server: run on the machine the MINI-VCI is plugged into (a
//! Raspberry Pi in the car, a shop laptop…) and reach it from anywhere on
//! your tailnet with the MiniVCI-RS J2534 library in "remote" mode.
use clap::Parser;
use j2534_net::server::ServerEvent;
use std::sync::Arc;
use vci_host::{Config, Mode};

#[derive(Parser, Debug)]
#[command(version, about = "Share a local MINI-VCI / J2534 device over TCP (Tailscale)")]
struct Args {
    /// Config file (default: the shared MiniVCI-RS config)
    #[arg(long)]
    config: Option<std::path::PathBuf>,
    /// Listen address: "tailscale" (default), an IP, or 0.0.0.0
    #[arg(long)]
    bind: Option<String>,
    /// TCP port (default 30534)
    #[arg(long)]
    port: Option<u16>,
    /// Shared access token clients must present
    #[arg(long)]
    token: Option<String>,
    /// Device to share: usb | dll | loopback | mvci-sim
    #[arg(long)]
    device: Option<String>,
    /// Serial port of the MINI-VCI (default: auto-detect FTDI "M-VCI")
    #[arg(long)]
    serial: Option<String>,
    /// Vendor J2534 library to share when --device dll
    #[arg(long)]
    library: Option<String>,
    /// Allowed client network (repeatable). Default: Tailscale + loopback
    #[arg(long)]
    allow: Vec<String>,
    /// Accept clients from any address
    #[arg(long)]
    allow_any: bool,
    /// Log level: error|warn|info|debug|trace
    #[arg(long, default_value = "info")]
    log_level: String,
    /// List serial ports and exit
    #[arg(long)]
    list_ports: bool,
    /// List Tailscale addresses and peers and exit
    #[arg(long)]
    tailscale: bool,
}

fn main() {
    let a = Args::parse();
    vci_host::logger::init(None, vci_host::logger::parse_level(&a.log_level), true);

    if a.list_ports {
        for p in vci_link::list_ports() {
            println!("{}", p.label());
        }
        return;
    }
    if a.tailscale {
        println!("local tailnet addresses: {:?}", j2534_net::tailscale::local_addrs());
        match j2534_net::tailscale::peers() {
            Ok(ps) => {
                for p in ps {
                    println!("{:<24} {:<8} {:<6} {}", p.host_name, p.os, if p.online { "online" } else { "-" }, p.ips.join(", "));
                }
            }
            Err(e) => println!("tailscale status failed: {e}"),
        }
        return;
    }

    let mut cfg = match &a.config {
        Some(p) => Config::load_from(p).unwrap_or_else(|e| {
            eprintln!("{e}");
            std::process::exit(2)
        }),
        None => Config::load(),
    };
    if let Some(b) = a.bind {
        cfg.server.bind = b;
    }
    if let Some(p) = a.port {
        cfg.server.port = p;
    }
    if let Some(t) = a.token {
        cfg.server.token = t;
    }
    if let Some(d) = a.device {
        cfg.server.device = match d.as_str() {
            "usb" => Mode::Usb,
            "dll" => Mode::Dll,
            "loopback" => Mode::Loopback,
            "mvci-sim" => Mode::MvciSim,
            o => {
                eprintln!("unknown device '{o}'");
                std::process::exit(2)
            }
        };
    }
    if let Some(s) = a.serial {
        cfg.usb.link = vci_link::LinkSpec::Serial { port: s, baud: 115_200 };
    }
    if let Some(l) = a.library {
        cfg.dll.library = l;
    }
    if a.allow_any {
        cfg.server.allow.clear();
    } else if !a.allow.is_empty() {
        cfg.server.allow = a.allow;
    }
    if cfg.server.token.is_empty() {
        log::warn!("no access token set: anyone on the allowed networks can use the device (--token recommended)");
    }

    let events = Arc::new(|e: ServerEvent| match e {
        ServerEvent::Listening(a) => log::info!("listening on {a}"),
        ServerEvent::Rejected(a, why) => log::warn!("rejected {a}: {why}"),
        ServerEvent::ClientConnected(a, c) => log::info!("client {a} connected ({c})"),
        ServerEvent::DeviceOpened(a) => log::info!("client {a} opened the device"),
        ServerEvent::ClientGone(a) => log::info!("client {a} disconnected"),
        ServerEvent::Error(s) => log::error!("{s}"),
    });
    let opts = match vci_host::server::options(&cfg) {
        Ok(o) => o,
        Err(e) => {
            log::error!("{e}");
            std::process::exit(2)
        }
    };
    let l = match vci_host::server::bind(&cfg) {
        Ok(l) => l,
        Err(e) => {
            log::error!("{e}");
            std::process::exit(1)
        }
    };
    log::info!(
        "sharing {:?} device; allow = {:?}",
        cfg.server.device,
        if cfg.server.allow.is_empty() { vec!["*".to_string()] } else { cfg.server.allow.clone() }
    );
    let _ = j2534_net::server::serve(l, opts, events, Default::default());
}
