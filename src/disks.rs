//! Read-only physical disk enumeration. Never writes source media.
use std::io::{self, Write};

pub const HEADER: &str =
    "disk_number\tdevice_path\tsize_bytes\tsector_bytes\tbus_type\tremovable\tread_only\toffline\tmodel\tdrive_letters";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiskRow {
    pub disk_number: String,
    pub device_path: String,
    pub size_bytes: u64,
    pub sector_bytes: u32,
    pub bus_type: &'static str,
    pub removable: bool,
    pub read_only: bool,
    pub offline: bool,
    pub model: String,
    pub drive_letters: String,
}

impl DiskRow {
    pub fn tsv(&self) -> String {
        format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            self.disk_number,
            self.device_path,
            self.size_bytes,
            self.sector_bytes,
            self.bus_type,
            self.removable,
            self.read_only,
            self.offline,
            sanitize(&self.model),
            if self.drive_letters.is_empty() {
                "-"
            } else {
                &self.drive_letters
            }
        )
    }
}

fn sanitize(s: &str) -> String {
    let t = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() {
        "-".into()
    } else {
        t.replace('\t', " ")
    }
}

pub fn format_table(rows: &[DiskRow]) -> String {
    let mut out = String::from(HEADER);
    out.push('\n');
    for row in rows {
        out.push_str(&row.tsv());
        out.push('\n');
    }
    out
}

pub fn list(out: &mut impl Write) -> io::Result<()> {
    let (rows, denied) = enumerate()?;
    write!(out, "{}", format_table(&rows))?;
    out.flush()?;
    if denied {
        eprintln!("{}", crate::source::ACCESS_DENIED_HINT);
    }
    Ok(())
}

pub fn enumerate() -> io::Result<(Vec<DiskRow>, bool)> {
    #[cfg(windows)]
    {
        windows_enumerate()
    }
    #[cfg(not(windows))]
    {
        Ok((linux_enumerate()?, false))
    }
}

#[cfg(not(windows))]
pub fn nth_linux_disk(n: u32) -> io::Result<String> {
    let rows = linux_enumerate()?;
    rows.get(n as usize)
        .map(|r| r.device_path.clone())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "disk index not found"))
}

#[cfg(not(windows))]
fn skip_linux_name(name: &str) -> bool {
    name.starts_with("loop")
        || name.starts_with("ram")
        || name.starts_with("zram")
        || name.starts_with("dm-")
        || name.starts_with("sr")
        || name.starts_with("fd")
}

#[cfg(not(windows))]
fn read_trim(path: &str) -> String {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .trim()
        .to_owned()
}

#[cfg(not(windows))]
fn linux_bus(name: &str) -> &'static str {
    if name.starts_with("nvme") {
        return "NVMe";
    }
    if name.starts_with("mmcblk") {
        return "SD";
    }
    let real = std::fs::canonicalize(format!("/sys/block/{name}")).unwrap_or_default();
    let text = real.to_string_lossy().to_ascii_lowercase();
    if text.contains("/usb") {
        "USB"
    } else if text.contains("/nvme") {
        "NVMe"
    } else if text.contains("/mmc") {
        "SD"
    } else if name.starts_with("sd") || name.starts_with("hd") || text.contains("/ata") {
        "SATA"
    } else {
        "Unknown"
    }
}

