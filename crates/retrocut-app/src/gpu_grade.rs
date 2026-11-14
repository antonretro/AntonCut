//! Live GPU grading for the viewer (Look page).
//!
//! While a clip is being graded, the viewer decodes it *without* its grade
//! and this module applies the grade in a wgpu fragment shader on the
//! viewer texture. Moving a slider then only changes a few uniforms: no
//! ffmpeg re-decode, so the picture follows the mouse at the display rate.
//!
//! The shader mirrors the ffmpeg chain in `retrocut_core::grade` (LUT,
//! exposure / white balance / saturation matrix, contrast, colour wheels as
//! ffmpeg's `colorbalance`, tone curves, palette, big pixels, scanlines and
//! vignette). Grades using colour ranges, a power-window mask or grain are
//! left to ffmpeg, as is every export.

use eframe::egui_wgpu::{self, wgpu};
use retrocut_core::grade::{curve_at, wheel_rgb, Grade, Palette};
use retrocut_core::Time;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Whether every part of `g` can be drawn by the shader.
pub fn gpu_ok(g: &Grade) -> bool {
    g.mask.is_none() && g.grain <= 0.0 && g.ranges.iter().flatten().all(|v| v.abs() < 1e-4)
}

/// A parsed `.cube` 3D LUT, as RGBA8 with red changing fastest.
pub struct Lut {
    pub path: PathBuf,
    pub size: u32,
    pub rgba: Vec<u8>,
}

pub fn load_cube(path: &Path) -> Option<Lut> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut size = 0usize;
    let mut vals: Vec<f32> = Vec::new();
    for line in text.lines() {
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        if let Some(r) = l.strip_prefix("LUT_3D_SIZE") {
            size = r.trim().parse().ok()?;
            continue;
        }
        if l.starts_with(|c: char| c.is_ascii_alphabetic()) {
            continue;
        }
        let mut it = l.split_whitespace().filter_map(|t| t.parse::<f32>().ok());
        if let (Some(r), Some(g), Some(b)) = (it.next(), it.next(), it.next()) {
            vals.extend([r, g, b]);
        }
    }
    if !(2..=128).contains(&size) || vals.len() != size * size * size * 3 {
        return None;
    }
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let rgba = vals.chunks(3).flat_map(|c| [q(c[0]), q(c[1]), q(c[2]), 255]).collect();
    Some(Lut { path: path.to_path_buf(), size: size as u32, rgba })
}

