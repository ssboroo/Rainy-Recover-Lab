//! Resumable read-only disk imaging with a ddrescue-style mapfile.
use crate::source::{self, BlockSource};
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::PathBuf,
};

const CHUNK: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Finished,
    Bad,
    NonTried,
    NonTrimmed,
}

impl Status {
    fn as_char(self) -> char {
        match self {
            Self::Finished => '+',
            Self::Bad => '-',
            Self::NonTried => '?',
            Self::NonTrimmed => '/',
        }
    }
    fn parse(c: char) -> Option<Self> {
        Some(match c {
            '+' => Self::Finished,
            '-' => Self::Bad,
            '?' => Self::NonTried,
            '/' => Self::NonTrimmed,
            _ => return None,
        })
    }
    fn skip_on_resume(self) -> bool {
        matches!(self, Self::Finished | Self::Bad)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Range {
    pub pos: u64,
    pub size: u64,
    pub status: Status,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapFile {
    pub current_pos: u64,
    pub current_status: Status,
    pub ranges: Vec<Range>,
}

impl MapFile {
    pub fn fresh(size: u64) -> Self {
        Self {
            current_pos: 0,
            current_status: Status::NonTried,
            ranges: vec![Range {
                pos: 0,
                size,
                status: Status::NonTried,
            }],
        }
    }

    pub fn parse(text: &str) -> io::Result<Self> {
        let mut body = Vec::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            body.push(line.to_owned());
        }
        if body.is_empty() {
            return Err(invalid("empty mapfile"));
        }
        let mut head = body[0].split_whitespace();
        let current_pos = parse_u64(head.next().ok_or_else(|| invalid("mapfile header"))?)?;
        let status_tok = head.next().ok_or_else(|| invalid("mapfile header"))?;
        let current_status = Status::parse(status_tok.chars().next().unwrap_or('?'))
            .ok_or_else(|| invalid("mapfile status"))?;
        let mut ranges = Vec::new();
        for line in body.iter().skip(1) {
            let mut f = line.split_whitespace();
            let pos = parse_u64(f.next().ok_or_else(|| invalid("mapfile range"))?)?;
            let size = parse_u64(f.next().ok_or_else(|| invalid("mapfile range"))?)?;
            let st = f
                .next()
                .and_then(|s| s.chars().next())
                .and_then(Status::parse)
                .ok_or_else(|| invalid("mapfile range"))?;
            if size == 0 {
                return Err(invalid("mapfile range"));
            }
            ranges.push(Range { pos, size, status: st });
        }
        if ranges.is_empty() {
            return Err(invalid("mapfile has no ranges"));
        }
        Ok(Self {
            current_pos,
            current_status,
            ranges,
        })
    }

    pub fn render(&self) -> String {
        let mut out = String::from("# Rescue mapfile. Created by rainy-recover --image-disk\n");
        out.push_str("# current_pos  current_status\n");
        out.push_str(&format!(
            "0x{:08X}     {}\n",
            self.current_pos, self.current_status.as_char()
        ));
        out.push_str("#      pos        size  status\n");
        for r in &self.ranges {
            out.push_str(&format!(
                "0x{:08X}  0x{:08X}  {}\n",
                r.pos,
                r.size,
                r.status.as_char()
            ));
        }
        out
    }

    fn mark(&mut self, pos: u64, size: u64, status: Status) {
        if size == 0 {
            return;
        }
        let end = pos + size;
        let mut next = Vec::new();
        for r in self.ranges.drain(..) {
            let r_end = r.pos + r.size;
            if r_end <= pos || r.pos >= end {
                next.push(r);
                continue;
            }
            if r.pos < pos {
                next.push(Range {
                    pos: r.pos,
                    size: pos - r.pos,
                    status: r.status,
                });
            }
            let mid_start = r.pos.max(pos);
            let mid_end = r_end.min(end);
            next.push(Range {
                pos: mid_start,
                size: mid_end - mid_start,
                status,
            });
            if r_end > end {
                next.push(Range {
                    pos: end,
                    size: r_end - end,
                    status: r.status,
                });
            }
        }
        next.sort_by_key(|r| r.pos);
        let mut merged: Vec<Range> = Vec::new();
        for r in next {
            if let Some(last) = merged.last_mut() {
                if last.status == r.status && last.pos + last.size == r.pos {
                    last.size += r.size;
                    continue;
                }
            }
            merged.push(r);
        }
        self.ranges = merged;
        self.current_pos = end;
        self.current_status = status;
    }
}

fn invalid(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, msg)
}

fn parse_u64(s: &str) -> io::Result<u64> {
    let s = s.trim();
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16).map_err(|_| invalid("mapfile number"))
    } else {
        s.parse().map_err(|_| invalid("mapfile number"))
    }
}

