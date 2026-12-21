//! M0 only: deterministic SDR/NV12 geometry and FFmpeg argument construction.
pub const SRC_W: u32 = 1920;
pub const SRC_H: u32 = 1080;
pub const FPS: u32 = 30;
pub const FRAMES: u32 = 150;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}
impl Rect {
    pub const fn new(x: u32, y: u32, w: u32, h: u32) -> Self {
        Self { x, y, w, h }
    }
    fn fits(self, w: u32, h: u32) -> bool {
        self.w > 0 && self.h > 0
            && [self.x, self.y, self.w, self.h].iter().all(|v| v % 2 == 0)
            && self.x.checked_add(self.w).is_some_and(|v| v <= w)
            && self.y.checked_add(self.h).is_some_and(|v| v <= h)
    }
    fn overlaps(self, b: Self) -> bool {
        self.x < b.x + b.w && b.x < self.x + self.w
            && self.y < b.y + b.h && b.y < self.y + self.h
    }
    pub fn contains(self, x: u32, y: u32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

#[derive(Clone, Debug)]
pub struct Case {
    pub name: &'static str,
    pub w: u32,
    pub h: u32,
    pub slots: Vec<Rect>,
}
impl Case {
    pub fn validate(&self) -> Result<(), String> {
        if self.w == 0 || self.h == 0 || self.w % 2 != 0 || self.h % 2 != 0
            || !(1..=4).contains(&self.slots.len()) {
            return Err("invalid canvas or slot count".into());
        }
        for (i, &r) in self.slots.iter().enumerate() {
            if !r.fits(self.w, self.h) || r.w < 32 || r.h < 32 {
                return Err(format!("invalid slot {i}"));
            }
        }
        for (i, &r) in self.slots.iter().enumerate() {
            if self.slots[..i].iter().any(|&b| r.overlaps(b)) {
                return Err(format!("overlap at slot {i}"));
            }
        }
        Ok(())
    }
}

pub fn cases() -> Vec<Case> {
    let free = vec![
        Rect::new(32, 32, 832, 468),
        Rect::new(896, 32, 480, 960),
        Rect::new(32, 540, 832, 468),
        Rect::new(1408, 270, 480, 480),
    ];
    vec![
        Case { name: "one", w: 1920, h: 1080, slots: vec![Rect::new(0,0,1920,1080)] },
        Case { name: "two_center", w: 1920, h: 1080, slots: vec![Rect::new(0,0,960,1080),Rect::new(960,0,960,1080)] },
        Case { name: "three", w: 1920, h: 1080, slots: vec![Rect::new(0,0,960,540),Rect::new(0,540,960,540),Rect::new(960,0,960,1080)] },
        Case { name: "four_free", w: 1920, h: 1080, slots: free.clone() },
        Case { name: "four_free_4k", w: 3840, h: 2160, slots: free.into_iter().map(|r| Rect::new(r.x*2,r.y*2,r.w*2,r.h*2)).collect() },
    ]
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}
/// Largest exact-aspect, even-sized crop; even origin for NV12 chroma.
pub fn crop_for(slot: Rect) -> Rect {
    let g = gcd(slot.w, slot.h);
    let (a, b) = (slot.w / g, slot.h / g);
    let k = (SRC_W / a).min(SRC_H / b) / 2 * 2;
    let (w, h) = (a * k, b * k);
    Rect::new((SRC_W-w)/4*2, (SRC_H-h)/4*2, w, h)
}
pub fn cuvid_crop(r: Rect) -> String {
    format!("{}x{}x{}x{}", r.y, SRC_H-r.y-r.h, r.x, SRC_W-r.x-r.w)
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Canvas { Pad, Upload }
pub fn graph(case: &Case, canvas: Canvas) -> String {
    let mut g = Vec::new();
    for (i,r) in case.slots.iter().enumerate() {
        g.push(format!("[{i}:v]setpts=PTS-STARTPTS,scale_cuda=w={}:h={}:format=nv12:interp_algo=bilinear:passthrough=0,setsar=1[s{i}]",r.w,r.h));
    }
    let mut start = 0;
    if canvas == Canvas::Pad {
        let r = case.slots[0];
        if r == Rect::new(0,0,case.w,case.h) {
            return format!("{};[s0]null[v]",g.join(";"));
        }
        g.push(format!("[s0]pad_cuda=w={}:h={}:x={}:y={}:color=black[b0]",case.w,case.h,r.x,r.y));
        start = 1;
    } else {
        // Deliberate, bounded transfer of a tiny generated background only.
        g.push(format!("[{}:v]format=nv12,hwupload,scale_cuda=w={}:h={}:format=nv12:interp_algo=nearest,setsar=1[b0]",case.slots.len(),case.w,case.h));
    }
    let mut base = "b0".to_string();
    for i in start..case.slots.len() {
        let r = case.slots[i];
        let out = format!("b{}", i+1);
        g.push(format!("[{base}][s{i}]overlay_cuda=x={}:y={}:shortest=1:repeatlast=0[{out}]",r.x,r.y));
        base = out;
    }
    g.push(format!("[{base}]null[v]"));
    g.join(";")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cases_and_crops() {
        for c in cases() {
            c.validate().unwrap();
            for r in c.slots {
                let s = crop_for(r);
                assert!(s.fits(SRC_W,SRC_H));
                assert_eq!(s.w*r.h,s.h*r.w);
            }
        }
        assert_eq!(crop_for(Rect::new(0,0,960,1080)),Rect::new(480,0,960,1080));
        assert_eq!(cuvid_crop(Rect::new(480,0,960,1080)), "0x0x480x480");
    }
    #[test]
    fn invalid_slots() {
        let mut c = cases().remove(1);
        c.slots[1].x = 958;
        assert!(c.validate().is_err());
        c.slots[1].x = u32::MAX;
        assert!(c.validate().is_err());
        c.slots[1].x = 961;
        assert!(c.validate().is_err());
    }
    #[test]
    fn graph_no_video_readback() {
        for c in cases() {
            for mode in [Canvas::Pad,Canvas::Upload] {
                let s = graph(&c,mode);
                assert!(!s.contains("hwdownload"));
                assert_eq!(s.matches("hwupload").count(), usize::from(mode==Canvas::Upload));
                assert_eq!(s.matches("overlay_cuda").count(),c.slots.len()-usize::from(mode==Canvas::Pad));
                assert!(s.ends_with("[v]"));
            }
        }
    }
}

// M1 model and GPU planner, independent of the M0 experiments and UI.
pub mod engine;
pub mod verify;
pub mod m2;

pub mod preferences;
