//! Bounded RIFF container checks. Structural evidence only.
use std::io::{self,Read,Seek,SeekFrom};
fn bad()->io::Error{io::Error::new(io::ErrorKind::InvalidData,"unsupported RIFF structure")}
pub fn extent(r:&mut(impl Read+Seek),base:u64,limit:u64,kind:&str)->io::Result<u64>{
    if limit<12{return Err(bad());}
    let mut head=[0;12];
    r.read_exact(&mut head)?;
    let form=match kind{"WAV"=>b"WAVE","WEBP"=>b"WEBP","AVI"=>b"AVI ",_=>return Err(bad())};
    if &head[..4]!=b"RIFF" || &head[8..]!=form{return Err(bad());}
    let end=u32::from_le_bytes(head[4..8].try_into().unwrap()) as u64+8;
    if end>limit || end<20 || end%2!=0{return Err(bad());}
    let mut p=12u64;
    let(mut header,mut content)=(false,false);
    for _ in 0..65536 {
        if p==end {break;}
        if p+8>end{return Err(bad());}
        r.seek(SeekFrom::Start(base.checked_add(p).ok_or_else(bad)?))?;
        let mut h=[0;8];r.read_exact(&mut h)?;
        let n=u32::from_le_bytes(h[4..].try_into().unwrap()) as u64;
        p+=8+n+(n&1);
        if p>end{return Err(bad());}
        match (kind,&h[..4]){
            ("WAV",b"fmt ") if n>=16=>header=true,
            ("WAV",b"data") if header && n>0=>content=true,
            ("AVI",b"LIST") if n>4=>{
                let mut id=[0;4];r.read_exact(&mut id)?;
                if &id==b"hdrl"{header=true;}
                if &id==b"movi" && header{content=true;}
            }
            ("WEBP",b"VP8 ") if n>=10=>{
                let mut v=[0;10];r.read_exact(&mut v)?;
                if v[3..6]==[157,1,42]{header=true;content=true;}
            }
            ("WEBP",b"VP8L") if n>=5=>{
                let mut v=[0];r.read_exact(&mut v)?;
                if v[0]==47{header=true;content=true;}
            }
            _=>{}
        }
    }
    if p!=end || !header || !content{return Err(bad());}
    r.seek(SeekFrom::Start(base.checked_add(end-1).ok_or_else(bad)?))?;
    r.read_exact(&mut [0])?;
    Ok(end)
}

#[cfg(test)]
mod tests{
    use super::*;
    use std::io::Cursor;
    #[test]
    fn wav_padding_and_bounds(){
        let mut b=b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0".to_vec();
        b.extend([0;16]);b.extend(b"data\x01\0\0\0x\0tail");
        assert_eq!(extent(&mut Cursor::new(&b),0,50,"WAV").unwrap(),46);
        assert!(extent(&mut Cursor::new(&b),0,45,"WAV").is_err());
        assert!(extent(&mut Cursor::new(&b),0,50,"AVI").is_err());
        b[40]=4;
        assert!(extent(&mut Cursor::new(&b),0,50,"WAV").is_err());
    }
    #[test]
    fn webp_and_avi(){
        let b=b"RIFF\x12\0\0\0WEBPVP8L\x05\0\0\0\x2f1234\0";
        assert_eq!(extent(&mut Cursor::new(b),0,26,"WEBP").unwrap(),26);
        let b=b"RIFF\x20\0\0\0AVI LIST\x06\0\0\0hdrl00LIST\x06\0\0\0movi00";
        assert_eq!(extent(&mut Cursor::new(b),0,40,"AVI").unwrap(),40);
    }
}
