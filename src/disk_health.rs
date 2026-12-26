//! Read-only drive health. Never writes to the source.
use rainy_recover::json::{opt_bool, quote};
use crate::source::{self, BlockSource};
use std::io::{self, Write};
use std::path::Path;

// Binary-crate module: compiled from main.rs.

pub struct Health {
    pub status: &'static str,
    pub predict_failure: Option<bool>,
    pub bus_type: String,
    pub read_only: bool,
    pub recommendation_mn: String,
}

impl Health {
    pub fn to_json(&self) -> String {
        format!(
            "{{\"status\":{},\"predict_failure\":{},\"bus_type\":{},\"read_only\":{},\"recommendation_mn\":{}}}",
            quote(self.status),
            opt_bool(self.predict_failure),
            quote(&self.bus_type),
            if self.read_only { "true" } else { "false" },
            quote(&self.recommendation_mn)
        )
    }
}

fn unknown(reason: &str, bus: &str, read_only: bool) -> Health {
    Health {
        status: "unknown",
        predict_failure: None,
        bus_type: bus.to_owned(),
        read_only,
        recommendation_mn: if reason.is_empty() { recommend("unknown") } else { reason.to_owned() },
    }
}

fn recommend(status: &str) -> String {
    match status {
        "warning" | "critical" => {
            "Дискний эрүүл мэнд муу байна. Гүн хайлт хийхээс өмнө --image-disk ашиглан секторын хуулбар үүсгэхийг зөвлөж байна.".into()
        }
        "healthy" => "Диск хэвийн гэж үзэж байна. Гэсэн ч эх дискийг зөвхөн уншиж, үр дүнг тусдаа дискэнд хадгална уу.".into(),
        _ => "S.M.A.R.T. мэдээлэл уншигдсангүй. USB гүүр эсвэл энэ орчин IOCTL-ийг хаасан байж болно. Боломжтой бол эхлээд диск хуулбарлана уу.".into(),
    }
}

#[allow(dead_code)]
fn recommend_status(status: &str) -> String {
    recommend(status)
}

pub fn query(path: &Path) -> io::Result<Health> {
    let class = source::classify_path(&path.to_string_lossy());
    let file = BlockSource::open_classified(path.to_path_buf(), class.clone(), false)?;
    let read_only = true;
    #[cfg(windows)]
    {
        if file.is_device() {
            return windows_health(&class.open_path, read_only);
        }
    }
    let _ = file;
    Ok(unknown(
        "Энэ эх үүсвэр физик диск биш эсвэл S.M.A.R.T. асуулга дэмжигдэхгүй. Дүрс файлд эрүүл мэндийн төлөв тодорхойгүй.",
        if class.open_path.starts_with("/dev/") { "Linux" } else { "Image" },
        read_only,
    ))
}

pub fn run(path: &Path, json: bool, out: &mut impl Write) -> io::Result<()> {
    let health = query(path).unwrap_or_else(|_| {
        unknown(
            "Дискний эрүүл мэндийг уншиж чадсангүй. Программ эх дискийг өөрчлөөгүй.",
            "Unknown",
            true,
        )
    });
    if json {
        writeln!(out, "{}", health.to_json())?;
    } else {
        writeln!(
            out,
            "status\t{}\npredict_failure\t{:?}\nbus_type\t{}\nread_only\t{}\nrecommendation_mn\t{}",
            health.status, health.predict_failure, health.bus_type, health.read_only, health.recommendation_mn
        )?;
    }
    out.flush()
}

#[cfg(windows)]
fn windows_health(open_path: &str, read_only: bool) -> io::Result<Health> {
    match windows_query(open_path) {
        Ok(h) => Ok(h),
        Err(_) => Ok(unknown(
            "S.M.A.R.T. асуулга амжилтгүй. USB гүүр IOCTL-ийг хаасан байж болно. Эхлээд диск хуулбарлана уу.",
            "Unknown",
            read_only,
        )),
    }
}

#[cfg(windows)]
fn windows_query(open_path: &str) -> io::Result<Health> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    const GENERIC_READ: u32 = 0x8000_0000;
    const FILE_SHARE_READ: u32 = 1;
    const FILE_SHARE_WRITE: u32 = 2;
    const OPEN_EXISTING: u32 = 3;
    const IOCTL_STORAGE_PREDICT_FAILURE: u32 = 0x002D_1100;
    const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x002D_1400;
    const INVALID: isize = -1;

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateFileW(
            name: *const u16,
            access: u32,
            share: u32,
            sec: *mut u8,
            disp: u32,
            flags: u32,
            template: *mut u8,
        ) -> isize;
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
        fn CloseHandle(h: isize) -> i32;
    }

    let wide: Vec<u16> = std::ffi::OsStr::new(open_path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            GENERIC_READ,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null_mut(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    };
    if handle == 0 || handle == INVALID {
        return Err(io::Error::last_os_error());
    }

    let mut predict = [0u8; 516];
    let mut returned = 0u32;
    let predict_ok = unsafe {
        DeviceIoControl(
            handle as *mut c_void,
            IOCTL_STORAGE_PREDICT_FAILURE,
            std::ptr::null(),
            0,
            predict.as_mut_ptr(),
            predict.len() as u32,
            &mut returned,
            std::ptr::null_mut(),
        )
    } != 0;
    let predict_failure = if predict_ok && returned >= 4 {
        Some(u32::from_le_bytes(predict[..4].try_into().unwrap()) != 0)
    } else {
        None
    };

    let mut query = [0u8; 12];
    // STORAGE_DEVICE_PROPERTY = 0, PropertyStandardQuery = 0
    let mut desc = [0u8; 1024];
    let query_ok = unsafe {
        DeviceIoControl(
            handle as *mut c_void,
            IOCTL_STORAGE_QUERY_PROPERTY,
            query.as_ptr(),
            query.len() as u32,
            desc.as_mut_ptr(),
            desc.len() as u32,
            &mut returned,
            std::ptr::null_mut(),
        )
    } != 0;
    unsafe { CloseHandle(handle) };

    let bus_type = if query_ok && returned >= 32 {
        bus_name(u32::from_le_bytes(desc[28..32].try_into().unwrap_or([0; 4])))
    } else {
        "Unknown"
    };
    let status = match predict_failure {
        Some(true) => "critical",
        Some(false) => "healthy",
        None => "unknown",
    };
    Ok(Health {
        status,
        predict_failure,
        bus_type: bus_type.into(),
        read_only: true,
        recommendation_mn: recommend(status),
    })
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn json_shape() {
        let h = unknown("тайлбар", "USB", true);
        let j = h.to_json();
        assert!(j.contains("\"status\":\"unknown\""));
        assert!(j.contains("\"predict_failure\":null"));
        assert!(j.contains("\"read_only\":true"));
        assert!(j.contains("recommendation_mn"));
    }
}
