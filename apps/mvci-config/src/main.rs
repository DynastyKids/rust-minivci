//! MiniVCI-RS 配置工具 (config UI).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use eframe::egui;
use j2534_api::{IoctlIn, IoctlOut, PassThru, READ_VBATT};
use j2534_net::server::{ServerEvent, StopHandle};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use vci_host::install::{self, View};
use vci_host::{Config, Mode};
use vci_link::LinkSpec;

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() > 1 {
        std::process::exit(cli(&args[1..]));
    }
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([760.0, 600.0]).with_title("MiniVCI-RS 配置"),
        ..Default::default()
    };
    eframe::run_native("MiniVCI-RS", opts, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}

/// Headless helpers: `register [x86|x64]`, `unregister`, `show`, `regfile`.
fn cli(args: &[String]) -> i32 {
    let views = |a: Option<&String>| match a.map(String::as_str) {
        Some("x86") => vec![View::Bits32],
        Some("x64") => vec![View::Bits64],
        _ => vec![View::Bits32, View::Bits64],
    };
    match args[0].as_str() {
        "show" => {
            println!("config: {}", vci_host::config_path().display());
            println!("{}", std::fs::read_to_string(vci_host::config_path()).unwrap_or_else(|_| "(none, defaults)".into()));
            for v in [View::Bits32, View::Bits64] {
                println!("{}: {:?}", v.label(), install::status(v));
            }
            0
        }
        "register" => {
            let mut rc = 0;
            for v in views(args.get(1)) {
                let dll = lib_path(v);
                if !dll.exists() {
                    eprintln!("skip {}: {} not found", v.label(), dll.display());
                    continue;
                }
                match install::register(&dll.to_string_lossy(), &exe_path(), v) {
                    Ok(()) => println!("registered {} -> {}", v.label(), dll.display()),
                    Err(e) => {
                        eprintln!("{e}");
                        rc = 1
                    }
                }
            }
            rc
        }
        "unregister" => {
            for v in views(args.get(1)) {
                println!("{}: {:?}", v.label(), install::unregister(v));
            }
            0
        }
        _ => {
            eprintln!("usage: mvci-config [show | register [x86|x64] | unregister [x86|x64]]  (no args = GUI)");
            2
        }
    }
}

fn exe_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.to_path_buf())).unwrap_or_default()
}
fn exe_path() -> String {
    std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}
fn lib_path(v: View) -> PathBuf {
    exe_dir().join(install::library_file_name(v))
}

fn random_token() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    (0..2)
        .map(|i| {
            let mut h = RandomState::new().build_hasher();
            h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos() + i);
            format!("{:016x}", h.finish())
        })
        .collect()
}

fn load_cjk_font(ctx: &egui::Context) {
    let candidates = [
        r"C:\Windows\Fonts\msyh.ttc",
        r"C:\Windows\Fonts\msyh.ttf",
        r"C:\Windows\Fonts\simhei.ttf",
        r"C:\Windows\Fonts\simsun.ttc",
        "/System/Library/Fonts/PingFang.ttc",
        "/System/Library/Fonts/STHeiti Light.ttc",
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
        "/usr/share/fonts/wenquanyi/wqy-microhei/wqy-microhei.ttc",
    ];
    for p in candidates {
        if let Ok(bytes) = std::fs::read(p) {
            let mut fonts = egui::FontDefinitions::default();
            fonts.font_data.insert("cjk".into(), Arc::new(egui::FontData::from_owned(bytes)));
            for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                fonts.families.entry(fam).or_default().push("cjk".into());
            }
            ctx.set_fonts(fonts);
            return;
        }
    }
}

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Client,
    Server,
    Register,
    Log,
}

type Slot = Arc<Mutex<Option<String>>>;

