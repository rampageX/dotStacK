//! M1.1 CLI and acceptance runner. No GUI, no CPU video export fallback.
use dotstack::engine::*;
use std::{env,fs,path::{Path,PathBuf},process::Command,time::{Instant,SystemTime,UNIX_EPOCH}};
type R<T>=std::result::Result<T,Box<dyn std::error::Error>>;
fn stamp()->R<String>{Ok(format!("{}-{}",SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis(),std::process::id()))}
fn load(p:&Path)->R<Project>{
    let mut project:Project=serde_json::from_slice(&fs::read(p)?)?;
    let base=p.parent().unwrap_or(Path::new("."));
    for s in &mut project.sources {if s.path.is_relative(){s.path=base.join(&s.path)}}
    Ok(project)
}
fn prepare(project:&Project,fp:&Path,output:&Path)->R<Plan>{
    project.validate_layout()?;
    let info=project.sources.iter().map(|s|probe_media(fp,s)).collect::<std::result::Result<Vec<_>,_>>()?;
    Ok(project.plan(&info,output)?)
}
fn verify(fp:&Path,out:&Path,plan:&Plan,enc:Encoder,log:&Path)->R<()>{
    let o=Command::new(fp).args(["-v","error","-select_streams","v:0","-count_frames","-show_entries","stream=codec_name,width,height,pix_fmt,nb_read_frames,avg_frame_rate,color_space,color_transfer,color_primaries","-of","json"]).arg(out).output()?;
    fs::write(log,[&o.stdout[..],&o.stderr[..]].concat())?;
    if !o.status.success(){return Err("ffprobe verification failed".into())}
    let v:serde_json::Value=serde_json::from_slice(&o.stdout)?;
    let s=&v["streams"][0];let expected=if enc==Encoder::Hevc{"hevc"}else{"av1"};
    let rate=s["avg_frame_rate"].as_str().and_then(|r|r.split_once('/')).and_then(|(n,d)|Some((n.parse::<u64>().ok()?,d.parse::<u64>().ok()?)));
    let rate_ok=rate.is_some_and(|(n,d)|d>0&&u128::from(n)*u128::from(plan.fps.den)==u128::from(d)*u128::from(plan.fps.num));
    if s["codec_name"].as_str()!=Some(expected)||s["width"].as_u64()!=Some(plan.width as u64)||s["height"].as_u64()!=Some(plan.height as u64)||s["pix_fmt"].as_str()!=Some("yuv420p10le")||s["nb_read_frames"].as_str().and_then(|n|n.parse::<u32>().ok())!=Some(plan.frames)||!rate_ok||["color_space","color_transfer","color_primaries"].iter().any(|k|s[*k].as_str()!=Some("bt709")){return Err("verification mismatch; output retained as unverified".into())}
    Ok(())
}
fn render(ff:&Path,fp:&Path,p:&Project,out:&Path,report:&Path)->R<f64>{
    if out.exists(){return Err("output already exists; refusing overwrite".into())}
    if out.extension().and_then(|s|s.to_str()).map(|s|s.to_ascii_lowercase()).as_deref()!=Some("mp4"){return Err("output must be MP4".into())}
    let parent=out.parent().filter(|p|!p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let stage=parent.join(format!(".dotstack-unverified-{}",stamp()?));fs::create_dir(&stage)?;
    let temp=stage.join("output.unverified.mp4");
    let plan=prepare(p,fp,&temp)?;
    fs::create_dir_all(report)?;
    fs::write(report.join("plan.json"),serde_json::to_vec_pretty(&plan)?)?;
    let t=Instant::now();
    let o=Command::new(ff).args(&plan.argv).output()?;
    let sec=t.elapsed().as_secs_f64();
    fs::write(report.join("encode.log"),[&o.stdout[..],&o.stderr[..]].concat())?;
    let log=String::from_utf8_lossy(&o.stderr);
    if !o.status.success(){return Err(format!("encode failed; inspect {} and {}",stage.display(),report.display()).into())}
    let required=p.slots.iter().filter(|s|p.sources[s.source].kind==MediaKind::Video).count();
    let count=log.lines().filter(|l|l.contains("input from stream")&&l.contains("pixfmt:cuda")).count();
    if count<required||!log.contains("Imported vulkan device properties")||!log.contains("Using input frames context (format cuda)"){
        return Err(format!("GPU frame evidence missing; retained {}",temp.display()).into())
    }
    verify(fp,&temp,&plan,p.export.encoder,&report.join("verify.json")).map_err(|e|format!("{e}; retained {}",temp.display()))?;
    // Link atomically without clobbering, in the same volume. If unsupported, keep verified file.
    fs::hard_link(&temp,out).map_err(|e|format!("verified output retained at {}: cannot commit without overwrite: {e}",temp.display()))?;
    if let Err(e)=fs::remove_file(&temp){eprintln!("verified output committed; duplicate retained: {e}")}
    let _=fs::remove_dir(&stage);
    Ok(plan.frames as f64/sec)
}
fn fixture(ff:&Path,p:&Path,src:&str,tail:&[&str])->R<()>{
    let o=Command::new(ff).args(["-hide_banner","-nostdin","-n","-f","lavfi","-i",src,"-an"]).args(tail).arg(p).output()?;
    fs::write(p.with_extension("log"),[&o.stdout[..],&o.stderr[..]].concat())?;
    if !o.status.success(){return Err(format!("fixture failed: {}",p.display()).into())}Ok(())
}
fn slot(source:usize,rect:PixelRect,fit:Fit)->Slot{Slot{source,rect,crop:None,fit,in_ms:0,out_ms:None,offset_ms:0}}
fn project(sources:Vec<Source>,slots:Vec<Slot>,encoder:Encoder)->Project{
    Project{version:1,sources,slots,export:ExportSettings{width:1920,height:1080,encoder,fps:Some(Rate{num:30,den:1}),duration_ms:Some(1800),main_slot:0,qp:1,audio_slot:None,background:[64;3]}}
}
fn inspect(ff:&Path,out:&Path,points:&[(u32,u32,u16)],report:&Path)->R<()>{
    let o=Command::new(ff).args(["-v","error","-nostdin","-i"]).arg(out).args(["-frames:v","1","-pix_fmt","yuv420p10le","-f","rawvideo","pipe:1"]).output()?;
    if !o.status.success()||o.stdout.len()!=1920*1080*3{return Err("sample decode failed".into())}
    let mut log=String::new();let mut pass=true;
    for &(x,y,expect) in points{let i=((y*1920+x)*2) as usize;let val=u16::from_le_bytes([o.stdout[i],o.stdout[i+1]]);let yes=val.abs_diff(expect)<=55;pass &=yes;log.push_str(&format!("{x},{y}: expected={expect}, actual={val}, pass={yes}\n"))}
    fs::write(report.join("pixels.txt"),log)?;
    if !pass{return Err("pixel validation failed".into())}Ok(())
}
fn selftest(ff:&Path,fp:&Path,root:&Path)->R<bool>{
    let dir=env::current_dir()?.join(root).join("fixtures");fs::create_dir(&dir)?;
    let ramp=dir.join("中文 ramp.mp4");let png=dir.join("white.png");let gif=dir.join("anim.gif");
    fixture(ff,&ramp,"nullsrc=s=1920x1080:r=30,format=yuv420p10le,geq=lum='64+floor(X*600/W)+floor(Y*200/H)':cb=512:cr=512",&["-vf","trim=end_frame=1,loop=loop=89:size=1:start=0,settb=1/30,setpts=N","-frames:v","90","-c:v","libx265","-preset","ultrafast","-x265-params","lossless=1:pools=2:frame-threads=2","-pix_fmt","yuv420p10le","-color_range","tv","-colorspace","bt709","-color_primaries","bt709","-color_trc","bt709"])?;
    fixture(ff,&png,"color=c=white:s=960x540:r=1:d=1",&["-frames:v","1","-update","1","-c:v","png","-pix_fmt","rgb24"])?;
    fixture(ff,&gif,"color=c=lime:s=960x540:r=2:d=1",&["-vf","drawbox=x=0:y=0:w=iw:h=ih:color=red:t=fill:enable='gte(t,0.5)'","-loop","0","-c:v","gif"])?;
    let video=Source{path:ramp,kind:MediaKind::Video};
    let still=Source{path:png,kind:MediaKind::Still};let gif=Source{path:gif,kind:MediaKind::Gif};
    let p1=project(vec![video.clone()],vec![slot(0,PixelRect::new(0,0,960,1080),Fit::Cover),slot(0,PixelRect::new(960,0,960,1080),Fit::Cover)],Encoder::Hevc);
    let p2=project(vec![video.clone()],vec![slot(0,PixelRect::new(0,0,960,540),Fit::Cover),slot(0,PixelRect::new(0,540,960,540),Fit::Cover),slot(0,PixelRect::new(960,0,960,1080),Fit::Cover)],Encoder::Av1);
    let mut p3=project(vec![video,still,gif],vec![slot(0,PixelRect::new(32,32,640,480),Fit::Cover),slot(1,PixelRect::new(704,32,1184,640),Fit::Contain),slot(2,PixelRect::new(32,544,640,504),Fit::Cover),slot(0,PixelRect::new(704,704,1184,344),Fit::Contain)],Encoder::Av1);
    p3.slots[3].in_ms=500;p3.slots[3].out_ms=Some(2700);
    let mut pass=true;let mut summary=format!("M1.1 build={}\n",option_env!("DOTSTACK_BUILD_ID").unwrap_or("local"));
    let cases=[("center-half",p1,vec![(240,540,389),(720,540,539),(1200,540,389),(1680,540,539)]),("left-two-right-one",p2,vec![(480,270,464),(480,810,464),(1440,540,464)]),("mixed-contain",p3,vec![(8,8,284),(1296,352,940),(350,796,690),(1296,876,464)])];
    for (name,p,points) in cases{
        let report=root.join(name);fs::create_dir(&report)?;
        fs::write(report.join("project.json"),serde_json::to_vec_pretty(&p)?)?;
        let target=report.join("output.mp4");
        let r=render(ff,fp,&p,&target,&report).and_then(|fps|{inspect(ff,&target,&points,&report)?;Ok(fps)});
        let line=match r{Ok(fps)=>format!("{name}: PASS {fps:.2} FPS"),Err(e)=>{pass=false;format!("{name}: FAIL {e}")}};
        println!("{line}");summary.push_str(&format!("{line}\n"));fs::write(root.join("summary.txt"),&summary)?;
    }
    Ok(pass)
}
fn copy_report(src:&Path,dst:&Path)->R<()>{
    fs::create_dir(dst)?;
    for e in fs::read_dir(src)?{let e=e?;let t=e.file_type()?;let n=e.file_name();
        if t.is_dir(){copy_report(&e.path(),&dst.join(n))?}
        else if t.is_file()&&["log","txt","json","csv","err"].iter().any(|x|e.path().extension().and_then(|s|s.to_str())==Some(*x)){fs::copy(e.path(),dst.join(n))?;}
    }Ok(())
}
fn zip(out:&Path)->R<PathBuf>{
    let out=if out.is_absolute(){out.to_path_buf()}else{env::current_dir()?.join(out)};
    let name=out.file_name().ok_or("invalid report path")?.to_string_lossy();let stage=out.with_file_name(format!("{name}-zip-staging"));let zip=out.with_file_name(format!("{name}.zip"));
    if stage.exists()||zip.exists(){return Err("zip path collision".into())}
    copy_report(&out,&stage)?;
    let status=if cfg!(windows){Command::new("powershell.exe").args(["-NoProfile","-NonInteractive","-Command","$ErrorActionPreference='Stop'; Compress-Archive -LiteralPath $env:DOTSTACK_REPORT_STAGE -DestinationPath $env:DOTSTACK_REPORT_ZIP"]).env("DOTSTACK_REPORT_STAGE",&stage).env("DOTSTACK_REPORT_ZIP",&zip).status()?}else{Command::new("zip").arg("-qr").arg(&zip).arg(".").current_dir(&stage).status()?};
    if !status.success()||!zip.is_file(){return Err("ZIP failed; local results retained".into())}fs::remove_dir_all(stage)?;Ok(zip)
}
fn usage(){println!("dotstack-m1 selftest | plan PROJECT.json | render PROJECT.json OUTPUT.mp4\n  --ffmpeg PATH --ffprobe PATH\nM1.1 SDR/P010, no UI. Plan performs probe only; render protects inputs/existing outputs.")}
fn run()->R<bool>{
    let mut it=env::args().skip(1);let mode=it.next().unwrap_or("--help".into());
    if mode=="--help"{usage();return Ok(true)}
    let p=match mode.as_str(){"selftest"=>None,"plan"|"render"=>Some(PathBuf::from(it.next().ok_or("missing project")?)),_=>return Err("unknown mode".into())};
    let out=if mode=="render"{Some(PathBuf::from(it.next().ok_or("missing output")?))}else{None};
    let mut ff=PathBuf::from("ffmpeg");let mut fp=PathBuf::from("ffprobe");
    while let Some(k)=it.next(){match k.as_str(){"--ffmpeg"=>ff=it.next().ok_or("missing ffmpeg path")?.into(),"--ffprobe"=>fp=it.next().ok_or("missing ffprobe path")?.into(),_=>return Err(format!("unknown option {k}").into())}}
    if mode=="plan"{let p=load(&p.unwrap())?;let plan=prepare(&p,&fp,Path::new("output.unverified.mp4"))?;println!("{}",serde_json::to_string_pretty(&plan)?);return Ok(true)}
    let root=PathBuf::from(format!("m11-results-{}-{}",option_env!("DOTSTACK_BUILD_ID").unwrap_or("local"),stamp()?));fs::create_dir(&root)?;
    let result=if let (Some(project),Some(out))=(p,out){load(&project).and_then(|p|render(&ff,&fp,&p,&out,&root)).map(|fps|{println!("PASS {fps:.2} FPS");true})}else{selftest(&ff,&fp,&root)};
    if let Err(e)=&result{fs::write(root.join("error.txt"),format!("{e}\n"))?}
    println!("REPORT ZIP: {}",zip(&root)?.display());result
}
fn main(){match run(){Ok(true)=>{},Ok(false)=>std::process::exit(1),Err(e)=>{eprintln!("{e}");std::process::exit(2)}}}
