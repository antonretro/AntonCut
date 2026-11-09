//! Exact time. Stored as integer "flicks" (1/705,600,000 s), which divide
//! evenly into every common frame rate (24, 25, 30, 60, 23.976, 29.97, 59.94)
//! and audio sample rate, so edits never drift from rounding.

use serde::{Deserialize, Serialize};
use std::ops::{Add, AddAssign, Neg, Sub, SubAssign};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Time(pub i64);

impl Time {
    pub const ZERO: Time = Time(0);
    pub const PER_SEC: i64 = 705_600_000;

    pub fn from_secs(secs: f64) -> Time {
        Time((secs * Self::PER_SEC as f64).round() as i64)
    }

    pub fn secs(self) -> f64 {
        self.0 as f64 / Self::PER_SEC as f64
    }

    /// `frames` at a rational frame rate, e.g. `from_frames(1, 60000, 1001)`.
    pub fn from_frames(frames: i64, fps_num: i64, fps_den: i64) -> Time {
        Time(frames * Self::PER_SEC * fps_den / fps_num)
    }

    /// `mm:ss.cc`, or `h:mm:ss.cc` past an hour.
    pub fn timecode(self) -> String {
        let cs = (self.secs().max(0.0) * 100.0).round() as i64;
        let (h, m, s, c) = (cs / 360_000, cs / 6000 % 60, cs / 100 % 60, cs % 100);
        if h > 0 {
            format!("{h}:{m:02}:{s:02}.{c:02}")
        } else {
            format!("{m:02}:{s:02}.{c:02}")
        }
    }
}

impl Add for Time {
    type Output = Time;
    fn add(self, o: Time) -> Time {
        Time(self.0 + o.0)
    }
}
impl Sub for Time {
    type Output = Time;
    fn sub(self, o: Time) -> Time {
        Time(self.0 - o.0)
    }
}
impl Neg for Time {
    type Output = Time;
    fn neg(self) -> Time {
        Time(-self.0)
    }
}
impl AddAssign for Time {
    fn add_assign(&mut self, o: Time) {
        self.0 += o.0;
    }
}
impl SubAssign for Time {
    fn sub_assign(&mut self, o: Time) {
        self.0 -= o.0;
    }
}
impl std::iter::Sum for Time {
    fn sum<I: Iterator<Item = Time>>(iter: I) -> Time {
        Time(iter.map(|t| t.0).sum())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ntsc_frames_are_exact() {
        // 60000/1001 fps: 60000 frames is exactly 1001 seconds.
        assert_eq!(Time::from_frames(60000, 60000, 1001), Time(1001 * Time::PER_SEC));
    }

    #[test]
    fn timecode_formats() {
        assert_eq!(Time::from_secs(9.1).timecode(), "00:09.10");
        assert_eq!(Time::from_secs(3725.5).timecode(), "1:02:05.50");
    }
}
