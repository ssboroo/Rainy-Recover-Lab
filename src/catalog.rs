use std::collections::BTreeMap;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum State { Discovered, Unverified, ExtentChecked(u64) }
#[derive(Debug,PartialEq,Eq)]
pub enum Error { Capacity, Duplicate, Missing, Finished, NotFinished, InvalidExtent, NotEligible, AlreadyChecked }
#[derive(Debug)]
struct Entry {state:State,selected:bool}
pub struct Catalog { entries:BTreeMap<(u64,String),Entry>, limit:usize, image_len:u64, finished:bool }
impl Catalog {
 pub fn new(image_len:u64,limit:usize)->Self{Self{entries:BTreeMap::new(),limit,image_len,finished:false}}
 pub fn found(&mut self,offset:u64,kind:&str)->Result<(),Error>{
  if self.finished{return Err(Error::Finished);}
  if offset>=self.image_len||kind.is_empty()||kind.len()>32{return Err(Error::InvalidExtent);}
  let key=(offset,kind.to_owned());
  if self.entries.contains_key(&key){return Err(Error::Duplicate);}
  if self.entries.len()>=self.limit{return Err(Error::Capacity);}
  self.entries.insert(key,Entry{state:State::Discovered,selected:false});Ok(())
 }
 pub fn checked(&mut self,offset:u64,kind:&str,length:Option<u64>)->Result<(),Error>{
  if self.finished{return Err(Error::Finished);}
  let e=self.entries.get_mut(&(offset,kind.to_owned())).ok_or(Error::Missing)?;
  if e.state!=State::Discovered{return Err(Error::AlreadyChecked);}
  e.state=match length{Some(n) if n>0&&offset.checked_add(n).is_some_and(|end|end<=self.image_len)=>State::ExtentChecked(n),Some(_)=>return Err(Error::InvalidExtent),None=>State::Unverified};Ok(())
 }
 pub fn finish(&mut self)->Result<(),Error>{
  if self.entries.values().any(|e|e.state==State::Discovered){return Err(Error::NotFinished);}
  self.finished=true;Ok(())
 }
 pub fn select(&mut self,offset:u64,kind:&str,selected:bool)->Result<(),Error>{
  let e=self.entries.get_mut(&(offset,kind.to_owned())).ok_or(Error::Missing)?;
  if selected&&!matches!(e.state,State::ExtentChecked(_)){return Err(Error::NotEligible);}
  e.selected=selected;Ok(())
 }
 pub fn selected(&self)->Result<impl Iterator<Item=(u64,&str,u64)>+'_ ,Error>{
  if !self.finished{return Err(Error::NotFinished);}
  Ok(self.entries.iter().filter_map(|((o,k),e)|match e.state{State::ExtentChecked(n) if e.selected=>Some((*o,k.as_str(),n)),_=>None}))
 }
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn lifecycle(){let mut c=Catalog::new(100,2);c.found(1,"PNG").unwrap();assert_eq!(c.finish(),Err(Error::NotFinished));c.checked(1,"PNG",Some(20)).unwrap();c.select(1,"PNG",true).unwrap();assert!(c.selected().is_err());c.finish().unwrap();assert_eq!(c.selected().unwrap().collect::<Vec<_>>(),vec![(1,"PNG",20)]);}
 #[test]fn limits(){let mut c=Catalog::new(100,1);c.found(1,"PNG").unwrap();assert_eq!(c.found(1,"PNG"),Err(Error::Duplicate));assert_eq!(c.found(2,"ZIP"),Err(Error::Capacity));assert_eq!(c.checked(1,"PNG",Some(100)),Err(Error::InvalidExtent));}
 #[test]fn unverified(){let mut c=Catalog::new(100,1);c.found(1,"PNG").unwrap();c.checked(1,"PNG",None).unwrap();assert_eq!(c.select(1,"PNG",true),Err(Error::NotEligible));c.finish().unwrap();assert_eq!(c.found(2,"ZIP"),Err(Error::Finished));}
}
