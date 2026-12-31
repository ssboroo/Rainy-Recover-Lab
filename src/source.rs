//! Unified read-only block source for regular images and raw physical devices.
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

pub const ACCESS_DENIED_HINT: &str =
    "Administrator эрхээр ажиллуулна уу / Run as Administrator to read physical drives";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceKind {
    Image,
    PhysicalDisk { number: Option<u32> },
    Volume { letter: char },
    Device,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Classified {
    pub kind: SourceKind,
    pub open_path: String,
}

fn invalid(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, msg)
}

fn permission(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, msg.into())
}

pub fn is_access_denied(err: &io::Error) -> bool {
    err.kind() == io::ErrorKind::PermissionDenied
        || matches!(err.raw_os_error(), Some(5 | 13 | 1))
}

pub fn map_open_error(err: io::Error, device: bool) -> io::Error {
    if device && is_access_denied(&err) {
        #[cfg(windows)]
        {
            permission(ACCESS_DENIED_HINT)
        }
        #[cfg(not(windows))]
        {
            permission("permission denied reading physical drive; root or disk-group access is required")
        }
    } else {
        err
    }
}

/// Recognize image files, Windows physical/volume paths, `--disk` shorthand, and `/dev/*`.
pub fn classify_path(raw: &str) -> Classified {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    let stripped = lower
        .strip_prefix(r"\\.\")
        .or_else(|| lower.strip_prefix("//./"))
        .unwrap_or(&lower);

    if let Some(rest) = stripped.strip_prefix("physicaldrive") {
        if let Ok(n) = rest.parse::<u32>() {
            return Classified {
                kind: SourceKind::PhysicalDisk { number: Some(n) },
                open_path: physical_open_path(n),
            };
        }
    }
    if stripped.len() == 2 && stripped.as_bytes()[1] == b':' && stripped.as_bytes()[0].is_ascii_alphabetic()
    {
        let letter = stripped.as_bytes()[0].to_ascii_uppercase() as char;
        return Classified {
            kind: SourceKind::Volume { letter },
            open_path: volume_open_path(letter),
        };
    }
    if trimmed.starts_with("/dev/") {
        return Classified {
            kind: SourceKind::Device,
            open_path: trimmed.to_owned(),
        };
    }
    Classified {
        kind: SourceKind::Image,
        open_path: trimmed.to_owned(),
    }
}

pub fn disk_shorthand(n: u32) -> Classified {
    #[cfg(windows)]
    {
        Classified {
            kind: SourceKind::PhysicalDisk { number: Some(n) },
            open_path: physical_open_path(n),
        }
    }
    #[cfg(not(windows))]
    {
        match crate::disks::nth_linux_disk(n) {
            Ok(path) => Classified {
                kind: SourceKind::Device,
                open_path: path,
            },
            Err(_) => Classified {
                kind: SourceKind::Device,
                open_path: format!("/dev/disk{n}"),
            },
        }
    }
}

fn physical_open_path(n: u32) -> String {
    format!(r"\\.\PhysicalDrive{n}")
}

fn volume_open_path(letter: char) -> String {
    format!(r"\\.\{letter}:")
}

pub fn is_device_kind(kind: &SourceKind) -> bool {
    !matches!(kind, SourceKind::Image)
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn reject_same_physical_disk(source: &[u32], dest: u32) -> io::Result<()> {
    if source.iter().any(|&id| id == dest) {
        Err(permission("cannot establish separate basic physical disks"))
    } else {
        Ok(())
    }
}

/// Sector-aligned reader. Inner reads always use aligned offsets and lengths.
pub struct AlignedReader<R> {
    inner: R,
    pos: u64,
    size: u64,
    sector: usize,
    cache: Vec<u8>,
    cache_start: usize,
    narrow_until: u64,
    cache_at: u64,
    cache_len: usize,
}

impl<R> AlignedReader<R> {
    pub fn new(inner: R, size: u64, sector: usize) -> io::Result<Self> {
        if !matches!(sector, 512 | 4096) {
            return Err(invalid("expected logical sector size 512 or 4096"));
        }
        let cache_len = (128 * 1024 / sector) * sector;
        // Keep the address as well as the size aligned on raw Windows volumes.
        let cache = vec![0u8; cache_len + 4095];
        let cache_start = cache.as_ptr().align_offset(4096);
        Ok(Self {
            inner,
            pos: 0,
            size,
            sector,
            cache,
            cache_start,
            narrow_until: 0,
            cache_at: 0,
            cache_len: 0,
        })
    }
    #[allow(dead_code)]
    pub fn size(&self) -> u64 {
        self.size
    }
    #[allow(dead_code)]
    pub fn sector(&self) -> usize {
        self.sector
    }
    #[allow(dead_code)]
    pub fn inner_mut(&mut self) -> &mut R {
        &mut self.inner
    }
}

impl<R: Read + Seek> AlignedReader<R> {
    fn refill(&mut self) -> io::Result<()> {
        let sector = self.sector as u64;
        let aligned = self.pos - self.pos % sector;
        // Invalidate first. A failed OS read may already have touched the buffer.
        self.cache_len = 0;
        let remain = self.size.saturating_sub(aligned);
        if remain == 0 { return Ok(()); }
        let window = (128 * 1024u64).min(remain).div_ceil(sector) * sector;
        let mut target = if aligned < self.narrow_until { sector } else { window };
        let mut interrupted = 0;
        loop {
            if self.inner.seek(SeekFrom::Start(aligned))? != aligned {
                return Err(io::Error::other("unexpected seek position"));
            }
            let buf = &mut self.cache[self.cache_start..self.cache_start + target as usize];
            match self.inner.read(buf) {
                Ok(got) if got > 0 && (got % self.sector == 0 || got as u64 >= remain) => {
                    self.cache_at = aligned;
                    self.cache_len = (got as u64).min(remain) as usize;
                    return Ok(());
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted && interrupted < 3 => {
                    interrupted += 1;
                    continue;
                }
                Err(e) if target == sector || !crate::media::media_error(&e) => return Err(e),
                Ok(_) if target == sector => return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof, "short device sector")),
                _ => {
                    // A later bad sector must not poison earlier good sectors.
                    // Avoid probing that same bad sector for each neighbour.
                    self.narrow_until = aligned.saturating_add(window);
                    target = sector;
                }
            }
        }
    }
}

impl<R: Read + Seek> Read for AlignedReader<R> {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        if dst.is_empty() || self.pos >= self.size {
            return Ok(0);
        }
        let mut copied = 0usize;
        let want = dst.len().min((self.size - self.pos) as usize);
        while copied < want {
            let cache_end = self.cache_at + self.cache_len as u64;
            if self.cache_len == 0 || self.pos < self.cache_at || self.pos >= cache_end {
                if let Err(error) = self.refill() {
                    self.pos -= copied as u64;
                    return Err(error);
                }
                if self.cache_len == 0 {
                    break;
                }
            }
            let off = (self.pos - self.cache_at) as usize;
            let n = (want - copied).min(self.cache_len - off);
            let begin = self.cache_start + off;
            dst[copied..copied + n].copy_from_slice(&self.cache[begin..begin + n]);
            copied += n;
            self.pos += n as u64;
        }
        Ok(copied)
    }
}

