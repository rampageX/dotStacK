//! UI-facing geometry and independent bounded static GPU preview planning.
use crate::engine::*;
use std::path::Path;
pub const PRESETS:[Preset;12]=[Preset::Single,Preset::Horizontal2,Preset::Vertical2,Preset::Horizontal3,Preset::Vertical3,Preset::LeftTwo,Preset::RightTwo,Preset::TopTwo,Preset::BottomTwo,Preset::Grid4,Preset::Horizontal4,Preset::Vertical4];
pub fn preview_size(w:u32,h:u32)->(u32,u32){
    let factor=(960.0/f64::from(w.max(h))).min(1.0);
    let even=|v:u32|((f64::from(v)*factor).floor() as u32 & !1).max(2);
    (even(w),even(h))
}
pub struct PreviewPlan {pub argv:Vec<String>,pub width:u32,pub height:u32,pub frame:u32}
pub fn preview_plan(p:&Project,info:&[MediaInfo],frame:u32,out:&Path)->Result<PreviewPlan>{
    let mut p=p.clone();p.export.audio_slot=None;
    let plan=p.plan(info,out)?;
    let (w,h)=preview_size(plan.width,plan.height);
    let frame=frame.min(plan.frames-1);
    // Same full-resolution libplacebo graph, same CFR frame index, then one bounded readback.
    let graph=format!("{};[v]trim=start_frame={frame}:end_frame={},scale_cuda=w={w}:h={h}:format=nv12:passthrough=0,hwdownload,format=nv12,scale=in_color_matrix=bt709:in_range=tv:out_range=pc,format=rgba[pv]",plan.graph,frame+1);
    let mut argv=plan.argv;
    let pos=argv.iter().position(|s|s=="-filter_complex").ok_or("missing GPU graph")?;
    argv.truncate(pos);
    argv.extend(["-filter_complex".into(),graph,"-map".into(),"[pv]".into(),"-an".into(),"-frames:v".into(),"1".into(),"-c:v".into(),"rawvideo".into(),"-threads:v".into(),"1".into(),"-fps_mode".into(),"passthrough".into(),"-pix_fmt".into(),"rgba".into(),"-f".into(),"rawvideo".into(),out.to_str().ok_or("non-Unicode preview path")?.into()]);
    Ok(PreviewPlan{argv,width:w,height:h,frame})
}
pub fn validate_rects(rects:&[PixelRect],w:u32,h:u32)->Result<()> {
    if w<2||h<2||w>8192||h>8192||w%2!=0||h%2!=0{return Err("invalid even canvas".into())}
    for (i,r) in rects.iter().enumerate(){
        if r.w<2||r.h<2||[r.x,r.y,r.w,r.h].iter().any(|v|v%2!=0)||r.x.checked_add(r.w).is_none_or(|v|v>w)||r.y.checked_add(r.h).is_none_or(|v|v>h){return Err("rectangle exceeds even canvas".into())}
        if rects[..i].iter().any(|b|r.x<b.x+b.w&&b.x<r.x+r.w&&r.y<b.y+b.h&&b.y<r.y+r.h){return Err("rectangles overlap".into())}
    } Ok(())
}
pub fn resize_rects(rects:&[PixelRect],old:(u32,u32),new:(u32,u32))->Result<Vec<PixelRect>>{
    if old.0<2||old.1<2||new.0<2||new.1<2||new.0>8192||new.1>8192||new.0%2!=0||new.1%2!=0{return Err("invalid canvas".into())}
    let edge=|x:u32,a:u32,b:u32|((u64::from(x)*u64::from(b)+u64::from(a))/(2*u64::from(a))*2) as u32;
    let rs=rects.iter().map(|r|{let x=edge(r.x,old.0,new.0);let y=edge(r.y,old.1,new.1);PixelRect::new(x,y,edge(r.x+r.w,old.0,new.0)-x,edge(r.y+r.h,old.1,new.1)-y)}).collect::<Vec<_>>();
    validate_rects(&rs,new.0,new.1)?;Ok(rs)
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn bounded_preview_size(){assert_eq!(preview_size(3840,2160),(960,540));assert_eq!(preview_size(1080,1920),(540,960));assert_eq!(preview_size(640,480),(640,480));}
    #[test]fn all_presets_rescale_without_overlap(){for p in PRESETS{let r=preset_layout(p,1920,1080,0,0).unwrap();validate_rects(&r,1920,1080).unwrap();resize_rects(&r,(1920,1080),(1080,1920)).unwrap();}}
    #[test]fn invalid_edit(){assert!(validate_rects(&[PixelRect::new(0,0,960,1080),PixelRect::new(958,0,960,1080)],1920,1080).is_err());}
}
