//! Sequential read-only media scan. A gap terminates a signature stream.
use std::io::{self, Read, Seek, SeekFrom, Write};

fn bad() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "expected logical sector size 512 or 4096")
}
pub(crate) fn media_error(e: &io::Error) -> bool {
    #[cfg(windows)]
    { matches!(e.raw_os_error(), Some(23 | 27 | 30 | 1117)) }
    #[cfg(not(windows))]
    { e.raw_os_error() == Some(5) }
}

#[cfg(test)]
fn read_lab_extent(f:&mut (impl Read+Seek),size:u64,sector:usize,offset:u64,count:u64)->io::Result<Vec<u8>>{
    if !matches!(sector,512|4096) || size%sector as u64!=0 || count==0 || count>16*1024*1024 ||
        offset.checked_add(count).filter(|end|*end<=size).is_none(){return Err(bad());}
        let mut block=Block([0;65536]);
        let mut bytes=Vec::with_capacity(count as usize);
        let mut at=offset-offset%sector as u64;
        while at<offset+count {
            let n=(offset+count-at).min(65536).div_ceil(sector as u64) as usize*sector;
            if f.seek(SeekFrom::Start(at))?!=at || f.read(&mut block.0[..n])?!=n {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            let begin=offset.saturating_sub(at) as usize;
            let end=(offset+count-at).min(n as u64) as usize;
            bytes.extend_from_slice(&block.0[begin..end]);
            at+=n as u64;
        }
    Ok(bytes)
}

#[repr(align(4096))]
struct Block([u8; 65536]);

struct Stream<R> {
    input: R,
    block: Block,
    pos: u64,
    size: u64,
    sector: usize,
    gap: Option<(u64,usize)>,
    consecutive: usize,
    fallback_end: u64,
}

impl<R: Read + Seek> Stream<R> {
    fn fetch(&mut self, n: usize) -> io::Result<()> {
        if self.input.seek(SeekFrom::Start(self.pos))? != self.pos {
            return Err(io::Error::other("unexpected seek position"));
        }
        match self.input.read(&mut self.block.0[..n])? {
            count if count == n => Ok(()),
            _ => Err(io::Error::new(io::ErrorKind::UnexpectedEof, "short image read")),
        }
    }
}

impl<R: Read + Seek> Read for Stream<R> {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        if self.pos == self.size || self.gap.is_some() || dst.is_empty() { return Ok(0); }
        let mut n = (self.size-self.pos).min(self.block.0.len() as u64).min(dst.len() as u64) as usize;
        if self.pos < self.fallback_end { n = n.min(self.sector); }
        if let Err(e) = self.fetch(n) {
            if !media_error(&e) { return Err(e); }
            if n > self.sector {
                self.fallback_end = self.pos + n as u64;
                return self.read(dst);
            }
            // Exactly one additional attempt at sector granularity.
            if let Err(retry) = self.fetch(n) {
                if !media_error(&retry) { return Err(retry); }
                self.gap = Some((self.pos,n));
                self.pos += n as u64;
                self.consecutive += 1;
                return Ok(0);
            }
        }
        self.consecutive = 0;
        dst[..n].copy_from_slice(&self.block.0[..n]);
        self.pos += n as u64;
        Ok(n)
    }
}

fn scan<R: Read + Seek>(input: R, size: u64, sector: usize, out: &mut impl Write) -> io::Result<()> {
    if !matches!(sector,512|4096) { return Err(bad()); }
    let mut stream = Stream {input, size, sector, block: Block([0;65536]), pos:0,
        gap:None, consecutive:0, fallback_end:0};
    let mut failures = 0;
    let mut next = 0;
    writeln!(out,"size\t{size}")?;
    // Segments share state through the reader; no synthetic data bridges gaps.
    while stream.pos < size {
        let base = stream.pos;
        let mut reader = Progress { stream: &mut stream, next: &mut next };
        super::scan(&mut reader, |offset,kind| {
            writeln!(out,"found\t{}\t{kind}",base+offset)
        })?;
        if let Some((offset,len)) = stream.gap.take() {
            failures += 1;
            writeln!(out,"bad\t{offset}\t{len}")?;
            out.flush()?;
            if stream.consecutive >= 16 || failures >= 4096 {
                return Err(io::Error::other("read error threshold reached; scan incomplete"));
            }
        } else if stream.pos != size {
            return Err(io::Error::other("incomplete scan"));
        }
    }
    writeln!(out,"{}\t{size}\t{failures}",if failures==0 {"complete"} else {"partial"})?;
    out.flush()
}

struct Progress<'a,R> { stream: &'a mut Stream<R>, next: &'a mut u64 }
impl<R: Read+Seek> Read for Progress<'_,R> {
    fn read(&mut self, dst:&mut [u8]) -> io::Result<usize> {
        let n = self.stream.read(dst)?;
        if self.stream.pos >= *self.next {
            eprintln!("progress\t{}\t{}",self.stream.pos,self.stream.size);
            crate::progress::set_bytes(self.stream.pos);
            *self.next = self.stream.pos.saturating_add(64 << 20);
        }
        Ok(n)
    }
}