impl<R: Seek> Seek for AlignedReader<R> {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let next = match from {
            SeekFrom::Start(n) => n as i128,
            SeekFrom::Current(n) => self.pos as i128 + n as i128,
            SeekFrom::End(n) => self.size as i128 + n as i128,
        };
        if next < 0 {
            return Err(invalid("seek before start"));
        }
        self.pos = next as u64;
        Ok(self.pos)
    }
}

enum Backend {
    File(File),
    Aligned(AlignedReader<File>),
}

pub struct BlockSource {
    backend: Backend,
    file: File,
    path: PathBuf,
    open_path: String,
    size: u64,
    sector: usize,
    kind: SourceKind,
    exclusive: bool,
}

impl BlockSource {
    pub fn open(path: impl AsRef<Path>, exclusive: bool) -> io::Result<Self> {
        let raw = path.as_ref();
        let text = raw.to_string_lossy();
        let class = classify_path(&text);
        Self::open_classified(raw.to_path_buf(), class, exclusive)
    }

    pub fn open_classified(path: PathBuf, class: Classified, exclusive: bool) -> io::Result<Self> {
        let device = is_device_kind(&class.kind);
        let file = open_handle(&class.open_path, exclusive && !device, device)
            .map_err(|e| map_open_error(e, device))?;
        let (size, sector) = if device {
            device_geometry(&file, &class)?
        } else {
            let meta = file.metadata()?;
            if !meta.is_file() {
                // Linux: a path that was not classified as /dev may still be a block node.
                #[cfg(unix)]
                {
                    use std::os::unix::fs::FileTypeExt;
                    if meta.file_type().is_block_device() {
                        let size = linux_device_size(&file)?;
                        let sector = linux_device_sector(&file).unwrap_or(512);
                        let clone = file.try_clone()?;
                        return Ok(Self {
                            backend: Backend::Aligned(AlignedReader::new(file, size, sector)?),
                            file: clone,
                            path,
                            open_path: class.open_path,
                            size,
                            sector,
                            kind: SourceKind::Device,
                            exclusive,
                        });
                    }
                }
                return Err(invalid("not a regular file"));
            }
            (meta.len(), 512)
        };
        let clone = file.try_clone()?;
        let backend = if device {
            Backend::Aligned(AlignedReader::new(file, size, sector)?)
        } else {
            Backend::File(file)
        };
        Ok(Self {
            backend,
            file: clone,
            path,
            open_path: class.open_path,
            size,
            sector,
            kind: class.kind,
            exclusive,
        })
    }

