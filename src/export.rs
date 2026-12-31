//! A candidate is checked with bounded buffers, then published on a different physical disk.
use crate::source::BlockSource;
use std::{fs::File, io::{self, Write}};

#[cfg(not(all(windows, target_pointer_width = "64")))]
pub fn run(_: BlockSource, _: &str, _: u64, _: &str, _: &mut impl Write) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "export requires Windows x64 volume checks"))
}

#[cfg(not(all(windows, target_pointer_width = "64")))]
#[allow(dead_code)]
pub fn recovered(_: BlockSource, _: crate::fs_recover::Recovered<BlockSource>, _: &str, _: &mut impl Write) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "export requires Windows x64 volume checks"))
}

#[cfg(not(all(windows, target_pointer_width = "64")))]
#[allow(dead_code)]
pub fn repaired_bytes(_: File, _: &str, _: Vec<u8>, _: &str, _: &mut impl Write) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "export requires Windows x64 volume checks"))
}

const EXPLICIT_LIMIT: u64 = 4 * 1024 * 1024 * 1024;

pub fn candidate(source: &mut (impl io::Read + io::Seek), kind: &str, offset: u64) -> io::Result<u64> {
    let size = source.seek(io::SeekFrom::End(0))?;
    let mut reader = io::BufReader::with_capacity(65536, source);
    let (status, length) = super::inspect_with_budget(&mut reader, size, offset, kind, EXPLICIT_LIMIT)?;
    if status != "extent-checked" || length == 0 || length > EXPLICIT_LIMIT {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "boundary unverified or over 4 GiB"));
    }
    Ok(length)
}

#[cfg(any(test, all(windows, target_pointer_width = "64")))]
fn compare(source: &mut (impl io::Read + io::Seek), offset: u64,
           target: &mut (impl io::Read + io::Seek), length: u64) -> io::Result<()> {
    use io::SeekFrom;
    if target.seek(SeekFrom::End(0))? != length {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "output size mismatch"));
    }
    target.seek(SeekFrom::Start(0))?;
    source.seek(SeekFrom::Start(offset))?;
    let mut a = vec![0; 65536];
    let mut b = vec![0; 65536];
    let mut remaining = length;
    while remaining > 0 {
        let n = remaining.min(a.len() as u64) as usize;
        source.read_exact(&mut a[..n])?;
        target.read_exact(&mut b[..n])?;
        if a[..n] != b[..n] {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "output byte mismatch"));
        }
        remaining -= n as u64;
    }
    Ok(())
}

#[cfg(all(windows, target_pointer_width = "64"))]
pub use win::{run,run_pinned,assembled,recovered,repaired_bytes,session};

#[cfg(not(any(test,all(windows,target_pointer_width="64"))))]
#[derive(Default)]
pub struct BatchTarget;

#[cfg(any(test,all(windows,target_pointer_width="64")))]
#[derive(Default)]
pub struct BatchTarget(Option<(String,u32,u32)>);
#[cfg(any(test,all(windows,target_pointer_width="64")))]
impl BatchTarget {
    fn check(&mut self, guid:&str, source:u32, target:u32) -> io::Result<()> {
        let current=(guid.to_owned(),source,target);
        if source==target || self.0.get_or_insert_with(||current.clone())!=&current {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied,"unsafe or changed disk mapping"));
        }
        Ok(())
    }
}

#[test]
fn reject_batch_remapping() {
    let mut pin=BatchTarget::default();
    pin.check("A",1,2).unwrap();
    pin.check("A",1,2).unwrap();
    for args in [("B",1,2),("A",1,3),("A",3,2),("A",1,1)] {
        assert!(pin.check(args.0,args.1,args.2).is_err());
    }
}

#[cfg(not(all(windows, target_pointer_width = "64")))]
pub fn run_pinned(file:BlockSource,kind:&str,offset:u64,drive:&str,out:&mut impl Write,_:&mut BatchTarget)->io::Result<()> {
    run(file,kind,offset,drive,out)
}

#[cfg(all(windows, target_pointer_width = "64"))]
pub(crate) mod win {
    use super::*;
    use std::{
        ffi::c_void, fs::OpenOptions,
        os::windows::{fs::OpenOptionsExt, io::AsRawHandle}, ptr,
    };