pub fn image(file: impl Read+Seek,size:u64,sector:usize,out:&mut impl Write)->io::Result<()> {
    scan(file,size,sector,out)
}

#[cfg(not(windows))]
pub fn info(_: u32) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported,"Windows only"))
}

#[cfg(windows)]
mod physical {
    use super::*;
    use std::{ffi::c_void,fs::{File,OpenOptions},os::windows::{fs::OpenOptionsExt,io::AsRawHandle}};
    #[link(name="kernel32")]
    extern "system" {
        fn DeviceIoControl(h:*mut c_void, code:u32, input:*const u8, len:u32,
            output:*mut u8, cap:u32, returned:*mut u32, overlapped:*mut c_void)->i32;
    }
    fn query(f:&File, code:u32, min:u32)->io::Result<[u8;1024]> {
        let mut buf=[0;1024];
        let mut got=0;
        // SAFETY: synchronous output-only query, owned buffer and live handle.
        let ok=unsafe{DeviceIoControl(f.as_raw_handle(),code,std::ptr::null(),0,
            buf.as_mut_ptr(),1024,&mut got,std::ptr::null_mut())};
        if ok==0 {return Err(io::Error::last_os_error());}
        if got<min {return Err(io::Error::other("short disk metadata"));}
        Ok(buf)
    }
    fn open(id:u32, read:bool)->io::Result<File>{
        if id>65535 {return Err(io::Error::other("invalid disk number"));}
        OpenOptions::new().access_mode(if read {0x80000000} else {0}).share_mode(3)
            .open(format!(r"\\.\PhysicalDrive{id}"))
    }
    fn geometry(f:&File)->io::Result<(u64,usize,u64)> {
        let geo=query(f,0x700a0,32)?; // IOCTL_DISK_GET_DRIVE_GEOMETRY_EX
        let sector=u32::from_le_bytes(geo[20..24].try_into().unwrap()) as usize;
        let size=u64::from_le_bytes(geo[24..32].try_into().unwrap());
        if !matches!(sector,512|4096) || size==0 || size>i64::MAX as u64 || size%sector as u64!=0 {
            return Err(bad());
        }
        let attrs=query(f,0x700f0,16)?; // IOCTL_DISK_GET_DISK_ATTRIBUTES
        Ok((size,sector,u64::from_le_bytes(attrs[8..16].try_into().unwrap())))
    }
    pub fn info(id:u32)->io::Result<()> {
        let (size,sector,flags)=geometry(&open(id,false)?)?;
        println!("disk\t{id}\t{size}\t{sector}\t{}\t{}",flags&1!=0,flags&2!=0);
        Ok(())
    }
    #[cfg(all(test,target_pointer_width="64"))]
    #[test]
    #[ignore = "offline read-only authorized lab disk and dedicated output drive required"]
    fn lab_recover_known_extent()->io::Result<()> {
        let arg=|k|std::env::var(k).map_err(|_|io::Error::other("missing lab parameter"));
        let id=arg("RAINY_LAB_DISK")?.parse::<u32>().map_err(|_|bad())?;
        let offset=arg("RAINY_LAB_OFFSET")?.parse::<u64>().map_err(|_|bad())?;
        let count=arg("RAINY_LAB_BYTES")?.parse::<u64>().map_err(|_|bad())?;
        let expected=arg("RAINY_LAB_SIZE")?.parse::<u64>().map_err(|_|bad())?;
        let drive=arg("RAINY_LAB_DEST")?;
        let kind=arg("RAINY_LAB_KIND")?;
        let mut f=open(id,true)?;
        let (size,sector,flags)=geometry(&f)?;
        if size!=expected || flags&3!=3 || count==0 || count>16*1024*1024 ||
            offset.checked_add(count).filter(|end|*end<=size).is_none(){return Err(bad());}
        let bytes=read_lab_extent(&mut f,size,sector,offset,count)?;
        if geometry(&f)?!=(size,sector,flags){return Err(bad());}
        crate::export::win::lab_publish(id,&drive,offset,bytes,&kind)
    }