    pub fn try_clone(&self) -> io::Result<Self> {
        let class = Classified {
            kind: self.kind.clone(),
            open_path: self.open_path.clone(),
        };
        Self::open_classified(self.path.clone(), class, self.exclusive)
    }

    pub fn len(&self) -> u64 {
        self.size
    }
    pub fn sector(&self) -> usize {
        self.sector
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn open_path(&self) -> &str {
        &self.open_path
    }
    #[allow(dead_code)]
    pub fn kind(&self) -> &SourceKind {
        &self.kind
    }
    pub fn is_device(&self) -> bool {
        is_device_kind(&self.kind)
    }
    #[cfg_attr(not(all(windows, target_pointer_width = "64")), allow(dead_code))]
    pub fn as_file(&self) -> &File {
        &self.file
    }
    pub fn identity_stamp(&self) -> io::Result<u128> {
        if self.is_device() {
            return Ok(0);
        }
        let meta = self.file.metadata()?;
        Ok(meta
            .modified()?
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| invalid("invalid image timestamp"))?
            .as_nanos())
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn source_disk_numbers(&self) -> io::Result<Vec<u32>> {
        match &self.kind {
            SourceKind::PhysicalDisk { number: Some(n) } => Ok(vec![*n]),
            SourceKind::Volume { letter } => volume_disk_numbers(*letter),
            SourceKind::PhysicalDisk { number: None } | SourceKind::Device => {
                physical_handle_disk_numbers(&self.file)
            }
            SourceKind::Image => image_disk_numbers(&self.file),
        }
    }
}

impl Read for BlockSource {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match &mut self.backend {
            Backend::File(f) => f.read(buf),
            Backend::Aligned(r) => r.read(buf),
        }
    }
}

impl Seek for BlockSource {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        match &mut self.backend {
            Backend::File(f) => f.seek(from),
            Backend::Aligned(r) => r.seek(from),
        }
    }
}

#[cfg(windows)]
impl std::os::windows::io::AsRawHandle for BlockSource {
    fn as_raw_handle(&self) -> std::os::windows::io::RawHandle {
        std::os::windows::io::AsRawHandle::as_raw_handle(&self.file)
    }
}

fn open_handle(path: &str, exclusive: bool, device: bool) -> io::Result<File> {
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        if device {
            opts.access_mode(0x8000_0000); // GENERIC_READ only
            opts.share_mode(3); // FILE_SHARE_READ | FILE_SHARE_WRITE
        } else if exclusive {
            opts.share_mode(1);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (exclusive, device);
    }
    opts.open(path)
}