#[cfg(not(windows))]
fn linux_enumerate() -> io::Result<Vec<DiskRow>> {
    let mut rows = Vec::new();
    let dir = match std::fs::read_dir("/sys/block") {
        Ok(d) => d,
        Err(_) => return Ok(rows),
    };
    let mut names: Vec<String> = dir
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !skip_linux_name(n))
        .collect();
    names.sort();
    for (i, name) in names.into_iter().enumerate() {
        let base = format!("/sys/block/{name}");
        let sectors: u64 = read_trim(&format!("{base}/size")).parse().unwrap_or(0);
        let sector: u32 = read_trim(&format!("{base}/queue/logical_block_size"))
            .parse()
            .unwrap_or(512);
        let removable = read_trim(&format!("{base}/removable")) == "1";
        let read_only = read_trim(&format!("{base}/ro")) == "1";
        let mut model = read_trim(&format!("{base}/device/model"));
        if model.is_empty() {
            model = read_trim(&format!("{base}/device/name"));
        }
        rows.push(DiskRow {
            disk_number: i.to_string(),
            device_path: format!("/dev/{name}"),
            size_bytes: sectors.saturating_mul(512),
            sector_bytes: if sector == 0 { 512 } else { sector },
            bus_type: linux_bus(&name),
            removable,
            read_only,
            offline: false,
            model,
            drive_letters: "-".into(),
        });
    }
    Ok(rows)
}

#[cfg(windows)]
fn bus_name(code: u32) -> &'static str {
    match code {
        0x11 => "NVMe",
        0x0b | 0x03 => "SATA",
        0x07 => "USB",
        0x0c | 0x0d => "SD",
        _ => "Unknown",
    }
}

#[cfg(windows)]
fn cstr_at(buf: &[u8], offset: u32) -> String {
    if offset == 0 || offset as usize >= buf.len() {
        return String::new();
    }
    let start = offset as usize;
    let end = buf[start..]
        .iter()
        .position(|&b| b == 0)
        .map(|n| start + n)
        .unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[start..end]).trim().to_owned()
}

#[cfg(windows)]
fn windows_letters() -> std::collections::BTreeMap<u32, Vec<char>> {
    let mut map = std::collections::BTreeMap::<u32, Vec<char>>::new();
    let mask = crate::source::win::logical_drives();
    for i in 0..26 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = (b'A' + i) as char;
        if let Ok(ids) = crate::source::win::volume_letter_disks(letter) {
            for id in ids {
                map.entry(id).or_default().push(letter);
            }
        }
    }
    map
}

#[cfg(windows)]
fn probe_windows_disk(id: u32, letters: &std::collections::BTreeMap<u32, Vec<char>>) -> io::Result<(Option<DiskRow>, bool)> {
    let path = format!(r"\\.\PhysicalDrive{id}");
    let mut denied = false;
    let file = match crate::source::win::open_readonly(&path) {
        Ok(f) => f,
        Err(e) if e.raw_os_error() == Some(2) || e.kind() == io::ErrorKind::NotFound => {
            return Ok((None, false));
        }
        Err(e) if crate::source::is_access_denied(&e) => {
            // Fall back to a metadata-only handle so listing still works, but
            // never hide the access-denied condition from the caller.
            denied = true;
            match crate::source::win::open_query(&path) {
                Ok(f) => f,
                Err(e2) if e2.raw_os_error() == Some(2) => return Ok((None, true)),
                Err(_) => {
                    return Ok((Some(DiskRow {
                        disk_number: id.to_string(),
                        device_path: path,
                        size_bytes: 0,
                        sector_bytes: 0,
                        bus_type: "Unknown",
                        removable: false,
                        read_only: false,
                        offline: false,
                        model: "access_denied".into(),
                        drive_letters: "-".into(),
                    }), true));
                }
            }
        }
        Err(_) => return Ok((None, false)),
    };
    let (size, sector) = crate::source::windows_geometry_ex(&file).unwrap_or((0, 512));
    let mut read_only = false;
    let mut offline = false;
    if let Ok(attrs) = crate::source::win::query(&file, 0x0007_00f0, 16) {
        let flags = u64::from_le_bytes(attrs[8..16].try_into().unwrap());
        offline = flags & 1 != 0;
        read_only = flags & 2 != 0;
    }
    let mut bus = "Unknown";
    let mut removable = false;
    let mut model = String::new();
    let mut descriptor = [0u8; 1024];
    if crate::source::win::query_buf(&file, 0x002d_1400, &[0; 12], &mut descriptor).is_ok() {
        removable = descriptor[10] != 0;
        bus = bus_name(u32::from_le_bytes(descriptor[28..32].try_into().unwrap()));
        let vendor = cstr_at(&descriptor, u32::from_le_bytes(descriptor[12..16].try_into().unwrap()));
        let product = cstr_at(&descriptor, u32::from_le_bytes(descriptor[16..20].try_into().unwrap()));
        model = format!("{vendor} {product}").trim().to_owned();
    }
    let drive_letters = letters
        .get(&id)
        .map(|v| {
            v.iter()
                .map(|c| format!("{c}:"))
                .collect::<Vec<_>>()
                .join(",")
        })
        .unwrap_or_else(|| "-".into());
    Ok((Some(DiskRow {
        disk_number: id.to_string(),
        device_path: path,
        size_bytes: size,
        sector_bytes: sector as u32,
        bus_type: bus,
        removable,
        read_only,
        offline,
        model,
        drive_letters,
    }), denied))
}

