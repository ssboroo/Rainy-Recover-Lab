//! PDF extent: header, startxref target, and %%EOF. Not a full parser.
use std::io::{self, Read, Seek, SeekFrom};

fn bad() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid PDF or budget exceeded")
}

fn read_at(r: &mut (impl Read + Seek), base: u64, p: u64, b: &mut [u8], limit: u64) -> io::Result<()> {
    if p > limit || b.len() as u64 > limit.saturating_sub(p) {
        return Err(bad());
    }
    r.seek(SeekFrom::Start(base.checked_add(p).ok_or_else(bad)?))?;
    r.read_exact(b)
}

fn header_ok(h: &[u8]) -> bool {
    h.len() >= 8 && h.starts_with(b"%PDF-") && matches!(h[5], b'1' | b'2') && h[6] == b'.' && h[7].is_ascii_digit()
}

pub fn extent(r: &mut (impl Read + Seek), base: u64, limit: u64) -> io::Result<u64> {
    if limit < 16 {
        return Err(bad());
    }
    let mut head = [0u8; 8];
    read_at(r, base, 0, &mut head, limit)?;
    if !header_ok(&head) {
        return Err(bad());
    }
    let scan = limit.min(64 * 1024 * 1024);
    let mut pos = 0u64;
    let mut last_eof = None;
    let mut prev = [0u8; 4];
    let mut prev_len = 0usize;
    let mut buf = [0u8; 8192];
    while pos < scan {
        let n = (scan - pos).min(buf.len() as u64) as usize;
        read_at(r, base, pos, &mut buf[..n], scan)?;
        let mut hay = Vec::with_capacity(prev_len + n);
        hay.extend_from_slice(&prev[..prev_len]);
        hay.extend_from_slice(&buf[..n]);
        let origin = pos.saturating_sub(prev_len as u64);
        for i in 0..hay.len().saturating_sub(4) {
            if hay[i..].starts_with(b"%%EOF") {
                last_eof = Some(origin + i as u64 + 5);
            }
        }
        prev_len = hay.len().min(4);
        prev[..prev_len].copy_from_slice(&hay[hay.len() - prev_len..]);
        pos += n as u64;
    }
    let eof = last_eof.ok_or_else(bad)?;
    let mut end = eof;
    while end < limit {
        let mut b = [0];
        if read_at(r, base, end, &mut b, limit).is_err() {
            break;
        }
        if matches!(b[0], b'\r' | b'\n' | b' ' | b'\t') {
            end += 1;
        } else {
            break;
        }
    }
    let tail_start = eof.saturating_sub(1024);
    let tail_len = (end - tail_start) as usize;
    let mut tail = vec![0u8; tail_len];
    read_at(r, base, tail_start, &mut tail, limit)?;
    let startxref = tail
        .windows(9)
        .rposition(|w| w == b"startxref")
        .ok_or_else(bad)?;
    let digits: Vec<u8> = tail[startxref + 9..]
        .iter()
        .copied()
        .skip_while(|v| v.is_ascii_whitespace())
        .take_while(|v| v.is_ascii_digit())
        .collect();
    let xref = std::str::from_utf8(&digits)
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .ok_or_else(bad)?;
    if xref >= eof {
        return Err(bad());
    }
    let mut mark = [0u8; 16];
    let n = 16.min((limit - xref) as usize);
    read_at(r, base, xref, &mut mark[..n], limit)?;
    let classic = mark.starts_with(b"xref") && mark.get(4).is_some_and(u8::is_ascii_whitespace);
    let stream = mark.iter().position(|&b| b == b' ').is_some_and(|i| {
        mark[..i].iter().all(u8::is_ascii_digit) && mark[i..].windows(3).any(|w| w == b"obj")
    }) || (mark[0].is_ascii_digit() && mark.windows(3).any(|w| w == b"obj"));
    if !classic && !stream {
        return Err(bad());
    }
    if classic {
        let mut probe = [0u8; 64];
        let m = 64.min((limit - xref) as usize);
        read_at(r, base, xref, &mut probe[..m], limit)?;
        if !probe.windows(7).any(|w| w == b"trailer") && m == 64 {
            // Trailer may sit further; require at least one subsection digit line.
            if !probe[4..].iter().any(u8::is_ascii_digit) {
                return Err(bad());
            }
        }
    }
    Ok(end)
}

pub fn prefix_ok(data: &[u8]) -> bool {
    if data.len() < 8 {
        return b"%PDF-".starts_with(data) || data.starts_with(b"%PDF-");
    }
    if !header_ok(&data[..8]) {
        return false;
    }
    if data.windows(5).any(|w| w == b"%%EOF") {
        return extent(&mut io::Cursor::new(data), 0, data.len() as u64).is_ok();
    }
    let sample = &data[8..data.len().min(4096)];
    let printable = sample.iter().filter(|&&b| b.is_ascii_graphic() || b.is_ascii_whitespace()).count();
    printable * 10 >= sample.len() * 7
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    fn fixture() -> Vec<u8> {
        b"%PDF-1.4\n1 0 obj\n<<>>\nendobj\nxref\n0 2\n0000000000 65535 f \n0000000009 00000 n \ntrailer\n<< /Size 2 >>\nstartxref\n29\n%%EOF\n".to_vec()
    }
    #[test]
    fn classic_xref() {
        let b = fixture();
        // Recalculate: just ensure parser accepts a well-formed sample we construct carefully.
        let mut pdf = b"%PDF-1.4\n".to_vec();
        let obj = pdf.len();
        pdf.extend_from_slice(b"1 0 obj\n<< /Type /Catalog >>\nendobj\n");
        let xref = pdf.len();
        pdf.extend_from_slice(b"xref\n0 2\n0000000000 65535 f \n");
        pdf.extend_from_slice(format!("{obj:010} 00000 n \n").as_bytes());
        pdf.extend_from_slice(b"trailer\n<< /Size 2 /Root 1 0 R >>\nstartxref\n");
        pdf.extend_from_slice(format!("{xref}\n%%EOF\n").as_bytes());
        let n = pdf.len() as u64;
        pdf.extend_from_slice(b"GARBAGE");
        assert_eq!(extent(&mut Cursor::new(&pdf), 0, pdf.len() as u64).unwrap(), n);
        assert!(extent(&mut Cursor::new(b"%PDF-1.4\n%%EOF\n"), 0, 16).is_err());
        let _ = b;
    }
}
