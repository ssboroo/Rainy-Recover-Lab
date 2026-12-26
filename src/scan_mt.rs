//! Multi-threaded chunked signature scan with overlapping boundary windows.
use crate::source::BlockSource;
use std::io::{self, Read, Seek, SeekFrom};

pub fn default_threads() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .clamp(1, 8)
}

pub fn resolve_threads(requested: Option<usize>) -> usize {
    match requested {
        Some(n) => n.clamp(1, 8),
        None => default_threads(),
    }
}

struct Window {
    inner: BlockSource,
    origin: u64,
    len: u64,
    pos: u64,
}

impl Window {
    fn new(inner: BlockSource, origin: u64, len: u64) -> io::Result<Self> {
        Ok(Self { inner, origin, len, pos: 0 })
    }
}

impl Read for Window {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.pos >= self.len || buf.is_empty() {
            return Ok(0);
        }
        let n = (self.len - self.pos).min(buf.len() as u64) as usize;
        self.inner.seek(SeekFrom::Start(self.origin + self.pos))?;
        let got = self.inner.read(&mut buf[..n])?;
        self.pos += got as u64;
        Ok(got)
    }
}

impl Seek for Window {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let next = match pos {
            SeekFrom::Start(n) => n as i128,
            SeekFrom::Current(n) => self.pos as i128 + n as i128,
            SeekFrom::End(n) => self.len as i128 + n as i128,
        };
        if next < 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "seek before start"));
        }
        self.pos = (next as u64).min(self.len);
        Ok(self.pos)
    }
}

pub fn collect_with(
    source: &BlockSource,
    origin: u64,
    volume_len: u64,
    threads: usize,
    overlap: usize,
    scan_one: impl Fn(&mut dyn Read) -> io::Result<Vec<(u64, String)>> + Sync,
) -> io::Result<Vec<(u64, String)>> {
    if volume_len == 0 {
        return Ok(Vec::new());
    }
    let threads = threads.max(1);
    if threads == 1 || volume_len < 2 * 1024 * 1024 {
        let clone = source.try_clone()?;
        let mut window = Window::new(clone, origin, volume_len)?;
        let mut hits = scan_one(&mut window)?;
        hits.sort();
        hits.dedup();
        crate::progress::add_bytes(volume_len);
        crate::progress::set_items(hits.len() as u64);
        return Ok(hits);
    }
    let chunk = volume_len.div_ceil(threads as u64).max(1024 * 1024);
    let mut ranges = Vec::new();
    let mut start = 0u64;
    while start < volume_len {
        let end = start.saturating_add(chunk).min(volume_len);
        ranges.push((start, end));
        start = end;
    }
    let results = std::sync::Mutex::new(Vec::<(u64, String)>::new());
    let error = std::sync::Mutex::new(None::<io::Error>);
    std::thread::scope(|scope| {
        for (start, end) in ranges {
            let scan_one = &scan_one;
            let results = &results;
            let error = &error;
            let source = source;
            scope.spawn(move || {
                let run = || -> io::Result<Vec<(u64, String)>> {
                    let clone = source.try_clone()?;
                    let read_end = end.saturating_add(overlap as u64).min(volume_len);
                    let mut window = Window::new(clone, origin + start, read_end - start)?;
                    let local = scan_one(&mut window)?;
                    let mut kept = Vec::new();
                    for (rel, kind) in local {
                        if rel < end - start {
                            kept.push((start + rel, kind));
                        }
                    }
                    crate::progress::add_bytes(end - start);
                    Ok(kept)
                };
                match run() {
                    Ok(kept) => {
                        if let Ok(mut out) = results.lock() {
                            out.extend(kept);
                        }
                    }
                    Err(e) => {
                        if let Ok(mut slot) = error.lock() {
                            if slot.is_none() {
                                *slot = Some(e);
                            }
                        }
                    }
                }
            });
        }
    });
    if let Some(e) = error.into_inner().unwrap_or(None) {
        return Err(e);
    }
    let mut hits = results.into_inner().unwrap_or_default();
    hits.sort();
    hits.dedup();
    crate::progress::set_items(hits.len() as u64);
    Ok(hits)
}
