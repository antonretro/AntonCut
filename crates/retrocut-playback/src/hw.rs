//! System, CPU, RAM, and GPU hardware detection with automatic best-settings
//! recommendations for playback caching and hardware-accelerated rendering.

use crate::export::Encoder;
use std::sync::OnceLock;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpuInfo {
    pub name: String,
    pub vram_mb: u64,
}

#[derive(Clone, Debug)]
pub struct SystemProfile {
    pub cpu_threads: usize,
    pub ram_mb: u64,
    pub gpus: Vec<GpuInfo>,
    pub available_encoders: Vec<Encoder>,
}

#[derive(Clone, Debug)]
pub struct Recommendation {
    pub encoder: Encoder,
    pub preview_cache_mb: usize,
    pub preview_scale: u32,
    pub decode_threads: usize,
    pub summary: String,
}

static PROFILE: OnceLock<SystemProfile> = OnceLock::new();

/// Probes the current PC once (CPU, RAM, GPU adapters, and FFmpeg encoders)
/// and caches the result.
pub fn system_profile() -> &'static SystemProfile {
    PROFILE.get_or_init(detect)
}

fn detect() -> SystemProfile {
    let cpu_threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let ram_mb = detect_ram_mb();
    let gpus = detect_gpus();
    let available_encoders = detect_encoders();
    SystemProfile { cpu_threads, ram_mb, gpus, available_encoders }
}

impl SystemProfile {
    /// The quickest H.264 encoder here (plays everywhere and uploads anywhere):
    /// the graphics card's when there is one, else the processor's. On an
    /// RTX 3060 Ti a 34 s 1080p video encoded in 20 s on NVENC, 31 s on x264.
    pub fn fastest_h264(&self) -> Encoder {
        [Encoder::Nvenc, Encoder::Qsv, Encoder::Amf].into_iter().find(|e| self.available_encoders.contains(e)).unwrap_or(Encoder::X264)
    }

    /// Picks the fastest, highest-quality encoder and cache budget for this machine.
    pub fn recommend(&self) -> Recommendation {
        let pick = |cand: Encoder| self.available_encoders.contains(&cand).then_some(cand);
        let encoder = pick(Encoder::HevcNvenc)
            .or_else(|| pick(Encoder::Nvenc))
            .or_else(|| pick(Encoder::HevcQsv))
            .or_else(|| pick(Encoder::Qsv))
            .or_else(|| pick(Encoder::HevcAmf))
            .or_else(|| pick(Encoder::Amf))
            .unwrap_or(Encoder::X264);

        let preview_cache_mb = if self.ram_mb >= 32_000 {
            1024
        } else if self.ram_mb >= 16_000 {
            512
        } else {
            256
        };

        let has_dedicated_gpu = self.gpus.iter().any(|g| {
            let n = g.name.to_lowercase();
            n.contains("nvidia") || n.contains("geforce") || n.contains("rtx") || n.contains("radeon rx") || n.contains("arc")
        });
        let preview_scale = if self.cpu_threads >= 8 && (has_dedicated_gpu || self.ram_mb >= 16_000) {
            1
        } else {
            2
        };
        let decode_threads = self.cpu_threads.clamp(2, 16);

        let gpu_label = self
            .gpus
            .first()
            .map(|g| if g.vram_mb > 0 { format!("{} ({:.1} GB VRAM)", g.name, g.vram_mb as f64 / 1024.0) } else { g.name.clone() })
            .unwrap_or_else(|| "Integrated / Unknown GPU".into());
        let summary = format!(
            "{} threads · {:.0} GB RAM · {} -> {} ({} MB preview cache, {} preview)",
            self.cpu_threads,
            self.ram_mb as f64 / 1024.0,
            gpu_label,
            encoder.label(),
            preview_cache_mb,
            if preview_scale == 1 { "Full-res" } else { "Half-res" }
        );

        Recommendation { encoder, preview_cache_mb, preview_scale, decode_threads, summary }
    }
}

#[cfg(windows)]
fn detect_ram_mb() -> u64 {
    #[repr(C)]
    struct MemoryStatusEx {
        dw_length: u32,
        dw_memory_load: u32,
        ull_total_phys: u64,
        ull_avail_phys: u64,
        ull_total_page_file: u64,
        ull_avail_page_file: u64,
        ull_total_virtual: u64,
        ull_avail_virtual: u64,
        ull_avail_extended_virtual: u64,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalMemoryStatusEx(lp_buffer: *mut MemoryStatusEx) -> i32;
    }
    let mut mem = MemoryStatusEx {
        dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
        dw_memory_load: 0,
        ull_total_phys: 0,
        ull_avail_phys: 0,
        ull_total_page_file: 0,
        ull_avail_page_file: 0,
        ull_total_virtual: 0,
        ull_avail_virtual: 0,
        ull_avail_extended_virtual: 0,
    };
    // SAFETY: `mem.dw_length` is initialized to the exact struct size.
    let ok = unsafe { GlobalMemoryStatusEx(&mut mem) };
    if ok != 0 {
        mem.ull_total_phys / (1024 * 1024)
    } else {
        8192
    }
}

#[cfg(not(windows))]
fn detect_ram_mb() -> u64 {
    8192
}

#[cfg(windows)]
fn detect_gpus() -> Vec<GpuInfo> {
    let mut cmd = std::process::Command::new("powershell");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        "Get-CimInstance Win32_VideoController | ForEach-Object { \"$($_.Name)|$($_.AdapterRAM)\" }",
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let Ok(out) = cmd.output() else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let mut gpus = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.splitn(2, '|');
        let name = parts.next().unwrap_or("").trim().to_string();
        let bytes: u64 = parts.next().unwrap_or("0").trim().parse().unwrap_or(0);
        if !name.is_empty() {
            gpus.push(GpuInfo { name, vram_mb: bytes / (1024 * 1024) });
        }
    }
    gpus
}

#[cfg(not(windows))]
fn detect_gpus() -> Vec<GpuInfo> {
    Vec::new()
}

fn detect_encoders() -> Vec<Encoder> {
    let mut out_encoders = vec![Encoder::X264];
    let Ok(out) = retrocut_media::command("ffmpeg").args(["-hide_banner", "-encoders"]).output() else {
        return out_encoders;
    };
    let text = String::from_utf8_lossy(&out.stdout);
    for enc in Encoder::ALL {
        if *enc != Encoder::X264 && text.contains(enc.ffmpeg_name()) {
            out_encoders.push(*enc);
        }
    }
    out_encoders
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recommend_picks_best_available_encoder_and_cache() {
        let prof = SystemProfile {
            cpu_threads: 16,
            ram_mb: 32_768,
            gpus: vec![GpuInfo { name: "NVIDIA GeForce RTX 4070".into(), vram_mb: 12_288 }],
            available_encoders: vec![Encoder::X264, Encoder::Nvenc, Encoder::HevcNvenc],
        };
        let rec = prof.recommend();
        assert_eq!(rec.encoder, Encoder::HevcNvenc);
        assert_eq!(rec.preview_cache_mb, 1024);
        assert_eq!(rec.preview_scale, 1);
        assert_eq!(rec.decode_threads, 16);
    }
}
