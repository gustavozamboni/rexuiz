//! Health, armour, damage and respawn, ported from Rexuiz's QuakeC with
//! the default cvars of `1vs1/cfg/player.in`:
//!
//! - `player_damage` (`server/player.qc`): armour takes
//!   `g_balance_armor_blockpercent` of the damage, health the rest, and
//!   health stops regenerating for `g_balance_pause_health_regen` seconds;
//! - `player_regen` and `player_calc_rot_regen`: health and armour move
//!   towards their stable values;
//! - `world_creature_frame` (`server/world.qc`): lava, slime, drowning and
//!   fall damage;
//! - `trigger_hurt_touch` (`server/trigger.qc`): at most one hit per
//!   `g_trigger_hurt_interval`;
//! - `g_forced_respawn 1` with `g_respawn_delay 2`;
//! - `player_corpse_damage` (`server/player.qc`): a corpse ignores 5 of
//!   each hit (at least 1 gets through) and is gibbed at
//!   `g_player_corpse_health_limit` (-75); falling, it is hurt from
//!   `g_balance_falldamage_deadminspeed` (150 units/s) with no maximum.
//!   It fades `g_player_corpse_fade_time` (15 s) after death.
//!
//! Not ported: lava's fire damage (`fire_add_damage`), the spawn shield
//! (`g_spawnshieldtime 0` by default), death messages and the
//! per-mode overrides (`ca_`, `lms_`…). Everything here works on its own
//! clock, advanced by [`Health::frame`], so it can be tested without a map.

use crate::player::{Player, WATER_NONE, WATER_SUBMERGED};
use rexuiz_assets::collision::{CONTENTS_LAVA, CONTENTS_SLIME};

/// The cvars, with their `1vs1/cfg` defaults.
#[derive(Debug, Clone, Copy)]
pub struct Params {
    /// `g_balance_health_start`, `g_balance_armor_start`.
    pub start_health: f32,
    pub start_armor: f32,
    /// `g_balance_health_regen`: fraction of the gap to
    /// `g_balance_health_regenstable` regained per second.
    pub health_regen: f32,
    pub health_regen_stable: f32,
    /// `g_balance_health_rot` towards `g_balance_health_rotstable`.
    pub health_rot: f32,
    pub health_rot_stable: f32,
    pub armor_regen: f32,
    pub armor_regen_stable: f32,
    pub armor_rot: f32,
    pub armor_rot_stable: f32,
    /// `g_balance_health_limit`, `g_balance_armor_limit`.
    pub health_limit: f32,
    pub armor_limit: f32,
    /// `g_balance_pause_health_regen`: seconds without regeneration after
    /// damage.
    pub pause_regen: f32,
    /// `g_balance_pause_health_rot_spawn`, `g_balance_pause_armor_rot_spawn`:
    /// seconds without rot after spawning.
    pub pause_health_rot_spawn: f32,
    pub pause_armor_rot_spawn: f32,
    /// `g_balance_armor_blockpercent`.
    pub armor_block: f32,
    /// `g_lava_damage_factor`: lava damage per tenth of a second and per
    /// water level. Slime does 2.
    pub lava_damage: f32,
    /// `g_balance_falldamage_minspeed`, `_factor`, `_maxdamage`.
    pub fall_min_speed: f32,
    pub fall_factor: f32,
    pub fall_max_damage: f32,
    /// `g_balance_falldamage_deadminspeed`.
    pub fall_dead_min_speed: f32,
    /// `g_maxpushtime`: how long the world's damage counts as done by
    /// the player who last hurt you (`pusher`).
    pub max_push_time: f32,
    /// `g_player_corpse_health_limit`, `g_player_corpse_fade_time`.
    pub corpse_health_limit: f32,
    pub corpse_fade_time: f32,
    /// `g_balance_pause_health_rot`, `g_balance_pause_armor_rot`: seconds
    /// without rot after picking up health or armour.
    pub pause_health_rot: f32,
    pub pause_armor_rot: f32,
    /// `g_trigger_hurt_interval`.
    pub hurt_interval: f32,
    /// `g_respawn_delay`.
    pub respawn_delay: f32,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            start_health: 150.0,
            start_armor: 0.0,
            health_regen: 0.1,
            health_regen_stable: 100.0,
            health_rot: 0.1,
            health_rot_stable: 100.0,
            armor_regen: 0.0,
            armor_regen_stable: 100.0,
            armor_rot: 0.1,
            armor_rot_stable: 100.0,
            health_limit: 999.0,
            armor_limit: 999.0,
            pause_regen: 5.0,
            pause_health_rot_spawn: 10.0,
            pause_armor_rot_spawn: 10.0,
            armor_block: 0.6,
            lava_damage: 4.0,
            fall_min_speed: 1000.0,
            fall_factor: 0.05,
            fall_max_damage: 50.0,
            fall_dead_min_speed: 150.0,
            max_push_time: 8.0,
            corpse_health_limit: -75.0,
            corpse_fade_time: 15.0,
            pause_health_rot: 5.0,
            pause_armor_rot: 5.0,
            hurt_interval: 1.0,
            respawn_delay: 2.0,
        }
    }
}