/// A decoded viewer frame shared with the GPU.
pub struct GpuFrame {
    pub gen: u64,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// The grade as shader inputs.
#[derive(Clone)]
pub struct Params {
    /// 10 × vec4 uniform block (see `SHADER`).
    pub u: [[f32; 4]; 10],
    /// 256 × RGBA8 curve table, `None` when the curves are straight.
    pub curves: Option<Arc<Vec<u8>>>,
    pub lut: Option<Arc<Lut>>,
}

impl Params {
    pub fn new(g: &Grade, size: (u32, u32), lut: Option<Arc<Lut>>) -> Self {
        let (w, h) = (size.0.max(1), size.1.max(1));
        let m = g.matrix();
        let mut u = [[0.0f32; 4]; 10];
        for i in 0..3 {
            u[i] = [m[i][0], m[i][1], m[i][2], 0.0];
        }
        let (s, mi, hi) = (wheel_rgb(g.shadows), wheel_rgb(g.midtones), wheel_rgb(g.highlights));
        u[3] = [s[0], s[1], s[2], 0.0];
        u[4] = [mi[0], mi[1], mi[2], 0.0];
        u[5] = [hi[0], hi[1], hi[2], 0.0];
        let contrast = if g.contrast.abs() > 1e-4 { (1.0 + g.contrast.clamp(-1.0, 1.0) * 0.6).max(0.05) } else { 1.0 };
        let palette = match g.palette {
            Palette::Full => 0.0,
            Palette::Mono => 1.0,
            Palette::Sepia => 2.0,
            Palette::GameBoy => 3.0,
            Palette::EightBit => 4.0,
        };
        let (scan_a, gap, thick) = if g.scanlines > 0.0 {
            let gap = ((h as f32 / 270.0).round() as u32).max(2);
            (g.scanlines.clamp(0.0, 1.0) * 0.8, gap as f32, (gap / 2).max(1) as f32)
        } else {
            (0.0, 2.0, 1.0)
        };
        let vignette = if g.vignette > 0.0 { 0.15 + g.vignette.clamp(0.0, 1.0) * 0.75 } else { 0.0 };
        u[6] = [contrast, palette, scan_a, vignette];
        u[7] = [w as f32, h as f32, gap, thick];
        let (cols, rows) = if g.pixel_rows > 0 && g.pixel_rows < h {
            let rows = g.pixel_rows;
            (((w as f32 * rows as f32 / h as f32).round() as u32).max(1) as f32, rows as f32)
        } else {
            (0.0, 0.0)
        };
        let curves = (!g.curves.is_straight()).then(|| {
            let mut t = vec![255u8; 256 * 4];
            for x in 0..256 {
                let v = x as f32 / 255.0;
                for (ch, pts) in [&g.curves.red, &g.curves.green, &g.curves.blue].into_iter().enumerate() {
                    let out = curve_at(&g.curves.master, curve_at(pts, v));
                    t[x * 4 + ch] = (out.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                }
            }
            Arc::new(t)
        });
        u[8] = [cols, rows, if lut.is_some() { 1.0 } else { 0.0 }, if curves.is_some() { 1.0 } else { 0.0 }];
        Params { u, curves, lut }
    }

    /// The same maths on the CPU, for the scopes. `px` is the pixel position.
    pub fn apply_cpu(&self, c: [f32; 3], px: [f32; 2]) -> [f32; 3] {
        let u = &self.u;
        let mut c = c;
        if let Some(l) = &self.lut {
            let n = l.size as usize;
            let i = |v: f32| ((v.clamp(0.0, 1.0) * (n - 1) as f32).round() as usize).min(n - 1);
            let k = ((i(c[2]) * n + i(c[1])) * n + i(c[0])) * 4;
            c = [l.rgba[k] as f32 / 255.0, l.rgba[k + 1] as f32 / 255.0, l.rgba[k + 2] as f32 / 255.0];
        }
        let dot = |a: [f32; 4], c: [f32; 3]| a[0] * c[0] + a[1] * c[1] + a[2] * c[2];
        c = [dot(u[0], c), dot(u[1], c), dot(u[2], c)].map(|v| v.clamp(0.0, 1.0));
        c = c.map(|v| ((v - 0.5) * u[6][0] + 0.5).clamp(0.0, 1.0));
        let l = (c[0].max(c[1]).max(c[2]) + c[0].min(c[1]).min(c[2])) * 0.5;
        for ch in 0..3 {
            c[ch] = balance(c[ch], l, u[3][ch], u[4][ch], u[5][ch]);
        }
        if let Some(t) = &self.curves {
            for ch in 0..3 {
                let x = (c[ch].clamp(0.0, 1.0) * 255.0 + 0.5) as usize;
                c[ch] = t[x.min(255) * 4 + ch] as f32 / 255.0;
            }
        }
        let luma = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        match u[6][1] as i32 {
            1 => c = [luma; 3],
            2 => {
                let d = |a: [f32; 3]| (a[0] * c[0] + a[1] * c[1] + a[2] * c[2]).clamp(0.0, 1.0);
                c = [d([0.393, 0.769, 0.189]), d([0.349, 0.686, 0.168]), d([0.272, 0.534, 0.131])];
            }
            3 => {
                let v = luma * 255.0;
                let k = if v < 64.0 { 0 } else if v < 128.0 { 1 } else if v < 192.0 { 2 } else { 3 };
                let (r, g, b) = ([15.0, 48.0, 139.0, 155.0], [56.0, 98.0, 172.0, 188.0], [15.0, 48.0, 15.0, 15.0]);
                c = [r[k] / 255.0, g[k] / 255.0, b[k] / 255.0];
            }
            4 => c = c.map(|v| ((v * 255.0 / 64.0).floor() * 85.0).min(255.0) / 255.0),
            _ => {}
        }
        if u[6][2] > 0.0 && px[1] - (px[1] / u[7][2]).floor() * u[7][2] < u[7][3] {
            c = c.map(|v| v * (1.0 - u[6][2]));
        }
        if u[6][3] > 0.0 {
            let (dx, dy) = (px[0] - u[7][0] * 0.5, px[1] - u[7][1] * 0.5);
            let dmax = (u[7][0] * u[7][0] + u[7][1] * u[7][1]).sqrt() * 0.5;
            let dn = (dx * dx + dy * dy).sqrt() / dmax;
            let f = if dn <= 1.0 { (u[6][3] * dn).cos().powi(4) } else { 0.0 };
            c = c.map(|v| v * f);
        }
        c
    }
}

/// ffmpeg `colorbalance` for one channel (lightness not preserved).
fn balance(v: f32, l: f32, s: f32, m: f32, h: f32) -> f32 {
    let (a, b, sc) = (4.0, 0.333, 0.7);
    let s = s * ((b - l) * a + 0.5).clamp(0.0, 1.0) * sc;
    let m = m * ((l - b) * a + 0.5).clamp(0.0, 1.0) * ((1.0 - l - b) * a + 0.5).clamp(0.0, 1.0) * sc;
    let h = h * ((l + b - 1.0) * a + 0.5).clamp(0.0, 1.0) * sc;
    (v + s + m + h).clamp(0.0, 1.0)
}

const SHADER: &str = r#"
struct U {
    m0: vec4<f32>, m1: vec4<f32>, m2: vec4<f32>,
    sh: vec4<f32>, mi: vec4<f32>, hi: vec4<f32>,
    p0: vec4<f32>, p1: vec4<f32>, p2: vec4<f32>, p3: vec4<f32>,
};
@group(0) @binding(0) var frame_tex: texture_2d<f32>;
@group(0) @binding(1) var frame_smp: sampler;
@group(0) @binding(2) var<uniform> u: U;
@group(0) @binding(3) var lut_tex: texture_3d<f32>;
@group(0) @binding(4) var curve_tex: texture_2d<f32>;
@group(0) @binding(5) var lin_smp: sampler;

struct VOut { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };

@vertex
fn vs(@builtin(vertex_index) i: u32) -> VOut {
    var p = array<vec2<f32>, 6>(vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
                                vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0));
    let uv = p[i];
    var o: VOut;
    o.pos = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    o.uv = uv;
    return o;
}

fn bal(v: f32, l: f32, s: f32, m: f32, h: f32) -> f32 {
    let a = 4.0; let b = 0.333; let sc = 0.7;
    let ss = s * clamp((b - l) * a + 0.5, 0.0, 1.0) * sc;
    let mm = m * clamp((l - b) * a + 0.5, 0.0, 1.0) * clamp((1.0 - l - b) * a + 0.5, 0.0, 1.0) * sc;
    let hh = h * clamp((l + b - 1.0) * a + 0.5, 0.0, 1.0) * sc;
    return clamp(v + ss + mm + hh, 0.0, 1.0);
}

fn curve(v: f32) -> vec4<f32> {
    let x = i32(clamp(v, 0.0, 1.0) * 255.0 + 0.5);
    return textureLoad(curve_tex, vec2<i32>(x, 0), 0);
}

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

@fragment
fn fs(in: VOut) -> @location(0) vec4<f32> {
    var uv = in.uv;
    if (u.p2.x > 0.0) {
        uv = (floor(uv * u.p2.xy) + vec2<f32>(0.5)) / u.p2.xy;
    }
    var c = textureSampleLevel(frame_tex, frame_smp, uv, 0.0).rgb;
    let n = f32(textureDimensions(lut_tex).x);
    let lc = textureSampleLevel(lut_tex, lin_smp, clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)) * ((n - 1.0) / n) + vec3<f32>(0.5 / n), 0.0).rgb;
    if (u.p2.z > 0.5) { c = lc; }
    c = clamp(vec3<f32>(dot(u.m0.xyz, c), dot(u.m1.xyz, c), dot(u.m2.xyz, c)), vec3<f32>(0.0), vec3<f32>(1.0));
    c = clamp((c - vec3<f32>(0.5)) * u.p0.x + vec3<f32>(0.5), vec3<f32>(0.0), vec3<f32>(1.0));
    let l = (max(c.r, max(c.g, c.b)) + min(c.r, min(c.g, c.b))) * 0.5;
    c = vec3<f32>(bal(c.r, l, u.sh.x, u.mi.x, u.hi.x), bal(c.g, l, u.sh.y, u.mi.y, u.hi.y), bal(c.b, l, u.sh.z, u.mi.z, u.hi.z));
    if (u.p2.w > 0.5) {
        c = vec3<f32>(curve(c.r).r, curve(c.g).g, curve(c.b).b);
    }
    let pal = i32(u.p0.y + 0.5);
    let luma = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
    if (pal == 1) {
        c = vec3<f32>(luma);
    } else if (pal == 2) {
        c = clamp(vec3<f32>(dot(c, vec3<f32>(0.393, 0.769, 0.189)), dot(c, vec3<f32>(0.349, 0.686, 0.168)), dot(c, vec3<f32>(0.272, 0.534, 0.131))), vec3<f32>(0.0), vec3<f32>(1.0));
    } else if (pal == 3) {
        let v = luma * 255.0;
        if (v < 64.0) { c = vec3<f32>(15.0, 56.0, 15.0); }
        else if (v < 128.0) { c = vec3<f32>(48.0, 98.0, 48.0); }
        else if (v < 192.0) { c = vec3<f32>(139.0, 172.0, 15.0); }
        else { c = vec3<f32>(155.0, 188.0, 15.0); }
        c = c / 255.0;
    } else if (pal == 4) {
        c = min(floor(c * 255.0 / 64.0) * 85.0, vec3<f32>(255.0)) / 255.0;
    }
    let px = in.uv * u.p1.xy;
    if (u.p0.z > 0.0) {
        if (px.y - floor(px.y / u.p1.z) * u.p1.z < u.p1.w) { c = c * (1.0 - u.p0.z); }
    }
    if (u.p0.w > 0.0) {
        let d = px - u.p1.xy * 0.5;
        let dn = length(d) / length(u.p1.xy * 0.5);
        var f = 0.0;
        if (dn <= 1.0) { let k = cos(u.p0.w * dn); f = k * k * k * k; }
        c = c * f;
    }
    if (u.p3.x > 0.5) { c = to_linear(c); }
    return vec4<f32>(c, 1.0);
}
"#;

