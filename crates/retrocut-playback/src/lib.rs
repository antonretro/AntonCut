//! Preview playback.
//!
//! - [`plan`] flattens the timeline into "what picture and which sounds at
//!   each moment".
//! - [`decode`] reads frames and samples by running ffmpeg and reading its
//!   output. This first version uses pipes; linking ffmpeg directly and
//!   keeping frames on the GPU comes later.
//! - [`Player`] plays a plan. The sound card's clock drives the picture, so
//!   audio and video can't drift apart.

pub mod audio;
pub mod avatars;
pub mod audition;
pub mod capture;
pub mod decode;
pub mod export;
pub mod hw;
mod plan;
mod player;
pub mod quality;
pub mod record;
pub mod still_motion;

pub use plan::{plan, AudioSeg, Blend, Overlay, OverlayBlend, Plan, VideoSeg, VideoSource};
pub use player::{Frame, Player, Wake};

/// Preview frames are scaled down to fit this size. Small (retro) sources are
/// left at their own size and scaled up sharply by the viewer.
pub const PREVIEW_MAX: (u32, u32) = (960, 540);
