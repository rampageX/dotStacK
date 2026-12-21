//! M1.3: shared project model, SDR geometry/timeline resolution and GPU export planning.
//! Unsupported behaviors are rejected rather than silently approximated/falling back.
use serde::{Deserialize,Serialize};
use std::{path::{Path,PathBuf},process::Command};

pub type Result<T> = std::result::Result<T,String>;
// Select by device name, not system-dependent Vulkan enumeration order.
// CUDA must be derived from the same physical NVIDIA Vulkan device.
pub const NVIDIA_VULKAN_DEVICE:&str="vulkan=vk:NVIDIA,disable_multiplane=1,disable_host_image_copy=1";
pub const CUDA_FROM_VULKAN:&str="cuda=cu@vk";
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
pub enum Encoder {Hevc,Av1,H264}
impl Encoder {pub fn name(self)->&'static str{match self{Self::Hevc=>"hevc_nvenc",Self::Av1=>"av1_nvenc",Self::H264=>"h264_nvenc"}}}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize,Default)]
#[serde(rename_all="snake_case")]
pub enum EndPolicy {#[default] Background,Freeze}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize,Default)]
#[serde(rename_all="snake_case")]
pub enum DurationPolicy {#[default] Shortest,Longest}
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
    fn offset_frames(self,ms:i64)->Result<i64>{
        let n=i128::from(ms)*i128::from(self.num);
        let d=1000*i128::from(self.den);
        let rounded=(n.abs()+d/2)/d*n.signum();
        i64::try_from(rounded).map_err(|_|"offset exceeds supported range".into())
    }
    fn seconds(self,frame:u32)->f64{f64::from(frame)*f64::from(self.den)/f64::from(self.num)}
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
    #[serde(default)] pub end_policy:EndPolicy,
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportSettings{
    pub width:u32,pub height:u32,pub encoder:Encoder,
    #[serde(default)]pub fps:Option<Rate>,
    #[serde(default)]pub duration_ms:Option<u64>,
    #[serde(default)]pub duration_policy:DurationPolicy,
    #[serde(default)]pub main_slot:usize,
    pub qp:u8,
    #[serde(default)]pub audio_slot:Option<usize>,
    #[serde(default,skip_serializing_if="is_zero")]pub audio_track:usize,
    #[serde(default="black")]pub background:[u8;3],
}
fn is_zero(v:&usize)->bool{*v==0}
fn black()->[u8;3]{[0,0,0]}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {pub version:u32,pub sources:Vec<Source>,pub slots:Vec<Slot>,pub export:ExportSettings}
#[derive(Clone,Debug,Serialize,Deserialize)]
pub struct MediaInfo {
    pub width:u32,pub height:u32,pub duration_ms:Option<u64>,pub fps:Option<Rate>,pub sar:String,
    pub rotation:i32,pub transfer:String,pub colorspace:String,pub primaries:String,pub range:String,pub codec:String,
    pub attached_picture:bool,pub alpha:bool,
    pub audio_start_ms:Option<i64>,#[serde(default)]pub audio_tracks:Vec<AudioTrack>,pub video_start_ms:i64,
}
#[derive(Clone,Debug,Serialize,Deserialize)]
pub struct AudioTrack {pub codec:String,pub channels:u32,pub language:String,pub title:String,pub start_ms:Option<i64>}
impl MediaInfo{
    pub fn audio_start(&self,index:usize)->Result<i64>{
        // Preserve the M1 first-track contract and legacy serialized metadata.
        let start=if index==0&&self.audio_tracks.is_empty(){self.audio_start_ms}else{self.audio_tracks.get(index).ok_or("selected audio track does not exist")?.start_ms};
        start.ok_or("selected slot has no audio or unknown audio start".into())
    }
}
#[derive(Clone,Debug,Serialize)]
pub struct ResolvedSlot {pub source:usize,pub display_width:u32,pub display_height:u32,pub rotate_clockwise:u32,pub color_defaults:String,pub crop:PixelRect,pub rect:PixelRect,pub in_ms:u64,pub end_ms:Option<u64>,pub offset_ms:i64,pub start_frame:u32,pub skip_frames:u32,pub end_frame:Option<u32>,pub end_policy:EndPolicy}
#[derive(Clone,Debug,Serialize)]
pub struct Plan {pub width:u32,pub height:u32,pub fps:Rate,pub frames:u32,pub audio:bool,pub depth:u8,pub slots:Vec<ResolvedSlot>,pub notes:Vec<String>,pub graph:String,pub argv:Vec<String>}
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
/// Square-pixel, upright source dimensions used by both the editor and export.
pub fn display_geometry(m:&MediaInfo)->Result<(u32,u32,u32)>{
    if m.width<2||m.height<2||m.width%2!=0||m.height%2!=0{return Err("unsupported odd or empty coded geometry".into())}
    let (n,d)=match m.sar.as_str(){
        ""|"N/A"|"0:1"|"1:1"=>(1u64,1u64),
        v=>{let (n,d)=v.split_once(':').ok_or("invalid SAR")?;
            (n.parse::<u64>().map_err(|_|"invalid SAR")?,d.parse::<u64>().map_err(|_|"invalid SAR")?)}
    };
    if n==0||d==0||n>u32::MAX as u64||d>u32::MAX as u64{return Err("invalid SAR".into())}
    let width=((u128::from(m.width)*u128::from(n)+u128::from(d))/(2*u128::from(d)))*2;
    if !(2..=8192).contains(&width)||m.height>8192{return Err("normalized geometry exceeds 8192 or is too small".into())}
    let rotation=(360-m.rotation.rem_euclid(360))%360;
    match rotation{0|180=>Ok((width as u32,m.height,rotation as u32)),90|270=>Ok((m.height,width as u32,rotation as u32)),_=>Err("only orthogonal display rotation is supported".into())}
}
/// Reject reflected, perspective, scaled and arbitrary-angle display matrices.
fn check_matrix(s:&str)->Result<()>{
    let rows=s.lines().filter_map(|l|l.split_once(':').map(|(_,v)|v))
        .flat_map(|v|v.split_whitespace()).map(str::parse::<i64>).collect::<std::result::Result<Vec<_>,_>>().map_err(|_|"invalid display matrix")?;
    if rows.len()!=9{return Err("invalid display matrix".into())}
    let (a,b,c,d)=(rows[0],rows[1],rows[3],rows[4]);
    let unit=65536i64;
    if [a,b,c,d].iter().any(|v|![-unit,0,unit].contains(v))||a*a+b*b!=unit*unit||c*c+d*d!=unit*unit||a*d-b*c!=unit*unit||rows[2]!=0||rows[5]!=0||rows[8]!=1073741824{
        return Err("reflected, scaled or non-orthogonal display matrix is unsupported".into())
    }
    Ok(())
}
fn color_defaults(m:&MediaInfo)->Result<String>{
    if matches!(m.transfer.as_str(),"smpte2084"|"arib-std-b67"){return Err("HDR is not supported in v1 SDR export".into())}
    let hd=m.height>=720||m.width>=1280;
    let fallback=if hd{"bt709"}else if m.height<=480{"smpte170m"}else{"bt470bg"};
    let family=if !unknown(&m.colorspace){m.colorspace.as_str()}else if !unknown(&m.primaries){m.primaries.as_str()}else{fallback};
    let mut defaults=Vec::new();
    for (key,val,default) in [
        ("colorspace",m.colorspace.as_str(),family),
        ("color_primaries",m.primaries.as_str(),family),
        ("color_trc",m.transfer.as_str(),if family=="bt709"{"bt709"}else{"smpte170m"}),
    ]{
        if unknown(val){defaults.push(format!("{key}={default}"))}
        else if !matches!(val,"bt709"|"smpte170m"|"bt470bg"|"gamma28"){return Err(format!("unvalidated SDR {key}: {val}"))}
    }
    if !matches!(family,"bt709"|"smpte170m"|"bt470bg"){return Err(format!("unvalidated SDR color family: {family}"))}
    if unknown(&m.range){defaults.push("range=limited".into())}
    else if !matches!(m.range.as_str(),"tv"|"pc"){return Err(format!("unvalidated range: {}",m.range))}
    Ok(defaults.join(":"))
}
/// Preset geometry only; editing remains free-rectangle. The canvas color fills gaps and margins.
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
pub enum Preset {Single,Horizontal2,Vertical2,Horizontal3,Vertical3,LeftTwo,RightTwo,TopTwo,BottomTwo,Grid4,Horizontal4,Vertical4}
pub fn preset_layout(p:Preset,w:u32,h:u32,margin:u32,gap:u32)->Result<Vec<PixelRect>>{
    if [w,h,margin,gap].iter().any(|v|v%2!=0)||w>8192||h>8192{return Err("preset canvas, margin and gap must be even and within bounds".into())}
    let (cols,rows,cells):(u32,u32,&[(u32,u32,u32,u32)])=match p{
        Preset::Single=>(1,1,&[(0,0,1,1)]),
        Preset::Horizontal2=>(2,1,&[(0,0,1,1),(1,0,1,1)]),
        Preset::Vertical2=>(1,2,&[(0,0,1,1),(0,1,1,1)]),
        Preset::Horizontal3=>(3,1,&[(0,0,1,1),(1,0,1,1),(2,0,1,1)]),
        Preset::Vertical3=>(1,3,&[(0,0,1,1),(0,1,1,1),(0,2,1,1)]),
        Preset::LeftTwo=>(2,2,&[(0,0,1,1),(0,1,1,1),(1,0,1,2)]),
        Preset::RightTwo=>(2,2,&[(0,0,1,2),(1,0,1,1),(1,1,1,1)]),
        Preset::TopTwo=>(2,2,&[(0,0,1,1),(1,0,1,1),(0,1,2,1)]),
        Preset::BottomTwo=>(2,2,&[(0,0,2,1),(0,1,1,1),(1,1,1,1)]),
        Preset::Grid4=>(2,2,&[(0,0,1,1),(1,0,1,1),(0,1,1,1),(1,1,1,1)]),
        Preset::Horizontal4=>(4,1,&[(0,0,1,1),(1,0,1,1),(2,0,1,1),(3,0,1,1)]),
        Preset::Vertical4=>(1,4,&[(0,0,1,1),(0,1,1,1),(0,2,1,1),(0,3,1,1)]),
    };
    let axis=|size:u32,n:u32|->Result<Vec<(u32,u32)>>{
        let usable=size.checked_sub(margin.checked_mul(2).ok_or("margin overflow")?).and_then(|v|v.checked_sub(gap.checked_mul(n-1)?)).ok_or("spacing exceeds canvas")?;
        if usable<2*n{return Err("preset cells too small".into())}
        Ok((0..n).map(|i| (margin+i*gap+2*((usable/2)*i/n),margin+i*gap+2*((usable/2)*(i+1)/n))).collect())
    };
    let x=axis(w,cols)?;let y=axis(h,rows)?;
    Ok(cells.iter().map(|&(c,r,cw,rh)|{let (x0,y0)=(x[c as usize].0,y[r as usize].0);PixelRect::new(x0,y0,x[(c+cw-1) as usize].1-x0,y[(r+rh-1) as usize].1-y0)}).collect())
}

impl Project {
    pub fn validate_layout(&self)->Result<()>{
        let e=&self.export;
        if self.version!=1{return Err("unsupported project schema".into())}
        if !(2..=8192).contains(&e.width)||!(2..=8192).contains(&e.height)||e.width%2!=0||e.height%2!=0{return Err("canvas must be even and 2..8192 pixels per dimension".into())}
        if !(1..=4).contains(&self.slots.len())||self.sources.is_empty()||self.sources.len()>4{return Err("1..4 sources and slots required".into())}
        if e.main_slot>=self.slots.len()||e.qp>51||e.fps.is_some_and(|r|!r.valid()){return Err("invalid main slot, QP or FPS".into())}
        if e.audio_slot.is_some_and(|i|i>=self.slots.len()){return Err("invalid audio slot".into())}
        for (i,s) in self.slots.iter().enumerate(){
            if s.source>=self.sources.len()||!s.rect.fits(e.width,e.height){return Err(format!("invalid slot {i}"))}
            if self.slots[..i].iter().any(|b|s.rect.overlaps(b.rect)){return Err(format!("slot {i} overlaps"))}
        }
        Ok(())
    }
    pub fn plan(&self,info:&[MediaInfo],output:&Path)->Result<Plan>{
        self.validate_layout()?;
        if info.len()!=self.sources.len(){return Err("probe metadata count mismatch".into())}
        let e=&self.export;
        let main=&info[self.slots[e.main_slot].source];
        let fps=e.fps.or(if self.sources[self.slots[e.main_slot].source].kind==MediaKind::Video{main.fps}else{None}).filter(|r|r.valid()).ok_or("explicit FPS required when main source has no valid rate")?;
        let mut slots=Vec::new();let mut notes=Vec::new();let mut ends=Vec::<u32>::new();
        for (i,s) in self.slots.iter().enumerate(){
            let m=&info[s.source];let k=self.sources[s.source].kind;
            if m.attached_picture||(m.alpha&&k!=MediaKind::Gif){return Err(format!("slot {i}: unsupported attached picture or alpha"))}
            let (dw,dh,rotation)=display_geometry(m).map_err(|e|format!("slot {i}: {e}"))?;
            if matches!(m.transfer.as_str(),"smpte2084"|"arib-std-b67"){return Err(format!("slot {i}: HDR is not supported in v1 SDR export"))}
            let defaults=if k==MediaKind::Video{color_defaults(m).map_err(|e|format!("slot {i}: {e}"))?}else{String::new()};
            if !defaults.is_empty(){notes.push(format!("slot {i}: missing color metadata; inferred only unspecified fields: {defaults}; UI must surface assumption"))}
            if dw!=m.width||dh!=m.height||rotation!=0{notes.push(format!("slot {i}: GPU normalize {}x{} SAR {} to {dw}x{dh}, clockwise rotation {rotation}",m.width,m.height,m.sar))}
            if k==MediaKind::Gif {notes.push(format!("slot {i}: GIF is treated as opaque; alpha composition is not supported"));}
            let r=s.crop.unwrap_or(PixelRect::new(0,0,dw,dh));
            if !r.fits(dw,dh){return Err(format!("slot {i}: invalid crop in upright square-pixel coordinates"))}
            let crop=if s.fit==Fit::Cover{cover(r,s.rect)}else{r};
            if crop.w as u64*s.rect.h as u64!=crop.h as u64*s.rect.w as u64 && s.fit==Fit::Cover{
                notes.push(format!("slot {i}: even-grid crop rounded; contain fit preserves aspect"))
            }
            let end=if k==MediaKind::Video{
                let dur=m.duration_ms.ok_or_else(||format!("slot {i}: video duration unavailable"))?;
                let end=s.out_ms.unwrap_or(dur);
                if end>dur||end<=s.in_ms{return Err(format!("slot {i}: invalid trim"))}
                Some(end)
            }else{
                if s.in_ms!=0||s.out_ms.is_some(){return Err(format!("slot {i}: still/GIF trim not yet supported"))}
                None
            };
            let shift=fps.offset_frames(s.offset_ms)?;
            let start=u32::try_from(shift.max(0)).map_err(|_|"delay exceeds supported range")?;
            let skip=u32::try_from(shift.saturating_neg().max(0)).map_err(|_|"negative offset exceeds supported range")?;
            let end_frame=if let Some(end)=end{
                let n=fps.frames(end-s.in_ms)?;
                let remain=n.checked_sub(skip).filter(|n|*n>0).ok_or("negative offset consumes entire video selection")?;
                let stop=start.checked_add(remain).ok_or("timeline overflow")?;
                ends.push(stop);Some(stop)
            }else{None};
            slots.push(ResolvedSlot{source:s.source,display_width:dw,display_height:dh,rotate_clockwise:rotation,color_defaults:defaults,crop,rect:s.rect,in_ms:s.in_ms,end_ms:end,offset_ms:s.offset_ms,start_frame:start,skip_frames:skip,end_frame,end_policy:s.end_policy});
        }
        let frames=if let Some(ms)=e.duration_ms{fps.frames(ms)?}else{
            match e.duration_policy{DurationPolicy::Shortest=>ends.iter().min(),DurationPolicy::Longest=>ends.iter().max()}.copied().ok_or("explicit duration required for all still/GIF")?
        };
        if frames>i32::MAX as u32||slots.iter().any(|s|s.start_frame>=frames||s.start_frame>i32::MAX as u32||s.skip_frames>i32::MAX as u32){return Err("timeline too long or a slot starts after output ends".into())}
        let temporal=slots.iter().any(|s|s.start_frame>0||s.skip_frames>0||s.end_frame.is_some_and(|end|end<frames));
        let depth=if e.encoder==Encoder::H264{8}else{10};
        let pix=if depth==8{"nv12"}else{"p010le"};
        if temporal{notes.push("Offsets rounded to nearest output frame; leading gaps and background EOF use canvas fill; freeze duplicates GPU last-frame references. One tiny solid canvas frame is uploaded and reused.".into())}
        if depth==8{notes.push("H.264 explicitly selected: GPU conversion to NV12 8-bit output".into())}
        if e.fps.is_none(){notes.push(format!("target CFR selected from main source average rate: {}",fps.text()))}
        notes.push(format!("Export graph: CUDA video frames -> Vulkan libplacebo -> CUDA {pix} NVENC; still/GIF CPU decode and conversion only"));
        let mut g=Vec::new();let mut argv=strings(&["-hide_banner","-nostdin","-n","-loglevel","verbose","-benchmark","-init_hw_device",NVIDIA_VULKAN_DEVICE,"-init_hw_device",CUDA_FROM_VULKAN,"-filter_hw_device","cu"]);
        let rate=fps.text();
        for (i,s) in slots.iter().enumerate(){
            let src=&self.sources[s.source];let m=&info[s.source];
            // One input per slot, also when the same source is used twice.
            match src.kind{
                MediaKind::Video=>extend(&mut argv,&["-noautorotate","-hwaccel","cuda","-hwaccel_device","cu","-hwaccel_output_format","cuda"]),
                MediaKind::Still=>extend(&mut argv,&["-framerate",&rate]),
                MediaKind::Gif=>extend(&mut argv,&["-stream_loop","-1","-ignore_loop","1"]),
            }
            if s.rotate_clockwise!=0{extend(&mut argv,&["-display_rotation","0"])}
            extend(&mut argv,&["-i",src.path.to_str().ok_or("non-Unicode source path")?]);
            let pre=match src.kind{
                MediaKind::Video=>{
                    let setparams=if s.color_defaults.is_empty(){String::new()}else{format!(",setparams={}",s.color_defaults)};
                    format!("setpts=PTS-STARTPTS,trim=start={:.3}:end={:.3},setpts=PTS-STARTPTS,fps={rate}{setparams}",s.in_ms as f64/1000.,s.end_ms.unwrap() as f64/1000.)
                },
                MediaKind::Still=>format!("format=p010le,hwupload,loop=loop=-1:size=1:start=0,settb={}/{},setpts=N",fps.den,fps.num),
                MediaKind::Gif=>format!("format=p010le,hwupload,setpts=PTS-STARTPTS,fps={rate}"),
            };
            let mut pre=pre;
            if temporal{
                // CFR frame numbers are shared with the visibility and audio plans.
                let stop=s.end_frame.map(|e|s.skip_frames+(e-s.start_frame));
                if s.skip_frames>0||stop.is_some(){
                    pre.push_str(&format!(",trim=start_frame={}",s.skip_frames));
                    if let Some(n)=stop{pre.push_str(&format!(":end_frame={n}"))}
                    pre.push_str(",setpts=PTS-STARTPTS");
                }
                if s.start_frame>0||stop.is_some_and(|_|s.end_frame.unwrap()<frames){
                    let tail=if s.end_frame.is_some_and(|end|end<frames){-1}else{0};
                    pre.push_str(&format!(",tpad=start={}:start_mode=clone:stop={tail}:stop_mode=clone",s.start_frame));
                }
            }
            pre.push_str(",hwupload=derive_device=vulkan");
            if s.rotate_clockwise!=0||s.display_width!=m.width||s.display_height!=m.height||!matches!(m.sar.as_str(),"1:1"|"N/A"|""|"0:1"){
                // An explicit single-input GPU pass resolves display geometry before the shared pixel crop.
                pre.push_str(&format!(",sidedata=mode=delete:type=DISPLAYMATRIX,libplacebo=inherit_device=1:w={}:h={}:rotate={}:sar=1/1:fit_mode=fill:format=p010le:colorspace=bt709:color_primaries=bt709:color_trc=bt709:range=tv",s.display_width,s.display_height,s.rotate_clockwise));
            }
            g.push(format!("[{i}:v:0]{pre}[s{i}]"));
        }
        let [r,gg,b]=e.background;
        let anchor=usize::from(temporal);
        if temporal{
            // Single tiny opaque canvas; loop a GPU frame rather than generating CPU full-size frames.
            extend(&mut argv,&["-f","lavfi","-i",&format!("color=c=0x{r:02x}{gg:02x}{b:02x}:s=2x2:r={rate}")]);
            g.push(format!("[{}:v:0]trim=end_frame=1,format=p010le,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range=limited,hwupload,loop=loop=-1:size=1:start=0,settb={}/{},setpts=N,setsar=sar={}/{}:max=8192,hwupload=derive_device=vulkan[bg]",slots.len(),fps.den,fps.num,e.width,e.height));
        }
        let expr=|f:fn(&ResolvedSlot)->u32,bg:u32|{
            let mut terms=Vec::new();
            if temporal{terms.push(format!("{bg}*eq(idx,0)"))}
            terms.extend(slots.iter().enumerate().map(|(i,s)|format!("{}*eq(idx,{})",f(s),i+anchor)));terms.join("+")
        };
        let mut xs=Vec::new();
        if temporal{xs.push("0*eq(idx,0)".to_owned());}
        for (i,s) in slots.iter().enumerate(){
            let idx=i+anchor;
            let mut hide=Vec::new();
            if s.start_frame>0{hide.push(format!("lt(n,{})",s.start_frame))}
            if s.end_policy==EndPolicy::Background&&s.end_frame.is_some_and(|end|end<frames){hide.push(format!("gte(n,{})",s.end_frame.unwrap()))}
            if hide.is_empty(){xs.push(format!("{}*eq(idx,{idx})",s.rect.x))}
            else{xs.push(format!("if({},ow+pw,{} )*eq(idx,{idx})",hide.join("+"),s.rect.x))}
        }
        let labels=format!("{}{}",if temporal{"[bg]"}else{""},(0..slots.len()).map(|i|format!("[s{i}]")).collect::<String>());
        let fps_opt=if temporal{format!(":fps={rate}:sar=1/1")}else{":sar=1/1".to_string()};
        g.push(format!("{labels}libplacebo=inputs={}:inherit_device=1:w={}:h={}{fps_opt}:crop_x='{}':crop_y='{}':crop_w='{}':crop_h='{}':pos_x='{}':pos_y='{}':pos_w='{}':pos_h='{}':fit_mode=contain:fillcolor=0x{r:02x}{gg:02x}{b:02x}:format={pix}:colorspace=bt709:color_primaries=bt709:color_trc=bt709:range=tv,hwupload=derive_device=cuda[v]",slots.len()+anchor,e.width,e.height,expr(|s|s.crop.x,0),expr(|s|s.crop.y,0),expr(|s|s.crop.w,2),expr(|s|s.crop.h,2),xs.join("+"),expr(|s|s.rect.y,0),expr(|s|s.rect.w,e.width),expr(|s|s.rect.h,e.height)));
        if let Some(i)=e.audio_slot{
            let s=&slots[i];let m=&info[s.source];
            if self.sources[s.source].kind!=MediaKind::Video{return Err("audio slot must be a video".into())}
            let audio_start=m.audio_start(e.audio_track)?;let track=e.audio_track;
            let delta=(audio_start as f64-m.video_start_ms as f64)/1000.;
            let skip=fps.seconds(s.skip_frames);
            let start=s.in_ms as f64/1000.+skip;
            let end=s.end_ms.unwrap() as f64/1000.;
            let delay_samples=(fps.seconds(s.start_frame)*48000.).round() as u64;
            let target_samples=(fps.seconds(frames)*48000.).round() as u64;
            g.push(format!("[{i}:a:{track}]asetpts=PTS-STARTPTS+({delta:.6})/TB,aresample=48000:async=1:first_pts=0,atrim=start={start:.6}:end={end:.6},asetpts=PTS-STARTPTS,adelay={delay_samples}S:all=1,apad,atrim=end_sample={target_samples},asetpts=N/SR/TB[a]"));
            notes.push(format!("Audio: only slot {i}; {}, AAC, align to quantized video timeline and pad silence",if track==0{"first audio stream".into()}else{format!("audio stream {}",track+1)}));
        }
        let graph=g.join(";");
        extend(&mut argv,&["-filter_complex",&graph,"-map","[v]"]);
        if e.audio_slot.is_some(){extend(&mut argv,&["-map","[a]","-c:a","aac","-b:a","192k"])}else{extend(&mut argv,&["-an"])}
        extend(&mut argv,&["-c:v",e.encoder.name(),"-pix_fmt","cuda","-gpu","0","-preset","p4","-rc","constqp","-qp",&e.qp.to_string()]);
        if e.encoder==Encoder::Hevc{extend(&mut argv,&["-profile:v","main10"])}
        extend(&mut argv,&["-frames:v",&frames.to_string(),"-fps_mode","passthrough","-color_range","tv","-colorspace","bt709","-color_primaries","bt709","-color_trc","bt709",output.to_str().ok_or("non-Unicode output path")?]);
        Ok(Plan{width:e.width,height:e.height,fps,frames,audio:e.audio_slot.is_some(),depth,slots,notes,graph,argv})
    }
}
fn strings(s:&[&str])->Vec<String>{s.iter().map(|v|v.to_string()).collect()}
fn extend(v:&mut Vec<String>,s:&[&str]){v.extend(strings(s))}
pub fn probe_media(ffprobe:&Path,src:&Source)->Result<MediaInfo>{
    let mut command=Command::new(ffprobe);
    #[cfg(all(windows,feature="ui"))] {use std::os::windows::process::CommandExt;command.creation_flags(0x08000000);}
    let out=command.args(["-v","error","-show_streams","-show_format","-of","json"]).arg(&src.path).output().map_err(|e|e.to_string())?;
    if !out.status.success(){return Err(format!("ffprobe: {}",String::from_utf8_lossy(&out.stderr)))}
    let v:serde_json::Value=serde_json::from_slice(&out.stdout).map_err(|e|e.to_string())?;
    let streams=v["streams"].as_array().ok_or("no streams")?;
    let s=streams.iter().find(|v|v["codec_type"].as_str()==Some("video")).ok_or("no video stream")?;
    let start_ms=|v:&serde_json::Value|v["start_time"].as_str().and_then(|s|s.parse::<f64>().ok()).filter(|x|x.is_finite()&&x.abs()<1e9).map(|x|(x*1000.).round() as i64);
    let video_start_ms=start_ms(s).unwrap_or(0);
    let audio_tracks=streams.iter().filter(|v|v["codec_type"].as_str()==Some("audio")).map(|v|AudioTrack{
        codec:v["codec_name"].as_str().unwrap_or("unknown").into(),channels:v["channels"].as_u64().and_then(|n|u32::try_from(n).ok()).unwrap_or(0),
        language:v["tags"]["language"].as_str().unwrap_or("und").into(),title:v["tags"]["title"].as_str().or(v["tags"]["handler_name"].as_str()).unwrap_or("").into(),start_ms:start_ms(v),
    }).collect::<Vec<_>>();
    let audio_start_ms=audio_tracks.first().and_then(|v|v.start_ms);
    let num=|k:&str|s[k].as_u64().and_then(|v|u32::try_from(v).ok()).unwrap_or(0);
    let strval=|k:&str|s[k].as_str().unwrap_or("").to_string();
    let duration=s["duration"].as_str().or(v["format"]["duration"].as_str()).and_then(|d|d.parse::<f64>().ok()).filter(|d|d.is_finite()&&*d>0.&&*d<1e9).map(|d|(d*1000.).floor() as u64);
    let matrix=s["side_data_list"].as_array().and_then(|a|a.iter().find(|v|v["side_data_type"].as_str()==Some("Display Matrix")));
    if let Some(m)=matrix{check_matrix(m["displaymatrix"].as_str().ok_or("display matrix missing")?)?;}
    let rotation=matrix.and_then(|v|v["rotation"].as_f64()).or_else(||s["tags"]["rotate"].as_str().and_then(|s|s.parse().ok())).unwrap_or(0.);
    if !rotation.is_finite()||rotation.abs()>360.||rotation.fract()!=0.{return Err("invalid display rotation".into())}
    let rotation=rotation as i32;
    let pix=strval("pix_fmt");
    let codec=strval("codec_name");
    let alpha=pix.starts_with("yuva")||pix.starts_with("gbrap")||["rgba","bgra","argb","abgr","ya8","ya16le","ya16be"].contains(&pix.as_str());
    if src.kind==MediaKind::Gif&&codec!="gif" {return Err("GIF slot requires GIF input".into())}
    if src.kind==MediaKind::Video&&matches!(codec.as_str(),"gif"|"png"|"mjpeg"|"bmp"|"webp"){return Err("image/GIF must use explicit media kind".into())}
    if src.kind==MediaKind::Still&&!matches!(codec.as_str(),"png"|"mjpeg"|"bmp"|"webp"){return Err("unsupported still format".into())}
    Ok(MediaInfo{width:num("width"),height:num("height"),duration_ms:duration,fps:Rate::parse(&strval("avg_frame_rate")),sar:strval("sample_aspect_ratio"),rotation,transfer:strval("color_transfer"),colorspace:strval("color_space"),primaries:strval("color_primaries"),range:strval("color_range"),codec,attached_picture:s["disposition"]["attached_pic"].as_u64()==Some(1),alpha,audio_start_ms,audio_tracks,video_start_ms})
}
#[cfg(test)]
mod tests{
    use super::*;
    fn info()->MediaInfo{MediaInfo{width:1920,height:1080,duration_ms:Some(10000),fps:Some(Rate{num:30000,den:1001}),sar:"1:1".into(),rotation:0,transfer:"bt709".into(),colorspace:"bt709".into(),primaries:"bt709".into(),range:"tv".into(),codec:"hevc".into(),attached_picture:false,alpha:false,audio_start_ms:None,audio_tracks:vec![],video_start_ms:0}}
    fn project()->Project{Project{version:1,sources:vec![Source{path:"中文 space.mp4".into(),kind:MediaKind::Video}],slots:vec![Slot{source:0,rect:PixelRect::new(0,0,960,1080),crop:None,fit:Fit::Cover,in_ms:1000,out_ms:Some(6000),offset_ms:0,end_policy:EndPolicy::Background},Slot{source:0,rect:PixelRect::new(960,0,960,1080),crop:None,fit:Fit::Cover,in_ms:0,out_ms:None,offset_ms:0,end_policy:EndPolicy::Background}],export:ExportSettings{width:1920,height:1080,encoder:Encoder::Hevc,fps:None,duration_ms:None,duration_policy:DurationPolicy::Shortest,main_slot:0,qp:20,audio_slot:None,audio_track:0,background:[0,0,0]}}}
    #[test]fn gpu_device_selection_is_not_vulkan_index(){let p=project();let plan=p.plan(&[info()],Path::new("out.mp4")).unwrap();let devices=plan.argv.windows(2).filter(|a|a[0]=="-init_hw_device").map(|a|a[1].as_str()).collect::<Vec<_>>();assert_eq!(devices,["vulkan=vk:NVIDIA,disable_multiplane=1,disable_host_image_copy=1","cuda=cu@vk"]);assert!(plan.argv.windows(2).any(|a|a[0]=="-hwaccel_device"&&a[1]=="cu"));}
    #[test]fn preview_keeps_nvidia_device_and_one_readback(){let p=project();let plan=crate::m2::preview_plan(&p,&[info()],3,Path::new("preview.rgba")).unwrap();assert!(plan.argv.contains(&NVIDIA_VULKAN_DEVICE.to_string()));assert!(plan.argv.contains(&CUDA_FROM_VULKAN.to_string()));let g=plan.argv.windows(2).find(|a|a[0]=="-filter_complex").unwrap()[1].as_str();assert_eq!(g.matches("hwdownload").count(),1);assert!(g.contains("scale_cuda=w=960:h=540:format=nv12:passthrough=0,hwdownload"));assert!(!plan.argv.iter().any(|x|x.ends_with("_nvenc")));assert_eq!(plan.frame,3);}
    #[test]fn center_half_and_rate(){let p=project();let plan=p.plan(&[info()],Path::new("out.mp4")).unwrap();assert_eq!(plan.slots[0].crop,PixelRect::new(480,0,960,1080));assert_eq!(plan.frames,149);assert_eq!(plan.fps.text(),"30000/1001");assert_eq!(plan.argv.iter().filter(|v|v.as_str()=="中文 space.mp4").count(),2);assert!(!plan.graph.contains("hwdownload"));assert!(plan.graph.contains("fit_mode=contain"));}
    #[test]fn rejects_invalid(){let mut p=project();p.slots[1].rect.x=958;assert!(p.validate_layout().is_err());let mut p=project();p.slots[0].crop=Some(PixelRect::new(u32::MAX-1,0,8,8));assert!(p.plan(&[info()],Path::new("a")).is_err());let mut m=info();m.transfer="smpte2084".into();assert!(project().plan(&[m],Path::new("a")).is_err());let mut p=project();p.slots[0].offset_ms=-9000;assert!(p.plan(&[info()],Path::new("a")).is_err())}
    #[test]fn timeline_and_audio(){
        let mut p=project();p.export.fps=Some(Rate{num:30,den:1});p.export.duration_policy=DurationPolicy::Longest;
        p.slots[0].offset_ms=500;p.slots[1].offset_ms=-500;p.slots[0].end_policy=EndPolicy::Freeze;
        p.export.audio_slot=Some(0);p.export.encoder=Encoder::H264;
        let mut i=info();i.audio_start_ms=Some(0);let plan=p.plan(&[i],Path::new("out.mp4")).unwrap();
        assert_eq!(plan.slots[0].start_frame,15);assert_eq!(plan.slots[1].skip_frames,15);assert_eq!(plan.frames,285);
        assert_eq!(plan.depth,8);assert!(plan.audio);assert!(plan.graph.contains("adelay=24000S"));assert!(plan.graph.contains("tpad=start=15"));assert!(!plan.graph.contains("hwdownload"));assert!(plan.graph.contains("format=nv12"));
    }
    #[test]fn explicit_audio_track_and_legacy_default(){
        let mut p=project();p.export.audio_slot=Some(1);
        let mut m=info();m.audio_start_ms=Some(0);
        let legacy=p.plan(&[m.clone()],Path::new("out.mp4")).unwrap();
        m.audio_tracks=vec![AudioTrack{codec:"aac".into(),channels:2,language:"eng".into(),title:"Main".into(),start_ms:Some(0)},AudioTrack{codec:"aac".into(),channels:6,language:"jpn".into(),title:"Alt".into(),start_ms:Some(250)}];
        let first=p.plan(&[m.clone()],Path::new("out.mp4")).unwrap();
        assert_eq!(legacy.graph,first.graph);assert_eq!(legacy.argv,first.argv);
        let old=serde_json::to_string(&p).unwrap();assert!(!old.contains("audio_track"));assert_eq!(serde_json::from_str::<Project>(&old).unwrap().export.audio_track,0);
        p.export.audio_track=1;let second=p.plan(&[m.clone()],Path::new("out.mp4")).unwrap();
        assert!(second.graph.contains("[1:a:1]asetpts=PTS-STARTPTS+(0.250000)/TB"));
        assert_eq!(first.graph.split(";[1:a:").next(),second.graph.split(";[1:a:").next());
        assert_eq!(serde_json::from_str::<Project>(&serde_json::to_string(&p).unwrap()).unwrap().export.audio_track,1);
        p.export.audio_track=2;assert!(p.plan(&[m.clone()],Path::new("out.mp4")).is_err());
        p.export.audio_track=1;m.audio_tracks[1].start_ms=None;assert!(p.plan(&[m.clone()],Path::new("out.mp4")).is_err());
        p.export.audio_slot=None;assert!(!p.plan(&[m],Path::new("out.mp4")).unwrap().audio);
    }
    #[test]fn normalize_geometry_and_defaults(){
        let mut i=info();i.width=720;i.height=480;i.sar="8:9".into();i.rotation=90;
        i.colorspace="smpte170m".into();i.primaries="".into();i.transfer="".into();i.range="pc".into();
        assert_eq!(display_geometry(&i).unwrap(),(480,640,270));
        let p=project();let plan=p.plan(&[i.clone()],Path::new("a")).unwrap();
        assert!(plan.graph.contains("rotate=270:sar=1/1"));assert!(plan.graph.contains("color_primaries=smpte170m:color_trc=smpte170m"));assert!(!plan.graph.contains("range=limited"));assert!(!plan.graph.contains("hwdownload"));
        i.rotation=45;assert!(display_geometry(&i).is_err());
        assert!(check_matrix("0: 0 -65536 0\n1: 65536 0 0\n2: 0 0 1073741824").is_ok());
        assert!(check_matrix("0: -65536 0 0\n1: 0 65536 0\n2: 0 0 1073741824").is_err());
    }
    #[test]fn presets_with_spacing(){
        for p in [Preset::Single,Preset::Horizontal2,Preset::Vertical2,Preset::Horizontal3,Preset::Vertical3,Preset::LeftTwo,Preset::RightTwo,Preset::TopTwo,Preset::BottomTwo,Preset::Grid4,Preset::Horizontal4,Preset::Vertical4]{
            let rects=preset_layout(p,1918,1078,10,14).unwrap();
            for (i,r) in rects.iter().enumerate(){assert!(r.fits(1918,1078));assert!(r.x>=10&&r.y>=10&&r.x+r.w<=1908&&r.y+r.h<=1068);assert!(!rects[..i].iter().any(|q|r.overlaps(*q)))}
        }
        assert_eq!(preset_layout(Preset::LeftTwo,1920,1080,10,20).unwrap()[2],PixelRect::new(970,10,940,1060));
        assert!(preset_layout(Preset::Grid4,10,10,10,10).is_err());
    }
    #[test]fn serde_roundtrip(){let p=project();let s=serde_json::to_string(&p).unwrap();let p2:Project=serde_json::from_str(&s).unwrap();assert_eq!(serde_json::to_string(&p2).unwrap(),s);}
    #[test]fn contain_and_three(){let mut p=project();p.slots[0].rect=PixelRect::new(0,0,960,540);p.slots[0].fit=Fit::Contain;let mut new=p.slots[0].clone();new.rect.y=540;p.slots.push(new);let plan=p.plan(&[info()],Path::new("a")).unwrap();assert_eq!(plan.slots[0].crop,PixelRect::new(0,0,1920,1080));assert!(plan.graph.contains("inputs=3"));assert!(!plan.graph.contains("scale="))}
}
