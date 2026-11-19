//! Process memory as Linux reports it. Private bytes are the closest local
//! stand-in for the Windows private working set.

use std::fs;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemorySample {
    pub rss_kb: u64,
    pub private_kb: u64,
}

pub fn sample() -> MemorySample {
    MemorySample {
        rss_kb: rss_kb(),
        private_kb: private_kb(),
    }
}

fn rss_kb() -> u64 {
    let status = fs::read_to_string("/proc/self/status").unwrap_or_default();
    for line in status.lines() {
        if let Some(value) = line.strip_prefix("VmRSS:") {
            return parse_kb(value);
        }
    }
    0
}

fn private_kb() -> u64 {
    let rollup = fs::read_to_string("/proc/self/smaps_rollup").unwrap_or_default();
    let mut private = 0;
    for line in rollup.lines() {
        if line.starts_with("Private_Clean:") || line.starts_with("Private_Dirty:") {
            private += parse_kb(line.split_once(':').map(|(_, value)| value).unwrap_or("0"));
        }
    }
    private
}

fn parse_kb(value: &str) -> u64 {
    value
        .split_whitespace()
        .next()
        .unwrap_or("0")
        .parse()
        .unwrap_or(0)
}