    #[link(name = "kernel32")]
    extern "system" {
        fn GetFinalPathNameByHandleW(h: *mut c_void, buf: *mut u16, cap: u32, flags: u32) -> u32;
        fn DeviceIoControl(h: *mut c_void, code: u32, input: *const u8, input_len: u32,
            output: *mut u8, output_len: u32, returned: *mut u32, overlapped: *mut c_void) -> i32;
        fn SetFileInformationByHandle(h: *mut c_void, class: u32, info: *const u8, len: u32) -> i32;
    }
    fn denied() -> io::Error {
        io::Error::new(io::ErrorKind::PermissionDenied, "cannot establish separate basic physical disks")
    }

    // Resolve the opened handle, including junctions. Pin all subsequent paths
    // to the volume GUID rather than resolving a drive letter again.
    fn volume(file: &File, root_only: bool) -> io::Result<String> {
        let mut buf = vec![0u16; 32768];
        // SAFETY: the live file owns the handle and buf holds cap UTF-16 units.
        let n = unsafe { GetFinalPathNameByHandleW(file.as_raw_handle(), buf.as_mut_ptr(), buf.len() as u32, 1) } as usize;
        if n == 0 || n >= buf.len() { return Err(denied()); }
        let end = buf[..n].iter().position(|&v| v == b'}' as u16).ok_or_else(denied)? + 1;
        let guid = String::from_utf16(&buf[..end]).map_err(|_| denied())?;
        if !guid.starts_with(r"\\?\Volume{") || guid.len()!=48 ||
            buf.get(end)!=Some(&(b'\\' as u16)) || (root_only && n != end+1) { return Err(denied()); }
        Ok(guid)
    }

    fn query(file: &File, code: u32, input: &[u8], output: &mut [u8]) -> io::Result<usize> {
        let mut bytes = 0;
        // SAFETY: both slices remain live for this synchronous metadata query.
        let ok = unsafe { DeviceIoControl(file.as_raw_handle(), code,
            if input.is_empty() { ptr::null() } else { input.as_ptr() }, input.len() as u32,
            output.as_mut_ptr(), output.len() as u32, &mut bytes, ptr::null_mut()) };
        if ok == 0 { return Err(io::Error::last_os_error()); }
        Ok(bytes as usize)
    }
    fn number(b: &[u8], i: usize) -> u32 {
        u32::from_le_bytes(b[i..i+4].try_into().unwrap())
    }
    fn disk(guid: &str) -> io::Result<u32> {
        let open = |p: &str| OpenOptions::new().access_mode(0).share_mode(3).open(p);
        let v = open(guid)?;
        let mut extents = [0; 32];
        // IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS, one DISK_EXTENT on x64.
        if query(&v, 0x0056_0000, &[], &mut extents)? != 32 || number(&extents,0)!=1 {
            return Err(denied());
        }
        let id = number(&extents,8);
        let physical = open(&format!(r"\\.\PhysicalDrive{id}"))?;
        let mut descriptor = [0; 4096];
        // IOCTL_STORAGE_QUERY_PROPERTY, StorageDeviceProperty, standard query.
        let n = query(&physical, 0x002d_1400, &[0;12], &mut descriptor)?;
        // ATA, USB, SATA, SD, MMC, NVMe only. Reject virtual and pooled disks.
        if n < 36 || number(&descriptor,4) < 36 ||
            !matches!(number(&descriptor,28), 3 | 7 | 11 | 12 | 13 | 17) { return Err(denied()); }
        Ok(id)
    }

    pub(crate) fn source_file_disks(file: &File) -> io::Result<Vec<u32>> {
        let guid = volume(file, false)?;
        Ok(vec![disk(&guid)?])
    }

    fn source_mapping(source: &BlockSource) -> io::Result<(Option<String>, Vec<u32>)> {
        if source.is_device() {
            let ids = source.source_disk_numbers()?;
            if ids.is_empty() {
                return Err(denied());
            }
            return Ok((None, ids));
        }
        let guid = volume(source.as_file(), false)?;
        Ok((Some(guid.clone()), vec![disk(&guid)?]))
    }

