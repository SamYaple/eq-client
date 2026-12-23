//! What the spawns in view are doing that a front end shows as motion: each
//! one's latest swing or other one-shot motion the server sent, and the
//! latest cast each one completed, the player's own included. The casts
//! under way are kept only to tell a completion from a stray landing. All
//! are the zone's, so they go with a spawn that leaves and with the zone.
use super::{CastNews, Changes, ClientWorld, Ignored, SpellCatalog};
use crate::combat::{Animation, Damage, DamageOutcome, SPELL_DAMAGE_KIND};
use crate::{PostureState, SpawnKind, SpellUpdate};
use std::time::{Duration, Instant};

/// How long past its duration a cast that nothing ended is still taken to
/// be under way (inferred): its landing or an interruption ends it sooner.
const CAST_MARGIN: Duration = Duration::from_secs(1);

/// How many of a spawn's latest motions are kept: more than come between two
/// frames.
const MOTIONS_KEPT: usize = 8;

/// A one-shot motion of a spawn: one the server sent, or one the client
/// starts itself, such as a flinch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    /// The servers' animation number, such as 5 for a one-handed swing.
    pub action: u16,
    /// How fast to play it, as a multiple of normal; both servers send
    /// normal speed for every swing their code sends.
    pub speed: f32,
    /// Never the same for two motions, so a front end tells a new swing
    /// from the one before it when the two are alike.
    pub count: u64,
}

/// A cast its caster completed: its spell landed while the cast was under
/// way. The official client plays the casting gesture then, once, and
/// nothing during the cast (checked against it, 10-14).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CastDone {
    /// The spell cast.
    pub spell_id: u16,
    /// Never the same for two completions or motions, so a front end tells
    /// a new one from the one before it and which of a swing and a
    /// completion came last.
    pub count: u64,
}

/// A cast under way, as its beginning said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Cast {
    /// The spell being cast.
    pub(super) spell_id: u16,
    /// When it is over if nothing ends it sooner.
    pub(super) until: Instant,
}

impl ClientWorld {
    /// A spawn's one-shot motion, such as a swing, for a spawn in view or
    /// the player.
    pub(super) fn motion_news(&mut self, animation: Animation, changes: &mut Changes) {
        if !self.in_view(animation.spawn_id) {
            changes.ignore(Ignored::ByDesign);
            return;
        }
        self.motion_count = self.motion_count.wrapping_add(1);
        let motions = self.zone.motions.entry(animation.spawn_id).or_default();
        if motions.len() == MOTIONS_KEPT {
            motions.remove(0);
        }
        motions.push(Motion {
            action: animation.action,
            speed: animation.speed,
            count: self.motion_count,
        });
    }

    /// The motion damage gives the spawn it hits, the player included, as
    /// the Titanium program's 0x4a56e3 picks it. A corpse has none.
    /// Inferred: that the types of 243 and up give none on 0 damage, as a
    /// blow gives none.
    pub(super) fn flinch(&mut self, damage: &Damage, spells: &dyn SpellCatalog) {
        let hits = matches!(damage.outcome, DamageOutcome::Hit(amount) if amount > 0);
        let corpse = self
            .zone
            .spawns
            .get(&damage.target_id)
            .is_some_and(|spawn| {
                matches!(
                    spawn.state.kind,
                    SpawnKind::PlayerCorpse | SpawnKind::NpcCorpse
                )
            });
        if !hits || corpse || !crate::generations::dialect(self.generation()).flinches {
            return;
        }
        let action = match damage.kind {
            0..SPELL_DAMAGE_KIND => Some(13),
            SPELL_DAMAGE_KIND => damage
                .spell_id
                .filter(|_| {
                    matches!(
                        self.posture(damage.target_id),
                        None | Some(PostureState::Standing | PostureState::Frozen)
                    )
                })
                .and_then(|spell| spells.target_animation(u32::from(spell)))
                .filter(|action| (1..=78).contains(action)),
            243..=249 => Some(12),
            250 | 251 => Some(15),
            252 | 253 => Some(14),
            _ => None,
        };
        if let Some(action) = action {
            self.play_motion(damage.target_id, action, 1.0);
        }
    }

    /// Plays a one-shot motion the client itself starts, as a received one
    /// plays: an emote's on the player's own model, which Titanium's emote
    /// worker plays at once as it sends it (0x47c08e, read R47b).
    pub fn play_motion(&mut self, spawn_id: u16, action: u16, speed: f32) {
        let mut changes = Changes::default();
        self.motion_news(
            Animation {
                spawn_id,
                action,
                speed,
            },
            &mut changes,
        );
    }

    /// Casts by anyone in view: a beginning starts one, replacing the
    /// caster's last, and an interruption ends it.
    pub(super) fn cast_news(&mut self, update: &SpellUpdate, now: Instant) {
        match *update {
            SpellUpdate::Began {
                caster_id,
                spell_id,
                duration_ms,
            } if self.in_view(caster_id) => {
                let duration = Duration::from_millis(u64::from(duration_ms));
                self.zone.casts.insert(
                    caster_id,
                    Cast {
                        spell_id,
                        until: now + duration + CAST_MARGIN,
                    },
                );
            }
            SpellUpdate::Interrupted { caster_id, .. } => {
                if let Ok(caster_id) = u16::try_from(caster_id) {
                    self.zone.casts.remove(&caster_id);
                }
            }
            _ => (),
        }
    }

    /// The player's own cast also ends where their cast bar's does: a gem's
    /// refresh or the spell's mana ends it, whether the spell landed or not,
    /// completing nothing, since the servers send the same mana change for a
    /// fizzle or an interruption; the landing, which the caster's own client
    /// always gets, comes before it for a cast that completes.
    pub(super) fn own_cast_news(&mut self, own_id: u16, news: Option<CastNews>) {
        if self.casting.cast.is_none()
            && matches!(news, Some(CastNews::Refreshed | CastNews::Ended))
        {
            self.zone.casts.remove(&own_id);
        }
    }

    /// A spell landed: its caster's cast is over, and completed if it was
    /// still under way. The servers send the landing twice for a spell that
    /// takes hold, and once for each target of a group spell; only the
    /// first finds the cast under way. A landing with no cast under way,
    /// such as a proc or a cast whose beginning came before the caster was
    /// in view, completes nothing (inferred).
    pub(super) fn landed(&mut self, caster_id: u16, now: Instant) {
        let Some(cast) = self.zone.casts.remove(&caster_id) else {
            return;
        };
        if now < cast.until {
            self.motion_count = self.motion_count.wrapping_add(1);
            self.zone.completions.insert(
                caster_id,
                CastDone {
                    spell_id: cast.spell_id,
                    count: self.motion_count,
                },
            );
        }
    }

    /// Forgets the casts that ran past their time with nothing to end them.
    pub(super) fn expire_casts(&mut self, now: Instant) {
        self.zone.casts.retain(|_, cast| cast.until > now);
    }

    /// Whether a spawn ID is the player's or a spawn's in view.
    fn in_view(&self, id: u16) -> bool {
        self.is_player(id) || self.zone.spawns.contains_key(&id)
    }
}