/// Seconds of air under water (`air_finished = time + 12`).
const AIR_TIME: f32 = 12.0;
/// Slime damage per tenth of a second and per water level.
const SLIME_DAMAGE: f32 = 2.0;
/// Drowning: 5 damage every half second.
const DROWN_DAMAGE: f32 = 5.0;
const DROWN_INTERVAL: f32 = 0.5;

/// What took the health, for the window title.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    HurtTrigger,
    Crushed,
    Lava,
    Slime,
    Drowned,
    Fall,
    Rot,
    /// Hit by someone else's shot.
    Shot,
    /// Your own splash damage.
    OwnShot,
    /// Your own laser (laser jumps): no pain sound unless low on health.
    OwnLaser,
}

/// The player's voice (`playersound_*` of `server/player/sound.qh`), for
/// the sound system: pain by the health left, death, or drowning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Voice {
    Pain25,
    Pain50,
    Pain75,
    Pain100,
    Death,
    Drown,
}

impl Voice {
    /// The name in a `.sounds` file.
    pub fn key(self) -> &'static str {
        match self {
            Voice::Pain25 => "pain25",
            Voice::Pain50 => "pain50",
            Voice::Pain75 => "pain75",
            Voice::Pain100 => "pain100",
            Voice::Death => "death",
            Voice::Drown => "drown",
        }
    }
}

/// `2 * g_balance_laser_primary_damage * g_balance_selfdamagepercent +
/// 1`: below this health your own laser hurts with a pain sound, "as long
/// as you aren't REALLY low on health and would die of the next two".
const LASER_JUMP_QUIET_ABOVE: f32 = 2.0 * 35.0 * 0.6 + 1.0;
/// `pain_finished`: no new pain sound within this many seconds.
const PAIN_SOUND_INTERVAL: f32 = 0.5;

#[derive(Debug, Clone)]
pub struct Health {
    pub health: f32,
    pub armor: f32,
    /// Seconds since this life started.
    time: f32,
    pause_regen_until: f32,
    pause_rot_health_until: f32,
    pause_rot_armor_until: f32,
    /// Next liquid damage tick (`dmgtime`), while in a liquid.
    liquid_tick: Option<f32>,
    air_until: f32,
    drown_pain_until: f32,
    hurt_until: f32,
    /// Speed after the previous frame (`oldvelocity`), for fall damage.
    old_speed: f32,
    /// Held by a latched grappling hook: falls do not hurt
    /// (`hook_damage_mods_set`).
    pub hooked: bool,
    /// Time of death and its cause, once dead.
    pub death: Option<(f32, Cause)>,
    /// The corpse was blown apart.
    pub gibbed: bool,
    /// No pain sound before then (`pain_finished`).
    pain_until: f32,
    /// Voice sounds since [`Health::take_voices`].
    voices: Vec<Voice>,
    /// `pushltime`: until then the world's damage is the pusher's (see
    /// [`Health::pushed`]); 0 when none.
    push_until: f32,
    /// The damage that killed was credited to the pusher.
    pub pushed_to_death: bool,
}