    fn reject_overlap(src_guid: &Option<String>, src_ids: &[u32], dst_guid: &str, dst_id: u32) -> io::Result<()> {
        if src_guid.as_ref().is_some_and(|g| g.eq_ignore_ascii_case(dst_guid)) {
            return Err(denied());
        }
        if src_ids.iter().any(|&id| id == dst_id) {
            return Err(denied());
        }
        Ok(())
    }

    fn publish(path: &str, source: &mut (impl io::Read + io::Seek), offset: u64, length: u64, kind: &str) -> io::Result<()> {
        if std::path::Path::new(path).try_exists()? {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists,"destination exists"));
        }
        // DELETE access for handle-based rename. Exclusive creation never
        // follows an existing leaf. Failures leave only a .partial file.
        let mut target = OpenOptions::new().access_mode(0xc0010000).share_mode(0)
            .create_new(true).write(true).open(format!("{path}.partial"))?;
        let size = source.seek(io::SeekFrom::End(0))?;
        rainy_recover::recovery::copy_extent(source, &mut target, size, offset, length)?;
        target.sync_all()?;
        compare(source, offset, &mut target, length)?;
        if candidate(&mut target, kind, 0)? != length {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "output boundary changed"));
        }
        // FILE_RENAME_INFO x64: flags=0 (never replace), root=NULL, byte
        // length at offset 16 and UTF-16 filename at offset 20.
        let name: Vec<u16> = path.encode_utf16().collect();
        let len = name.len()*2;
        let mut info = vec![0u64; (24+len).div_ceil(8)];
        // SAFETY: aligned, initialized allocation with room for header and name.
        unsafe {
            let p = info.as_mut_ptr().cast::<u8>();
            p.add(16).cast::<u32>().write(len as u32);
            ptr::copy_nonoverlapping(name.as_ptr(), p.add(20).cast::<u16>(), name.len());
            if SetFileInformationByHandle(target.as_raw_handle(), 3, p, (24+len) as u32) == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }

    pub fn run(source: BlockSource, kind: &str, offset: u64, drive: &str, out: &mut impl Write) -> io::Result<()> {
        run_pinned(source,kind,offset,drive,out,&mut super::BatchTarget::default())
    }

    #[cfg(test)]
    pub(crate) fn lab_publish(id:u32,drive:&str,start:u64,bytes:Vec<u8>,kind:&str)->io::Result<()> {
        if drive.len()!=2 || !drive.as_bytes()[0].is_ascii_alphabetic() || !drive.ends_with(':') ||
            !crate::exportable(kind) {return Err(denied());}
        let root=OpenOptions::new().access_mode(0).custom_flags(0x02000000).open(format!("{drive}\\"))?;
        let dst=volume(&root,true)?;
        if disk(&dst)?==id {return Err(denied());}
        let mut reader=io::Cursor::new(bytes);
        let length=candidate(&mut reader,kind,0)?;
        let path=format!(r"{dst}\Rainy-lab-{id}-{start:016X}.{}",kind.to_ascii_lowercase());
        publish(&path,&mut reader,0,length,kind)
    }

    pub fn session(source:&BlockSource,drive:&str,rows:&[(String,u64)],resume:Option<&str>,pin:&mut BatchTarget,out:&mut impl Write)->io::Result<()> {
        use std::os::windows::{fs::MetadataExt, io::AsRawHandle};
        let root=OpenOptions::new().access_mode(0).custom_flags(0x02000000).open(format!("{drive}\\"))?;
        let dst=volume(&root,true)?;
        let (src_guid, src_ids)=source_mapping(source)?;
        let dst_id=disk(&dst)?;
        reject_overlap(&src_guid,&src_ids,&dst,dst_id)?;
        pin.check(&dst,src_ids[0],dst_id)?;
        let (path_id, stamp) = if source.is_device() {
            let path_id=source.open_path().bytes().fold(14695981039346656037u64,|a,v|(a^u64::from(v)).wrapping_mul(1099511628211));
            (path_id, 0u64)
        } else {
            let meta=source.as_file().metadata()?;
            let mut name=vec![0u16;32768];
            let n=unsafe{GetFinalPathNameByHandleW(source.as_file().as_raw_handle(),name.as_mut_ptr(),32768,1)} as usize;
            if n==0 || n>=name.len(){return Err(denied());}
            // Identity hint, not authentication. Avoid recording the original pathname.
            let path_id=name[..n].iter().fold(14695981039346656037u64,|a,v|(a^u64::from(*v)).wrapping_mul(1099511628211));
            (path_id, meta.last_write_time())
        };
        let identity=format!("{path_id:016X} {} {stamp} {dst}", source.len());
        let header=crate::batch::session_header(&identity,rows);
        if let Some(h)=resume {
            if h!=header && h!=format!("RAINY1 {identity} {}",rows.len()){return Err(denied());}
            return Ok(());
        }
        let stamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|_|denied())?.as_nanos();
        let path=format!(r"{dst}\Rainy-{stamp}.rrsession");
        let mut file=OpenOptions::new().write(true).create_new(true).share_mode(0).open(&path)?;
        writeln!(file,"{header}")?;
        for (kind,offset) in rows {writeln!(file,"{kind} {offset}")?;}
        file.sync_all()?;
        writeln!(out,"session\t{path}")?;
        out.flush()
    }

    pub fn repaired_bytes(source:File,kind:&str,bytes:Vec<u8>,drive:&str,out:&mut impl Write)->io::Result<()> {
        let root=OpenOptions::new().access_mode(0).custom_flags(0x02000000).open(format!("{drive}\\"))?;
        let src=volume(&source,false)?;
        let dst=volume(&root,true)?;
        if src.eq_ignore_ascii_case(&dst) || disk(&src)?==disk(&dst)? {return Err(denied());}
        let ext=rainy_recover::carve::extension(kind);
        let stamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|_|denied())?.as_nanos();
        let path=format!(r"{dst}\Rainy-repaired-{stamp}.{ext}");
        let len=bytes.len() as u64;
        let mut reader=io::Cursor::new(bytes);
        publish_stream(&path,&mut reader,len)?;
        writeln!(out,"repaired-candidate\t{path}\t{len}")
    }

    // Different deleted directories often contain the same file name.
    // Pick a free leaf, then publish with CREATE_NEW and a no-replace rename.
    fn free_leaf(dir: &str, name: &str) -> io::Result<String> {
        let (stem, ext) = match name.rfind('.') {
            Some(at) => name.split_at(at),
            None => (name, ""),
        };
        for i in 0..=4096 {
            let suffix = if i == 0 { String::new() } else { format!(" ({i})") };
            let path = format!(r"{dir}\Rainy-{stem}{suffix}{ext}");
            if !std::path::Path::new(&path).try_exists()? &&
               !std::path::Path::new(&format!("{path}.partial")).try_exists()? {
                return Ok(path);
            }
        }
        Err(io::ErrorKind::AlreadyExists.into())
    }

    pub fn recovered(source:BlockSource,mut recovered:crate::fs_recover::Recovered<BlockSource>,drive:&str,out:&mut impl Write)->io::Result<()> {
        let root=OpenOptions::new().access_mode(0).custom_flags(0x02000000).open(format!("{drive}\\"))?;
        let dst=volume(&root,true)?;
        let (src_guid, src_ids)=source_mapping(&source)?;
        reject_overlap(&src_guid,&src_ids,&dst,disk(&dst)?)?;
        if !recovered.complete {return Err(io::Error::new(io::ErrorKind::InvalidData,"partial recovery is not exported"));}
        let name=crate::payload::safe_name(&recovered.name);
        if recovered.integrity == "allocated" {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "clusters already reallocated"));
        }
        let path = free_leaf(&dst, &name)?;
        let len=recovered.size;
        publish_stream(&path,&mut recovered.payload,len)?;
        writeln!(out,"recovered-candidate\t{path}\t{len}\tintegrity={}",recovered.integrity)
    }

    fn publish_stream(path:&str,source:&mut (impl io::Read+io::Seek),length:u64)->io::Result<()> {
        if std::path::Path::new(path).try_exists()? {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists,"destination exists"));
        }
        let mut target=OpenOptions::new().access_mode(0xc0010000).share_mode(0)
            .create_new(true).write(true).open(format!("{path}.partial"))?;
        use io::{Read, Seek};
        source.seek(io::SeekFrom::Start(0))?;
        let mut left=length;
        let mut buf=vec![0u8;65536];
        while left>0 {
            let n=left.min(buf.len() as u64) as usize;
            source.read_exact(&mut buf[..n])?;
            target.write_all(&buf[..n])?;
            left-=n as u64;
        }
        target.sync_all()?;
        source.seek(io::SeekFrom::Start(0))?;
        target.seek(io::SeekFrom::Start(0))?;
        let mut a=vec![0u8;65536];
        let mut b=vec![0u8;65536];
        let mut remaining=length;
        while remaining>0 {
            let n=remaining.min(a.len() as u64) as usize;
            source.read_exact(&mut a[..n])?;
            target.read_exact(&mut b[..n])?;
            if a[..n]!=b[..n] {return Err(io::Error::new(io::ErrorKind::InvalidData,"output byte mismatch"));}
            remaining-=n as u64;
        }
        let name: Vec<u16> = path.encode_utf16().collect();
        let len = name.len()*2;
        let mut info = vec![0u64; (24+len).div_ceil(8)];
        unsafe {
            let p = info.as_mut_ptr().cast::<u8>();
            p.add(16).cast::<u32>().write(len as u32);
            ptr::copy_nonoverlapping(name.as_ptr(), p.add(20).cast::<u16>(), name.len());
            if SetFileInformationByHandle(target.as_raw_handle(), 3, p, (24+len) as u32) == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }

    pub fn assembled(source:BlockSource,mut chain:crate::fragments::Chain<BlockSource>,kind:&str,map:&str,drive:&str,out:&mut impl Write)->io::Result<()> {
        let root=OpenOptions::new().access_mode(0).custom_flags(0x02000000).open(format!("{drive}\\"))?;
        let dst=volume(&root,true)?;
        let (src_guid, src_ids)=source_mapping(&source)?;
        reject_overlap(&src_guid,&src_ids,&dst,disk(&dst)?)?;
        let first=map.split(':').next().unwrap().parse::<u64>().map_err(|_|denied())?;
        let path = free_leaf(&dst, &format!("parts-{first:016X}.{}",kind.to_ascii_lowercase()))?;
        let len=chain.len;
        publish(&path,&mut chain,0,len,kind)?;
        writeln!(out,"assembled-candidate\t{path}\t{len}")
    }

    pub fn run_pinned(mut source: BlockSource, kind: &str, offset: u64, drive: &str, out: &mut impl Write, pin:&mut super::BatchTarget) -> io::Result<()> {
        let root = OpenOptions::new().access_mode(0).custom_flags(0x02000000)
            .open(format!("{drive}\\"))?;
        let dst = volume(&root,true)?;
        let (src_guid, src_ids) = source_mapping(&source)?;
        let dst_id = disk(&dst)?;
        reject_overlap(&src_guid, &src_ids, &dst, dst_id)?;
        let length = candidate(&mut source,kind,offset)?;
        pin.check(&dst,src_ids[0],dst_id)?;
        let name = format!("Rainy-{offset:016X}.{}", kind.to_ascii_lowercase());
        let path = format!(r"{dst}\{name}");
        // Replaying an identical selection reuses only byte-identical completed files.
        if std::path::Path::new(&path).try_exists()? {
            use std::os::windows::fs::MetadataExt;
            let mut existing=OpenOptions::new().read(true).share_mode(1)
                .custom_flags(0x00200000).open(&path)?;
            let meta=existing.metadata()?;
            if !meta.is_file() || meta.file_attributes() & 0x400 != 0 || volume(&existing,false)?!=dst {
                return Err(denied());
            }
            compare(&mut source,offset,&mut existing,length).map_err(|e|
                if e.kind()==io::ErrorKind::InvalidData {io::Error::from(io::ErrorKind::AlreadyExists)} else {e})?;
            writeln!(out,"reused\t{offset}\t{kind}")?;
        } else {
            publish(&path,&mut source,offset,length,kind)?;
        }
        writeln!(out, "exported-candidate\t{path}\t{}\tdisk={dst_id}",length)
    }

    // The runner has virtual storage only. Test the real file writers with
    // generated data in a private directory, without adding a runtime bypass.
    #[cfg(test)]
    mod exfat_fixture {
        include!("../tests/support/exfat.rs");
    }

    #[test]
    fn recover_deleted_exfat_and_fragmented_jpeg_to_disk() -> io::Result<()> {
        use std::fs;
        let dir = std::env::temp_dir().join(format!("rainy-byte-test-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let path = dir.join("sample.img");
        let original: Vec<u8> = (0..3289).map(|n| (n * 37) as u8).collect();
        let mut image = exfat_fixture::deleted_album(&original);
        image[36*512..36*512+12].copy_from_slice(&super::JPEG[..12]);
        image[34*512..34*512+16].copy_from_slice(&super::JPEG[12..]);
        fs::write(&path, &image)?;
        let size = image.len() as u64;
        {
            let src = BlockSource::open(&path, false)?;
            let mut file = crate::fs_recover::exfat(src, 0, size, 4)?;
            assert!(file.complete);
            assert_eq!(file.name, "shot.JPG");
            let dest = dir.join(&file.name);
            let out = dest.to_str().unwrap();
            publish_stream(out, &mut file.payload, file.size)?;
            assert_eq!(publish_stream(out, &mut file.payload, file.size).unwrap_err().kind(),
                       io::ErrorKind::AlreadyExists);
            assert_eq!(fs::read(dest)?, original);
        }
        {
            let src = BlockSource::open(&path, false)?;
            let mut chain = crate::fragments::Chain::new(src, size, "18432:12,17408:16")?;
            let count = candidate(&mut chain, "JPEG", 0)?;
            assert_eq!(count, chain.len);
            let dest = dir.join("split.jpg");
            publish(dest.to_str().unwrap(), &mut chain, 0, count, "JPEG")?;
            assert_eq!(fs::read(dest)?, super::JPEG);
        }
        assert_eq!(fs::read(&path)?, image);
        assert_eq!(fs::read_dir(&dir)?.count(), 3);
        fs::remove_dir_all(dir)
    }

    #[cfg(test)]
    mod ntfs_fixture {
        include!("../tests/support/ntfs.rs");
    }

    #[test]
    fn write_and_reread_deleted_ntfs_resident_nonresident_and_attribute_list() -> io::Result<()> {
        use std::fs;
        let dir = std::env::temp_dir().join(format!("rainy-ntfs-output-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let path = dir.join("deleted.img");
        let image = ntfs_fixture::build_ntfs();
        fs::write(&path, &image)?;
        for (record, name, expected) in [
            (7, "note.TXT", &b"hello"[..]),
            (8, "blob.BIN", &b"0123456789abcdefghij"[..]),
            (9, "list.DAT", &b"ATTRLISTDATA"[..]),
        ] {
            let src = BlockSource::open(&path, true)?;
            let mut file = crate::fs_recover::ntfs(src, 0, image.len() as u64, record)?;
            assert!(file.complete);
            assert_eq!(file.name, name);
            let dest = dir.join(format!("Rainy-{}", crate::payload::safe_name(&file.name)));
            publish_stream(dest.to_str().unwrap(), &mut file.payload, file.size)?;
            assert_eq!(fs::read(&dest)?, expected);
        }
        assert_eq!(fs::read(&path)?, image);
        assert_eq!(fs::read_dir(&dir)?.count(), 4);
        fs::remove_dir_all(dir)
    }

    #[test]
    fn windows_publication_preserves_name_collisions() -> io::Result<()> {
        use std::fs;
        let dir = std::env::temp_dir().join(format!("rainy-duplicates-{}", std::process::id()));
        fs::create_dir(&dir)?;
        fs::write(dir.join("Rainy-Зураг.png"), b"first")?;
        fs::write(dir.join("Rainy-Зураг (1).png.partial"), b"previous")?;
        let path = free_leaf(dir.to_str().unwrap(), "Зураг.png")?;
        assert!(path.ends_with("Rainy-Зураг (2).png"));
        publish_stream(&path, &mut io::Cursor::new(b"second"), 6)?;
        assert_eq!(fs::read(&path)?, b"second");
        assert_eq!(fs::read(dir.join("Rainy-Зураг.png"))?, b"first");
        assert_eq!(fs::read(dir.join("Rainy-Зураг (1).png.partial"))?, b"previous");
        fs::remove_dir_all(dir)?;

        // The packaging job also supplies the generated, unmounted FAT image.
        // No production export policy is relaxed. The only target is a new
        // test directory, reached by GUID like a real Windows publication.
        if let Some(sample) = std::env::var_os("RAINY_DELETED_SAMPLE") {
            let mut file = BlockSource::open(&sample, true)?;
            let len = file.len();
            assert_eq!(len, 70_000 * 512);
            let mut listing = Vec::new();
            crate::fat_index::list(&mut file, len, Some("PNG"), &mut listing)?;
            let rows = String::from_utf8(listing).unwrap();
            let row = rows.lines().find(|s| s.starts_with("PNG\t")).unwrap();
            let entry = row.split('\t').nth(4).unwrap().parse().unwrap();
            let (kind, map) = crate::fat_index::chain(&mut file, len, entry)?;
            assert_eq!(kind, "PNG");
            let mut chain = crate::fragments::Chain::from_fat(file, len, &map)?;
            let size = candidate(&mut chain, kind, 0)?;
            assert_eq!(size, chain.len);
            let bytes = include_bytes!("../desktop/Assets/RainDisk.ico");
            let p = 6 + 16 * (u16::from_le_bytes([bytes[4],bytes[5]]) as usize - 1);
            let start = number(bytes, p+12) as usize;
            let expected = &bytes[start..start + number(bytes, p+8) as usize];
            assert_eq!(size, expected.len() as u64);
            let work = std::env::temp_dir().join(format!("rainy-real-output-{}", std::process::id()));
            fs::create_dir(&work)?;
            let folder = OpenOptions::new().access_mode(0).custom_flags(0x02000000).open(&work)?;
            let guid = volume(&folder, false)?;
            let relative: std::path::PathBuf = work.components().skip(2).collect();
            let name = format!(r"{guid}\{}\Rainy-restored.png",relative.display());
            publish(&name, &mut chain, 0, size, kind)?;
            assert_eq!(fs::read(work.join("Rainy-restored.png"))?, expected);
            assert_eq!(fs::read_dir(&work)?.count(), 1);
            eprintln!("Rainy sample - verified on-disk PNG via volume GUID, {size} bytes");
            drop(folder);
            fs::remove_dir_all(work)?;
        }
        Ok(())
    }

    #[test]
    fn same_drive_refused_before_publish() {
        let exe = std::env::current_exe().unwrap();
        let src = crate::source::BlockSource::open(&exe, false).unwrap();
        let v = volume(src.as_file(),false).unwrap();
        let root = OpenOptions::new().access_mode(0).custom_flags(0x02000000)
            .open(format!("{v}\\")).unwrap();
        assert_eq!(volume(&root,true).unwrap(),v);
        let drive = match exe.components().next().unwrap() {
            std::path::Component::Prefix(p) => match p.kind() {
                std::path::Prefix::Disk(c) | std::path::Prefix::VerbatimDisk(c) => format!("{}:",c as char),
                _ => panic!("expected drive"),
            },
            _ => panic!("expected drive"),
        };
        let e = run(src,"JPEG",0,&drive,&mut io::sink()).unwrap_err();
        assert_eq!(e.kind(),io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn publish_verifies_and_never_replaces() {
        let path = std::env::temp_dir().join(format!("rainy-publish-{}.bin",std::process::id()));
        let p = path.to_str().unwrap();
        let mut source = io::Cursor::new(super::JPEG);
        let n = candidate(&mut source, "JPEG", 0).unwrap();
        publish(p, &mut source, 0, n, "JPEG").unwrap();
        assert!(publish(p, &mut source, 0, n, "JPEG").is_err());
        assert_eq!(std::fs::read(&path).unwrap(),super::JPEG);
        std::fs::remove_file(path).unwrap();
    }
}

#[cfg(test)]
const JPEG: &[u8] = &[255,216,255,192,0,11,8,0,1,0,1,1,1,17,0,255,218,0,8,1,1,0,0,63,0,42,255,217];

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    #[test]
    fn split_jpeg_reassembles_exactly(){
        let mut image=JPEG[12..].to_vec();
        image.extend_from_slice(b"gap!");
        image.extend_from_slice(&JPEG[..12]);
        let mut chain=crate::fragments::Chain::new(Cursor::new(image),32,"20:12,0:16").unwrap();
        assert_eq!(candidate(&mut chain,"JPEG",0).unwrap(),28);
        compare(&mut chain,0,&mut Cursor::new(JPEG),28).unwrap();
    }

    #[test]
    fn export_excludes_surrounding_bytes() {
        let jpg = JPEG;
        let mut image = Cursor::new([&b"pre"[..],jpg,b"tail"].concat());
        assert_eq!(candidate(&mut image,"JPEG",3).unwrap(),jpg.len() as u64);
        assert!(candidate(&mut image,"JPEG",0).is_err());
        assert!(candidate(&mut image,"JPEG",u64::MAX).is_err());
        assert!(candidate(&mut Cursor::new(&jpg[..26]),"JPEG",0).is_err());
    }

    #[test]
    fn explicit_verification_crosses_scan_limit() {
        // Structural fixture, no claim of pixel decodability.
        let mut bytes = b"prefix".to_vec();
        bytes.extend_from_slice(&JPEG[..JPEG.len()-2]);
        bytes.resize(17*1024*1024, 42);
        bytes.extend_from_slice(&[255,217]);
        let length = bytes.len() as u64 - 6;
        bytes.extend_from_slice(b"tail");
        let mut image = Cursor::new(bytes);
        let size = image.get_ref().len() as u64;
        assert_eq!(super::super::inspect_candidate(&mut image,size,6,"JPEG").unwrap().1,0);
        assert_eq!(candidate(&mut image,"JPEG",6).unwrap(),length);
        let mut output = Cursor::new(Vec::new());
        rainy_recover::recovery::copy_extent(&mut image,&mut output,size,6,length).unwrap();
        compare(&mut image,6,&mut output,length).unwrap();
        output.get_mut()[65536] ^= 1;
        assert!(compare(&mut image,6,&mut output,length).is_err());
    }

    #[test]
    fn compare_rejects_short_source_and_extra_output() {
        let mut source = Cursor::new(b"abc");
        let mut output = Cursor::new(b"abcd");
        assert!(compare(&mut source,0,&mut output,3).is_err());
        assert!(compare(&mut source,0,&mut output,4).is_err());
    }

    #[test]
    fn zip_at_four_gib_and_one_byte_over() {
        // Logical ZIP with a zero-filled payload. Only structural bytes exist in memory.
        struct VirtualZip { pos: u64, len: u64 }
        impl io::Seek for VirtualZip {
            fn seek(&mut self, from: io::SeekFrom) -> io::Result<u64> {
                self.pos = match from {
                    io::SeekFrom::Start(n) => n,
                    io::SeekFrom::Current(n) => self.pos.checked_add_signed(n).unwrap(),
                    io::SeekFrom::End(n) => self.len.checked_add_signed(n).unwrap(),
                };
                Ok(self.pos)
            }
        }
        impl io::Read for VirtualZip {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                assert!(buf.len() <= 65536);
                let n = (self.len.saturating_sub(self.pos)).min(buf.len() as u64) as usize;
                buf[..n].fill(0);
                let central = self.len - 69;
                let size = ((central - 31) as u32).to_le_bytes();
                let mut local = [0;31];
                local[..4].copy_from_slice(b"PK\x03\x04");
                local[18..22].copy_from_slice(&size);
                local[22..26].copy_from_slice(&size);
                local[26]=1;
                local[30]=b'a';
                let mut tail = [0;69];
                tail[..4].copy_from_slice(b"PK\x01\x02");
                tail[20..24].copy_from_slice(&size);
                tail[24..28].copy_from_slice(&size);
                tail[28]=1;
                tail[46]=b'a';
                let end = &mut tail[47..];
                end[..4].copy_from_slice(b"PK\x05\x06");
                end[8]=1; end[10]=1; end[12]=47;
                end[16..20].copy_from_slice(&(central as u32).to_le_bytes());
                for (start, data) in [(0,&local[..]),(central,&tail[..])] {
                    for (i, &value) in data.iter().enumerate() {
                        let at = start + i as u64;
                        if at >= self.pos && at-self.pos < n as u64 {
                            buf[(at-self.pos) as usize] = value;
                        }
                    }
                }
                self.pos += n as u64;
                Ok(n)
            }
        }
        let mut stream = VirtualZip { pos: 0, len: 1u64 << 32 };
        assert_eq!(candidate(&mut stream,"ZIP",0).unwrap(), 1u64 << 32);
        stream.len += 1;
        assert!(candidate(&mut stream,"ZIP",0).is_err());
    }
}
