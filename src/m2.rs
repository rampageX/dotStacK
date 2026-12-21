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
    let plan=p.plan(info,out)?;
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
/// Cache schema is independent of application build SHA, invalidated on hardware/tool changes.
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
    let p=Project{version:1,sources:vec![source.clone()],slots:vec![Slot{source:0,rect:PixelRect::new(0,0,w,h),crop:None,fit:Fit::Contain,in_ms:0,out_ms:None,offset_ms:0,end_policy:EndPolicy::Background}],export:ExportSettings{width:w,height:h,encoder:Encoder::Hevc,fps:if video{None}else{Some(Rate{num:30,den:1})},duration_ms:if video{None}else{Some(1000)},duration_policy:DurationPolicy::Shortest,main_slot:0,qp:22,audio_slot:None,background:[0,0,0]}};
    p.validate_layout()?;Ok(p)
}
pub fn validate_rects(rects:&[PixelRect],w:u32,h:u32)->Result<()> {
    if w<2||h<2||w>8192||h>8192||w%2!=0||h%2!=0{return Err("invalid even canvas".into())}
    for (i,r) in rects.iter().enumerate(){
        if r.w<2||r.h<2||[r.x,r.y,r.w,r.h].iter().any(|v|v%2!=0)||r.x.checked_add(r.w).is_none_or(|v|v>w)||r.y.checked_add(r.h).is_none_or(|v|v>h){return Err("rectangle exceeds even canvas".into())}
        if rects[..i].iter().any(|b|r.x<b.x+b.w&&b.x<r.x+r.w&&r.y<b.y+b.h&&b.y<r.y+r.h){return Err("rectangles overlap".into())}
    } Ok(())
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
/// A real one-frame CUDA NVENC capability probe, not an encoder-list check.
pub fn capability_args(enc:Encoder)->Vec<String>{
    let pix=if enc==Encoder::H264{"nv12"}else{"p010le"};
    let mut args=["-hide_banner","-nostdin","-loglevel","verbose","-init_hw_device",NVIDIA_VULKAN_DEVICE,"-init_hw_device",CUDA_FROM_VULKAN,"-filter_hw_device","cu","-f","lavfi","-i","color=s=128x128:r=30:d=0.1","-vf"].iter().map(|s|s.to_string()).collect::<Vec<_>>();
    args.push(format!("format={pix},hwupload"));args.extend(["-c:v",enc.name(),"-pix_fmt","cuda","-gpu","0","-frames:v","1","-f","null","-"].iter().map(|s|s.to_string()));args
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn bounded_preview_size(){assert_eq!(preview_size(3840,2160),(960,540));assert_eq!(preview_size(1080,1920),(540,960));assert_eq!(preview_size(640,480),(640,480));}
    #[test]fn all_presets_rescale_without_overlap(){for p in PRESETS{let r=preset_layout(p,1920,1080,0,0).unwrap();validate_rects(&r,1920,1080).unwrap();resize_rects(&r,(1920,1080),(1080,1920)).unwrap();}}
    #[test]fn shared_grid_split(){let r=preset_layout(Preset::Grid4,1920,1080,0,0).unwrap();let next=move_shared_edge(&r,(1920,1080),960,800,false).unwrap();assert_eq!(next[0],PixelRect::new(0,0,800,540));assert_eq!(next[1],PixelRect::new(800,0,1120,540));assert_eq!(next[2],PixelRect::new(0,540,800,540));assert_eq!(next[3],PixelRect::new(800,540,1120,540));assert!(move_shared_edge(&r,(1920,1080),960,-2,false).is_err());assert!(move_shared_edge(&r,(1920,1080),960,801,false).is_err());}
    #[test]fn capability_uses_same_device_and_depth(){for enc in [Encoder::H264,Encoder::Hevc,Encoder::Av1]{let a=capability_args(enc);assert!(a.contains(&NVIDIA_VULKAN_DEVICE.to_string()));assert!(a.contains(&CUDA_FROM_VULKAN.to_string()));assert!(a.contains(&enc.name().to_string()));assert!(a.contains(&format!("format={},hwupload",if enc==Encoder::H264{"nv12"}else{"p010le"})));assert!(!a.iter().any(|s|s.contains("hwdownload")));}}
    #[test]fn strict_and_source_view(){
        let src=Source{path:"sample.mp4".into(),kind:MediaKind::Video};
        let info=MediaInfo{width:640,height:480,duration_ms:Some(2000),fps:Some(Rate{num:30,den:1}),sar:"1:1".into(),rotation:0,transfer:"bt709".into(),colorspace:"bt709".into(),primaries:"bt709".into(),range:"tv".into(),codec:"av1".into(),attached_picture:false,alpha:false,audio_start_ms:None,video_start_ms:0};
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
        assert!(decoder_error("NVENC failed",&p,&[info]).is_none());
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
    #[test]fn capability_cache_matches_hardware_and_binary(){
        let mut id=CapabilityIdentity{schema:1,ffmpeg:"ffmpeg.exe".into(),size:1,modified_ns:"2".into(),gpu:"GPU-X, driver 1".into()};
        let data=serde_json::to_vec(&CapabilityCache{identity:id.clone(),mask:3}).unwrap();
        assert_eq!(cached_capability(&data,&id),Some(3));
        id.gpu="GPU-X, driver 2".into();assert_eq!(cached_capability(&data,&id),None);
        id.gpu="GPU-X, driver 1".into();id.size=2;assert_eq!(cached_capability(&data,&id),None);
        assert_eq!(cached_capability(b"bad",&id),None);
    }
    #[test]fn invalid_edit(){assert!(validate_rects(&[PixelRect::new(0,0,960,1080),PixelRect::new(958,0,960,1080)],1920,1080).is_err());}
}