#[cfg(windows)]
fn windows_enumerate() -> io::Result<(Vec<DiskRow>, bool)> {
    let letters = windows_letters();
    let mut rows = Vec::new();
    let mut denied = false;
    for id in 0..32 {
        match probe_windows_disk(id, &letters) {
            Ok((Some(row), access_denied)) => {
                if access_denied || row.model == "access_denied" {
                    denied = true;
                }
                rows.push(row);
            }
            Ok((None, access_denied)) => {
                if access_denied {
                    denied = true;
                }
            }
            Err(e) if crate::source::is_access_denied(&e) => {
                denied = true;
            }
            Err(_) => {}
        }
    }
    if rows.is_empty() {
        // Probe PhysicalDrive0 to distinguish "no disks" from access denied.
        match crate::source::win::open_readonly(r"\\.\PhysicalDrive0") {
            Err(e) if crate::source::is_access_denied(&e) => denied = true,
            _ => {}
        }
    }
    Ok((rows, denied))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tsv_header_and_row_are_parseable() {
        let row = DiskRow {
            disk_number: "0".into(),
            device_path: r"\\.\PhysicalDrive0".into(),
            size_bytes: 1024,
            sector_bytes: 512,
            bus_type: "NVMe",
            removable: false,
            read_only: false,
            offline: false,
            model: "Test Disk".into(),
            drive_letters: "C:,D:".into(),
        };
        let table = format_table(&[row]);
        let mut lines = table.lines();
        assert_eq!(lines.next().unwrap(), HEADER);
        let cols: Vec<_> = lines.next().unwrap().split('\t').collect();
        assert_eq!(cols.len(), 10);
        assert_eq!(cols[0], "0");
        assert_eq!(cols[1], r"\\.\PhysicalDrive0");
        assert_eq!(cols[4], "NVMe");
        assert_eq!(cols[9], "C:,D:");
    }

    #[test]
    fn empty_model_and_letters_become_dash() {
        let row = DiskRow {
            disk_number: "1".into(),
            device_path: "/dev/sdb".into(),
            size_bytes: 0,
            sector_bytes: 512,
            bus_type: "USB",
            removable: true,
            read_only: true,
            offline: false,
            model: "   ".into(),
            drive_letters: String::new(),
        };
        assert!(row.tsv().ends_with("-\t-"));
        assert!(row.tsv().contains("\ttrue\ttrue\t"));
    }

    #[cfg(not(windows))]
    #[test]
    fn linux_skips_virtual_block_names() {
        assert!(skip_linux_name("loop0"));
        assert!(skip_linux_name("ram0"));
        assert!(skip_linux_name("zram0"));
        assert!(skip_linux_name("dm-0"));
        assert!(!skip_linux_name("sda"));
        assert!(!skip_linux_name("nvme0n1"));
        assert!(!skip_linux_name("mmcblk0"));
    }
}
