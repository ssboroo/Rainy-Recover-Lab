//! Sequential signature discovery. No image-sized allocation or per-hit seeks.
use crate::source::BlockSource;
use std::{
    ffi::OsString, hash::{Hash, Hasher},
    io::{self, Read, Seek, SeekFrom, Write}, path::Path,
};

const STEP: u64 = 256 * 1024 * 1024;

pub enum Plan<'a> {
    Full,
    Range(u64, u64),
    Resume(&'a str),
}

pub fn parse(args: &[OsString]) -> io::Result<Option<Plan<'_>>> {
    let number = |s: &OsString| s.to_str().and_then(|s| s.parse().ok()).ok_or_else(super::commands::usage);
    Ok(match args {
        [cmd] if cmd == "--scan-large" => Some(Plan::Full),
        [cmd, start, len] if cmd == "--scan-range" => Some(Plan::Range(number(start)?, number(len)?)),
        [cmd, token] if cmd == "--resume" => Some(Plan::Resume(token.to_str().ok_or_else(super::commands::usage)?)),
        _ => None,
    })
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "invalid range or checkpoint for this image")
}

fn identity(file: &BlockSource, path: &Path) -> io::Result<(u64, String)> {
    let size = file.len();
    let stamp = file.identity_stamp()?;
    // Accidental mismatch guard only. No claim of content authentication.
    let mut tag = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut tag);
    Ok((size, format!("v1-{}-{stamp}-{:016x}", size, tag.finish())))
}

fn bounds(plan: Plan<'_>, size: u64, id: &str) -> io::Result<(u64,u64)> {
    let (start,end) = match plan {
        Plan::Full => (0,size),
        Plan::Range(start,len) => (start,start.checked_add(len).ok_or_else(invalid)?),
        Plan::Resume(token) => {
            let rest = token.strip_prefix(id).and_then(|r| r.strip_prefix('-')).ok_or_else(invalid)?;
            let (a,b) = rest.split_once('-').ok_or_else(invalid)?;
            (a.parse().map_err(|_| invalid())?, b.parse().map_err(|_| invalid())?)
        }
    };
    if start >= end || end > size { return Err(invalid()); }
    Ok((start,end))
}

pub fn run(mut file: BlockSource, path: &Path, plan: Plan<'_>) -> io::Result<()> {
    let path = if file.is_device() {
        path.to_path_buf()
    } else {
        path.canonicalize()?
    };
    let (size,id) = identity(&file,&path)?;
    let (start,end) = bounds(plan,size,&id)?;
    let check = file.try_clone()?;
    let mut out = io::BufWriter::new(io::stdout().lock());
    walk(&mut file, size, start, end, STEP, &id, &mut out, || {
        let (now,tag) = identity(&check,&path)?;
        if now != size || tag != id { return Err(io::Error::other("image changed during scan")); }
        Ok(())
    })
}