fn media_error(e: &io::Error) -> bool {
    #[cfg(windows)]
    {
        matches!(e.raw_os_error(), Some(23 | 27 | 30 | 1117))
            || e.kind() == io::ErrorKind::UnexpectedEof
    }
    #[cfg(not(windows))]
    {
        e.raw_os_error() == Some(5) || e.kind() == io::ErrorKind::UnexpectedEof
    }
}

fn read_exact_at<R: Read + Seek>(src: &mut R, offset: u64, buf: &mut [u8]) -> io::Result<()> {
    src.seek(SeekFrom::Start(offset))?;
    let mut got = 0;
    while got < buf.len() {
        match src.read(&mut buf[got..]) {
            Ok(0) => {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "short image read"));
            }
            Ok(n) => got += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn write_zeros(dest: &mut File, offset: u64, len: u64) -> io::Result<()> {
    dest.seek(SeekFrom::Start(offset))?;
    let mut left = len;
    let zeros = [0u8; 4096];
    while left > 0 {
        let n = left.min(zeros.len() as u64) as usize;
        dest.write_all(&zeros[..n])?;
        left -= n as u64;
    }
    Ok(())
}

pub fn copy_with_map<R: Read + Seek>(
    source: &mut R,
    dest: &mut File,
    size: u64,
    sector: usize,
    map: &mut MapFile,
    attempts: &mut Option<&mut Vec<(u64, u64)>>,
) -> io::Result<(u64, u64)> {
    if !matches!(sector, 512 | 4096) {
        return Err(invalid("expected logical sector size 512 or 4096"));
    }
    dest.set_len(size)?;
    let mut recovered = 0u64;
    let mut bad = 0u64;
    let ranges = map.ranges.clone();
    for range in ranges {
        if range.status.skip_on_resume() {
            if range.status == Status::Finished {
                recovered += range.size;
            } else {
                bad += range.size;
            }
            continue;
        }
        let mut pos = range.pos;
        let end = range.pos + range.size;
        while pos < end {
            let want = (end - pos).min(CHUNK as u64) as usize;
            if let Some(log) = attempts.as_mut() {
                log.push((pos, want as u64));
            }
            let mut buf = vec![0u8; want];
            match read_exact_at(source, pos, &mut buf) {
                Ok(()) => {
                    dest.seek(SeekFrom::Start(pos))?;
                    dest.write_all(&buf)?;
                    map.mark(pos, want as u64, Status::Finished);
                    recovered += want as u64;
                    pos += want as u64;
                    crate::progress::set_bytes(pos);
                }
                Err(e) if media_error(&e) => {
                    // Isolate to sector granularity. Never write SOURCE.
                    let mut sector_pos = pos - pos % sector as u64;
                    if sector_pos < range.pos {
                        sector_pos = range.pos;
                    }
                    let sector_end = end.min(pos + want as u64);
                    while sector_pos < sector_end {
                        let n = (sector_end - sector_pos).min(sector as u64);
                        if let Some(log) = attempts.as_mut() {
                            log.push((sector_pos, n));
                        }
                        let mut sbuf = vec![0u8; n as usize];
                        match read_exact_at(source, sector_pos, &mut sbuf) {
                            Ok(()) => {
                                dest.seek(SeekFrom::Start(sector_pos))?;
                                dest.write_all(&sbuf)?;
                                map.mark(sector_pos, n, Status::Finished);
                                recovered += n;
                            }
                            Err(retry) if media_error(&retry) => {
                                // One retry, then zero-fill the unreadable sector in DEST only.
                                if read_exact_at(source, sector_pos, &mut sbuf).is_ok() {
                                    dest.seek(SeekFrom::Start(sector_pos))?;
                                    dest.write_all(&sbuf)?;
                                    map.mark(sector_pos, n, Status::Finished);
                                    recovered += n;
                                } else {
                                    write_zeros(dest, sector_pos, n)?;
                                    map.mark(sector_pos, n, Status::Bad);
                                    bad += n;
                                }
                            }
                            Err(retry) => return Err(retry),
                        }
                        sector_pos += n;
                    }
                    pos = sector_end;
                }
                Err(e) => return Err(e),
            }
        }
    }
    dest.sync_all()?;
    Ok((recovered, bad))
}

pub struct ImagePlan {
    pub source: String,
    pub dest: PathBuf,
    pub mapfile: PathBuf,
    pub sector: Option<usize>,
}

pub fn parse_args(args: &[std::ffi::OsString]) -> io::Result<ImagePlan> {
    // --image-disk SOURCE DEST [--mapfile PATH] [--sector 512|4096]
    let mut source = None;
    let mut dest = None;
    let mut mapfile = None;
    let mut sector = None;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].to_string_lossy();
        if a == "--mapfile" {
            i += 1;
            mapfile = Some(PathBuf::from(args.get(i).ok_or_else(crate::commands::usage)?));
        } else if a == "--sector" {
            i += 1;
            sector = match args.get(i).and_then(|s| s.to_str()) {
                Some("512") => Some(512),
                Some("4096") => Some(4096),
                _ => return Err(crate::commands::usage()),
            };
        } else if source.is_none() {
            source = Some(a.into_owned());
        } else if dest.is_none() {
            dest = Some(PathBuf::from(args[i].clone()));
        } else {
            return Err(crate::commands::usage());
        }
        i += 1;
    }
    let source = source.ok_or_else(crate::commands::usage)?;
    let dest = dest.ok_or_else(crate::commands::usage)?;
    let mapfile = mapfile.unwrap_or_else(|| {
        let mut p = dest.clone();
        p.set_extension("map");
        if p == dest {
            PathBuf::from(format!("{}.map", dest.display()))
        } else {
            p
        }
    });
    Ok(ImagePlan {
        source,
        dest,
        mapfile,
        sector,
    })
}

