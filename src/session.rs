//! Portable scan session save/load. Findings only; source bytes are never copied.
use rainy_recover::json::{extract_array_objects, extract_string, extract_u64, quote};
use std::{
    fs,
    io::{self, Write},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub offset: u64,
    pub kind: String,
    pub size: u64,
    pub integrity: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub source: String,
    pub fingerprint: String,
    pub mode: String,
    pub timestamp: u64,
    pub items: Vec<Item>,
}

impl Session {
    pub fn new(source: &str, fingerprint: &str, mode: &str, items: Vec<Item>) -> Self {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        Self {
            source: source.to_owned(),
            fingerprint: fingerprint.to_owned(),
            mode: mode.to_owned(),
            timestamp,
            items,
        }
    }

    pub fn to_json(&self) -> String {
        let mut items = String::from("[");
        for (i, item) in self.items.iter().enumerate() {
            if i > 0 {
                items.push(',');
            }
            items.push_str(&format!(
                "{{\"offset\":{},\"kind\":{},\"size\":{},\"integrity\":{}}}",
                item.offset,
                quote(&item.kind),
                item.size,
                quote(&item.integrity)
            ));
        }
        items.push(']');
        format!(
            "{{\"version\":1,\"source\":{},\"fingerprint\":{},\"mode\":{},\"timestamp\":{},\"items\":{}}}",
            quote(&self.source),
            quote(&self.fingerprint),
            quote(&self.mode),
            self.timestamp,
            items
        )
    }

    pub fn parse(text: &str) -> io::Result<Self> {
        let bad = || io::Error::new(io::ErrorKind::InvalidData, "invalid session file");
        if extract_u64(text, "version") != Some(1) {
            return Err(bad());
        }
        let source = extract_string(text, "source").ok_or_else(bad)?;
        let fingerprint = extract_string(text, "fingerprint").unwrap_or_default();
        let mode = extract_string(text, "mode").unwrap_or_else(|| "deep-scan".into());
        let timestamp = extract_u64(text, "timestamp").unwrap_or(0);
        let mut items = Vec::new();
        for obj in extract_array_objects(text, "items") {
            items.push(Item {
                offset: extract_u64(&obj, "offset").ok_or_else(bad)?,
                kind: extract_string(&obj, "kind").ok_or_else(bad)?,
                size: extract_u64(&obj, "size").unwrap_or(0),
                integrity: extract_string(&obj, "integrity").unwrap_or_else(|| "unknown".into()),
            });
        }
        Ok(Self {
            source,
            fingerprint,
            mode,
            timestamp,
            items,
        })
    }
}

pub fn save(path: &Path, session: &Session) -> io::Result<()> {
    fs::write(path, session.to_json())
}

pub fn load(path: &Path) -> io::Result<Session> {
    let text = fs::read_to_string(path)?;
    Session::parse(&text)
}

pub fn emit(session: &Session, out: &mut impl Write) -> io::Result<()> {
    writeln!(
        out,
        "session\t{}\t{}\t{}\t{}",
        session.source, session.mode, session.timestamp, session.items.len()
    )?;
    for item in &session.items {
        writeln!(
            out,
            "found\t{}\t{}\t{}\t{}",
            item.offset, item.kind, item.size, item.integrity
        )?;
    }
    writeln!(out, "complete")?;
    out.flush()
}

pub fn fingerprint(path: &Path, size: u64) -> String {
    format!("v1-{size}-{}", path.display())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let s = Session::new(
            "disk.img",
            "v1-10",
            "deep-scan",
            vec![Item {
                offset: 4,
                kind: "JPEG".into(),
                size: 28,
                integrity: "extent-checked".into(),
            }],
        );
        let parsed = Session::parse(&s.to_json()).unwrap();
        assert_eq!(parsed.items, s.items);
        assert_eq!(parsed.source, "disk.img");
        assert_eq!(parsed.mode, "deep-scan");
    }
}
