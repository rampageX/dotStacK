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
    let o=Command::new(fp).args(["-v","error","-count_frames","-show_entries","stream=codec_type,codec_name,width,height,pix_fmt,nb_read_frames,avg_frame_rate,sample_aspect_ratio,color_range,color_space,color_transfer,color_primaries,duration:stream_side_data=rotation","-of","json"]).arg(out).output()?;
    fs::write(log,[&o.stdout[..],&o.stderr[..]].concat())?;
    if !o.status.success(){return Err("ffprobe verification failed".into())}
    let v:serde_json::Value=serde_json::from_slice(&o.stdout)?;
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
fn slot(source:usize,rect:PixelRect,fit:Fit)->Slot{Slot{source,rect,crop:None,fit,in_ms:0,out_ms:None,offset_ms:0,end_policy:EndPolicy::Background}}
fn project(sources:Vec<Source>,slots:Vec<Slot>,encoder:Encoder)->Project{
    Project{version:1,sources,slots,export:ExportSettings{width:1920,height:1080,encoder,fps:Some(Rate{num:30,den:1}),duration_ms:Some(1800),duration_policy:DurationPolicy::Shortest,main_slot:0,qp:1,audio_slot:None,background:[64;3]}}
}
fn inspect(ff:&Path,out:&Path,points:&[(u32,u32,u16)],report:&Path)->R<()>{
    let o=Command::new(ff).args(["-v","error","-nostdin","-i"]).arg(out).args(["-frames:v","1","-pix_fmt","yuv420p10le","-f","rawvideo","pipe:1"]).output()?;
    if !o.status.success()||o.stdout.len()!=1920*1080*3{return Err("sample decode failed".into())}
    let mut log=String::new();let mut pass=true;
    for &(x,y,expect) in points{let i=((y*1920+x)*2) as usize;let val=u16::from_le_bytes([o.stdout[i],o.stdout[i+1]]);let yes=val.abs_diff(expect)<=55;pass &=yes;log.push_str(&format!("{x},{y}: expected={expect}, actual={val}, pass={yes}\n"))}
    fs::write(report.join("pixels.txt"),log)?;
    if !pass{return Err("pixel validation failed".into())}Ok(())
}
fn av_fixture(ff:&Path,p:&Path,a:&str,b:&str,tone:u32)->R<()>{
    let o=Command::new(ff).args(["-hide_banner","-nostdin","-n","-f","lavfi","-i",&format!("color=c={a}:s=1280x720:r=30:d=2"),"-f","lavfi","-i",&format!("sine=frequency={tone}:sample_rate=48000:duration=2"),"-vf",&format!("drawbox=x=0:y=0:w=iw:h=ih:color={b}:t=fill:enable='gte(t,1)'"),"-c:v","libx264","-preset","ultrafast","-pix_fmt","yuv420p","-color_range","tv","-colorspace","bt709","-color_primaries","bt709","-color_trc","bt709","-c:a","aac","-b:a","192k"]).arg(p).output()?;
    fs::write(p.with_extension("log"),[&o.stdout[..],&o.stderr[..]].concat())?;
    if !o.status.success(){return Err("AV fixture failed".into())}Ok(())
}
fn timeline_pixels(ff:&Path,out:&Path,report:&Path)->R<()>{
    let samples=[7,22,37,52,67,82];
    let select=samples.iter().map(|n|format!("eq(n\\,{n})")).collect::<Vec<_>>().join("+");
    let o=Command::new(ff).args(["-v","error","-nostdin","-i"]).arg(out).args(["-vf",&format!("select={select}"),"-fps_mode","passthrough","-pix_fmt","yuv420p10le","-f","rawvideo","pipe:1"]).output()?;
    let size=1920*1080*3;
    if !o.status.success()||o.stdout.len()!=size*samples.len(){return Err("timeline sample decode failed".into())}
    let left=[64,284,284,724,724,724];let right=[560,174,174,64,64,64];
    let mut log=String::new();let mut ok=true;
    for (i,f) in o.stdout.chunks_exact(size).enumerate(){
        for (x,expected) in [(480u32,left[i]),(1440u32,right[i])]{
            let index=((540*1920+x)*2) as usize;let actual=u16::from_le_bytes([f[index],f[index+1]]);
            let pass=actual.abs_diff(expected)<=35;ok &=pass;
            log.push_str(&format!("frame={} x={x} expected={expected} actual={actual} pass={pass}\n",samples[i]));
        }
    }
    fs::write(report.join("timeline-pixels.txt"),log)?;
    let o=Command::new(ff).args(["-v","error","-nostdin","-i"]).arg(out).args(["-map","0:a:0","-ac","1","-ar","48000","-f","f32le","pipe:1"]).output()?;
    if !o.status.success()||o.stdout.len()<48000*3*4{return Err("audio decode too short".into())}
    let pcm=o.stdout.chunks_exact(4).map(|p|f32::from_le_bytes(p.try_into().unwrap()) as f64).collect::<Vec<_>>();
    let mut log=String::new();
    for (start,active) in [(0.10,false),(0.65,true),(1.35,true),(2.20,true),(2.65,false)]{
        let n=(start*48000.) as usize;let samples=&pcm[n..n+4800];
        let rms=(samples.iter().map(|x|x*x).sum::<f64>()/samples.len() as f64).sqrt();
        let tone=|hz:f64|{let (mut a,mut b)=(0.,0.);for(i,x)in samples.iter().enumerate(){let phase=i as f64*std::f64::consts::TAU*hz/48000.;a+=x*phase.cos();b+=x*phase.sin()}(a*a+b*b).sqrt()/samples.len() as f64};
        let a=tone(440.);let b=tone(880.);let pass=if active{rms>0.02&&a>0.015&&a>5.*b}else{rms<0.005};ok &=pass;
        log.push_str(&format!("t={start:.2} rms={rms:.5} 440Hz={a:.5} 880Hz={b:.5} expected_active={active} pass={pass}\n"));
    }
    fs::write(report.join("audio.txt"),log)?;
    if !ok{return Err("timeline/audio sample verification failed".into())}Ok(())
}
fn remux_rotation(ff:&Path,src:&Path,dst:&Path,rotation:&str)->R<()>{
    let mut c=Command::new(ff);c.args(["-hide_banner","-nostdin","-n","-display_rotation",rotation,"-i"]).arg(src).args(["-c","copy"]);
    let o=c.arg(dst).output()?;fs::write(dst.with_extension("log"),[&o.stdout[..],&o.stderr[..]].concat())?;
    if !o.status.success(){return Err("remux normalization fixture failed".into())}Ok(())
}
fn first_frame(ff:&Path,src:&Path,filter:&str)->R<Vec<u8>>{
    let mut c=Command::new(ff);c.args(["-v","error","-nostdin","-i"]).arg(src);
    if !filter.is_empty(){c.args(["-vf",filter]);}
    let o=c.args(["-frames:v","1","-pix_fmt","yuv420p10le","-f","rawvideo","pipe:1"]).output()?;
    if !o.status.success(){return Err(format!("reference decode: {}",String::from_utf8_lossy(&o.stderr)).into())}Ok(o.stdout)
}
fn yuv(frame:&[u8],w:u32,h:u32,x:u32,y:u32)->[u16;3]{
    let size=(w*h) as usize;let chroma=((y/2)*(w/2)+x/2) as usize;
    let at=|i:usize|u16::from_le_bytes([frame[2*i],frame[2*i+1]]);
    [at((y*w+x) as usize),at(size+chroma),at(size+size/4+chroma)]
}
fn normalize_pixels(ff:&Path,fp:&Path,out:&Path,p:&Project,report:&Path,color:bool)->R<()>{
    let plan=prepare(p,fp,out)?;let actual=first_frame(ff,out,"")?;
    if actual.len()!=1920*1080*3{return Err("output frame size mismatch".into())}
    let mut ok=true;let mut log=String::new();
    for s in &plan.slots{
        let source=&p.sources[s.source];let c=s.crop;let r=s.rect;
        let mut filter=String::new();
        if !s.color_defaults.is_empty(){filter.push_str(&format!("setparams={},",s.color_defaults));}
        if color{filter.push_str("colorspace=all=bt709:range=tv:format=yuv420p10,");}
        filter.push_str(&format!("scale={}:{},setsar=1,crop={}:{}:{}:{},scale={}:{}",s.display_width,s.display_height,c.w,c.h,c.x,c.y,r.w,r.h));
        let reference=first_frame(ff,&source.path,&filter)?;
        if reference.len()!=(r.w*r.h*3) as usize{return Err("reference frame size mismatch".into())}
        let raw=if color{Some(first_frame(ff,&source.path,&format!("scale={}:{}",r.w,r.h))?)}else{None};
        for (x,y) in [(r.w/4,r.h/4),(r.w*3/4,r.h/4),(r.w/4,r.h*3/4),(r.w*3/4,r.h*3/4)]{
            let expect=yuv(&reference,r.w,r.h,x,y);let got=yuv(&actual,1920,1080,r.x+x,r.y+y);
            let converted=raw.as_ref().map(|f|yuv(f,r.w,r.h,x,y));
            let distance=|a:[u16;3],b:[u16;3]|(0..3).map(|k|u32::from(a[k].abs_diff(b[k]))).sum::<u32>();
            let different=converted.is_none_or(|v|distance(v,expect)>=25&&distance(got,expect)+8<distance(got,v));
            let pass=(0..3).all(|k|got[k].abs_diff(expect[k])<=if color{30}else{24})&&(!color||different);ok &=pass;
            log.push_str(&format!("slot={} x={x} y={y} expected={expect:?} actual={got:?} raw={converted:?} conversion_distinguishable={different} pass={pass}\n",s.source));
        }
    }
    fs::write(report.join("normalization-pixels.txt"),log)?;
    if !ok{return Err("upright geometry or SDR color reference mismatch".into())}Ok(())
}
fn normalization_tests(ff:&Path,fp:&Path,root:&Path,dir:&Path,ramp:&Path,summary:&mut String)->R<bool>{
    let mut pass=true;
    let mut sources=Vec::new();
    for rot in ["90","-90","180"]{
        let src=dir.join(format!("rotation-{rot}.mp4"));remux_rotation(ff,ramp,&src,rot)?;
        let p=Source{path:src,kind:MediaKind::Video};let m=probe_media(fp,&p)?;
        if m.rotation.rem_euclid(360)!=rot.parse::<i32>()?.rem_euclid(360){return Err("rotation fixture metadata mismatch".into())}sources.push(p);
    }
    // A non-square SD source with a known display aspect ratio (720 * 8/9 = 640).
    let sar=dir.join("sar.mp4");
    fixture(ff,&sar,"nullsrc=s=720x480:r=30,format=yuv420p10le,geq=lum='64+floor(X*600/W)+floor(Y*200/H)':cb=512:cr=512",&["-vf","setsar=8/9,trim=end_frame=1,loop=loop=59:size=1:start=0,settb=1/30,setpts=N","-frames:v","60","-c:v","libx265","-preset","ultrafast","-x265-params","lossless=1:pools=2:frame-threads=2","-pix_fmt","yuv420p10le","-color_range","tv","-colorspace","bt709","-color_primaries","bt709","-color_trc","bt709"])?;
    let sar=Source{path:sar,kind:MediaKind::Video};if display_geometry(&probe_media(fp,&sar)?)?!=(640,480,0){return Err("SAR fixture metadata mismatch".into())}sources.push(sar.clone());
    let rects=preset_layout(Preset::Grid4,1920,1080,0,0)?;
    let mut slots=rects.iter().enumerate().map(|(i,&r)|slot(i,r,Fit::Cover)).collect::<Vec<_>>();
    for (i,c) in [PixelRect::new(100,200,800,450),PixelRect::new(200,600,800,450),PixelRect::new(500,200,800,450),PixelRect::new(32,44,576,324)].into_iter().enumerate(){slots[i].crop=Some(c)}
    let p=project(sources,slots,Encoder::Hevc);
    let mut cases=vec![("upright-sar-crop",p,false)];
    let combo=dir.join("rotation-sar.mp4");remux_rotation(ff,&sar.path,&combo,"90")?;
    let combo=Source{path:combo,kind:MediaKind::Video};
    if display_geometry(&probe_media(fp,&combo)?)?!=(480,640,270){return Err("combined fixture metadata mismatch".into())}
    let rects_gap=preset_layout(Preset::LeftTwo,1920,1080,16,16)?;
    let slots_gap=rects_gap.iter().enumerate().map(|(i,&r)|slot(i,r,Fit::Cover)).collect();
    let p=project(vec![combo,sar,Source{path:ramp.to_path_buf(),kind:MediaKind::Video}],slots_gap,Encoder::Av1);
    cases.push(("preset-gap-rotation-sar-av1",p,false));
    for (name,p,color) in cases{
        let report=root.join(name);fs::create_dir(&report)?;
        fs::write(report.join("project.json"),serde_json::to_vec_pretty(&p)?)?;
        let target=report.join("output.mp4");
        let r=render(ff,fp,&p,&target,&report).and_then(|fps|{normalize_pixels(ff,fp,&target,&p,&report,color)?;if name.starts_with("preset-gap"){inspect(ff,&target,&[(8,8,284),(960,270,284),(480,540,284)],&report)?;}Ok(fps)});
        let line=match r{Ok(fps)=>format!("{name}: PASS {fps:.2} FPS"),Err(e)=>{pass=false;format!("{name}: FAIL {e}")}};
        println!("{line}");summary.push_str(&format!("{line}\n"));fs::write(root.join("summary.txt"),&summary)?;
    }
    pass &= color_test(ff,fp,root,dir,summary)?;
    Ok(pass)
}
fn color_test(ff:&Path,fp:&Path,root:&Path,dir:&Path,summary:&mut String)->R<bool>{
    let rects=preset_layout(Preset::Grid4,1920,1080,0,0)?;
    let mut sources=Vec::new();
    for (name,matrix,prim,trc,range) in [("ntsc","smpte170m","smpte170m","smpte170m","tv"),("pal","bt470bg","bt470bg","smpte170m","tv"),("untagged","unknown","unknown","unknown","tv"),("full-range","bt709","bt709","bt709","pc")]{
        let path=dir.join(format!("{name}.mp4"));
        let settings=if matrix=="unknown"{"lossless=1:pools=2:frame-threads=2".to_string()}else{format!("lossless=1:pools=2:frame-threads=2:colorprim={prim}:transfer={trc}:colormatrix={matrix}:range={}",if range=="pc"{"full"}else{"limited"})};
        let filter=if matrix=="unknown"{"trim=end_frame=1,loop=loop=59:size=1:start=0,settb=1/30,setpts=N".to_string()}else{format!("setparams=colorspace={matrix}:color_primaries={prim}:color_trc={trc}:range={},trim=end_frame=1,loop=loop=59:size=1:start=0,settb=1/30,setpts=N",if range=="pc"{"full"}else{"limited"})};
        let mut tail=vec!["-vf",&filter,"-frames:v","60","-c:v","libx265","-preset","ultrafast","-x265-params",&settings,"-pix_fmt","yuv420p10le","-color_range",range,"-colorspace",matrix,"-color_primaries",prim,"-color_trc",trc];
        if matrix=="unknown"{tail.extend(["-bsf:v","hevc_metadata=colour_primaries=2:transfer_characteristics=2:matrix_coefficients=2"]);}
        fixture(ff,&path,"nullsrc=s=720x480:r=30,format=yuv420p10le,geq=lum=440:cb=320:cr=720",&tail)?;
        let src=Source{path,kind:MediaKind::Video};let info=probe_media(fp,&src)?;
        if matrix!="unknown"&&(info.colorspace!=matrix||info.primaries!=prim||info.transfer!=trc||info.range!=range){return Err(format!("color fixture {name} tags mismatch: {info:?}").into())}
        fs::write(dir.join(format!("{name}-probe.json")),serde_json::to_vec_pretty(&info)?)?;
        if matrix=="unknown"&&[&info.colorspace,&info.primaries,&info.transfer].iter().any(|v|!matches!(v.as_str(),""|"unknown"|"unspecified"|"N/A")){return Err(format!("untagged fixture unexpectedly tagged: {info:?}").into())}
        sources.push(src);
    }
    let slots=rects.iter().enumerate().map(|(i,&r)|slot(i,r,Fit::Cover)).collect();
    let p=project(sources,slots,Encoder::Hevc);
    let name="sdr-color-range";
    let report=root.join(name);fs::create_dir(&report)?;
    fs::write(report.join("project.json"),serde_json::to_vec_pretty(&p)?)?;
    let target=report.join("output.mp4");
    let r=render(ff,fp,&p,&target,&report).and_then(|fps|{normalize_pixels(ff,fp,&target,&p,&report,true)?;Ok(fps)});
    let (line,pass)=match r{Ok(fps)=>(format!("{name}: PASS {fps:.2} FPS"),true),Err(e)=>(format!("{name}: FAIL {e}"),false)};
    println!("{line}");summary.push_str(&format!("{line}\n"));fs::write(root.join("summary.txt"),&summary)?;
    Ok(pass)
}
fn selftest_color(ff:&Path,fp:&Path,root:&Path)->R<bool>{
    let dir=env::current_dir()?.join(root).join("fixtures");fs::create_dir(&dir)?;
    let mut summary=format!("M1.3 color retry build={}\n",option_env!("DOTSTACK_BUILD_ID").unwrap_or("local"));
    color_test(ff,fp,root,&dir,&mut summary)
}
fn selftest(ff:&Path,fp:&Path,root:&Path)->R<bool>{
    let dir=env::current_dir()?.join(root).join("fixtures");fs::create_dir(&dir)?;
    let ramp=dir.join("中文 ramp.mp4");let png=dir.join("white.png");let gif=dir.join("anim.gif");
    fixture(ff,&ramp,"nullsrc=s=1920x1080:r=30,format=yuv420p10le,geq=lum='64+floor(X*600/W)+floor(Y*200/H)':cb=512:cr=512",&["-vf","trim=end_frame=1,loop=loop=89:size=1:start=0,settb=1/30,setpts=N","-frames:v","90","-c:v","libx265","-preset","ultrafast","-x265-params","lossless=1:pools=2:frame-threads=2","-pix_fmt","yuv420p10le","-color_range","tv","-colorspace","bt709","-color_primaries","bt709","-color_trc","bt709"])?;
    fixture(ff,&png,"color=c=white:s=960x540:r=1:d=1",&["-frames:v","1","-update","1","-c:v","png","-pix_fmt","rgb24"])?;
    fixture(ff,&gif,"color=c=lime:s=960x540:r=2:d=1",&["-vf","drawbox=x=0:y=0:w=iw:h=ih:color=red:t=fill:enable='gte(t,0.5)'","-loop","0","-c:v","gif"])?;
    let video=Source{path:ramp.clone(),kind:MediaKind::Video};
    let still=Source{path:png,kind:MediaKind::Still};let gif=Source{path:gif,kind:MediaKind::Gif};
    let p1=project(vec![video.clone()],vec![slot(0,PixelRect::new(0,0,960,1080),Fit::Cover),slot(0,PixelRect::new(960,0,960,1080),Fit::Cover)],Encoder::Hevc);
    let p2=project(vec![video.clone()],vec![slot(0,PixelRect::new(0,0,960,540),Fit::Cover),slot(0,PixelRect::new(0,540,960,540),Fit::Cover),slot(0,PixelRect::new(960,0,960,1080),Fit::Cover)],Encoder::Av1);
    let mut p3=project(vec![video,still,gif],vec![slot(0,PixelRect::new(32,32,640,480),Fit::Cover),slot(1,PixelRect::new(704,32,1184,640),Fit::Contain),slot(2,PixelRect::new(32,544,640,504),Fit::Cover),slot(0,PixelRect::new(704,704,1184,344),Fit::Contain)],Encoder::Av1);
    p3.slots[3].in_ms=500;p3.slots[3].out_ms=Some(2700);
    let mut pass=true;let mut summary=format!("M1.3 build={}\n",option_env!("DOTSTACK_BUILD_ID").unwrap_or("local"));
    let cases=[("center-half",p1,vec![(240,540,389),(720,540,539),(1200,540,389),(1680,540,539)]),("left-two-right-one",p2,vec![(480,270,464),(480,810,464),(1440,540,464)]),("mixed-contain",p3,vec![(8,8,284),(1296,352,940),(350,796,690),(1296,876,464)])];
    for (name,p,points) in cases{
        let report=root.join(name);fs::create_dir(&report)?;
        fs::write(report.join("project.json"),serde_json::to_vec_pretty(&p)?)?;
        let target=report.join("output.mp4");
        let r=render(ff,fp,&p,&target,&report).and_then(|fps|{inspect(ff,&target,&points,&report)?;Ok(fps)});
        let line=match r{Ok(fps)=>format!("{name}: PASS {fps:.2} FPS"),Err(e)=>{pass=false;format!("{name}: FAIL {e}")}};
        println!("{line}");summary.push_str(&format!("{line}\n"));fs::write(root.join("summary.txt"),&summary)?;
    }
    // Two independent selections: delayed first clip and advanced second clip.
    let a=dir.join("offset-a.mp4");let b=dir.join("offset-b.mp4");
    av_fixture(ff,&a,"0x404040","0xc0c0c0",440)?;av_fixture(ff,&b,"0x909090","0x202020",880)?;
    let mut p=project(vec![Source{path:a,kind:MediaKind::Video},Source{path:b,kind:MediaKind::Video}],vec![slot(0,PixelRect::new(0,0,960,1080),Fit::Cover),slot(1,PixelRect::new(960,0,960,1080),Fit::Cover)],Encoder::Hevc);
    p.export.duration_ms=Some(3000);p.export.background=[0;3];p.export.audio_slot=Some(0);
    p.slots[0].offset_ms=500;p.slots[0].end_policy=EndPolicy::Freeze;p.slots[1].offset_ms=-500;
    for (name,enc) in [("timeline-p010-audio",Encoder::Hevc),("timeline-nv12-audio",Encoder::H264)]{
        p.export.encoder=enc;let report=root.join(name);fs::create_dir(&report)?;
        fs::write(report.join("project.json"),serde_json::to_vec_pretty(&p)?)?;
        let target=report.join("output.mp4");
        let r=render(ff,fp,&p,&target,&report).and_then(|fps|{timeline_pixels(ff,&target,&report)?;Ok(fps)});
        let line=match r{Ok(fps)=>format!("{name}: PASS {fps:.2} FPS"),Err(e)=>{pass=false;format!("{name}: FAIL {e}")}};
        println!("{line}");summary.push_str(&format!("{line}\n"));fs::write(root.join("summary.txt"),&summary)?;
    }
    pass &= normalization_tests(ff,fp,root,&dir,&ramp,&mut summary)?;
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
fn usage(){println!("dotstack-m1 selftest | selftest-color | plan PROJECT.json | render PROJECT.json OUTPUT.mp4\n  --ffmpeg PATH --ffprobe PATH\nM1.3 SDR, no UI. Plan performs probe only; render protects inputs/existing outputs.")}
fn run()->R<bool>{
    let mut it=env::args().skip(1);let mode=it.next().unwrap_or("--help".into());
    if mode=="--help"{usage();return Ok(true)}
    let p=match mode.as_str(){"selftest"|"selftest-color"=>None,"plan"|"render"=>Some(PathBuf::from(it.next().ok_or("missing project")?)),_=>return Err("unknown mode".into())};
    let out=if mode=="render"{Some(PathBuf::from(it.next().ok_or("missing output")?))}else{None};
    let mut ff=PathBuf::from("ffmpeg");let mut fp=PathBuf::from("ffprobe");
    while let Some(k)=it.next(){match k.as_str(){"--ffmpeg"=>ff=it.next().ok_or("missing ffmpeg path")?.into(),"--ffprobe"=>fp=it.next().ok_or("missing ffprobe path")?.into(),_=>return Err(format!("unknown option {k}").into())}}
    if mode=="plan"{let p=load(&p.unwrap())?;let plan=prepare(&p,&fp,Path::new("output.unverified.mp4"))?;println!("{}",serde_json::to_string_pretty(&plan)?);return Ok(true)}
    let root=PathBuf::from(format!("m13-results-{}-{}",option_env!("DOTSTACK_BUILD_ID").unwrap_or("local"),stamp()?));fs::create_dir(&root)?;
    let result=if let (Some(project),Some(out))=(p,out){load(&project).and_then(|p|render(&ff,&fp,&p,&out,&root)).map(|fps|{println!("PASS {fps:.2} FPS");true})}else if mode=="selftest-color"{selftest_color(&ff,&fp,&root)}else{selftest(&ff,&fp,&root)};
    if let Err(e)=&result{fs::write(root.join("error.txt"),format!("{e}\n"))?}
    println!("REPORT ZIP: {}",zip(&root)?.display());result
}
fn main(){match run(){Ok(true)=>{},Ok(false)=>std::process::exit(1),Err(e)=>{eprintln!("{e}");std::process::exit(2)}}}
