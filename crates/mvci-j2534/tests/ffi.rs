//! Loads the built cdylib through its C ABI (using the passthrough backend)
//! and runs real J2534 sessions against the loopback, MINI-VCI simulator and
//! remote (TCP) backends.
use j2534_api::dll::DllBackend;
use j2534_api::*;
use std::path::PathBuf;
use std::sync::Arc;

fn lib_path() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    let dir = exe.parent().unwrap().parent().unwrap(); // target/<profile>
    let name = if cfg!(windows) {
        "mvci_j2534.dll"
    } else if cfg!(target_os = "macos") {
        "libmvci_j2534.dylib"
    } else {
        "libmvci_j2534.so"
    };
    dir.join(name)
}

fn write_cfg(dir: &std::path::Path, body: &str) {
    let p = dir.join("cfg.toml");
    std::fs::write(&p, body).unwrap();
    std::env::set_var("MVCI_J2534_CONFIG", &p);
}

fn session(d: &mut DllBackend, proto: u32) {
    let dev = d.open(None).unwrap();
    let v = d.read_version(dev).unwrap();
    assert_eq!(v.api, "04.04");
    let ch = d.connect(dev, proto, 0, 500_000).unwrap();
    // empty read with timeout 0 -> BUFFER_EMPTY mapped to empty vec
    assert!(d.read_msgs(ch, 4, 0).unwrap().is_empty());
    let mask = Msg::new(proto, 0, vec![0xFF; 4]);
    let pat = Msg::new(proto, 0, vec![0, 0, 7, 0xE8]);
    let fc = Msg::new(proto, 0, vec![0, 0, 7, 0xE0]);
    let f = d.start_msg_filter(ch, FLOW_CONTROL_FILTER, Some(&mask), Some(&pat), Some(&fc)).unwrap();
    let m = Msg::new(proto, 0, vec![0, 0, 7, 0xE0, 0x3E, 0x00]);
    assert_eq!(d.write_msgs(ch, &[m.clone()], 100).unwrap(), 1);
    let rx = d.read_msgs(ch, 1, 200).unwrap();
    assert_eq!(rx.len(), 1);
    assert_eq!(rx[0].data, m.data);
    match d.ioctl(dev, READ_VBATT, IoctlIn::None).unwrap() {
        IoctlOut::U32(mv) => assert!(mv > 10_000),
        o => panic!("{o:?}"),
    }
    d.ioctl(ch, SET_CONFIG, IoctlIn::Config(vec![(LOOPBACK, 1)])).unwrap();
    assert!(matches!(d.ioctl(ch, GET_CONFIG, IoctlIn::Config(vec![(LOOPBACK, 0)])).unwrap(), IoctlOut::Config(_)));
    d.stop_msg_filter(ch, f).unwrap();
    let bad = d.disconnect(0xDEAD).unwrap_err();
    assert_eq!(bad.code, ERR_INVALID_CHANNEL_ID);
    assert!(bad.detail.unwrap().contains("Invalid channel ID"));
    d.disconnect(ch).unwrap();
    d.close(dev).unwrap();
}

#[test]
fn c_abi_sessions() {
    let tmp = std::env::temp_dir().join(format!("mvci-ffi-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let mut d = DllBackend::load(lib_path().to_str().unwrap()).expect("cdylib built");

    write_cfg(&tmp, "mode = \"loopback\"\n");
    session(&mut d, CAN);

    write_cfg(&tmp, &format!("mode = \"mvci-sim\"\n[log]\nenabled = true\nlevel = \"trace\"\nfile = \"{}\"\n", tmp.join("log.txt").display().to_string().replace('\\', "/")));
    session(&mut d, ISO15765);
    let log = std::fs::read_to_string(tmp.join("log.txt")).unwrap();
    assert!(log.contains("PassThruConnect"), "{log}");
    assert!(log.contains("MVCI TX"), "{log}");

    // Remote: server sharing the MINI-VCI simulator over TCP
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let opts = j2534_net::server::ServerOptions {
        name: "test".into(),
        token: "tok".into(),
        allow: j2534_net::cidr::Cidr::defaults(),
        factory: Arc::new(|| vci_host::make_backend(&vci_host::Config::default(), vci_host::Mode::MvciSim)),
        idle_timeout: std::time::Duration::from_secs(30),
    };
    let stop = j2534_net::server::StopHandle::default();
    let st = stop.clone();
    std::thread::spawn(move || j2534_net::server::serve(l, opts, Arc::new(|_| {}), st));
    write_cfg(&tmp, &format!("mode = \"remote\"\n[remote]\nhost = \"127.0.0.1\"\nport = {port}\ntoken = \"tok\"\n"));
    session(&mut d, ISO15765);

    write_cfg(&tmp, "mode = \"elm327\"\n");
    assert_eq!(d.open(None).unwrap_err().code, ERR_NOT_SUPPORTED);
    stop.stop();
}
