//! A candidate is checked in memory, then published on a different physical disk.
use std::{fs::File, io::{self, Write}};

#[cfg(not(all(windows, target_pointer_width = "64")))]
pub fn run(_: File, _: &str, _: u64, _: &str, _: &mut impl Write) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "export requires Windows x64 volume checks"))
}

#[cfg(any(test, all(windows, target_pointer_width = "64")))]
fn candidate(source: &mut (impl io::Read + io::Seek), kind: &str, offset: u64) -> io::Result<Vec<u8>> {
    use std::io::{Cursor, Read, SeekFrom};
    source.seek(SeekFrom::Start(offset))?;
    let mut data = Vec::new();
    source.take(super::VERIFY_LIMIT).read_to_end(&mut data)?;
    let size = data.len() as u64;
    let (status, length) = super::inspect_candidate(&mut Cursor::new(&data), size, 0, kind)?;
    if status != "extent-checked" || length == 0 || length > size {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "candidate boundary not verified"));
    }
    data.truncate(length as usize);
    Ok(data)
}

#[cfg(all(windows, target_pointer_width = "64"))]
pub use win::run;

#[cfg(all(windows, target_pointer_width = "64"))]
mod win {
    use super::*;
    use std::{
        ffi::c_void, fs::OpenOptions, io::{Read, Seek, SeekFrom},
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

    fn publish(path: &str, data: &[u8]) -> io::Result<()> {
        if std::path::Path::new(path).try_exists()? {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists,"destination exists"));
        }
        // DELETE access for handle-based rename. Exclusive creation never
        // follows an existing leaf. Failures leave only a .partial file.
        let mut target = OpenOptions::new().access_mode(0xc0010000).share_mode(0)
            .create_new(true).write(true).open(format!("{path}.partial"))?;
        target.write_all(data)?;
        target.sync_all()?;
        target.seek(SeekFrom::Start(0))?;
        let mut check = [0u8;65536];
        for chunk in data.chunks(check.len()) {
            target.read_exact(&mut check[..chunk.len()])?;
            if &check[..chunk.len()] != chunk { return Err(io::Error::other("read-back mismatch")); }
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

    pub fn run(mut source: File, kind: &str, offset: u64, drive: &str, out: &mut impl Write) -> io::Result<()> {
        let root = OpenOptions::new().access_mode(0).custom_flags(0x02000000)
            .open(format!("{drive}\\"))?;
        let src = volume(&source,false)?;
        let dst = volume(&root,true)?;
        if src.eq_ignore_ascii_case(&dst) { return Err(denied()); }
        let data = candidate(&mut source,kind,offset)?;
        let src_id = disk(&src)?;
        let dst_id = disk(&dst)?;
        if src_id == dst_id { return Err(denied()); }
        let name = format!("Rainy-{offset:016X}.{}", kind.to_ascii_lowercase());
        let path = format!(r"{dst}\{name}");
        publish(&path,&data)?;
        writeln!(out, "exported-candidate\t{path}\t{}\tdisk={dst_id}",data.len())
    }

    #[test]
    fn same_drive_refused_before_publish() {
        let exe = std::env::current_exe().unwrap();
        let src = File::open(&exe).unwrap();
        let v = volume(&src,false).unwrap();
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
        publish(p,b"first").unwrap();
        assert!(publish(p,b"second").is_err());
        assert_eq!(std::fs::read(&path).unwrap(),b"first");
        std::fs::remove_file(path).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    #[test]
    fn export_excludes_surrounding_bytes() {
        let jpg = [255,216,255,192,0,11,8,0,1,0,1,1,1,17,0,255,218,0,8,1,1,0,0,63,0,42,255,217];
        let mut image = Cursor::new([&b"pre"[..],&jpg,b"tail"].concat());
        assert_eq!(candidate(&mut image,"JPEG",3).unwrap(),jpg);
        assert!(candidate(&mut image,"JPEG",0).is_err());
        assert!(candidate(&mut image,"JPEG",u64::MAX).is_err());
        assert!(candidate(&mut Cursor::new(&jpg[..26]),"JPEG",0).is_err());
    }
}
