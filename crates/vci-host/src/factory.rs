//! Build a `PassThru` backend from the configuration.
use crate::config::{Config, Mode};
use j2534_api::trace::Traced;
use j2534_api::*;
use std::time::Duration;

pub fn make_backend(cfg: &Config, mode: Mode) -> Result<Box<dyn PassThru>> {
    let b: Box<dyn PassThru> = match mode {
        Mode::Usb => Box::new(mvci_driver::Mvci::new(cfg.usb.link.clone())),
        Mode::MvciSim => Box::new(mvci_driver::Mvci::with_link(mvci_driver::sim::spawn())),
        Mode::Remote => {
            if cfg.remote.host.trim().is_empty() {
                return Err(Error::not_connected("remote host not configured (run the MiniVCI-RS config tool)"));
            }
            Box::new(j2534_net::Remote::new(j2534_net::RemoteConfig {
                host: cfg.remote.host.trim().to_string(),
                port: cfg.remote.port,
                token: cfg.remote.token.clone(),
                connect_timeout: Duration::from_millis(cfg.remote.connect_timeout_ms.max(500)),
                ..Default::default()
            }))
        }
        Mode::Dll => {
            if cfg.dll.library.trim().is_empty() {
                return Err(Error::not_connected("no target DLL configured"));
            }
            Box::new(j2534_api::dll::DllBackend::load(cfg.dll.library.trim())?)
        }
        Mode::Loopback => Box::new(j2534_api::loopback::Loopback::new()),
        Mode::Elm327 => {
            return Err(Error::with(
                ERR_NOT_SUPPORTED,
                "ELM327/vLinker backend is reserved for a later release",
            ))
        }
    };
    Ok(Box::new(Traced::new(b)))
}