struct App {
    cfg: Config,
    tab: Tab,
    status: String,
    ports: Vec<vci_link::PortInfo>,
    peers: Vec<j2534_net::tailscale::Peer>,
    peers_err: String,
    test_result: Slot,
    testing: bool,
    allow_text: String,
    server: Option<StopHandle>,
    server_log: Arc<Mutex<Vec<String>>>,
    elm_port: String,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        load_cjk_font(&cc.egui_ctx);
        let cfg = Config::load();
        let allow_text = cfg.server.allow.join("\n");
        let elm_port = match &cfg.elm327.link {
            LinkSpec::Serial { port, .. } => port.clone(),
            _ => String::new(),
        };
        Self {
            cfg,
            tab: Tab::Client,
            status: format!("配置文件: {}", vci_host::config_path().display()),
            ports: vci_link::list_ports(),
            peers: Vec::new(),
            peers_err: String::new(),
            test_result: Default::default(),
            testing: false,
            allow_text,
            server: None,
            server_log: Default::default(),
            elm_port,
        }
    }

    fn save(&mut self) {
        self.cfg.server.allow = self.allow_text.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
        self.cfg.elm327.link = LinkSpec::Serial { port: self.elm_port.clone(), baud: 115_200 };
        self.status = match self.cfg.save() {
            Ok(p) => format!("已保存到 {}，诊断软件下次 PassThruOpen 时生效", p.display()),
            Err(e) => format!("保存失败: {e}"),
        };
    }

    /// Open the configured backend and query version + battery voltage.
    fn run_device_test(&mut self, ctx: &egui::Context) {
        self.save();
        self.testing = true;
        let cfg = self.cfg.clone();
        let slot = self.test_result.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let t = std::time::Instant::now();
            let r = (|| -> j2534_api::Result<String> {
                if cfg.mode == Mode::Remote {
                    let p = j2534_net::Remote::probe(&j2534_net::RemoteConfig {
                        host: cfg.remote.host.clone(),
                        port: cfg.remote.port,
                        token: cfg.remote.token.clone(),
                        ..Default::default()
                    })?;
                    log::info!("probe ok: {} rtt {:?}", p.server, p.rtt);
                }
                let mut d = vci_host::make_backend(&cfg, cfg.mode)?;
                let id = d.open(None)?;
                let v = d.read_version(id);
                let vb = d.ioctl(id, READ_VBATT, IoctlIn::None);
                let _ = d.close(id);
                let v = v?;
                let vb = match vb {
                    Ok(IoctlOut::U32(mv)) => format!("{:.2} V", mv as f64 / 1000.0),
                    Ok(o) => format!("{o:?}"),
                    Err(e) => format!("读取失败 ({e})"),
                };
                Ok(format!("成功 ({} ms)\n固件: {}\n驱动: {}\nAPI: {}\n电瓶电压: {vb}", t.elapsed().as_millis(), v.firmware, v.dll, v.api))
            })();
            *slot.lock().unwrap() = Some(match r {
                Ok(s) => s,
                Err(e) => format!("失败: {e}"),
            });
            ctx.request_repaint();
        });
    }

    fn client_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading("本机 J2534 驱动使用哪个设备");
        ui.label("诊断软件 (Techstream / FORScan / ODIS…) 只看到一个本地 J2534 设备 \"MiniVCI-RS J2534\"，实际通信走下面选择的方式。");
        ui.add_space(6.0);
        egui::ComboBox::from_label("连接方式")
            .selected_text(self.cfg.mode.label())
            .show_ui(ui, |ui| {
                for m in Mode::ALL {
                    ui.selectable_value(&mut self.cfg.mode, m, m.label());
                }
            });
        ui.add_space(6.0);
        match self.cfg.mode {
            Mode::Usb => self.usb_ui(ui),
            Mode::Remote => self.remote_ui(ui),
            Mode::Dll => self.dll_ui(ui),
            Mode::Elm327 => {
                ui.label("为 vLinker MC+ 等 ELM327/STN 蓝牙设备预留。经典蓝牙 (SPP) 配对后在系统中显示为串口：");
                ui.horizontal(|ui| {
                    ui.label("串口");
                    ui.text_edit_singleline(&mut self.elm_port);
                });
                ui.colored_label(egui::Color32::from_rgb(200, 140, 0), "该后端尚未实现，选择后打开设备会返回 ERR_NOT_SUPPORTED。");
            }
            Mode::Loopback => {
                ui.label("回环设备：发送的报文原样回读，用于验证诊断软件能否加载本驱动。");
            }
            Mode::MvciSim => {
                ui.label("MiniVCI 协议模拟器：走完整的加密/分帧代码路径，不需要硬件。");
            }
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if ui.button("保存").clicked() {
                self.save();
            }
            if ui.add_enabled(!self.testing, egui::Button::new("测试设备")).clicked() {
                self.run_device_test(ui.ctx());
            }
            if self.testing {
                ui.spinner();
            }
        });
        if let Some(r) = self.test_result.lock().unwrap().take() {
            self.testing = false;
            self.status = r;
        }
    }

    fn usb_ui(&mut self, ui: &mut egui::Ui) {
        let LinkSpec::Serial { port, .. } = &mut self.cfg.usb.link else {
            self.cfg.usb.link = LinkSpec::serial_auto(115_200);
            return;
        };
        ui.horizontal(|ui| {
            egui::ComboBox::from_label("串口")
                .selected_text(if port == "auto" { "自动识别 (FTDI \"M-VCI\")".to_string() } else { port.clone() })
                .width(320.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(port, "auto".to_string(), "自动识别 (FTDI \"M-VCI\")");
                    for p in &self.ports {
                        ui.selectable_value(port, p.name.clone(), p.label());
                    }
                });
            if ui.button("刷新").clicked() {
                self.ports = vci_link::list_ports();
            }
        });
        ui.label("Windows 需安装 FTDI VCP 驱动 (设备管理器中显示为 COM 口)；macOS / Linux 内核自带。");
    }

    fn remote_ui(&mut self, ui: &mut egui::Ui) {
        egui::Grid::new("remote").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            ui.label("服务器地址");
            ui.add(egui::TextEdit::singleline(&mut self.cfg.remote.host).hint_text("100.x.y.z 或 MagicDNS 名称").desired_width(260.0));
            ui.end_row();
            ui.label("端口");
            ui.add(egui::DragValue::new(&mut self.cfg.remote.port).range(1..=65535));
            ui.end_row();
            ui.label("访问令牌");
            ui.add(egui::TextEdit::singleline(&mut self.cfg.remote.token).password(true).desired_width(260.0));
            ui.end_row();
            ui.label("连接超时 (ms)");
            ui.add(egui::DragValue::new(&mut self.cfg.remote.connect_timeout_ms).range(500..=60_000));
            ui.end_row();
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button("列出 Tailscale 设备").clicked() {
                match j2534_net::tailscale::peers() {
                    Ok(p) => {
                        self.peers = p;
                        self.peers_err.clear();
                    }
                    Err(e) => self.peers_err = e,
                }
            }
            if !self.peers_err.is_empty() {
                ui.colored_label(egui::Color32::RED, &self.peers_err);
            }
        });
        if !self.peers.is_empty() {
            egui::ScrollArea::vertical().max_height(140.0).show(ui, |ui| {
                for p in self.peers.clone() {
                    ui.horizontal(|ui| {
                        let ip = p.ips.first().cloned().unwrap_or_default();
                        if ui.add_enabled(!ip.is_empty(), egui::Button::new("使用")).clicked() {
                            self.cfg.remote.host = ip.clone();
                        }
                        ui.label(format!("{} {}  {}  {}", if p.online { "[在线]" } else { "[离线]" }, p.host_name, p.os, p.ips.join(", ")));
                    });
                }
            });
        }
    }

    fn dll_ui(&mut self, ui: &mut egui::Ui) {
        ui.label("把调用转发给另一家的 J2534 DLL（同时记录日志 = J2534 抓包；或在服务端共享任意 J2534 设备）。");
        ui.horizontal(|ui| {
            ui.label("DLL 路径");
            ui.add(egui::TextEdit::singleline(&mut self.cfg.dll.library).desired_width(420.0));
        });
        let mut devs = install::list_devices(View::Bits32);
        devs.extend(install::list_devices(View::Bits64));
        devs.retain(|(n, _)| !n.contains("MiniVCI-RS"));
        if !devs.is_empty() {
            ui.label("已安装的 J2534 设备：");
            for (name, lib) in devs {
                if ui.link(format!("{name}  —  {lib}")).clicked() {
                    self.cfg.dll.library = lib;
                }
            }
        }
        ui.colored_label(egui::Color32::GRAY, "注意：32 位程序只能加载 32 位 DLL，64 位同理。");
    }

    fn server_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading("把本机设备共享到网络 (Tailscale)");
        ui.label("在插着 MiniVCI 的电脑上运行；远程电脑选择“远程 TCP/IP”并填写本机的 Tailscale 地址。也可用命令行 mvci-server。");
        ui.add_space(6.0);
        let running = self.server.is_some();
        ui.add_enabled_ui(!running, |ui| {
            egui::Grid::new("srv").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label("共享的设备");
                egui::ComboBox::from_id_salt("srvdev").selected_text(self.cfg.server.device.label()).show_ui(ui, |ui| {
                    for m in [Mode::Usb, Mode::Dll, Mode::Loopback, Mode::MvciSim] {
                        ui.selectable_value(&mut self.cfg.server.device, m, m.label());
                    }
                });
                ui.end_row();
                ui.label("监听地址");
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.cfg.server.bind).desired_width(160.0));
                    let ts = j2534_net::tailscale::local_addrs();
                    ui.label(if ts.is_empty() {
                        "（未检测到 Tailscale 地址）".to_string()
                    } else {
                        format!("本机 Tailscale: {}", ts.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(", "))
                    });
                });
                ui.end_row();
                ui.label("端口");
                ui.add(egui::DragValue::new(&mut self.cfg.server.port).range(1..=65535));
                ui.end_row();
                ui.label("访问令牌");
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.cfg.server.token).desired_width(260.0));
                    if ui.button("随机生成").clicked() {
                        self.cfg.server.token = random_token();
                    }
                });
                ui.end_row();
                ui.label("允许的网段");
                ui.add(egui::TextEdit::multiline(&mut self.allow_text).desired_rows(3).desired_width(260.0));
                ui.end_row();
            });
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if !running && ui.button("启动服务").clicked() {
                self.save();
                let log = self.server_log.clone();
                let ctx = ui.ctx().clone();
                let sink = Arc::new(move |e: ServerEvent| {
                    let line = match e {
                        ServerEvent::Listening(a) => format!("监听 {a}"),
                        ServerEvent::Rejected(a, w) => format!("拒绝 {a}: {w}"),
                        ServerEvent::ClientConnected(a, c) => format!("客户端 {a} 已连接 ({c})"),
                        ServerEvent::DeviceOpened(a) => format!("客户端 {a} 打开了设备"),
                        ServerEvent::ClientGone(a) => format!("客户端 {a} 断开"),
                        ServerEvent::Error(s) => format!("错误: {s}"),
                    };
                    log.lock().unwrap().push(line);
                    ctx.request_repaint();
                });
                match vci_host::server::spawn(&self.cfg, sink) {
                    Ok((h, addr)) => {
                        self.server = Some(h);
                        self.status = format!("服务已启动: {addr}");
                    }
                    Err(e) => self.status = format!("启动失败: {e}"),
                }
            }
            if running && ui.button("停止服务").clicked() {
                if let Some(h) = self.server.take() {
                    h.stop();
                }
                self.server_log.lock().unwrap().push("服务已停止".into());
            }
        });
        ui.separator();
        egui::ScrollArea::vertical().stick_to_bottom(true).show(ui, |ui| {
            for l in self.server_log.lock().unwrap().iter() {
                ui.monospace(l);
            }
        });
    }

    fn register_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading("注册为本地 J2534 设备");
        ui.label("注册后 Techstream / FORScan 等软件会在设备列表中看到 \"MiniVCI-RS J2534\"。Techstream 是 32 位程序，必须注册 32 位 DLL。");
        ui.add_space(6.0);
        let views: &[View] = if cfg!(windows) { &[View::Bits32, View::Bits64] } else { &[View::Bits64] };
        for &v in views {
            let lib = lib_path(v);
            ui.group(|ui| {
                ui.label(format!("{} 驱动: {}", v.label(), lib.display()));
                let st = install::status(v);
                ui.label(match &st {
                    Some(p) => format!("状态: 已注册 → {p}"),
                    None => "状态: 未注册".into(),
                });
                ui.horizontal(|ui| {
                    if ui.add_enabled(lib.exists(), egui::Button::new("注册")).clicked() {
                        self.status = match install::register(&lib.to_string_lossy(), &exe_path(), v) {
                            Ok(()) => format!("{} 已注册", v.label()),
                            Err(e) => e,
                        };
                    }
                    if ui.add_enabled(st.is_some(), egui::Button::new("注销")).clicked() {
                        self.status = match install::unregister(v) {
                            Ok(()) => format!("{} 已注销", v.label()),
                            Err(e) => e,
                        };
                    }
                    if cfg!(windows) && ui.button("导出 .reg").clicked() {
                        let p = exe_dir().join(format!("minivci-rs-{}.reg", if v == View::Bits32 { "x86" } else { "x64" }));
                        let body = install::reg_file(&lib.to_string_lossy(), &exe_path(), v);
                        // .reg files are UTF-16LE with BOM
                        let mut bytes = vec![0xFF, 0xFE];
                        for u in body.encode_utf16() {
                            bytes.extend_from_slice(&u.to_le_bytes());
                        }
                        self.status = match std::fs::write(&p, bytes) {
                            Ok(()) => format!("已导出 {}", p.display()),
                            Err(e) => e.to_string(),
                        };
                    }
                });
                if !lib.exists() {
                    ui.colored_label(egui::Color32::from_rgb(200, 140, 0), "未在本程序目录找到该 DLL。");
                }
            });
        }
    }

    fn log_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading("J2534 调用日志 (抓包调试)");
        ui.checkbox(&mut self.cfg.log.enabled, "记录所有 PassThru 调用和报文");
        egui::ComboBox::from_label("级别").selected_text(self.cfg.log.level.clone()).show_ui(ui, |ui| {
            for (l, d) in [("warn", "仅错误"), ("info", "调用 + 报文"), ("debug", "含空读"), ("trace", "含 MiniVCI 原始数据包")] {
                ui.selectable_value(&mut self.cfg.log.level, l.to_string(), format!("{l} — {d}"));
            }
        });
        ui.horizontal(|ui| {
            ui.label("日志文件");
            let hint = self.cfg.log_file().display().to_string();
            ui.add(egui::TextEdit::singleline(&mut self.cfg.log.file).hint_text(hint).desired_width(420.0));
        });
        ui.horizontal(|ui| {
            if ui.button("保存").clicked() {
                self.save();
            }
            if ui.button("打开日志").clicked() {
                let f = self.cfg.log_file();
                let r = if cfg!(windows) {
                    std::process::Command::new("notepad").arg(&f).spawn()
                } else if cfg!(target_os = "macos") {
                    std::process::Command::new("open").arg(&f).spawn()
                } else {
                    std::process::Command::new("xdg-open").arg(&f).spawn()
                };
                if let Err(e) = r {
                    self.status = format!("{}: {e}", f.display());
                }
            }
        });
        ui.add_space(12.0);
        ui.separator();
        ui.label(format!("MiniVCI-RS {}  ·  配置文件 {}", env!("CARGO_PKG_VERSION"), vci_host::config_path().display()));
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::Panel::top("tabs").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.tab, Tab::Client, "客户端");
                ui.selectable_value(&mut self.tab, Tab::Server, "服务端");
                ui.selectable_value(&mut self.tab, Tab::Register, "驱动注册");
                ui.selectable_value(&mut self.tab, Tab::Log, "日志");
            });
        });
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.label(&self.status);
        });
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| match self.tab {
                Tab::Client => self.client_tab(ui),
                Tab::Server => self.server_tab(ui),
                Tab::Register => self.register_tab(ui),
                Tab::Log => self.log_tab(ui),
            });
        });
    }
}
