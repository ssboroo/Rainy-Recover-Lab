//! Minimal JSON helpers. No external crates.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

pub fn quote(s: &str) -> String {
    format!("\"{}\"", escape(s))
}

pub fn opt_u64(v: Option<u64>) -> String {
    v.map(|n| n.to_string()).unwrap_or_else(|| "null".into())
}

pub fn opt_f64(v: Option<f64>) -> String {
    match v {
        Some(n) if n.is_finite() => format!("{n:.3}"),
        _ => "null".into(),
    }
}

pub fn opt_bool(v: Option<bool>) -> String {
    match v {
        Some(true) => "true".into(),
        Some(false) => "false".into(),
        None => "null".into(),
    }
}

pub fn extract_string(json: &str, key: &str) -> Option<String> {
    let pat = format!("\"{key}\"");
    let i = json.find(&pat)?;
    let rest = json[i + pat.len()..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    if rest.starts_with("null") {
        return Some(String::new());
    }
    let rest = rest.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'u' => {
                    let hex: String = chars.by_ref().take(4).collect();
                    let n = u32::from_str_radix(&hex, 16).ok()?;
                    out.push(char::from_u32(n)?);
                }
                other => out.push(other),
            },
            c => out.push(c),
        }
    }
    None
}

pub fn extract_u64(json: &str, key: &str) -> Option<u64> {
    let pat = format!("\"{key}\"");
    let i = json.find(&pat)?;
    let rest = json[i + pat.len()..].trim_start().strip_prefix(':')?.trim_start();
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

pub fn extract_array_objects(json: &str, key: &str) -> Vec<String> {
    let pat = format!("\"{key}\"");
    let Some(i) = json.find(&pat) else { return Vec::new() };
    let rest = json[i + pat.len()..].trim_start();
    let Some(rest) = rest.strip_prefix(':') else { return Vec::new() };
    let rest = rest.trim_start();
    let Some(rest) = rest.strip_prefix('[') else { return Vec::new() };
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = None;
    for (idx, c) in rest.char_indices() {
        match c {
            '{' => {
                if depth == 0 {
                    start = Some(idx);
                }
                depth += 1;
            }
            '}' => {
                depth -= 1;
                if depth == 0 {
                    if let Some(s) = start {
                        out.push(rest[s..=idx].to_owned());
                    }
                }
            }
            ']' if depth == 0 => break,
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_strings() {
        assert_eq!(escape("a\"b\\c"), "a\\\"b\\\\c");
        let j = r#"{"kind":"JPEG","offset":12}"#;
        assert_eq!(extract_string(j, "kind").as_deref(), Some("JPEG"));
        assert_eq!(extract_u64(j, "offset"), Some(12));
    }
    #[test]
    fn objects() {
        let j = r#"{"items":[{"offset":1,"kind":"PNG"},{"offset":2,"kind":"PDF"}]}"#;
        let items = extract_array_objects(j, "items");
        assert_eq!(items.len(), 2);
        assert_eq!(extract_u64(&items[1], "offset"), Some(2));
    }
}