    // No production raw acquisition until independent safety acceptance.
    #[cfg(test)]
    #[test]
    #[ignore = "manual lab only: authorized offline read-only sacrificial device"]
    fn independent_read_only_lab_scan() {
        let id=std::env::var("RAINY_LAB_DISK").unwrap().parse::<u32>().unwrap();
        let f=open(id,true).unwrap();
        let (size,sector,flags)=geometry(&f).unwrap();
        assert_eq!(flags&3,3);
        scan(f,size.min(8<<20),sector,&mut io::stdout().lock()).unwrap();
    }
}
#[cfg(windows)]
pub use physical::info;

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    struct Fault { bytes:Cursor<Vec<u8>>, from:u64, end:u64, attempts:usize, once:bool }
    impl Seek for Fault {
        fn seek(&mut self,pos:SeekFrom)->io::Result<u64>{ self.bytes.seek(pos) }
    }
    impl Read for Fault {
        fn read(&mut self,b:&mut[u8])->io::Result<usize>{
            let pos=self.bytes.position();
            if pos < self.end && pos+b.len() as u64>self.from {
                self.attempts+=1;
                if !self.once || self.attempts<=2 {
                    return Err(io::Error::from_raw_os_error(if cfg!(windows){23}else{5}));
                }
            }
            self.bytes.read(b)
        }
    }
    #[test]
    fn missing_sector_is_not_filled_or_joined(){
        for n in [512usize,4096] {
            let mut data=vec![0;n*4];
            data[..5].copy_from_slice(b"%PDF-");
            data[n-2..n].copy_from_slice(b"%P");
            data[n*2..n*2+3].copy_from_slice(b"DF-");
            data[n*3..n*3+5].copy_from_slice(b"%PDF-");
            let mut f=Fault{bytes:Cursor::new(data),from:n as u64,end:2*n as u64,attempts:0,once:false};
            let mut out=Vec::new();
            scan(&mut f,4*n as u64,n,&mut out).unwrap();
            let s=String::from_utf8(out).unwrap();
            assert_eq!(s.matches("\tPDF\n").count(),2);
            assert!(s.contains(&format!("bad\t{n}\t{n}\n")));
            assert!(s.contains(&format!("found\t{}\tPDF",n*3)));
            assert!(s.contains("partial\t"));
            assert_eq!(f.attempts,3);
        }
    }
    #[test]
    fn cached_raw_reader_isolates_one_bad_sector() {
        for n in [512usize, 4096] {
            let mut data = vec![0; n * 12];
            for sector in [0, 4, 6, 11] {
                data[sector*n..sector*n+5].copy_from_slice(b"%PDF-");
            }
            let fault = Fault { bytes: Cursor::new(data), from: 5*n as u64,
                end: 6*n as u64, attempts: 0, once: false };
            let size = 12*n as u64;
            let mut source = crate::source::AlignedReader::new(fault, size, n).unwrap();
            let mut out = Vec::new();
            scan(&mut source, size, n, &mut out).unwrap();
            let result = String::from_utf8(out).unwrap();
            assert_eq!(result.matches("bad\t").count(), 1, "{result}");
            assert!(result.contains(&format!("bad\t{}\t{n}\n", n*5)));
            assert_eq!(result.matches("\tPDF\n").count(), 4);
            assert!(source.inner_mut().attempts <= 4);
        }
    }

    #[test]
    fn lab_unaligned_extent_8tb(){
        let size=8_000_000_000_000u64;
        struct Device(u64,u64);
        impl Seek for Device {
            fn seek(&mut self,pos:SeekFrom)->io::Result<u64>{
                let SeekFrom::Start(n)=pos else {return Err(bad());};
                assert_eq!(n%self.1,0);
                self.0=n;Ok(n)
            }
        }
        impl Read for Device {
            fn read(&mut self,out:&mut[u8])->io::Result<usize>{
                assert_eq!(out.len() as u64%self.1,0);
                assert!(self.0+out.len() as u64<=8_000_000_000_000);
                for (i,v) in out.iter_mut().enumerate(){*v=((self.0+i as u64)%251) as u8;}
                self.0+=out.len() as u64;
                Ok(out.len())
            }
        }
        for sector in [512,4096] {
            let mut dev=Device(0,sector as u64);
            for n in [1,65535,65536,65537,131091] {
                let start=size-n-7;
                let bytes=read_lab_extent(&mut dev,size,sector,start,n).unwrap();
                assert_eq!(bytes,(start..start+n).map(|v|(v%251) as u8).collect::<Vec<_>>());
            }
            assert!(read_lab_extent(&mut dev,size,sector,size-1,2).is_err());
            assert!(read_lab_extent(&mut dev,size,sector,u64::MAX,2).is_err());
            assert!(read_lab_extent(&mut Cursor::new([0;16]),size,sector,0,1).is_err());
        }
    }
    #[test]
    fn simulated_8tb_tail_fault(){
        let size=8_000_000_000_000u64;
        for sector in [512usize,4096] {
            let start=size-2*sector as u64;
            let input=Fault{bytes:Cursor::new(vec![]),from:start,end:start+sector as u64,attempts:0,once:false};
            let mut stream=Stream{input,block:Block([0;65536]),pos:start,size,sector,gap:None,consecutive:0,fallback_end:0};
            assert_eq!(stream.read(&mut [0;8192]).unwrap(),0);
            assert_eq!(stream.gap,Some((start,sector)));
            assert_eq!(stream.input.attempts,3);
            assert_eq!(stream.pos,size-sector as u64);
        }
    }
    #[test]
    fn transient_and_persistent_errors(){
        let mut f=Fault{bytes:Cursor::new(vec![0;65536]),from:0,end:65536,attempts:0,once:true};
        let mut out=Vec::new();
        scan(&mut f,65536,512,&mut out).unwrap();
        assert!(String::from_utf8(out).unwrap().contains("complete\t"));
        f.once=false;
        let mut log=Vec::new();
        assert!(scan(&mut f,65536,512,&mut log).is_err());
        assert_eq!(String::from_utf8(log).unwrap().matches("bad\t").count(),16);
        assert!(scan(Cursor::new(vec![0;50]),512,512,&mut Vec::new()).is_err());
    }
}
