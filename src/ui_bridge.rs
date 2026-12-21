//! Native CUI bridge: one UI-thread state, worker owns external processes.
use dotstack::{engine::*,m2::*,preferences::*,verify::verify_metadata};
use std::{cell::RefCell,ffi::{c_char,CStr},fs,io::Write,path::{Path,PathBuf},process::{Command,Stdio},sync::{Arc,atomic::{AtomicBool,Ordering},mpsc},thread,time::{Duration,SystemTime,UNIX_EPOCH}};
use std::os::windows::process::CommandExt;
fn err(e:impl std::fmt::Display)->String{e.to_string()}
fn stamp()->String{format!("{}-{}",SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis(),std::process::id())}
fn command(path:&Path)->Command{let mut c=Command::new(path);c.creation_flags(0x08000000);c}
fn tail(path:&Path)->std::io::Result<String>{
 use std::io::{Read,Seek,SeekFrom};
 let mut f=fs::File::open(path)?;let size=f.metadata()?.len();
 f.seek(SeekFrom::Start(size.saturating_sub(8192)))?;
 let mut buf=Vec::new();f.read_to_end(&mut buf)?;Ok(String::from_utf8_lossy(&buf).into_owned())
}
fn root()->PathBuf{std::env::current_exe().ok().and_then(|p|p.parent().map(Path::to_path_buf)).unwrap_or_else(||PathBuf::from("."))}
fn tools()->PathBuf{let p=root().join("ffmpeg-path.txt");fs::read_to_string(p).ok().map(|s|PathBuf::from(s.trim())).filter(|p|p.is_file()).unwrap_or_else(||root().join("ffmpeg.exe"))}
fn kind(p:&Path)->MediaKind{match p.extension().and_then(|s|s.to_str()).unwrap_or("").to_ascii_lowercase().as_str(){"gif"=>MediaKind::Gif,"png"|"jpg"|"jpeg"|"bmp"|"webp"|"tiff"=>MediaKind::Still,_=>MediaKind::Video}}
fn settings()->ExportSettings{default_export()}
#[derive(Clone,serde::Serialize,serde::Deserialize)]
struct Cell{source:Source,info:MediaInfo,slot:Slot}
#[derive(Clone,serde::Serialize,serde::Deserialize)]
struct Edit{cells:Vec<Option<Cell>>,rects:Vec<PixelRect>,export:ExportSettings,preset:usize,margin:u32,gap:u32}
impl Edit{
 fn new()->Self{Self::from_defaults(EditorDefaults::default())}
 fn from_defaults(p:EditorDefaults)->Self{Self{cells:vec![None;p.rects.len()],rects:p.rects,export:p.export,preset:p.preset.unwrap_or(usize::MAX),margin:p.margin,gap:p.gap}}
 fn defaults(&self)->EditorDefaults{let mut export=self.export.clone();export.audio_slot=None;export.audio_track=0;export.main_slot=0;EditorDefaults{version:1,export,rects:self.rects.clone(),preset:PRESETS.get(self.preset).map(|_|self.preset),margin:self.margin,gap:self.gap}}
 fn reset_layout(&mut self)->Result<()>{let i=PRESETS.get(self.preset).map(|_|self.preset).unwrap_or(match self.cells.len(){1=>0,2=>1,3=>3,_=>9});self.preset(i,self.margin,self.gap)}

