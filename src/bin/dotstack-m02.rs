//! M0.2 feasibility harness. GPU export only; CPU fixture and verification work is separate.
use std::{env, fs, path::{Path,PathBuf}, process::{Command,Output,Stdio}, time::{Instant,SystemTime,UNIX_EPOCH}};
type R<T> = Result<T,Box<dyn std::error::Error>>;
const W:u32=1920;
const H:u32=1080;
const FR:u32=150;
const SAMPLES:[u32;8]=[0,7,22,37,67,97,127,149];
const RED:[u8;3]=[255,0,0];
const GREEN:[u8;3]=[0,255,0];
const BLUE:[u8;3]=[0,0,255];
const YELLOW:[u8;3]=[255,255,0];
const WHITE:[u8;3]=[255;3];
const BLACK:[u8;3]=[0;3];

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Kind { VideoA, VideoB, Image, Gif }
const MIX:[[Kind;4];4]=[
    [Kind::VideoA,Kind::Image,Kind::Gif,Kind::VideoB],
    [Kind::Image,Kind::VideoB,Kind::VideoA,Kind::Gif],
    [Kind::Gif,Kind::VideoA,Kind::VideoB,Kind::Image],
    [Kind::VideoA,Kind::Gif,Kind::Image,Kind::VideoB],
];
fn xy(i:usize)->(u32,u32){(32+(i as u32%2)*960,16+(i as u32/2)*540)}
fn path(p:&Path)->R<String>{Ok(p.to_str().ok_or("non-Unicode path")?.to_owned())}
fn a(v:&[&str])->Vec<String>{v.iter().map(|s|s.to_string()).collect()}
fn add(v:&mut Vec<String>,s:&[&str]){v.extend(a(s))}
fn file(k:Kind)->&'static str {match k {Kind::VideoA=>"a.mp4",Kind::VideoB=>"b.mp4",Kind::Image=>"still.png",Kind::Gif=>"anim.gif"}}
fn logged(exe:&str,v:&[String],log:&Path)->R<Output>{
    fs::write(log.with_extension("args.txt"),format!("{exe:?}\n{}",v.iter().map(|s|format!("{s:?}\n")).collect::<String>()))?;
    let o=Command::new(exe).args(v).output()?;
    fs::write(log,[&o.stdout[..],&o.stderr[..]].concat())?;
    Ok(o)
}
fn checked(o:Output,what:&str)->R<()> {if o.status.success(){Ok(())}else{Err(format!("{what}: {}",o.status).into())}}
fn fixture(ff:&str,dir:&Path,k:Kind)->R<()>{
    let (rate,duration,first,second,change)=match k {
        Kind::VideoA=>(24,6,"red","lime",2.0),
        Kind::VideoB=>(25,6,"blue","yellow",2.0),
        Kind::Image=>(1,1,"white","white",99.0),
        Kind::Gif=>(2,1,"lime","red",0.5),
    };
    let src=format!("testsrc2=s=640x360:r={rate}:d={duration}");
    let vf=format!("drawbox=x=80:y=44:w=480:h=270:color={first}:t=fill,drawbox=x=80:y=44:w=480:h=270:color={second}:t=fill:enable='gte(t,{change})'");
    let mut v=a(&["-hide_banner","-nostdin","-n","-f","lavfi","-i",&src,"-vf",&vf,"-an"]);
    match k {
        Kind::VideoA|Kind::VideoB=>add(&mut v,&["-c:v","libx264","-preset","ultrafast","-crf","12","-pix_fmt","yuv420p","-color_range","tv","-colorspace","bt709","-color_primaries","bt709","-color_trc","bt709"]),
        Kind::Image=>add(&mut v,&["-frames:v","1","-update","1","-c:v","png","-pix_fmt","rgb24"]),
        Kind::Gif=>add(&mut v,&["-loop","0","-c:v","gif"]),
    }
    add(&mut v,&[&path(&dir.join(file(k)))?]);
    checked(logged(ff,&v,&dir.join(format!("fixture-{}.log",file(k))))?,"fixture")
}
fn mixed_graph(kinds:&[Kind;4])->String{
    let mut g=Vec::new();
    for (i,k) in kinds.iter().enumerate(){
        let pre=match k{
            Kind::VideoA=>"trim=start=1,setpts=PTS-STARTPTS,fps=30",
            Kind::VideoB=>"trim=start=0.5,setpts=PTS-STARTPTS,fps=30,setpts=PTS+0.5/TB",
            Kind::Image=>"format=nv12,hwupload,crop=480:270:80:44,loop=loop=-1:size=1:start=0,settb=1/30,setpts=N",
            Kind::Gif=>"format=nv12,hwupload,crop=480:270:80:44,setpts=PTS-STARTPTS,fps=30",
        };
        g.push(format!("[{i}:v]{pre},scale_cuda=w=896:h=504:format=nv12:interp_algo=bilinear:passthrough=0,setsar=1[s{i}]"));
    }
    let (x,y)=xy(0);
    g.push(format!("[s0]pad_cuda=w={W}:h={H}:x={x}:y={y}:color=black[b0]"));
    for i in 1..4 {
        let (x,y)=xy(i);
        g.push(format!("[b{}][s{i}]overlay_cuda=x={x}:y={y}:eof_action=pass:shortest=0:repeatlast=0[b{i}]",i-1));
    }
    g.push("[b3]null[v]".into());
    g.join(";")
}
fn mixed_args(kinds:&[Kind;4],src:&Path,out:&Path,enc:&str)->R<Vec<String>>{
    let mut v=a(&["-hide_banner","-nostdin","-n","-loglevel","verbose","-benchmark","-init_hw_device","cuda=cu:0","-filter_hw_device","cu"]);
    for k in kinds{
        match k{
            Kind::VideoA|Kind::VideoB=>add(&mut v,&["-hwaccel","cuda","-hwaccel_device","cu","-hwaccel_output_format","cuda","-c:v","h264_cuvid","-crop","44x46x80x80"]),
            Kind::Image=>add(&mut v,&["-framerate","30"]),
            Kind::Gif=>add(&mut v,&["-stream_loop","-1","-ignore_loop","1"]),
        }
        add(&mut v,&["-i",&path(&src.join(file(*k)))?]);
    }
    add(&mut v,&["-filter_complex",&mixed_graph(kinds),"-map","[v]","-an","-c:v",enc,"-pix_fmt","cuda","-preset","p4","-rc","constqp","-qp","18","-frames:v","150","-fps_mode","passthrough","-color_range","tv","-colorspace","bt709","-color_primaries","bt709","-color_trc","bt709",&path(out)?]);
    Ok(v)
}
fn expected(k:Kind,n:u32)->[u8;3]{
    match k{
        Kind::VideoA=>if n<30{RED}else{GREEN},
        Kind::VideoB=>if n<15{BLACK}else if n<60{BLUE}else{YELLOW},
        Kind::Image=>WHITE,
        Kind::Gif=>if n%30<15{GREEN}else{RED},
    }
}
fn pixel(f:&[u8],x:u32,y:u32,e:[u8;3])->R<()>{
    let off=((y*W+x)*3) as usize;
    let p=&f[off..off+3];
    if !p.iter().zip(e).all(|(&v,t)|v.abs_diff(t)<=65){return Err(format!("pixel {x},{y}: {p:?} expected {e:?}").into())}
    Ok(())
}
fn verify_probe(probe:&str,out:&Path,log:&Path,enc:&str,n:u32,depth10:bool)->R<()>{
    let o=logged(probe,&a(&["-v","error","-select_streams","v:0","-count_frames","-show_entries","stream=codec_name,width,height,pix_fmt,nb_read_frames,avg_frame_rate","-of","default=nw=1",&path(out)?]),log)?;
    if !o.status.success(){return Err("ffprobe failure".into())}
    let s=String::from_utf8_lossy(&o.stdout);
    for t in [format!("codec_name={}",enc.trim_end_matches("_nvenc")),format!("width={W}"),format!("height={H}"),format!("nb_read_frames={n}"),"avg_frame_rate=30/1".to_owned()]{
        if !s.lines().any(|l|l.trim()==t){return Err(format!("probe missing {t}").into())}
    }
    if depth10 && !s.lines().any(|l|l.trim()=="pix_fmt=yuv420p10le"||l.trim()=="pix_fmt=p010le"){return Err("not 10-bit 4:2:0".into())}
    Ok(())
}
fn verify_mix(ff:&str,out:&Path,dir:&Path,kinds:&[Kind;4],enc:&str)->R<()>{
    let select=SAMPLES.iter().map(|n|format!("eq(n\\,{n})")).collect::<Vec<_>>().join("+");
    let o=Command::new(ff).args(a(&["-v","error","-nostdin","-i",&path(out)?,"-vf",&format!("select={select}"),"-fps_mode","passthrough","-pix_fmt","rgb24","-f","rawvideo","pipe:1"])).output()?;
    fs::write(dir.join(format!("{enc}.pixels.log")),&o.stderr)?;
    let size=(W*H*3) as usize;
    if !o.status.success()||o.stdout.len()!=size*SAMPLES.len(){return Err("sample decode failed".into())}
    for (frame,n) in o.stdout.chunks_exact(size).zip(SAMPLES){
        for (i,k) in kinds.iter().enumerate(){
            let (x,y)=xy(i);
            for (dx,dy) in [(12,12),(448,252),(884,492)]{
                pixel(frame,x+dx,y+dy,expected(*k,n)).map_err(|e|format!("frame {n}, slot {i}, {k:?}: {e}"))?;
            }
        }
        for (x,y) in [(8,8),(960,270),(480,530),(1910,1070)]{pixel(frame,x,y,BLACK)?;}
    }
    Ok(())
}
fn ten_fixture(ff:&str,src:&Path)->R<()>{
    // Generate actual 10-bit luma ramp, then repeat the single frame for 60 frames.
    let lavfi="nullsrc=s=960x540:r=30,format=yuv420p10le,geq=lum='64+floor(X*876/W)':cb=512:cr=512";
    let v=a(&["-hide_banner","-nostdin","-n","-f","lavfi","-i",lavfi,"-vf","trim=end_frame=1,loop=loop=59:size=1:start=0,settb=1/30,setpts=N","-frames:v","60","-an","-c:v","libx265","-preset","ultrafast","-x265-params","lossless=1:pools=2:frame-threads=2","-pix_fmt","yuv420p10le","-color_range","tv","-colorspace","bt709","-color_primaries","bt709","-color_trc","bt709",&path(&src.join("ramp10.mp4"))?]);
    checked(logged(ff,&v,&src.join("fixture-ramp10.log"))?,"10bit fixture")
}
fn ten_graph()->String{
    let mut parts=Vec::new();
    for i in 0..4 {parts.push(format!("[{i}:v]setpts=PTS-STARTPTS,hwupload=derive_device=vulkan[s{i}]"));}
    parts.push("[s0][s1][s2][s3]libplacebo=inputs=4:inherit_device=1:w=1920:h=1080:crop_x=0:crop_y=0:crop_w=iw:crop_h=ih:pos_x='32+mod(idx,2)*960':pos_y='16+floor(idx/2)*540':pos_w=896:pos_h=504:format=p010le:fillcolor=black:colorspace=bt709:color_primaries=bt709:color_trc=bt709:range=tv,hwupload=derive_device=cuda[v]".into());
    parts.join(";")
}
fn ten_args(src:&Path,out:&Path,enc:&str)->R<Vec<String>>{
    let mut v=a(&["-hide_banner","-nostdin","-n","-loglevel","verbose","-benchmark","-init_hw_device","vulkan=vk:0,disable_multiplane=1,disable_host_image_copy=1","-init_hw_device","cuda=cu@vk","-filter_hw_device","cu"]);
    for _ in 0..4{add(&mut v,&["-hwaccel","cuda","-hwaccel_device","cu","-hwaccel_output_format","cuda","-c:v","hevc_cuvid","-i",&path(&src.join("ramp10.mp4"))?]);}
    add(&mut v,&["-filter_complex",&ten_graph(),"-map","[v]","-an","-c:v",enc,"-pix_fmt","cuda","-preset","p4","-rc","constqp","-qp","1"]);
    if enc=="hevc_nvenc"{add(&mut v,&["-profile:v","main10"]);}
    add(&mut v,&["-frames:v","60","-fps_mode","passthrough","-color_range","tv","-colorspace","bt709","-color_primaries","bt709","-color_trc","bt709",&path(out)?]);
    Ok(v)
}
fn verify_ten(ff:&str,out:&Path,dir:&Path,enc:&str)->R<()>{
    let o=Command::new(ff).args(a(&["-v","error","-nostdin","-i",&path(out)?,"-frames:v","1","-pix_fmt","yuv420p10le","-f","rawvideo","pipe:1"])).output()?;
    fs::write(dir.join(format!("{enc}.pixels.log")),&o.stderr)?;
    if !o.status.success()||o.stdout.len()!=(W*H*3) as usize{return Err("10bit sample decode failed".into())}
    let yval=|x:u32,y:u32|{let i=((y*W+x)*2) as usize;u16::from_le_bytes([o.stdout[i],o.stdout[i+1]])};
    let mut report=String::new();
    for i in 0..4{
        let (x,y)=xy(i);
        let values=(x+12..x+884).map(|xx|yval(xx,y+252)).collect::<std::collections::BTreeSet<_>>();
        let low=yval(x+24,y+252);let high=yval(x+872,y+252);
        report.push_str(&format!("slot {i}: distinct={} low={low} high={high}\n",values.len()));
        if values.len()<=256||low>160||high<820{fs::write(dir.join(format!("{enc}.ramp.txt")),&report)?;return Err("10-bit ramp precision/geometry check failed".into())}
    }
    for (x,y) in [(8,8),(960,270),(480,530),(1910,1070)]{if !(40..=100).contains(&yval(x,y)){return Err("10-bit background not limited-range black".into())}}
    fs::write(dir.join(format!("{enc}.ramp.txt")),report)?;
    Ok(())
}
fn sample(dir:&Path,enc:&str)->Option<std::process::Child>{
    Command::new("nvidia-smi").args(["--query-gpu=timestamp,index,name,utilization.gpu,utilization.encoder,utilization.decoder,memory.used","--format=csv","-lms","200"])
        .stdout(Stdio::from(fs::File::create(dir.join(format!("{enc}.gpu.csv"))).ok()?))
        .stderr(Stdio::from(fs::File::create(dir.join(format!("{enc}.gpu.err"))).ok()?)).spawn().ok()
}
fn timed(ff:&str,v:&[String],dir:&Path,enc:&str)->(R<()>,f64){
    let mut child=sample(dir,enc);let t=Instant::now();
    let r=logged(ff,v,&dir.join(format!("{enc}.encode.log"))).and_then(|o|checked(o,"NVENC"));
    let secs=t.elapsed().as_secs_f64();
    if let Some(c)=child.as_mut(){let _=c.kill();let _=c.wait();}
    (r,secs)
}
fn record(dir:&Path,enc:&str,result:R<()>,secs:f64,frames:u32,report:&mut String,csv:&mut String)->R<bool>{
    let name=dir.file_name().unwrap_or_default().to_string_lossy();
    let pass=result.is_ok();
    if pass{
        fs::rename(dir.join(format!("{enc}.unverified.mp4")),dir.join(format!("{enc}.mp4")))?;
        report.push_str(&format!("{name} {enc} PASS\n"));
        csv.push_str(&format!("{name},{enc},PASS,{secs:.3},{:.2}\n",frames as f64/secs));
    }else{
        report.push_str(&format!("{name} {enc} FAIL: {}\n",result.unwrap_err()));
        csv.push_str(&format!("{name},{enc},FAIL,{secs:.3},\n"));
    }
    println!("{}",report.lines().last().unwrap_or(""));
    Ok(pass)
}
fn suite(ff:&str,probe:&str,out:&Path,ten_only:bool)->R<bool>{
    let mut report=format!("M0.2 interop V4; build={}\n",option_env!("DOTSTACK_BUILD_ID").unwrap_or("local"));
    let mut csv=String::from("case,encoder,status,wall_seconds,fps\n");
    for (name,v) in [("version",vec!["-version"]),("filters",vec!["-hide_banner","-filters"]),("libplacebo",vec!["-hide_banner","-h","filter=libplacebo"]),("vulkan",vec!["-hide_banner","-hwaccels"]),("scale_cuda",vec!["-hide_banner","-h","filter=scale_cuda"])]{
        logged(ff,&a(&v),&out.join(format!("{name}.log")))?;
    }
    let _=logged("nvidia-smi",&a(&["--query-gpu=index,name,driver_version,memory.total","--format=csv"]),&out.join("gpu-info.log"));
    let src=out.join("fixtures");fs::create_dir(&src)?;
    let mut ok=true;
    if ten_only{
        report.push_str("Mixed NV12 cases: SKIPPED (already passed; P010-only retest)\n");
    }else{
    let mixed_fixtures=[Kind::VideoA,Kind::VideoB,Kind::Image,Kind::Gif].into_iter().try_for_each(|k|fixture(ff,&src,k));
    match mixed_fixtures {
        Err(e)=>{report.push_str(&format!("MIXED FIXTURE_ERROR {e}\n"));ok=false;},
        Ok(())=>{
            for (i,kinds) in MIX.iter().enumerate(){
                let dir=out.join(format!("mixed{}",i+1));fs::create_dir(&dir)?;
                let encs: &[&str]=if i==0{&["h264_nvenc","hevc_nvenc","av1_nvenc"]}else{&["av1_nvenc"]};
                for enc in encs{
                    let temp=dir.join(format!("{enc}.unverified.mp4"));
                    let v=mixed_args(kinds,&src,&temp,enc)?;
                    let (r,sec)=timed(ff,&v,&dir,enc);
                    let r=r.and_then(|_|verify_probe(probe,&temp,&dir.join(format!("{enc}.probe.log")),enc,FR,false)).and_then(|_|verify_mix(ff,&temp,&dir,kinds,enc));
                    ok &=record(&dir,enc,r,sec,FR,&mut report,&mut csv)?;
                    fs::write(out.join("summary.txt"),&report)?;fs::write(out.join("results.csv"),&csv)?;
                }
            }
        }
    }
    }
    // FGS G04c capability probe: isolate Vulkan -> CUDA from the four-input libplacebo graph.
    let interop=a(&["-hide_banner","-nostdin","-loglevel","verbose","-init_hw_device",
        "vulkan=vk:0,disable_multiplane=1,disable_host_image_copy=1","-filter_hw_device","vk",
        "-f","lavfi","-i","testsrc2=size=1280x720:rate=30",
        "-vf","format=p010le,hwupload,scale_vulkan=w=640:h=360,hwupload=derive_device=cuda",
        "-c:v","hevc_nvenc","-gpu","0","-profile:v","main10","-frames:v","3","-f","null","-"]);
    let baseline=match logged(ff,&interop,&out.join("fgs-interop-probe.log")).and_then(|o|checked(o,"FGS interop probe")){
        Ok(())=>{report.push_str("FGS-style P010 Vulkan -> CUDA probe: PASS\n");true},
        Err(e)=>{report.push_str(&format!("FGS-style P010 Vulkan -> CUDA probe: FAIL ({e})\n"));false},
    };
    // Small independent probes; no production CPU fallback. Host readback is diagnostic only.
    for (name,filter,profile) in [
        ("nv12-upload","format=nv12,hwupload,scale_vulkan=w=640:h=360,hwupload=derive_device=cuda","main"),
        ("p010-map","format=p010le,hwupload,scale_vulkan=w=640:h=360,hwmap=derive_device=cuda:mode=read+direct","main10"),
        ("p010-readback-control","format=p010le,hwupload,scale_vulkan=w=640:h=360,hwdownload,format=p010le","main10"),
    ]{
        let mut v=interop.clone();
        let vf=v.iter().position(|x|x=="-vf").unwrap();v[vf+1]=filter.into();
        let pf=v.iter().position(|x|x=="-profile:v").unwrap();v[pf+1]=profile.into();
        match logged(ff,&v,&out.join(format!("{name}.log"))).and_then(|o|checked(o,name)){
            Ok(())=>report.push_str(&format!("{name}: PASS\n")),
            Err(e)=>report.push_str(&format!("{name}: FAIL ({e})\n")),
        }
        println!("{}",report.lines().last().unwrap_or(""));
    }
    fs::write(out.join("summary.txt"),&report)?;
    if ten_only && !baseline {
        report.push_str("Four-input P010 encodes: SKIPPED (baseline interop failed; diagnostics only)\n");
        fs::write(out.join("summary.txt"),&report)?;fs::write(out.join("results.csv"),&csv)?;
        return Ok(false);
    }
    match ten_fixture(ff,&src){
        Err(e)=>{report.push_str(&format!("P010 FIXTURE_ERROR {e}\n"));ok=false;},
        Ok(())=>{
            let dir=out.join("p010_vulkan");fs::create_dir(&dir)?;
            for enc in ["hevc_nvenc","av1_nvenc"]{
                let temp=dir.join(format!("{enc}.unverified.mp4"));
                let v=ten_args(&src,&temp,enc)?;
                let (r,sec)=timed(ff,&v,&dir,enc);
                let r=r.and_then(|_|verify_probe(probe,&temp,&dir.join(format!("{enc}.probe.log")),enc,60,true)).and_then(|_|verify_ten(ff,&temp,&dir,enc));
                ok &=record(&dir,enc,r,sec,60,&mut report,&mut csv)?;
                fs::write(out.join("summary.txt"),&report)?;fs::write(out.join("results.csv"),&csv)?;
            }
        }
    }
    fs::write(out.join("summary.txt"),&report)?;fs::write(out.join("results.csv"),&csv)?;
    Ok(ok)
}
fn copy_report(src:&Path,dst:&Path)->R<()>{
    fs::create_dir(dst)?;
    for e in fs::read_dir(src)?{
        let e=e?;let name=e.file_name();
        let ty=e.file_type()?;
        if ty.is_dir(){copy_report(&e.path(),&dst.join(name))?;}
        else if ty.is_file(){
            let name_str=name.to_string_lossy();
            // Successful products and generated media can be recreated. Keep unverified products.
            if name_str.ends_with(".unverified.mp4")||[".log",".txt",".csv",".err"].iter().any(|s|name_str.ends_with(s)){
                fs::copy(e.path(),dst.join(name))?;
            }
        }
    }
    Ok(())
}
fn zip_report(out:&Path)->R<PathBuf>{
    let out=if out.is_absolute(){out.to_path_buf()}else{env::current_dir()?.join(out)};
    let name=out.file_name().ok_or("invalid result path")?.to_string_lossy();
    let stage=out.with_file_name(format!("{name}-zip-staging"));
    let zip=out.with_file_name(format!("{name}.zip"));
    if stage.exists()||zip.exists(){return Err("ZIP/staging already exists; refusing overwrite".into())}
    copy_report(&out,&stage)?;
    let result=if cfg!(windows){
        Command::new("powershell.exe").args(["-NoProfile","-NonInteractive","-Command","$ErrorActionPreference='Stop'; Compress-Archive -LiteralPath $env:DOTSTACK_REPORT_STAGE -DestinationPath $env:DOTSTACK_REPORT_ZIP"]).env("DOTSTACK_REPORT_STAGE",&stage).env("DOTSTACK_REPORT_ZIP",&zip).status()?
    }else{
        Command::new("zip").arg("-qr").arg(&zip).arg(".").current_dir(&stage).status()?
    };
    if !result.success()||!zip.is_file(){return Err("ZIP creation failed; raw report and staging retained".into())}
    fs::remove_dir_all(stage)?;
    Ok(zip)
}
fn run()->R<bool>{
    let stamp=SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let mut ff="ffmpeg".to_owned();let mut probe="ffprobe".to_owned();let mut out=PathBuf::from(format!("m02-interop-v4-{}-{stamp}",option_env!("DOTSTACK_BUILD_ID").unwrap_or("local")));
    let mut ten_only=false;
    let mut v=env::args().skip(1);
    while let Some(k)=v.next(){
        match k.as_str(){
            "--ffmpeg"=>ff=v.next().ok_or("missing ffmpeg path")?,
            "--ffprobe"=>probe=v.next().ok_or("missing ffprobe path")?,
            "--out"=>out=PathBuf::from(v.next().ok_or("missing result path")?),
            "--ten-only"=>ten_only=true,
            "--help"=>{println!("dotstack-m02 --ffmpeg PATH --ffprobe PATH [--out NEW_DIR] [--ten-only] (creates report ZIP automatically)");return Ok(true)},
            _=>return Err(format!("unknown option: {k}").into())
        }
    }
    fs::create_dir(&out)?;
    let result=suite(&ff,&probe,&out,ten_only);
    if let Err(e)=&result{fs::write(out.join("harness-error.txt"),format!("{e}\n"))?;}
    let zip=zip_report(&out)?;
    println!("REPORT ZIP: {}",zip.display());
    result
}
fn main(){match run(){Ok(true)=>{},Ok(false)=>std::process::exit(1),Err(e)=>{eprintln!("M0.2: {e}");std::process::exit(2)}}}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn cases_and_boundaries(){
        for k in [Kind::Image,Kind::Gif]{for i in 0..4{assert!(MIX.iter().any(|m|m[i]==k));}}
        for m in MIX{let g=mixed_graph(&m);assert_eq!(g.matches("hwupload").count(),2);assert!(!g.contains("hwdownload"));assert_ne!(m[0],Kind::VideoB);}
        assert_eq!(expected(Kind::Gif,22),RED);assert_eq!(expected(Kind::Gif,37),GREEN);
        assert_eq!(expected(Kind::VideoB,7),BLACK);assert_eq!(expected(Kind::VideoB,22),BLUE);assert_eq!(expected(Kind::VideoB,67),YELLOW);
        assert!(ten_graph().contains("format=p010le"));assert!(!ten_graph().contains("format=nv12"));
    }
    #[test]fn p010_interop_device(){
        for enc in ["hevc_nvenc","av1_nvenc"]{
            let v=ten_args(Path::new("fixtures"),Path::new("output.mp4"),enc).unwrap();
            assert!(v.iter().any(|x|x=="vulkan=vk:0,disable_multiplane=1,disable_host_image_copy=1"));
            assert!(!v.iter().any(|x|x.contains("hwdownload")||x.contains("format=nv12")));
        }
    }
    #[test]fn report_zip(){
        let root=env::temp_dir().join(format!("dotstack-zip-test-{}",std::process::id()));
        fs::create_dir(&root).unwrap();
        let out=root.join("results");fs::create_dir(&out).unwrap();fs::create_dir(out.join("fixtures")).unwrap();
        fs::write(out.join("summary.txt"),"test").unwrap();fs::write(out.join("fixtures/source.mp4"),"skip").unwrap();
        fs::write(out.join("av1_nvenc.unverified.mp4"),"keep").unwrap();
        let zip=zip_report(&out).unwrap();
        assert!(zip.is_file());assert!(out.join("fixtures/source.mp4").exists());
        // Inspect names using the platform ZIP reader.
        if cfg!(windows){
            let o=Command::new("powershell.exe").args(["-NoProfile","-NonInteractive","-Command","Add-Type -AssemblyName System.IO.Compression.FileSystem; $z=[IO.Compression.ZipFile]::OpenRead($env:DOTSTACK_TEST_ZIP); $z.Entries.FullName; $z.Dispose()"]).env("DOTSTACK_TEST_ZIP",&zip).output().unwrap();
            assert!(o.status.success());let s=String::from_utf8_lossy(&o.stdout);assert!(s.contains("summary.txt"));assert!(s.contains("unverified.mp4"));assert!(!s.contains("source.mp4"));
        }
        fs::remove_dir_all(root).unwrap();
    }
}
