//! M1.1: shared project model, SDR geometry/timeline resolution and GPU export planning.
//! Unsupported behaviors are rejected rather than silently approximated/falling back.
use serde::{Deserialize,Serialize};
use std::{path::{Path,PathBuf},process::Command};

pub type Result<T> = std::result::Result<T,String>;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PixelRect {pub x:u32,pub y:u32,pub w:u32,pub h:u32}
impl PixelRect {
    pub const fn new(x:u32,y:u32,w:u32,h:u32)->Self{Self{x,y,w,h}}
    fn fits(self,w:u32,h:u32)->bool{self.w>=2&&self.h>=2&&[self.x,self.y,self.w,self.h].iter().all(|n|n%2==0)&&self.x.checked_add(self.w).is_some_and(|n|n<=w)&&self.y.checked_add(self.h).is_some_and(|n|n<=h)}
    fn overlaps(self,b:Self)->bool{self.x<b.x+b.w&&b.x<self.x+self.w&&self.y<b.y+b.h&&b.y<self.y+self.h}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
pub enum MediaKind {Video,Still,Gif}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize,Default)]
#[serde(rename_all="snake_case")]
pub enum Fit {#[default] Cover,Contain}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
pub enum Encoder {Hevc,Av1}
impl Encoder {pub fn name(self)->&'static str{match self{Self::Hevc=>"hevc_nvenc",Self::Av1=>"av1_nvenc"}}}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rate {pub num:u32,pub den:u32}
impl Rate {
    pub fn valid(self)->bool{self.den>0&&self.num>0&&u64::from(self.num)<=120*u64::from(self.den)}
    pub fn text(self)->String{format!("{}/{}",self.num,self.den)}
    fn frames(self,ms:u64)->Result<u32>{
        let n=u128::from(ms)*u128::from(self.num)/(1000*u128::from(self.den));
        u32::try_from(n).ok().filter(|n|*n>0).ok_or("duration produces zero or too many frames".into())
    }
    fn parse(s:&str)->Option<Self>{let (n,d)=s.split_once('/')?;let r=Self{num:n.parse().ok()?,den:d.parse().ok()?};r.valid().then_some(r)}
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {pub path:PathBuf,pub kind:MediaKind}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Slot {
    pub source:usize,pub rect:PixelRect,
    #[serde(default)] pub crop:Option<PixelRect>,
    #[serde(default)] pub fit:Fit,
    #[serde(default)] pub in_ms:u64,
    #[serde(default)] pub out_ms:Option<u64>,
    #[serde(default)] pub offset_ms:i64,
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportSettings{
    pub width:u32,pub height:u32,pub encoder:Encoder,
    #[serde(default)]pub fps:Option<Rate>,
    #[serde(default)]pub duration_ms:Option<u64>,
    #[serde(default)]pub main_slot:usize,
    pub qp:u8,
    #[serde(default)]pub audio_slot:Option<usize>,
    #[serde(default="black")]pub background:[u8;3],
}
fn black()->[u8;3]{[0,0,0]}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {pub version:u32,pub sources:Vec<Source>,pub slots:Vec<Slot>,pub export:ExportSettings}
#[derive(Clone,Debug,Serialize,Deserialize)]
pub struct MediaInfo {
    pub width:u32,pub height:u32,pub duration_ms:Option<u64>,pub fps:Option<Rate>,pub sar:String,
    pub rotation:i32,pub transfer:String,pub colorspace:String,pub primaries:String,pub range:String,pub codec:String,
    pub attached_picture:bool,pub alpha:bool,
}
#[derive(Clone,Debug,Serialize)]
pub struct ResolvedSlot {pub source:usize,pub crop:PixelRect,pub rect:PixelRect,pub in_ms:u64,pub end_ms:Option<u64>,pub offset_ms:i64,pub assume_bt709:bool}
#[derive(Clone,Debug,Serialize)]
pub struct Plan {pub width:u32,pub height:u32,pub fps:Rate,pub frames:u32,pub slots:Vec<ResolvedSlot>,pub notes:Vec<String>,pub graph:String,pub argv:Vec<String>}
/// Centered crop using exact even integer ratio when feasible; otherwise nearest even crop.
/// GPU fit_mode=contain avoids stretching when the pixel grid cannot represent the ratio exactly.
fn cover(r:PixelRect,d:PixelRect)->PixelRect{
    let (mut w,mut h)=(r.w,r.h);
    if u64::from(w)*u64::from(d.h)>u64::from(h)*u64::from(d.w){
        w=((u64::from(h)*u64::from(d.w)/u64::from(d.h)) as u32).max(2).min(r.w)&!1;
    }else{h=((u64::from(w)*u64::from(d.h)/u64::from(d.w)) as u32).max(2).min(r.h)&!1;}
    PixelRect::new(r.x+(r.w-w)/4*2,r.y+(r.h-h)/4*2,w,h)
}
fn unknown(s:&str)->bool{matches!(s,""|"unknown"|"unspecified"|"N/A")}
impl Project {
    pub fn validate_layout(&self)->Result<()>{
        let e=&self.export;
        if self.version!=1{return Err("unsupported project schema".into())}
        if !(2..=8192).contains(&e.width)||!(2..=8192).contains(&e.height)||e.width%2!=0||e.height%2!=0{return Err("canvas must be even and 2..8192 pixels per dimension".into())}
        if !(1..=4).contains(&self.slots.len())||self.sources.is_empty()||self.sources.len()>4{return Err("1..4 sources and slots required".into())}
        if e.main_slot>=self.slots.len()||e.qp>51||e.fps.is_some_and(|r|!r.valid()){return Err("invalid main slot, QP or FPS".into())}
        if e.audio_slot.is_some(){return Err("audio selection is reserved for M1.2; M1.1 is silent".into())}
        for (i,s) in self.slots.iter().enumerate(){
            if s.source>=self.sources.len()||!s.rect.fits(e.width,e.height){return Err(format!("invalid slot {i}"))}
            if self.slots[..i].iter().any(|b|s.rect.overlaps(b.rect)){return Err(format!("slot {i} overlaps"))}
            if s.offset_ms!=0{return Err(format!("slot {i}: independent offsets reserved for M1.2"))}
        }
        Ok(())
    }
    pub fn plan(&self,info:&[MediaInfo],output:&Path)->Result<Plan>{
        self.validate_layout()?;
        if info.len()!=self.sources.len(){return Err("probe metadata count mismatch".into())}
        let e=&self.export;
        let main=&info[self.slots[e.main_slot].source];
        let fps=e.fps.or(if self.sources[self.slots[e.main_slot].source].kind==MediaKind::Video{main.fps}else{None}).filter(|r|r.valid()).ok_or("explicit FPS required when main source has no valid rate")?;
        let mut slots=Vec::new();let mut notes=Vec::new();let mut shortest=None::<u64>;
        for (i,s) in self.slots.iter().enumerate(){
            let m=&info[s.source];let k=self.sources[s.source].kind;
            if m.width<2||m.height<2||m.width%2!=0||m.height%2!=0||m.rotation!=0||!matches!(m.sar.as_str(),"1:1"|"N/A"|""|"0:1")||m.attached_picture||(m.alpha&&k!=MediaKind::Gif){
                return Err(format!("slot {i}: unsupported media geometry, rotation, SAR, attached picture or alpha in M1.1"))
            }
            if matches!(m.transfer.as_str(),"smpte2084"|"arib-std-b67"){return Err(format!("slot {i}: HDR is not supported in v1 SDR export"))}
            if k==MediaKind::Video&&!matches!(m.transfer.as_str(),"bt709"|"unknown"|"unspecified"|"N/A"|""){
                return Err(format!("slot {i}: unvalidated source transfer {}",m.transfer))
            }
            if k==MediaKind::Video && ((!unknown(&m.colorspace)&&m.colorspace!="bt709")||(!unknown(&m.primaries)&&m.primaries!="bt709")){
                return Err(format!("slot {i}: non-BT.709 color conversion not yet validated"))
            }
            let assume=k==MediaKind::Video&&(unknown(&m.transfer)||unknown(&m.colorspace)||unknown(&m.primaries)||unknown(&m.range));
            if assume {
                if m.height<720&&m.width<1280{return Err(format!("slot {i}: untagged SD; explicit color policy required in later milestone"))}
                notes.push(format!("slot {i}: missing HD color metadata; assume BT.709 limited only for unspecified fields"))
            }
            if k==MediaKind::Gif {notes.push(format!("slot {i}: GIF is treated as opaque; alpha composition is not supported"));}
            let r=s.crop.unwrap_or(PixelRect::new(0,0,m.width,m.height));
            if !r.fits(m.width,m.height){return Err(format!("slot {i}: invalid crop"))}
            let crop=if s.fit==Fit::Cover{cover(r,s.rect)}else{r};
            if crop.w as u64*s.rect.h as u64!=crop.h as u64*s.rect.w as u64 && s.fit==Fit::Cover{
                notes.push(format!("slot {i}: even-grid crop rounded; contain fit preserves aspect"))
            }
            let end=if k==MediaKind::Video{
                let dur=m.duration_ms.ok_or_else(||format!("slot {i}: video duration unavailable"))?;
                let end=s.out_ms.unwrap_or(dur);
                if end>dur||end<=s.in_ms{return Err(format!("slot {i}: invalid trim"))}
                shortest=Some(shortest.map_or(end-s.in_ms,|v|v.min(end-s.in_ms)));Some(end)
            }else{
                if s.in_ms!=0||s.out_ms.is_some(){return Err(format!("slot {i}: still/GIF trim not yet supported"))}
                None
            };
            slots.push(ResolvedSlot{source:s.source,crop,rect:s.rect,in_ms:s.in_ms,end_ms:end,offset_ms:s.offset_ms,assume_bt709:assume});
        }
        let ms=e.duration_ms.or(shortest).ok_or("explicit duration required for all still/GIF")?;
        if shortest.is_some_and(|v|ms>v){return Err("requested duration exceeds video selection; EOF policy pending M1.2".into())}
        let frames=fps.frames(ms)?;
        if e.fps.is_none(){notes.push(format!("target CFR selected from main source average rate: {}",fps.text()))}
        notes.push("Export graph: CUDA video frames -> Vulkan libplacebo -> CUDA P010 NVENC; still/GIF CPU decode and conversion only".into());
        let mut g=Vec::new();let mut argv=strings(&["-hide_banner","-nostdin","-n","-loglevel","verbose","-benchmark","-init_hw_device","vulkan=vk:0,disable_multiplane=1,disable_host_image_copy=1","-init_hw_device","cuda=cu@vk","-filter_hw_device","cu"]);
        let rate=fps.text();
        for (i,s) in slots.iter().enumerate(){
            let src=&self.sources[s.source];let m=&info[s.source];
            // One input per slot, also when the same source is used twice.
            match src.kind{
                MediaKind::Video=>extend(&mut argv,&["-noautorotate","-hwaccel","cuda","-hwaccel_device","cu","-hwaccel_output_format","cuda"]),
                MediaKind::Still=>extend(&mut argv,&["-framerate",&rate]),
                MediaKind::Gif=>extend(&mut argv,&["-stream_loop","-1","-ignore_loop","1"]),
            }
            extend(&mut argv,&["-i",src.path.to_str().ok_or("non-Unicode source path")?]);
            let pre=match src.kind{
                MediaKind::Video=>{
                    let setparams=if s.assume_bt709{
                        format!(",setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range={}",if m.range=="pc"{"full"}else{"limited"})
                    }else{String::new()};
                    format!("setpts=PTS-STARTPTS,trim=start={:.3}:end={:.3},setpts=PTS-STARTPTS,fps={rate}{setparams},hwupload=derive_device=vulkan",s.in_ms as f64/1000.,s.end_ms.unwrap() as f64/1000.)
                },
                MediaKind::Still=>format!("format=p010le,hwupload,loop=loop=-1:size=1:start=0,settb={}/{},setpts=N,hwupload=derive_device=vulkan",fps.den,fps.num),
                MediaKind::Gif=>format!("format=p010le,hwupload,setpts=PTS-STARTPTS,fps={rate},hwupload=derive_device=vulkan"),
            };
            g.push(format!("[{i}:v:0]{pre}[s{i}]"));
        }
        let expr=|f:fn(&ResolvedSlot)->u32|slots.iter().enumerate().map(|(i,s)|format!("{}*eq(idx,{i})",f(s))).collect::<Vec<_>>().join("+");
        let labels=(0..slots.len()).map(|i|format!("[s{i}]")).collect::<String>();
        let [r,gg,b]=e.background;
        g.push(format!("{labels}libplacebo=inputs={}:inherit_device=1:w={}:h={}:crop_x='{}':crop_y='{}':crop_w='{}':crop_h='{}':pos_x='{}':pos_y='{}':pos_w='{}':pos_h='{}':fit_mode=contain:fillcolor=0x{r:02x}{gg:02x}{b:02x}:format=p010le:colorspace=bt709:color_primaries=bt709:color_trc=bt709:range=tv,hwupload=derive_device=cuda[v]",slots.len(),e.width,e.height,expr(|s|s.crop.x),expr(|s|s.crop.y),expr(|s|s.crop.w),expr(|s|s.crop.h),expr(|s|s.rect.x),expr(|s|s.rect.y),expr(|s|s.rect.w),expr(|s|s.rect.h)));
        let graph=g.join(";");
        extend(&mut argv,&["-filter_complex",&graph,"-map","[v]","-an","-c:v",e.encoder.name(),"-pix_fmt","cuda","-gpu","0","-preset","p4","-rc","constqp","-qp",&e.qp.to_string()]);
        if e.encoder==Encoder::Hevc{extend(&mut argv,&["-profile:v","main10"])}
        extend(&mut argv,&["-frames:v",&frames.to_string(),"-fps_mode","passthrough","-color_range","tv","-colorspace","bt709","-color_primaries","bt709","-color_trc","bt709",output.to_str().ok_or("non-Unicode output path")?]);
        Ok(Plan{width:e.width,height:e.height,fps,frames,slots,notes,graph,argv})
    }
}
fn strings(s:&[&str])->Vec<String>{s.iter().map(|v|v.to_string()).collect()}
fn extend(v:&mut Vec<String>,s:&[&str]){v.extend(strings(s))}
pub fn probe_media(ffprobe:&Path,src:&Source)->Result<MediaInfo>{
    let out=Command::new(ffprobe).args(["-v","error","-select_streams","v:0","-show_streams","-show_format","-of","json"]).arg(&src.path).output().map_err(|e|e.to_string())?;
    if !out.status.success(){return Err(format!("ffprobe: {}",String::from_utf8_lossy(&out.stderr)))}
    let v:serde_json::Value=serde_json::from_slice(&out.stdout).map_err(|e|e.to_string())?;
    let s=v["streams"].as_array().and_then(|a|a.first()).ok_or("no video stream")?;
    let num=|k:&str|s[k].as_u64().and_then(|v|u32::try_from(v).ok()).unwrap_or(0);
    let strval=|k:&str|s[k].as_str().unwrap_or("").to_string();
    let duration=s["duration"].as_str().or(v["format"]["duration"].as_str()).and_then(|d|d.parse::<f64>().ok()).filter(|d|d.is_finite()&&*d>0.&&*d<1e9).map(|d|(d*1000.).floor() as u64);
    let rotation=s["side_data_list"].as_array().and_then(|a|a.iter().find_map(|v|v["rotation"].as_f64())).or_else(||s["tags"]["rotate"].as_str().and_then(|s|s.parse().ok())).unwrap_or(0.).round() as i32;
    let pix=strval("pix_fmt");
    let codec=strval("codec_name");
    let alpha=pix.starts_with("yuva")||pix.starts_with("gbrap")||["rgba","bgra","argb","abgr","ya8","ya16le","ya16be"].contains(&pix.as_str());
    if src.kind==MediaKind::Gif&&codec!="gif" {return Err("GIF slot requires GIF input".into())}
    if src.kind==MediaKind::Video&&matches!(codec.as_str(),"gif"|"png"|"mjpeg"|"bmp"|"webp"){return Err("image/GIF must use explicit media kind".into())}
    if src.kind==MediaKind::Still&&!matches!(codec.as_str(),"png"|"mjpeg"|"bmp"|"webp"){return Err("unsupported still format".into())}
    Ok(MediaInfo{width:num("width"),height:num("height"),duration_ms:duration,fps:Rate::parse(&strval("avg_frame_rate")),sar:strval("sample_aspect_ratio"),rotation,transfer:strval("color_transfer"),colorspace:strval("color_space"),primaries:strval("color_primaries"),range:strval("color_range"),codec,attached_picture:s["disposition"]["attached_pic"].as_u64()==Some(1),alpha})
}
#[cfg(test)]
mod tests{
    use super::*;
    fn info()->MediaInfo{MediaInfo{width:1920,height:1080,duration_ms:Some(10000),fps:Some(Rate{num:30000,den:1001}),sar:"1:1".into(),rotation:0,transfer:"bt709".into(),colorspace:"bt709".into(),primaries:"bt709".into(),range:"tv".into(),codec:"hevc".into(),attached_picture:false,alpha:false}}
    fn project()->Project{Project{version:1,sources:vec![Source{path:"中文 space.mp4".into(),kind:MediaKind::Video}],slots:vec![Slot{source:0,rect:PixelRect::new(0,0,960,1080),crop:None,fit:Fit::Cover,in_ms:1000,out_ms:Some(6000),offset_ms:0},Slot{source:0,rect:PixelRect::new(960,0,960,1080),crop:None,fit:Fit::Cover,in_ms:0,out_ms:None,offset_ms:0}],export:ExportSettings{width:1920,height:1080,encoder:Encoder::Hevc,fps:None,duration_ms:None,main_slot:0,qp:20,audio_slot:None,background:[0,0,0]}}}
    #[test]fn center_half_and_rate(){let p=project();let plan=p.plan(&[info()],Path::new("out.mp4")).unwrap();assert_eq!(plan.slots[0].crop,PixelRect::new(480,0,960,1080));assert_eq!(plan.frames,149);assert_eq!(plan.fps.text(),"30000/1001");assert_eq!(plan.argv.iter().filter(|v|v.as_str()=="中文 space.mp4").count(),2);assert!(!plan.graph.contains("hwdownload"));assert!(plan.graph.contains("fit_mode=contain"));}
    #[test]fn rejects_invalid(){let mut p=project();p.slots[1].rect.x=958;assert!(p.validate_layout().is_err());let mut p=project();p.slots[0].crop=Some(PixelRect::new(u32::MAX-1,0,8,8));assert!(p.plan(&[info()],Path::new("a")).is_err());let mut m=info();m.transfer="smpte2084".into();assert!(project().plan(&[m],Path::new("a")).is_err());let mut p=project();p.export.duration_ms=Some(6000);assert!(p.plan(&[info()],Path::new("a")).is_err())}
    #[test]fn serde_roundtrip(){let p=project();let s=serde_json::to_string(&p).unwrap();let p2:Project=serde_json::from_str(&s).unwrap();assert_eq!(serde_json::to_string(&p2).unwrap(),s);}
    #[test]fn contain_and_three(){let mut p=project();p.slots[0].rect=PixelRect::new(0,0,960,540);p.slots[0].fit=Fit::Contain;let mut new=p.slots[0].clone();new.rect.y=540;p.slots.push(new);let plan=p.plan(&[info()],Path::new("a")).unwrap();assert_eq!(plan.slots[0].crop,PixelRect::new(0,0,1920,1080));assert!(plan.graph.contains("inputs=3"));assert!(!plan.graph.contains("scale="))}
}
