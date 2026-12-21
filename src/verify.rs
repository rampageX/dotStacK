//! Shared M1 output verification; CPU probe is validation only.
use crate::engine::{Plan,Encoder};
use std::{path::Path,fs,process::Command};
type R<T>=std::result::Result<T,Box<dyn std::error::Error>>;
pub fn verify(fp:&Path,out:&Path,plan:&Plan,enc:Encoder,log:&Path)->R<()>{
    let o=Command::new(fp).args(["-v","error","-count_frames","-show_entries","stream=codec_type,codec_name,width,height,pix_fmt,nb_read_frames,avg_frame_rate,sample_aspect_ratio,color_range,color_space,color_transfer,color_primaries,duration:stream_side_data=rotation","-of","json"]).arg(out).output()?;
    fs::write(log,[&o.stdout[..],&o.stderr[..]].concat())?;
    if !o.status.success(){return Err("ffprobe verification failed".into())}
    let v:serde_json::Value=serde_json::from_slice(&o.stdout)?;
    verify_metadata(&v,plan,enc)
}
/// Shared stream invariants. M1 supplies ffprobe frame count; M2 supplies the actual NVDEC count.
pub fn verify_metadata(v:&serde_json::Value,plan:&Plan,enc:Encoder)->R<()>{
    let streams=v["streams"].as_array().ok_or("no output streams")?;
    let s=streams.iter().find(|v|v["codec_type"].as_str()==Some("video")).ok_or("no output video stream")?;
    let expected=match enc{Encoder::Hevc=>"hevc",Encoder::Av1=>"av1",Encoder::H264=>"h264"};
    let aud=streams.iter().filter(|v|v["codec_type"].as_str()==Some("audio")).collect::<Vec<_>>();
    if plan.audio{
        let duration=f64::from(plan.frames)*f64::from(plan.fps.den)/f64::from(plan.fps.num);
        if aud.len()!=1||aud[0]["codec_name"].as_str()!=Some("aac")||!aud[0]["duration"].as_str().and_then(|s|s.parse::<f64>().ok()).is_some_and(|d|(d-duration).abs()<0.075){return Err("audio stream/duration mismatch; output retained".into())}
    }else if !aud.is_empty(){return Err("unexpected audio stream".into())}
    let rate=s["avg_frame_rate"].as_str().and_then(|r|r.split_once('/')).and_then(|(n,d)|Some((n.parse::<u64>().ok()?,d.parse::<u64>().ok()?)));
    let rate_ok=rate.is_some_and(|(n,d)|d>0&&u128::from(n)*u128::from(plan.fps.den)==u128::from(d)*u128::from(plan.fps.num));
    if s["codec_name"].as_str()!=Some(expected)||s["width"].as_u64()!=Some(plan.width as u64)||s["height"].as_u64()!=Some(plan.height as u64)||s["pix_fmt"].as_str()!=Some(if plan.depth==10{"yuv420p10le"}else{"yuv420p"})||s["nb_read_frames"].as_str().and_then(|n|n.parse::<u32>().ok())!=Some(plan.frames)||!rate_ok||s["sample_aspect_ratio"].as_str()!=Some("1:1")||s["color_range"].as_str()!=Some("tv")||s["side_data_list"].as_array().is_some_and(|a|a.iter().any(|d|d["rotation"].as_i64().is_some_and(|r|r!=0)))||["color_space","color_transfer","color_primaries"].iter().any(|k|s[*k].as_str()!=Some("bt709")){return Err("verification mismatch; output retained as unverified".into())}
    Ok(())
}