impl Health {
    /// A fresh life (`player_put_client`).
    pub fn spawn(p: &Params) -> Self {
        Self {
            health: p.start_health,
            armor: p.start_armor,
            time: 0.0,
            pause_regen_until: 0.0,
            pause_rot_health_until: p.pause_health_rot_spawn,
            pause_rot_armor_until: p.pause_armor_rot_spawn,
            liquid_tick: None,
            air_until: AIR_TIME,
            drown_pain_until: 0.0,
            // The game clock is past 0 at the first touch.
            hurt_until: f32::NEG_INFINITY,
            old_speed: 0.0,
            hooked: false,
            death: None,
            gibbed: false,
            // The game clock is past 0 at the first hit.
            pain_until: f32::NEG_INFINITY,
            voices: Vec::new(),
            push_until: 0.0,
            pushed_to_death: false,
        }
    }

    pub fn is_dead(&self) -> bool {
        self.death.is_some()
    }

    /// Whether `g_forced_respawn` brings the player back now.
    pub fn respawn_due(&self, p: &Params) -> bool {
        self.death.is_some_and(|(at, _)| self.time >= at + p.respawn_delay)
    }

    /// Whether the corpse has faded (`g_player_corpse_fade_time` after
    /// death).
    pub fn fade_due(&self, p: &Params) -> bool {
        self.death.is_some_and(|(at, _)| self.time >= at + p.corpse_fade_time)
    }

    /// `player_corpse_damage`: a hit on the corpse. Returns whether this
    /// hit gibbed it.
    pub fn corpse_damage(&mut self, amount: f32, p: &Params) -> bool {
        if !self.is_dead() || self.gibbed {
            return false;
        }
        self.health -= (amount - 5.0).max(1.0);
        self.gibbed = self.health <= p.corpse_health_limit;
        self.gibbed
    }

    /// Seconds until the respawn, while dead.
    pub fn respawn_in(&self, p: &Params) -> Option<f32> {
        self.death.map(|(at, _)| (at + p.respawn_delay - self.time).max(0.0))
    }

    /// `player_damage`: armour absorbs its share, the rest comes off the
    /// health, and below 1 the player dies. Damage to a dead player is
    /// ignored (its corpse would gib).
    /// `player_damage` by another player (`attacker.classname ==
    /// "player"`): they become the pusher for `g_maxpushtime`. Call it
    /// before [`Health::damage`] for their hit.
    pub fn pushed(&mut self, p: &Params) {
        self.push_until = self.time + p.max_push_time;
    }

    /// `player_damage`'s health and armour: `armor_block` of the damage
    /// goes to the armour while it lasts. The world's damage (falls,
    /// liquids, drowning, crushing, hurt triggers) within the push time
    /// counts as the pusher's and keeps that time at least 0.6 s ahead;
    /// later, it ends it. Your own damage leaves it ("may be an attempt
    /// to escape a lava pit"). Returns the armour's and the health's
    /// shares (`save`, `take`), both 0 for the dead.
    pub fn damage(&mut self, amount: f32, cause: Cause, p: &Params) -> (f32, f32) {
        if self.is_dead() || amount <= 0.0 {
            return (0.0, 0.0);
        }
        let from_world = !matches!(cause, Cause::Shot | Cause::OwnShot | Cause::OwnLaser | Cause::Rot);
        let mut credited = false;
        if from_world {
            if self.time < self.push_until {
                credited = true;
                self.push_until = self.push_until.max(self.time + 0.6);
            } else {
                self.push_until = 0.0;
            }
        }
        let save = (amount * p.armor_block).clamp(0.0, self.armor.max(0.0));
        let take = (amount - save).clamp(0.0, amount);
        self.armor -= save;
        self.health -= take;
        self.pause_regen_until = self.pause_regen_until.max(self.time + p.pause_regen);
        // The pain sound, by the health left, at most every 0.5 s.
        if self.time > self.pain_until {
            self.pain_until = self.time + PAIN_SOUND_INTERVAL;
            if cause != Cause::OwnLaser || self.health < LASER_JUMP_QUIET_ABOVE {
                let voice = match self.health {
                    h if h > 75.0 => Some(Voice::Pain100),
                    h if h > 50.0 => Some(Voice::Pain75),
                    h if h > 25.0 => Some(Voice::Pain50),
                    h if h > 1.0 => Some(Voice::Pain25),
                    _ => None,
                };
                self.voices.extend(voice);
            }
        }
        if self.health < 1.0 {
            self.pushed_to_death = credited;
            self.die(cause);
            // `player_die` calls the corpse damage "just in case it wants
            // to gib": 1 more point off, gibbed at the limit.
            self.corpse_damage(0.0, p);
        }
        (save, take)
    }

