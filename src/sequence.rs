//! Ordered exact anchors with bounded gaps, for future PRONOM compilation.
pub struct Part<'a> {
    pub bytes: &'a [u8],
    pub min_gap: usize,
    pub max_gap: usize,
}
/// Match from the beginning of a bounded window. Gaps are relative to
/// the previous anchor's end (or window start for the first anchor).
/// None indicates invalid input or exhausted work budget.
pub fn matches(window: &[u8], parts: &[Part<'_>]) -> Option<bool> {
    if window.len() > 65536 || parts.is_empty() || parts.len() > 32 {
        return None;
    }
    let mut ends = vec![0usize];
    let mut budget = 1_000_000usize;
    for part in parts {
        if part.bytes.is_empty() || part.bytes.len() > 128 ||
            part.min_gap > part.max_gap || part.max_gap > 4096 {
            return None;
        }
        let mut next = std::collections::BTreeSet::new();
        for end in ends {
            for gap in part.min_gap..=part.max_gap {
                budget = budget.checked_sub(part.bytes.len())?;
                let start = end.checked_add(gap)?;
                let stop = start.checked_add(part.bytes.len())?;
                if stop > window.len() { break; }
                if window.get(start..stop) == Some(part.bytes) {
                    next.insert(stop);
                }
            }
        }
        if next.is_empty() { return Some(false); }
        ends = next.into_iter().collect();
    }
    Some(true)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordered() {
        let p = [Part{bytes:b"AB",min_gap:0,max_gap:0},
                 Part{bytes:b"CD",min_gap:1,max_gap:3}];
        assert_eq!(matches(b"ABxxCD",&p),Some(true));
        assert_eq!(matches(b"ABCD",&p),Some(false));
        assert_eq!(matches(b"CDxxAB",&p),Some(false));
    }
    #[test]
    fn alternative_anchor_positions() {
        let p = [Part{bytes:b"A",min_gap:0,max_gap:2},
                 Part{bytes:b"B",min_gap:0,max_gap:0}];
        assert_eq!(matches(b"AxAB",&p),Some(true));
    }
    #[test]
    fn rejects_invalid() {
        assert_eq!(matches(b"AB",&[]),None);
        assert_eq!(matches(b"AB",&[Part{bytes:b"A",min_gap:2,max_gap:1}]),None);
    }
}

/// Parse an ordered exact-anchor expression: HEX{min,max}HEX.
/// Initial gap is supplied separately; malformed expressions fail closed.
pub fn expression(window: &[u8], pattern: &str, min: usize, max: usize) -> Option<bool> {
    if !pattern.is_ascii() || pattern.len()>8192 { return None; }
    let mut rest=pattern;
    let mut anchors=Vec::new();
    let mut gaps=Vec::new();
    let mut gap=(min,max);
    loop {
        let end=rest.find('{').unwrap_or(rest.len());
        let hex=&rest[..end];
        if hex.is_empty() || hex.len()%2!=0 || hex.len()>256 || anchors.len()>=32 {return None;}
        let bytes=(0..hex.len()).step_by(2).map(|i|u8::from_str_radix(&hex[i..i+2],16).ok()).collect::<Option<Vec<_>>>()?;
        anchors.push(bytes);gaps.push(gap);
        if end==rest.len(){break;}
        let tail=&rest[end+1..];let close=tail.find('}')?;
        let (a,b)=tail[..close].split_once(',')?;
        gap=(a.parse().ok()?,b.parse().ok()?);
        rest=&tail[close+1..];
    }
    if anchors.iter().map(Vec::len).sum::<usize>()<4{return None;}
    let parts:Vec<_>=anchors.iter().zip(gaps).map(|(bytes,(min_gap,max_gap))|Part{bytes,min_gap,max_gap}).collect();
    matches(window,&parts)
}
#[cfg(test)]
#[test]
fn expression_test(){
    assert_eq!(expression(b"ABxxCD","4142{1,3}4344",0,0),Some(true));
    assert_eq!(expression(b"ABCD","4142{1,3}4344",0,0),Some(false));
    assert_eq!(expression(b"ABCD","4142{3,1}4344",0,0),None);
}
