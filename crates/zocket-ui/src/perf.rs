//! Phase 0 instrumentation: `ZOCKET_PERF=1` logs UI callbacks over 16ms.
use std::sync::OnceLock;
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
    fn measure_returns_value() {
        assert_eq!(super::measure("t", || 42), 42);
    }
}
