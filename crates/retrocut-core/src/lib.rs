//! AntonCut core: time, the magnetic timeline, formats and the project file.
//!
//! Nothing in here touches the GPU, ffmpeg or the UI, so it can be tested fast
//! and reused by the app, the exporter and the MCP server.

pub mod avatars;
pub mod captions;
pub mod clipboard;
pub mod effects;
pub mod format;
pub mod fusion_fx;
pub mod grade;
pub mod history;
pub mod motion;
pub mod project;
pub mod prompter;
pub mod review;
pub mod script;
pub mod scripts;
pub mod sound;
pub mod takes;
pub mod time;
pub mod timeline;
pub mod titles;
pub mod top10;
pub mod voice_drop;
pub mod ease_keys;
pub mod tracking;
pub mod multicam;
pub mod split_screen;
pub mod shorts;
pub mod beats;
pub mod bring;
pub mod transitions;
pub mod platforms;
pub mod sponsor;
pub mod thumbnail;
pub mod three_ds;
pub mod upload;

pub use captions::{CaptionAnim, CaptionOptions, CaptionRules, CaptionStyle, CustomLook, Word};
pub use clipboard::{Clipboard, CopiedClip};
pub use effects::Effect;
pub use format::Format;
pub use grade::{Grade, Palette};
pub use history::History;
pub use motion::{Ease, Keyframe, Motion, Transform};
pub use project::{MediaItem, Piece, Project, ProjectError};
pub use sound::{auto_youtube_master, balance_music_and_voice, EmotivePreset, Loudness, Mix, Sound};
pub use time::Time;
pub use titles::{Anim, Title, TitleId, TitleLook};
pub use transitions::{Transition, TransitionEdge, TransitionId};
pub use timeline::{Clip, ClipId, Connected, EditError, Group, GroupId, GroupSpan, Marker, MediaId, Span, Timeline};
