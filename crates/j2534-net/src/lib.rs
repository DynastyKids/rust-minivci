//! J2534 over TCP/IP, designed for Tailscale (WireGuard encrypted, so the
//! protocol itself stays simple: shared token + source address allow list).
pub mod cidr;
pub mod client;
pub mod proto;
pub mod server;
pub mod tailscale;

pub use client::{Remote, RemoteConfig};
pub use proto::DEFAULT_PORT;

#[cfg(test)]
mod tests {
    use super::*;
    use j2534_api::*;
    use std::net::TcpListener;
    use std::sync::Arc;

    #[test]
    fn remote_loopback_roundtrip() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let stop = server::StopHandle::default();
        let opts = server::ServerOptions {
            name: "test".into(),
            token: "s3cret".into(),
            allow: cidr::Cidr::defaults(),
            factory: Arc::new(|| Ok(Box::new(loopback::Loopback::new()) as Box<dyn PassThru>)),
            idle_timeout: std::time::Duration::from_secs(30),
        };
        let st = stop.clone();
        std::thread::spawn(move || server::serve(l, opts, Arc::new(|_| {}), st));

        let mut bad = Remote::new(RemoteConfig { host: "127.0.0.1".into(), port, token: "nope".into(), ..Default::default() });
        assert!(bad.open(None).is_err());

        let cfg = RemoteConfig { host: "127.0.0.1".into(), port, token: "s3cret".into(), ..Default::default() };
        let mut r = Remote::new(cfg.clone());
        let dev = r.open(None).unwrap();
        // second client is refused while the first holds the device
        let mut r2 = Remote::new(cfg.clone());
        assert_eq!(r2.open(None).unwrap_err().code, ERR_DEVICE_IN_USE);

        let ch = r.connect(dev, CAN, 0, 500_000).unwrap();
        let m = Msg::new(CAN, 0, vec![0, 0, 7, 0xDF, 2, 1, 0]);
        assert_eq!(r.write_msgs(ch, &[m.clone()], 0).unwrap(), 1);
        let rx = r.read_msgs(ch, 8, 100).unwrap();
        assert_eq!(rx[0].data, m.data);
        assert_eq!(r.ioctl(dev, READ_VBATT, IoctlIn::None).unwrap(), IoctlOut::U32(12_600));
        assert_eq!(r.connect(dev, CAN, 0, 500_000).unwrap_err().code, ERR_CHANNEL_IN_USE);
        r.close(dev).unwrap();
        // now free again
        let d2 = r2.open(None).unwrap();
        r2.close(d2).unwrap();
        stop.stop();
    }
}
