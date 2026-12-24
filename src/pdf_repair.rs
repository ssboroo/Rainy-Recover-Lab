//! Conservative PDF marker diagnostics; markers inside streams may be false positives.
#[derive(Debug,PartialEq,Eq)]
pub struct Report{pub header:bool,pub eof:bool,pub startxref:Option<u64>,pub classic_xref_target:bool}
pub fn inspect(b:&[u8])->Option<Report>{
 if b.len()>32*1024*1024{return None;}
 let header=b.starts_with(b"%PDF-");
 let tail=&b[b.len().saturating_sub(4096)..];
 let eof=tail.iter().rposition(|v|!v.is_ascii_whitespace()).is_some_and(|i|tail[..=i].ends_with(b"%%EOF"));
 let startxref=tail.windows(9).rposition(|w|w==b"startxref").and_then(|i|{
 let s=tail[i+9..].iter().copied().skip_while(|v|v.is_ascii_whitespace()).take_while(|v|v.is_ascii_digit()).collect::<Vec<_>>();
 std::str::from_utf8(&s).ok()?.parse::<u64>().ok()
 });
 let classic_xref_target=startxref.and_then(|n|usize::try_from(n).ok()).and_then(|n|b.get(n..)).is_some_and(|s|s.starts_with(b"xref")&&s.get(4).is_some_and(u8::is_ascii_whitespace));
 Some(Report{header,eof,startxref,classic_xref_target})
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn valid_marker(){let r=inspect(b"%PDF-1.7\nxref\n0 1\nstartxref\n9\n%%EOF\n").unwrap();assert!(r.header&&r.eof&&r.classic_xref_target);}
 #[test]fn bad_offset(){let r=inspect(b"%PDF-1.7\nstartxref\n9999\n%%EOF").unwrap();assert!(!r.classic_xref_target);}
 #[test]fn missing(){let r=inspect(b"%PDF-1.7\n").unwrap();assert!(!r.eof);assert_eq!(r.startxref,None);}
}
