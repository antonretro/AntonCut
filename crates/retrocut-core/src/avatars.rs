//! Artwork-backed avatar clips attached to the magnetic storyline.

use crate::time::Time;
use crate::timeline::{ClipId, EditError, Timeline};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Look {
    #[default]
    Anton,
    Arlo,
    Matthew,
    Derek,
    Najeet,
    Jack,
    Pablo,
    StarEyes,
    Kyle,
    KyleAfro,
    Julia,
    Maya,
    Nina,
}

impl Look {
    pub const CHARACTERS: [Self; 9] = [
        Self::Anton,
        Self::Matthew,
        Self::Derek,
        Self::Jack,
        Self::Pablo,
        Self::Kyle,
        Self::Julia,
        Self::Maya,
        Self::Nina,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Anton => "Anton",
            Self::Arlo => "Arlo",
            Self::Matthew => "Matthew",
            Self::Derek => "Derek",
            Self::Najeet => "Najeet",
            Self::Jack => "Jack",
            Self::Pablo => "Pablo",
            Self::StarEyes => "Juan",
            Self::Kyle => "Kyle",
            Self::KyleAfro => "Kyle Afro",
            Self::Julia => "Julia",
            Self::Maya => "Maya",
            Self::Nina => "Nina",
        }
    }

    pub fn family(self) -> Self {
        match self {
            Self::Arlo => Self::Anton,
            Self::Najeet => Self::Derek,
            Self::StarEyes => Self::Pablo,
            Self::KyleAfro => Self::Kyle,
            look => look,
        }
    }

    pub fn styles(self) -> &'static [Self] {
        match self.family() {
            Self::Anton => &[Self::Anton, Self::Arlo],
            Self::Derek => &[Self::Derek, Self::Najeet],
            Self::Pablo => &[Self::Pablo, Self::StarEyes],
            Self::Kyle => &[Self::Kyle, Self::KyleAfro],
            _ => &[],
        }
    }

    pub fn has_eye_styles(self) -> bool {
        self.family() == Self::Anton || !self.uses_artwork()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Eyes {
    #[default]
    Friendly,
    Relaxed,
    CreepyStare,
}

impl Eyes {
    pub const ALL: [Self; 3] = [Self::Friendly, Self::Relaxed, Self::CreepyStare];

    pub fn name(self) -> &'static str {
        match self {
            Self::Friendly => "Friendly",
            Self::Relaxed => "Relaxed",
            Self::CreepyStare => "Creepy Stare",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Design {
    pub face: usize,
    pub hair: usize,
    pub eyes: Eyes,
    pub brows: usize,
    pub nose: usize,
    pub mouth: usize,
    pub accessory: usize,
    pub skin: [u8; 3],
    pub hair_color: [u8; 3],
    pub eye_color: [u8; 3],
    pub shirt: [u8; 3],
    pub mouth_color: [u8; 3],
    pub accessory_color: [u8; 3],
}

impl Default for Design {
    fn default() -> Self {
        Self {
            face: 0,
            hair: 0,
            eyes: Eyes::Friendly,
            brows: 0,
            nose: 0,
            mouth: 0,
            accessory: 0,
            skin: [245, 186, 159],
            hair_color: [82, 55, 44],
            eye_color: [107, 69, 47],
            shirt: [171, 54, 69],
            mouth_color: [102, 42, 44],
            accessory_color: [48, 41, 48],
        }
    }
}

pub const FACE_NAMES: &[&str] = &["Oval", "Round", "Soft square"];
pub const HAIR_NAMES: &[&str] = &[
    "Side sweep",
    "Curly",
    "Long bob",
    "Braids",
    "Short crop",
    "Afro",
    "Straight fringe",
    "Shaved",
];
pub const BROW_NAMES: &[&str] = &["Soft arch", "Straight", "Bold", "None"];
pub const NOSE_NAMES: &[&str] = &["Small", "Button", "Long", "None"];
pub const MOUTH_NAMES: &[&str] = &["Classic", "Soft", "Broad"];
pub const ACCESSORY_NAMES: &[&str] = &[
    "None",
    "Rectangular glasses",
    "Round glasses",
    "Freckles",
    "Hoop earrings",
    "Star glasses",
];

impl Look {
    /// A starting design for the mix-and-match builder, using the look's palette.
    pub fn design(self) -> Design {
        let mut design = Design::default();
        let (face, hair, accessory, skin, hair_color, shirt) = match self {
            Self::Anton => (0, 0, 0, [249, 186, 165], [81, 61, 48], [181, 35, 36]),
            Self::Arlo => (0, 0, 0, [249, 186, 165], [246, 203, 69], [43, 148, 214]),
            Self::Matthew => (1, 6, 0, [238, 197, 158], [81, 61, 45], [244, 241, 95]),
            Self::Derek => (2, 0, 0, [215, 181, 148], [16, 16, 16], [204, 134, 41]),
            Self::Najeet => (2, 0, 0, [215, 181, 148], [16, 16, 16], [38, 128, 118]),
            Self::Jack => (2, 6, 0, [249, 196, 153], [115, 92, 76], [47, 83, 173]),
            Self::Pablo => (1, 1, 0, [212, 134, 118], [15, 15, 15], [232, 177, 94]),
            Self::StarEyes => (1, 1, 5, [212, 134, 118], [15, 15, 15], [232, 177, 94]),
            Self::Kyle => (2, 4, 1, [148, 106, 77], [18, 18, 18], [173, 214, 123]),
            Self::KyleAfro => (2, 5, 1, [91, 47, 36], [14, 14, 14], [173, 214, 123]),
            Self::Julia => (1, 1, 3, [252, 192, 163], [172, 59, 34], [18, 123, 118]),
            Self::Maya => (2, 3, 4, [146, 87, 62], [43, 30, 50], [229, 170, 72]),
            Self::Nina => (0, 2, 2, [227, 174, 138], [49, 47, 79], [140, 89, 165]),
        };
        design.face = face;
        design.hair = hair;
        design.accessory = accessory;
        design.skin = skin;
        design.hair_color = hair_color;
        design.shirt = shirt;
        match self {
            Self::Arlo => design.eye_color = [54, 91, 119],
            Self::Julia => design.eye_color = [56, 123, 89],
            Self::Maya => design.accessory_color = [244, 194, 94],
            Self::Nina => {
                design.eye_color = [79, 89, 130];
                design.accessory_color = [132, 66, 121];
            }
            _ => {}
        }
        design
    }

    pub fn uses_artwork(self) -> bool {
        !matches!(self, Self::Julia | Self::Maya | Self::Nina)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Expression {
    #[default]
    Smile,
    Neutral,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AvatarClip {
    pub id: ClipId,
    pub anchor: ClipId,
    pub offset: Time,
    pub duration: Time,
    pub look: Look,
    pub eyes: Eyes,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom: Option<Design>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_name: Option<String>,
    pub expression: Expression,
    pub speak: bool,
    /// Optional speaking windows, measured from the start of this clip.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub speech_windows: Vec<[Time; 2]>,
    pub position: [f32; 2],
    pub scale: f32,
    pub flip: bool,
}

impl AvatarClip {
    pub fn name(&self) -> &str {
        self.custom_name
            .as_deref()
            .unwrap_or_else(|| self.look.name())
    }
}

impl Timeline {
    pub fn avatar_start(&self, avatar: &AvatarClip) -> Option<Time> {
        self.span_of(avatar.anchor)
            .ok()
            .map(|span| span.start + avatar.offset)
    }

    pub fn add_avatar(&mut self, at: Time, look: Look) -> Result<ClipId, EditError> {
        let duration = self.duration();
        if duration <= Time::ZERO {
            return Err(EditError::NothingThere);
        }
        let at = at
            .max(Time::ZERO)
            .min((duration - Time::from_secs(0.1)).max(Time::ZERO));
        let anchor = self
            .span_at(at)
            .or_else(|| self.spans().pop())
            .ok_or(EditError::NothingThere)?;
        let id = self.fresh_id();
        self.avatars.push(AvatarClip {
            id,
            anchor: anchor.id,
            offset: at - anchor.start,
            duration: Time::from_secs(5.0).min(duration - at),
            look,
            eyes: Eyes::Friendly,
            custom: None,
            custom_name: None,
            expression: Expression::Smile,
            speak: true,
            speech_windows: Vec::new(),
            position: [0.20, 0.80],
            scale: 0.40,
            flip: false,
        });
        Ok(id)
    }

    pub fn update_avatar(&mut self, mut avatar: AvatarClip, at: Time) -> Result<(), EditError> {
        let at = at.max(Time::ZERO);
        let anchor = self
            .span_at(at)
            .or_else(|| self.spans().pop())
            .ok_or(EditError::NothingThere)?;
        let slot = self
            .avatars
            .iter_mut()
            .find(|clip| clip.id == avatar.id)
            .ok_or(EditError::NoSuchClip(avatar.id))?;
        avatar.anchor = anchor.id;
        avatar.offset = at - anchor.start;
        *slot = avatar;
        Ok(())
    }
}