/// GPU objects, kept in egui-wgpu's callback resources.
struct Gpu {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    ubuf: wgpu::Buffer,
    linear: wgpu::Sampler,
    nearest: wgpu::Sampler,
    dummy_lut: wgpu::Texture,
    curve_tex: wgpu::Texture,
    curve_cache: Vec<u8>,
    frame: Option<(u64, wgpu::Texture, u32, u32)>,
    lut: Option<(PathBuf, wgpu::Texture)>,
    bind: Option<wgpu::BindGroup>,
    srgb: bool,
}

fn identity_curve() -> Vec<u8> {
    (0..256u32).flat_map(|x| [x as u8, x as u8, x as u8, 255]).collect()
}

fn tex(device: &wgpu::Device, label: &str, size: wgpu::Extent3d, dim: wgpu::TextureDimension) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: dim,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

fn write(queue: &wgpu::Queue, t: &wgpu::Texture, data: &[u8], w: u32, h: u32, d: u32) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo { texture: t, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        data,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * w), rows_per_image: Some(h) },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: d },
    );
}

/// Build the pipeline once at start-up. Returns false without a wgpu renderer.
pub fn install(rs: &egui_wgpu::RenderState) -> bool {
    let device = &rs.device;
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("antoncut-live-grade"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let frag_tex = |binding, dim| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: dim, multisampled: false },
        count: None,
    };
    let frag_smp = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    };
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("antoncut-live-grade"),
        entries: &[
            frag_tex(0, wgpu::TextureViewDimension::D2),
            frag_smp(1),
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            },
            frag_tex(3, wgpu::TextureViewDimension::D3),
            frag_tex(4, wgpu::TextureViewDimension::D2),
            frag_smp(5),
        ],
    });
    let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("antoncut-live-grade"),
        bind_group_layouts: &[&layout],
        push_constant_ranges: &[],
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("antoncut-live-grade"),
        layout: Some(&pl),
        vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format: rs.target_format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    });
    let ubuf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("antoncut-live-grade"),
        size: 160,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let sampler = |f| {
        device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: f,
            min_filter: f,
            ..Default::default()
        })
    };
    let dummy_lut = tex(device, "lut-identity", wgpu::Extent3d { width: 2, height: 2, depth_or_array_layers: 2 }, wgpu::TextureDimension::D3);
    let ident: Vec<u8> = (0..8u32).flat_map(|i| [((i & 1) * 255) as u8, (((i >> 1) & 1) * 255) as u8, (((i >> 2) & 1) * 255) as u8, 255]).collect();
    write(&rs.queue, &dummy_lut, &ident, 2, 2, 2);
    let curve_tex = tex(device, "curves", wgpu::Extent3d { width: 256, height: 1, depth_or_array_layers: 1 }, wgpu::TextureDimension::D2);
    let curve_cache = identity_curve();
    write(&rs.queue, &curve_tex, &curve_cache, 256, 1, 1);
    let gpu = Gpu {
        pipeline,
        layout,
        ubuf,
        linear: sampler(wgpu::FilterMode::Linear),
        nearest: sampler(wgpu::FilterMode::Nearest),
        dummy_lut,
        curve_tex,
        curve_cache,
        frame: None,
        lut: None,
        bind: None,
        srgb: rs.target_format.is_srgb(),
    };
    rs.renderer.write().callback_resources.insert(gpu);
    true
}

