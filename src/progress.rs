//! Throttled JSONL progress on stderr. Percent stays null when total size is unknown.
use rainy_recover::json::{opt_f64, quote};
use std::{
    io::{self, Write},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

static GLOBAL: OnceLock<Reporter> = OnceLock::new();
static REQUESTED: AtomicBool = AtomicBool::new(false);

pub fn request() {
    REQUESTED.store(true, Ordering::SeqCst);
}
pub fn requested() -> bool {
    REQUESTED.load(Ordering::SeqCst)
}

pub fn global() -> &'static Reporter {
    GLOBAL.get_or_init(Reporter::new)
}

pub fn enable(phase: &str, total: u64) {
    global().enable(phase, total);
}
pub fn add_bytes(n: u64) {
    global().add_bytes(n);
}
pub fn set_bytes(n: u64) {
    global().set_bytes(n);
}
pub fn add_items(n: u64) {
    global().add_items(n);
}
pub fn set_items(n: u64) {
    global().set_items(n);
}
pub fn finish() {
    global().finish();
}
#[allow(dead_code)]
pub fn set_phase(phase: &str) {
    global().set_phase(phase);
}

pub struct Reporter {
    enabled: AtomicBool,
    phase: Mutex<String>,
    total: AtomicU64,
    scanned: AtomicU64,
    items: AtomicU64,
    started: Instant,
    last: Mutex<Instant>,
}

impl Reporter {
    pub fn new() -> Self {
        Self {
            enabled: AtomicBool::new(false),
            phase: Mutex::new(String::new()),
            total: AtomicU64::new(0),
            scanned: AtomicU64::new(0),
            items: AtomicU64::new(0),
            started: Instant::now(),
            last: Mutex::new(Instant::now() - Duration::from_secs(1)),
        }
    }

    pub fn enable(&self, phase: &str, total: u64) {
        self.enabled.store(true, Ordering::SeqCst);
        if let Ok(mut p) = self.phase.lock() {
            *p = phase.to_owned();
        }
        self.total.store(total, Ordering::SeqCst);
        self.scanned.store(0, Ordering::SeqCst);
        self.items.store(0, Ordering::SeqCst);
        self.emit(true);
    }

    #[allow(dead_code)]
    pub fn set_phase(&self, phase: &str) {
        if let Ok(mut p) = self.phase.lock() {
            *p = phase.to_owned();
        }
    }

    pub fn add_bytes(&self, n: u64) {
        self.scanned.fetch_add(n, Ordering::Relaxed);
        self.emit(false);
    }

    pub fn set_bytes(&self, n: u64) {
        self.scanned.store(n, Ordering::Relaxed);
        self.emit(false);
    }

    pub fn add_items(&self, n: u64) {
        self.items.fetch_add(n, Ordering::Relaxed);
        self.emit(false);
    }

    pub fn set_items(&self, n: u64) {
        self.items.store(n, Ordering::Relaxed);
        self.emit(false);
    }

    pub fn finish(&self) {
        if !self.enabled.load(Ordering::SeqCst) {
            return;
        }
        let total = self.total.load(Ordering::SeqCst);
        if total > 0 {
            self.scanned.store(total, Ordering::SeqCst);
        }
        self.emit(true);
        self.enabled.store(false, Ordering::SeqCst);
    }

    fn emit(&self, force: bool) {
        if !self.enabled.load(Ordering::SeqCst) {
            return;
        }
        let mut last = match self.last.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        if !force && last.elapsed() < Duration::from_millis(180) {
            return;
        }
        *last = Instant::now();
        drop(last);
        let _ = self.write_event();
    }

    fn write_event(&self) -> io::Result<()> {
        let phase = self.phase.lock().map(|p| p.clone()).unwrap_or_default();
        let scanned = self.scanned.load(Ordering::Relaxed);
        let total = self.total.load(Ordering::Relaxed);
        let items = self.items.load(Ordering::Relaxed);
        let elapsed = self.started.elapsed().as_secs_f64().max(0.001);
        let rate = (scanned as f64 / (1024.0 * 1024.0)) / elapsed;
        let (percent, eta) = if total == 0 {
            (None, None)
        } else {
            let pct = (scanned.min(total) as f64) * 100.0 / (total as f64);
            let remain = total.saturating_sub(scanned);
            let eta = if rate > 0.0 {
                Some((remain as f64 / (1024.0 * 1024.0)) / rate)
            } else {
                None
            };
            (Some(pct.min(100.0)), eta)
        };
        let line = format!(
            "{{\"event\":\"progress\",\"phase\":{},\"bytes_scanned\":{},\"total_bytes\":{},\"percent\":{},\"rate_mb_s\":{},\"items_found\":{},\"eta_seconds\":{}}}",
            quote(&phase),
            scanned,
            total,
            opt_f64(percent),
            format!("{rate:.3}"),
            items,
            opt_f64(eta).replace("null", "null")
        );
        let mut err = io::stderr().lock();
        writeln!(err, "{line}")?;
        err.flush()
    }
}

#[allow(dead_code)]
pub fn format_event(
    phase: &str,
    bytes_scanned: u64,
    total_bytes: u64,
    items_found: u64,
    elapsed_s: f64,
) -> String {
    let elapsed = elapsed_s.max(0.001);
    let rate = (bytes_scanned as f64 / (1024.0 * 1024.0)) / elapsed;
    let (percent, eta) = if total_bytes == 0 {
        (None, None)
    } else {
        let pct = (bytes_scanned.min(total_bytes) as f64) * 100.0 / (total_bytes as f64);
        let remain = total_bytes.saturating_sub(bytes_scanned);
        let eta = if rate > 0.0 {
            Some((remain as f64 / (1024.0 * 1024.0)) / rate)
        } else {
            None
        };
        (Some(pct.min(100.0)), eta)
    };
    format!(
        "{{\"event\":\"progress\",\"phase\":{},\"bytes_scanned\":{},\"total_bytes\":{},\"percent\":{},\"rate_mb_s\":{:.3},\"items_found\":{},\"eta_seconds\":{}}}",
        quote(phase),
        bytes_scanned,
        total_bytes,
        opt_f64(percent),
        rate,
        items_found,
        opt_f64(eta)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unknown_total_nulls_percent() {
        let line = format_event("deep-scan", 100, 0, 2, 1.0);
        assert!(line.contains("\"percent\":null"), "{line}");
        assert!(line.contains("\"eta_seconds\":null"), "{line}");
        assert!(line.contains("\"event\":\"progress\""), "{line}");
    }
    #[test]
    fn known_total_has_percent() {
        let line = format_event("deep-scan", 50, 100, 1, 1.0);
        assert!(line.contains("\"percent\":50"), "{line}");
        assert!(!line.contains("\"percent\":null"), "{line}");
    }
}
