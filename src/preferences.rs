//! Portable application defaults, deliberately excluding media and source-specific edits.
use crate::{engine::*,m2::{PRESETS,validate_rects,CapabilityCache,CapabilityIdentity}};
use std::{fs,path::{Path,PathBuf}};

pub fn default_export()->ExportSettings{ExportSettings{width:1920,height:1080,encoder:Encoder::Hevc,fps:None,duration_ms:None,duration_policy:DurationPolicy::Shortest,main_slot:0,qp:22,audio_slot:None,audio_track:0,background:[0,0,0]}}
#[derive(Clone,serde::Serialize,serde::Deserialize)]
pub struct EditorDefaults{pub version:u32,pub export:ExportSettings,pub rects:Vec<PixelRect>,pub preset:Option<usize>,pub margin:u32,pub gap:u32}
impl Default for EditorDefaults{
 fn default()->Self{Self{version:1,export:default_export(),rects:preset_layout(Preset::Horizontal2,1920,1080,0,0).unwrap(),preset:Some(1),margin:0,gap:0}}
}
impl EditorDefaults{
 pub fn from_json(data:&[u8])->Option<Self>{
  let mut p:Self=serde_json::from_slice(data).ok()?;
  if p.version!=1||!(1..=4).contains(&p.rects.len())||p.export.qp>51||p.export.fps.is_some_and(|r|!r.valid())||p.export.duration_ms.is_some_and(|v|v==0||v>1_000_000_000_000)||[p.margin,p.gap].iter().any(|v|*v>8192||v%2!=0)||p.margin*2>=p.export.width.min(p.export.height){return None}
  validate_rects(&p.rects,p.export.width,p.export.height).ok()?;
  if let Some(i)=p.preset{let preset=*PRESETS.get(i)?;if preset_layout(preset,1920,1080,0,0).ok()?.len()!=p.rects.len(){return None}}
  p.export.audio_slot=None;p.export.audio_track=0;p.export.main_slot=0;Some(p)
 }
}
pub fn reset_encoding(e:&mut ExportSettings){let d=default_export();e.encoder=d.encoder;e.qp=d.qp;}
pub fn reset_timing(e:&mut ExportSettings){let d=default_export();e.main_slot=d.main_slot;e.fps=d.fps;e.duration_ms=d.duration_ms;e.duration_policy=d.duration_policy;}
/// Normal window bounds in desktop screen pixels, maximize state, pane ratio (thousandths).
pub fn valid_placement(p:&[i32;6])->bool{
 let w=i64::from(p[2])-i64::from(p[0]);let h=i64::from(p[3])-i64::from(p[1]);
 (200..=32768).contains(&w)&&(150..=32768).contains(&h)&&p[..4].iter().all(|x|(-100000..=100000).contains(x))&&(0..=1).contains(&p[4])&&(0..=1000).contains(&p[5])
}
pub fn save_json<T:serde::Serialize>(path:&Path,value:&T)->std::io::Result<()>{
 let bytes=serde_json::to_vec_pretty(value).map_err(std::io::Error::other)?;
 let temp=path.with_extension(format!("{}.tmp",std::process::id()));
 fs::write(&temp,bytes)?;
 let result=fs::rename(&temp,path);
 if result.is_err(){let _=fs::remove_file(&temp);}
 result
}