// A range owns signature STARTS. Look ahead only far enough for cross-boundary
// matches. Uncommitted rows must be discarded before replaying a segment.
fn walk(
    source: &mut (impl Read + Seek), size: u64, mut next: u64, end: u64,
    step: u64, id: &str, out: &mut impl Write, mut unchanged: impl FnMut() -> io::Result<()>,
) -> io::Result<()> {
    if step == 0 || next >= end || end > size { return Err(invalid()); }
    while next < end {
        let stop = next.saturating_add(step).min(end);
        let read_end = stop.saturating_add(super::OVERLAP as u64).min(size);
        let token = format!("{id}-{next}-{end}");
        writeln!(out,"begin\t{next}\t{stop}\t{token}")?;
        out.flush()?;
        source.seek(SeekFrom::Start(next))?;
        let mut window = (&mut *source).take(read_end-next);
        let result = super::scan(&mut window, |relative,kind| {
            let at = next.checked_add(relative).ok_or_else(invalid)?;
            if at < stop { writeln!(out,"found\t{at}\t{kind}")?; }
            Ok(())
        });
        if let Err(e) = result {
            return Err(io::Error::new(e.kind(),format!("segment failed; retry --resume {token}: {e}")));
        }
        if window.limit()!=0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof,format!("short image; retry --resume {token}")));
        }
        crate::progress::set_bytes(stop);
        unchanged()?;
        if stop < end {
            writeln!(out,"checkpoint\t{id}-{stop}-{end}")?;
        } else {
            writeln!(out,"complete\t{end}")?;
        }
        out.flush()?;
        next = stop;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    // Only the tail exists in memory. Seeking below it is a test failure.
    struct Tail { base: u64, data: Cursor<Vec<u8>> }
    impl Read for Tail {
        fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
            assert!(dst.len()<=super::super::CHUNK);
            self.data.read(dst)
        }
    }
    impl Seek for Tail {
        fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
            let at = match from {
                SeekFrom::Start(at) => at,
                SeekFrom::End(0) => self.base + self.data.get_ref().len() as u64,
                _ => panic!("unexpected seek"),
            };
            self.data.set_position(at.checked_sub(self.base).unwrap());
            Ok(at)
        }
    }

    #[test]
    fn eight_tb_tail_and_resume_without_duplicate_signatures() {
        for size in [8_000_000_000_000u64,8u64<<40] {
            let base = size-128;
            let mut bytes = vec![0;128];
            bytes[62..67].copy_from_slice(b"%PDF-");
            bytes[88..100].copy_from_slice(b"RIFF1234WEBP");
            bytes[123..].copy_from_slice(b"%PDF-");
            let mut src = Tail { base, data: Cursor::new(bytes) };
            let mut out = Vec::new();
            walk(&mut src,size,base,size,64,"img",&mut out,|| Ok(())).unwrap();
            let report = String::from_utf8(out).unwrap();
            for (at,kind) in [(size-66,"PDF"),(size-40,"WEBP"),(size-5,"PDF")] {
                let row = format!("found\t{at}\t{kind}");
                assert_eq!(report.lines().filter(|&line| line==row).count(),1);
            }
            let token = report.lines().find_map(|l|l.strip_prefix("checkpoint\t")).unwrap();
            let (from,to) = bounds(Plan::Resume(token),size,"img").unwrap();
            assert_eq!(from,size-64);
            let mut resumed = Vec::new();
            walk(&mut src,size,from,to,64,"img",&mut resumed,|| Ok(())).unwrap();
            assert!(report.ends_with(&String::from_utf8(resumed).unwrap()));
            assert!(bounds(Plan::Resume(token),size,"different").is_err());
        }
    }

    #[test]
    fn recover_exact_jpeg_at_eight_tb_end() {
        let size = 8_000_000_000_000u64;
        let jpg = [255,216,255,192,0,11,8,0,1,0,1,1,1,17,0,255,218,0,8,1,1,0,0,63,0,42,255,217];
        let mut bytes = vec![0; 4096];
        bytes.extend_from_slice(&jpg);
        let start = size - bytes.len() as u64;
        let mut src = Tail { base: start, data: Cursor::new(bytes) };
        let mut log = Vec::new();
        walk(&mut src,size,start,size,4097,"img",&mut log,||Ok(())).unwrap();
        let report = String::from_utf8(log).unwrap();
        let hits: Vec<u64> = report.lines()
            .filter(|l| l.starts_with("found\t") && l.ends_with("\tJPEG"))
            .map(|l| l.split('\t').nth(1).unwrap().parse().unwrap()).collect();
        assert_eq!(hits,vec![size-jpg.len() as u64]);
        let length = super::super::export::candidate(&mut src,"JPEG",hits[0]).unwrap();
        let mut target = Vec::new();
        rainy_recover::recovery::copy_extent(&mut src,&mut target,size,hits[0],length).unwrap();
        assert_eq!(target,jpg);
    }

    #[test]
    fn no_commit_on_short_read_or_image_change() {
        for actual in [20,80] {
            let mut out = Vec::new();
            let mut src = Cursor::new(vec![0u8;actual]);
            assert!(walk(&mut src,80,0,80,32,"img",&mut out,||Err(invalid())).is_err());
            let text = String::from_utf8(out).unwrap();
            assert!(text.starts_with("begin\t"));
            assert!(!text.contains("checkpoint") && !text.contains("complete"));
        }
        assert!(bounds(Plan::Range(u64::MAX-1,4),u64::MAX,"x").is_err());
        assert!(bounds(Plan::Range(9,2),10,"x").is_err());
    }

    #[test]
    fn overlap_covers_every_registered_pattern() {
        assert!(super::super::SIGS.iter().all(|(_,s)| s.len()<=super::super::OVERLAP+1 && s.iter().any(|b|*b!=0)));
        assert!(super::super::offset_matches(&[0;12]).next().is_none());
        let mut zeroes = vec![0;super::super::CHUNK*2];
        zeroes.extend_from_slice(b"asm");
        let mut found = Vec::new();
        super::super::scan(&zeroes[..],|at,k|{ found.push((at,k.to_string())); Ok(()) }).unwrap();
        assert!(found.contains(&((super::super::CHUNK*2-1) as u64,"WASM".to_owned())));
    }
}
