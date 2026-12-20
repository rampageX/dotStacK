//! M0.3 independent acceptance harness; never used for production export.
use std::{env,fs,path::{Path,PathBuf},process::{Command,Output,Stdio},time::{Instant,SystemTime,UNIX_EPOCH}};
type R<T> = Result<T,Box<dyn std::error::Error>>;
const SHORT:u32=60;
const LONG:u32=900;
const RECT:[(u32,u32,u32,u32);4]=[(32,32,640,480),(32,544,640,504),(704,32,1184,640),(704,704,1184,344)];
const CROP:[(f64,f64,f64,f64);4]=[(0.125,0.1,0.75,0.8),(0.25,0.2,0.5,0.6),(0.1,0.15,0.8,0.7),(0.2,0.1,0.6,0.8)];
#[derive(Clone,Copy,Debug,PartialEq,Eq)] enum Kind{Video,Still,Gif}
#[derive(Clone)] struct Source { path:PathBuf, kind:Kind }
fn a(v:&[&str])->Vec<String>{v.iter().map(|s|s.to_string()).collect()}
fn add(v:&mut Vec<String>,s:&[&str]){v.extend(a(s))}
fn path(p:&Path)->R<String>{Ok(p.to_str().ok_or("non-Unicode path")?.to_owned())}
fn logged(exe:&str,v:&[String],log:&Path)->R<Output>{
    fs::write(log.with_extension("args.txt"),format!("{exe:?}\n{}",v.iter().map(|s|format!("{s:?}\n")).collect::<String>()))?;
    let o=Command::new(exe).args(v).output()?;
    fs::write(log,[&o.stdout[..],&o.stderr[..]].concat())?;Ok(o)
}
fn checked(o:Output,what:&str)->R<()>{if o.status.success(){Ok(())}else{Err(format!("{what}: {}",o.status).into())}}
fn sample(dir:&Path)->Option<std::process::Child>{
    Command::new("nvidia-smi").args(["--query-gpu=timestamp,index,name,utilization.gpu,utilization.encoder,utilization.decoder,memory.used","--format=csv","-lms","200"])
        .stdout(Stdio::from(fs::File::create(dir.join("gpu.csv")).ok()?))
        .stderr(Stdio::from(fs::File::create(dir.join("gpu.err")).ok()?)).spawn().ok()
}
fn fixture(ff:&str,dir:&Path,name:&str,src:&str,tail:&[&str])->R<PathBuf>{
    let p=dir.join(name);let mut v=a(&["-hide_banner","-nostdin","-n","-f","lavfi","-i",src,"-an"]);
    add(&mut v,tail);v.push(path(&p)?);
    checked(logged(ff,&v,&dir.join(format!("{name}.log")))?,"fixture")?;Ok(p)
}
fn rects(scale:u32)->[(u32,u32,u32,u32);4]{RECT.map(|(x,y,w,h)|(x*scale,y*scale,w*scale,h*scale))}
fn expr(v:[f64;4])->String{v.iter().enumerate().map(|(i,n)|format!("{n}*eq(idx,{i})")).collect::<Vec<_>>().join("+")}
fn graph(src:&[Source;4],scale:u32)->String{
    let mut g=Vec::new();
    for (i,s) in src.iter().enumerate(){
        let pre=match s.kind{
            Kind::Video=>"setpts=PTS-STARTPTS,fps=30,hwupload=derive_device=vulkan",
            Kind::Still=>"format=p010le,hwupload,loop=loop=-1:size=1:start=0,settb=1/30,setpts=N,hwupload=derive_device=vulkan",
            Kind::Gif=>"format=p010le,hwupload,setpts=PTS-STARTPTS,fps=30,hwupload=derive_device=vulkan",
        };g.push(format!("[{i}:v]{pre}[s{i}]"));
    }
    let r=rects(scale);
    let cx=expr(CROP.map(|t|t.0));let cy=expr(CROP.map(|t|t.1));
    let cw=expr(CROP.map(|t|t.2));let ch=expr(CROP.map(|t|t.3));
    let px=expr(r.map(|t|t.0 as f64));let py=expr(r.map(|t|t.1 as f64));
    let pw=expr(r.map(|t|t.2 as f64));let ph=expr(r.map(|t|t.3 as f64));
    g.push(format!("[s0][s1][s2][s3]libplacebo=inputs=4:inherit_device=1:w={}:h={}:crop_x='iw*({cx})':crop_y='ih*({cy})':crop_w='iw*({cw})':crop_h='ih*({ch})':pos_x='{px}':pos_y='{py}':pos_w='{pw}':pos_h='{ph}':fit_mode=fill:fillcolor=0x404040:format=p010le:colorspace=bt709:color_primaries=bt709:color_trc=bt709:range=tv:reset_sar=0,hwupload=derive_device=cuda[v]",1920*scale,1080*scale));
    g.join(";")
}
fn args(src:&[Source;4],scale:u32,frames:u32,enc:&str,out:&Path,qp:&str)->R<Vec<String>>{
    let mut v=a(&["-hide_banner","-nostdin","-n","-loglevel","verbose","-benchmark","-init_hw_device","vulkan=vk:0,disable_multiplane=1,disable_host_image_copy=1","-init_hw_device","cuda=cu@vk","-filter_hw_device","cu"]);
    for s in src{
        match s.kind{
            Kind::Video=>add(&mut v,&["-hwaccel","cuda","-hwaccel_device","cu","-hwaccel_output_format","cuda"]),
            Kind::Still=>add(&mut v,&["-framerate","30"]),
            Kind::Gif=>add(&mut v,&["-stream_loop","-1","-ignore_loop","1"]),
        }
        add(&mut v,&["-i",&path(&s.path)?]);
    }
    add(&mut v,&["-filter_complex",&graph(src,scale),"-map","[v]","-an","-c:v",enc,"-pix_fmt","cuda","-gpu","0","-preset","p4","-rc","constqp","-qp",qp]);
    if enc=="hevc_nvenc"{add(&mut v,&["-profile:v","main10"])}
    add(&mut v,&["-frames:v",&frames.to_string(),"-fps_mode","passthrough","-color_range","tv","-colorspace","bt709","-color_primaries","bt709","-color_trc","bt709",&path(out)?]);
    Ok(v)
}
fn probe(probe:&str,p:&Path,dir:&Path,enc:&str,scale:u32,frames:u32)->R<()>{
    let v=a(&["-v","error","-select_streams","v:0","-count_frames","-show_entries","stream=codec_name,width,height,pix_fmt,nb_read_frames,avg_frame_rate","-of","default=nw=1",&path(p)?]);
    let o=logged(probe,&v,&dir.join("probe.log"))?;
    if !o.status.success(){return Err("ffprobe failed".into())}
    let s=String::from_utf8_lossy(&o.stdout);
    for t in [format!("codec_name={}",enc.trim_end_matches("_nvenc")),format!("width={}",1920*scale),format!("height={}",1080*scale),format!("nb_read_frames={frames}"),"avg_frame_rate=30/1".into(),"pix_fmt=yuv420p10le".into()]{
        if !s.lines().any(|l|l.trim()==t){return Err(format!("missing {t}").into())}
    }Ok(())
}
fn pixels(ff:&str,p:&Path,dir:&Path,mixed:bool)->R<()>{
    let samples=[7,22,37,52];
    let select=samples.iter().map(|n|format!("eq(n\\,{n})")).collect::<Vec<_>>().join("+");
    let o=Command::new(ff).args(a(&["-v","error","-nostdin","-i",&path(p)?,"-vf",&format!("select={select}"),"-fps_mode","passthrough","-pix_fmt","yuv420p10le","-f","rawvideo","pipe:1"])).output()?;
    fs::write(dir.join("pixels.log"),&o.stderr)?;
    let size=(1920*1080*3) as usize;
    if !o.status.success()||o.stdout.len()!=size*samples.len(){return Err("sample decode failed".into())}
    let mut rep=String::new();let mut ok=true;
    for (n,f) in samples.into_iter().zip(o.stdout.chunks_exact(size)){
        let yval=|x:u32,y:u32|{let i=((y*1920+x)*2) as usize;u16::from_le_bytes([f[i],f[i+1]])};
        for (i,(x,y,w,h)) in RECT.into_iter().enumerate(){
            let (cx,cy,cw,ch)=CROP[i];
            for (fx,fy) in [(0.20,0.25),(0.80,0.25),(0.35,0.80)]{
                let got=yval(x+(fx*w as f64) as u32,y+(fy*h as f64) as u32);
                let expect=if !mixed||i==0 {64.+600.*(cx+cw*fx)+200.*(cy+ch*fy)}else{match i{1=>127.,2=>940.,_=>if n%30<15{690.}else{250.}}};
                let pass=(got as f64-expect).abs()<=if mixed&&i>0{80.}else{35.};
                ok &=pass;rep.push_str(&format!("frame={n} slot={i} x={fx} y={fy} actual={got} expected={expect:.1} pass={pass}\n"));
            }
            if !mixed||i==0{
                let distinct=(x+16..x+w-16).map(|xx|yval(xx,y+h/2)).collect::<std::collections::BTreeSet<_>>().len();
                // Width and crop width differ by slot; require a true >8-bit range.
                let pass=distinct>256;ok &=pass;rep.push_str(&format!("frame={n} slot={i} distinct={distinct} pass={pass}\n"));
            }
        }
        for (x,y) in [(8,8),(688,200),(350,528),(1000,688),(1910,1070)]{
            let got=yval(x,y);let pass=got.abs_diff(284)<=35;ok &=pass;rep.push_str(&format!("frame={n} gutter={x},{y} actual={got} pass={pass}\n"));
        }
    }
    fs::write(dir.join("geometry.txt"),rep)?;if ok{Ok(())}else{Err("crop, geometry, timing, gutter, or precision check failed".into())}
}
fn run_case(ff:&str,fp:&str,out:&Path,name:&str,src:&[Source;4],scale:u32,frames:u32,enc:&str,check:Option<bool>,report:&mut String,csv:&mut String)->R<bool>{
    let dir=out.join(name);fs::create_dir(&dir)?;let p=dir.join("output.unverified.mp4");
    let v=args(src,scale,frames,enc,&p,if check.is_some(){"1"}else{"20"})?;
    println!("Running {name}");
    let mut gpu=sample(&dir);let t=Instant::now();let res=logged(ff,&v,&dir.join("encode.log")).and_then(|o|checked(o,"encode"));let sec=t.elapsed().as_secs_f64();
    if let Some(c)=gpu.as_mut(){let _=c.kill();let _=c.wait();}
    let res=res.and_then(|_|{
        let log=fs::read_to_string(dir.join("encode.log"))?;
        let count=log.lines().filter(|l|l.contains("input from stream")&&l.contains("pixfmt:cuda")).count();
        if count<src.iter().filter(|s|s.kind==Kind::Video).count()||!log.contains("Using input frames context (format cuda)")||!log.contains("Imported vulkan device properties"){return Err("hardware-frame log evidence missing".into())}Ok(())
    }).and_then(|_|probe(fp,&p,&dir,enc,scale,frames)).and_then(|_|if let Some(m)=check{pixels(ff,&p,&dir,m)}else{Ok(())});
    let pass=res.is_ok();
    let msg=if pass{fs::rename(&p,dir.join("output.mp4"))?;format!("{name} PASS {:.2} FPS",frames as f64/sec)}else{format!("{name} FAIL: {}",res.unwrap_err())};
    println!("{msg}");report.push_str(&format!("{msg}\n"));
    csv.push_str(&format!("{name},{enc},{}x{},{frames},{},{sec:.3},{}\n",1920*scale,1080*scale,if pass{"PASS"}else{"FAIL"},if pass{format!("{:.2}",frames as f64/sec)}else{String::new()}));
    fs::write(out.join("summary.txt"),&report)?;fs::write(out.join("results.csv"),&csv)?;Ok(pass)
}
fn video(p:PathBuf)->Source{Source{path:p,kind:Kind::Video}}
fn suite(ff:&str,fp:&str,out:&Path,real:&[PathBuf])->R<bool>{
    let mut rep=format!("M0.3 build={}\n",option_env!("DOTSTACK_BUILD_ID").unwrap_or("local"));
    let mut csv=String::from("case,encoder,resolution,frames,status,wall_seconds,wall_fps\n");
    fs::write(out.join("summary.txt"),&rep)?;
    checked(logged(ff,&a(&["-version"]),&out.join("version.log"))?,"version")?;
    let _=logged("nvidia-smi",&a(&["--query-gpu=index,name,driver_version,memory.total","--format=csv"]),&out.join("gpu-info.log"));
    let d=out.join("fixtures");fs::create_dir(&d)?;
    // Exact XY luma ramp: generated once, then looped without changing codes.
    let ramp=fixture(ff,&d,"ramp.mp4","nullsrc=s=960x540:r=30,format=yuv420p10le,geq=lum='64+floor(X*600/W)+floor(Y*200/H)':cb=512:cr=512",&["-vf","trim=end_frame=1,loop=loop=59:size=1:start=0,settb=1/30,setpts=N","-frames:v","60","-c:v","libx265","-preset","ultrafast","-x265-params","lossless=1:pools=2:frame-threads=2","-pix_fmt","yuv420p10le","-color_range","tv","-colorspace","bt709","-color_primaries","bt709","-color_trc","bt709"])?;
    let blue=fixture(ff,&d,"blue.mp4","color=c=blue:s=960x540:r=30:d=2.1",&["-c:v","libx264","-preset","ultrafast","-pix_fmt","yuv420p","-color_range","tv","-colorspace","bt709","-color_primaries","bt709","-color_trc","bt709"])?;
    let still=fixture(ff,&d,"still.png","color=c=white:s=960x540:r=1:d=1",&["-frames:v","1","-update","1","-c:v","png","-pix_fmt","rgb24"])?;
    let gif=fixture(ff,&d,"anim.gif","color=c=lime:s=960x540:r=2:d=1",&["-vf","drawbox=x=0:y=0:w=iw:h=ih:color=red:t=fill:enable='gte(t,0.5)'","-loop","0","-c:v","gif"])?;
    let ramps=std::array::from_fn(|_|video(ramp.clone()));
    let mix=[video(ramp),video(blue),Source{kind:Kind::Still,path:still},Source{kind:Kind::Gif,path:gif}];
    let mut ok=true;
    ok &=run_case(ff,fp,out,"crop-p010-hevc",&ramps,1,SHORT,"hevc_nvenc",Some(false),&mut rep,&mut csv)?;
    ok &=run_case(ff,fp,out,"mixed-p010-av1",&mix,1,SHORT,"av1_nvenc",Some(true),&mut rep,&mut csv)?;
    // Two independently generated 31-second motion clips, decoded via four independent inputs.
    let motion=|name,src,enc,fmt|fixture(ff,&d,name,src,&["-c:v",enc,"-preset","p4","-rc","constqp","-qp","19","-pix_fmt",fmt,"-color_range","tv","-colorspace","bt709","-color_primaries","bt709","-color_trc","bt709"]);
    let m10=motion("motion10.mp4","testsrc2=s=1920x1080:r=30:d=31","hevc_nvenc","p010le")?;
    let m8=motion("motion8.mp4","testsrc2=s=1920x1080:r=30:d=31,format=yuv420p,hue=h=90","h264_nvenc","yuv420p")?;
    let motion=[video(m10.clone()),video(m8.clone()),video(m8),video(m10)];
    for scale in [1,2]{for enc in ["hevc_nvenc","av1_nvenc"]{
        let name=format!("motion-{}p-{}",1080*scale,enc.trim_end_matches("_nvenc"));
        ok &=run_case(ff,fp,out,&name,&motion,scale,LONG,enc,None,&mut rep,&mut csv)?;
    }}
    if real.len()==4{
        let r=std::array::from_fn(|i|video(real[i].clone()));
        ok &=run_case(ff,fp,out,"real-2160p-av1",&r,2,LONG,"av1_nvenc",None,&mut rep,&mut csv)?;
    }
    Ok(ok)
}
fn copy_report(src:&Path,dst:&Path)->R<()>{
    fs::create_dir(dst)?;
    for e in fs::read_dir(src)?{let e=e?;let t=e.file_type()?;let n=e.file_name();
        if t.is_dir(){copy_report(&e.path(),&dst.join(n))?}
        else if t.is_file()&&["log","txt","csv","err"].iter().any(|x|e.path().extension().and_then(|s|s.to_str())==Some(*x)){fs::copy(e.path(),dst.join(n))?;}
    }Ok(())
}
fn zip(out:&Path)->R<PathBuf>{
    let out=if out.is_absolute(){out.to_path_buf()}else{env::current_dir()?.join(out)};let name=out.file_name().ok_or("invalid result path")?.to_string_lossy();
    let stage=out.with_file_name(format!("{name}-zip-staging"));let zip=out.with_file_name(format!("{name}.zip"));
    if zip.exists()||stage.exists(){return Err("report path collision".into())}
    copy_report(&out,&stage)?;
    let status=if cfg!(windows){Command::new("powershell.exe").args(["-NoProfile","-NonInteractive","-Command","$ErrorActionPreference='Stop'; Compress-Archive -LiteralPath $env:DOTSTACK_REPORT_STAGE -DestinationPath $env:DOTSTACK_REPORT_ZIP"]).env("DOTSTACK_REPORT_STAGE",&stage).env("DOTSTACK_REPORT_ZIP",&zip).status()?}else{Command::new("zip").arg("-qr").arg(&zip).arg(".").current_dir(&stage).status()?};
    if !status.success()||!zip.is_file(){return Err("ZIP creation failed; local results retained".into())}
    fs::remove_dir_all(stage)?;Ok(zip)
}
fn run()->R<bool>{
    let stamp=SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let mut ff="ffmpeg".to_owned();let mut fp="ffprobe".to_owned();let mut out=PathBuf::from(format!("m03-results-{}-{stamp}",option_env!("DOTSTACK_BUILD_ID").unwrap_or("local")));
    let mut real=Vec::new();let mut it=env::args().skip(1);
    while let Some(k)=it.next(){match k.as_str(){
        "--ffmpeg"=>ff=it.next().ok_or("missing ffmpeg")?,"--ffprobe"=>fp=it.next().ok_or("missing ffprobe")?,
        "--out"=>out=PathBuf::from(it.next().ok_or("missing output path")?),
        "--real"=>{for _ in 0..4{real.push(PathBuf::from(it.next().ok_or("need four real input paths")?));}},
        "--help"=>{println!("dotstack-m03 --ffmpeg PATH --ffprobe PATH [--out NEW_DIR] [--real VIDEO1 VIDEO2 VIDEO3 VIDEO4]");return Ok(true)},
        _=>return Err(format!("unknown argument {k}").into())
    }}
    fs::create_dir(&out)?;
    let r=suite(&ff,&fp,&out,&real);if let Err(e)=&r{fs::write(out.join("harness-error.txt"),format!("{e}\n"))?;}
    println!("REPORT ZIP: {}",zip(&out)?.display());r
}
fn main(){match run(){Ok(true)=>{},Ok(false)=>std::process::exit(1),Err(e)=>{eprintln!("{e}");std::process::exit(2)}}}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn geometry(){for scale in [1,2]{let rect=rects(scale);for (i,(x,y,w,h)) in rect.iter().copied().enumerate(){assert!(x+w<=1920*scale&&y+h<=1080*scale);assert!([x,y,w,h].iter().all(|n|n%2==0));for &(xx,yy,ww,hh) in &rect[..i]{assert!(x+w<=xx||xx+ww<=x||y+h<=yy||yy+hh<=y)}}}}
    #[test]fn graph_boundaries(){let src=[video("a".into()),video("b".into()),Source{path:"c".into(),kind:Kind::Still},Source{path:"d".into(),kind:Kind::Gif}];let g=graph(&src,2);assert_eq!(g.matches("hwupload=derive_device=vulkan").count(),4);assert_eq!(g.matches("hwupload=derive_device=cuda").count(),1);assert!(g.contains("w=3840:h=2160"));assert!(g.contains("format=p010le"));assert!(g.contains("loop=loop=-1:size=1"));assert!(!g.contains("hwdownload"));assert!(!g.contains("format=nv12"));}
}
