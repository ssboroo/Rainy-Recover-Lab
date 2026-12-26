use crate::source::BlockSource;
use std::{collections::HashSet,io::{self,Read,Write}};

// Corruption detection only. Never treat an imported session as trusted.
#[cfg(any(test,all(windows,target_pointer_width="64")))]
pub fn session_header(identity:&str,rows:&[(String,u64)])->String {
    let mut sum=14695981039346656037u64;
    for (kind,offset) in rows {
        for b in kind.bytes().chain([0]).chain(offset.to_le_bytes()) {
            sum=(sum^u64::from(b)).wrapping_mul(1099511628211);
        }
    }
    format!("RAINY2 {identity} {} {sum:016X}",rows.len())
}

#[test]
fn saved_selection_detects_changes(){
    let mut rows=parse(&b"JPEG 1\nPNG 8000000000000"[..],8000000000001).unwrap();
    let header=session_header("image",&rows);
    assert_ne!(header,session_header("other",&rows));
    rows.reverse();
    assert_ne!(header,session_header("image",&rows));
    rows.reverse();
    rows[0].1+=1;
    assert_ne!(header,session_header("image",&rows));
    rows[0].1-=1;
    rows[0].0="ZIP".into();
    assert_ne!(header,session_header("image",&rows));
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput,"expected 1-4096 distinct supported decimal offsets")
}

fn parse(input:impl Read, size:u64) -> io::Result<Vec<(String,u64)>> {
    let mut text=String::new();
    input.take(131073).read_to_string(&mut text)?;
    if text.len()>131072 {return Err(invalid());}
    let mut seen=HashSet::new();
    let mut selections=Vec::new();
    for line in text.lines() {
        let mut fields=line.split_ascii_whitespace();
        let kind=fields.next().ok_or_else(invalid)?;
        let offset=fields.next().and_then(|v|v.parse::<u64>().ok()).ok_or_else(invalid)?;
        if fields.next().is_some() || !super::exportable(kind)
            || offset>=size || !seen.insert(offset) || selections.len()>=4096 {
            return Err(invalid());
        }
        selections.push((kind.to_owned(),offset));
    }
    if selections.is_empty(){return Err(invalid());}
    Ok(selections)
}

fn execute(input:impl Read,size:u64,out:&mut impl Write,
    mut export:impl FnMut(&str,u64,&mut Vec<u8>)->io::Result<()>)->io::Result<()> {
    let selections=parse(input,size)?;
    let mut ok=0;
    let mut failed=0;
    for (kind,offset) in selections {
        let mut receipt=Vec::new();
        match export(&kind,offset,&mut receipt) {
            Ok(()) => {out.write_all(&receipt)?;ok+=1;}
            Err(e) => {
                failed+=1;
                writeln!(out,"failed\t{offset}\t{kind}\t{:?}",e.kind())?;
                if !matches!(e.kind(),io::ErrorKind::AlreadyExists|io::ErrorKind::InvalidData) {
                    out.flush()?;
                    return Err(e);
                }
            }
        }
        out.flush()?;
    }
    writeln!(out,"summary\t{ok}\t{failed}")?;
    if failed>0 {return Err(io::Error::other("some candidates were not exported"));}
    Ok(())
}

pub fn run(file:BlockSource,size:u64,drive:&str,out:&mut impl Write)->io::Result<()> {
    let mut target=super::export::BatchTarget::default();
    let mut input=String::new();
    io::stdin().lock().take(131073).read_to_string(&mut input)?;
    if input.len()>131072{return Err(invalid());}
    #[cfg(all(windows,target_pointer_width="64"))]
    {
        let (header,body)=if input.starts_with("RAINY1 ") || input.starts_with("RAINY2 ") {
            let (h,b)=input.split_once('\n').ok_or_else(invalid)?;
            (Some(h.trim_end_matches('\r')),b)
        } else {(None,input.as_str())};
        let rows=parse(body.as_bytes(),size)?;
        if let Err(err)=super::export::session(&file,drive,&rows,header,&mut target,out) {
            for (kind,offset) in &rows {
                writeln!(out,"failed\t{offset}\t{kind}\t{:?}",err.kind())?;
            }
            out.flush()?;
            return Err(err);
        }
        input=body.to_owned();
    }
    execute(input.as_bytes(),size,out,|kind,offset,receipt|
        super::export::run_pinned(file.try_clone()?,kind,offset,drive,receipt,&mut target))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_entire_invalid_selection_before_writing(){
        for s in ["","PNG 0\nJPEG 0","ZIP 1\nPNG 9","ZIP 0 path","RAR 1"] {
            assert!(execute(s.as_bytes(),9,&mut Vec::new(),|_,_,_|panic!()).is_err());
        }
    }
    #[test]
    fn continue_invalid_but_stop_on_io_failure(){
        for (err,total) in [(io::ErrorKind::InvalidData,3),(io::ErrorKind::PermissionDenied,2)]{
            let mut calls=0;
            assert!(execute(&b"PNG 1\nZIP 2\nJPEG 3"[..],4,&mut Vec::new(),|_,off,_|{
                calls+=1;
                if off==2 {Err(err.into())} else {Ok(())}
            }).is_err());
            assert_eq!(calls,total);
        }
    }
    #[test]
    fn success_reports_every_offset(){
        let mut out=Vec::new();
        execute(&b"JPEG 0\nPNG 8000000000000"[..],8000000000001,&mut out,
            |kind,off,w|writeln!(w,"{kind} {off}")).unwrap();
        assert_eq!(out,b"JPEG 0\nPNG 8000000000000\nsummary\t2\t0\n");
    }
}