pub fn run(plan: ImagePlan, out: &mut impl Write) -> io::Result<()> {
    let class = source::classify_path(&plan.source);
    let mut src = BlockSource::open_classified(PathBuf::from(&plan.source), class, false)?;
    source::enforce_separate_destination(&src, &plan.dest)?;
    if plan.mapfile == plan.dest {
        return Err(invalid("mapfile must be distinct from the destination image"));
    }
    let size = src.len();
    if crate::progress::requested() {
        crate::progress::enable("image-disk", size);
    }
    let sector = plan.sector.unwrap_or(src.sector());
    let resume = plan.dest.exists() || plan.mapfile.exists();
    if resume && !(plan.dest.exists() && plan.mapfile.exists()) {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "resume requires both destination image and mapfile",
        ));
    }
    let mut map = if resume {
        let text = std::fs::read_to_string(&plan.mapfile)?;
        MapFile::parse(&text)?
    } else {
        MapFile::fresh(size)
    };
    let mut dest = if resume {
        OpenOptions::new().read(true).write(true).open(&plan.dest)?
    } else {
        OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&plan.dest)?
    };
    let (recovered, bad) = copy_with_map(&mut src, &mut dest, size, sector, &mut map, &mut None)?;
    std::fs::write(&plan.mapfile, map.render())?;
    writeln!(
        out,
        "imaged\t{}\t{}\trecovered\t{recovered}\tbad\t{bad}\tmap\t{}",
        plan.source,
        plan.dest.display(),
        plan.mapfile.display()
    )?;
    writeln!(out, "complete\t{size}")?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    struct Fault {
        data: Cursor<Vec<u8>>,
        bad_from: u64,
        bad_to: u64,
        reads: Vec<(u64, u64)>,
    }
    impl Seek for Fault {
        fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
            self.data.seek(pos)
        }
    }
    impl Read for Fault {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let pos = self.data.position();
            self.reads.push((pos, buf.len() as u64));
            if pos < self.bad_to && pos + buf.len() as u64 > self.bad_from {
                return Err(io::Error::from_raw_os_error(if cfg!(windows) { 23 } else { 5 }));
            }
            self.data.read(buf)
        }
    }

    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("rainy-img-{}-{name}", std::process::id()))
    }

    #[test]
    fn mapfile_roundtrip_and_merge() {
        let mut map = MapFile::fresh(4096);
        map.mark(0, 1024, Status::Finished);
        map.mark(1024, 512, Status::Bad);
        map.mark(1536, 2560, Status::Finished);
        let parsed = MapFile::parse(&map.render()).unwrap();
        assert_eq!(parsed.ranges.len(), 3);
        assert_eq!(parsed.ranges[1].status, Status::Bad);
        assert_eq!(parsed.ranges[1].pos, 1024);
        assert_eq!(parsed.ranges[1].size, 512);
    }

    #[test]
    fn forward_imaging_matches_source() {
        let data: Vec<u8> = (0..8192).map(|i| (i % 199) as u8).collect();
        let dest_path = temp("fwd.img");
        let _ = std::fs::remove_file(&dest_path);
        let mut dest = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&dest_path)
            .unwrap();
        let mut map = MapFile::fresh(data.len() as u64);
        let mut src = Cursor::new(data.clone());
        copy_with_map(&mut src, &mut dest, data.len() as u64, 512, &mut map, &mut None).unwrap();
        drop(dest);
        assert_eq!(std::fs::read(&dest_path).unwrap(), data);
        assert!(map.ranges.iter().all(|r| r.status == Status::Finished));
        std::fs::remove_file(dest_path).unwrap();
    }

    #[test]
    fn bad_sector_zero_fill_and_resume_skips_bad() {
        let mut bytes = vec![7u8; 4096];
        bytes[1024..1536].fill(9);
        let dest_path = temp("bad.img");
        let _ = std::fs::remove_file(&dest_path);
        let mut dest = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&dest_path)
            .unwrap();
        let mut map = MapFile::fresh(4096);
        let mut src = Fault {
            data: Cursor::new(bytes.clone()),
            bad_from: 1024,
            bad_to: 1536,
            reads: Vec::new(),
        };
        let (_, bad) = copy_with_map(&mut src, &mut dest, 4096, 512, &mut map, &mut None).unwrap();
        assert!(bad >= 512);
        drop(dest);
        let out = std::fs::read(&dest_path).unwrap();
        assert_eq!(&out[..1024], &bytes[..1024]);
        assert!(out[1024..1536].iter().all(|&b| b == 0));
        assert_eq!(&out[1536..], &bytes[1536..]);
        assert!(map.ranges.iter().any(|r| r.status == Status::Bad));

        // Resume: finished and bad ranges must not be re-read.
        let mut dest = OpenOptions::new().read(true).write(true).open(&dest_path).unwrap();
        let mut src = Fault {
            data: Cursor::new(bytes.clone()),
            bad_from: 1024,
            bad_to: 1536,
            reads: Vec::new(),
        };
        copy_with_map(&mut src, &mut dest, 4096, 512, &mut map, &mut None).unwrap();
        assert!(
            src.reads.is_empty(),
            "resume re-read completed ranges: {:?}",
            src.reads
        );
        drop(dest);
        assert_eq!(std::fs::read(&dest_path).unwrap(), out);
        std::fs::remove_file(dest_path).unwrap();
    }

    #[test]
    fn parse_image_disk_args() {
        let args: Vec<_> = ["src.img", "dst.img", "--mapfile", "dst.map", "--sector", "4096"]
            .into_iter()
            .map(std::ffi::OsString::from)
            .collect();
        let plan = parse_args(&args).unwrap();
        assert_eq!(plan.source, "src.img");
        assert_eq!(plan.sector, Some(4096));
        assert_eq!(plan.mapfile, PathBuf::from("dst.map"));
    }
}
