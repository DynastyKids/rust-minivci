//! Host-side glue shared by the DLL, the server and the config UI.
pub mod config;
pub mod factory;
pub mod install;
pub mod logger;
pub mod server;

pub use config::{config_path, Config, Mode};
pub use factory::make_backend;

/// Initialise logging from the config (no-op when disabled).
pub fn init_logging(cfg: &Config, also_stderr: bool) {
    if cfg.log.enabled {
        logger::init(Some(&cfg.log_file()), logger::parse_level(&cfg.log.level), also_stderr);
    } else if also_stderr {
        logger::init(None, log::LevelFilter::Info, true);
    }
}