    /// `player_die` with `g_player_death_sound 1`: the drowning or death
    /// sound.
    fn die(&mut self, cause: Cause) {
        self.death = Some((self.time, cause));
        self.voices.push(if cause == Cause::Drowned { Voice::Drown } else { Voice::Death });
    }

    /// The voice sounds since the last call.
    pub fn take_voices(&mut self) -> Vec<Voice> {
        std::mem::take(&mut self.voices)
    }

    /// The health and armour part of `item_give_to`: add `amount` up to
    /// `max` when below it, and pause the rot. Returns whether anything was
    /// taken.
    pub fn heal(&mut self, amount: f32, max: f32, armor: bool, p: &Params) -> bool {
        if self.is_dead() || amount <= 0.0 {
            return false;
        }
        let (value, pause, until) = if armor {
            (&mut self.armor, p.pause_armor_rot, &mut self.pause_rot_armor_until)
        } else {
            (&mut self.health, p.pause_health_rot, &mut self.pause_rot_health_until)
        };
        if *value >= max {
            return false;
        }
        *value = (*value + amount).min(max);
        *until = until.max(self.time + pause);
        true
    }

    /// `trigger_hurt_touch`: `dmg` unless another hurt trigger hit less
    /// than `g_trigger_hurt_interval` ago.
    pub fn hurt_trigger(&mut self, dmg: f32, p: &Params) {
        if self.hurt_until < self.time {
            self.hurt_until = self.time + p.hurt_interval;
            self.damage(dmg, Cause::HurtTrigger, p);
        }
    }

    /// Advance by `dt` after the player moved: liquids, drowning and fall
    /// damage (`world_creature_frame`), then regeneration and rot
    /// (`player_regen`).
    pub fn frame(&mut self, dt: f32, player: &Player, p: &Params) {
        self.time += dt;
        let level = f32::from(player.water_level);
        if player.water_level != WATER_NONE {
            if player.water_level != WATER_SUBMERGED {
                self.air_until = self.time + AIR_TIME;
            } else if self.air_until < self.time && self.drown_pain_until < self.time {
                self.drown_pain_until = self.time + DROWN_INTERVAL;
                self.damage(DROWN_DAMAGE, Cause::Drowned, p);
            }
            // Entering a liquid hurts at once, then every tenth of a second.
            let tick = self.liquid_tick.unwrap_or(self.time - 0.1);
            self.liquid_tick = Some(tick);
            if tick < self.time {
                self.liquid_tick = Some(tick + 0.1);
                if player.water_type & CONTENTS_LAVA != 0 {
                    self.damage(p.lava_damage * level, Cause::Lava, p);
                } else if player.water_type & CONTENTS_SLIME != 0 {
                    self.damage(SLIME_DAMAGE * level, Cause::Slime, p);
                }
            }
        } else {
            self.liquid_tick = None;
            self.air_until = self.time + AIR_TIME;
        }
        // Falling: only a loss of speed hurts, never a gain.
        let speed = player.velocity.length();
        let lost = self.old_speed - speed;
        if lost > 0.0 && self.is_dead() {
            let dmg = (lost - p.fall_dead_min_speed) * p.fall_factor;
            if dmg > 0.0 {
                self.corpse_damage(dmg, p);
            }
        } else if lost > 0.0 && !self.hooked {
            let dmg = ((lost - p.fall_min_speed) * p.fall_factor).min(p.fall_max_damage);
            if dmg > 0.0 {
                self.damage(dmg, Cause::Fall, p);
            }
        }
        self.old_speed = speed;
        if self.is_dead() {
            return;
        }
        let regen = |until: f32| if self.time > until { dt } else { 0.0 };
        let (regen_time, rot_health_time, rot_armor_time) =
            (regen(self.pause_regen_until), regen(self.pause_rot_health_until), regen(self.pause_rot_armor_until));
        self.health = rot_regen(
            self.health,
            (p.health_regen_stable, p.health_regen, regen_time),
            (p.health_rot_stable, p.health_rot, rot_health_time),
            p.health_limit,
        );
        if self.health < 1.0 {
            self.die(Cause::Rot);
        }
        self.armor = rot_regen(
            self.armor,
            (p.armor_regen_stable, p.armor_regen, regen_time),
            (p.armor_rot_stable, p.armor_rot, rot_armor_time),
            p.armor_limit,
        );
    }
}