/// Ordinary launches reserve a path without creating a folder. Explicit diagnostics
/// retain the previous test report format and opt in to compression.
pub fn session_path(root:&Path,id:&str,diagnostics:bool)->PathBuf{
 if diagnostics{root.join(format!("m2-results-{id}"))}else{root.join("logs").join(format!("session-{id}"))}
}
pub fn finish_session(path:&Path,status:&str)->std::io::Result<()>{
 if path.is_dir(){fs::write(path.join("last-status.txt"),status)?;}Ok(())
}
pub fn capability_cache_path(root:&Path)->PathBuf{root.join("nvenc-capabilities.json")}
/// Preserve the real probe result even if the cache cannot be persisted. Never
/// cache ambiguous failures or identities, and surface the reason to the operator.
pub fn store_capability_result(root:&Path,identity:Option<CapabilityIdentity>,mask:u32,complete:bool)->String{
 let cache=capability_cache_path(root);
 let Some(identity)=identity else{return "probe; cache not saved (GPU or FFmpeg identity unavailable)".into()};
 if !complete||mask==0||mask&!7!=0{
  if let Err(e)=fs::remove_file(&cache){if e.kind()!=std::io::ErrorKind::NotFound{return format!("probe; cache invalidation failed: {e}")}}
  return "probe; cache not saved (incomplete or no usable encoder)".into()
 }
 match save_json(&cache,&CapabilityCache{identity,mask}){
  Ok(())=>"probe; cache saved".into(),
  Err(e)=>format!("probe; cache not saved: {e}"),
 }
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn preferences_roundtrip_and_invalid(){
  let mut p=EditorDefaults::default();p.margin=12;p.gap=8;p.export.background=[255,128,15];p.export.encoder=Encoder::Av1;p.export.qp=19;p.export.fps=Some(Rate{num:24,den:1});p.export.audio_slot=Some(1);p.export.main_slot=1;
  p.rects=preset_layout(Preset::Horizontal2,1920,1080,12,8).unwrap();
  let q=EditorDefaults::from_json(&serde_json::to_vec(&p).unwrap()).unwrap();
  assert_eq!(q.rects,p.rects);assert_eq!(q.export.background,[255,128,15]);assert_eq!(q.export.encoder,Encoder::Av1);assert_eq!(q.export.qp,19);assert_eq!(q.export.audio_slot,None);assert_eq!(q.export.main_slot,0);
  p.margin=3;assert!(EditorDefaults::from_json(&serde_json::to_vec(&p).unwrap()).is_none());assert!(EditorDefaults::from_json(b"bad").is_none());
 }
 #[test]fn reset_groups_independent(){let mut e=default_export();e.background=[10,20,30];e.width=1280;e.height=720;e.encoder=Encoder::Av1;e.qp=17;e.fps=Some(Rate{num:60,den:1});e.duration_ms=Some(5000);e.audio_slot=Some(1);reset_encoding(&mut e);assert_eq!(e.encoder,Encoder::Hevc);assert_eq!(e.qp,22);assert_eq!(e.fps.unwrap().num,60);reset_timing(&mut e);assert_eq!(e.fps,None);assert_eq!(e.duration_ms,None);assert_eq!(e.background,[10,20,30]);assert_eq!(e.width,1280);assert_eq!(e.audio_slot,Some(1));}
 #[test]fn placement_validation(){assert!(valid_placement(&[-1800,100,-620,860,1,340]));assert!(!valid_placement(&[0,0,0,0,1,340]));assert!(!valid_placement(&[0,0,1180,760,0,1200]));}
 #[test]fn replace_portable_settings(){let p=std::env::temp_dir().join(format!("dotstack-settings-test-{}.json",std::process::id()));save_json(&p,&[1]).unwrap();save_json(&p,&[2]).unwrap();assert_eq!(serde_json::from_slice::<Vec<u32>>(&fs::read(&p).unwrap()).unwrap(),vec![2]);fs::remove_file(p).unwrap();}

 #[test]fn normal_session_is_lazy_and_diagnostic_is_explicit(){
  let root=std::env::temp_dir().join(format!("dotstack-session-{}",std::process::id()));
  let normal=session_path(&root,"fresh",false);let diagnostic=session_path(&root,"test",true);
  assert_eq!(normal,root.join("logs/session-fresh"));assert_eq!(diagnostic,root.join("m2-results-test"));
  finish_session(&normal,"idle").unwrap();assert!(!normal.exists());
  fs::create_dir_all(&normal).unwrap();finish_session(&normal,"finished").unwrap();assert_eq!(fs::read_to_string(normal.join("last-status.txt")).unwrap(),"finished");fs::remove_dir_all(root).unwrap();
 }
 #[test]fn definitive_cache_is_portable_and_failure_visible(){
  use crate::m2::{CAPABILITY_SCHEMA,cached_capability};
  let dir=std::env::temp_dir().join(format!("dotstack-capability-test-{}",std::process::id()));
  fs::create_dir_all(&dir).unwrap();
  let id=CapabilityIdentity{schema:CAPABILITY_SCHEMA,ffmpeg:"ffmpeg.exe".into(),size:1,modified_ns:"1".into(),gpu:"GPU-X, driver".into()};
  assert!(store_capability_result(&dir,Some(id.clone()),3,true).contains("cache saved"));
  let path=capability_cache_path(&dir);assert_eq!(cached_capability(&fs::read(&path).unwrap(),&id),Some(3));
  assert!(store_capability_result(&dir,Some(id.clone()),7,true).contains("cache saved"));
  assert_eq!(cached_capability(&fs::read(&path).unwrap(),&id),Some(7));
  assert!(store_capability_result(&dir,Some(id.clone()),3,false).contains("not saved"));assert!(!path.exists());
  assert!(store_capability_result(&dir,None,3,true).contains("identity unavailable"));assert!(!path.exists());
  assert!(store_capability_result(&dir.join("missing"),Some(id),3,true).contains("not saved"));
  fs::remove_dir_all(dir).unwrap();
 }
}
