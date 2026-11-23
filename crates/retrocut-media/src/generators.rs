//! Generators: the moving and still backgrounds from DaVinci Resolve's
//! Generators list (Honeycomb, Starfield, Stage Curtains, colour bars...),
//! each AntonCut's own, drawn by ffmpeg.
//!
//! Most are one brightness pattern worked out small (a formula per pixel is
//! slow) and coloured between two colours, then scaled up smoothly: soft
//! patterns lose nothing. They move with the clip's own source time, so a
//! split or trimmed clip carries on where it was.

/// One generator. Its slug is kept in the background's path, so the list
/// can grow but slugs never change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Generator {
    // Test patterns.
    SmpteBars,
    HdBars,
    EbuBars,
    GreySteps,
    GreySteps11,
    GreyRamp,
    Window,
    // Moving looks.
    FourColour,
    Honeycomb,
    HexagonGlow,
    DiamondLines,
    GradientLines,
    Contours,
    SoftWaves,
    PrismWave,
    NoiseGradient,
    Starfield,
    PolkaDots,
    Squares,
    SpeedLines,
    CartoonSky,
    StageCurtains,
    DiscWall,
    CubeArray,
    AbstractMesh,
    DreamyShapes,
    // Still textures.
    VintageTexture,
    Canvas,
}

use Generator::*;

impl Generator {
    pub const TEST_PATTERNS: [Generator; 7] = [SmpteBars, HdBars, EbuBars, GreySteps, GreySteps11, GreyRamp, Window];
    pub const LOOKS: [Generator; 21] = [
        FourColour, Honeycomb, HexagonGlow, DiamondLines, GradientLines, Contours, SoftWaves, PrismWave, NoiseGradient, Starfield,
        PolkaDots, Squares, SpeedLines, CartoonSky, StageCurtains, DiscWall, CubeArray, AbstractMesh, DreamyShapes, VintageTexture, Canvas,
    ];

    pub fn all() -> impl Iterator<Item = Generator> {
        Self::TEST_PATTERNS.into_iter().chain(Self::LOOKS)
    }