/// `player_calc_rot_regen` without the linear terms (both 0 by default):
/// above the rot stable value, decay towards it; below the regen stable
/// value, recover towards it; within 0.25 of the target, snap to it.
/// Each pair is `(stable, factor per second, seconds this frame)`.
fn rot_regen(current: f32, regen: (f32, f32, f32), rot: (f32, f32, f32), limit: f32) -> f32 {
    let (regen_stable, regen_factor, regen_time) = regen;
    let (rot_stable, rot_factor, rot_time) = rot;
    let mut value = current;
    if value > rot_stable {
        if rot_time > 0.0 {
            value = if value < rot_stable + 0.25 {
                rot_stable
            } else {
                rot_stable.max(value + (rot_stable - value) * rot_factor * rot_time)
            };
        }
    } else if value < regen_stable && regen_time > 0.0 {
        value = if value > regen_stable - 0.25 {
            regen_stable
        } else {
            regen_stable.min(value + (regen_stable - value) * regen_factor * regen_time)
        };
    }
    value.min(limit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pain_sounds_follow_the_health_left_at_most_every_half_second() {
        let p = Params::default();
        let mut h = Health::spawn(&p);
        h.damage(10.0, Cause::Shot, &p);
        h.damage(10.0, Cause::Shot, &p);
        assert_eq!(h.take_voices(), [Voice::Pain100]);
        h.time = 1.0;
        // 70 left.
        h.damage(60.0, Cause::Shot, &p);
        assert_eq!(h.take_voices(), [Voice::Pain75]);
        // Laser jumps are quiet above 43 health.
        h.time = 2.0;
        h.health = 100.0;
        h.damage(20.0, Cause::OwnLaser, &p);
        assert!(h.take_voices().is_empty());
        h.time = 3.0;
        h.health = 50.0;
        h.damage(20.0, Cause::OwnLaser, &p);
        assert_eq!(h.take_voices(), [Voice::Pain50]);
        // Dying: the death sound, or the drowning one.
        h.time = 4.0;
        h.damage(500.0, Cause::Shot, &p);
        assert_eq!(h.take_voices(), [Voice::Death]);
        let mut h = Health::spawn(&p);
        h.damage(500.0, Cause::Drowned, &p);
        assert_eq!(h.take_voices(), [Voice::Drown]);
    }
    use crate::player::{WATER_FEET, WATER_SWIMMING};
    use glam::Vec3;
    use rexuiz_assets::collision::CONTENTS_WATER;

    fn run(health: &mut Health, player: &Player, seconds: f32) {
        let dt = 1.0 / 125.0;
        for _ in 0..(seconds / dt).round() as usize {
            health.frame(dt, player, &Params::default());
        }
    }

    fn standing() -> Player {
        Player::new(Vec3::ZERO)
    }

    #[test]
    fn armour_takes_its_share_and_death_comes_below_one() {
        let p = Params::default();
        let mut h = Health::spawn(&p);
        h.armor = 50.0;
        h.damage(100.0, Cause::Fall, &p);
        // 60 % of 100 is 60, but only 50 armour: health takes 50.
        assert_eq!((h.health, h.armor), (100.0, 0.0));
        h.damage(99.5, Cause::Fall, &p);
        assert_eq!(h.death, Some((0.0, Cause::Fall)));
    }

    #[test]
    fn health_rots_after_ten_seconds_and_regenerates_after_damage() {
        let p = Params::default();
        let mut h = Health::spawn(&p);
        run(&mut h, &standing(), 9.9);
        assert_eq!(h.health, 150.0, "no rot during the spawn pause");
        // 10 % of the gap per second: after 10 more seconds about 150 -
        // 50 * (1 - e^-1), within the step error.
        run(&mut h, &standing(), 10.1);
        assert!((h.health - 118.4).abs() < 0.5, "{}", h.health);
        h.damage(60.0, Cause::Fall, &p);
        let hurt = h.health;
        run(&mut h, &standing(), 4.9);
        assert_eq!(h.health, hurt, "no regeneration for 5 seconds");
        run(&mut h, &standing(), 60.0);
        assert_eq!(h.health, 100.0, "regenerates up to 100 and snaps");
    }

    #[test]
    fn hurt_triggers_hit_once_per_interval() {
        let p = Params::default();
        let mut h = Health::spawn(&p);
        for _ in 0..10 {
            h.hurt_trigger(20.0, &p);
        }
        assert_eq!(h.health, 130.0);
        run(&mut h, &standing(), 1.01);
        h.hurt_trigger(20.0, &p);
        assert_eq!(h.health, 110.0);
        h.hurt_trigger(1000.0, &p);
        assert!(!h.is_dead());
        run(&mut h, &standing(), 1.01);
        h.hurt_trigger(1000.0, &p);
        assert!(h.is_dead());
        assert!(!h.respawn_due(&p));
        run(&mut h, &standing(), 1.9);
        assert!(!h.respawn_due(&p));
        run(&mut h, &standing(), 0.11);
        assert!(h.respawn_due(&p));
    }

    #[test]
    fn lava_burns_by_depth_and_water_drowns_after_twelve_seconds() {
        let p = Params::default();
        let mut h = Health::spawn(&p);
        let mut player = standing();
        player.water_level = WATER_FEET;
        player.water_type = CONTENTS_LAVA;
        // One hit on entering, then one per tenth: 4 damage each at feet
        // level, 11 hits in one second.
        run(&mut h, &player, 1.0);
        assert!((h.health - (150.0 - 44.0)).abs() < 4.1, "{}", h.health);

        // From 100, where health neither rots nor regenerates.
        let mut h = Health::spawn(&p);
        h.health = 100.0;
        player.water_type = CONTENTS_WATER;
        player.water_level = WATER_SWIMMING;
        run(&mut h, &player, 20.0);
        assert_eq!(h.health, 100.0, "water is harmless with the head out");
        player.water_level = WATER_SUBMERGED;
        run(&mut h, &player, 11.9);
        assert_eq!(h.health, 100.0, "12 seconds of air");
        run(&mut h, &player, 1.0);
        assert_eq!(h.health, 90.0, "then 5 every half second");
    }

    #[test]
    fn landing_hard_hurts_up_to_fifty() {
        let p = Params::default();
        let mut h = Health::spawn(&p);
        let mut player = standing();
        player.velocity = Vec3::new(0.0, 0.0, -1400.0);
        h.frame(0.008, &player, &p);
        player.velocity = Vec3::ZERO;
        h.frame(0.008, &player, &p);
        // (1400 - 1000) * 0.05 = 20.
        assert!((h.health - 130.0).abs() < 1e-3, "{}", h.health);
        player.velocity = Vec3::new(0.0, 0.0, -3000.0);
        h.frame(0.008, &player, &p);
        player.velocity = Vec3::ZERO;
        h.frame(0.008, &player, &p);
        assert!((h.health - 80.0).abs() < 1e-3, "capped at 50: {}", h.health);
    }

    #[test]
    fn an_overkill_gibs_at_once() {
        let p = Params::default();
        let mut h = Health::spawn(&p);
        (h.health, h.armor) = (100.0, 0.0);
        h.damage(150.0, Cause::Shot, &p);
        // 100 - 150, then 1 more from the corpse damage.
        assert!(h.is_dead() && !h.gibbed && h.health == -51.0);
        let mut h = Health::spawn(&p);
        (h.health, h.armor) = (100.0, 0.0);
        h.damage(174.0, Cause::Shot, &p);
        assert!(h.gibbed, "{}", h.health);
    }

    #[test]
    fn a_corpse_resists_a_little_then_is_gibbed_and_fades() {
        let p = Params::default();
        let mut h = Health::spawn(&p);
        h.damage(150.0, Cause::Shot, &p);
        // 0, and 1 off at death.
        assert!(h.is_dead() && h.health == -1.0);
        // A pellet of 4: at least 1 gets through.
        assert!(!h.corpse_damage(4.0, &p));
        assert_eq!(h.health, -2.0);
        // 105 - 5 = 100: below -75.
        assert!(h.corpse_damage(105.0, &p));
        assert!(h.gibbed);
        assert!(!h.corpse_damage(105.0, &p), "only once");
        // The living are not corpses.
        let mut alive = Health::spawn(&p);
        assert!(!alive.corpse_damage(500.0, &p));
        assert_eq!(alive.health, 150.0);
        run(&mut h, &standing(), 14.9);
        assert!(!h.fade_due(&p));
        run(&mut h, &standing(), 0.11);
        assert!(h.fade_due(&p));
    }

    #[test]
    fn a_falling_corpse_is_hurt_from_150_units_per_second() {
        let p = Params::default();
        let mut h = Health::spawn(&p);
        h.damage(150.0, Cause::Shot, &p);
        let mut player = standing();
        player.velocity = Vec3::new(0.0, 0.0, -1350.0);
        h.frame(0.008, &player, &p);
        player.velocity = Vec3::ZERO;
        h.frame(0.008, &player, &p);
        // -1 at death, then (1350 - 150) * 0.05 = 60, less the corpse's
        // 5, with no cap.
        assert!((h.health + 56.0).abs() < 1e-3, "{}", h.health);
    }

    #[test]
    fn a_hooked_player_is_not_hurt_by_falls() {
        let p = Params::default();
        let mut h = Health::spawn(&p);
        let before = h.health;
        h.hooked = true;
        let mut player = standing();
        player.velocity = Vec3::new(0.0, 0.0, -1350.0);
        h.frame(0.008, &player, &p);
        player.velocity = Vec3::ZERO;
        h.frame(0.008, &player, &p);
        assert_eq!(h.health, before);
    }

    #[test]
    fn a_fall_soon_after_a_hit_is_the_hitters_kill() {
        let p = Params::default();
        let mut h = Health::spawn(&p);
        h.pushed(&p);
        h.damage(10.0, Cause::Shot, &p);
        h.time = 7.9;
        h.damage(500.0, Cause::Fall, &p);
        assert!(h.is_dead() && h.pushed_to_death);
        // Too late: the world's own.
        let mut h = Health::spawn(&p);
        h.pushed(&p);
        h.time = 8.1;
        h.damage(500.0, Cause::Lava, &p);
        assert!(h.is_dead() && !h.pushed_to_death);
        // Lava at the end of the time keeps it 0.6 s more.
        let mut h = Health::spawn(&p);
        h.pushed(&p);
        h.time = 7.9;
        h.damage(1.0, Cause::Lava, &p);
        h.time = 8.4;
        h.damage(500.0, Cause::Lava, &p);
        assert!(h.pushed_to_death);
        // World damage after the time ends it for good.
        let mut h = Health::spawn(&p);
        h.time = 1.0;
        h.damage(1.0, Cause::Fall, &p);
        h.damage(500.0, Cause::Fall, &p);
        assert!(!h.pushed_to_death);
    }
}
