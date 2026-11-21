//! The Ease button: give chosen keyframes a nice ease in one go, instead of
//! picking a curve on each one. Works on picture keyframes (a clip's Motion)
//! and effect keyframes alike.

use crate::{ClipId, Ease, EditError, Time, Timeline};

/// Two keyframe times closer than this are the same keyframe.
const SAME: f64 = 1e-3;

/// One keyframe: its clip, which effect it belongs to (None: the clip's
/// picture keyframes), and its time from the clip's start.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyRef {
    pub clip: ClipId,
    pub effect: Option<usize>,
    pub at: Time,
}

impl Timeline {
    /// Every keyframe of these clips (picture and effects).
    pub fn keys_of(&self, clips: &[ClipId]) -> Vec<KeyRef> {
        let mut out = Vec::new();
        for &clip in clips {
            if let Some(m) = self.motion(clip) {
                out.extend(m.keys.iter().map(|k| KeyRef { clip, effect: None, at: k.at }));
            }
            if let Some(fx) = self.effects(clip) {
                for (i, e) in fx.iter().enumerate() {
                    out.extend(e.keys.iter().map(|k| KeyRef { clip, effect: Some(i), at: k.at }));
                }
            }
        }
        out
    }

    /// Set the ease of these keyframes (how each one moves on to the next).
    /// Returns how many changed; keyframes that have gone are skipped.
    pub fn ease_keys(&mut self, keys: &[KeyRef], ease: Ease) -> Result<usize, EditError> {
        let mut changed = 0;
        for k in keys {
            let hit = |at: Time| (at - k.at).secs().abs() < SAME;
            match k.effect {
                None => {
                    if let Some(key) = self.motion_mut(k.clip).and_then(|m| m.keys.iter_mut().find(|x| hit(x.at))) {
                        if key.ease != ease {
                            key.ease = ease;
                            changed += 1;
                        }
                    }
                }
                Some(i) => {
                    if let Some(key) = self.effects_mut(k.clip).and_then(|fx| fx.get_mut(i)).and_then(|e| e.keys.iter_mut().find(|x| hit(x.at))) {
                        if key.ease != ease {
                            key.ease = ease;
                            changed += 1;
                        }
                    }
                }
            }
        }
        if changed == 0 && keys.is_empty() {
            return Err(EditError::NothingThere);
        }
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Effect, Transform};

    fn timeline() -> (Timeline, ClipId) {
        let mut t = Timeline::default();
        let id = t.append(1, "clip", Time::ZERO, Time::from_secs(10.0), Time::from_secs(10.0)).unwrap();
        let m = t.motion_mut(id).unwrap();
        m.add_key(Time::ZERO, Transform::default());
        m.add_key(Time::from_secs(2.0), Transform { scale: 2.0, ..Transform::default() });
        let mut e = Effect::new("blur");
        e.set_key(Time::ZERO, 0.0, Ease::Linear);
        e.set_key(Time::from_secs(1.0), 1.0, Ease::Linear);
        t.effects_mut(id).unwrap().push(e);
        (t, id)
    }

    #[test]
    fn the_ease_button_eases_picture_and_effect_keys() {
        let (mut t, id) = timeline();
        let keys = t.keys_of(&[id]);
        assert_eq!(keys.len(), 4);
        assert_eq!(t.ease_keys(&keys, Ease::SMOOTH).unwrap(), 4);
        assert!(t.motion(id).unwrap().keys.iter().all(|k| k.ease == Ease::SMOOTH));
        assert!(t.effects(id).unwrap()[0].keys.iter().all(|k| k.ease == Ease::SMOOTH));
        // Again: nothing more to change.
        assert_eq!(t.ease_keys(&keys, Ease::SMOOTH).unwrap(), 0);
    }

    #[test]
    fn only_the_chosen_keys_change() {
        let (mut t, id) = timeline();
        let one = KeyRef { clip: id, effect: None, at: Time::from_secs(2.0) };
        assert_eq!(t.ease_keys(&[one], Ease::SMOOTH).unwrap(), 1);
        let m = t.motion(id).unwrap();
        assert_ne!(m.keys[0].ease, Ease::SMOOTH);
        assert_eq!(m.keys[1].ease, Ease::SMOOTH);
    }

    #[test]
    fn smooth_is_an_s_curve_named_smooth() {
        assert_eq!(Ease::SMOOTH.name(), "Smooth");
        assert!(Ease::SMOOTH.at(0.25) < 0.15, "slow start");
        assert!((Ease::SMOOTH.at(0.5) - 0.5).abs() < 0.01, "symmetric");
        assert!(Ease::SMOOTH.at(0.75) > 0.85, "soft landing");
    }
}
