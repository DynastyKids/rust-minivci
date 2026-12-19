//! Start the TCP server from the config (used by `mvci-server` and the GUI).
use crate::config::{Config, Mode};
use j2534_net::cidr::Cidr;
use j2534_net::server::{serve, EventSink, ServerOptions, StopHandle};
use std::net::{IpAddr, SocketAddr, TcpListener};
use std::sync::Arc;
use std::time::Duration;

/// Resolve `server.bind`: "tailscale" → this machine's Tailscale IPv4.
pub fn resolve_bind(bind: &str) -> Result<IpAddr, String> {
    let b = bind.trim();
    if b.is_empty() || b.eq_ignore_ascii_case("tailscale") {
        return j2534_net::tailscale::local_addrs()
            .into_iter()
            .next()
            .ok_or_else(|| "没有找到 Tailscale 地址（Tailscale 未运行？）。可改为 0.0.0.0 监听所有网卡".to_string());
    }
    b.parse().map_err(|e| format!("bind 地址无效 '{b}': {e}"))
}

pub fn bind(cfg: &Config) -> Result<TcpListener, String> {
    let ip = resolve_bind(&cfg.server.bind)?;
    let addr = SocketAddr::new(ip, cfg.server.port);
    TcpListener::bind(addr).map_err(|e| format!("监听 {addr} 失败: {e}"))
}

pub fn options(cfg: &Config) -> Result<ServerOptions, String> {
    let allow = cfg
        .server
        .allow
        .iter()
        .filter(|s| !s.trim().is_empty() && s.trim() != "*")
        .map(|s| s.parse::<Cidr>())
        .collect::<Result<Vec<_>, _>>()?;
    let device = match cfg.server.device {
        Mode::Remote | Mode::Elm327 => return Err("服务端只能共享本地设备 (usb / dll / loopback / mvci-sim)".into()),
        m => m,
    };
    let c = cfg.clone();
    Ok(ServerOptions {
        name: format!(
            "mvci-server {} on {}",
            env!("CARGO_PKG_VERSION"),
            std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_default()
        ),
        token: cfg.server.token.clone(),
        allow,
        factory: Arc::new(move || crate::make_backend(&c, device)),
        idle_timeout: Duration::from_secs(3600),
    })
}

/// Bind and serve on a background thread.
pub fn spawn(cfg: &Config, events: EventSink) -> Result<(StopHandle, SocketAddr), String> {
    let opts = options(cfg)?;
    let l = bind(cfg)?;
    let addr = l.local_addr().map_err(|e| e.to_string())?;
    let stop = StopHandle::default();
    let st = stop.clone();
    std::thread::Builder::new()
        .name("mvci-server".into())
        .spawn(move || {
            let _ = serve(l, opts, events, st);
        })
        .map_err(|e| e.to_string())?;
    Ok((stop, addr))
}
