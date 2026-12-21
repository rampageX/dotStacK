//! UI-facing geometry and independent bounded static GPU preview planning.
use crate::engine::*;
use std::path::Path;
pub const PRESETS:[Preset;12]=[Preset::Single,Preset::Horizontal2,Preset::Vertical2,Preset::Horizontal3,Preset::Vertical3,Preset::LeftTwo,Preset::RightTwo,Preset::TopTwo,Preset::BottomTwo,Preset::Grid4,Preset::Horizontal4,Preset::Vertical4];
pub fn preview_size(w:u32,h:u32)->(u32,u32){
    let factor=(960.0/f64::from(w.max(h))).min(1.0);
    let even=|v:u32|((f64::from(v)*factor).floor() as u32 & !1).max(2);
    (even(w),even(h))
}
pub struct PreviewPlan {pub argv:Vec<String>,pub width:u32,pub height:u32,pub frame:u32,pub first:u32,pub count:u32}
pub fn preview_plan(p:&Project,info:&[MediaInfo],frame:u32,out:&Path)->Result<PreviewPlan>{
    preview_window_plan(p,info,frame,1,out)
}
/// Contiguous exact CFR preview frames; one bounded transfer per frame, at most five frames.
pub fn preview_window_plan(p:&Project,info:&[MediaInfo],frame:u32,window:u32,out:&Path)->Result<PreviewPlan>{
    let mut p=p.clone();p.export.audio_slot=None;
    let plan=m2_export_plan(&p,info,out)?;
    let (w,h)=preview_size(plan.width,plan.height);
    let frame=frame.min(plan.frames-1);
    let count=window.clamp(1,5).min(plan.frames);
    let first=frame.saturating_sub(count/2).min(plan.frames-count);
    // Same full-resolution libplacebo graph, same CFR frame index, then one bounded readback.
    let graph=format!("{};[v]trim=start_frame={first}:end_frame={},scale_cuda=w={w}:h={h}:format=nv12:passthrough=0,hwdownload,format=nv12,scale=in_color_matrix=bt709:in_range=tv:out_range=pc,format=rgba[pv]",plan.graph,first+count);
    let mut argv=plan.argv;
    strict_gpu_args(&mut argv);
    let pos=argv.iter().position(|s|s=="-filter_complex").ok_or("missing GPU graph")?;
    argv.truncate(pos);
    argv.extend(["-filter_complex".into(),graph,"-map".into(),"[pv]".into(),"-an".into(),"-frames:v".into(),count.to_string(),"-c:v".into(),"rawvideo".into(),"-threads:v".into(),"1".into(),"-fps_mode".into(),"passthrough".into(),"-pix_fmt".into(),"rgba".into(),"-f".into(),"rawvideo".into(),out.to_str().ok_or("non-Unicode preview path")?.into()]);
    Ok(PreviewPlan{argv,width:w,height:h,frame,first,count})
}
/// Opening thumbnails only; sample from the beginning and never modify the export timeline.
pub fn opening_samples(fps:Rate,frames:u32)->Vec<u32>{
    if frames==0||!fps.valid(){return vec![]}
    let mut samples=vec![0];
    for ms in [500u64,1000,2000,4000,8000]{
        let n=(ms*u64::from(fps.num)/(1000*u64::from(fps.den))).min(u64::from(frames-1)) as u32;
        if samples.last()!=Some(&n){samples.push(n);}
    }samples
}
/// Inspect only the bounded RGBA display readback; no CPU video decode or composition.
pub fn mostly_black_rgba(rgba:&[u8])->bool{
    let total=rgba.len()/4;if total==0{return true}
    // Rec.709 display luma, with a small tolerance for black-level conversion.
    let lit=rgba.chunks_exact(4).filter(|p|54*u32::from(p[0])+183*u32::from(p[1])+19*u32::from(p[2])>16*256).count();
    lit.saturating_mul(100)<total.saturating_mul(2)
}
#[test]fn opening_black_scan_is_bounded(){
    assert_eq!(opening_samples(Rate{num:30,den:1},900),vec![0,15,30,60,120,240]);
    assert_eq!(opening_samples(Rate{num:30,den:1},20),vec![0,15,19]);
    assert_eq!(opening_samples(Rate{num:30,den:1},1),vec![0]);
    assert!(mostly_black_rgba(&[0,0,0,255].repeat(100)));
    assert!(mostly_black_rgba(&[12,12,12,255].repeat(100)));
    assert!(!mostly_black_rgba(&[0,0,255,255].repeat(100)));
    assert!(!mostly_black_rgba(&[64,64,64,255].repeat(100)));
}
/// Preserve the accepted M1 planner; M2 explicitly converts its tiny colored temporal
/// anchor from RGB to limited BT.709 instead of tagging an implicit YUV conversion.
pub fn m2_export_plan(p:&Project,info:&[MediaInfo],out:&Path)->Result<Plan>{
    let mut plan=p.plan(info,out)?;
    if p.export.background!=[0,0,0] {
        let [r,g,b]=p.export.background;
        let prefix=format!("color=c=0x{r:02x}{g:02x}{b:02x}:s=2x2:r=");
        for arg in &mut plan.argv {
            if arg.starts_with(&prefix){
                arg.push_str(",format=rgb24,scale=out_color_matrix=bt709:out_range=tv,format=p010le");
            }
        }
    }
    Ok(plan)
}
/// Parse only a complete FFmpeg progress line, never report 100% until verification.
pub fn export_progress(log:&str,total:u32)->Option<u32>{
    if total==0{return None}
    let complete=log.rsplit_once('\n')?.0;
    let frame=complete.lines().rev().find_map(|line|line.strip_prefix("frame=")?.trim().parse::<u64>().ok())?;
    Some((frame.saturating_mul(100)/u64::from(total)).min(99) as u32)
}
/// Full hardware decode into the null muxer. No video encode, download, or CPU fallback.
pub fn verify_decode_args(path:&Path)->Result<Vec<String>>{
    let mut argv=["-hide_banner","-nostdin","-xerror","-loglevel","verbose","-benchmark","-progress","pipe:1","-stats_period","0.2","-init_hw_device",NVIDIA_VULKAN_DEVICE,"-init_hw_device",CUDA_FROM_VULKAN,"-filter_hw_device","cu","-noautorotate","-hwaccel","cuda","-hwaccel_device","cu","-hwaccel_output_format","cuda","-err_detect","explode","-i"].iter().map(|s|s.to_string()).collect::<Vec<_>>();
    argv.push(path.to_str().ok_or("non-Unicode verification path")?.into());
    argv.extend(["-map","0:v:0","-map","0:a:0?","-vf","null","-c:v","wrapped_avframe","-pix_fmt","cuda","-fps_mode","passthrough","-c:a","pcm_s16le","-f","null","-"].iter().map(|s|s.to_string()));
    Ok(argv)
}
// FFmpeg may insert a reference-frame count before the output pixel format.
fn wrapped_cuda_output(line:&str)->bool {
    let line=line.trim_start();
    if !line.starts_with("Stream #"){return false}
    let Some((_,desc))=line.split_once("Video: wrapped_avframe,") else{return false};
    let mut fields=desc.split(',').map(str::trim);
    let Some(first)=fields.next() else{return false};
    let format=if let Some(count)=first.strip_suffix(" reference frame").or_else(||first.strip_suffix(" reference frames")){
        if count.parse::<u32>().is_err(){return false}
        fields.next().unwrap_or("")
    }else{first};
    format.split(['(', ' ']).next()==Some("cuda")
}
pub fn verified_frame_count(log:&str,progress:&str,expected:u32)->Result<u32>{
    if !log.lines().any(|l|l.contains("input from stream")&&l.split_whitespace().any(|t|t=="pixfmt:cuda"))||
       !log.lines().any(wrapped_cuda_output){
        return Err("NVDEC verification hardware-frame evidence missing".into())
    }
    if !progress.lines().any(|l|l.trim()=="progress=end"){return Err("NVDEC verification progress did not finish".into())}
    let frames=progress.lines().rev().find_map(|l|l.strip_prefix("frame=")?.trim().parse::<u32>().ok()).ok_or("NVDEC frame count missing")?;
    if frames!=expected{return Err(format!("NVDEC decoded {frames}, expected {expected} frames"))}
    Ok(frames)
}
pub const CAPABILITY_SCHEMA:u32=2;
/// Cache schema is independent of application build SHA, invalidated on hardware/tool/probe changes.
#[derive(Clone,Debug,PartialEq,Eq,serde::Serialize,serde::Deserialize)]
pub struct CapabilityIdentity{pub schema:u32,pub ffmpeg:String,pub size:u64,pub modified_ns:String,pub gpu:String}
#[derive(Clone,Debug,serde::Serialize,serde::Deserialize)]
pub struct CapabilityCache{pub identity:CapabilityIdentity,pub mask:u32}
pub fn cached_capability(bytes:&[u8],identity:&CapabilityIdentity)->Option<u32>{
    let cache:CapabilityCache=serde_json::from_slice(bytes).ok()?;
    (cache.identity==*identity&&cache.mask>0&&cache.mask&!7==0).then_some(cache.mask)
}
/// M2 production processes stop on the first FFmpeg error; leave M1 CLI plans unchanged.
pub fn strict_gpu_args(argv:&mut Vec<String>){
    if !argv.iter().any(|v|v=="-xerror"){argv.insert(0,"-xerror".into());}
}
/// Identify a GPU-decoder initialization error, not a generic encode/filter failure.
pub fn decoder_error(log:&str,p:&Project,info:&[MediaInfo])->Option<String>{
    if !log.contains("Failed setup for format cuda") && !log.contains("Requested hwaccel output format 'cuda' not available"){return None}
    let source=log.lines().find_map(|line|{
        if !line.contains("Requested hwaccel output format 'cuda' not available"){return None}
        line.split_once("[vist#")?.1.split_once(':')?.0.parse::<usize>().ok()
    }).and_then(|i|p.slots.get(i).map(|slot|(i,slot.source)));
    let detail=if let Some((i,src))=source{
        format!("input {} ({}, {})",i+1,info[src].codec,p.sources[src].path.file_name().unwrap_or_default().to_string_lossy())
    }else{"one or more video inputs (see decoder log)".into()};
    Some(format!("CUDA/NVDEC decode unavailable for {detail}. Selected GPU/driver does not support this source or initialization failed. No CPU fallback."))
}
/// Independent full-source display, with no project crop or layout/timing applied.
pub fn source_view_project(source:&Source,info:&MediaInfo)->Result<Project>{
    let (w,h,_)=display_geometry(info)?;
    let video=source.kind==MediaKind::Video;
    let p=Project{version:1,sources:vec![source.clone()],slots:vec![Slot{source:0,rect:PixelRect::new(0,0,w,h),crop:None,fit:Fit::Contain,in_ms:0,out_ms:None,offset_ms:0,end_policy:EndPolicy::Background}],export:ExportSettings{width:w,height:h,encoder:Encoder::Hevc,fps:if video{None}else{Some(Rate{num:30,den:1})},duration_ms:if video{None}else{Some(1000)},duration_policy:DurationPolicy::Shortest,main_slot:0,qp:22,audio_slot:None,audio_track:0,background:[0,0,0]}};
    p.validate_layout()?;Ok(p)
}
pub fn validate_rects(rects:&[PixelRect],w:u32,h:u32)->Result<()> {
    if w<2||h<2||w>8192||h>8192||w%2!=0||h%2!=0{return Err("invalid even canvas".into())}
    for (i,r) in rects.iter().enumerate(){
        if r.w<2||r.h<2||[r.x,r.y,r.w,r.h].iter().any(|v|v%2!=0)||r.x.checked_add(r.w).is_none_or(|v|v>w)||r.y.checked_add(r.h).is_none_or(|v|v>h){return Err("rectangle exceeds even canvas".into())}
        if rects[..i].iter().any(|b|r.x<b.x+b.w&&b.x<r.x+r.w&&r.y<b.y+b.h&&b.y<r.y+r.h){return Err("rectangles overlap".into())}
    } Ok(())
}
/// Route an OS drop using the *painted* canvas and logical client coordinates.
/// In source view, letterbox, margins, gaps or other UI areas, use the selection.
pub fn drop_target(rects:&[PixelRect],canvas:(u32,u32),board:[f64;4],point:[f64;2],selected:usize,source_view:bool)->usize{
    let fallback=selected.min(rects.len().saturating_sub(1));
    let [x,y,w,h]=board;let [px,py]=point;
    if source_view||canvas.0==0||canvas.1==0||w<=0.0||h<=0.0||
       !board.iter().chain(point.iter()).all(|v|v.is_finite())||
       px<x||py<y||px>=x+w||py>=y+h{return fallback}
    let xx=(px-x)*f64::from(canvas.0)/w;
    let yy=(py-y)*f64::from(canvas.1)/h;
    rects.iter().position(|r|xx>=f64::from(r.x)&&xx<f64::from(r.x+r.w)&&yy>=f64::from(r.y)&&yy<f64::from(r.y+r.h)).unwrap_or(fallback)
}
/// Exact preset spacing when untouched, otherwise apply deltas to the edited
/// rectangles, retaining independent split positions and existing custom gaps.
pub fn spacing_layout(rects:&[PixelRect],canvas:(u32,u32),preset:Option<Preset>,old:(u32,u32),new:(u32,u32))->Result<Vec<PixelRect>>{
    validate_rects(rects,canvas.0,canvas.1)?;
    let (om,og)=old;let (nm,ng)=new;
    if [om,og,nm,ng].iter().any(|v|*v>8192||v%2!=0) || nm*2>=canvas.0.min(canvas.1){return Err("Margin and gap must be even pixels and fit the canvas".into())}
    if let Some(p)=preset{
        if preset_layout(p,canvas.0,canvas.1,om,og).is_ok_and(|v|v==rects){
            return preset_layout(p,canvas.0,canvas.1,nm,ng)
        }
    }
    if old==new{return Ok(rects.to_vec())}
    // Split the gap into even edge insets; their sum is exactly the requested gap.
    let half=|g:u32| (g/2)&!1;
    let left=i64::from(half(ng))-i64::from(half(og));
    let right=i64::from(ng-half(ng))-i64::from(og-half(og));
    let edges=|a:u32,b:u32,size:u32|->Result<(u32,u32)>{
        let start=if a==om{i64::from(nm)}else{i64::from(a)+left};
        let end=if b.checked_add(om)==Some(size){i64::from(size)-i64::from(nm)}else{i64::from(b)-right};
        if start<i64::from(nm)||end>i64::from(size)-i64::from(nm)||end-start<2 {
            return Err("Spacing does not fit edited rectangles; adjust rectangle or reduce spacing".into())
        }
        Ok((start as u32,end as u32))
    };
    let mut result=Vec::new();
    for r in rects{
        let (x,xx)=edges(r.x,r.x+r.w,canvas.0)?;
        let (y,yy)=edges(r.y,r.y+r.h,canvas.1)?;
        result.push(PixelRect::new(x,y,xx-x,yy-y));
    }
    validate_rects(&result,canvas.0,canvas.1)?;Ok(result)
}
/// Resize a custom layout on the zero-spacing grid so the committed pixel gap
/// and margin stay fixed rather than being scaled with resolution.
pub fn resize_spaced(rects:&[PixelRect],old:(u32,u32),new:(u32,u32),preset:Option<Preset>,spacing:(u32,u32))->Result<Vec<PixelRect>>{
    if let Some(p)=preset{
        if preset_layout(p,old.0,old.1,spacing.0,spacing.1).is_ok_and(|v|v==rects){
            return preset_layout(p,new.0,new.1,spacing.0,spacing.1)
        }
    }
    let logical=spacing_layout(rects,old,None,spacing,(0,0))?;
    let resized=resize_rects(&logical,old,new)?;
    spacing_layout(&resized,new,None,(0,0),spacing)
}
/// Crop translation and centered zoom on the same even-coordinate grid as export.
pub fn adjust_crop(r:PixelRect,w:u32,h:u32,dx:i64,dy:i64,steps:i64)->Result<PixelRect>{
    validate_rects(&[r],w,h)?;
    let mut nw=r.w;let mut nh=r.h;
    for _ in 0..steps.unsigned_abs().min(20){
        let scale=|v:u32| ((v*9/10)&!1).max(2);
        // Scale proportionally, stopping when either dimension already fills its bound.
        let factor=if steps>0{0.9f64}else{(10.0/9.0f64).min(w as f64/nw as f64).min(h as f64/nh as f64)};
        if steps<0&&factor<=1.0{break}
        if steps>0{nw=scale(nw);nh=scale(nh);}else{
            nw=((nw as f64*factor).round() as u32 & !1).clamp(2,w);
            nh=((nh as f64*factor).round() as u32 & !1).clamp(2,h);
        }
    }
    let pos=|start:u32,old:u32,new:u32,limit:u32,delta:i64| {
        (i64::from(start)+(i64::from(old)-i64::from(new))/2).saturating_add(delta).clamp(0,i64::from(limit-new)) as u32 & !1
    };
    Ok(PixelRect::new(pos(r.x,r.w,nw,w,dx),pos(r.y,r.h,nh,h,dy),nw,nh))
}
pub fn resize_rects(rects:&[PixelRect],old:(u32,u32),new:(u32,u32))->Result<Vec<PixelRect>>{
    if old.0<2||old.1<2||new.0<2||new.1<2||new.0>8192||new.1>8192||new.0%2!=0||new.1%2!=0{return Err("invalid canvas".into())}
    let edge=|x:u32,a:u32,b:u32|((u64::from(x)*u64::from(b)+u64::from(a))/(2*u64::from(a))*2) as u32;
    let rs=rects.iter().map(|r|{let x=edge(r.x,old.0,new.0);let y=edge(r.y,old.1,new.1);PixelRect::new(x,y,edge(r.x+r.w,old.0,new.0)-x,edge(r.y+r.h,old.1,new.1)-y)}).collect::<Vec<_>>();
    validate_rects(&rs,new.0,new.1)?;Ok(rs)
}
/// Move every rectangle boundary aligned to the selected interior split.
pub fn move_shared_edge(rects:&[PixelRect],canvas:(u32,u32),edge:i64,new:i64,vertical:bool)->Result<Vec<PixelRect>>{
    validate_rects(rects,canvas.0,canvas.1)?;
    let limit=i64::from(if vertical{canvas.1}else{canvas.0});
    if edge<=0||edge>=limit||new<=0||new>=limit||edge%2!=0||new%2!=0{return Err("split must be an even interior coordinate".into())}
    let mut updated=rects.to_vec();let mut found=false;
    for r in &mut updated{
        let (start,len)=if vertical{(&mut r.y,&mut r.h)}else{(&mut r.x,&mut r.w)};
        let old=i64::from(*start);let end=old+i64::from(*len);
        let (a,b)=if old==edge{found=true;(new,end)}else if end==edge{found=true;(old,new)}else{(old,end)};
        if b-a<2{return Err("split crosses rectangle boundary".into())}
        *start=a as u32;*len=(b-a) as u32;
    }
    if !found{return Err("no matching split".into())}
    validate_rects(&updated,canvas.0,canvas.1)?;Ok(updated)
}
/// Move both sides of an existing split together, retaining the configured gap.
pub fn move_spaced_edge(rects:&[PixelRect],canvas:(u32,u32),selected:usize,edge:i64,new:i64,vertical:bool,gap:u32)->Result<Vec<PixelRect>>{
    if gap==0{return move_shared_edge(rects,canvas,edge,new,vertical)}
    validate_rects(rects,canvas.0,canvas.1)?;
    let r=rects.get(selected).ok_or("Invalid selected slot")?;
    let (a,b)=if vertical{(r.y,r.y+r.h)}else{(r.x,r.x+r.w)};
    let start=edge==i64::from(a);
    if !start&&edge!=i64::from(b){return Err("Invalid split edge".into())}
    let other=if start{edge-i64::from(gap)}else{edge+i64::from(gap)};
    let delta=new-edge;
    let limit=i64::from(if vertical{canvas.1}else{canvas.0});
    if new<=0||new>=limit||new%2!=0{return Err("Invalid split coordinate".into())}
    let mut updated=rects.to_vec();
    for r in &mut updated{
        let (pos,len)=if vertical{(&mut r.y,&mut r.h)}else{(&mut r.x,&mut r.w)};
        let lo=i64::from(*pos);let hi=lo+i64::from(*len);
        let l=if lo==edge||(!start&&lo==other){lo+delta}else{lo};
        let h=if hi==edge||(start&&hi==other){hi+delta}else{hi};
        if l<0||h>limit||h-l<2{return Err("Split crosses rectangle boundary".into())}
        *pos=l as u32;*len=(h-l) as u32;
    }
    validate_rects(&updated,canvas.0,canvas.1)?;Ok(updated)
}
/// Only an explicit codec/features rejection can be treated as persistent unsupported hardware.
pub fn nvenc_unsupported(log:&str)->bool{
    log.lines().any(|l|l.contains("_nvenc @")&&(l.contains("Codec not supported")||l.contains("Provided device doesn't support required NVENC features")))
}
/// A real one-frame CUDA NVENC capability probe, not an encoder-list check.
pub fn capability_args(enc:Encoder)->Vec<String>{
    let pix=if enc==Encoder::H264{"nv12"}else{"p010le"};
    let mut args=["-hide_banner","-nostdin","-loglevel","verbose","-init_hw_device",NVIDIA_VULKAN_DEVICE,"-init_hw_device",CUDA_FROM_VULKAN,"-filter_hw_device","cu","-f","lavfi","-i","color=s=1280x720:r=30:d=0.1","-vf"].iter().map(|s|s.to_string()).collect::<Vec<_>>();
    args.push(format!("format={pix},hwupload"));args.extend(["-c:v",enc.name(),"-pix_fmt","cuda","-gpu","0","-frames:v","1","-f","null","-"].iter().map(|s|s.to_string()));args
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn bounded_preview_size(){assert_eq!(preview_size(3840,2160),(960,540));assert_eq!(preview_size(1080,1920),(540,960));assert_eq!(preview_size(640,480),(640,480));}
    #[test]fn all_presets_rescale_without_overlap(){for p in PRESETS{let r=preset_layout(p,1920,1080,0,0).unwrap();validate_rects(&r,1920,1080).unwrap();resize_rects(&r,(1920,1080),(1080,1920)).unwrap();}}
    #[test]fn shared_grid_split(){let r=preset_layout(Preset::Grid4,1920,1080,0,0).unwrap();let next=move_shared_edge(&r,(1920,1080),960,800,false).unwrap();assert_eq!(next[0],PixelRect::new(0,0,800,540));assert_eq!(next[1],PixelRect::new(800,0,1120,540));assert_eq!(next[2],PixelRect::new(0,540,800,540));assert_eq!(next[3],PixelRect::new(800,540,1120,540));assert!(move_shared_edge(&r,(1920,1080),960,-2,false).is_err());assert!(move_shared_edge(&r,(1920,1080),960,801,false).is_err());}
    #[test]fn drop_targets_use_painted_canvas_and_exclude_gaps(){
        let rects=preset_layout(Preset::LeftTwo,1920,1080,20,20).unwrap();
        let board=[100.0,50.0,960.0,540.0];
        // top-left, bottom-left, full-height right (non-selected).
        for (p,expected) in [([200.0,100.0],0),([200.0,450.0],1),([900.0,200.0],2)]{
            assert_eq!(drop_target(&rects,(1920,1080),board,p,1,false),expected);
        }
        // Vertical gap, horizontal gap, outer margin, outside board, nonclient,
        // and exact right/bottom edge all fall back to the selected slot.
        for p in [[580.0,200.0],[200.0,320.0],[105.0,55.0],[99.0,100.0],[-1.0,-1.0],[1060.0,100.0],[200.0,590.0]]{
            assert_eq!(drop_target(&rects,(1920,1080),board,p,1,false),1);
        }
        assert_eq!(drop_target(&rects,(1920,1080),board,[900.0,200.0],0,true),0);
        assert_eq!(drop_target(&rects,(1920,1080),[0.0;4],[0.0;2],2,false),2);
        assert_eq!(drop_target(&rects,(1920,1080),board,[f64::NAN,200.0],1,false),1);
        // Non-uniform edited split and logical coordinates on a smaller display.
        let custom=[PixelRect::new(0,0,800,1080),PixelRect::new(820,0,1100,1080)];
        let b=[20.0,30.0,480.0,270.0];
        assert_eq!(drop_target(&custom,(1920,1080),b,[230.0,100.0],0,false),1);
        assert_eq!(drop_target(&custom,(1920,1080),b,[222.0,100.0],1,false),1);
        assert_eq!(drop_target(&custom,(1920,1080),b,[222.0,100.0],0,false),0);
    }
    #[test]fn independent_spacing_and_resize(){
        for p in PRESETS{
            let r=preset_layout(p,1920,1080,0,0).unwrap();
            let spaced=spacing_layout(&r,(1920,1080),Some(p),(0,0),(16,22)).unwrap();
            assert_eq!(spaced,preset_layout(p,1920,1080,16,22).unwrap());
            assert_eq!(resize_spaced(&spaced,(1920,1080),(1280,720),Some(p),(16,22)).unwrap(),preset_layout(p,1280,720,16,22).unwrap());
            assert_eq!(spacing_layout(&spaced,(1920,1080),Some(p),(16,22),(0,0)).unwrap(),r);
        }
        let r=vec![PixelRect::new(0,0,800,1080),PixelRect::new(800,0,1120,1080)];
        let spaced=spacing_layout(&r,(1920,1080),Some(Preset::Horizontal2),(0,0),(16,22)).unwrap();
        assert_eq!(spaced,vec![PixelRect::new(16,16,772,1048),PixelRect::new(810,16,1094,1048)]);
        assert_eq!(spacing_layout(&spaced,(1920,1080),None,(16,22),(0,0)).unwrap(),r);
        assert!(spacing_layout(&r,(1920,1080),None,(0,0),(16,23)).is_err());
        assert!(spacing_layout(&r,(1920,1080),None,(0,0),(16,2000)).is_err());
        let resized=resize_spaced(&spaced,(1920,1080),(1280,720),None,(16,22)).unwrap();
        assert_eq!(resized[1].x-resized[0].x-resized[0].w,22);
        assert_eq!(resized[0].x,16);
    }
    #[test]fn three_columns_middle_grows_both_directions(){
        for (margin,gap) in [(0,0),(20,10),(20,24)]{
            let canvas=(1920,1080);let r=preset_layout(Preset::Horizontal3,canvas.0,canvas.1,margin,gap).unwrap();
            let left=i64::from(r[1].x);
            let a=move_spaced_edge(&r,canvas,1,left,left-100,false,gap).unwrap();
            let right=i64::from(a[1].x+a[1].w);
            let b=move_spaced_edge(&a,canvas,1,right,right+100,false,gap).unwrap();
            assert_eq!(b[1].w,r[1].w+200);
            assert_eq!(b[0].w,r[0].w-100);assert_eq!(b[2].w,r[2].w-100);
            assert_eq!(b[1].x-b[0].x-b[0].w,gap);assert_eq!(b[2].x-b[1].x-b[1].w,gap);
            assert_eq!(b[0].x,margin);assert_eq!(b[2].x+b[2].w,canvas.0-margin);
            let c=move_spaced_edge(&b,canvas,1,right+100,right,false,gap).unwrap();
            assert_eq!(move_spaced_edge(&c,canvas,1,left-100,left,false,gap).unwrap(),r);
        }
    }
    #[test]fn middle_expands_into_manually_created_blank_space(){
        let r=vec![PixelRect::new(0,0,600,1080),PixelRect::new(700,0,500,1080),PixelRect::new(1300,0,620,1080)];
        let a=move_spaced_edge(&r,(1920,1080),1,700,600,false,0).unwrap();
        let b=move_spaced_edge(&a,(1920,1080),1,1200,1300,false,0).unwrap();
        assert_eq!(b[1],PixelRect::new(600,0,700,1080));assert_eq!(b[0],r[0]);assert_eq!(b[2],r[2]);
    }
    #[test]fn spaced_shared_split_preserves_gap(){
        let r=preset_layout(Preset::Grid4,960,540,16,24).unwrap();
        let edge=i64::from(r[0].x+r[0].w);
        let moved=move_spaced_edge(&r,(960,540),0,edge,edge-40,false,24).unwrap();
        for (a,b) in [(0,1),(2,3)]{
            assert_eq!(moved[b].x-(moved[a].x+moved[a].w),24);
            assert_eq!(moved[a].w,r[a].w-40);
        }
        assert_eq!(move_spaced_edge(&moved,(960,540),1,i64::from(moved[1].x),i64::from(r[1].x),false,24).unwrap(),r);
        assert!(move_spaced_edge(&r,(960,540),0,edge,10,false,24).is_err());
    }
    #[test]fn capability_uses_same_device_and_depth(){for enc in [Encoder::H264,Encoder::Hevc,Encoder::Av1]{let a=capability_args(enc);assert!(a.contains(&NVIDIA_VULKAN_DEVICE.to_string()));assert!(a.contains(&CUDA_FROM_VULKAN.to_string()));assert!(a.contains(&enc.name().to_string()));assert!(a.contains(&"color=s=1280x720:r=30:d=0.1".to_string()));assert!(a.windows(2).any(|v|v[0]=="-frames:v"&&v[1]=="1"));assert!(a.contains(&format!("format={},hwupload",if enc==Encoder::H264{"nv12"}else{"p010le"})));assert!(!a.iter().any(|s|s.contains("hwdownload")));}}
    #[test]fn strict_and_source_view(){
        let src=Source{path:"sample.mp4".into(),kind:MediaKind::Video};
        let info=MediaInfo{width:640,height:480,duration_ms:Some(2000),fps:Some(Rate{num:30,den:1}),sar:"1:1".into(),rotation:0,transfer:"bt709".into(),colorspace:"bt709".into(),primaries:"bt709".into(),range:"tv".into(),codec:"av1".into(),attached_picture:false,alpha:false,audio_start_ms:None,audio_tracks:vec![],video_start_ms:0};
        let p=source_view_project(&src,&info).unwrap();
        let plan=preview_plan(&p,&[info.clone()],0,Path::new("x.rgba")).unwrap();
        let last=preview_window_plan(&p,&[info.clone()],59,5,Path::new("x.rgba")).unwrap();
        assert_eq!((last.first,last.count,last.frame),(55,5,59));
        let early=preview_window_plan(&p,&[info.clone()],0,5,Path::new("x.rgba")).unwrap();
        assert_eq!((early.first,early.count,early.frame),(0,5,0));
        assert_eq!(early.argv.iter().find(|s|s.contains("hwdownload")).unwrap().matches("hwdownload").count(),1);
        assert_eq!((plan.width,plan.height),(640,480));
        assert_eq!(plan.argv.iter().filter(|a|a.as_str()=="-xerror").count(),1);
        assert!(!p.plan(&[info.clone()],Path::new("x.mp4")).unwrap().argv.contains(&"-xerror".into()));
        let l="[av1] Failed setup for format cuda: hwaccel initialisation returned error.\n[vist#0:0/av1 @ 00] Requested hwaccel output format 'cuda' not available";
        assert!(decoder_error(l,&p,&[info.clone()]).unwrap().contains("input 1 (av1, sample.mp4)"));
        assert!(decoder_error("NVENC failed",&p,&[info.clone()]).is_none());
        let mut colored=p.clone();colored.export.background=[48,112,192];
        colored.slots[0].offset_ms=500;colored.export.duration_ms=Some(2000);
        let old=colored.plan(&[info.clone()],Path::new("x.mp4")).unwrap();
        let gpu=m2_export_plan(&colored,&[info.clone()],Path::new("x.mp4")).unwrap();
        assert_eq!(gpu.graph,old.graph);
        assert!(gpu.graph.contains("fillcolor=0x3070c0"));
        assert!(gpu.argv.iter().any(|a|a.starts_with("color=c=0x3070c0:s=2x2:")&&a.contains("format=rgb24,scale=out_color_matrix=bt709:out_range=tv,format=p010le")));
        assert!(!old.argv.iter().any(|a|a.contains("scale=out_color_matrix=bt709")));
        assert!(!gpu.graph.contains("hwdownload"));
        let preview=preview_plan(&colored,&[info],0,Path::new("out.rgba")).unwrap();
        assert!(preview.argv.iter().any(|a|a.contains("scale=out_color_matrix=bt709:out_range=tv")));
        assert_eq!(preview.argv.iter().find(|a|a.contains("hwdownload")).unwrap().matches("hwdownload").count(),1);
    }
    #[test]fn crop_adjustment_is_even_and_clamped(){
        let r=PixelRect::new(0,0,1920,1080);
        let zoom=adjust_crop(r,1920,1080,0,0,1).unwrap();
        assert_eq!(zoom,PixelRect::new(96,54,1728,972));
        let moved=adjust_crop(zoom,1920,1080,i64::MAX,i64::MIN,0).unwrap();
        assert_eq!(moved,PixelRect::new(192,0,1728,972));
        let back=adjust_crop(zoom,1920,1080,0,0,-1).unwrap();
        assert_eq!(back,r);
        let tiny=adjust_crop(r,1920,1080,0,0,100).unwrap();
        validate_rects(&[tiny],1920,1080).unwrap();
    }
    #[test]fn progress_is_bounded_and_ignores_partial_lines(){assert_eq!(export_progress("frame=20\r\nprogress=continue\r\nframe=9",100),Some(20));assert_eq!(export_progress("frame=100\nprogress=end\n",100),Some(99));assert_eq!(export_progress("frame=100",100),None);}
    #[test]fn verify_requires_all_hardware_frames(){
        let a=verify_decode_args(Path::new("out.mp4")).unwrap();
        assert!(a.contains(&"cuda".into()));assert!(a.contains(&"-xerror".into()));
        assert!(!a.iter().any(|x|x=="-frames:v"||x.contains("hwdownload")||x.ends_with("_nvenc")));
        let input="[graph -1 input from stream 0:0 @ 0000000000724900] w:1920 h:1080 pixfmt:cuda tb:1/24000";
        let log=&format!("{input}\r\n  Stream #0:0(und): Video: wrapped_avframe, cuda(tv)");
        // Regression from Test 06 T600 report: verbose stream descriptor includes reference frames.
        let real=&format!("{input}\r\n  Stream #0:0(und): Video: wrapped_avframe, 1 reference frame, cuda(tv, bt709, progressive, left), 1920x1080 [SAR 1:1 DAR 16:9], q=2-31");
        assert_eq!(verified_frame_count(real,"frame=2384\r\nprogress=continue\r\nframe=2648\r\nprogress=end\r\n",2648).unwrap(),2648);
        assert!(wrapped_cuda_output("  Stream #0:0: Video: wrapped_avframe, 2 reference frames, cuda(tv)"));
        assert!(!wrapped_cuda_output("  Stream #0:0: Video: wrapped_avframe, 1 reference frame, yuv420p(cuda)"));
        assert!(!wrapped_cuda_output("  Stream #0:0: Video: wrapped_avframe, cuda_fake"));
        assert!(!wrapped_cuda_output("metadata Video: wrapped_avframe, cuda"));
        assert!(verified_frame_count(&real.replace("pixfmt:cuda","pixfmt:yuv420p"),"frame=2648\nprogress=end\n",2648).is_err());
        assert!(verified_frame_count(&real.replace("cuda(tv","yuv420p(tv"),"frame=2648\nprogress=end\n",2648).is_err());
        assert_eq!(verified_frame_count(log,"frame=59\nprogress=continue\nframe=60\nprogress=end\n",60).unwrap(),60);
        assert!(verified_frame_count(log,"frame=59\nprogress=end\n",60).is_err());
        assert!(verified_frame_count(log,"frame=60\nprogress=continue\n",60).is_err());
        assert!(verified_frame_count("Video: wrapped_avframe, yuv420p","frame=60\nprogress=end\n",60).is_err());
    }
    #[test]fn capability_failure_classification(){
        assert!(nvenc_unsupported("[av1_nvenc @ 0000] Codec not supported"));
        assert!(!nvenc_unsupported("[av1_nvenc @ 0000] InitializeEncoder failed: invalid param (8): Frame dimensions are less than the minimum supported value."));
        assert!(!nvenc_unsupported("Codec not supported"));
    }
    #[test]fn capability_cache_matches_hardware_and_binary(){
        let mut id=CapabilityIdentity{schema:CAPABILITY_SCHEMA,ffmpeg:"ffmpeg.exe".into(),size:1,modified_ns:"2".into(),gpu:"GPU-X, driver 1".into()};
        let data=serde_json::to_vec(&CapabilityCache{identity:id.clone(),mask:3}).unwrap();
        assert_eq!(cached_capability(&data,&id),Some(3));
        id.schema=1;assert_eq!(cached_capability(&data,&id),None);id.schema=CAPABILITY_SCHEMA;
        id.gpu="GPU-X, driver 2".into();assert_eq!(cached_capability(&data,&id),None);
        id.gpu="GPU-X, driver 1".into();id.size=2;assert_eq!(cached_capability(&data,&id),None);
        assert_eq!(cached_capability(b"bad",&id),None);
    }
    #[test]fn invalid_edit(){assert!(validate_rects(&[PixelRect::new(0,0,960,1080),PixelRect::new(958,0,960,1080)],1920,1080).is_err());}
}
