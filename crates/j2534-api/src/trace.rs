//! J2534 call tracer (the Rust counterpart of j2534-logger's ptshim).
//!
//! Wraps any [`PassThru`] backend and logs every call with its arguments,
//! result, elapsed time and full message hex dumps via the `log` crate.
use crate::*;
use log::{debug, info, warn};
use std::time::Instant;

pub struct Traced<D: PassThru> {
    inner: D,
}

impl<D: PassThru> Traced<D> {
    pub fn new(inner: D) -> Self {
        Self { inner }
    }
    pub fn into_inner(self) -> D {
        self.inner
    }
}

fn done<T: std::fmt::Debug>(name: &str, args: String, t0: Instant, r: &Result<T>) {
    let us = t0.elapsed().as_micros();
    match r {
        Ok(v) => info!("{name}({args}) -> OK {v:?} [{us} us]"),
        Err(e) if e.code == ERR_BUFFER_EMPTY || e.code == ERR_TIMEOUT => {
            debug!("{name}({args}) -> {e} [{us} us]")
        }
        Err(e) => warn!("{name}({args}) -> {e} [{us} us]"),
    }
}

fn opt(m: Option<&Msg>) -> String {
    m.map(|m| m.to_string()).unwrap_or_else(|| "NULL".into())
}

impl<D: PassThru> PassThru for Traced<D> {
    fn backend_name(&self) -> String {
        self.inner.backend_name()
    }
    fn open(&mut self, name: Option<&str>) -> Result<u32> {
        let t = Instant::now();
        let r = self.inner.open(name);
        done("PassThruOpen", format!("{name:?} via {}", self.inner.backend_name()), t, &r);
        r
    }
    fn close(&mut self, device_id: u32) -> Result<()> {
        let t = Instant::now();
        let r = self.inner.close(device_id);
        done("PassThruClose", format!("{device_id}"), t, &r);
        r
    }
    fn connect(&mut self, d: u32, p: u32, f: u32, b: u32) -> Result<u32> {
        let t = Instant::now();
        let r = self.inner.connect(d, p, f, b);
        done("PassThruConnect", format!("dev={d} {} flags=0x{f:X} baud={b}", protocol_name(p)), t, &r);
        r
    }
    fn disconnect(&mut self, c: u32) -> Result<()> {
        let t = Instant::now();
        let r = self.inner.disconnect(c);
        done("PassThruDisconnect", format!("{c}"), t, &r);
        r
    }
    fn read_msgs(&mut self, c: u32, max: u32, timeout: u32) -> Result<Vec<Msg>> {
        let t = Instant::now();
        let r = self.inner.read_msgs(c, max, timeout);
        match &r {
            Ok(v) if !v.is_empty() => {
                info!("PassThruReadMsgs(ch={c} max={max} timeout={timeout}) -> {} msg(s) [{} us]", v.len(), t.elapsed().as_micros());
                for m in v {
                    info!("  RX {m}");
                }
            }
            Ok(_) => debug!("PassThruReadMsgs(ch={c} max={max} timeout={timeout}) -> 0 msgs"),
            Err(_) => done("PassThruReadMsgs", format!("ch={c} max={max} timeout={timeout}"), t, &r),
        }
        r
    }
    fn write_msgs(&mut self, c: u32, msgs: &[Msg], timeout: u32) -> Result<u32> {
        for m in msgs {
            info!("  TX {m}");
        }
        let t = Instant::now();
        let r = self.inner.write_msgs(c, msgs, timeout);
        done("PassThruWriteMsgs", format!("ch={c} n={} timeout={timeout}", msgs.len()), t, &r);
        r
    }
    fn start_periodic_msg(&mut self, c: u32, m: &Msg, i: u32) -> Result<u32> {
        let t = Instant::now();
        let r = self.inner.start_periodic_msg(c, m, i);
        done("PassThruStartPeriodicMsg", format!("ch={c} every {i} ms {m}"), t, &r);
        r
    }
    fn stop_periodic_msg(&mut self, c: u32, id: u32) -> Result<()> {
        let t = Instant::now();
        let r = self.inner.stop_periodic_msg(c, id);
        done("PassThruStopPeriodicMsg", format!("ch={c} id={id}"), t, &r);
        r
    }
    fn start_msg_filter(&mut self, c: u32, ty: u32, m: Option<&Msg>, p: Option<&Msg>, f: Option<&Msg>) -> Result<u32> {
        let t = Instant::now();
        let r = self.inner.start_msg_filter(c, ty, m, p, f);
        let tn = match ty {
            PASS_FILTER => "PASS",
            BLOCK_FILTER => "BLOCK",
            FLOW_CONTROL_FILTER => "FLOW_CONTROL",
            _ => "?",
        };
        done(
            "PassThruStartMsgFilter",
            format!("ch={c} {tn} mask={} pattern={} flow={}", opt(m), opt(p), opt(f)),
            t,
            &r,
        );
        r
    }
    fn stop_msg_filter(&mut self, c: u32, id: u32) -> Result<()> {
        let t = Instant::now();
        let r = self.inner.stop_msg_filter(c, id);
        done("PassThruStopMsgFilter", format!("ch={c} id={id}"), t, &r);
        r
    }
    fn set_programming_voltage(&mut self, d: u32, p: u32, v: u32) -> Result<()> {
        let t = Instant::now();
        let r = self.inner.set_programming_voltage(d, p, v);
        done("PassThruSetProgrammingVoltage", format!("dev={d} pin={p} mv={v}"), t, &r);
        r
    }
    fn read_version(&mut self, d: u32) -> Result<Version> {
        let t = Instant::now();
        let r = self.inner.read_version(d);
        done("PassThruReadVersion", format!("dev={d}"), t, &r);
        r
    }
    fn ioctl(&mut self, h: u32, id: u32, input: IoctlIn) -> Result<IoctlOut> {
        let t = Instant::now();
        let args = format!("handle={h} {} in={input:?}", ioctl_name(id));
        let r = self.inner.ioctl(h, id, input);
        done("PassThruIoctl", args, t, &r);
        r
    }
}