fn device_geometry(file: &File, class: &Classified) -> io::Result<(u64, usize)> {
    #[cfg(windows)]
    {
        windows_geometry(file, class)
    }
    #[cfg(not(windows))]
    {
        let _ = class;
        let size = linux_device_size(file)?;
        let sector = linux_device_sector(file).unwrap_or(512);
        if size == 0 {
            return Err(invalid("device size is zero"));
        }
        Ok((size, if matches!(sector, 512 | 4096) { sector } else { 512 }))
    }
}

#[cfg(windows)]
fn windows_geometry(file: &File, class: &Classified) -> io::Result<(u64, usize)> {
    let geometry = windows_geometry_ex(file);
    // A drive geometry query on a partition can return the whole device's
    // capacity. Use the length of the opened volume for bounds.
    if !matches!(class.kind, SourceKind::Volume { .. }) {
        if let Ok(pair) = geometry { return Ok(pair); }
    }
    let size = windows_length(file)?;
    let sector = geometry.map(|(_, n)| n).unwrap_or(512);
    if size == 0 || size % sector as u64 != 0 {
        return Err(invalid("invalid device length"));
    }
    Ok((size, sector))
}

#[cfg(windows)]
pub fn windows_geometry_ex(file: &File) -> io::Result<(u64, usize)> {
    let geo = win::query(file, 0x0007_00a0, 32)?; // IOCTL_DISK_GET_DRIVE_GEOMETRY_EX
    let sector = u32::from_le_bytes(geo[20..24].try_into().unwrap()) as usize;
    let size = u64::from_le_bytes(geo[24..32].try_into().unwrap());
    if !matches!(sector, 512 | 4096) || size == 0 || size % sector as u64 != 0 {
        return Err(invalid("expected logical sector size 512 or 4096"));
    }
    Ok((size, sector))
}

#[cfg(windows)]
fn windows_length(file: &File) -> io::Result<u64> {
    let buf = win::query(file, 0x0007_405c, 8)?; // IOCTL_DISK_GET_LENGTH_INFO
    Ok(u64::from_le_bytes(buf[..8].try_into().unwrap()))
}

#[cfg(unix)]
fn linux_device_size(file: &File) -> io::Result<u64> {
    use std::os::unix::io::AsRawFd;
    let mut size = 0u64;
    // BLKGETSIZE64
    let rc = unsafe { ioctl(file.as_raw_fd(), 0x8008_1272, &mut size) };
    if rc == 0 && size > 0 {
        return Ok(size);
    }
    let mut f = file.try_clone()?;
    let end = f.seek(SeekFrom::End(0))?;
    if end == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(end)
}

#[cfg(unix)]
fn linux_device_sector(file: &File) -> io::Result<usize> {
    use std::os::unix::io::AsRawFd;
    let mut sector = 0i32;
    // BLKSSZGET
    let rc = unsafe { ioctl(file.as_raw_fd(), 0x1268, &mut sector) };
    if rc == 0 && sector > 0 {
        Ok(sector as usize)
    } else {
        Ok(512)
    }
}

#[cfg(unix)]
extern "C" {
    fn ioctl(fd: i32, request: u64, ...) -> i32;
}

