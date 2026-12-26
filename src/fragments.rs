//! Read ordered physical extents as one logical stream, never pad a hole.
use std::io::{self, Read, Seek, SeekFrom};

fn invalid()->io::Error {
    io::Error::new(io::ErrorKind::InvalidInput,"invalid fragment map")
}
pub struct Chain<R> {
    input:R,
    parts:Vec<(u64,u64,u64)>,
    pub len:u64,
    pos:u64,
}
impl<R> Chain<R> {
    pub fn new(input:R,size:u64,map:&str)->io::Result<Self>{
        Self::parse(input, size, map, 2)
    }

    // A deleted FAT entry carries an exact length even for one cluster.
    // The independent --fragments interface still requires two or more.
    pub fn from_fat(input:R,size:u64,map:&str)->io::Result<Self>{
        Self::parse(input, size, map, 1)
    }

    fn parse(input:R,size:u64,map:&str,min_parts:usize)->io::Result<Self>{
        let mut parts=Vec::new();
        let mut len=0u64;
        for field in map.split(',') {
            let (start,n)=field.split_once(':').ok_or_else(invalid)?;
            let start=start.parse::<u64>().map_err(|_|invalid())?;
            let n=n.parse::<u64>().map_err(|_|invalid())?;
            let end=start.checked_add(n).ok_or_else(invalid)?;
            if n==0 || end>size || parts.len()>=1024 ||
               parts.iter().any(|&(_,a,b)|a<end && start<b) {return Err(invalid());}
            parts.push((len,start,end));
            len=len.checked_add(n).filter(|v|*v<=1u64<<32).ok_or_else(invalid)?;
        }
        if parts.len()<min_parts {return Err(invalid());}
        Ok(Self{input,parts,len,pos:0})
    }
}
impl<R> Seek for Chain<R> {
    fn seek(&mut self,s:SeekFrom)->io::Result<u64>{
        self.pos=match s {
            SeekFrom::Start(n)=>Some(n),
            SeekFrom::Current(n)=>self.pos.checked_add_signed(n),
            SeekFrom::End(n)=>self.len.checked_add_signed(n),
        }.ok_or_else(invalid)?;
        Ok(self.pos)
    }
}
impl<R:Read+Seek> Read for Chain<R>{
    fn read(&mut self,b:&mut [u8])->io::Result<usize>{
        if b.is_empty() || self.pos>=self.len{return Ok(0);}
        let i=self.parts.partition_point(|p|p.0<=self.pos)-1;
        let (logical,start,end)=self.parts[i];
        let at=start+(self.pos-logical);
        self.input.seek(SeekFrom::Start(at))?;
        let n=(end-at).min(b.len() as u64) as usize;
        let got=self.input.read(&mut b[..n])?;
        if got==0{return Err(io::ErrorKind::UnexpectedEof.into());}
        self.pos+=got as u64;
        Ok(got)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    #[test]
    fn reconstruct_and_seek(){
        let mut c=Chain::new(Cursor::new(b"def--abc"),8,"5:3,0:3").unwrap();
        let mut bytes=vec![];
        c.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes,b"abcdef");
        c.seek(SeekFrom::End(-4)).unwrap();
        let mut v=[0;3];c.read_exact(&mut v).unwrap();
        assert_eq!(&v,b"cde");
    }
    #[test]
    fn reject_invalid(){
        for map in ["","1:2","1:1,2:0","1:3,3:2","2:2,7:2","0:1,18446744073709551615:3"]{
            assert!(Chain::new((),8,map).is_err());
        }
    }
    #[test]
    fn no_padding(){
        let mut c=Chain::new(Cursor::new(b"ab"),4,"0:2,2:2").unwrap();
        assert!(c.read_to_end(&mut vec![]).is_err());
    }
}