    pub fn slug(self) -> &'static str {
        match self {
            SmpteBars => "smpte-bars",
            HdBars => "hd-bars",
            EbuBars => "ebu-bars",
            GreySteps => "grey-10-step",
            GreySteps11 => "grey-11-step",
            GreyRamp => "grey-ramp",
            Window => "window",
            FourColour => "four-colour",
            Honeycomb => "honeycomb",
            HexagonGlow => "hexagon-glow",
            DiamondLines => "diamond-lines",
            GradientLines => "gradient-lines",
            Contours => "contours",
            SoftWaves => "soft-waves",
            PrismWave => "prism-wave",
            NoiseGradient => "noise-gradient",
            Starfield => "starfield",
            PolkaDots => "polka-dots",
            Squares => "squares",
            SpeedLines => "speed-lines",
            CartoonSky => "cartoon-sky",
            StageCurtains => "stage-curtains",
            DiscWall => "disc-wall",
            CubeArray => "cube-array",
            AbstractMesh => "abstract-mesh",
            DreamyShapes => "dreamy-shapes",
            VintageTexture => "vintage-texture",
            Canvas => "canvas",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SmpteBars => "SMPTE colour bars",
            HdBars => "HD colour bars",
            EbuBars => "EBU colour bars",
            GreySteps => "Grey scale (10 step)",
            GreySteps11 => "Grey steps (11)",
            GreyRamp => "Grey ramp",
            Window => "Window (white box)",
            FourColour => "Four colour gradient",
            Honeycomb => "Honeycomb",
            HexagonGlow => "Hexagon glow",
            DiamondLines => "Diamond lines",
            GradientLines => "Gradient lines",
            Contours => "Contours",
            SoftWaves => "Soft waves",
            PrismWave => "Prism wave",
            NoiseGradient => "Noise gradient",
            Starfield => "Starfield",
            PolkaDots => "Polka dots",
            Squares => "Squares",
            SpeedLines => "Comic speed lines",
            CartoonSky => "Cartoon cloud sky",
            StageCurtains => "Stage curtains",
            DiscWall => "Disc wall",
            CubeArray => "Cube array",
            AbstractMesh => "Abstract mesh",
            DreamyShapes => "Dreamy shapes",
            VintageTexture => "Vintage texture",
            Canvas => "Canvas texture",
        }
    }

    pub fn parse(slug: &str) -> Option<Generator> {
        Self::all().find(|g| g.slug() == slug)
    }

    pub fn animated(self) -> bool {
        !matches!(self, SmpteBars | HdBars | EbuBars | GreySteps | GreySteps11 | GreyRamp | Window | VintageTexture | Canvas)
    }

    /// The ffmpeg source graph for a `w`×`h` picture at `n/d` frames a
    /// second; `t` is the expression (in geq's `T`) for the time it moves by.
    pub fn graph(self, w: u32, h: u32, n: u32, d: u32, t: &str) -> String {
        let out = format!("scale={w}:{h}:flags=bicubic,setsar=1");
        // A brightness pattern made at `lw`×`lh` and coloured from `dark` to `light`.
        let shade = |lw: u32, lh: u32, expr: &str, dark: [u8; 3], light: [u8; 3]| {
            let ch = |a: u8, b: u8| format!("'{a}+({}-{a})*val/255'", b as i32);
            format!(
                "color=c=black:s={lw}x{lh}:r={n}/{d},format=gray,geq=lum='{expr}',format=rgb24,lutrgb=r={}:g={}:b={},{out}",
                ch(dark[0], light[0]), ch(dark[1], light[1]), ch(dark[2], light[2])
            )
        };
        let rgb = |lw: u32, lh: u32, r: &str, g: &str, b: &str| {
            format!("color=c=black:s={lw}x{lh}:r={n}/{d},format=rgb24,geq=r='{r}':g='{g}':b='{b}',{out}")
        };
        // A repeatable "random" number from 0 to 1.
        let rnd = |k: &str| format!("mod(abs(sin(({k})*12.9898)*43758.5453),1)");
        match self {
            SmpteBars => format!("smptebars=s={w}x{h}:r={n}/{d},setsar=1"),
            HdBars => format!("smptehdbars=s={w}x{h}:r={n}/{d},setsar=1"),
            EbuBars => format!("pal100bars=s={w}x{h}:r={n}/{d},setsar=1"),
            GreySteps => format!("color=c=black:s=320x180:r={n}/{d},format=gray,geq=lum='floor(X/W*10)*255/9',format=rgb24,scale={w}:{h}:flags=neighbor,setsar=1"),
            GreySteps11 => format!("color=c=black:s=330x180:r={n}/{d},format=gray,geq=lum='floor(X/W*11)*255/10',format=rgb24,scale={w}:{h}:flags=neighbor,setsar=1"),
            GreyRamp => format!("color=c=black:s=1024x8:r={n}/{d},format=gray,geq=lum='X*255/(W-1)',format=rgb24,scale={w}:{h}:flags=bilinear,setsar=1"),
            Window => format!(
                "color=c=black:s={w}x{h}:r={n}/{d},drawbox=x={}:y={}:w={}:h={}:color=white:t=fill,setsar=1",
                w / 5, h / 5, w * 3 / 5, h * 3 / 5
            ),
            FourColour => {
                // Corners: pink, orange, blue, teal; the middle drifts slowly.
                let c = [[236.0, 72.0, 153.0], [251.0, 146.0, 60.0], [59.0, 130.0, 246.0], [20.0, 184.0, 166.0]];
                let x = format!("clip(X/W+0.18*sin({t}*0.31),0,1)");
                let y = format!("clip(Y/H+0.18*cos({t}*0.23),0,1)");
                let ch = |i: usize| format!(
                    "{}*(1-{x})*(1-{y})+{}*{x}*(1-{y})+{}*(1-{x})*{y}+{}*{x}*{y}",
                    c[0][i], c[1][i], c[2][i], c[3][i]
                );
                rgb(160, 90, &ch(0), &ch(1), &ch(2))
            }
            Honeycomb | HexagonGlow => {
                // Three waves 60° apart make a hexagonal pattern.
                let k = 0.11;
                let f = format!("(cos(X*{k})+cos(-X*{k}/2+Y*{k}*0.866)+cos(-X*{k}/2-Y*{k}*0.866))");
                let pulse = format!("(0.65+0.35*sin(hypot(X-W/2,Y-H/2)/H*10-{t}*2))");
                if self == Honeycomb {
                    shade(480, 270, &format!("255*clip(({f}+1.5)/4.5,0,1)*{pulse}"), [40, 20, 4], [255, 196, 60])
                } else {
                    shade(480, 270, &format!("255*exp(-pow({f}+1.2,2)*3)*{pulse}"), [6, 10, 30], [80, 220, 255])
                }
            }
            DiamondLines => {
                let a = format!("mod((X+Y)/36+{t}*0.25,1)");
                let b = format!("mod((X-Y)/36+{t}*0.25,1)");
                let line = |v: &str| format!("exp(-pow(({v}-0.5)/0.05,2))");
                shade(640, 360, &format!("255*min(1,{}+{})*(0.45+0.55*Y/H)", line(&a), line(&b)), [18, 8, 40], [255, 80, 200])
            }
            GradientLines => shade(
                640, 360,
                &format!("255*clip(0.5+2*sin((X*0.8+Y*0.4)/H*34+{t}*2),0,1)*(0.25+0.75*X/W)"),
                [10, 16, 48], [90, 200, 255],
            ),
            Contours => {
                let f = format!("(sin(X/W*3.1+{t}*0.3)+cos(Y/H*4.2-{t}*0.22)+sin((X/W+Y/H)*2.6+{t}*0.27))");
                shade(640, 360, &format!("255*exp(-pow((mod({f}*3,1)-0.5)/0.07,2))"), [12, 24, 20], [120, 255, 190])
            }
            SoftWaves => {
                let band = |k: f32| format!(
                    "clip((Y/H-({}+0.07*sin(X/W*{}+{t}*{}+{})))*25,0,1)",
                    0.3 + 0.18 * k, 5.0 + k, 0.5 + 0.2 * k, k * 1.7
                );
                shade(320, 180, &format!("255*({}+{}+{})/3", band(0.0), band(1.0), band(2.0)), [20, 30, 80], [120, 220, 230])
            }
            PrismWave => {
                let hue = format!("(X/W+0.25*sin(Y/H*5+{t}*0.8))");
                let light = format!("(0.55+0.45*sin(Y/H*9-X/W*3+{t}*1.3))");
                let ch = |p: f32| format!("255*{light}*(0.5+0.5*sin(6.2832*{hue}+{p}))");
                rgb(320, 180, &ch(0.0), &ch(2.094), &ch(4.189))
            }
            NoiseGradient => format!(
                "color=c=black:s=640x360:r={n}/{d},format=gray,geq=lum='255*(0.15+0.7*(X/W*0.6+Y/H*0.4+0.08*sin({t}*0.4)))',noise=alls=22:allf=t,format=rgb24,\
                 lutrgb=r='30+(220-30)*val/255':g='20+(90-20)*val/255':b='60+(255-60)*val/255',{out}"
            ),
            Starfield => {
                // One star at most per 8-pixel cell, drifting left and twinkling.
                let (cx, cy) = (format!("floor((X+{t}*10)/8)"), "floor(Y/8)".to_string());
                let r = rnd(&format!("{cx}*37.1+{cy}*91.7"));
                let (dx, dy) = (format!("(mod(X+{t}*10,8)-4)"), "(mod(Y,8)-4)".to_string());
                shade(
                    640, 360,
                    &format!("255*gt({r},0.86)*min(1,1.6*exp(-({dx}*{dx}+{dy}*{dy})/(0.5+6*({r}-0.86))))*(0.55+0.45*sin({t}*3+{r}*60))"),
                    [2, 4, 14], [255, 250, 235],
                )
            }
            PolkaDots => shade(
                640, 360,
                &format!("255*lt(hypot(mod(X+{t}*13,32)-16,mod(Y+{t}*8,32)-16),5.3+2.7*sin({t}*2+(X+Y)/133))"),
                [250, 214, 70], [235, 60, 120],
            ),
            Squares => shade(
                640, 360,
                &format!("255*clip(0.5+3*sin(max(abs(X-W/2),abs(Y-H/2))/H*40-{t}*3),0,1)"),
                [24, 18, 60], [120, 110, 255],
            ),
            SpeedLines => {
                let k = "floor((atan2(Y-H/2,X-W/2)+PI)/(2*PI)*110)";
                let step = format!("floor({t}*12)");
                let on = rnd(&format!("{k}*1.31+{step}*131"));
                let start = rnd(&format!("{k}*7.7+{step}*17"));
                shade(
                    480, 270,
                    &format!("255*(1-gt({on},0.5)*gt(hypot(X-W/2,Y-H/2)/H,0.22+0.3*{start}))"),
                    [20, 20, 24], [255, 255, 255],
                )
            }
            CartoonSky => {
                // Puffy clouds of three circles each, drifting right, over a sky
                // that lightens towards the bottom.
                let cloud = |x: f32, y: f32, s: f32, v: f32| {
                    let cx = format!("(mod({x}+{t}*{v}+0.3,1.6)-0.3)*W");
                    let cy = format!("{y}*H");
                    let r = format!("{s}*H");
                    let circ = |ox: f32, oy: f32, k: f32| format!("clip(({r}*{k}-hypot(X-{cx}-{ox}*{r},Y-{cy}-{oy}*{r}))/2,0,1)");
                    format!("max({},max({},{}))", circ(0.0, 0.0, 1.0), circ(0.9, 0.25, 0.75), circ(-0.9, 0.25, 0.7))
                };
                let clouds = format!(
                    "max({},max({},{}))",
                    cloud(0.15, 0.28, 0.1, 0.012), cloud(0.65, 0.2, 0.08, 0.009), cloud(0.45, 0.6, 0.12, 0.015)
                );
                shade(320, 180, &format!("255*max({clouds},0.45*Y/H)"), [56, 140, 235], [255, 255, 255])
            }
            StageCurtains => shade(
                480, 270,
                &format!(
                    "255*(0.25+0.6*pow(0.5+0.5*cos(X/W*2*PI*9+0.4*sin(Y/H*3+{t}*0.6)),0.7))*if(lt(Y,H*0.13+H*0.03*cos(X/W*2*PI*6)),0.7,1)"
                ),
                [40, 0, 6], [230, 30, 40],
            ),
            DiscWall => {
                let (cx, cy) = ("floor(X/27)", "floor(Y/27)");
                let dist = "hypot(mod(X,27)-13.5,mod(Y,27)-13.5)/11.5";
                shade(
                    640, 360,
                    &format!("255*lt({dist},1)*(1-0.5*{dist})*(0.45+0.55*(0.5+0.5*sin({t}*2+{cx}*0.7+{cy}*0.45)))"),
                    [14, 14, 22], [240, 200, 120],
                )
            }
            CubeArray => {
                // Tumbling blocks: a lattice of rhombuses lit three ways.
                let s = 20.0;
                let a = format!("floor(mod(X/{s}+Y/({s}*1.732)+{t}*0.1,2))");
                let b = format!("floor(mod(-X/{s}+Y/({s}*1.732)+{t}*0.1,2))");
                shade(480, 270, &format!("255*(0.25+0.4*{a}+0.3*{b}*(1-{a})+0.15*{a}*{b})"), [16, 24, 48], [160, 210, 255])
            }
            AbstractMesh => {
                let x = format!("(X+9*sin(Y/33+{t}*0.9))");
                let y = format!("(Y+9*cos(X/40+{t}*0.7))");
                let line = |v: &str| format!("exp(-pow((mod({v}/33,1)-0.5)/0.045,2))");
                shade(
                    640, 360,
                    &format!("255*min(1,{}+{}+{})", line(&x), line(&y), line(&format!("({x}+{y})"))),
                    [8, 12, 34], [90, 230, 255],
                )
            }
            DreamyShapes => {
                let blob = |k: f32| format!(
                    "exp(-(pow(X/H-({}+0.35*sin({t}*{}+{})),2)+pow(Y/H-({}+0.25*cos({t}*{}+{})),2))/0.03)",
                    0.3 + 0.3 * k, 0.11 + 0.03 * k, k * 2.1, 0.5, 0.13 + 0.02 * k, k * 1.3
                );
                shade(320, 180, &format!("255*min(1,{}+{}+{}+{})", blob(0.0), blob(1.0), blob(2.0), blob(3.0)), [70, 40, 120], [255, 170, 210])
            }
            VintageTexture => format!(
                "color=c=0xd8c59e:s={w}x{h}:r={n}/{d},noise=alls=16:allf=0,vignette=angle=0.6,setsar=1"
            ),
            Canvas => shade(
                640, 360,
                "255*(0.82+0.07*sin(X*1.7)*sin(Y*1.5)+0.05*sin(X*0.37+Y*0.21))",
                [120, 112, 100], [240, 234, 222],
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_round_trip_and_are_unique() {
        let all: Vec<Generator> = Generator::all().collect();
        for (i, g) in all.iter().enumerate() {
            assert_eq!(Generator::parse(g.slug()), Some(*g));
            assert!(all[i + 1..].iter().all(|o| o.slug() != g.slug()));
        }
    }

    /// Every generator runs in the real ffmpeg (when it is on the PATH).
    #[test]
    fn every_generator_draws_frames() {
        use std::process::{Command, Stdio};
        if Command::new("ffmpeg").arg("-version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_err() {
            return;
        }
        let (w, h) = (320u32, 180u32);
        let mut failed = Vec::new();
        for g in Generator::all() {
            let graph = g.graph(w, h, 10, 1, "(T+3)");
            let out = Command::new("ffmpeg")
                .args(["-v", "error", "-nostdin", "-f", "lavfi", "-t", "0.3", "-i", &graph, "-frames:v", "2", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"])
                .stdin(Stdio::null()).output().expect("ffmpeg runs");
            if out.stdout.len() != (w * h * 3 * 2) as usize {
                failed.push(format!("{}: {} bytes: {}", g.slug(), out.stdout.len(), String::from_utf8_lossy(&out.stderr)));
            }
            if std::env::var("RC_GEN_SPEED").is_ok() {
                let t0 = std::time::Instant::now();
                Command::new("ffmpeg").args(["-v", "error", "-nostdin", "-f", "lavfi", "-t", "2", "-i", &g.graph(1920, 1080, 30, 1, "(T+3)"), "-f", "null", "-"])
                    .stdin(Stdio::null()).status().ok();
                eprintln!("speed {}: {:.1} fps at 1080p", g.slug(), 60.0 / t0.elapsed().as_secs_f64());
            }
            if let Ok(dir) = std::env::var("RC_GEN_SHEET") {
                Command::new("ffmpeg").args(["-v", "error", "-y", "-nostdin", "-f", "lavfi", "-t", "0.2", "-i", &g.graph(384, 216, 10, 1, "(T+3)"), "-frames:v", "1", &format!("{dir}/{}.png", g.slug())])
                    .stdin(Stdio::null()).status().ok();
            }
        }
        assert!(failed.is_empty(), "{}", failed.join("\n"));
    }
}
