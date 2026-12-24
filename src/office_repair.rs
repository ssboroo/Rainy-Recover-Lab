//! Classification of CRC-verified stored ZIP entries, not Office document validation.
use crate::zip_repair::Entry;
#[derive(Debug,PartialEq,Eq)]
pub enum Kind{Word,Excel,PowerPoint,Ambiguous,Unknown}
pub fn classify(entries:&[Entry])->Kind{
 let has=|name:&[u8]|entries.iter().any(|e|e.name.as_slice()==name);
 if !has(b"[Content_Types].xml"){return Kind::Unknown;}
 match (has(b"word/document.xml"),has(b"xl/workbook.xml"),has(b"ppt/presentation.xml")){
 (true,false,false)=>Kind::Word,
 (false,true,false)=>Kind::Excel,
 (false,false,true)=>Kind::PowerPoint,
 (false,false,false)=>Kind::Unknown,
 _=>Kind::Ambiguous
 }
}
#[cfg(test)]mod tests{
 use super::*;
 fn entry(n:&[u8])->Entry{Entry{name:n.to_vec(),offset:0,length:1}}
 #[test]fn types(){for (name,kind) in [(b"word/document.xml".as_slice(),Kind::Word),(b"xl/workbook.xml".as_slice(),Kind::Excel),(b"ppt/presentation.xml".as_slice(),Kind::PowerPoint)]{assert_eq!(classify(&[entry(b"[Content_Types].xml"),entry(name)]),kind);}}
 #[test]fn ambiguous(){assert_eq!(classify(&[entry(b"[Content_Types].xml"),entry(b"word/document.xml"),entry(b"xl/workbook.xml")]),Kind::Ambiguous);}
 #[test]fn missing_manifest(){assert_eq!(classify(&[entry(b"word/document.xml")]),Kind::Unknown);}
}