/// One viewer draw: the frame and the grade to put on it.
pub struct Callback {
    pub frame: Arc<GpuFrame>,
    pub params: Params,
}

impl egui_wgpu::CallbackTrait for Callback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &egui_wgpu::ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        res: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(g) = res.get_mut::<Gpu>() else { return Vec::new() };
        let f = &self.frame;
        if f.width == 0 || f.height == 0 || f.rgba.len() < (f.width * f.height * 4) as usize {
            return Vec::new();
        }
        if g.frame.as_ref().map(|x| x.0) != Some(f.gen) {
            let same_size = g.frame.as_ref().is_some_and(|x| x.2 == f.width && x.3 == f.height);
            if !same_size {
                let t = tex(device, "viewer-live", wgpu::Extent3d { width: f.width, height: f.height, depth_or_array_layers: 1 }, wgpu::TextureDimension::D2);
                g.frame = Some((f.gen, t, f.width, f.height));
                g.bind = None;
            }
            if let Some(x) = g.frame.as_mut() {
                x.0 = f.gen;
                write(queue, &x.1, &f.rgba, f.width, f.height, 1);
            }
        }
        let want = self.params.lut.as_ref().map(|l| l.path.clone());
        if g.lut.as_ref().map(|l| &l.0) != want.as_ref() {
            g.lut = self.params.lut.as_ref().map(|l| {
                let t = tex(device, "lut", wgpu::Extent3d { width: l.size, height: l.size, depth_or_array_layers: l.size }, wgpu::TextureDimension::D3);
                write(queue, &t, &l.rgba, l.size, l.size, l.size);
                (l.path.clone(), t)
            });
            g.bind = None;
        }
        let ident;
        let curves: &Vec<u8> = match &self.params.curves {
            Some(c) => c,
            None => {
                ident = identity_curve();
                &ident
            }
        };
        if &g.curve_cache != curves {
            write(queue, &g.curve_tex, curves, 256, 1, 1);
            g.curve_cache = curves.clone();
        }
        let mut u = self.params.u;
        u[9][0] = if g.srgb { 1.0 } else { 0.0 };
        let bytes: Vec<u8> = u.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
        queue.write_buffer(&g.ubuf, 0, &bytes);
        if g.bind.is_none() {
            let Some((_, ft, fw, _)) = &g.frame else { return Vec::new() };
            let fv = ft.create_view(&Default::default());
            let lv = g.lut.as_ref().map_or(&g.dummy_lut, |l| &l.1).create_view(&Default::default());
            let cv = g.curve_tex.create_view(&Default::default());
            let smp = if *fw < 640 { &g.nearest } else { &g.linear };
            g.bind = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("antoncut-live-grade"),
                layout: &g.layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&fv) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(smp) },
                    wgpu::BindGroupEntry { binding: 2, resource: g.ubuf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&lv) },
                    wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&cv) },
                    wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::Sampler(&g.linear) },
                ],
            }));
        }
        Vec::new()
    }

    fn paint(&self, _info: eframe::egui::PaintCallbackInfo, rp: &mut wgpu::RenderPass<'static>, res: &egui_wgpu::CallbackResources) {
        let Some(g) = res.get::<Gpu>() else { return };
        let Some(b) = &g.bind else { return };
        rp.set_pipeline(&g.pipeline);
        rp.set_bind_group(0, b, &[]);
        rp.draw(0..6, 0..1);
    }
}

