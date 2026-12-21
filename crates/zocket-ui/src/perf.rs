//! Phase 0 instrumentation: `ZOCKET_PERF=1` logs UI callbacks over 16ms.
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

pub fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("ZOCKET_PERF").is_some())
}

pub fn measure<T>(name: &str, f: impl FnOnce() -> T) -> T {
    if !enabled() {
        return f();
    }
    let started = Instant::now();
    let out = f();
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    record(ms);
    if ms >= 16.0 {
        eprintln!("PERF ui_block name={name} ms={ms:.1}");
    }
    out
}

pub fn mark(name: &str, started: Instant) {
    if enabled() {
        eprintln!(
            "PERF mark name={name} ms={:.1}",
            started.elapsed().as_secs_f64() * 1000.0
        );
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn p95_works(){ assert_eq!(super::p95(&[1.0,2.0,3.0,100.0]),100.0); }
    #[test]
    fn measure_returns_value() {
        assert_eq!(super::measure("t", || 42), 42);
    }
}

fn record(ms:f64){ static S:OnceLock<Mutex<Vec<f64>>>=OnceLock::new(); let m=S.get_or_init(||Mutex::new(Vec::new())); let mut v=m.lock().unwrap(); v.push(ms); if v.len()>=120 { let p=p95(&v); eprintln!("PERF frame_p95 ms={p:.1} n={}",v.len()); v.clear(); } }
pub fn p95(v:&[f64])->f64{ if v.is_empty(){return 0.0} let mut s=v.to_vec(); s.sort_by(|a,b|a.partial_cmp(b).unwrap()); s[((s.len() as f64*0.95).ceil() as usize).saturating_sub(1).min(s.len()-1)] }
