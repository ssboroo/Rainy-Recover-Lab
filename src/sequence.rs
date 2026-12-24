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
