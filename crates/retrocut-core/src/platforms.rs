//! What each app takes for a tall video: shape, longest length, biggest
//! file, and a note. Checked against several 2026 spec guides on
//! 2026-11-23; the apps change these often, so the Export page says to
//! check before a big upload. A Short made in AntonCut (1080×1920, under a
//! minute, a few hundred MB at most) fits all of them.

pub struct Platform {
    pub name: &'static str,
    pub shape: &'static str,
    /// Longest video, in seconds.
    pub max_secs: u32,
    pub max_size: &'static str,
    pub note: &'static str,
}

pub const PLATFORMS: [Platform; 4] = [
    Platform { name: "YouTube Shorts", shape: "9:16, 1080×1920", max_secs: 180, max_size: "no Shorts limit (YouTube: 256 GB)", note: "Up to 3 minutes since Oct 2024." },
    Platform { name: "TikTok", shape: "9:16, 1080×1920", max_secs: 600, max_size: "about 287 MB from a phone, 4 GB on the web", note: "10 minutes in the app; longer uploads on the web." },
    Platform { name: "Instagram Reels", shape: "9:16, 1080×1920", max_secs: 180, max_size: "about 1 GB (reports vary)", note: "Keep it under 3 minutes to be a Reel; limits differ between reports." },
    Platform { name: "X (Twitter)", shape: "16:9, 1:1 or 9:16", max_secs: 140, max_size: "512 MB", note: "2 min 20 s without Premium; Premium allows far longer and bigger." },
];

/// The apps a video of `secs` is too long for.
pub fn too_long_for(secs: f64) -> Vec<&'static str> {
    PLATFORMS.iter().filter(|p| secs > p.max_secs as f64).map(|p| p.name).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths() {
        assert!(too_long_for(58.0).is_empty());
        assert_eq!(too_long_for(150.0), ["X (Twitter)"]);
        assert_eq!(too_long_for(200.0).len(), 3);
    }
}
