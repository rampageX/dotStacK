use dotstack::{cases, crop_for, cuvid_crop, graph, Canvas, Case, FRAMES, FPS, SRC_H, SRC_W};
use std::{env, fs, path::{Path, PathBuf}, process::{Command, Output, Stdio}, time::Instant};

type Res<T> = Result<T, Box<dyn std::error::Error>>;
const COLORS: [&str;4] = ["red","lime","blue","yellow"];
const RGB: [[u8;3];4] = [[255,0,0],[0,255,0],[0,0,255],[255,255,0]];

fn path(p: &Path) -> Res<String> {
    Ok(p.to_str().ok_or("path is not Unicode")?.to_owned())
}
fn args(s: &[&str]) -> Vec<String> {
    s.iter().map(|v| (*v).to_owned()).collect()
}
fn extend(a: &mut Vec<String>, s: &[&str]) {
    a.extend(args(s));
}
fn capture(exe: &str, a: &[String], log: &Path) -> Res<Output> {
    fs::write(log.with_extension("args.txt"), format!("{exe:?}\n{}",a.iter().map(|s|format!("{s:?}\n")).collect::<String>()))?;
    let o = Command::new(exe).args(a).output()?;
    fs::write(log, [&o.stdout[..], &o.stderr[..]].concat())?;
    Ok(o)
}
fn require(o: Output, message: &str) -> Res<()> {
    if !o.status.success() {
        return Err(format!("{message}: {}",o.status).into());
    }
    Ok(())
}
fn fixture(ff: &str, dir: &Path, c: &Case, i: usize) -> Res<PathBuf> {
    let r=crop_for(c.slots[i]);
    // Deliberately asymmetric marker: right half white, left half unique color.
    let vf=format!("drawbox=x={}:y={}:w={}:h={}:color={}:t=fill,drawbox=x={}:y={}:w={}:h={}:color=white:t=fill",
        r.x,r.y,r.w,r.h,COLORS[i],r.x+r.w/2,r.y,r.w/2,r.h);
    let file=dir.join(format!("source{i}.mp4"));
    let lavfi=format!("testsrc2=s={SRC_W}x{SRC_H}:r={FPS}");
    let a=args(&["-hide_banner","-nostdin","-n","-f","lavfi","-i",&lavfi,"-vf",&vf,
        "-frames:v",&FRAMES.to_string(),"-an","-c:v","libx264","-preset","ultrafast",
        "-crf","12","-pix_fmt","yuv420p","-colorspace","bt709","-color_primaries","bt709",
        "-color_trc","bt709","-color_range","tv",&path(&file)?]);
    require(capture(ff,&a,&dir.join(format!("fixture{i}.log")))?,"fixture generation")?;
    Ok(file)
}
fn encode_args(c: &Case, inputs: &[PathBuf], canvas: Canvas, enc: &str, out: &Path) -> Res<Vec<String>> {
    let mut a=args(&["-hide_banner","-nostdin","-n","-loglevel","verbose","-benchmark",
        "-init_hw_device","cuda=cu:0","-filter_hw_device","cu"]);
    for (i,p) in inputs.iter().enumerate() {
        extend(&mut a,&["-hwaccel","cuda","-hwaccel_device","cu","-hwaccel_output_format","cuda",
            "-c:v","h264_cuvid","-crop",&cuvid_crop(crop_for(c.slots[i])),"-i",&path(p)?]);
    }
    if canvas==Canvas::Upload {
        extend(&mut a,&["-f","lavfi","-i",&format!("color=black:s=64x64:r={FPS},format=nv12")]);
    }
    extend(&mut a,&["-filter_complex",&graph(c,canvas),"-map","[v]","-an",
        "-c:v",enc,"-pix_fmt","cuda","-preset","p4","-rc","constqp","-qp","18",
        "-frames:v",&FRAMES.to_string(),"-fps_mode","passthrough",
        "-colorspace","bt709","-color_primaries","bt709","-color_trc","bt709","-color_range","tv",
        &path(out)?]);
    Ok(a)
}
fn near(p: &[u8], expected: [u8;3]) -> bool {
    p.iter().zip(expected).all(|(&x,y)|x.abs_diff(y)<=65)
}
fn point(frame:&[u8], c:&Case, x:u32,y:u32, expected:[u8;3]) -> Res<()> {
    let i=((y*c.w+x)*3) as usize;
    let p=&frame[i..i+3];
    if !near(p,expected) {
        return Err(format!("pixel ({x},{y}) got {p:?}, expected approximately {expected:?}").into());
    }
    Ok(())
}
fn check_frame(frame:&[u8], c:&Case) -> Res<()> {
    for (i,r) in c.slots.iter().enumerate() {
        for y in [r.y+8,r.y+r.h/2,r.y+r.h-9] {
            for x in [r.x+8,r.x+r.w/4] {
                point(frame,c,x,y,RGB[i])?;
            }
            for x in [r.x+r.w*3/4,r.x+r.w-9] {
                point(frame,c,x,y,[255;3])?;
            }
        }
    }
    // Sample unoccupied areas, away from compression ringing at edges.
    for y in (8..c.h).step_by(16) {
        for x in (8..c.w).step_by(16) {
            if !c.slots.iter().any(|r|x+8>=r.x && x<r.x+r.w+8 && y+8>=r.y && y<r.y+r.h+8) {
                point(frame,c,x,y,[0;3])?;
            }
        }
    }
    Ok(())
}
fn verify(ff:&str, probe:&str, c:&Case, file:&Path, dir:&Path, enc:&str) -> Res<()> {
    let p=capture(probe,&args(&["-v","error","-select_streams","v:0","-count_frames",
        "-show_entries","stream=width,height,nb_read_frames,codec_name,sample_aspect_ratio",
        "-of","default=nw=1",&path(file)?]),&dir.join(format!("{enc}.probe.log")))?;
    if !p.status.success() { return Err("ffprobe failed".into()); }
    let s=String::from_utf8_lossy(&p.stdout);
    let codec=enc.trim_end_matches("_nvenc");
    for expected in [format!("width={}",c.w),format!("height={}",c.h),format!("nb_read_frames={FRAMES}"),format!("codec_name={codec}")] {
        if !s.lines().any(|l|l.trim()==expected) { return Err(format!("missing {expected} in probe").into()); }
    }
    let end=FRAMES-1;
    let sel=format!("select=eq(n\\,0)+eq(n\\,{end})");
    let a=args(&["-v","error","-nostdin","-i",&path(file)?,"-vf",&sel,"-fps_mode","passthrough",
        "-pix_fmt","rgb24","-f","rawvideo","pipe:1"]);
    let o=Command::new(ff).args(&a).output()?;
    fs::write(dir.join(format!("{enc}.pixels.log")),&o.stderr)?;
    let bytes=(c.w*c.h*3) as usize;
    if !o.status.success() || o.stdout.len()!=bytes*2 { return Err("could not decode first and last frames".into()); }
    for frame in o.stdout.chunks_exact(bytes) { check_frame(frame,c)?; }
    Ok(())
}
fn sample_gpu(dir:&Path,enc:&str) -> Option<std::process::Child> {
    let file=fs::File::create(dir.join(format!("{enc}.gpu.csv"))).ok()?;
    let stderr=fs::File::create(dir.join(format!("{enc}.gpu.err"))).ok()?;
    Command::new("nvidia-smi").args(["--query-gpu=timestamp,index,name,utilization.gpu,utilization.memory,utilization.encoder,utilization.decoder,memory.used","--format=csv","-lms","500"])
        .stdout(Stdio::from(file)).stderr(Stdio::from(stderr)).spawn().ok()
}
fn run() -> Res<bool> {
    let mut v=env::args().skip(1);
    let mut ff="ffmpeg".to_owned();
    let mut probe="ffprobe".to_owned();
    let mut out=PathBuf::from("m0-results");
    let mut encoders=vec!["h264_nvenc".to_owned(),"hevc_nvenc".to_owned(),"av1_nvenc".to_owned()];
    let mut mode="auto".to_owned();
    while let Some(k)=v.next() {
        match k.as_str() {
            "--ffmpeg"=>ff=v.next().ok_or("missing --ffmpeg value")?,
            "--ffprobe"=>probe=v.next().ok_or("missing --ffprobe value")?,
            "--out"=>out=PathBuf::from(v.next().ok_or("missing --out value")?),
            "--encoders"=>encoders=v.next().ok_or("missing --encoders value")?.split(',').map(str::to_owned).collect(),
            "--canvas"=>mode=v.next().ok_or("missing --canvas value")?,
            "--help"=>{println!("dotstack-m0 --ffmpeg PATH --ffprobe PATH --out NEW_DIR --encoders h264_nvenc,hevc_nvenc,av1_nvenc --canvas auto|pad|upload");return Ok(true);}
            _=>return Err(format!("unknown option: {k}").into()),
        }
    }
    if encoders.is_empty() || encoders.iter().any(|e|!["h264_nvenc","hevc_nvenc","av1_nvenc"].contains(&e.as_str())) {
        return Err("only NVENC encoders permitted".into());
    }
    if !["auto","pad","upload"].contains(&mode.as_str()) { return Err("invalid canvas".into()); }
    fs::create_dir(&out)?; // Refuse an existing report directory.
    let filters=capture(&ff,&args(&["-hide_banner","-filters"]),&out.join("filters.log"))?;
    let listing=String::from_utf8_lossy(&filters.stdout);
    let has=|f:&str|listing.lines().any(|l|l.split_whitespace().nth(1)==Some(f));
    let canvas=match mode.as_str() {
        "pad"=>Canvas::Pad,"upload"=>Canvas::Upload,_=>if has("pad_cuda"){Canvas::Pad}else{Canvas::Upload}
    };
    for (name,params) in [
        ("version", vec!["-version"]),("hwaccels",vec!["-hide_banner","-hwaccels"]),
        ("decoders",vec!["-hide_banner","-decoders"]),("encoders",vec!["-hide_banner","-encoders"]),
        ("cuvid",vec!["-hide_banner","-h","decoder=h264_cuvid"]),
        ("scale_cuda",vec!["-hide_banner","-h","filter=scale_cuda"]),
        ("overlay_cuda",vec!["-hide_banner","-h","filter=overlay_cuda"]),
        ("pad_cuda",vec!["-hide_banner","-h","filter=pad_cuda"]),
    ] { capture(&ff,&args(&params),&out.join(format!("{name}.log")))?; }
    let _=capture("nvidia-smi",&args(&["-L"]),&out.join("gpu.log"));
    let _=capture("nvidia-smi",&args(&["--query-gpu=index,name,driver_version,memory.total","--format=csv"]),&out.join("gpu-info.log"));
    let init=capture(&ff,&args(&["-hide_banner","-init_hw_device","cuda=cu:0",
        "-f","lavfi","-i","color=black:s=64x64","-frames:v","1","-f","null","-"]),&out.join("cuda-init.log"))?;
    let mut report=format!("canvas={canvas:?}\nframes={FRAMES}; fps={FPS}\n");
    if !filters.status.success() || !init.status.success() || !has("scale_cuda") || !has("overlay_cuda")
        || (canvas==Canvas::Pad && !has("pad_cuda")) || (canvas==Canvas::Upload && !has("hwupload")) {
        report.push_str("BLOCKED: CUDA initialization or required filters unavailable. See inventory and cuda-init.log. No CPU fallback.\n");
        fs::write(out.join("summary.txt"),&report)?;
        eprint!("{report}");
        return Ok(false);
    }
    report.push_str(if canvas==Canvas::Pad {"transfer: no explicit upload/download in video graph; pad_cuda uses first hardware frame.\n"}
        else {"transfer: generated 64x64 NV12 background upload (6144 bytes/frame unpadded, ~0.184 MB/s at 30fps); no explicit source frame download.\n"});
    let mut csv="case,encoder,status,wall_seconds,frames_per_second\n".to_owned();
    let mut success=true;
    for c in cases() {
        c.validate()?;
        let dir=out.join(c.name);
        fs::create_dir(&dir)?;
        let inputs=(0..c.slots.len()).map(|i|fixture(&ff,&dir,&c,i)).collect::<Res<Vec<_>>>();
        let inputs=match inputs {
            Ok(p)=>p,Err(e)=>{success=false;report.push_str(&format!("{} FIXTURE_ERROR: {e}\n",c.name));fs::write(out.join("summary.txt"),&report)?;continue;}
        };
        for enc in &encoders {
            let temp=dir.join(format!("{enc}.unverified.mp4"));
            let a=encode_args(&c,&inputs,canvas,enc,&temp)?;
            let mut sample=sample_gpu(&dir,enc);
            let t=Instant::now();
            let o=capture(&ff,&a,&dir.join(format!("{enc}.encode.log")));
            let secs=t.elapsed().as_secs_f64();
            if let Some(ref mut child)=sample { let _=child.kill();let _=child.wait(); }
            let result=o.and_then(|o|require(o,"hardware encode")).and_then(|_|verify(&ff,&probe,&c,&temp,&dir,enc));
            match result {
                Ok(())=>{
                    fs::rename(&temp,dir.join(format!("{enc}.mp4")))?;
                    csv.push_str(&format!("{},{enc},PASS,{secs:.3},{:.2}\n",c.name,FRAMES as f64/secs));
                    report.push_str(&format!("{} {enc} PASS\n",c.name));
                }
                Err(e)=>{
                    success=false;
                    csv.push_str(&format!("{},{enc},FAIL,{secs:.3},\n",c.name));
                    report.push_str(&format!("{} {enc} FAIL: {e}\n",c.name));
                }
            }
            fs::write(out.join("summary.txt"),&report)?;
            fs::write(out.join("results.csv"),&csv)?;
            println!("{}",report.lines().last().unwrap_or(""));
        }
    }
    Ok(success)
}
fn main() {
    match run() {
        Ok(true)=>{},Ok(false)=>std::process::exit(1),
        Err(e)=>{eprintln!("M0 harness error: {e}");std::process::exit(2);}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn command_explicit_hardware_and_safe_output() {
        let c=cases().remove(1);
        let inputs=vec![PathBuf::from("a space.mp4"),PathBuf::from("视频.mp4")];
        let a=encode_args(&c,&inputs,Canvas::Pad,"h264_nvenc",Path::new("test.mp4")).unwrap();
        assert_eq!(a.iter().filter(|s|s.as_str()=="h264_cuvid").count(),2);
        assert_eq!(a.iter().filter(|s|s.as_str()=="0x0x480x480").count(),2);
        assert!(a.contains(&"视频.mp4".to_string()));
        assert!(a.contains(&"-n".to_string()));
        assert!(!a.contains(&"-y".to_string()));
        assert!(!a.iter().any(|s|s.contains("hwdownload")));
    }
    #[test]
    fn check_synthetic_pixels() {
        let c=cases().remove(3);
        let mut data=vec![0;(c.w*c.h*3) as usize];
        for (i,r) in c.slots.iter().enumerate() {
            for y in r.y..r.y+r.h { for x in r.x..r.x+r.w {
                let a=((y*c.w+x)*3) as usize;
                let color=if x<r.x+r.w/2 {RGB[i]} else {[255;3]};
                data[a..a+3].copy_from_slice(&color);
            }}
        }
        check_frame(&data,&c).unwrap();
        data.fill(0);
        assert!(check_frame(&data,&c).is_err());
    }
}