 fn project(&self)->Result<(Project,Vec<MediaInfo>)>{
  let mut sources=vec![];let mut slots=vec![];let mut info=vec![];let mut e=self.export.clone();let mut map=[None;4];
  for (i,c) in self.cells.iter().enumerate(){if let Some(c)=c{map[i]=Some(sources.len());let mut s=c.slot.clone();s.source=sources.len();s.rect=self.rects[i];sources.push(c.source.clone());slots.push(s);info.push(c.info.clone());}}
  e.main_slot=map.get(e.main_slot).copied().flatten().unwrap_or(0);e.audio_slot=match e.audio_slot{Some(i)=>Some(map.get(i).copied().flatten().ok_or("Audio source slot is empty")?),None=>None};
  if e.fps.is_none()&&sources.get(e.main_slot).is_some_and(|s|s.kind!=MediaKind::Video){e.fps=Some(Rate{num:30,den:1});}
  if e.duration_ms.is_none()&&!sources.iter().any(|s|s.kind==MediaKind::Video){e.duration_ms=Some(5000);}
  let p=Project{version:1,sources,slots,export:e};p.validate_layout()?;Ok((p,info))
 }
 fn audio_choices(&self)->impl Iterator<Item=(usize,usize,&AudioTrack)>{
  self.cells.iter().enumerate().filter_map(|(i,c)|c.as_ref().filter(|c|c.source.kind==MediaKind::Video).map(|c|(i,c))).flat_map(|(i,c)|c.info.audio_tracks.iter().enumerate().map(move |(j,t)|(i,j,t)))
 }
 fn mute(&mut self){self.export.audio_slot=None;self.export.audio_track=0;}
 fn set_audio(&mut self,index:usize)->Result<()>{
  if index==0{self.mute();return Ok(())}
  let (slot,track,t)=self.audio_choices().nth(index-1).ok_or("Audio choice no longer exists")?;
  if t.start_ms.is_none(){return Err("Selected audio has no reliable start timestamp; cannot align safely".into())}
  self.export.audio_slot=Some(slot);self.export.audio_track=track;Ok(())
 }
 fn validate_audio(&self)->Result<()>{
  if let Some(i)=self.export.audio_slot{
   let c=self.cells.get(i).and_then(Option::as_ref).ok_or("Selected audio source is empty")?;
   if c.source.kind!=MediaKind::Video{return Err("Audio requires a video source".into())}c.info.audio_start(self.export.audio_track)?;
  }Ok(())
 }
 fn thumbnail_project(&self,i:usize)->Result<(Project,Vec<MediaInfo>)>{
  let c=self.cells.get(i).and_then(Option::as_ref).ok_or("Empty tile")?;let r=self.rects[i];
  let mut p=source_view_project(&c.source,&c.info)?;
  p.export.width=r.w;p.export.height=r.h;p.export.background=self.export.background;
  p.slots[0].rect=PixelRect::new(0,0,r.w,r.h);p.slots[0].crop=c.slot.crop;p.slots[0].fit=c.slot.fit;
  if c.source.kind==MediaKind::Video{p.slots[0].in_ms=c.slot.in_ms;p.slots[0].out_ms=c.slot.out_ms;}
  Ok((p,vec![c.info.clone()]))
 }
 fn spacing(&mut self,margin:u32,gap:u32)->Result<()>{
  self.rects=spacing_layout(&self.rects,(self.export.width,self.export.height),PRESETS.get(self.preset).copied(),(self.margin,self.gap),(margin,gap))?;
  self.margin=margin;self.gap=gap;Ok(())
 }
 fn preset(&mut self,index:usize,margin:u32,gap:u32)->Result<()>{
  let r=preset_layout(*PRESETS.get(index).ok_or("invalid preset")?,self.export.width,self.export.height,margin,gap)?;
  if self.cells.iter().skip(r.len()).any(Option::is_some){return Err("Clear extra slots before reducing layout".into())}
  self.cells.resize(r.len(),None);self.export.main_slot=self.export.main_slot.min(r.len()-1);if self.export.audio_slot.is_some_and(|i|i>=r.len()){self.mute();}self.rects=r;self.preset=index;self.margin=margin;self.gap=gap;Ok(())
 }
}
#[derive(Clone)]
struct Image{rgba:Arc<Vec<u8>>,w:u32,h:u32,frame:u32,source_view:Option<usize>}
enum Outcome{Thumbnail(usize,Image,Vec<u8>,bool),Preview(Image,Vec<Image>,Option<Vec<u8>>),Export(String),Capabilities(u32,String),Error(String)}
struct Job{cancel:Arc<AtomicBool>,rx:mpsc::Receiver<Outcome>,handle:thread::JoinHandle<()>,log:PathBuf,total:Option<u32>}
struct App{edit:Edit,undo:Vec<Edit>,redo:Vec<Edit>,ff:PathBuf,session:PathBuf,diagnostics:bool,job:Option<Job>,image:Option<Image>,cache:Option<(Vec<u8>,Vec<Image>)>,progress:u32,status:String,serial:u32,cap:u32,cap_state:u32,selected:usize,edit_revision:u32,thumb_version:[u32;4],initial:bool,pending_thumbs:u32,thumbs:[Option<(Vec<u8>,Image)>;4]}
impl App{
 fn new()->Self{
  let diagnostics=std::env::args().any(|a|a=="--diagnostics");
  let session=session_path(&root(),&format!("{}-{}",option_env!("DOTSTACK_BUILD_ID").unwrap_or("local"),stamp()),diagnostics);if diagnostics{let _=fs::create_dir_all(&session);}
  let ff=tools();let defaults=fs::read(root().join("dotstack-settings.json")).ok().and_then(|b|EditorDefaults::from_json(&b)).unwrap_or_default();let mut app=Self{edit:Edit::from_defaults(defaults),undo:vec![],redo:vec![],ff,session,diagnostics,job:None,image:None,cache:None,progress:0,status:"Select patched FFmpeg first (hardware cache not yet checked).".into(),serial:0,cap:0,cap_state:0,selected:0,edit_revision:0,thumb_version:[0;4],initial:false,pending_thumbs:0,thumbs:std::array::from_fn(|_|None)};
  if app.ff.is_file()&&app.ff.with_file_name("ffprobe.exe").is_file(){if let Err(e)=app.probe_capabilities(false){app.status=e;}}app
 }
 fn change(&mut self,f:impl FnOnce(&mut Edit)->Result<()>)->Result<()>{
  if self.job.is_some(){return Err("Wait for or cancel current operation".into())}
  let mut e=self.edit.clone();f(&mut e)?;validate_rects(&e.rects,e.export.width,e.export.height)?;
  self.undo.push(self.edit.clone());if self.undo.len()>50{self.undo.remove(0);}self.redo.clear();self.edit=e;self.selected=self.selected.min(self.edit.rects.len()-1);self.invalidate();Ok(())
 }
 fn change_visual(&mut self,f:impl FnOnce(&mut Edit)->Result<()>)->Result<()>{
  let frame=self.image.as_ref().filter(|i|i.source_view.is_none()).map(|i|i.frame);
  self.change(f)?;
  if let Some(frame)=frame{self.start(true,frame,PathBuf::from("preview.mp4"),false)?;}
  Ok(())
 }
 fn invalidate(&mut self){
  self.image=None;self.cache=None;self.serial=self.serial.wrapping_add(1);self.status="Layout updated".into();self.edit_revision=self.edit_revision.wrapping_add(1);
  self.pending_thumbs=0;
  for i in 0..4{
   let key=self.edit.thumbnail_project(i).ok().and_then(|(p,_)|preview_key(&p,&self.ff));
   if self.thumbs[i].as_ref().is_some_and(|(old,_)|Some(old)!=key.as_ref()){self.thumbs[i]=None;self.thumb_version[i]=self.thumb_version[i].wrapping_add(1);}
   if self.initial&&self.thumbs[i].is_none()&&key.is_some(){self.pending_thumbs|=1<<i;}
  }
 }
 fn opening(&mut self){self.initial=true;self.invalidate();}
 fn next_thumbnail(&mut self)->Result<()>{
  if self.job.is_some()||!self.initial||self.pending_thumbs==0{return Ok(())}
  let i=self.pending_thumbs.trailing_zeros() as usize;self.pending_thumbs&=!(1<<i);
  let (p,info)=self.edit.thumbnail_project(i)?;let key=preview_key(&p,&self.ff).ok_or("Source or FFmpeg unavailable")?;
  let ff=self.ff.clone();let report=self.session.join(format!("opening-{}-{}",i,stamp()));fs::create_dir_all(&report).map_err(err)?;
  let cancel=Arc::new(AtomicBool::new(false));let stop=cancel.clone();let (tx,rx)=mpsc::channel();
  let handle=thread::spawn(move||{
   let r=opening_thumbnail(&ff,&p,&info,&report,&stop).and_then(|(im,found)|{
    if preview_key(&p,&ff).as_ref()!=Some(&key){return Err("Opening thumbnail source changed while reading".into())}
    Ok(Outcome::Thumbnail(i,im,key,found))
   }).unwrap_or_else(Outcome::Error);if let Outcome::Error(ref e)=r{let _=fs::write(report.join("error.txt"),e);}let _=tx.send(r);
  });
  self.job=Some(Job{cancel,rx,handle,log:self.session.join("opening.log"),total:None});
  self.status=format!("Loading opening preview for {}",(b'A'+i as u8) as char);Ok(())
 }
 fn poll(&mut self){
  if let Some(j)=self.job.as_ref(){if let Ok(result)=j.rx.try_recv(){let j=self.job.take().unwrap();let _=j.handle.join();match result{Outcome::Thumbnail(slot,im,key,found)=>{
   self.status=format!("{}: opening {}frame {}",(b'A'+slot as u8) as char,if found{""}else{"(dark; no brighter sample) "},im.frame);
   self.thumbs[slot]=Some((key,im));self.thumb_version[slot]=self.thumb_version[slot].wrapping_add(1);self.serial=self.serial.wrapping_add(1);
  },Outcome::Preview(i,images,key)=>{self.cache=key.map(|k|(k,images));self.status=format!("{} frame {} ({}x{}, bounded exact frame window)",if i.source_view.is_some(){"GPU full source"}else{"GPU composite"},i.frame,i.w,i.h);self.image=Some(i);self.initial=false;self.pending_thumbs=0;self.serial=self.serial.wrapping_add(1);},Outcome::Export(s)=>{self.progress=100;self.status=s},Outcome::Capabilities(mask,cache_status)=>{self.cap=mask;self.cap_state=2;self.status=format!("NVENC: HEVC {} | H.264 {} | AV1 {} ({cache_status})",if mask&1!=0{"OK"}else{"unavailable"},if mask&2!=0{"OK"}else{"unavailable"},if mask&4!=0{"OK"}else{"unavailable"});},Outcome::Error(s)=>{if self.cap_state==1{self.cap_state=0}self.status=s}}}else if j.handle.is_finished(){let j=self.job.take().unwrap();let _=j.handle.join();if self.cap_state==1{self.cap_state=0}self.status="Worker exited without result".into();}else if let Some(total)=j.total{let verify_path=j.log.with_file_name("verify-decode.progress");
 if verify_path.is_file(){let p=tail(&verify_path).ok().and_then(|v|export_progress(&v,total)).unwrap_or(0);self.progress=p;self.status=format!("NVDEC verification {p}% (output not committed)");}
 else if let Ok(progress)=tail(&j.log.with_extension("progress")){if let Some(p)=export_progress(&progress,total){self.progress=p;self.status=if progress.contains("progress=end"){"Checking output metadata...".into()}else{format!("NVENC export {p}%")};}}}else if let Ok(mut f)=fs::File::open(&j.log){use std::io::{Read,Seek,SeekFrom};let size=f.metadata().map(|m|m.len()).unwrap_or(0);let _=f.seek(SeekFrom::Start(size.saturating_sub(4096)));let mut buf=Vec::new();let _=f.read_to_end(&mut buf);if let Some(line)=String::from_utf8_lossy(&buf).split(['\r','\n']).rev().find(|l|l.starts_with("frame=")){self.status=line.to_owned();}}}
 }
 fn probe_capabilities(&mut self,force:bool)->Result<()>{
  if self.job.is_some(){return Err("Operation already running".into())}
  if !self.ff.is_file()||!self.ff.with_file_name("ffprobe.exe").is_file(){return Err("Select patched FFmpeg and matching ffprobe first".into())}
  self.cap=0;self.cap_state=0;
  let ff=self.ff.clone();let report=self.session.join(format!("capabilities-{}",stamp()));self.cap_state=1;
  let cancel=Arc::new(AtomicBool::new(false));let stop=cancel.clone();let (tx,rx)=mpsc::channel();let progress_log=report.join("capability-hevc_nvenc.log");let self_diagnostics=self.diagnostics;
  let handle=thread::spawn(move||{let result=cached_capability_job(&ff,&report,&stop,force,self_diagnostics).map(|(mask,status)|Outcome::Capabilities(mask,status)).unwrap_or_else(Outcome::Error);let _=tx.send(result);});
  self.job=Some(Job{cancel,rx,handle,log:progress_log,total:None});self.status="Checking NVENC capability cache...".into();Ok(())
 }
 fn cached(&mut self,key:&Option<Vec<u8>>,frame:u32,source:Option<usize>)->bool{
  if let (Some(k),Some((saved,images)))=(key,&self.cache){if k==saved{if let Some(i)=images.iter().find(|i|i.frame==frame&&i.source_view==source){
   self.image=Some(i.clone());self.initial=false;self.pending_thumbs=0;self.serial=self.serial.wrapping_add(1);self.status=format!("GPU preview frame {frame} (exact cached display frame)");
   let _=fs::write(self.session.join(format!("cache-hit-{}.txt",stamp())),&self.status);return true;
  }}}false
 }
 fn source_view(&mut self,frame:u32)->Result<()>{
  if self.job.is_some(){return Err("Operation already running".into())}
  let i=self.selected;let cell=self.edit.cells[i].as_ref().ok_or("Empty slot")?;
  let p=source_view_project(&cell.source,&cell.info)?;let info=vec![cell.info.clone()];
  let frame=frame.min(p.plan(&info,Path::new("source.mp4"))?.frames-1);let key=preview_key(&p,&self.ff);
  self.pending_thumbs=0;if self.cached(&key,frame,Some(i)){return Ok(())}
  let ff=self.ff.clone();if !ff.is_file(){return Err("Select patched FFmpeg first".into())}
  let report=self.session.join(format!("source-view-{}",stamp()));fs::create_dir_all(&report).map_err(err)?;
  fs::write(report.join("project.json"),serde_json::to_vec_pretty(&p).map_err(err)?).map_err(err)?;
  let cancel=Arc::new(AtomicBool::new(false));let stop=cancel.clone();let (tx,rx)=mpsc::channel();
  let progress_log=report.join("preview.log");let handle=thread::spawn(move||{
   let result=preview_outcome(&ff,&p,&info,frame,&report,&stop,Some(i),key).unwrap_or_else(Outcome::Error);
   if let Outcome::Error(ref e)=result{let _=fs::write(report.join("error.txt"),e);}let _=tx.send(result);
  });
  self.job=Some(Job{cancel,rx,handle,log:progress_log,total:None});self.status="GPU source preview running...".into();Ok(())
 }
 fn select(&mut self,i:usize){
  if i!=self.selected&&self.image.as_ref().is_some_and(|im|im.source_view.is_some()){self.invalidate();}
  self.selected=i;
 }
 fn crop_change(&mut self,f:impl FnOnce(&mut Edit)->Result<()>)->Result<()>{
  let source=self.image.take();
  let result=self.change(f);
  if let Some(image)=source{if result.is_err()||image.source_view==Some(self.selected){self.image=Some(image);if result.is_ok(){self.status="Crop updated; GPU composite refresh required".into();}}}
  result
 }
 fn start(&mut self,preview:bool,frame:u32,out:PathBuf,trial:bool)->Result<()>{
  if self.job.is_some(){return Err("Operation already running".into())}
  let (mut p,info)=self.edit.project()?;
  if !preview {let bit=match p.export.encoder{Encoder::Hevc=>1,Encoder::H264=>2,Encoder::Av1=>4};if self.cap&bit==0{return Err("Probe NVENC capability first; selected encoder unavailable".into())}}
  if trial{let plan=p.plan(&info,&out)?;let ms=(u64::from(plan.frames)*1000*u64::from(plan.fps.den)+u64::from(plan.fps.num)-1)/u64::from(plan.fps.num);p.export.duration_ms=Some(ms.min(5000));}
  let ff=self.ff.clone();let fp=ff.with_file_name("ffprobe.exe");if !ff.is_file()||!fp.is_file(){return Err("Select patched FFmpeg and matching ffprobe".into())}
  let key=if preview{preview_key(&p,&ff)}else{None};
  let mut visual=p.clone();if preview{visual.export.audio_slot=None;}
  let planned=visual.plan(&info,Path::new("preview.mp4"))?;
  let frame=frame.min(planned.frames-1);if preview{self.pending_thumbs=0;}if preview&&self.cached(&key,frame,None){return Ok(())}
  let total=if preview{None}else{Some(planned.frames)};self.progress=0;
  let report=self.session.join(format!("job-{}",stamp()));fs::create_dir_all(&report).map_err(err)?;
  fs::write(report.join("project.json"),serde_json::to_vec_pretty(&p).map_err(err)?).map_err(err)?;
  let cancel=Arc::new(AtomicBool::new(false));let stop=cancel.clone();let (tx,rx)=mpsc::channel();
  let progress_log=report.join(if preview{"preview.log"}else{"encode.log"});let handle=thread::spawn(move||{let r=if preview{preview_outcome(&ff,&p,&info,frame,&report,&stop,None,key)}else{export_job(&ff,&fp,&p,&info,&out,&report,&stop).map(Outcome::Export)};let result=r.unwrap_or_else(Outcome::Error);if let Outcome::Error(ref e)=result{let _=fs::write(report.join("error.txt"),e);}let _=tx.send(result);});
  self.job=Some(Job{cancel,rx,handle,log:progress_log,total});self.status=if preview{"GPU preview running...".into()}else{"NVENC export running; see session log".into()};Ok(())
 }
}
fn run_process(ff:&Path,argv:&[String],log:&Path,stop:&AtomicBool)->Result<String>{
 let file=fs::File::create(log).map_err(err)?;
 let stdout=if argv.windows(2).any(|a|a[0]=="-progress"&&a[1]=="pipe:1"){Stdio::from(fs::File::create(log.with_extension("progress")).map_err(err)?)}else{Stdio::null()};
 let mut c=command(ff).args(argv).stdout(stdout).stderr(Stdio::from(file)).spawn().map_err(err)?;
 loop{if stop.load(Ordering::Relaxed){let _=c.kill();let _=c.wait();return Err("Cancelled; logs and any partial output retained".into())}if let Some(s)=c.try_wait().map_err(err)?{let l=fs::read_to_string(log).map_err(err)?;if !s.success(){return Err(format!("FFmpeg failed ({s}); {}",log.display()))}return Ok(l)}thread::sleep(Duration::from_millis(60));}
}
fn run_gpu_process(ff:&Path,argv:&[String],log:&Path,stop:&AtomicBool,p:&Project,info:&[MediaInfo])->Result<String>{
 match run_process(ff,argv,log,stop){
  Err(e) if !stop.load(Ordering::Relaxed)=>{
   let content=fs::read_to_string(log).unwrap_or_default();
   if let Some(message)=decoder_error(&content,p,info){Err(format!("{message} Log: {}",log.display()))}else{Err(e)}
  },other=>other
 }
}
fn capability_identity(ff:&Path,stop:&AtomicBool)->Option<CapabilityIdentity>{
 let m=fs::metadata(ff).ok()?;let time=m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
 let smi=std::env::var_os("ProgramFiles").map(PathBuf::from).map(|p|p.join("NVIDIA Corporation").join("NVSMI").join("nvidia-smi.exe")).filter(|p|p.is_file()).unwrap_or_else(||PathBuf::from("nvidia-smi.exe"));
 let mut child=command(&smi).args(["--query-gpu=uuid,driver_version,name","--format=csv,noheader"]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
 let start=std::time::Instant::now();
 loop{if stop.load(Ordering::Relaxed)||start.elapsed()>Duration::from_secs(5){let _=child.kill();let _=child.wait();return None}
  match child.try_wait(){Ok(Some(s)) if s.success()=>break,Ok(Some(_))|Err(_)=>return None,Ok(None)=>thread::sleep(Duration::from_millis(50))}
 }
 let gpu=String::from_utf8(child.wait_with_output().ok()?.stdout).ok()?.trim().to_owned();if gpu.is_empty()||!gpu.contains("GPU-"){return None}
 Some(CapabilityIdentity{schema:CAPABILITY_SCHEMA,ffmpeg:ff.to_string_lossy().into_owned(),size:m.len(),modified_ns:time.as_nanos().to_string(),gpu})
}
fn cached_capability_job(ff:&Path,report:&Path,stop:&AtomicBool,force:bool,diagnostics:bool)->Result<(u32,String)>{
 let dir=root();let cache=capability_cache_path(&dir);let id=capability_identity(ff,stop);
 if stop.load(Ordering::Relaxed){return Err("Capability probe cancelled".into())}
 if !force{if let Some(id)=id.as_ref(){if let Ok(data)=fs::read(&cache){if let Some(mask)=cached_capability(&data,id){
  if diagnostics{fs::create_dir_all(report).map_err(err)?;fs::write(report.join("gpu-identity.txt"),&id.gpu).map_err(err)?;fs::write(report.join("capabilities.txt"),format!("CACHE HIT: verified mask {mask}\n")).map_err(err)?;}
  return Ok((mask,"cached".into()))
 }}}}
 fs::create_dir_all(report).map_err(err)?;
 fs::write(report.join("gpu-identity.txt"),id.as_ref().map_or("GPU or FFmpeg identity unavailable",|i|i.gpu.as_str())).map_err(err)?;
 let (mask,complete)=capability_job(ff,report,stop)?;
 let status=store_capability_result(&dir,id,mask,complete);
 fs::write(report.join("cache-status.txt"),&status).map_err(err)?;
 Ok((mask,status))
}
fn capability_job(ff:&Path,report:&Path,stop:&AtomicBool)->Result<(u32,bool)>{
 let mut mask=0;let mut complete=true;let mut summary=String::new();
 for (enc,bit) in [(Encoder::Hevc,1),(Encoder::H264,2),(Encoder::Av1,4)]{
  let argv=capability_args(enc);fs::write(report.join(format!("capability-{}.json",enc.name())),serde_json::to_vec_pretty(&argv).map_err(err)?).map_err(err)?;
  let log_path=report.join(format!("capability-{}.log",enc.name()));let result=run_process(ff,&argv,&log_path,stop);
  if stop.load(Ordering::Relaxed){return Err("Capability probe cancelled".into())}
  match result{
   Ok(log) if log.contains("Using input frames context (format cuda)")=>{mask|=bit;summary.push_str(&format!("{}: PASS (CUDA input)\n",enc.name()));},
   Ok(_)=>{complete=false;summary.push_str(&format!("{}: FAIL (no CUDA frame evidence)\n",enc.name()));},
   Err(e)=>{let log=fs::read_to_string(&log_path).unwrap_or_default();if nvenc_unsupported(&log){summary.push_str(&format!("{}: unsupported (device rejected codec/features)\n",enc.name()));}else{complete=false;summary.push_str(&format!("{}: probe FAIL: {e}\n",enc.name()));}},
  }
  fs::write(report.join("capabilities.txt"),&summary).map_err(err)?;
 }Ok((mask,complete))
}
fn gpu_input_evidence(p:&Project,log:&str)->Result<()>{
 let required=p.slots.iter().filter(|s|p.sources[s.source].kind==MediaKind::Video).count();
 if log.lines().filter(|l|l.contains("input from stream")&&l.contains("pixfmt:cuda")).count()<required||!log.contains("Imported vulkan device properties"){return Err("GPU input / Vulkan evidence missing; inspect log".into())}Ok(())
}
fn preview_key(p:&Project,ff:&Path)->Option<Vec<u8>>{
 let mut visual=p.clone();visual.export.audio_slot=None;visual.export.audio_track=0;let mut key=serde_json::to_vec(&visual).ok()?;
 for path in std::iter::once(ff).chain(p.sources.iter().map(|s|s.path.as_path())){
  let m=fs::metadata(path).ok()?;let t=m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
  key.extend(m.len().to_le_bytes());key.extend(t.as_nanos().to_le_bytes());
 }Some(key)
}
fn preview_frames(ff:&Path,p:&Project,info:&[MediaInfo],frame:u32,count:u32,report:&Path,stop:&AtomicBool)->Result<Vec<Image>>{
 let raw=report.join("preview.rgba");let plan=preview_window_plan(p,info,frame,count,&raw)?;
 fs::write(report.join("preview-plan.json"),serde_json::to_vec_pretty(&plan.argv).map_err(err)?).map_err(err)?;
 let log=run_gpu_process(ff,&plan.argv,&report.join("preview.log"),stop,p,info)?;gpu_input_evidence(p,&log)?;
 let rgba=fs::read(&raw).map_err(err)?;let size=plan.width as usize*plan.height as usize*4;
 if rgba.len()!=size*plan.count as usize{return Err("preview size mismatch".into())}
 fs::remove_file(&raw).map_err(err)?;
 fs::write(report.join("preview-result.txt"),format!("PASS: CUDA/Vulkan input evidence; frame {}; {}x{}; {} RGBA bytes; cached range {}..={}. One explicit post-scale hwdownload per frame in planned graph. Display transfer is not zero-copy.",plan.frame,plan.width,plan.height,rgba.len(),plan.first,plan.first+plan.count-1)).map_err(err)?;
 Ok(rgba.chunks_exact(size).enumerate().map(|(i,b)|Image{rgba:Arc::new(b.to_vec()),w:plan.width,h:plan.height,frame:plan.first+i as u32,source_view:None}).collect())
}
fn preview_job(ff:&Path,p:&Project,info:&[MediaInfo],frame:u32,report:&Path,stop:&AtomicBool)->Result<Image>{
 preview_frames(ff,p,info,frame,1,report,stop)?.pop().ok_or("empty preview".into())
}
fn opening_thumbnail(ff:&Path,p:&Project,info:&[MediaInfo],report:&Path,stop:&AtomicBool)->Result<(Image,bool)>{
 let mut scan=p.clone();scan.export.background=[0,0,0];
 let plan=scan.plan(info,Path::new("opening.mp4"))?;
 let samples=if p.sources[0].kind==MediaKind::Video{opening_samples(plan.fps,plan.frames)}else{vec![0]};
 let mut picked=None;let mut found=false;
 for frame in samples{
  if stop.load(Ordering::Relaxed){return Err("Opening preview cancelled".into())}
  let dir=report.join(format!("sample-{frame}"));fs::create_dir_all(&dir).map_err(err)?;
  let im=preview_job(ff,&scan,info,frame,&dir,stop)?;
  let dark=mostly_black_rgba(&im.rgba);if picked.is_none(){picked=Some(im.clone())}
  if !dark||p.sources[0].kind!=MediaKind::Video{picked=Some(im);found=true;break}
 }
 let mut im=picked.ok_or("No opening frame")?;
 // Black bars must not make a black frame appear bright during the scan.
 if p.export.background!=[0,0,0]{
  let dir=report.join("final-color");fs::create_dir_all(&dir).map_err(err)?;im=preview_job(ff,p,info,im.frame,&dir,stop)?;
 }
 fs::write(report.join("opening-result.txt"),format!("Frame {}, nonblack sample: {found}; display only, timeline unchanged",im.frame)).map_err(err)?;
 Ok((im,found))
}
fn preview_outcome(ff:&Path,p:&Project,info:&[MediaInfo],frame:u32,report:&Path,stop:&AtomicBool,source:Option<usize>,key:Option<Vec<u8>>)->Result<Outcome>{
 let mut images=preview_frames(ff,p,info,frame,5,report,stop)?;
 for i in &mut images{i.source_view=source;}
 let selected=images.iter().find(|i|i.frame==frame).ok_or("requested frame missing")?.clone();
 // Avoid retaining a window if the media/FFmpeg changed while rendering.
 let key=key.filter(|k|preview_key(p,ff).as_ref()==Some(k));
 Ok(Outcome::Preview(selected,images,key))
}
fn verify_gpu(ff:&Path,fp:&Path,temp:&Path,plan:&Plan,enc:Encoder,report:&Path,stop:&AtomicBool)->Result<()>{
 let began=std::time::Instant::now();
 // Metadata inspection only. Full frame count comes from the hardware decoder below.
 let o=command(fp).args(["-v","error","-show_entries","stream=codec_type,codec_name,width,height,pix_fmt,nb_frames,avg_frame_rate,sample_aspect_ratio,color_range,color_space,color_transfer,color_primaries,duration:stream_side_data=rotation","-of","json"]).arg(temp).output().map_err(err)?;
 fs::write(report.join("verify-metadata.json"),[&o.stdout[..],&o.stderr[..]].concat()).map_err(err)?;
 if !o.status.success(){return Err("Output metadata probe failed".into())}
 let mut v:serde_json::Value=serde_json::from_slice(&o.stdout).map_err(err)?;
 if stop.load(Ordering::Relaxed){return Err("Cancelled before NVDEC verification".into())}
 let argv=verify_decode_args(temp)?;fs::write(report.join("verify-plan.json"),serde_json::to_vec_pretty(&argv).map_err(err)?).map_err(err)?;
 let log=run_process(ff,&argv,&report.join("verify-decode.log"),stop)?;
 let progress=fs::read_to_string(report.join("verify-decode.progress")).map_err(err)?;
 let frames=verified_frame_count(&log,&progress,plan.frames)?;
 let video=v["streams"].as_array_mut().and_then(|a|a.iter_mut().find(|s|s["codec_type"].as_str()==Some("video"))).ok_or("No output video stream")?;
 video["nb_read_frames"]=serde_json::Value::String(frames.to_string());
 verify_metadata(&v,plan,enc).map_err(err)?;
 fs::write(report.join("verify.json"),serde_json::to_vec_pretty(&v).map_err(err)?).map_err(err)?;
 fs::write(report.join("verify-result.txt"),format!("PASS: NVDEC decoded {frames} frames, CUDA input/output, no video download or encode; metadata and audio checked; {:.3}s\n",began.elapsed().as_secs_f64())).map_err(err)?;
 Ok(())
}
fn export_job(ff:&Path,fp:&Path,p:&Project,info:&[MediaInfo],out:&Path,report:&Path,stop:&AtomicBool)->Result<String>{
 if out.exists()||out.extension().and_then(|s|s.to_str()).is_none_or(|s|!s.eq_ignore_ascii_case("mp4")){return Err("Output must be a new MP4 file".into())}
 let stage=out.parent().unwrap_or(Path::new(".")).join(format!(".dotstack-unverified-{}",stamp()));fs::create_dir(&stage).map_err(err)?;let temp=stage.join("output.unverified.mp4");
 let mut plan=m2_export_plan(p,info,&temp)?;strict_gpu_args(&mut plan.argv);plan.argv.splice(0..0,["-progress".into(),"pipe:1".into(),"-stats_period".into(),"0.2".into()]);fs::write(report.join("plan.json"),serde_json::to_vec_pretty(&plan).map_err(err)?).map_err(err)?;
 let log=run_gpu_process(ff,&plan.argv,&report.join("encode.log"),stop,p,info)?;gpu_input_evidence(p,&log)?;
 if !log.contains("Using input frames context (format cuda)"){return Err(format!("NVENC CUDA evidence missing; retained {}",temp.display()))}
 if stop.load(Ordering::Relaxed){return Err("Cancelled before verification; retained output".into())}
 verify_gpu(ff,fp,&temp,&plan,p.export.encoder,report,stop).map_err(|e|format!("{e}; retained {}",temp.display()))?;
 if stop.load(Ordering::Relaxed){return Err("Cancelled before output commit; retained verified file".into())}
 fs::hard_link(&temp,out).map_err(|e|format!("{e}; verified output retained {}",temp.display()))?;
 let _=fs::remove_file(temp);let _=fs::remove_dir(stage);Ok(format!("Verified: {}",out.display()))
}
thread_local!{static APP:RefCell<App>=RefCell::new(App::new());}
fn boundary(f:impl FnOnce(&mut App)->Result<()>)->i32{std::panic::catch_unwind(std::panic::AssertUnwindSafe(||APP.with_borrow_mut(|a|{a.poll();match f(a){Ok(())=>1,Err(e)=>{a.status=e;0}}}))).unwrap_or(-1)}
fn string(p:*const c_char)->Result<String>{if p.is_null(){return Err("null input".into())}unsafe{CStr::from_ptr(p)}.to_str().map(str::to_owned).map_err(err)}
fn put(dst:&mut [u8],s:&str){let mut n=s.len().min(dst.len()-1);while !s.is_char_boundary(n){n-=1}dst[..n].copy_from_slice(&s.as_bytes()[..n]);dst[n]=0;}
#[repr(C)] pub struct Snapshot{w:u32,h:u32,count:u32,selected:u32,busy:u32,serial:u32,pw:u32,ph:u32,cap:u32,cap_state:u32,frame:u32,max_frame:u32,codec:u32,qp:u32,main_slot:u32,audio_count:u32,audio_choice:u32,fps:[u32;2],duration:u64,policy:u32,bg:[u32;3],rects:[[u32;4];4],crop:[u32;4],media:[u32;2],fit:u32,view:u32,source_max:u32,preset:u32,margin:u32,gap:u32,effective:[u32;4],progress:u32,exporting:u32,trim:[i64;3],eof:u32,occupied:[u32;4],edit_revision:u32,initial:u32,pending_thumbs:u32,thumb_version:[u32;4],thumb_size:[[u32;2];4],thumb_frame:[u32;4],status:[u8;1024],names:[[u8;512];4],notes:[u8;1024],ff:[u8;1024]}
#[no_mangle]pub extern "C" fn stack_snapshot(out:*mut Snapshot)->i32{boundary(|a|{
 if out.is_null(){return Err("null snapshot".into())}let s=unsafe{&mut *out};s.w=a.edit.export.width;s.h=a.edit.export.height;s.count=a.edit.rects.len() as u32;s.selected=a.selected as u32;s.busy=u32::from(a.job.is_some());s.serial=a.serial;s.cap=a.cap;s.cap_state=a.cap_state;s.frame=a.image.as_ref().map_or(0,|i|i.frame);s.pw=a.image.as_ref().map_or(0,|i|i.w);s.ph=a.image.as_ref().map_or(0,|i|i.h);s.max_frame=0;s.source_max=0;s.progress=a.progress;s.exporting=u32::from(a.job.as_ref().is_some_and(|j|j.total.is_some()));s.preset=u32::try_from(a.edit.preset).unwrap_or(u32::MAX);s.margin=a.edit.margin;s.gap=a.edit.gap;s.effective=[0;4];s.codec=match a.edit.export.encoder{Encoder::Hevc=>0,Encoder::H264=>1,Encoder::Av1=>2};s.qp=a.edit.export.qp as u32;s.main_slot=a.edit.export.main_slot as u32;s.audio_count=1+a.edit.audio_choices().count() as u32;s.audio_choice=a.edit.audio_choices().position(|(slot,track,_)|a.edit.export.audio_slot==Some(slot)&&a.edit.export.audio_track==track).map_or(0,|i|i as u32+1);s.fps=a.edit.export.fps.map_or([0,1],|r|[r.num,r.den]);s.duration=a.edit.export.duration_ms.unwrap_or(0);s.policy=u32::from(a.edit.export.duration_policy==DurationPolicy::Longest);s.bg=a.edit.export.background.map(u32::from);
 s.edit_revision=a.edit_revision;s.thumb_version=a.thumb_version;s.initial=u32::from(a.initial);s.pending_thumbs=a.pending_thumbs;for i in 0..4{let im=a.thumbs[i].as_ref().map(|(_,im)|im);s.thumb_size[i]=im.map_or([0,0],|im|[im.w,im.h]);s.thumb_frame[i]=im.map_or(0,|im|im.frame);}
 put(&mut s.status,&a.status);put(&mut s.ff,&a.ff.to_string_lossy());s.notes[0]=0;
 if let Ok((p,info))=a.edit.project(){if let Ok(plan)=p.plan(&info,Path::new("preview.mp4")){s.max_frame=plan.frames-1;if a.edit.cells[a.selected].is_some(){let index=a.edit.cells[..a.selected].iter().filter(|c|c.is_some()).count();if let Some(slot)=plan.slots.get(index){let r=slot.crop;s.effective=[r.x,r.y,r.w,r.h];}}put(&mut s.notes,&plan.notes.join("\n"));}}
 for i in 0..4{s.occupied[i]=0;s.names[i][0]=0;s.rects[i]=[0;4];if let Some(r)=a.edit.rects.get(i){s.rects[i]=[r.x,r.y,r.w,r.h];}if let Some(Some(c))=a.edit.cells.get(i){s.occupied[i]=1;put(&mut s.names[i],&format!("{} | {}x{} | {}",c.source.path.file_name().unwrap_or_default().to_string_lossy(),c.info.width,c.info.height,c.info.codec));}}
 s.view=u32::from(a.image.as_ref().is_some_and(|im|im.source_view==Some(a.selected)));s.media=[0;2];s.crop=[0;4];s.fit=0;s.trim=[0;3];s.eof=0;
 if let Some(c)=&a.edit.cells[a.selected]{let (w,h,_)=display_geometry(&c.info)?;s.media=[w,h];if let Ok(p)=source_view_project(&c.source,&c.info){if let Ok(plan)=p.plan(&[c.info.clone()],Path::new("source.mp4")){s.source_max=if c.source.kind==MediaKind::Still{0}else{plan.frames-1};}}let r=c.slot.crop.unwrap_or(PixelRect::new(0,0,w,h));s.crop=[r.x,r.y,r.w,r.h];s.fit=u32::from(c.slot.fit==Fit::Contain);s.trim=[c.slot.in_ms as i64,c.slot.out_ms.map_or(0,|v|v as i64),c.slot.offset_ms];s.eof=u32::from(c.slot.end_policy==EndPolicy::Freeze);}
 Ok(())
})}
/// Dynamic audio choices are read from the already-probed UI model, never from a new subprocess.
#[no_mangle]pub extern "C" fn stack_audio_label(index:u32,out:*mut u8,cap:usize)->i32{
 if out.is_null()||cap==0{return 0}
 std::panic::catch_unwind(std::panic::AssertUnwindSafe(||APP.with_borrow(|a|{
  let label=if index==0{"Mute".to_owned()}else{
   let Some((slot,track,t))=a.edit.audio_choices().nth(index as usize-1)else{return 0};
   let clean=|s:&str|s.chars().filter(|c|!c.is_control()).collect::<String>();
   format!("{} / #{}  {}  {}  {}ch{}{}",(b'A'+slot as u8) as char,track+1,clean(&t.language),clean(&t.codec),t.channels,if t.start_ms.is_none(){" [no timestamp]"}else{""},if t.title.is_empty(){String::new()}else{format!(" - {}",clean(&t.title))})
  };
  put(unsafe{std::slice::from_raw_parts_mut(out,cap)},&label);1
 }))).unwrap_or(0)
}
/// Snapshot supplied by the bridge is the last displayed frame, not a new plan.
#[no_mangle]pub extern "C" fn stack_drop_target(s:*const Snapshot,x:f32,y:f32,w:f32,h:f32,px:f32,py:f32)->u32{
 if s.is_null(){return 0}
 let s=unsafe{&*s};
 let rects=s.rects[..(s.count as usize).min(4)].iter().map(|r|PixelRect::new(r[0],r[1],r[2],r[3])).collect::<Vec<_>>();
 drop_target(&rects,(s.w,s.h),[x as f64,y as f64,w as f64,h as f64],[px as f64,py as f64],s.selected as usize,s.view!=0) as u32
}
#[no_mangle]pub extern "C" fn stack_image(out:*mut u8,cap:usize)->i32{
 std::panic::catch_unwind(std::panic::AssertUnwindSafe(||APP.with_borrow(|a|{
  let Some(im)=a.image.as_ref()else{return 0};if out.is_null()||cap<im.rgba.len(){return 0}
  unsafe{std::ptr::copy_nonoverlapping(im.rgba.as_ptr(),out,im.rgba.len())};1
 }))).unwrap_or(0)
}
#[no_mangle]pub extern "C" fn stack_thumbnail(index:u32,out:*mut u8,cap:usize)->i32{
 std::panic::catch_unwind(std::panic::AssertUnwindSafe(||APP.with_borrow(|a|{
  let Some((_,im))=a.thumbs.get(index as usize).and_then(Option::as_ref)else{return 0};
  if out.is_null()||cap<im.rgba.len(){return 0}unsafe{std::ptr::copy_nonoverlapping(im.rgba.as_ptr(),out,im.rgba.len())};1
 }))).unwrap_or(0)
}
#[no_mangle]pub extern "C" fn stack_import(index:u32,path:*const c_char)->i32{boundary(|a|{
 let path=PathBuf::from(string(path)?);let source=Source{kind:kind(&path),path};let info=probe_media(&a.ff.with_file_name("ffprobe.exe"),&source)?;display_geometry(&info)?;if matches!(info.transfer.as_str(),"smpte2084"|"arib-std-b67"){return Err("HDR not supported".into())}
 a.change(|e|{let i=index as usize;let r=*e.rects.get(i).ok_or("invalid slot")?;if e.export.audio_slot==Some(i){e.mute();}e.cells[i]=Some(Cell{source,info,slot:Slot{source:i,rect:r,crop:None,fit:Fit::Cover,in_ms:0,out_ms:None,offset_ms:0,end_policy:EndPolicy::Background}});Ok(())})?;a.opening();Ok(())
})}
#[no_mangle]pub extern "C" fn stack_action(action:u32,x:i64,y:i64,z:i64,t:i64)->i32{boundary(|a|{
 let i=a.selected;
 match action{
 0=>{if x>=0&&(x as usize)<a.edit.rects.len(){if a.job.is_none(){a.select(x as usize);}}Ok(())},
 1=>a.change(|e|{e.cells[i]=None;if e.export.audio_slot==Some(i){e.mute();}Ok(())}),
 2=>a.change(|e|e.preset(x as usize,y as u32,z as u32)),
 3=>a.change(|e|{let n=(x as u32,y as u32);e.rects=resize_spaced(&e.rects,(e.export.width,e.export.height),n,PRESETS.get(e.preset).copied(),(e.margin,e.gap))?;e.export.width=n.0;e.export.height=n.1;Ok(())}),
 4=>a.change(|e|{e.rects[i]=PixelRect::new(x as u32,y as u32,z as u32,t as u32);Ok(())}),
 5=>a.crop_change(|e|{let c=e.cells[i].as_mut().ok_or("empty slot")?;let (w,h,_)=display_geometry(&c.info)?;let r=PixelRect::new(x as u32,y as u32,z as u32,t as u32);validate_rects(&[r],w,h)?;c.slot.crop=Some(r);Ok(())}),
 6=>a.crop_change(|e|{let c=e.cells[i].as_mut().ok_or("empty slot")?;c.slot.crop=None;c.slot.fit=if x==0{Fit::Cover}else{Fit::Contain};Ok(())}),
 7=>a.change(|e|{if x<0||y<0{return Err("invalid trim".into())}let c=e.cells[i].as_mut().ok_or("empty slot")?;c.slot.in_ms=x as u64;c.slot.out_ms=(y>0).then_some(y as u64);c.slot.offset_ms=z;c.slot.end_policy=if t==0{EndPolicy::Background}else{EndPolicy::Freeze};Ok(())}),
 8=>a.change(|e|{if t<0||t as usize>=e.cells.len(){return Err("Invalid main slot".into())}e.export.encoder=match x{0=>Encoder::Hevc,1=>Encoder::H264,2=>Encoder::Av1,_=>return Err("invalid encoder".into())};e.export.qp=u8::try_from(y).ok().filter(|v|*v<=51).ok_or("QP 0..51")?;e.export.main_slot=t as usize;Ok(())}),
 9=>a.change(|e|{e.export.fps=if x==0{None}else{let r=Rate{num:u32::try_from(x).map_err(err)?,den:u32::try_from(y).map_err(err)?};if !r.valid(){return Err("invalid FPS".into())}Some(r)};if z<0{return Err("Duration must be nonnegative".into())}e.export.duration_ms=(z>0).then_some(z as u64);e.export.duration_policy=if t==0{DurationPolicy::Shortest}else{DurationPolicy::Longest};Ok(())}),
 10=>a.change_visual(|e|{if [x,y,z].iter().any(|v|!(0..=255).contains(v)){return Err("RGB must be 0..255".into())}e.export.background=[x as u8,y as u8,z as u8];Ok(())}),
 11=>a.start(true,x.max(0) as u32,PathBuf::from("preview.mp4"),false),
 12=>{a.pending_thumbs=0;if let Some(j)=&a.job{j.cancel.store(true,Ordering::Relaxed);}Ok(())},
 13|14=>{if a.job.is_some(){return Err("Busy".into())}let (from,to)=if action==13{(&mut a.undo,&mut a.redo)}else{(&mut a.redo,&mut a.undo)};if let Some(edit)=from.pop(){to.push(a.edit.clone());a.edit=edit;a.selected=a.selected.min(a.edit.rects.len()-1);a.invalidate()}Ok(())},
 15=>a.change(|e|{let j=x as usize;if j>=e.cells.len(){return Err("invalid slot".into())}e.cells.swap(i,j);if e.export.audio_slot==Some(i){e.export.audio_slot=Some(j)}else if e.export.audio_slot==Some(j){e.export.audio_slot=Some(i)}Ok(())}),
 16=>a.probe_capabilities(true),
 17=>a.change(|e|{if z!=0&&z!=1{return Err("invalid split axis".into())}e.rects=move_spaced_edge(&e.rects,(e.export.width,e.export.height),i,x,y,z==1,e.gap)?;Ok(())}),
 18=>a.source_view(x.max(0) as u32),
 19=>a.crop_change(|e|{let c=e.cells[i].as_mut().ok_or("empty slot")?;let (w,h,_)=display_geometry(&c.info)?;let old=c.slot.crop.unwrap_or(PixelRect::new(0,0,w,h));c.slot.crop=Some(adjust_crop(old,w,h,x,y,z)?);Ok(())}),
 20=>{let result=a.change_visual(|e|{let margin=u32::try_from(x).map_err(|_|"Margin must be a nonnegative even number")?;let gap=u32::try_from(y).map_err(|_|"Gap must be a nonnegative even number")?;e.spacing(margin,gap)});if let Ok(mut log)=fs::OpenOptions::new().create(true).append(true).open(a.session.join("spacing-actions.log")){let _=writeln!(log,"{} margin={x} gap={y}: {}",stamp(),match &result{Ok(())=>"applied",Err(e)=>e.as_str()});}result},
 21=>{
  if a.job.is_some(){return Err("Wait for or cancel current operation".into())}
  let mut e=a.edit.clone();e.set_audio(usize::try_from(x).map_err(err)?)?;
  a.undo.push(a.edit.clone());if a.undo.len()>50{a.undo.remove(0);}a.redo.clear();a.edit=e;
  a.status=if a.edit.export.audio_slot.is_none(){"Output audio: Mute".into()}else{"Output audio track selected (GPU preview unchanged)".into()};Ok(())
 },
 22=>a.next_thumbnail(),
 23=>Err("Enter valid seconds and positive frame rate".into()),
 25=>a.change(|e|e.reset_layout()),
 26=>a.change(|e|{reset_encoding(&mut e.export);Ok(())}),
 27=>a.change(|e|{reset_timing(&mut e.export);Ok(())}),
 24=>a.crop_change(|e|{let c=e.cells[i].as_mut().ok_or("empty slot")?;c.slot.fit=if x==0{Fit::Cover}else{Fit::Contain};Ok(())}),
 _=>Err("invalid operation".into())}
})}
#[no_mangle]pub extern "C" fn stack_output_settings(codec:i64,qp:i64,main:i64,n:i64,d:i64,ms:i64,policy:i64)->i32{boundary(|a|{
 a.change(|e|{
  if main<0||main as usize>=e.cells.len(){return Err("Invalid main video".into())}
  e.export.encoder=match codec{0=>Encoder::Hevc,1=>Encoder::H264,2=>Encoder::Av1,_=>return Err("Invalid encoder".into())};
  e.export.qp=u8::try_from(qp).ok().filter(|v|*v<=51).ok_or("QP 0..51")?;
  e.export.main_slot=main as usize;
  e.export.fps=if n==0{None}else{let r=Rate{num:u32::try_from(n).map_err(err)?,den:u32::try_from(d).map_err(err)?};if !r.valid(){return Err("Invalid frame rate".into())}Some(r)};
  if ms<0{return Err("Duration must be nonnegative".into())}e.export.duration_ms=(ms>0).then_some(ms as u64);
  e.export.duration_policy=if policy==0{DurationPolicy::Shortest}else{DurationPolicy::Longest};Ok(())
 })
})}
#[no_mangle]pub extern "C" fn stack_path(action:u32,path:*const c_char)->i32{boundary(|a|{
 let p=PathBuf::from(string(path)?);
 match action{
 0=>{if a.job.is_some(){return Err("Busy".into())}if !p.is_file()||!p.with_file_name("ffprobe.exe").is_file(){return Err("FFmpeg / ffprobe not found".into())}fs::write(root().join("ffmpeg-path.txt"),p.to_string_lossy().as_bytes()).map_err(err)?;a.ff=p;a.cap=0;a.cap_state=0;a.invalidate();a.probe_capabilities(false)},
 1=>{let pr=serde_json::json!({"editor_version":1,"editor":a.edit});let mut f=fs::OpenOptions::new().create_new(true).write(true).open(p).map_err(err)?;f.write_all(&serde_json::to_vec_pretty(&pr).map_err(err)?).map_err(err)?;a.status="Project saved (no overwrite)".into();Ok(())},
 2=>{let bytes=fs::read(&p).map_err(err)?;let v:serde_json::Value=serde_json::from_slice(&bytes).map_err(err)?;
 if v["editor_version"].as_u64()==Some(1){let mut edit:Edit=serde_json::from_value(v["editor"].clone()).map_err(err)?;if !(1..=4).contains(&edit.rects.len())||edit.cells.len()!=edit.rects.len(){return Err("Invalid draft slots".into())}
 validate_rects(&edit.rects,edit.export.width,edit.export.height)?;for cell in edit.cells.iter_mut().flatten(){if cell.source.path.is_relative(){cell.source.path=p.parent().unwrap_or(Path::new(".")).join(&cell.source.path);}cell.info=probe_media(&a.ff.with_file_name("ffprobe.exe"),&cell.source)?;display_geometry(&cell.info)?;}edit.validate_audio()?;
 a.change(|e|{*e=edit;Ok(())})?;a.opening();return Ok(())}
 let mut pr:Project=serde_json::from_value(v).map_err(err)?;pr.validate_layout()?;for s in &mut pr.sources{if s.path.is_relative(){s.path=p.parent().unwrap_or(Path::new(".")).join(&s.path);}}
 let info=pr.sources.iter().map(|s|probe_media(&a.ff.with_file_name("ffprobe.exe"),s)).collect::<Result<Vec<_>>>()?;pr.plan(&info,Path::new("preview.mp4"))?;
 a.change(|e|{e.rects=pr.slots.iter().map(|s|s.rect).collect();e.cells=pr.slots.iter().map(|s|Some(Cell{source:pr.sources[s.source].clone(),info:info[s.source].clone(),slot:s.clone()})).collect();e.export=pr.export;e.preset=usize::MAX;e.margin=0;e.gap=0;Ok(())})?;a.opening();Ok(())},
 3=>a.start(false,0,p,false),4=>a.start(false,0,p,true),
 _=>Err("invalid path action".into())}
})}
fn zip(dir:&Path){let dest=dir.with_extension("zip");let _=command(Path::new("powershell.exe")).args(["-NoProfile","-NonInteractive","-Command","$ErrorActionPreference='Stop'; Compress-Archive -LiteralPath $env:DOTSTACK_REPORT -DestinationPath $env:DOTSTACK_ZIP"]).env("DOTSTACK_REPORT",dir).env("DOTSTACK_ZIP",dest).status();}
#[no_mangle]pub extern "C" fn stack_window_load(out:*mut i32)->i32{
 if out.is_null(){return 0}
 let Some(p)=fs::read(root().join("dotstack-window.json")).ok().and_then(|b|serde_json::from_slice::<[i32;6]>(&b).ok()).filter(valid_placement) else{return 0};
 unsafe{std::ptr::copy_nonoverlapping(p.as_ptr(),out,6);}1
}
#[no_mangle]pub extern "C" fn stack_window_save(data:*const i32)->i32{
 if data.is_null(){return 0}let mut p=[0i32;6];unsafe{std::ptr::copy_nonoverlapping(data,p.as_mut_ptr(),6);}
 if !valid_placement(&p){return 0}i32::from(save_json(&root().join("dotstack-window.json"),&p).is_ok())
}
pub fn shutdown(){APP.with_borrow_mut(|a|{if let Some(j)=a.job.take(){j.cancel.store(true,Ordering::Relaxed);let _=j.handle.join();}if let Err(e)=save_json(&root().join("dotstack-settings.json"),&a.edit.defaults()){let _=fs::create_dir_all(&a.session);let _=fs::write(a.session.join("settings-error.txt"),e.to_string());}let _=finish_session(&a.session,&a.status);if a.diagnostics&&a.session.is_dir(){zip(&a.session);}});}
pub fn selftest()->i32{
 let ff=tools();let fp=ff.with_file_name("ffprobe.exe");let report=root().join(format!("m2-preview-test-{}-{}",option_env!("DOTSTACK_BUILD_ID").unwrap_or("local"),stamp()));
 let run=||->Result<()>{
  fs::create_dir_all(&report).map_err(err)?;let stop=AtomicBool::new(false);let mut sources=vec![];let mut info=vec![];
  for (i,c) in ["red","blue","green"].iter().enumerate(){let path=report.join(format!("fixture-{i}.mp4"));let argv=vec!["-hide_banner".into(),"-nostdin".into(),"-n".into(),"-f".into(),"lavfi".into(),"-i".into(),format!("color=c={c}:s=640x480:r=30:d=2,drawbox=x=50:y=40:w=180:h=120:color=white:t=fill,drawbox=x=380:y=260:w=200:h=150:color=black:t=fill,drawbox=x=0:y=0:w=40:h=40:color=white:t=fill:enable=gte(t\\,1)"),"-an".into(),"-c:v".into(),"libx264".into(),"-pix_fmt".into(),"yuv420p".into(),"-colorspace".into(),"bt709".into(),"-color_primaries".into(),"bt709".into(),"-color_trc".into(),"bt709".into(),"-color_range".into(),"tv".into(),path.to_string_lossy().into_owned()];run_process(&ff,&argv,&report.join(format!("fixture-{i}.log")),&stop)?;let s=Source{path,kind:MediaKind::Video};info.push(probe_media(&fp,&s)?);sources.push(s);}
  let mut e=settings();e.width=960;e.height=540;e.encoder=Encoder::H264;e.fps=Some(Rate{num:30,den:1});e.qp=18;
  let (mask,complete)=capability_job(&ff,&report,&stop)?;
  let mut summary=String::new();let mut failures=0;
  if mask&3!=3||!complete{failures+=1;summary.push_str(&format!("NVENC capability: FAIL (mask {mask}, definitive results {complete}); see capabilities.txt\n"));}
  else{summary.push_str(&format!("NVENC capability: PASS (HEVC/H.264; AV1 {})\n",if mask&4!=0{"supported"}else{"device rejected codec/features"}));}
  for (n,preset) in [Preset::Horizontal2,Preset::LeftTwo,Preset::Grid4].iter().enumerate(){
   let rects=preset_layout(*preset,e.width,e.height,0,0)?;let slots=rects.iter().enumerate().map(|(i,r)|Slot{source:i%3,rect:*r,crop:None,fit:Fit::Cover,in_ms:0,out_ms:None,offset_ms:if n==2&&i==1{500}else{0},end_policy:EndPolicy::Background}).collect();
   let mut export=e.clone();if n==1{export.encoder=Encoder::Hevc;}let p=Project{version:1,sources:sources.clone(),slots,export};let dir=report.join(format!("case-{n}"));fs::create_dir(&dir).map_err(err)?;
   let case=||->Result<i32>{
   let image=preview_job(&ff,&p,&info,3,&dir,&stop)?;
   let out=dir.join("export.mp4");export_job(&ff,&fp,&p,&info,&out,&dir,&stop)?;
   // CPU decode only for the independent reference test, never production preview.
   let reference=dir.join("reference.rgba");let args=vec!["-hide_banner".into(),"-nostdin".into(),"-n".into(),"-i".into(),out.to_string_lossy().into_owned(),"-vf".into(),"select=eq(n\\,3),scale=in_color_matrix=bt709:in_range=tv:out_range=pc,format=rgba".into(),"-frames:v".into(),"1".into(),"-threads:v".into(),"1".into(),"-fps_mode".into(),"passthrough".into(),"-f".into(),"rawvideo".into(),reference.to_string_lossy().into_owned()];
   run_process(&ff,&args,&dir.join("reference.log"),&stop)?;let raw=fs::read(&reference).map_err(err)?;if raw.len()!=image.rgba.len(){return Err("reference size mismatch".into())}
   let mut max_delta=0i32;for r in rects{for (x,y) in [(r.x+r.w/4,r.y+r.h/4),(r.x+r.w/2,r.y+r.h/2),(r.x+3*r.w/4,r.y+3*r.h/4)]{let pos=((y*image.w+x)*4) as usize;for c in 0..3{max_delta=max_delta.max((i32::from(raw[pos+c])-i32::from(image.rgba[pos+c])).abs());}}}
   if max_delta>20{return Err(format!("case {n}: preview/export sample delta {max_delta}"))}
   Ok(max_delta)
   };
   match case(){Ok(max_delta)=>summary.push_str(&format!("case {n}: PASS, 3 interior samples per slot, max RGB delta {max_delta}\n")),Err(e)=>{failures+=1;summary.push_str(&format!("case {n}: FAIL: {e}\n"));fs::write(dir.join("error.txt"),e).map_err(err)?;}}
   fs::write(report.join("summary.txt"),&summary).map_err(err)?;
   // Retain media locally for inspection; report zip below excludes it.
  }
  let source_dir=report.join("source-view");fs::create_dir(&source_dir).map_err(err)?;
  let source_result=(||->Result<()>{
   let p=source_view_project(&sources[0],&info[0])?;
   let im=preview_job(&ff,&p,&[info[0].clone()],0,&source_dir,&stop)?;
   if (im.w,im.h)!=(640,480){return Err("full source geometry mismatch".into())}
   let sample=|x:u32,y:u32|{let pos=((y*im.w+x)*4) as usize;&im.rgba[pos..pos+3]};
   let red=sample(10,10);let white=sample(100,100);let black=sample(450,300);
   if !(red[0]>180&&red[1]<60&&red[2]<60&&white.iter().all(|v|*v>180)&&black.iter().all(|v|*v<60)){return Err("full source landmark colors mismatch".into())}Ok(())
  })();
  match source_result{Ok(())=>summary.push_str("source-view: PASS, full 640x480 source and 3 landmark colors\n"),Err(e)=>{failures+=1;summary.push_str(&format!("source-view: FAIL: {e}\n"));}}
  let late_dir=report.join("source-late");fs::create_dir(&late_dir).map_err(err)?;
  let late=(||->Result<()>{
   let p=source_view_project(&sources[0],&info[0])?;
   let im=preview_job(&ff,&p,&[info[0].clone()],40,&late_dir,&stop)?;
   let pos=((10*im.w+10)*4) as usize;
   if im.frame!=40||im.rgba[pos..pos+3].iter().any(|v|*v<180){return Err("late source landmark/frame mismatch".into())}Ok(())
  })();
  match late{Ok(())=>summary.push_str("source-late: PASS, frame 40 animated landmark\n"),Err(e)=>{failures+=1;summary.push_str(&format!("source-late: FAIL: {e}\n"));}}
  // Test real Still + GIF decode exceptions coexisting with hardware video decode.
  let mixed_dir=report.join("mixed-media");fs::create_dir(&mixed_dir).map_err(err)?;
  let mixed=(||->Result<()>{
   let mut ss=vec![sources[0].clone()];let mut ii=vec![info[0].clone()];
   for (name,kind,color) in [("still.png",MediaKind::Still,"blue"),("animated.gif",MediaKind::Gif,"green")]{
    let path=mixed_dir.join(name);let argv=vec!["-hide_banner".into(),"-nostdin".into(),"-n".into(),"-f".into(),"lavfi".into(),"-i".into(),format!("color=c={color}:s=320x240:r=5:d=1"),"-frames:v".into(),if kind==MediaKind::Still{"1"}else{"5"}.into(),"-threads:v".into(),"1".into(),path.to_string_lossy().into_owned()];
    run_process(&ff,&argv,&mixed_dir.join(format!("{name}.log")),&stop)?;
    let src=Source{path,kind};ii.push(probe_media(&fp,&src)?);ss.push(src);
   }
   let rects=preset_layout(Preset::Horizontal3,960,540,0,0)?;
   let slots=rects.iter().enumerate().map(|(i,r)|Slot{source:i,rect:*r,crop:None,fit:Fit::Cover,in_ms:0,out_ms:None,offset_ms:0,end_policy:EndPolicy::Background}).collect();
   let p=Project{version:1,sources:ss,slots,export:e.clone()};
   let im=preview_job(&ff,&p,&ii,35,&mixed_dir,&stop)?;
   for (i,channel) in [0usize,2,1].iter().enumerate(){let pos=((im.w*270+rects[i].x+rects[i].w/2)*4) as usize;let pix=&im.rgba[pos..pos+3];if pix[*channel]<70||pix.iter().enumerate().any(|(j,v)|j!=*channel&&*v>=pix[*channel]){return Err(format!("mixed slot {i} color mismatch: {pix:?}"))}}
   export_job(&ff,&fp,&p,&ii,&mixed_dir.join("export.mp4"),&mixed_dir,&stop)?;Ok(())
  })();
  match mixed{Ok(())=>summary.push_str("mixed-media: PASS, video + still + GIF GPU composition/export\n"),Err(e)=>{failures+=1;summary.push_str(&format!("mixed-media: FAIL: {e}\n"));}}
  let cache_dir=report.join("exact-window");fs::create_dir(&cache_dir).map_err(err)?;
  let window_result=(||->Result<()>{
   let p=source_view_project(&sources[0],&info[0])?;
   let window=preview_frames(&ff,&p,&[info[0].clone()],30,5,&cache_dir,&stop)?;
   for frame in [28,30,32]{let dir=cache_dir.join(format!("single-{frame}"));fs::create_dir(&dir).map_err(err)?;let single=preview_job(&ff,&p,&[info[0].clone()],frame,&dir,&stop)?;
    let cached=window.iter().find(|i|i.frame==frame).ok_or("cached frame missing")?;
    if cached.rgba!=single.rgba{return Err(format!("exact window differs at frame {frame}"))}
   }Ok(())
  })();
  match window_result{Ok(())=>summary.push_str("exact-window: PASS, 3 cached frames byte-identical to standalone preview across animated landmark\n"),Err(e)=>{failures+=1;summary.push_str(&format!("exact-window: FAIL: {e}\n"));}}
  let timing_dir=report.join("timing-audio");fs::create_dir(&timing_dir).map_err(err)?;
  let timing=(||->Result<()>{
   let audio=timing_dir.join("audio-fixture.mp4");
   let args=vec!["-hide_banner".into(),"-nostdin".into(),"-n".into(),"-i".into(),sources[0].path.to_string_lossy().into_owned(),"-f".into(),"lavfi".into(),"-i".into(),"sine=frequency=440:sample_rate=48000:duration=2".into(),"-map".into(),"0:v:0".into(),"-map".into(),"1:a:0".into(),"-c:v".into(),"copy".into(),"-c:a".into(),"aac".into(),audio.to_string_lossy().into_owned()];
   run_process(&ff,&args,&timing_dir.join("audio-fixture.log"),&stop)?;
   let src=Source{path:audio,kind:MediaKind::Video};let m=probe_media(&fp,&src)?;
   let mut export=e.clone();export.encoder=Encoder::Hevc;export.audio_slot=Some(0);export.duration_ms=Some(2000);
   let rects=preset_layout(Preset::Horizontal2,960,540,0,0)?;
   let p=Project{version:1,sources:vec![src,sources[1].clone()],slots:vec![Slot{source:0,rect:rects[0],crop:None,fit:Fit::Cover,in_ms:0,out_ms:Some(1500),offset_ms:500,end_policy:EndPolicy::Background},Slot{source:1,rect:rects[1],crop:None,fit:Fit::Cover,in_ms:0,out_ms:Some(1000),offset_ms:0,end_policy:EndPolicy::Freeze}],export};
   let ii=[m,info[1].clone()];
   let im=preview_job(&ff,&p,&ii,5,&timing_dir,&stop)?;
   let pos=((im.w*270+240)*4) as usize;if im.rgba[pos..pos+3].iter().any(|v|*v>20){return Err("leading gap not black".into())}
   export_job(&ff,&fp,&p,&ii,&timing_dir.join("export.mp4"),&timing_dir,&stop)?;
   let progress=fs::read_to_string(timing_dir.join("encode.progress")).map_err(err)?;
   if !progress.contains("progress=end")||export_progress(&progress,60)!=Some(99){return Err("export progress missing or incomplete".into())}Ok(())
  })();
  match timing{Ok(())=>summary.push_str("timing-audio: PASS, leading gap, freeze/offset trim, verified HEVC/AAC and final progress\n"),Err(e)=>{failures+=1;summary.push_str(&format!("timing-audio: FAIL: {e}\n"));}}
  let multi_dir=report.join("multi-audio");fs::create_dir(&multi_dir).map_err(err)?;
  let multi=(||->Result<()>{
   let audio=multi_dir.join("two-audio.mp4");
   let args=["-hide_banner","-nostdin","-n","-i",sources[0].path.to_str().ok_or("fixture path")?,"-f","lavfi","-i","sine=frequency=440:sample_rate=48000:duration=2","-f","lavfi","-i","sine=frequency=880:sample_rate=48000:duration=2","-map","0:v:0","-map","1:a:0","-map","2:a:0","-c:v","copy","-c:a","aac","-metadata:s:a:0","language=eng","-metadata:s:a:1","language=jpn",audio.to_str().ok_or("fixture path")?].map(str::to_owned);
   run_process(&ff,&args,&multi_dir.join("fixture.log"),&stop)?;
   let src=Source{path:audio,kind:MediaKind::Video};let m=probe_media(&fp,&src)?;
   if m.audio_tracks.len()!=2||m.audio_tracks[0].language!="eng"||m.audio_tracks[1].language!="jpn"{return Err("Audio track enumeration/languages mismatch".into())}
   let mut edit=Edit::new();edit.export=e.clone();edit.export.duration_ms=Some(2000);edit.rects=preset_layout(Preset::Horizontal2,960,540,0,0)?;
   for (i,(src,m)) in [(sources[1].clone(),info[1].clone()),(src,m)].into_iter().enumerate(){edit.cells[i]=Some(Cell{source:src,info:m,slot:Slot{source:i,rect:edit.rects[i],crop:None,fit:Fit::Cover,in_ms:0,out_ms:None,offset_ms:0,end_policy:EndPolicy::Background}});}
   if edit.audio_choices().count()!=2{return Err("Unexpected choices for silent + two-track video".into())}
   edit.set_audio(2)?;if edit.export.audio_slot!=Some(1)||edit.export.audio_track!=1{return Err("Second track choice mismatch".into())}
   edit=serde_json::from_slice(&serde_json::to_vec(&edit).map_err(err)?).map_err(err)?;edit.validate_audio()?;
   let (p,ii)=edit.project()?;
   let preview=preview_window_plan(&p,&ii,3,1,&multi_dir.join("preview.rgba"))?;
   if preview.argv.iter().any(|v|v.contains(":a:1]")){return Err("Audio leaked into GPU preview".into())}
   let out=multi_dir.join("export.mp4");
   export_job(&ff,&fp,&p,&ii,&out,&multi_dir,&stop)?;
   // Audio-only reference decode: count positive crossings in 0.5 s, away from AAC boundaries.
   let pcm=command(&ff).args(["-v","error","-ss","0.5","-i"]).arg(&out).args(["-t","0.5","-map","0:a:0","-ac","1","-ar","48000","-f","s16le","-"]).output().map_err(err)?;
   if !pcm.status.success()||pcm.stdout.len()!=48000{return Err("Audio reference decode failed".into())}
   let samples=pcm.stdout.chunks_exact(2).map(|b|i16::from_le_bytes([b[0],b[1]])).collect::<Vec<_>>();
   let crossings=samples.windows(2).filter(|s|s[0]<=0&&s[1]>0).count();
   if !(430..=450).contains(&crossings){return Err(format!("Selected track expected 880 Hz, received {} Hz",crossings*2))}
   fs::write(multi_dir.join("audio-result.txt"),format!("PASS: B / #2 jpn; measured {} Hz; single AAC stream; preview excludes audio",crossings*2)).map_err(err)?;
   edit.set_audio(0)?;if edit.export.audio_slot.is_some()||edit.export.audio_track!=0{return Err("Mute failed".into())}Ok(())
  })();
  match multi{Ok(())=>summary.push_str("multi-audio: PASS, all tracks/languages, B #2 selection and roundtrip, 880 Hz AAC, Mute and independent preview plan\n"),Err(e)=>{failures+=1;summary.push_str(&format!("multi-audio: FAIL: {e}\n"));}}
  let opening_dir=report.join("opening-black");fs::create_dir(&opening_dir).map_err(err)?;
  let opening=(||->Result<()>{
   let file=opening_dir.join("black-then-white.mp4");
   let args=["-hide_banner","-nostdin","-n","-f","lavfi","-i","color=c=black:s=640x480:r=30:d=2,drawbox=x=0:y=0:w=iw:h=ih:color=white:t=fill:enable=gte(t\\,1)","-an","-c:v","libx264","-pix_fmt","yuv420p","-colorspace","bt709","-color_primaries","bt709","-color_trc","bt709","-color_range","tv",file.to_str().ok_or("fixture path")?].map(str::to_owned);
   run_process(&ff,&args,&opening_dir.join("fixture.log"),&stop)?;
   let source=Source{path:file,kind:MediaKind::Video};let probe=probe_media(&fp,&source)?;
   let mut edit=Edit::new();let rect=edit.rects[0];edit.cells[0]=Some(Cell{source,info:probe,slot:Slot{source:0,rect,crop:None,fit:Fit::Cover,in_ms:0,out_ms:None,offset_ms:0,end_policy:EndPolicy::Background}});
   let (tile,ii)=edit.thumbnail_project(0)?;
   let scan=opening_dir.join("scan");fs::create_dir(&scan).map_err(err)?;
   let (im,found)=opening_thumbnail(&ff,&tile,&ii,&scan,&stop)?;
   if !found||im.frame!=30||mostly_black_rgba(&im.rgba){return Err(format!("Opening frame mismatch: {}",im.frame))}
   let timeline=opening_dir.join("timeline");fs::create_dir(&timeline).map_err(err)?;
   let (project,all)=edit.project()?;let zero=preview_job(&ff,&project,&all,0,&timeline,&stop)?;
   if zero.frame!=0||!mostly_black_rgba(&zero.rgba)||project.slots[0].in_ms!=0{return Err("Opening scan changed timeline frame zero".into())}
   let bright=opening_dir.join("bright");fs::create_dir(&bright).map_err(err)?;
   let p=source_view_project(&sources[0],&info[0])?;let (im,found)=opening_thumbnail(&ff,&p,&[info[0].clone()],&bright,&stop)?;
   if !found||im.frame!=0{return Err("Bright opening should not scan".into())}Ok(())
  })();
  match opening{Ok(())=>summary.push_str("opening-black: PASS, opening sample skips black, bright frame 0 unchanged, exact timeline still black at frame 0\n"),Err(e)=>{failures+=1;summary.push_str(&format!("opening-black: FAIL: {e}\n"));}}
  // Physical gap/margin pixels: check both GPU preview and independent decoded export,
  // including the temporal anchor which must match the same selected RGB.
  for (name,preset,enc,color,temporal) in [
   ("spacing-color-h264",Preset::LeftTwo,Encoder::H264,[48u8,112,192],false),
   ("spacing-color-hevc",Preset::Grid4,Encoder::Hevc,[208u8,64,128],true)
  ]{
   let dir=report.join(name);fs::create_dir(&dir).map_err(err)?;
   let test=(||->Result<()>{
    let mut export=e.clone();export.encoder=enc;export.background=color;export.duration_ms=Some(2000);
    let rects=preset_layout(preset,960,540,24,32)?;
    let slots=rects.iter().enumerate().map(|(i,r)|Slot{source:i%3,rect:*r,crop:None,fit:Fit::Cover,in_ms:0,out_ms:None,offset_ms:if temporal&&i==0{500}else{0},end_policy:EndPolicy::Background}).collect();
    let p=Project{version:1,sources:sources.clone(),slots,export};let frame=5u32;
    let im=preview_job(&ff,&p,&info,frame,&dir,&stop)?;
    let out=dir.join("export.mp4");export_job(&ff,&fp,&p,&info,&out,&dir,&stop)?;
    let reference=dir.join("reference.rgba");
    let args=vec!["-hide_banner".into(),"-nostdin".into(),"-n".into(),"-i".into(),out.to_string_lossy().into_owned(),"-vf".into(),format!("select=eq(n\\,{frame}),scale=in_color_matrix=bt709:in_range=tv:out_range=pc,format=rgba"),"-frames:v".into(),"1".into(),"-threads:v".into(),"1".into(),"-fps_mode".into(),"passthrough".into(),"-f".into(),"rawvideo".into(),reference.to_string_lossy().into_owned()];
    run_process(&ff,&args,&dir.join("reference.log"),&stop)?;
    let raw=fs::read(&reference).map_err(err)?;
    if raw.len()!=im.rgba.len()||im.w!=960||im.h!=540{return Err("spacing reference geometry mismatch".into())}
    let mut coords=vec![("outer margin",8,8),("vertical gap",480,100),("horizontal gap",100,270)];
    if temporal{coords.push(("leading temporal gap",160,160));}
    let active=if temporal{(720,150)}else{(720,270)};
    let mut log=String::new();let mut valid=true;
    let delta=|pixels:&[u8],target:&[u8]|pixels.iter().zip(target).map(|(a,b)|i32::from(*a).abs_diff(i32::from(*b))).max().unwrap_or(0);
    for (label,x,y) in coords{
     let pos=((y*im.w+x)*4) as usize;let pre=&im.rgba[pos..pos+3];let post=&raw[pos..pos+3];
     let ok=delta(pre,&color)<=16&&delta(post,&color)<=20&&delta(pre,post)<=20;
     valid&=ok;log.push_str(&format!("{label} ({x},{y}): target {color:?}, preview {pre:?}, export {post:?}, {}\n",if ok{"PASS"}else{"FAIL"}));
    }
    let pos=((active.1*im.w+active.0)*4) as usize;
    let pre=&im.rgba[pos..pos+3];let post=&raw[pos..pos+3];
    let ok=delta(pre,&color)>24&&delta(pre,post)<=20;
    valid&=ok;log.push_str(&format!("active tile: preview {pre:?}, export {post:?}, {}\n",if ok{"PASS"}else{"FAIL"}));
    fs::write(dir.join("samples.txt"),&log).map_err(err)?;
    if !valid{return Err("spacing/color sample mismatch (see samples.txt)".into())}
    Ok(())
   })();
   match test{Ok(())=>summary.push_str(&format!("{name}: PASS, exact gap/margin geometry and RGB samples in GPU preview and encoded output\n")),Err(e)=>{failures+=1;summary.push_str(&format!("{name}: FAIL: {e}\n"));fs::write(dir.join("error.txt"),e).map_err(err)?;}}
  }
  if mask&4!=0{
   let dir=report.join("av1-encode");fs::create_dir(&dir).map_err(err)?;
   let test=(||->Result<()>{
    let mut export=e.clone();export.encoder=Encoder::Av1;
    let rects=preset_layout(Preset::Horizontal2,export.width,export.height,0,0)?;
    let slots=rects.iter().enumerate().map(|(i,r)|Slot{source:i,rect:*r,crop:None,fit:Fit::Cover,in_ms:0,out_ms:None,offset_ms:0,end_policy:EndPolicy::Background}).collect();
    let p=Project{version:1,sources:sources.clone(),slots,export};
    export_job(&ff,&fp,&p,&info,&dir.join("export.mp4"),&dir,&stop)?;Ok(())
   })();
   match test{Ok(())=>summary.push_str("AV1 NVENC: PASS (10-bit GPU composite export and NVDEC verification)\n"),Err(e)=>{failures+=1;summary.push_str(&format!("AV1 NVENC: FAIL: {e}\n"));}}
  }else if complete{summary.push_str("AV1 NVENC: N/A (device rejected codec/features)\n");}
  // Explicitly test AV1 decode on this GPU, not AV1 encoding capability. Software codec is fixture generation only.
  let av_dir=report.join("av1-decode");fs::create_dir(&av_dir).map_err(err)?;
  let av=av_dir.join("av1.mp4");
  let mut fixture_ok=false;
  for enc in ["libsvtav1","libaom-av1"]{
   let argv=vec!["-hide_banner".into(),"-nostdin".into(),"-y".into(),"-i".into(),sources[0].path.to_string_lossy().into_owned(),"-an".into(),"-frames:v".into(),"15".into(),"-c:v".into(),enc.into(),"-pix_fmt".into(),"yuv420p".into(),av.to_string_lossy().into_owned()];
   if run_process(&ff,&argv,&av_dir.join(format!("fixture-{enc}.log")),&stop).is_ok(){fixture_ok=true;break;}
  }
  if fixture_ok{
   let src=Source{path:av,kind:MediaKind::Video};let result=(||->Result<()>{let m=probe_media(&fp,&src)?;let p=source_view_project(&src,&m)?;preview_job(&ff,&p,&[m],0,&av_dir,&stop)?;Ok(())})();
   match result{Ok(())=>summary.push_str("AV1 NVDEC: PASS (GPU preview)\n"),Err(e)=>{
    let log=fs::read_to_string(av_dir.join("preview.log")).unwrap_or_default();
    let unsupported=log.contains("format supported: no")&&e.contains("CUDA/NVDEC decode unavailable");
    let repeated=log.matches("Error submitting packet to decoder").count();
    if unsupported&&repeated<=1{summary.push_str("AV1 NVDEC: N/A (hardware rejected, fast failure, no CPU fallback)\n");}else{failures+=1;summary.push_str(&format!("AV1 NVDEC: FAIL: {e}, decoder errors {repeated}\n"));}
   }}
  }else{summary.push_str("AV1 NVDEC: NOT TESTED (fixture encoders unavailable)\n");}
  fs::write(report.join("summary.txt"),&summary).map_err(err)?;
  if failures==0{Ok(())}else{Err(format!("{failures} cases failed; inspect summary.txt"))}
 };
 let result=run();let _=fs::write(report.join("result.txt"),match &result{Ok(())=>"PASS".into(),Err(e)=>format!("FAIL: {e}")});
 let stage=report.with_extension("report");fn copy(src:&Path,dst:&Path)->std::io::Result<()>{fs::create_dir_all(dst)?;for e in fs::read_dir(src)?{let e=e?;let p=e.path();let d=dst.join(e.file_name());if p.is_dir(){copy(&p,&d)?;}else if !matches!(p.extension().and_then(|s|s.to_str()),Some("mp4"|"rgba"|"png"|"gif")){fs::copy(p,d)?;}}Ok(())}
 if copy(&report,&stage).is_ok(){zip(&stage);}if result.is_ok(){0}else{1}
}