/// The app's side: the latest frame, LUT cache and the on/off switch.
#[derive(Default)]
pub struct Live {
    /// The wgpu pipeline is installed.
    pub ready: bool,
    /// Turned off by the user (falls back to ffmpeg grading).
    pub off: bool,
    pub frame: Option<Arc<GpuFrame>>,
    /// Timeline time of `frame`.
    pub frame_time: Time,
    gen: u64,
    luts: HashMap<PathBuf, Option<Arc<Lut>>>,
}

impl Live {
    pub fn set_frame(&mut self, time: Time, width: u32, height: u32, rgba: &[u8]) {
        self.gen += 1;
        self.frame_time = time;
        self.frame = Some(Arc::new(GpuFrame { gen: self.gen, width, height, rgba: rgba.to_vec() }));
    }

    /// The LUT for a grade, read once per file. `Err` when it can't be read
    /// (then the grade is left to ffmpeg).
    pub fn lut(&mut self, g: &Grade) -> Result<Option<Arc<Lut>>, ()> {
        let Some(path) = &g.lut else { return Ok(None) };
        let e = self.luts.entry(path.clone()).or_insert_with(|| load_cube(path).map(Arc::new));
        e.clone().map(Some).ok_or(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(g: &Grade, c: [f32; 3]) -> [f32; 3] {
        Params::new(g, (1920, 1080), None).apply_cpu(c, [960.0, 541.0])
    }

    #[test]
    fn a_neutral_grade_changes_nothing() {
        let out = run(&Grade::default(), [0.2, 0.5, 0.9]);
        for (a, b) in out.iter().zip([0.2, 0.5, 0.9]) {
            assert!((a - b).abs() < 1e-5, "{out:?}");
        }
    }

    #[test]
    fn saturation_minus_one_is_grey_and_exposure_brightens() {
        let g = Grade { saturation: -1.0, ..Grade::default() };
        let out = run(&g, [0.9, 0.1, 0.3]);
        assert!((out[0] - out[1]).abs() < 1e-5 && (out[1] - out[2]).abs() < 1e-5);
        let up = run(&Grade { exposure: 1.0, ..Grade::default() }, [0.2, 0.2, 0.2]);
        assert!((up[0] - 0.4).abs() < 1e-4);
    }

    #[test]
    fn masks_ranges_and_grain_are_left_to_ffmpeg() {
        assert!(gpu_ok(&Grade { exposure: 0.5, vignette: 0.3, ..Grade::default() }));
        assert!(!gpu_ok(&Grade { grain: 0.2, ..Grade::default() }));
        let mut g = Grade::default();
        g.ranges[0][0] = 0.3;
        assert!(!gpu_ok(&g));
    }

    #[test]
    fn cube_files_are_read() {
        let dir = std::env::temp_dir().join("antoncut-lut-test.cube");
        let mut s = String::from("TITLE \"t\"\nLUT_3D_SIZE 2\n");
        for b in 0..2 {
            for g in 0..2 {
                for r in 0..2 {
                    s += &format!("{r} {g} {b}\n");
                }
            }
        }
        std::fs::write(&dir, s).unwrap();
        let l = load_cube(&dir).unwrap();
        assert_eq!(l.size, 2);
        assert_eq!(&l.rgba[4..8], &[255, 0, 0, 255]);
        let _ = std::fs::remove_file(dir);
    }
}