#[cfg_attr(not(windows), allow(dead_code))]
fn image_disk_numbers(file: &File) -> io::Result<Vec<u32>> {
    #[cfg(all(windows, target_pointer_width = "64"))]
    {
        crate::export::win::source_file_disks(file)
    }
    #[cfg(not(all(windows, target_pointer_width = "64")))]
    {
        let _ = file;
        Ok(Vec::new())
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
fn volume_disk_numbers(letter: char) -> io::Result<Vec<u32>> {
    #[cfg(windows)]
    {
        win::volume_letter_disks(letter)
    }
    #[cfg(not(windows))]
    {
        let _ = letter;
        Ok(Vec::new())
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
fn physical_handle_disk_numbers(file: &File) -> io::Result<Vec<u32>> {
    #[cfg(windows)]
    {
        win::handle_disk_numbers(file)
    }
    #[cfg(not(windows))]
    {
        let _ = file;
        Ok(Vec::new())
    }
}

#[cfg(windows)]
pub mod win {
    use super::*;
    use std::{ffi::c_void, os::windows::io::AsRawHandle, ptr};

    #[link(name = "kernel32")]
    extern "system" {
        fn DeviceIoControl(
            h: *mut c_void,
            code: u32,
            input: *const u8,
            input_len: u32,
            output: *mut u8,
            output_len: u32,
            returned: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
        fn GetLogicalDrives() -> u32;
    }

    pub fn query(file: &File, code: u32, min: u32) -> io::Result<[u8; 1024]> {
        let mut buf = [0u8; 1024];
        let n = query_buf(file, code, &[], &mut buf)?;
        if n < min as usize {
            return Err(io::Error::other("short disk metadata"));
        }
        Ok(buf)
    }

    pub fn query_buf(file: &File, code: u32, input: &[u8], output: &mut [u8]) -> io::Result<usize> {
        let mut bytes = 0u32;
        let ok = unsafe {
            DeviceIoControl(
                file.as_raw_handle(),
                code,
                if input.is_empty() {
                    ptr::null()
                } else {
                    input.as_ptr()
                },
                input.len() as u32,
                output.as_mut_ptr(),
                output.len() as u32,
                &mut bytes,
                ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(bytes as usize)
    }

    pub fn open_readonly(path: &str) -> io::Result<File> {
        open_handle(path, false, true)
    }

    pub fn open_query(path: &str) -> io::Result<File> {
        use std::os::windows::fs::OpenOptionsExt;
        OpenOptions::new().access_mode(0).share_mode(3).open(path)
    }

    pub fn logical_drives() -> u32 {
        unsafe { GetLogicalDrives() }
    }

    pub fn volume_extents(file: &File) -> io::Result<Vec<u32>> {
        let mut buf = [0u8; 8 + 32 * 144];
        // IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS
        let n = query_buf(file, 0x0056_0000, &[], &mut buf)?;
        if n < 8 {
            return Err(io::Error::other("short volume extents"));
        }
        let count = u32::from_le_bytes(buf[0..4].try_into().unwrap()) as usize;
        if count == 0 || count > 32 {
            return Err(permission("cannot establish separate basic physical disks"));
        }
        let mut ids = Vec::new();
        for i in 0..count {
            let off = 8 + i * 24; // DISK_EXTENT on x64 is 24 bytes? 
            // DISK_EXTENT: DWORD DiskNumber; LARGE_INTEGER StartingOffset; LARGE_INTEGER ExtentLength
            // After 4-byte DiskNumber there is 4 bytes padding on x64, then two i64.
            let base = 8 + i * 24;
            if base + 4 > n {
                return Err(io::Error::other("short volume extents"));
            }
            ids.push(u32::from_le_bytes(buf[base..base + 4].try_into().unwrap()));
            let _ = off;
        }
        ids.sort_unstable();
        ids.dedup();
        Ok(ids)
    }

    pub fn volume_letter_disks(letter: char) -> io::Result<Vec<u32>> {
        let path = volume_open_path(letter);
        let file = open_query(&path).or_else(|_| open_readonly(&path))?;
        volume_extents(&file)
    }

    pub fn handle_disk_numbers(file: &File) -> io::Result<Vec<u32>> {
        if let Ok(ids) = volume_extents(file) {
            return Ok(ids);
        }
        // Physical drive: STORAGE_DEVICE_NUMBER
        let mut buf = [0u8; 12];
        // IOCTL_STORAGE_GET_DEVICE_NUMBER = 0x002d1080
        if query_buf(file, 0x002d_1080, &[], &mut buf).is_ok() {
            let number = u32::from_le_bytes(buf[4..8].try_into().unwrap());
            return Ok(vec![number]);
        }
        Err(permission("cannot establish separate basic physical disks"))
    }

    pub fn dest_path_disks(path: &Path) -> io::Result<Vec<u32>> {
        let abs = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()?.join(path)
        };
        let probe = if abs.exists() {
            abs.clone()
        } else {
            abs.parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."))
                .to_path_buf()
        };
        let file = OpenOptions::new().read(true).open(&probe).or_else(|_| {
            use std::os::windows::fs::OpenOptionsExt;
            OpenOptions::new()
                .access_mode(0)
                .custom_flags(0x0200_0000)
                .open(&probe)
        })?;
        handle_disk_numbers(&file).or_else(|_| {
            // Directory handles may not answer volume extents; open the volume root.
            let text = abs.to_string_lossy();
            let letter = text.chars().next().filter(|c| c.is_ascii_alphabetic());
            if let Some(letter) = letter {
                if text.as_bytes().get(1) == Some(&b':') {
                    return volume_letter_disks(letter.to_ascii_uppercase());
                }
            }
            Err(permission("cannot establish separate basic physical disks"))
        })
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn dest_disk_numbers(path: &Path) -> io::Result<Vec<u32>> {
    #[cfg(windows)]
    {
        win::dest_path_disks(path)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Ok(Vec::new())
    }
}

fn paths_alias(source: &BlockSource, dest: &Path) -> bool {
    if dest == source.path() || dest.to_string_lossy() == source.open_path() {
        return true;
    }
    let source_path = if source.is_device() {
        Path::new(source.open_path())
    } else {
        source.path()
    };
    match (std::fs::canonicalize(source_path), std::fs::canonicalize(dest)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

pub fn enforce_separate_destination(source: &BlockSource, dest: &Path) -> io::Result<()> {
    if paths_alias(source, dest) {
        return Err(permission("destination aliases the source"));
    }
    // Regular image files may be cloned to another path on the same volume.
    // Physical disks and raw volumes still require a different physical disk.
    if !source.is_device() {
        return Ok(());
    }
    #[cfg(windows)]
    {
        let src = source.source_disk_numbers()?;
        if src.is_empty() {
            return Err(permission("cannot establish separate basic physical disks"));
        }
        let dst = dest_disk_numbers(dest)?;
        if dst.is_empty() {
            return Err(permission("cannot establish separate basic physical disks"));
        }
        for id in dst {
            reject_same_physical_disk(&src, id)?;
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        if let (Ok(a), Ok(b)) = (std::fs::metadata(source.open_path()), std::fs::metadata(dest)) {
            use std::os::unix::fs::MetadataExt;
            if a.ino() == b.ino() && a.dev() == b.dev() {
                return Err(permission("destination aliases the source"));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    struct StrictDevice {
        data: Vec<u8>,
        pos: u64,
        sector: u64,
        reads: usize,
    }
    impl Seek for StrictDevice {
        fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
            let SeekFrom::Start(n) = from else {
                return Err(invalid("strict device only accepts SeekFrom::Start"));
            };
            assert_eq!(n % self.sector, 0, "unaligned seek {n}");
            self.pos = n;
            Ok(n)
        }
    }
    impl Read for StrictDevice {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            assert_eq!(self.pos % self.sector, 0, "unaligned offset {}", self.pos);
            assert_eq!(buf.len() as u64 % self.sector, 0, "unaligned length {}", buf.len());
            self.reads += 1;
            let start = self.pos as usize;
            if start >= self.data.len() {
                return Ok(0);
            }
            let n = buf.len().min(self.data.len() - start);
            buf[..n].copy_from_slice(&self.data[start..start + n]);
            if n < buf.len() {
                buf[n..].fill(0);
            }
            self.pos += buf.len() as u64;
            Ok(buf.len())
        }
    }

    fn pattern(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i % 251) as u8).collect()
    }

    #[test]
    fn aligned_unaligned_cross_sector_eof_512_and_4096() {
        for sector in [512usize, 4096] {
            let size = sector * 4;
            let data = pattern(size);
            let mut aligned = AlignedReader::new(
                StrictDevice {
                    data: data.clone(),
                    pos: 0,
                    sector: sector as u64,
                    reads: 0,
                },
                size as u64,
                sector,
            )
            .unwrap();
            // Unaligned offset and length.
            aligned.seek(SeekFrom::Start(1)).unwrap();
            let mut buf = [0u8; 10];
            aligned.read_exact(&mut buf).unwrap();
            assert_eq!(&buf, &data[1..11]);
            // Cross-sector span.
            aligned.seek(SeekFrom::Start(sector as u64 - 3)).unwrap();
            let mut span = vec![0u8; 10];
            aligned.read_exact(&mut span).unwrap();
            assert_eq!(span, data[sector - 3..sector + 7]);
            // EOF clamp.
            aligned.seek(SeekFrom::Start(size as u64 - 5)).unwrap();
            let mut tail = [0u8; 16];
            let n = aligned.read(&mut tail).unwrap();
            assert_eq!(n, 5);
            assert_eq!(&tail[..5], &data[size - 5..]);
            aligned.seek(SeekFrom::End(0)).unwrap();
            assert_eq!(aligned.read(&mut tail).unwrap(), 0);
            // Exact sector.
            aligned.seek(SeekFrom::Start(sector as u64)).unwrap();
            let mut sec = vec![0u8; sector];
            aligned.read_exact(&mut sec).unwrap();
            assert_eq!(sec, data[sector..sector * 2]);
        }
    }

    #[test]
    fn aligned_rejects_bad_sector_and_seek_before_start() {
        assert!(AlignedReader::new(Cursor::new(vec![0; 16]), 16, 1024).is_err());
        let mut r = AlignedReader::new(Cursor::new(vec![1, 2, 3, 4]), 4, 512).unwrap();
        assert!(r.seek(SeekFrom::Current(-1)).is_err());
    }

    #[test]
    fn classify_physical_and_volume_paths() {
        for (raw, kind, open) in [
            (r"\\.\PhysicalDrive1", SourceKind::PhysicalDisk { number: Some(1) }, r"\\.\PhysicalDrive1"),
            ("PhysicalDrive1", SourceKind::PhysicalDisk { number: Some(1) }, r"\\.\PhysicalDrive1"),
            (r"\\.\E:", SourceKind::Volume { letter: 'E' }, r"\\.\E:"),
            (r"\\.\e:", SourceKind::Volume { letter: 'E' }, r"\\.\E:"),
            ("/dev/sda", SourceKind::Device, "/dev/sda"),
            ("/dev/nvme0n1", SourceKind::Device, "/dev/nvme0n1"),
            ("backup.img", SourceKind::Image, "backup.img"),
        ] {
            let c = classify_path(raw);
            assert_eq!(c.kind, kind, "{raw}");
            assert_eq!(c.open_path, open, "{raw}");
        }
    }

    #[test]
    fn same_disk_export_is_rejected() {
        assert!(reject_same_physical_disk(&[0, 1], 1).is_err());
        reject_same_physical_disk(&[0], 1).unwrap();
        reject_same_physical_disk(&[], 0).unwrap();
    }

    #[test]
    fn regular_file_imaging_allows_same_volume_other_path() {
        let dir = std::env::temp_dir().join(format!("rainy-sep-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src_path = dir.join("source.img");
        let dest_path = dir.join("clone.img");
        std::fs::write(&src_path, b"abcd").unwrap();
        let src = BlockSource::open(&src_path, false).unwrap();
        enforce_separate_destination(&src, &dest_path).unwrap();
        assert!(enforce_separate_destination(&src, &src_path).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn regular_file_block_source_roundtrip() {
        let path = std::env::temp_dir().join(format!("rainy-src-{}.img", std::process::id()));
        let data = pattern(1500);
        std::fs::write(&path, &data).unwrap();
        let mut src = BlockSource::open(&path, false).unwrap();
        assert_eq!(src.len(), 1500);
        assert!(!src.is_device());
        src.seek(SeekFrom::Start(7)).unwrap();
        let mut buf = [0u8; 20];
        src.read_exact(&mut buf).unwrap();
        assert_eq!(&buf, &data[7..27]);
        let mut clone = src.try_clone().unwrap();
        clone.seek(SeekFrom::Start(0)).unwrap();
        let mut first = [0u8; 4];
        clone.read_exact(&mut first).unwrap();
        assert_eq!(&first, &data[..4]);
        std::fs::remove_file(path).unwrap();
    }
}
