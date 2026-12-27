//! Firing the laser and the shotgun, ported from Rexuiz's QuakeC with the
//! default cvars of `1vs1/cfg/balance.in` and `weapon.in`:
//!
//! - `weapon_prepareattack` and `weapon_switch` (`server/weapon.qc`): a
//!   weapon fires once its refire time is over and its animation ended;
//!   switching takes `g_balance_weaponswitchdelay` (0.15 s) to lower the
//!   old weapon and as much to raise the new one; out of ammunition, the
//!   player switches to the laser;
//! - `weapon_laser` (`server/weapon/laser.qc`, `server/laser.qc`): a
//!   projectile at 9000 units/s (`g_projectiles_newton_style 2` adds the
//!   player's speed along the shot) that explodes on contact:
//!   35 damage at the centre, 10 at the edge of a 70 unit radius, force
//!   400; right click switches back to the previous weapon
//!   (`g_balance_laser_secondary 0`);
//! - `weapon_shotgun` (`server/weapon/shotgun.qc`, `server/bullet.qc`):
//!   6 pellets of 10 damage and force 60 at 12000 units/s with gravity,
//!   spread 0.07, refire 0.5 s; right click fires a burst of 3 shots
//!   0.2 s apart with spread 0.1, refire 1.35 s;
//! - `damage_radius` and `damage` (`server/damage.qc`): splash damage
//!   falls off with the distance to the nearest point of each box,
//!   `g_throughfloor_damage 1` and `g_throughfloor_force 1` (walls do not
//!   shield), self damage is multiplied by `g_balance_selfdamagepercent`
//!   (0.6), and force pushes players by twice its value
//!   (`damageforcescale 2`), which makes laser jumps.
//!
//! - `weapon_setup_shotdir` (`server/weapon.qc`): shots leave 14 units in
//!   front of the eyes (`g_shootforward`), moved right and down by the
//!   `shot` tag of the weapon model, and fly towards the crosshair point.
//!
//! - `weapon_rocketlauncher` (`server/weapon/rocketlauncher.qc`,
//!   `weapons.in`): a rocket at 850 units/s costing 5 rockets, refire 1 s,
//!   that explodes on contact or after 30 s: 105 damage at the centre, 40
//!   at the edge of 150 units, force 600. The primary fires once per press
//!   (`rl_release`); held on, it steers the last rocket towards the
//!   crosshair at up to 90°/s after 0.15 s (`guiderate`, `guidedelay`,
//!   `guidegoal 512`). The secondary detonates the rockets in flight once
//!   they are 0.2 s old (`detonatedelay`), as long as the last one fired is
//!   still flying. Rockets have 40 health (`g_balance_rocketlauncher_health`):
//!   explosions damage them like players, push them 4 times as hard
//!   (`damageforcescale 4`), and one left at 0 health explodes at its next
//!   step (`damage_prepare_explosion`). Your shots do not touch your own
//!   rockets directly (`g_projectile_use_clipgroup 1`), only their
//!   explosions do.
//!
//! - `weapon_grenadelauncher` (`server/weapon/grenadelauncher.qc`): 4
//!   rockets a grenade. The primary (refire 0.8 s) throws one at 2000
//!   units/s plus 200 up along the view's up axis, straight along the view
//!   (no aiming at the crosshair); it falls (`MOVETYPE_TOSS`) and explodes
//!   on the first wall or player, or after 30 s. The secondary (refire
//!   0.7 s) throws one at 1400 plus 200 that bounces (`MOVETYPE_BOUNCE`,
//!   bounce factor 0.5, resting below 60 units/s on a floor), explodes on a
//!   player or after 2.5 s, has 10 health and is pushed 4 times as hard.
//!   Both: 70 damage, 38 at the edge of 140 units, force 400.
//!
//! - `weapon_uzi` (`server/weapon/uzi.qc`): bullets like the shotgun's
//!   pellets, one nail each, at 18000 units/s with gravity. Held, the
//!   primary fires every 0.1 s (`weapon_uzi_fire1_02`, scheduled from the
//!   previous shot as `weapon_thinkf` does): the first bullet of the
//!   stream is a "first" one (35 damage, force 50, spread 0.015), the
//!   next ones are "sustained" (20 damage, force 27, spread 0.05). Every
//!   shot holds the next press back for 0.2 s (`first_refire`), so tapping
//!   is no faster than holding. The secondary fires single "first"
//!   bullets every 0.2 s (`g_balance_uzi_first 1`).
//!
//! - `weapon_electro` (`server/weapon/electro.qc`): the primary (refire
//!   0.6 s, 3 cells) fires a beam at 2000 units/s that flies straight and
//!   explodes on any contact or after 30 s: 65 damage, none at the edge of
//!   150 units, force 200. The secondary (refire 0.25 s, 2 cells) throws a
//!   plasma ball at 900 units/s plus 200 along the view's up axis, along
//!   the view with a 0.05 spread (no aiming at the crosshair); it bounces
//!   like a bouncing grenade, explodes on a player or after 5 s (50
//!   damage, none at the edge of 150 units, force 200), has 5 health and
//!   is pushed 4 times as hard. A ball killed by a beam's or a combo's
//!   explosion becomes a combo (`weapon_electro_damage`,
//!   `weapon_electro_combo_prepare` with no delay): it explodes at its
//!   next step with 80 damage, none at the edge of 250 units, force 200,
//!   so combos chain from ball to ball. Killed by anything else, it
//!   explodes as a ball. `comboradius 0` for the beam and the combo: no
//!   other search for balls around an explosion.
//!
//! - `weapon_crylink` (`server/weapon/crylink.qc`): linked projectiles at
//!   7000 units/s (`MOVETYPE_BOUNCEMISSILE`: no gravity, mirrored off
//!   walls). The primary (refire 0.4 s, 3 cells) fires 5 in a star: one
//!   along the aim and 4 spread diagonally by 0.03 (yaws 315°, 45°, 135°,
//!   225° of `makevectors`, on the view's right and up axes). Each
//!   bounces once: on the first wall it splashes at half strength
//!   (`bouncedamagefactor 0.5`) and goes on, able to hit its own shooter
//!   from then (`self.owner = world`); on a player or a second wall it
//!   explodes: 18 damage, 1 at the edge of 80 units, force -55 (a pull).
//!   The secondary (refire 0.5 s, 4 cells) fires 7 in a horizontal line
//!   spread by 0.08, which turn parallel to the aim after 0.3 s
//!   (`spread_time`) and explode on the first wall or player: 18 damage
//!   over 3 units, force -55. Crylink projectiles vanish without
//!   exploding at the end of their life: 5 s, or 2 s for the line's
//!   outer ones. `link_explode 0`: one hitting a player does not set off
//!   the others.
//!
//! - `weapon_nex` (`server/weapon/nex.qc`, `bullet_railgun`): a hitscan
//!   rail (refire 1.5 s, 10 cells) along the aim, up to
//!   `WORLD_MAX_SHOT_DISTANCE` or the first wall. It goes through every
//!   player on the way, each taking 110 damage and force 600 along the
//!   rail (the `damagefalloff` cvars are 0: no falloff). The wall shows
//!   `nex_impact`, backed off along the rail rather than the wall's normal
//!   (`effect_impact_read`), and the rail draws `nex_beam` from the gun
//!   to its end. No secondary fire.
//!
//! - `weapon_hagar` (`server/weapon/hagar.qc`), on rockets. The primary
//!   (every 0.125 s, 1 rocket) fires a small missile flying straight at
//!   4500 units/s that explodes on the first wall or player: 37 damage, 15
//!   at the edge of 65 units, force 100; after 30 s it explodes in the
//!   air. The secondary (`secondary_mode 1`, 2 rockets a shot) fires a
//!   burst of 3 sticky mines, 0.2 s apart (the first books 1.2 s,
//!   `secondary_animtime`), along the view without true aim: 3000 units/s
//!   spread by 0.02, plus 100 upwards, falling with gravity
//!   (`projectile_setup` turns `MOVETYPE_FLY` with a gravity into
//!   `MOVETYPE_TOSS`). A mine explodes on a player, or in the air 0.5 s
//!   after its shot; on a wall it sticks and explodes 1 s later, or as
//!   soon as anyone who can take damage, its shooter included but not
//!   corpses, comes within half its radius (`weapon_hagar_sticked_think`,
//!   `findradius` to the nearest point of each box): 54 damage, 37 at the
//!   edge of 120 units, force 150. A burst stops early when rockets run
//!   out.
//!
//! - `weapon_hlac` (`server/weapon/hlac.qc`), on cells: laser bolts at
//!   9000 units/s without gravity that explode on the first wall or
//!   player (`EFFECT_IMPACT_LASER`): 23 damage, 10 at the edge of 70
//!   units, force 100. They vanish after 5 s. The primary streams one
//!   every 0.1 s (1 cell) while held, its spread growing from 0.01 by
//!   0.0045 a shot up to 0.25 (`bulletcounter` counts from the third
//!   shot: the first two both use 0.01); released, the weapon is ready
//!   0.4 s after the last scheduled shot (`primary_animtime`). The
//!   secondary (refire 0.8 s, 6 cells) fires 6 bolts at once, spread
//!   0.07. Crouched on the ground, the spread is 0.25 times (primary) or
//!   0.75 times (secondary) as wide.
//!
//! - `weapon_campingrifle` (`server/weapon/campingrifle.qc`), on nails:
//!   a magazine of 8 shots, 5 nails each (`magazinecapacity`), reloaded
//!   in 2 s when empty, when the R key is pressed, or when the weapon is
//!   back in hand with an emptied magazine. The primary (refire 0.7 s)
//!   fires one bullet at 35000 units/s without spread: 60 damage, force
//!   2. The secondary (refire 0.12 s while held) one at 20000 units/s
//!   spread by 0.008: 35 damage, force 1. A head shot (the top 13 units
//!   of a standing player, the middle 60 % across) adds 100 or 15. Rifle
//!   bullets go through up to 56 units (primary) or 18 units (secondary)
//!   of wall or unarmoured player, losing speed and so damage on the way
//!   out. Zooming (which shoots from the eye), the burst accumulator
//!   (`bursttime 0`, `burstcost 0`: no effect) and casings are not
//!   ported.
//!
//! - `weapon_fireball` (`server/weapon/fireball.qc`), on rockets. The
//!   primary (refire 0.5 s, 8 rockets) throws a fire mine at 1000 units/s
//!   plus 100 upwards, from one of four points around the gun in turn; it
//!   bounces like a grenade and lives 7 s, or until it is in a liquid.
//!   Touching a living player sets them on fire, 100 damage over 5 s,
//!   and the mine is gone. Its shooter is spared until it has been
//!   farther than 128 units from them for 3 thinks (0.3 s). The
//!   secondary (refire 2 s, 25 rockets) charges for 0.6 s, then fires a
//!   fireball at 650 units/s that explodes on contact (250 damage over
//!   200 units, force 700) and hits everyone but its shooter in sight
//!   within 1500 units with `200 * (1 - sqrt(distance / 1500))` damage
//!   (`bfgdamage`). Shot down (health 50) or after 15 s, it explodes
//!   without that. Every 0.1 s, mines and fireballs set fire to one
//!   player near them (128 or 256 units, in sight): 80 damage per second
//!   at the centre to 20 at the edge, for 0.5 s, chosen among those not
//!   burning yet, nearer ones more likely (`weapon_fireball_laser_play`).
//!   Burning itself is [`crate::fire`]'s; this module asks for it with
//!   [`Burn`]s.
//!
//! - `weapon_supershotgun` (`server/weapon/supershotgun.qc`, a DLC), on
//!   shells, with `ballistic 0`: pellets are projectiles
//!   (`PROJECTILE_BULLET_BIG`) without gravity, mirrored off walls
//!   (`MOVETYPE_BOUNCEMISSILE`) and able to hit their shooter after a
//!   bounce. Each does 18 damage and force 60 to whoever it touches, then
//!   is gone, as it is on a wall with no bounces left; every wall touch
//!   shows `EFFECT_IMPACT_PELLET`. They vanish after 10 s. Each pellet
//!   flies along the barrel's direction plus `spread` (0.15) times a
//!   random vector, normalised, at `speed * (1 + random() * spread * 5)`.
//!   The primary (refire 0.8 s, 2 shells) fires all three barrels: 12
//!   pellets at 2500 units/s, spread a further 1.5 times `spread` across,
//!   bouncing once. The secondary (refire 0.6 s) fires the left barrel
//!   then, 0.2 s later and if a shell is left, the right one (shifted by
//!   a quarter of `spread`): 6 pellets each at 1500 units/s, 1 shell
//!   each, bouncing twice.
//!
//! - `weapon_flak` (`server/weapon/flak.qc`, a DLC), on shells: the RM
//!   mode's weapon (`rm 1`, the viewer's `--rm`) in the super shotgun's
//!   place. Its magazine holds 6 shots of either fire, no more than the
//!   shells allow for 3 each, and reloads in 2 s when emptied and fired
//!   again, or with the reload key. The primary charges while held (1 s
//!   to full, `flak_charge`) and fires on release, once its 0.8 s refire
//!   allows (3 shells): 12 pellets at 4000 units/s plus 140 up, spread by
//!   `random_2()` times 0.34 across and 0.035 up, the spread across
//!   scaled by `1 - 2c` at charge `c` (tightest at half a charge). The
//!   secondary (refire 0.6 s, 4 shells) throws a bomb at 1200 units/s
//!   plus 200 up, with gravity; touching anything but its thrower, it
//!   bursts (`hagar_explode`) into 18 pellets at 500 units/s along its
//!   flight, mirrored off a wall, spread 0.15 both ways, or after 10 s
//!   untouched in random directions. Pellets fall (the bomb's at a fifth
//!   of the gravity), bounce at half speed (`MOVETYPE_BOUNCE`) once, or
//!   twice for the bomb's, and are gone at the next wall touch or on
//!   anyone, doing 18 damage, force 60; each wall touch shows
//!   `EFFECT_IMPACT_PELLET`. Their speed gains their carrier's (the
//!   shooter's, or the bomb's), and the bomb's can hit its thrower from
//!   the start, the others after a bounce.
//!
//! - `weapon_pryaxe` (`server/weapon/pryaxe.qc`, a DLC), without
//!   ammunition: the RM mode's weapon in the chainsaw's place (like it,
//!   kept although `g_balance_melee 0` removes it from maps). Either
//!   button (refire 1 s, ready after 0.6 s) strikes 0.3 s after the
//!   press: the first player or corpse on the line from 10 units behind
//!   the shot origin to 60 ahead takes 120 damage, force 400 along the
//!   aim; a wall shows `EFFECT_IMPACT_RM_PRYAXE`. With `_secondary_throw
//!   2`, the secondary still held at the strike throws the axe instead,
//!   at 2000 units/s plus the thrower's speed: its first touch hurts the
//!   same way, or shows the impact on a wall that is not the sky; then,
//!   or after 10 s, it flies back through everything and is caught within
//!   64 units (`speed * sys_ticrate`). Meanwhile the hands are empty
//!   (`weapon_pryaxe_weapon_switch_mod`), and the axe comes back up a
//!   weapon switch delay after it was both put down and caught. The
//!   thrown axe is a point against the world.
//!
//! - `weapon_chainsaw` (`server/weapon/chainsaw.qc`, a DLC), without
//!   ammunition. The game only places it with `g_balance_melee 1` (the
//!   default 0 removes it from maps); the viewer keeps it. Held, the
//!   primary saws every 0.05 s along a line from 20 units behind the shot
//!   origin to 150 units ahead (`g_balance_melee_distance`): the first
//!   player or corpse on it takes 100 damage, force 100 along the aim, at
//!   most every 0.5 s. The secondary (refire 1.2 s, ready after 1 s) is
//!   `weapon_melee_attack` with 300 damage: from 0.2 s on, every 0.1 s,
//!   the same line hits with a fifth of the damage and of the force 120.
//!   It does so 6 times, not 5: the swing counts down from `count` 5
//!   down to 0 included, each time with `1 / count` of the damage.
//!
//! - `weapon_tuba` (`server/weapon/tuba.qc`), without ammunition. Each
//!   note (either button, every 0.25 s) is a blast centred on the player's
//!   box, which spares the player (the inflictor): 25 damage, none at the
//!   edge of 200 units, force 200; and a `smoke_ring` rising from the
//!   instrument. The note itself, chosen from the movement keys, is a
//!   sound and is not played.
//!
//! - `weapon_hook` (`server/weapon/hook.qc` and `server/hook.qc`), on
//!   cells. The primary throws the grapple (5 cells, `hook_fire`) along
//!   the aim at 1800 units/s without gravity. It latches onto the first
//!   wall, player or corpse it meets (`hook_touch`), following a player;
//!   [`Arsenal::hook_anchor`] then gives the point that pulls the player
//!   (`physics_hook`, in [`crate::player`]). Releasing the button lets go,
//!   unless crouching, which also stops reeling in; keeping it held after
//!   a grapple is gone needs a new press. Latched, the first 2 s are free,
//!   then 5 cells a second burn, and without them the grapple lets go and
//!   the laser comes out. It lets go when its player dies or is gibbed,
//!   and when the hook is put away. The secondary (refire 3 s, 50 cells)
//!   drops a gravity bomb (`weapon_hook_attack2`): no throw, 5 times the
//!   gravity, and on any touch (or after 30 s) it pulls for 1.5 s
//!   (`weapon_hook_explode_think`, every 0.05 s): each pull does the share
//!   `(1 - t / 1.5)³` lost since the last of 25 damage (5 at the edge of
//!   500 units) and force -2000, to everyone but its thrower.
//!
//! Bullets of the shotgun and the uzi never go through walls or players
//! with the default cvars:
//! `bullet_leave_solid` lets one through only when it could go deeper than
//! `g_ballistics_mindistance` (16 units), and the uzi's bullets reach 13.1
//! (`0.5 * speed² * bulletconstant / g_ballistics_materialconstant`), the
//! shotgun's 3.8.
//!
//! Not ported: the other weapons (they can be carried and selected but
//! do not fire), `g_shootfromeye` and `g_shootfromcenter` (modes only),
//! recoil, the other magazines (`magazinecapacity 0` by default), the
//! flak's charge indicator, shell casings, and the Nex whoosh (heard
//! only near other players' beams).

use crate::debris::Casing;
use glam::Vec3;

use crate::audio::{ATTN_NORM, CHAN_AUTO, CHAN_WEAPON, CHAN_WEAPON2, VOL_BASE};

/// The cvars, with their `1vs1/cfg` defaults.
#[derive(Debug, Clone, Copy)]
pub struct Params {
    pub switch_delay: f32,
    pub shoot_forward: f32,
    pub self_damage: f32,
    /// `g_balance_powerup_strength_damage`, `_force`, `_selfdamage` and
    /// `_selfforce`: what the strength multiplies (`cfg/powerup.in`).
    pub strength_damage: f32,
    pub strength_force: f32,
    pub strength_self_damage: f32,
    pub strength_self_force: f32,
    /// `damageforcescale` of players.
    pub force_scale: f32,
    pub laser: Splash,
    pub laser_refire: f32,
    pub laser_animtime: f32,
    pub laser_speed: f32,
    pub laser_lifetime: f32,
    pub shotgun_primary: Pellets,
    pub shotgun_secondary: Pellets,
    /// The `shot` tag of `models/weapons/h_laser.dpm`, `h_shotgun.dpm` and
    /// `h_rl.dpm`
    /// in model units (X forward, Y left, Z up). Zero means no tag: the
    /// shot leaves from the eyes along the view, as in `weapon_setup_shotdir`
    /// when the tag's X is not positive.
    pub laser_shot_tag: Vec3,
    pub shotgun_shot_tag: Vec3,
    pub rocket_shot_tag: Vec3,
    pub rocket: Rockets,
    pub grenade_shot_tag: Vec3,
    pub grenade_primary: Grenades,
    pub grenade_secondary: Grenades,
    /// The `shot` tag of `models/weapons/h_uzi.dpm`.
    pub uzi_shot_tag: Vec3,
    /// `g_balance_uzi_first_*`: the first bullet of a stream, and the
    /// secondary. `refire` is `first_refire`, the hold-off after any shot.
    pub uzi_first: Pellets,
    /// `g_balance_uzi_sustained_*`: the next bullets of a held primary,
    /// `refire` apart.
    pub uzi_sustained: Pellets,
    /// The `shot` tag of `models/weapons/h_electro.dpm`.
    pub electro_shot_tag: Vec3,
    /// `g_balance_electro_primary_*`: the beam.
    pub electro_beam: Beam,
    /// `g_balance_electro_secondary_*`: the plasma balls.
    pub electro_balls: Grenades,
    /// `g_balance_electro_combo_*`.
    pub electro_combo: Splash,
    /// The `shot` tag of `models/weapons/h_crylink.dpm`.
    pub crylink_shot_tag: Vec3,
    /// `g_balance_crylink_primary_*` and `_secondary_*`.
    pub crylink_primary: Crylink,
    pub crylink_secondary: Crylink,
    /// The `shot` tag of `models/weapons/h_nex.dpm`.
    pub nex_shot_tag: Vec3,
    /// `g_balance_nex_*`.
    pub nex: Rail,
    /// The `shot` tag of `models/weapons/h_hagar.dpm`.
    pub hagar_shot_tag: Vec3,
    /// `g_balance_hagar_primary_*` and `_secondary_*`.
    pub hagar_primary: Hagar,
    pub hagar_secondary: Hagar,
    /// `g_ballistics_materialconstant` and `g_ballistics_mindistance`: a
    /// bullet at speed `v` can go through `0.5 * v² * bulletconstant /
    /// materialconstant` units of wall or player, if that is more than
    /// the minimum distance.
    pub material_constant: f32,
    pub ballistics_min_distance: f32,
    /// The `shot` tag of `models/weapons/h_campingrifle.dpm`.
    pub rifle_shot_tag: Vec3,
    /// The `shell` tags of the weapons that throw casings, see
    /// [`ShellTags`].
    pub shell_tags: ShellTags,
    /// `g_balance_campingrifle_primary_*` and `_secondary_*`.
    pub rifle_primary: Pellets,
    pub rifle_secondary: Pellets,
    /// `g_balance_campingrifle_magazinecapacity` and `_reloadtime`.
    pub rifle: Magazine,
    /// The `shot` tag of `models/weapons/h_supershotgun.dpm`.
    pub supershotgun_shot_tag: Vec3,
    /// `g_balance_supershotgun_primary_*` and `_secondary_*`.
    pub supershotgun_primary: Scatter,
    pub supershotgun_secondary: Scatter,
    /// The `shot` tag of `models/weapons/h_chainsaw.dpm`.
    pub chainsaw_shot_tag: Vec3,
    /// `g_balance_chainsaw_*`.
    pub chainsaw: Chainsaw,
    /// `g_balance_melee_*`, for the chainsaw's secondary.
    pub melee: Melee,
    /// The `shot` tag of `models/weapons/h_hookgun.dpm`.
    pub hook_shot_tag: Vec3,
    /// `g_balance_hook_*` and `g_balance_grapplehook_*`.
    pub hook: Hook,
    /// `g_balance_tuba_*`.
    pub tuba: Splash,
    pub tuba_refire: f32,
    pub tuba_animtime: f32,
    /// The `shot` tag of `models/weapons/h_porto.dpm`, of which a ball
    /// keeps only the forward part.
    pub porto_shot_tag: Vec3,
    /// `g_balance_porto_primary_*`, for both balls.
    pub porto: Porto,
    /// The `shot` tag of `models/weapons/h_zapper.dpm`, from the
    /// `zapper_v2` DLC.
    pub zapper_shot_tag: Vec3,
    /// `g_balance_zapper_*`.
    pub zapper: Zapper,
    /// The `shot` tag of `models/weapons/h_rtzflak.dpm`.
    pub flak_shot_tag: Vec3,
    /// `g_balance_flak_*`.
    pub flak: Flak,
    /// The `shot` tag of `models/weapons/h_pryaxe2.dpm`.
    pub pryaxe_shot_tag: Vec3,
    /// `g_balance_pryaxe_primary_*` and `_secondary_*`.
    pub pryaxe_primary: AxeFire,
    pub pryaxe_secondary: AxeFire,
    /// The `shot` tag of `models/weapons/h_fireball.dpm`.
    pub fireball_shot_tag: Vec3,
    /// `g_balance_fireball_primary_*`: fire mines.
    pub fire_mines: FireMines,
    /// `g_balance_fireball_secondary_*`: the fireball.
    pub fireball: Fireball,
    /// The `shot` tag of `models/weapons/h_hlac.dpm`.
    pub hlac_shot_tag: Vec3,
    /// `g_balance_hlac_primary_*` and `_secondary_*`.
    pub hlac_primary: Hlac,
    pub hlac_secondary: Hlac,
}

/// HLAC bolts.
#[derive(Debug, Clone, Copy)]
pub struct Hlac {
    pub splash: Splash,
    pub speed: f32,
    /// The spread of the first shot (`spread_min`, or `spread` for the
    /// secondary), what each later shot of a stream adds (`spread_add`)
    /// and its limit (`spread_max`).
    pub spread: f32,
    pub spread_add: f32,
    pub spread_max: f32,
    /// Spread factor when crouched on the ground.
    pub crouch_spread: f32,
    pub lifetime: f32,
    pub refire: f32,
    pub animtime: f32,
    pub ammo: f32,
    /// Bolts per shot.
    pub shots: u32,
}

/// Hagar missiles or sticky mines.
#[derive(Debug, Clone, Copy)]
pub struct Hagar {
    pub splash: Splash,
    pub speed: f32,
    pub spread: f32,
    /// Added upwards to the velocity, units per second (secondary).
    pub up: f32,
    /// Seconds in flight before exploding.
    pub lifetime: f32,
    /// Seconds stuck to a wall before exploding (secondary).
    pub sticked_lifetime: f32,
    /// Primary: between shots. Secondary: between the shots of a burst.
    pub refire: f32,
    /// Secondary: the time a burst books (`weapon_prepareattack`).
    pub animtime: f32,
    /// Secondary: shots after the first in a burst (2 with
    /// `secondary_burst 1`, 0 without).
    pub burst: u32,
    pub ammo: f32,
}

/// A hitscan rail through players, such as the nex.
#[derive(Debug, Clone, Copy)]
pub struct Rail {
    pub damage: f32,
    pub force: f32,
    pub refire: f32,
    pub animtime: f32,
    pub ammo: f32,
}

/// One crylink shot: `shots` linked projectiles.
#[derive(Debug, Clone, Copy)]
pub struct Crylink {
    pub splash: Splash,
    pub speed: f32,
    pub spread: f32,
    /// Seconds after which the projectiles fly parallel to the aim, if
    /// they have not bounced; 0 never.
    pub spread_time: f32,
    pub shots: u32,
    /// Walls touched before exploding on the next one.
    pub bounces: u32,
    /// Share of the splash on each bounce (`bouncedamagefactor`).
    pub bounce_damage_factor: f32,
    /// Life of the middle projectile and of the others.
    pub middle_lifetime: f32,
    pub other_lifetime: f32,
    pub refire: f32,
    pub animtime: f32,
    pub ammo: f32,
}

/// A projectile flying straight and exploding on any contact, such as the
/// electro's beam.
#[derive(Debug, Clone, Copy)]
pub struct Beam {
    pub splash: Splash,
    pub speed: f32,
    pub lifetime: f32,
    pub refire: f32,
    pub animtime: f32,
    pub ammo: f32,
}

/// `g_balance_grenadelauncher_primary_*` or `_secondary_*`.
#[derive(Debug, Clone, Copy)]
pub struct Grenades {
    pub splash: Splash,
    /// Units per second along the view, and along the view's up axis.
    pub speed: f32,
    pub speed_up: f32,
    pub lifetime: f32,
    pub refire: f32,
    pub animtime: f32,
    pub ammo: f32,
    /// `MOVETYPE_BOUNCE` rather than exploding on the first wall.
    pub bounce: bool,
    /// Health (0: cannot be damaged) and `damageforcescale`.
    pub health: f32,
    pub damage_force_scale: f32,
    /// `randomvec() * spread` added to the view direction (the electro's
    /// balls; 0 for grenades).
    pub spread: f32,
}

/// `g_balance_rocketlauncher_*`.
#[derive(Debug, Clone, Copy)]
pub struct Rockets {
    pub splash: Splash,
    pub refire: f32,
    pub animtime: f32,
    pub ammo: f32,
    /// Units per second: launch speed, cruise speed and acceleration
    /// towards it.
    pub speed_start: f32,
    pub speed: f32,
    pub speed_accel: f32,
    pub lifetime: f32,
    /// Seconds before a remote detonation is allowed.
    pub detonate_delay: f32,
    /// Degrees per second, seconds to reach that rate, distance ahead to
    /// aim at, and seconds before steering starts.
    pub guide_rate: f32,
    pub guide_rate_delay: f32,
    pub guide_goal: f32,
    pub guide_delay: f32,
    /// `g_balance_rocketlauncher_health` and `_damageforcescale`.
    pub health: f32,
    pub damage_force_scale: f32,
}

/// An explosion: damage at the centre and at the edge of `radius`.
#[derive(Debug, Clone, Copy)]
pub struct Splash {
    pub damage: f32,
    pub edge_damage: f32,
    pub radius: f32,
    pub force: f32,
}

/// One shotgun shot, or one uzi bullet (`count` 1).
#[derive(Debug, Clone, Copy)]
pub struct Pellets {
    pub count: u32,
    pub damage: f32,
    pub force: f32,
    pub spread: f32,
    pub speed: f32,
    pub refire: f32,
    pub animtime: f32,
    pub ammo: f32,
    /// `_gravityfactor`: pellets fall with the world's gravity.
    pub gravity_factor: f32,
    /// `_bulletconstant`: how far it can go through walls and players,
    /// with `Params::material_constant`.
    pub bullet_constant: f32,
    /// Share of the damage added on a head shot (`headshotbonus`).
    pub headshot_bonus: f32,
    /// The trail drawn along its flight (`bullet_begin`).
    pub trail: &'static str,
}

/// Super shotgun pellets.
#[derive(Debug, Clone, Copy)]
pub struct Scatter {
    /// Pellets per barrel fired (`_bullets`).
    pub pellets: u32,
    pub damage: f32,
    pub force: f32,
    pub spread: f32,
    pub speed: f32,
    /// Walls a pellet bounces off before stopping at the next.
    pub bounces: u32,
    pub refire: f32,
    /// Primary: the shot's animation. Secondary: the time to the second
    /// barrel.
    pub animtime: f32,
    pub ammo: f32,
}

/// The chainsaw's primary.
#[derive(Debug, Clone, Copy)]
pub struct Chainsaw {
    pub damage: f32,
    pub force: f32,
    /// Least time between two hits (`primary_refire`).
    pub refire: f32,
    /// Damage of the secondary's swing, spread over its hits.
    pub secondary_damage: f32,
}

/// A melee swing (`weapon_melee_attack`).
#[derive(Debug, Clone, Copy)]
pub struct Melee {
    /// Reach from the shot origin, in units.
    pub distance: f32,
    /// Push of a swing, spread over its hits like the damage.
    pub force: f32,
    /// Time from the swing to its first hit.
    pub delay: f32,
    /// Time between hits.
    pub ticrate: f32,
    /// Length of the swing: `1 + ceil(time / ticrate)` is its `count`.
    pub time: f32,
    pub refire: f32,
    pub animtime: f32,
}

/// The grappling hook and its gravity bomb.
#[derive(Debug, Clone, Copy)]
pub struct Hook {
    /// Cells to throw the grapple (`primary_fuel`).
    pub fuel: f32,
    pub animtime: f32,
    /// Seconds latched before cells burn, and cells a second after.
    pub free_time: f32,
    pub hooked_fuel: f32,
    /// `grapplehook_speed_fly`.
    pub speed: f32,
    /// The bomb (`secondary_*`): its blast spread over `duration`.
    pub bomb: Splash,
    pub bomb_ammo: f32,
    pub bomb_refire: f32,
    pub bomb_animtime: f32,
    pub bomb_gravity: f32,
    pub bomb_lifetime: f32,
    pub bomb_duration: f32,
    pub bomb_power: f32,
    /// `grapplehook_health`: what the grapple takes before it breaks;
    /// `grapplehook_break_damage`: what breaking it does to its thrower.
    pub health: f32,
    pub break_damage: f32,
}

/// The Port-O-Launch's balls; the rest is in [`crate::portals`].
#[derive(Debug, Clone, Copy)]
pub struct Porto {
    pub refire: f32,
    pub animtime: f32,
    /// Units per second.
    pub speed: f32,
}

/// The zapper (`weapon/zapper.qc`), with `g_balance_zapper_secondary_shield
/// 0`, `_accumulate 0`, `_arc 0`, no heat and no damage falloff, the
/// defaults.
#[derive(Debug, Clone, Copy)]
pub struct Zapper {
    /// Cells, damage and force of each tick of the beam, `refire` seconds
    /// apart, out to `range` units.
    pub ammo: f32,
    pub damage: f32,
    pub force: f32,
    pub range: f32,
    pub refire: f32,
    /// The secondary's lightning, which also sets the primary's animation
    /// time (`weapon_thinkf` with `secondary_animtime`).
    pub secondary_animtime: f32,
    pub secondary_ammo: f32,
    /// Wall bounces after the first segment.
    pub bounces: u32,
    pub secondary_damage: f32,
    pub secondary_force: f32,
    pub secondary_range: f32,
    pub secondary_refire: f32,
}

/// Pellets of the flak cannon (`weapon_flak_pellet`): `bullets` of them,
/// each flying along the shot plus `random_2() * spread_side` across and
/// `random_2() * spread_vertical` up, normalised, at `speed`, plus
/// `speed_up` upwards. They fall with `gravity` times the world's.
#[derive(Debug, Clone, Copy)]
pub struct FlakPellets {
    pub bullets: u32,
    pub damage: f32,
    pub force: f32,
    pub speed: f32,
    pub speed_up: f32,
    pub spread_side: f32,
    pub spread_vertical: f32,
    pub gravity: f32,
    /// Wall touches a pellet survives; it is gone at the next one.
    pub bounces: u32,
}

/// The flak cannon (`weapon/flak.qc`), the RM mode's weapon in the super
/// shotgun's place, with `g_balance_flak_swap_buttons 0`.
#[derive(Debug, Clone, Copy)]
pub struct Flak {
    pub primary: FlakPellets,
    pub refire: f32,
    pub animtime: f32,
    pub ammo: f32,
    /// Seconds of holding the primary to charge fully (`_primary_charge`;
    /// 0 fires on press without charging).
    pub charge: f32,
    /// At charge `c`, the spreads are multiplied by `(1 - c) + mod * c`.
    pub charge_spreadmod_side: f32,
    pub charge_spreadmod_vertical: f32,
    /// What the bomb bursts into; its spread applies both ways
    /// (`_secondary_spread`) and `speed_up` is 0.
    pub secondary: FlakPellets,
    pub secondary_refire: f32,
    pub secondary_animtime: f32,
    pub secondary_ammo: f32,
    /// The bomb's throw: `shotdir * bomb_speed + v_up * bomb_speed_up`,
    /// and when it bursts by itself. Its `_bomb_damage`, `_radius` and
    /// `_force` settings are unused: the bomb only bursts.
    pub bomb_speed: f32,
    pub bomb_speed_up: f32,
    pub bomb_lifetime: f32,
    /// `_magazinecapacity` (shots of either fire) and `_reloadtime`.
    pub magazine: Magazine,
}

/// A fire of the pry axe (`weapon/pryaxe.qc`, `g_balance_pryaxe_*`), the
/// RM mode's weapon in the chainsaw's place, with
/// `g_balance_pryaxe_swap_buttons 0`.
#[derive(Debug, Clone, Copy)]
pub struct AxeFire {
    /// The strike, `delay` seconds after the press: from 10 units behind
    /// the shot origin to `range` ahead. Both fires reach the primary's
    /// `range` (`weapon_pryaxe_melee` reads `_primary_range`).
    pub damage: f32,
    pub force: f32,
    pub range: f32,
    pub refire: f32,
    pub delay: f32,
    pub animtime: f32,
    /// 0 strikes; 1 throws; with 2, a button still held at the strike
    /// throws, and released strikes; 3 is the reverse.
    pub throw: u8,
    pub throw_damage: f32,
    pub throw_force: f32,
    pub throw_speed: f32,
}

impl AxeFire {
    /// `weapon_pryaxe_attack`: whether the fire throws, with its button
    /// `held` at the strike.
    fn throws(&self, held: bool) -> bool {
        match self.throw {
            0 => false,
            t if t & 2 != 0 => held != (t & 1 != 0),
            _ => true,
        }
    }
}

/// The thrown pry axe (`PROJECTILE_RM_PRYAXE`): a box 32 units across
/// and 8 high, flying straight at `speed` until it touches something or
/// 10 s have passed, then flying back through everything
/// (`MOVETYPE_NOCLIP`) to its thrower's centre at the same speed.
#[derive(Debug, Clone, Copy)]
struct ThrownAxe {
    origin: Vec3,
    velocity: Vec3,
    speed: f32,
    damage: f32,
    force: f32,
    thrown_at: f32,
    die_at: f32,
    returning: bool,
}

/// Half the size of the thrown axe's box (`'16 -4 4'`: 16 across, from
/// -4 to 4 up), against players; against the world it is a point.
const AXE_SIZE: Vec3 = Vec3::new(16.0, 16.0, 4.0);
/// `rot '0 1000 0'` of `projectile_draw`: degrees per second about its up
/// axis.
const AXE_SPIN: f32 = 1000.0;
/// `sys_ticrate` (`cfg/engine.in`): the returning axe is caught within
/// `speed * sys_ticrate` units of its thrower's centre.
const SYS_TICRATE: f32 = 0.032;

/// A sound the game plays (`sound` or `pointsound`), for
/// [`crate::audio::Mixer::start`]: from the shooter (`at` and `projectile`
/// are `None`, the view entity) on `channel`, at a point, or from a
/// projectile (its [`Arsenal::projectile_origins`] id, with `at` where it
/// is).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SoundEvent {
    pub name: &'static str,
    pub channel: i32,
    pub at: Option<Vec3>,
    pub volume: f32,
    pub attenuation: f32,
    pub projectile: Option<u32>,
}

/// `weapon_grenadelauncher_touch2`'s bounce sounds, picked by
/// `random() * 6`.
const GRENADE_BOUNCES: [&str; 6] = [
    "weapons/grenade_bounce1.wav",
    "weapons/grenade_bounce2.wav",
    "weapons/grenade_bounce3.wav",
    "weapons/grenade_bounce4.wav",
    "weapons/grenade_bounce5.wav",
    "weapons/grenade_bounce6.wav",
];

/// A hit on another player the announcer may praise: an airshot (a
/// projectile's direct hit), a head shot or a hit on a flying player
/// (`damage_headshot`, `damage_yoda` of a rifle bullet). It is said if
/// the player is alive when `needs_alive`, and flying when `needs_flying`
/// (`physics_is_flying`: neither on the ground nor in water). The caller
/// judges it before the hit's damage and push, in order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Praise {
    pub target: Target,
    pub sound: &'static str,
    pub needs_alive: bool,
    pub needs_flying: bool,
}

/// The chainsaw running, played on each attack (`chainsaw_active_1`).
const CHAINSAW_ACTIVE: &str = "weapons/chainsaw_active_1.wav";

/// `powerup_strength_damage_mods_set`: your hits with the strength, on
/// you and on others. In `damage` it multiplies after the self damage
/// share and before the hit is counted for the accuracy.
pub fn strengthen(hits: &mut [Hit], p: &Params) {
    for h in hits {
        let (damage, force) = match h.target {
            Target::Player => (p.strength_self_damage, p.strength_self_force),
            Target::Figure(_) | Target::Grapple => (p.strength_damage, p.strength_force),
        };
        h.damage *= damage;
        h.force *= force;
    }
}

/// The `recoil` each weapon gives `weapon_setup_shot` (`cfg/weapons.in`;
/// both fires share it): melee weapons, the uzi and the grapple none.
/// The fireball's prefire and the zapper's beam pass 0 themselves.
fn recoil(weapon: &str) -> f32 {
    match weapon {
        "shotgun" | "nex" | "rocketlauncher" | "zapper" | "supershotgun" | "flak" => 5.0,
        "grenadelauncher" | "porto" | "hook" => 4.0,
        "laser" | "hlac" => 3.0,
        "campingrifle" | "electro" | "crylink" | "hagar" | "fireball" | "tuba" => 2.0,
        _ => 0.0,
    }
}

/// `weapon_flash`'s model at the barrel (`weapon_attach_to_shotorg`,
/// on the gun's `shot` tag 5 units out, turned at random about it):
/// additive and full bright.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashModel {
    /// `WEAPON_FLASH_SHOTGUN`: `models/uziflash.md3`, frame 0, 0.06 s.
    Shotgun,
    /// `WEAPON_FLASH_UZI`: the same model from frame 2, 2 frames and 0.2
    /// alpha less every 0.02 s, gone past frame 10.
    Uzi,
    /// `WEAPON_FLASH_ROCKET`: `models/flash.md3`, fading out in 0.1 s.
    Rocket,
}

impl FlashModel {
    pub const ALL: [FlashModel; 3] = [FlashModel::Shotgun, FlashModel::Uzi, FlashModel::Rocket];

    pub fn path(self) -> &'static str {
        match self {
            FlashModel::Shotgun | FlashModel::Uzi => "models/uziflash.md3",
            FlashModel::Rocket => "models/flash.md3",
        }
    }

    /// The model frame and alpha `t` seconds after the shot, or `None`
    /// once it is gone.
    pub fn at(self, t: f32) -> Option<(usize, f32)> {
        match self {
            FlashModel::Shotgun => (t < 0.06).then_some((0, 1.0)),
            FlashModel::Uzi => {
                let step = (t / 0.02).floor().max(0.0);
                let alpha = 1.0 - 0.2 * step;
                (alpha > 0.001).then_some((2 + 2 * step as usize, alpha))
            }
            FlashModel::Rocket => {
                let alpha = 1.0 - t / 0.1;
                (alpha >= 0.01).then_some((0, alpha))
            }
        }
    }
}

/// The `shell` tags (`tag_shell`) of the `h_` models of the weapons that
/// throw casings, in the shot tags' frame; zero for a missing one.
#[derive(Debug, Clone, Copy, Default)]
pub struct ShellTags {
    pub shotgun: Vec3,
    pub supershotgun: Vec3,
    pub flak: Vec3,
    pub uzi: Vec3,
    pub rifle: Vec3,
}

/// `rm_flak_charge_indicator_draw`: the two lines' yaw from the view, in
/// degrees either side: the spread across goes from `spread_side` to
/// `spread_side * charge_spreadmod_side` as the charge goes from 0 to 1
/// (so the lines cross when the mod is negative), seen as `asin` of it.
pub fn flak_indicator_angle(f: &Flak, charge: f32) -> f32 {
    let c = charge.clamp(0.0, 1.0);
    let side = f.primary.spread_side;
    let spread = side * (1.0 - c) + f.charge_spreadmod_side * side * c;
    spread.clamp(-1.0, 1.0).asin().to_degrees()
}

/// The point effects of the weapons: muzzle flashes and the rocket's guide.
#[cfg_attr(not(test), allow(dead_code))]
pub const WEAPON_EFFECTS: &[&str] = &[
    "crylink_muzzleflash",
    "electro_muzzleflash",
    "fireball_muzzleflash",
    "fireball_preattack_muzzleflash",
    "grenadelauncher_muzzleflash",
    "hagar_muzzleflash",
    "laser_muzzleflash",
    "nex_muzzleflash",
    "shotgun_muzzleflash",
    "uzi_muzzleflash",
    "rocket_guide",
];

/// `CHAN_PROJECTILE`: the channel of a projectile's own sounds.
pub const CHAN_PROJECTILE: i32 = 4;

/// `misc/null.wav`: played on a channel to silence it
/// (`projectile_remove`).
pub const NULL_SOUND: &str = "misc/null.wav";

/// A Port-O-Launch ball thrown, for [`crate::portals::Portals::throw`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PortoShot {
    pub origin: Vec3,
    pub velocity: Vec3,
    /// Blue (the secondary), else red.
    pub out: bool,
}

/// Time between two pulls of a gravity bomb (`nextthink = time + 0.05`).
const GRAVITY_BOMB_STEP: f32 = 0.05;

/// A thrown grapple (`grapplinghook`).
#[derive(Debug, Clone, Copy)]
struct Grapple {
    origin: Vec3,
    velocity: Vec3,
    /// Its angles, kept once it stops (`vectoangles` at the throw).
    heading: Vec3,
    /// `health`: it breaks at 0.
    health: f32,
    /// Latched (`state 1`): on the world (`None`) or on a body, with the
    /// offset from its box's lower corner and whether it was a corpse.
    latched: Option<Option<(Target, Vec3, bool)>>,
}

/// A gravity bomb pulling (`weapon_hook_explode2`).
#[derive(Debug, Clone, Copy)]
struct Pull {
    at: Vec3,
    started: f32,
    next: f32,
    /// Share of the blast not yet done (`cnt`).
    left: f32,
}

/// Time between two chainsaw primary checks (`weapon_thinkf(…, 0.05,
/// weapon_chainsaw_attack)`).
const CHAINSAW_STEP: f32 = 0.05;

/// A swing in progress: its next hit, `cnt` (hits left minus one, the
/// last at 0), `count` (the divisor of each hit) and its damage.
#[derive(Debug, Clone, Copy)]
struct Swing {
    at: f32,
    left: i32,
    count: f32,
    damage: f32,
}

/// Seconds a super shotgun pellet lives.
const SCATTER_LIFETIME: f32 = 10.0;

/// The fire a mine or fireball sets around it every 0.1 s
/// (`_laserradius`, `_laserdamage`, `_laseredgedamage`, `_laserburntime`).
#[derive(Debug, Clone, Copy)]
pub struct FireLaser {
    pub radius: f32,
    /// Damage per second at the centre and at the edge.
    pub damage: f32,
    pub edge_damage: f32,
    /// Seconds each burns.
    pub burn_time: f32,
}

/// `g_balance_fireball_primary_*`.
#[derive(Debug, Clone, Copy)]
pub struct FireMines {
    pub speed: f32,
    pub speed_up: f32,
    pub lifetime: f32,
    pub refire: f32,
    pub animtime: f32,
    pub ammo: f32,
    /// The fire set by touching a player: damage over seconds
    /// (`_damage`, `_damagetime`).
    pub damage: f32,
    pub damage_time: f32,
    pub laser: FireLaser,
}

/// `g_balance_fireball_secondary_*`.
#[derive(Debug, Clone, Copy)]
pub struct Fireball {
    pub splash: Splash,
    pub speed: f32,
    pub lifetime: f32,
    pub health: f32,
    pub force_scale: f32,
    /// The hit on everyone in sight when it explodes on contact.
    pub bfg_damage: f32,
    pub bfg_force: f32,
    pub bfg_radius: f32,
    pub refire: f32,
    /// Each of the 4 charging frames, and the last one.
    pub animtime: f32,
    pub ammo: f32,
    pub laser: FireLaser,
}

/// Fire to set on a player ([`crate::fire::Fire::add`]): `damage` over
/// `seconds`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Burn {
    pub target: Target,
    pub damage: f32,
    pub seconds: f32,
}

/// A particle effect to start (`pointparticles`) with a velocity.
#[derive(Debug, Clone, Copy)]
pub struct PointEffect {
    pub name: &'static str,
    pub at: Vec3,
    pub velocity: Vec3,
    /// `pointparticles`' count.
    pub count: f32,
}

/// A weapon's magazine (`weapon_clip_*`).
#[derive(Debug, Clone, Copy)]
pub struct Magazine {
    /// Shots in a full magazine.
    pub capacity: f32,
    /// Seconds to reload.
    pub reload_time: f32,
}

/// What a magazine holds (`weapon_clip_*`, `server/weapon/clip.qc`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Clip {
    /// Shots left (the weapon's `*_ammoclip`); -1 to reload as soon as
    /// the weapon is ready.
    pub shots: f32,
    /// When the reload ends (`WEAPON_FRAME_RELOAD`).
    pub reload_until: Option<f32>,
}

/// Whether a reload ended with a reload, or without the ammunition for a
/// shot, asks for another weapon.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Reload {
    Started,
    Nothing,
    SwitchAway,
}

impl Clip {
    fn full(m: &Magazine) -> Self {
        Self { shots: m.capacity, reload_until: None }
    }

    /// `weapon_clip_checkmaxbullets`: no more shots than the ammunition
    /// left allows for the cheaper fire (`per_shot`). Rounds down.
    fn check_max(&mut self, m: &Magazine, ammo: f32, per_shot: f32) {
        let max = m.capacity.min((ammo / per_shot).floor());
        if self.shots > max {
            self.shots = max;
        }
    }

    /// `weapon_clip_reload` with `g_weapon_switch_to_empty 0`: unless
    /// full or already reloading, reload until `time + reload_time`, or,
    /// without the ammunition for a shot, keep -1 and ask to switch away
    /// (`weapon_best`).
    fn reload(&mut self, m: &Magazine, ammo: f32, per_shot: f32, time: f32) -> Reload {
        self.check_max(m, ammo, per_shot);
        if self.shots >= m.capacity || self.reload_until.is_some() {
            return Reload::Nothing;
        }
        self.shots = -1.0;
        if ammo < per_shot {
            return Reload::SwitchAway;
        }
        self.reload_until = Some(time + m.reload_time);
        Reload::Started
    }

    /// `weapon_clip_reloadandready`, once `reload_until` has passed.
    fn finish_reload(&mut self, m: &Magazine, ammo: f32, per_shot: f32, time: f32) {
        if self.reload_until.is_some_and(|until| time >= until) {
            self.reload_until = None;
            self.shots = m.capacity;
            self.check_max(m, ammo, per_shot);
        }
    }

    /// `weapon_clip_setup` when the weapon is taken in hand.
    fn setup(&mut self, m: &Magazine, ammo: f32, per_shot: f32) {
        self.check_max(m, ammo, per_shot);
        if self.shots == 0.0 {
            self.shots = -1.0;
        }
    }
}

impl Default for Params {
    fn default() -> Self {
        let pellets = Pellets {
            count: 6,
            damage: 10.0,
            force: 60.0,
            spread: 0.07,
            speed: 12000.0,
            refire: 0.5,
            animtime: 0.2,
            ammo: 1.0,
            gravity_factor: 1.0,
            bullet_constant: 75.0,
            headshot_bonus: 0.0,
            trail: "tr_bullet",
        };
        Self {
            switch_delay: 0.15,
            shoot_forward: 14.0,
            self_damage: 0.6,
            strength_damage: 3.0,
            strength_force: 4.0,
            strength_self_damage: 1.5,
            strength_self_force: 1.5,
            force_scale: 2.0,
            laser: Splash { damage: 35.0, edge_damage: 10.0, radius: 70.0, force: 400.0 },
            laser_refire: 0.7,
            laser_animtime: 0.3,
            laser_speed: 9000.0,
            laser_lifetime: 30.0,
            shotgun_primary: pellets,
            shotgun_secondary: Pellets { spread: 0.1, refire: 1.35, ..pellets },
            laser_shot_tag: Vec3::ZERO,
            shotgun_shot_tag: Vec3::ZERO,
            rocket_shot_tag: Vec3::ZERO,
            rocket: Rockets {
                splash: Splash { damage: 105.0, edge_damage: 40.0, radius: 150.0, force: 600.0 },
                refire: 1.0,
                animtime: 0.3,
                ammo: 5.0,
                speed_start: 850.0,
                speed: 850.0,
                speed_accel: 0.0,
                lifetime: 30.0,
                detonate_delay: 0.2,
                guide_rate: 90.0,
                guide_rate_delay: 0.01,
                guide_goal: 512.0,
                guide_delay: 0.15,
                health: 40.0,
                damage_force_scale: 4.0,
            },
            grenade_shot_tag: Vec3::ZERO,
            grenade_primary: Grenades {
                splash: Splash { damage: 70.0, edge_damage: 38.0, radius: 140.0, force: 400.0 },
                speed: 2000.0,
                speed_up: 200.0,
                lifetime: 30.0,
                refire: 0.8,
                animtime: 0.3,
                ammo: 4.0,
                bounce: false,
                health: 0.0,
                damage_force_scale: 0.0,
                spread: 0.0,
            },
            grenade_secondary: Grenades {
                splash: Splash { damage: 70.0, edge_damage: 38.0, radius: 140.0, force: 400.0 },
                speed: 1400.0,
                speed_up: 200.0,
                lifetime: 2.5,
                refire: 0.7,
                animtime: 0.3,
                ammo: 4.0,
                bounce: true,
                health: 10.0,
                damage_force_scale: 4.0,
                spread: 0.0,
            },
            uzi_shot_tag: Vec3::ZERO,
            uzi_first: Pellets {
                count: 1,
                damage: 35.0,
                force: 50.0,
                spread: 0.015,
                speed: 18000.0,
                refire: 0.2,
                animtime: 0.2,
                ammo: 1.0,
                gravity_factor: 1.0,
                bullet_constant: 115.0,
                headshot_bonus: 0.0,
                trail: "tr_bullet",
            },
            uzi_sustained: Pellets {
                count: 1,
                damage: 20.0,
                force: 27.0,
                spread: 0.05,
                speed: 18000.0,
                refire: 0.1,
                animtime: 0.1,
                ammo: 1.0,
                gravity_factor: 1.0,
                bullet_constant: 115.0,
                headshot_bonus: 0.0,
                trail: "tr_bullet",
            },
            electro_shot_tag: Vec3::ZERO,
            electro_beam: Beam {
                splash: Splash { damage: 65.0, edge_damage: 0.0, radius: 150.0, force: 200.0 },
                speed: 2000.0,
                lifetime: 30.0,
                refire: 0.6,
                animtime: 0.3,
                ammo: 3.0,
            },
            electro_balls: Grenades {
                splash: Splash { damage: 50.0, edge_damage: 0.0, radius: 150.0, force: 200.0 },
                speed: 900.0,
                speed_up: 200.0,
                lifetime: 5.0,
                refire: 0.25,
                animtime: 0.25,
                ammo: 2.0,
                bounce: true,
                health: 5.0,
                damage_force_scale: 4.0,
                spread: 0.05,
            },
            electro_combo: Splash { damage: 80.0, edge_damage: 0.0, radius: 250.0, force: 200.0 },
            crylink_shot_tag: Vec3::ZERO,
            crylink_primary: Crylink {
                splash: Splash { damage: 18.0, edge_damage: 1.0, radius: 80.0, force: -55.0 },
                speed: 7000.0,
                spread: 0.03,
                spread_time: 0.0,
                shots: 5,
                bounces: 1,
                bounce_damage_factor: 0.5,
                middle_lifetime: 5.0,
                other_lifetime: 5.0,
                refire: 0.4,
                animtime: 0.3,
                ammo: 3.0,
            },
            crylink_secondary: Crylink {
                splash: Splash { damage: 18.0, edge_damage: 0.0, radius: 3.0, force: -55.0 },
                speed: 7000.0,
                spread: 0.08,
                spread_time: 0.3,
                shots: 7,
                bounces: 0,
                bounce_damage_factor: 0.5,
                middle_lifetime: 5.0,
                other_lifetime: 2.0,
                refire: 0.5,
                animtime: 0.3,
                ammo: 4.0,
            },
            nex_shot_tag: Vec3::ZERO,
            nex: Rail { damage: 110.0, force: 600.0, refire: 1.5, animtime: 0.3, ammo: 10.0 },
            hagar_shot_tag: Vec3::ZERO,
            hagar_primary: Hagar {
                splash: Splash { damage: 37.0, edge_damage: 15.0, radius: 65.0, force: 100.0 },
                speed: 4500.0,
                spread: 0.0,
                up: 0.0,
                lifetime: 30.0,
                sticked_lifetime: 0.0,
                refire: 0.125,
                animtime: 0.0,
                burst: 0,
                ammo: 1.0,
            },
            hagar_secondary: Hagar {
                splash: Splash { damage: 54.0, edge_damage: 37.0, radius: 120.0, force: 150.0 },
                speed: 3000.0,
                spread: 0.02,
                up: 100.0,
                lifetime: 0.5,
                sticked_lifetime: 1.0,
                refire: 0.2,
                animtime: 1.2,
                burst: 2,
                ammo: 2.0,
            },
            material_constant: 1414213562.0,
            ballistics_min_distance: 16.0,
            rifle_shot_tag: Vec3::ZERO,
            shell_tags: ShellTags::default(),
            rifle_primary: Pellets {
                count: 1,
                damage: 60.0,
                force: 2.0,
                spread: 0.0,
                speed: 35000.0,
                refire: 0.7,
                animtime: 0.3,
                ammo: 5.0,
                gravity_factor: 1.0,
                bullet_constant: 130.0,
                headshot_bonus: 100.0 / 60.0,
                trail: "tr_rifle",
            },
            // `weapon_campingrifle_fire` passes the primary's gravity
            // factor for both modes; both are 1.
            rifle_secondary: Pellets {
                count: 1,
                damage: 35.0,
                force: 1.0,
                spread: 0.008,
                speed: 20000.0,
                refire: 0.12,
                animtime: 0.1,
                ammo: 5.0,
                gravity_factor: 1.0,
                bullet_constant: 130.0,
                headshot_bonus: 15.0 / 35.0,
                trail: "tr_rifle",
            },
            rifle: Magazine { capacity: 8.0, reload_time: 2.0 },
            supershotgun_shot_tag: Vec3::ZERO,
            supershotgun_primary: Scatter {
                pellets: 12,
                damage: 18.0,
                force: 60.0,
                spread: 0.15,
                speed: 2500.0,
                bounces: 1,
                refire: 0.8,
                animtime: 0.3,
                ammo: 2.0,
            },
            supershotgun_secondary: Scatter {
                pellets: 6,
                damage: 18.0,
                force: 60.0,
                spread: 0.15,
                speed: 1500.0,
                bounces: 2,
                refire: 0.6,
                animtime: 0.2,
                ammo: 1.0,
            },
            chainsaw_shot_tag: Vec3::ZERO,
            chainsaw: Chainsaw { damage: 100.0, force: 100.0, refire: 0.5, secondary_damage: 300.0 },
            melee: Melee { distance: 150.0, force: 120.0, delay: 0.2, ticrate: 0.1, time: 0.4, refire: 1.2, animtime: 1.0 },
            hook_shot_tag: Vec3::ZERO,
            hook: Hook {
                fuel: 5.0,
                animtime: 0.3,
                free_time: 2.0,
                hooked_fuel: 5.0,
                speed: 1800.0,
                bomb: Splash { damage: 25.0, edge_damage: 5.0, radius: 500.0, force: -2000.0 },
                bomb_ammo: 50.0,
                bomb_refire: 3.0,
                bomb_animtime: 0.3,
                bomb_gravity: 5.0,
                bomb_lifetime: 30.0,
                bomb_duration: 1.5,
                bomb_power: 3.0,
                health: 130.0,
                break_damage: 10.0,
            },
            tuba: Splash { damage: 25.0, edge_damage: 0.0, radius: 200.0, force: 200.0 },
            tuba_refire: 0.25,
            tuba_animtime: 0.25,
            porto_shot_tag: Vec3::ZERO,
            // `g_balance_porto_primary_animtime` is not set: 0.
            porto: Porto { refire: 1.5, animtime: 0.0, speed: 2000.0 },
            zapper_shot_tag: Vec3::ZERO,
            flak_shot_tag: Vec3::ZERO,
            flak: Flak {
                primary: FlakPellets {
                    bullets: 12,
                    damage: 18.0,
                    force: 60.0,
                    speed: 4000.0,
                    speed_up: 140.0,
                    spread_side: 0.34,
                    spread_vertical: 0.035,
                    gravity: 1.0,
                    bounces: 1,
                },
                refire: 0.8,
                animtime: 0.3,
                ammo: 3.0,
                charge: 1.0,
                charge_spreadmod_side: -1.0,
                charge_spreadmod_vertical: 1.0,
                secondary: FlakPellets {
                    bullets: 18,
                    damage: 18.0,
                    force: 60.0,
                    speed: 500.0,
                    speed_up: 0.0,
                    spread_side: 0.15,
                    spread_vertical: 0.15,
                    gravity: 0.2,
                    bounces: 2,
                },
                secondary_refire: 0.6,
                secondary_animtime: 0.3,
                secondary_ammo: 4.0,
                bomb_speed: 1200.0,
                bomb_speed_up: 200.0,
                bomb_lifetime: 10.0,
                magazine: Magazine { capacity: 6.0, reload_time: 2.0 },
            },
            pryaxe_shot_tag: Vec3::ZERO,
            pryaxe_primary: AxeFire {
                damage: 120.0,
                force: 400.0,
                range: 60.0,
                refire: 1.0,
                delay: 0.3,
                animtime: 0.6,
                throw: 0,
                throw_damage: 120.0,
                throw_force: 400.0,
                throw_speed: 2000.0,
            },
            pryaxe_secondary: AxeFire {
                damage: 120.0,
                force: 400.0,
                range: 60.0,
                refire: 1.0,
                delay: 0.3,
                animtime: 0.6,
                throw: 2,
                throw_damage: 120.0,
                throw_force: 400.0,
                throw_speed: 2000.0,
            },
            zapper: Zapper {
                ammo: 1.0,
                damage: 13.0,
                force: 65.0,
                range: 900.0,
                refire: 0.0625,
                secondary_animtime: 0.3,
                secondary_ammo: 7.0,
                bounces: 5,
                secondary_damage: 80.0,
                secondary_force: 200.0,
                secondary_range: 2000.0,
                secondary_refire: 1.0,
            },
            fireball_shot_tag: Vec3::ZERO,
            fire_mines: FireMines {
                speed: 1000.0,
                speed_up: 100.0,
                lifetime: 7.0,
                refire: 0.5,
                animtime: 0.3,
                ammo: 8.0,
                damage: 100.0,
                damage_time: 5.0,
                laser: FireLaser { radius: 128.0, damage: 80.0, edge_damage: 20.0, burn_time: 0.5 },
            },
            fireball: Fireball {
                splash: Splash { damage: 250.0, edge_damage: 0.0, radius: 200.0, force: 700.0 },
                speed: 650.0,
                lifetime: 15.0,
                health: 50.0,
                force_scale: 4.0,
                bfg_damage: 200.0,
                bfg_force: 0.0,
                bfg_radius: 1500.0,
                refire: 2.0,
                animtime: 0.15,
                ammo: 25.0,
                laser: FireLaser { radius: 256.0, damage: 80.0, edge_damage: 20.0, burn_time: 0.5 },
            },
            hlac_shot_tag: Vec3::ZERO,
            hlac_primary: Hlac {
                splash: Splash { damage: 23.0, edge_damage: 10.0, radius: 70.0, force: 100.0 },
                speed: 9000.0,
                spread: 0.01,
                spread_add: 0.0045,
                spread_max: 0.25,
                crouch_spread: 0.25,
                lifetime: 5.0,
                refire: 0.1,
                animtime: 0.4,
                ammo: 1.0,
                shots: 1,
            },
            hlac_secondary: Hlac {
                splash: Splash { damage: 23.0, edge_damage: 10.0, radius: 70.0, force: 100.0 },
                speed: 9000.0,
                spread: 0.07,
                spread_add: 0.0,
                spread_max: 0.07,
                crouch_spread: 0.75,
                lifetime: 5.0,
                refire: 0.8,
                animtime: 0.3,
                ammo: 6.0,
                shots: 6,
            },
        }
    }
}

/// `WORLD_MAX_SHOT_DISTANCE`: how far the crosshair point is looked for.
const MAX_SHOT_DISTANCE: f32 = 32768.0;

/// Seconds a shotgun pellet lives (`bullet(…, 5, …)`).
const PELLET_LIFETIME: f32 = 5.0;
/// Segments of a pellet's flight (`warpzone_trace_toss_through_zone`
/// with 200 steps).
const PELLET_SEGMENTS: usize = 200;
/// Times a bullet can go through a wall or player (`checks` in `bullet`).
const BULLET_CHECKS: usize = 100;
/// Units of a bullet's flight drawn with its trail. The game draws it all
/// (up to 5 s at 35000 units/s for the rifle); the viewer's particles
/// would be spent on what lies far beyond the map.
const BULLET_TRAIL_REACH: f32 = 8192.0;
/// Burst shots after the first one of the shotgun's secondary fire.
const BURST_EXTRA: u8 = 2;

/// Something that can be hit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// You.
    Player,
    /// A player standing at a spawn point, by index.
    Figure(usize),
    /// Your thrown grapple (`takedamage DAMAGE_AIM`, `SOLID_CORPSE`), see
    /// [`Arsenal::damage_grapple`].
    Grapple,
}

/// A box that can be hit, in world coordinates.
#[derive(Debug, Clone, Copy)]
pub struct Body {
    pub target: Target,
    pub mins: Vec3,
    pub maxs: Vec3,
    /// Where splash force is aimed from: the eyes for the shooter, the
    /// box centre for others.
    pub center: Vec3,
    /// A dead player's body (`SOLID_CORPSE`): it can be shot, but does not
    /// set off hagar mines nor take head shots.
    pub corpse: bool,
    /// Wearing armour: bullets stop in it rather than going through.
    pub armored: bool,
    /// On fire: the fireball's lasers prefer those who are not.
    pub burning: bool,
}

/// Damage and push for a target.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    pub target: Target,
    pub damage: f32,
    /// Force before `damageforcescale`.
    pub force: Vec3,
    /// Where it landed (`hitloc`): a shot's point of impact, a blast's
    /// nearest point of the box; blood and gibs spray from there.
    pub at: Vec3,
    /// The weapon that dealt it, for the accuracy (`DEATH_WEAPONOF`);
    /// `None` for damage no weapon accounts for.
    pub weapon: Option<&'static str>,
}

/// A weapon's name as a static string, if it is one.
pub fn weapon_name(name: &str) -> Option<&'static str> {
    PRIORITY.iter().copied().find(|w| *w == name)
}

/// Line of sight through the world only (brushes and movers):
/// `(start, end) -> (fraction, end, normal of the wall hit)`.
pub type WorldTrace<'a> = dyn Fn(Vec3, Vec3) -> (f32, Vec3, Vec3) + 'a;

/// What hit a wall or player, for the impact effect (`EFFECT_IMPACT_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImpactKind {
    Laser,
    Pellet,
    /// An uzi bullet (`EFFECT_IMPACT_BULLET`).
    Bullet,
    Rocket,
    Grenade,
    /// The electro's beam (`EFFECT_IMPACT_PLASMA`).
    Plasma,
    /// The electro's ball (`EFFECT_IMPACT_PLASMA_BALL`).
    PlasmaBall,
    /// A ball set off by a beam or another combo
    /// (`EFFECT_IMPACT_PLASMA_COMBO`).
    PlasmaCombo,
    /// The crylink's secondary (`EFFECT_IMPACT_CRYLINK`).
    Crylink,
    /// The crylink's primary and its bounces (`EFFECT_IMPACT_CRYLINK_BIG`).
    CrylinkBig,
    /// The nex rail on a wall (`EFFECT_IMPACT_NEX`).
    Nex,
    /// A hagar missile (`PROJECTILE_HAGAR`, `EFFECT_IMPACT_HAGAR`).
    Hagar,
    /// A hagar sticky mine (`PROJECTILE_HAGAR_STICK`), drawn larger.
    HagarMine,
    /// An HLAC bolt (`PROJECTILE_HLAC`, `EFFECT_IMPACT_LASER`).
    Hlac,
    /// A fire mine (`PROJECTILE_FIREMINE`): a `firemine` trail, no model.
    /// It never explodes: it vanishes.
    FireMine,
    /// A fireball (`PROJECTILE_FIREBALL`, `EFFECT_IMPACT_FIREBALL`): a
    /// `fireball` trail, no model.
    Fireball,
    /// A super shotgun pellet (`PROJECTILE_BULLET_BIG`); on walls it shows
    /// the shotgun's `EFFECT_IMPACT_PELLET`.
    BigPellet,
    /// The grapple, `models/hook.md3`; it shows `grapple_impact` where it
    /// latches.
    Hook,
    /// A Port-O-Launch ball (`PROJECTILE_PORTO_RED`, `_BLUE`): a grenade's
    /// model 4 times its size, tinted, with a `TR_WIZSPIKE` trail. They
    /// fly in [`crate::portals`], never in the arsenal, and show no
    /// impact effect.
    PortoRed,
    PortoBlue,
    /// A gravity bomb (`PROJECTILE_HOOKBOMB`), a grenade's model and
    /// trail; `EFFECT_IMPACT_HOOKBOOMB` where it lands.
    HookBomb,
    /// The flak's bomb (`PROJECTILE_RM_FLAK_BOMB`), a grenade's model and
    /// trail. It shows no impact: touching anything, it bursts into
    /// pellets with a `hagar_explode` effect.
    FlakBomb,
    /// The pry axe on a wall (`EFFECT_IMPACT_RM_PRYAXE`): `hagar_bounce`
    /// with a count of 5; thrown, `models/weapons/pryaxe2_thrown.md3`.
    PryAxe,
}

impl ImpactKind {
    /// The announcer line of a direct hit on a player in the air, and
    /// whether the player must be alive (`deadflag == DEAD_NO`; the
    /// rocket does not check it): `weapon_rocketlauncher_explode`,
    /// `weapon_grenadelauncher_explode`, `weapon_electro_explode`.
    pub fn airshot(self) -> Option<(&'static str, bool)> {
        match self {
            ImpactKind::Rocket => Some(("announcer/male/airshot.wav", false)),
            ImpactKind::Grenade => Some(("announcer/male/airshot.wav", true)),
            ImpactKind::Plasma | ImpactKind::PlasmaBall => Some(("announcer/male/electrobitch.wav", true)),
            _ => None,
        }
    }

    /// The sound the client loops on a flying projectile
    /// (`projectile_read`), if any.
    pub fn fly_sound(self) -> Option<&'static str> {
        match self {
            ImpactKind::Rocket => Some("weapons/rocket_fly.wav"),
            ImpactKind::PlasmaBall => Some("weapons/electro_fly.wav"),
            ImpactKind::Fireball => Some("weapons/fireball_fly2.wav"),
            ImpactKind::FireMine => Some("weapons/fireball_fly.wav"),
            _ => None,
        }
    }

    /// `effect_impact_read`: the `effectinfo.txt` effect, how far off the
    /// wall it starts, and whether it moves away at `backoff * 1000`.
    pub fn effect(self) -> (&'static str, f32, bool) {
        match self {
            ImpactKind::Laser | ImpactKind::Hlac => ("laser_impact", 6.0, true),
            ImpactKind::Pellet | ImpactKind::BigPellet => ("shotgun_impact", 2.0, true),
            ImpactKind::Hook => ("grapple_impact", 0.0, false),
            // No effect: they never reach the impacts.
            ImpactKind::PortoRed | ImpactKind::PortoBlue | ImpactKind::FlakBomb => ("", 0.0, false),
            ImpactKind::HookBomb => ("hookbomb_explode", 2.0, false),
            ImpactKind::PryAxe => ("hagar_bounce", 0.0, true),
            ImpactKind::Bullet => ("machinegun_impact", 2.0, true),
            ImpactKind::Rocket => ("rocket_explode", 12.0, false),
            ImpactKind::Grenade => ("grenade_explode", 12.0, false),
            ImpactKind::Plasma => ("electro_impact", 6.0, false),
            ImpactKind::PlasmaBall => ("electro_ballexplode", 6.0, false),
            ImpactKind::PlasmaCombo => ("electro_combo", 6.0, false),
            ImpactKind::Crylink => ("crylink_impact", 2.0, false),
            ImpactKind::CrylinkBig => ("crylink_impactbig", 2.0, false),
            ImpactKind::Nex => ("nex_impact", 6.0, false),
            ImpactKind::Hagar | ImpactKind::HagarMine => ("hagar_explode", 6.0, false),
            // Mines never explode; given the fireball's for completeness.
            ImpactKind::Fireball | ImpactKind::FireMine => ("fireball_explode", 16.0, false),
        }
    }

    /// `effect_impact_read`'s sound and its attenuation, played with
    /// `VOL_BASE` 2 units off the wall; `r` is its `prandom()`, 0 to 1.
    /// Pellets and bullets ricochet only one time in five. The grapple
    /// latching plays `hook_impact` (`hook_stop`).
    pub fn sound(self, r: f32) -> Option<(&'static str, f32)> {
        let name = match self {
            ImpactKind::Laser | ImpactKind::Hlac => "weapons/laserimpact.wav",
            ImpactKind::Pellet | ImpactKind::BigPellet | ImpactKind::Bullet => match r {
                r if r < 0.05 => "weapons/ric1.wav",
                r if r < 0.1 => "weapons/ric2.wav",
                r if r < 0.2 => "weapons/ric3.wav",
                _ => return None,
            },
            ImpactKind::Grenade => "weapons/grenade_impact.wav",
            ImpactKind::Plasma | ImpactKind::PlasmaBall => "weapons/electro_impact.wav",
            ImpactKind::PlasmaCombo => "weapons/electro_impact_combo.wav",
            ImpactKind::Crylink => "weapons/crylink_impact2.wav",
            ImpactKind::CrylinkBig => "weapons/crylink_impact.wav",
            ImpactKind::Nex => "weapons/neximpact.wav",
            ImpactKind::Hagar | ImpactKind::HagarMine => match r {
                r if r < 0.15 => "weapons/hagexp1.wav",
                r if r < 0.7 => "weapons/hagexp2.wav",
                _ => "weapons/hagexp3.wav",
            },
            ImpactKind::Rocket => "weapons/rocket_impact.wav",
            ImpactKind::HookBomb => "weapons/hookbomb_impact.wav",
            // "long range boom".
            ImpactKind::Fireball => return Some(("weapons/fireball_impact2.wav", ATTN_NORM * 0.25)),
            // `floor(random() * 3) + 1`.
            ImpactKind::PryAxe => ["weapons/pryaxe_impact1.wav", "weapons/pryaxe_impact2.wav", "weapons/pryaxe_impact3.wav"][((r * 3.0) as usize).min(2)],
            ImpactKind::Hook => "weapons/hook_impact.wav",
            ImpactKind::FireMine | ImpactKind::PortoRed | ImpactKind::PortoBlue | ImpactKind::FlakBomb => return None,
        };
        Some((name, ATTN_NORM))
    }

    /// The effect's count (`pointparticles`' last argument).
    pub fn count(self) -> f32 {
        if self == ImpactKind::PryAxe { 5.0 } else { 1.0 }
    }

    /// Whether the effect backs off along the wall's normal when one is
    /// found near the impact (`effect_impact_read`); the nex's always
    /// backs off along the rail.
    pub fn uses_wall_normal(self) -> bool {
        self != ImpactKind::Nex
    }

    /// The trail a projectile leaves (`client/projectile.qc`), if any.
    pub fn trail(self) -> Option<&'static str> {
        match self {
            ImpactKind::Rocket => Some("TR_ROCKET"),
            ImpactKind::Grenade | ImpactKind::HookBomb | ImpactKind::FlakBomb => Some("TR_KNIGHTSPIKE"),
            ImpactKind::Plasma | ImpactKind::PlasmaBall | ImpactKind::PlasmaCombo => Some("TR_NEXUIZPLASMA"),
            ImpactKind::Crylink | ImpactKind::CrylinkBig => Some("TR_CRYLINKPLASMA"),
            ImpactKind::Hagar | ImpactKind::HagarMine => Some("TR_GRENADE"),
            ImpactKind::FireMine => Some("firemine"),
            ImpactKind::Fireball => Some("fireball"),
            ImpactKind::PortoRed | ImpactKind::PortoBlue => Some("TR_WIZSPIKE"),
            ImpactKind::Laser | ImpactKind::Pellet | ImpactKind::Bullet | ImpactKind::Nex | ImpactKind::Hlac | ImpactKind::BigPellet | ImpactKind::Hook | ImpactKind::PryAxe => None,
        }
    }
}

/// Where a shot ended: the point, the direction back from what it hit,
/// opposite the flight (the game takes the wall's normal when it finds
/// one), and the kind of shot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Impact {
    pub at: Vec3,
    pub backoff: Vec3,
    pub kind: ImpactKind,
}

/// Where the shooter is and looks.
/// The first-person animation scene of the weapon in hand
/// (`weapon_thinkf`'s frame): an index into its `h_*.dpm.framegroups`
/// with the default `anim_*` of `weapon_register` (no `.animinfo` file
/// exists).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewScene {
    Fire1 = 0,
    Fire2 = 1,
    Idle = 2,
    Reload = 3,
}

/// What the first-person weapon shows (`weapon_model_think`).
#[derive(Debug, Clone, PartialEq)]
pub struct WeaponView {
    /// The weapon drawn: the old one while it goes down, the new one as
    /// it comes up.
    pub weapon: String,
    pub scene: ViewScene,
    /// Seconds into the scene.
    pub seconds: f32,
    /// How far down it is turned, 0 to 1: its pitch is `-90 * f * f`
    /// degrees (`WEAPON_STATE_DROP` and `_RAISE`).
    pub lowered: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct Aim {
    pub eye: Vec3,
    pub forward: Vec3,
    pub velocity: Vec3,
    /// Crouched and on the ground (`self.crouch` and
    /// `FLAG_ONGROUND_OR_SLICK`): the HLAC spreads less.
    pub crouching: bool,
    /// The crouch key (`BUTTON_CROUCH`): the hook keeps its grapple.
    pub crouch_key: bool,
}

/// Weapons this module can fire.
fn fires(name: &str) -> bool {
    matches!(name, "laser" | "shotgun" | "uzi" | "campingrifle" | "grenadelauncher" | "electro" | "crylink" | "hlac" | "nex" | "hagar" | "rocketlauncher" | "fireball" | "supershotgun" | "chainsaw" | "tuba" | "hook" | "porto" | "zapper" | "flak" | "pryaxe")
}

/// Weapon slot keys (`i` in `WEAPON_REGISTER`): `1` laser, `2` shotgun,
/// `3` uzi and rifle, and so on.
pub fn slot(name: &str) -> u8 {
    match name {
        "laser" | "tuba" | "pryaxe" | "chainsaw" => 1,
        "shotgun" => 2,
        "uzi" | "campingrifle" => 3,
        "grenadelauncher" => 4,
        "electro" | "zapper" => 5,
        "crylink" | "hlac" => 6,
        "nex" | "minstanex" => 7,
        "hagar" | "supershotgun" | "flak" => 8,
        "rocketlauncher" | "fireball" => 9,
        // "hook" and "porto", and anything unknown.
        _ => 0,
    }
}

/// The default `cl_weaponpriority` ("11 9 16 7 4 18 13 17 8 6 15 3 5 14
/// 2 1 12 10 19"), by entity name: the flak and the pry axe share their
/// numbers with the super shotgun and the chainsaw.
/// Every sound the weapons and their impacts play (their
/// `WEAPON_REQUEST_PRECACHE` and `effect_impact`'s), to load with the map.
pub const SOUNDS: &[&str] = &[
    "weapons/lasergun_fire.wav",
    "weapons/shotgun_fire.wav",
    "weapons/uzi_fire.wav",
    "weapons/campingrifle_fire.wav",
    "weapons/campingrifle_fire2.wav",
    "weapons/grenade_fire.wav",
    "weapons/electro_fire.wav",
    "weapons/electro_fire2.wav",
    "weapons/crylink_fire.wav",
    "weapons/crylink_fire2.wav",
    "weapons/nexfire.wav",
    "weapons/hagar_fire.wav",
    "weapons/rocket_fire.wav",
    "weapons/rocket_det.wav",
    "weapons/fireball_fire.wav",
    "weapons/fireball_fire2.wav",
    "weapons/fireball_prefire2.wav",
    "weapons/hookbomb_fire.wav",
    "weapons/hook_fire.wav",
    "porto/fire.wav",
    "weapons/laserimpact.wav",
    "weapons/ric1.wav",
    "weapons/ric2.wav",
    "weapons/ric3.wav",
    "weapons/grenade_impact.wav",
    "weapons/electro_impact.wav",
    "weapons/electro_impact_combo.wav",
    "weapons/crylink_impact.wav",
    "weapons/crylink_impact2.wav",
    "weapons/neximpact.wav",
    "weapons/hagexp1.wav",
    "weapons/hagexp2.wav",
    "weapons/hagexp3.wav",
    "weapons/rocket_impact.wav",
    "weapons/hookbomb_impact.wav",
    "weapons/fireball_impact2.wav",
    "weapons/hook_impact.wav",
    "weapons/rocket_fly.wav",
    "weapons/electro_fly.wav",
    "weapons/fireball_fly.wav",
    "weapons/fireball_fly2.wav",
    "weapons/electro_bounce.wav",
    "weapons/grenade_bounce1.wav",
    "weapons/grenade_bounce2.wav",
    "weapons/grenade_bounce3.wav",
    "weapons/grenade_bounce4.wav",
    "weapons/grenade_bounce5.wav",
    "weapons/grenade_bounce6.wav",
    NULL_SOUND,
    "weapons/weapon_switch.wav",
    "weapons/unavailable.wav",
    "porto/create.wav",
    "porto/bounce.wav",
    "porto/unsupported.wav",
    "porto/expire.wav",
    "porto/explode.wav",
    "weapons/campingrifle_reload.wav",
    "weapons/rocket_mode.wav",
    "weapons/strength_fire.wav",
    CHAINSAW_ACTIVE,
];

/// Sounds of the DLC weapons (the Zapper, the Pry Axe): QuakeC loads them
/// with `dlc_precache_sound`, only when the server's DLC packages are
/// there, so they are loaded without a complaint when missing.
pub const DLC_SOUNDS: &[&str] = &[
    "weapons/zapper_fire.wav",
    "weapons/swing.wav",
    "weapons/pryaxe_impact1.wav",
    "weapons/pryaxe_impact2.wav",
    "weapons/pryaxe_impact3.wav",
    "weapons/zapper_fly.wav",
    "misc/arc1.wav",
    "misc/arc2.wav",
];

/// Every weapon, in the order a new one is preferred.
pub const PRIORITY: [&str; 21] = [
    "minstanex",
    "rocketlauncher",
    "fireball",
    "nex",
    "grenadelauncher",
    "zapper",
    "hlac",
    "supershotgun",
    "flak",
    "hagar",
    "crylink",
    "campingrifle",
    "uzi",
    "electro",
    "tuba",
    "shotgun",
    "laser",
    "hook",
    "porto",
    "chainsaw",
    "pryaxe",
];

/// `weapon_next_on_impulse`: the weapon a slot key picks among those
/// `carried`, in priority order: the one after `current` when it is of
/// that slot, else the first. With `g_weapon_switch_to_empty 0`, only
/// weapons with ammunition for their cheaper fire count
/// (`weapon_ammo_limits`).
pub fn weapon_on_impulse(slot_key: u8, carried: &[String], current: &str, ammo: &[f32], p: &Params) -> Option<String> {
    let usable = |name: &str| has_ammo_for(name, ammo, p);
    let mut first = None;
    let mut next = false;
    for name in PRIORITY.iter().filter(|n| slot(n) == slot_key && carried.iter().any(|c| c == *n) && usable(n)) {
        if next {
            return Some(name.to_string());
        }
        first.get_or_insert(*name);
        next = *name == current;
    }
    first.map(str::to_string)
}

/// `weapon_carried`'s ammunition check with `g_weapon_switch_to_empty 0`:
/// enough for the weapon's cheaper fire (`weapon_ammo_limits`).
fn has_ammo_for(name: &str, ammo: &[f32], p: &Params) -> bool {
    let needs = [ammo_per_shot(name, p, false), ammo_per_shot(name, p, true)];
    let least = needs.iter().flatten().filter(|(_, n)| *n > 0.0).min_by(|a, b| a.1.total_cmp(&b.1));
    least.is_none_or(|&(kind, n)| ammo.get(kind).is_some_and(|&have| have >= n))
}

/// `weaypon_cycle_get`'s complaint for a slot key (`complain` 1): unless
/// the key moved on to the next usable weapon after `current`, it counts
/// the slot's weapons placed on the map (`weapon_spawned_list`, from
/// `spawned`) or `carried`, steps `complain_index` through them, and the
/// weapon it lands on complains if not carried or without ammunition.
/// Returns whether `weapons/unavailable.wav` plays (`sound_play2`). So a
/// slot with a weapon still on the map can complain every other press
/// even while another of its weapons is in hand, as in the game.
pub fn slot_key_complains(slot_key: u8, carried: &[String], spawned: &[String], current: &str, ammo: &[f32], p: &Params, complain_index: &mut u32) -> bool {
    let has = |list: &[String], n: &str| list.iter().any(|c| c == n);
    let listed: Vec<&str> = PRIORITY.iter().copied().filter(|n| slot(n) == slot_key && (has(spawned, n) || has(carried, n))).collect();
    let usable = |n: &str| has(carried, n) && has_ammo_for(n, ammo, p);
    // The early return: the usable weapon after `current`.
    let mut next = false;
    for n in listed.iter().copied().filter(|n| usable(n)) {
        if next {
            return false;
        }
        next = n == current;
    }
    *complain_index += 1;
    if listed.is_empty() {
        return false;
    }
    // `c = math_mod(index, c) + 1`, then the c-th listed weapon.
    let pick = listed[*complain_index as usize % listed.len()];
    !usable(pick)
}

#[derive(Debug, Clone)]
struct Projectile {
    kind: ImpactKind,
    /// The weapon that fired it, for the accuracy.
    weapon: Option<&'static str>,
    /// Where it was fired from, for drawing its trace.
    start: Vec3,
    origin: Vec3,
    velocity: Vec3,
    die_at: f32,
    splash: Splash,
    /// Rockets: the last one fired (`lastrocket`), steered while the
    /// primary is held.
    last: bool,
    /// Rockets: when steering may start (`pushltime`) and when a remote
    /// detonation is allowed (`spawnshieldtime`).
    guide_from: f32,
    detonate_from: f32,
    /// Rockets: asked to detonate (`rl_detonate_later`).
    detonate: bool,
    /// Health left (0 for projectiles that cannot be damaged), when it
    /// ran out (it explodes at a later step), and `damageforcescale`.
    health: f32,
    shot_down_at: Option<f32>,
    force_scale: f32,
    /// Grenades: falls with gravity; bounces (`MOVETYPE_BOUNCE`) rather
    /// than exploding on walls; resting on a floor.
    gravity: bool,
    bounce: bool,
    on_ground: bool,
    /// Crylink: mirrored off walls without gravity
    /// (`MOVETYPE_BOUNCEMISSILE`), `wall_bounces` times before exploding
    /// on the next wall, splashing at `bounce_splash` times its strength
    /// on each bounce; after one it can hit its shooter.
    reflect: bool,
    wall_bounces: u32,
    bounce_splash: f32,
    hits_owner: bool,
    /// Crylink: when its velocity becomes the second value, unless it
    /// bounced first (`weapon_crylink_velocity_change`).
    straighten: Option<(f32, Vec3)>,
    /// Hagar mines: stick to the first wall (`projectile_stick`), and
    /// have stuck.
    stick: bool,
    stuck: bool,
    /// Fire mines and fireballs: the fire set around every 0.1 s, and
    /// when next; fire mines: thinks in a row far from the shooter
    /// (`cnt`).
    laser: Option<FireLaser>,
    next_think: f32,
    far_count: u32,
    /// The direction it last moved in and when it was fired, for drawing.
    heading: Vec3,
    born: f32,
    /// Multiplies gravity (`gravity` of the entity): 5 for a gravity bomb.
    gravity_scale: f32,
    /// The normal of the last wall it stopped on (`trace_plane_normal` in
    /// its touch), for the flak's bomb.
    touch_normal: Vec3,
    /// Its entity for the sounds: 0 until [`Arsenal::sound_projectiles`]
    /// numbers it.
    id: u32,
    /// Bounced off a wall in the last step (`MOVETYPE_BOUNCE` touches).
    bounced: bool,
    /// Rockets: steered once already (`count`), for the guide sound.
    guided: bool,
}

impl Projectile {
    /// A projectile without the rocket's guiding, detonation and health.
    fn new(kind: ImpactKind, origin: Vec3, velocity: Vec3, die_at: f32, splash: Splash) -> Self {
        Self {
            weapon: None,
            kind,
            start: origin,
            origin,
            velocity,
            die_at,
            splash,
            last: false,
            guide_from: 0.0,
            detonate_from: 0.0,
            detonate: false,
            health: 0.0,
            shot_down_at: None,
            force_scale: 0.0,
            gravity: false,
            bounce: false,
            on_ground: false,
            reflect: false,
            wall_bounces: 0,
            bounce_splash: 0.0,
            hits_owner: false,
            straighten: None,
            stick: false,
            stuck: false,
            laser: None,
            next_think: 0.0,
            far_count: 0,
            heading: velocity,
            born: 0.0,
            gravity_scale: 1.0,
            touch_normal: Vec3::ZERO,
            id: 0,
            bounced: false,
            guided: false,
        }
    }
}

/// A projectile in flight, for drawing.
#[derive(Debug, Clone, Copy)]
pub struct Flying {
    pub kind: ImpactKind,
    pub origin: Vec3,
    /// Units per second; drawing uses `heading`, the tests read it.
    #[cfg_attr(not(test), allow(dead_code))]
    pub velocity: Vec3,
    /// The direction the model faces: its last direction of flight
    /// (`vectoangles(velocity)`, kept while it rests).
    pub heading: Vec3,
    /// Degrees it has turned about its own up axis: a bouncing grenade
    /// spins at -1000°/s while in the air (`client/projectile.qc`).
    pub spin: f32,
    /// Where it was fired from.
    pub start: Vec3,
}

/// A projectile's path during one step, for its trail.
#[derive(Debug, Clone, Copy)]
pub struct TrailStep {
    pub effect: &'static str,
    pub from: Vec3,
    pub to: Vec3,
    pub velocity: Vec3,
}

/// `MOVETYPE_BOUNCE`'s `bouncefactor` and `bouncestop` defaults.
const BOUNCE_FACTOR: f32 = 0.5;
const BOUNCE_STOP: f32 = 60.0 / 800.0;
/// Spin of a bouncing grenade, degrees per second.
const GRENADE_SPIN: f32 = -1000.0;

/// The shooter's weapon state and the projectiles in flight.
pub struct Arsenal {
    /// The weapon in hand.
    pub current: String,
    /// The weapon being switched to and when it is in hand.
    switching: Option<(String, f32)>,
    /// Whether the shooter has the strength powerup (`IT_STRENGTH`), set
    /// each frame by the caller; only its fire sound is ported.
    pub strength: bool,
    /// `lastshot_time`: the last frame a shot sounded.
    last_shot_time: f32,
    /// `punchangle_x`, degrees (negative looks up): see [`Arsenal::punch`].
    punch: f32,
    /// When the weapon in hand starts going down for a switch
    /// (`WEAPON_STATE_READY` to `_DROP`), which sounds.
    lowering_at: Option<f32>,
    /// The weapon before the last switch (`cnt`).
    previous: String,
    /// `WEAPON_ATTACK_FINISHED`.
    attack_finished: f32,
    /// The last first-person scene set by an attack or a reload, and
    /// when (`anim_set` in `weapon_thinkf`).
    view_scene: (ViewScene, f32),
    /// End of the current firing animation (`weapon_thinkf`).
    ready_at: f32,
    /// Shots left in a shotgun burst and when the next one fires.
    burst: Option<(u8, f32)>,
    /// The same for a hagar burst (`weapon_hagar_burst_2`, `_3`).
    hagar_burst: Option<(u32, f32)>,
    /// When a held HLAC primary next fires or stops, and its
    /// `bulletcounter` (`weapon_hlack_fire1_02`).
    hlac_stream: Option<(f32, u32)>,
    /// The rifle's magazine (`campingrifle_ammoclip`).
    rifle_clip: Clip,
    /// The flak's magazine (`flak_ammoclip`) and its primary's charge,
    /// unbounded above (`flak_charge`, bounded when used).
    flak_clip: Clip,
    flak_charge: f32,
    /// When a rifle shot's animation ends, to reload an emptied magazine
    /// then (`weapon_campingrifle_checkreloadandready`).
    rifle_check_at: Option<f32>,
    /// The reload key was pressed (`WEAPON_REQUEST_RELOAD`).
    reload_requested: bool,
    /// The fireball's next charging frame and when (`_frame1` to
    /// `_frame4`, which fires).
    fireball_charge: Option<(u32, f32)>,
    /// When the super shotgun's secondary fires its second barrel
    /// (`weapon_supershotgun_attack2`).
    second_barrel: Option<f32>,
    /// Fire mines thrown since the fireball was taken (`bulletcounter`),
    /// for the point they leave from.
    fire_mine_count: u32,
    /// Fire to set, and effects to start, not yet taken.
    burns: Vec<Burn>,
    effects: Vec<PointEffect>,
    /// The casings thrown since the last [`Arsenal::take_casings`].
    casings: Vec<Casing>,
    /// The flash models shown since the last
    /// [`Arsenal::take_flash_models`].
    flash_models: Vec<FlashModel>,
    /// The blasts (`damage_radius`) since the last
    /// [`Arsenal::take_blasts`]: where and how strong.
    blasts: Vec<(Vec3, Splash)>,
    /// When a held uzi primary next fires or stops
    /// (`weapon_uzi_fire1_02`).
    uzi_stream: Option<f32>,
    /// When a held chainsaw next saws (`weapon_chainsaw_attack`).
    chainsaw_stream: Option<f32>,
    /// When a chainsaw swing's `weapon_chainsaw_ready` silences it.
    chainsaw_quiet_at: Option<f32>,
    /// `chainsaw_last_hit`: no chainsaw primary hit before then.
    chainsaw_last_hit: f32,
    /// Melee swings going on: they last beyond a weapon switch.
    swings: Vec<Swing>,
    /// The pry axe's strike to come and whether it is the secondary's
    /// (`weapon_thinkf` with `_delay`), and the axe thrown, if any
    /// (`pryaxe_throwed`).
    axe_swing: Option<(f32, bool)>,
    axe: Option<ThrownAxe>,
    /// Sounds played since [`Arsenal::take_sounds`].
    sounds: Vec<SoundEvent>,
    /// The last projectile id given, and the projectiles playing a loop.
    projectile_id: u32,
    looping: Vec<u32>,
    /// The id the zapper's beam sounds from while on.
    zapper_sound: Option<u32>,
    /// Hits to praise since [`Arsenal::take_praises`].
    praises: Vec<Praise>,
    /// Shots fired by weapon (`weapon_score_fires`' `maxhits`).
    fired: Vec<(&'static str, f32)>,
    /// The grapple out, if any (`self.hook`).
    grapple: Option<Grapple>,
    /// `HOOK_WAITING_FOR_RELEASE`: no new grapple until the button is
    /// released.
    hook_waiting: bool,
    /// When latched cells start to burn, and burnt up to
    /// (`hook_time_fueldecrease`).
    hook_fuel_from: f32,
    /// Gravity bombs pulling.
    pulls: Vec<Pull>,
    /// Whether a red and a blue Port-O-Launch ball fly
    /// (`porto_current_in`, `_out`), set by the caller before
    /// [`Arsenal::think`]: no second one of a colour meanwhile.
    pub porto_flying: (bool, bool),
    /// Balls thrown, not yet taken by [`Arsenal::take_porto_shots`].
    porto_shots: Vec<PortoShot>,
    /// The zapper's beam (`zapper_beam`): when it last hurt
    /// (`lastdamage`) and where it ends.
    zapper_beam: Option<(f32, Vec3)>,
    /// Zapper lightning segments not yet taken by
    /// [`Arsenal::take_lightning`].
    lightning: Vec<(Vec3, Vec3)>,
    /// `g_balance_weaponswitchdelay`.
    switch_delay: f32,
    time: f32,
    last_think: f32,
    projectiles: Vec<Projectile>,
    seed: u32,
    /// Explosions not yet taken by [`Arsenal::take_impacts`].
    impacts: Vec<Impact>,
    /// Rocket moves not yet taken by [`Arsenal::take_trails`].
    trails: Vec<TrailStep>,
    /// The rocket launcher's primary was released since its last shot.
    rl_release: bool,
}

/// The ammunition a weapon fires and how much a primary (or secondary)
/// shot takes: indices into the ammunition array are
/// [`crate::pickups::Ammo`].
fn ammo_per_shot(name: &str, p: &Params, secondary: bool) -> Option<(usize, f32)> {
    use crate::pickups::Ammo;
    match name {
        "electro" => Some((Ammo::Cells as usize, if secondary { p.electro_balls.ammo } else { p.electro_beam.ammo })),
        "crylink" => Some((Ammo::Cells as usize, if secondary { p.crylink_secondary.ammo } else { p.crylink_primary.ammo })),
        "nex" => Some((Ammo::Cells as usize, p.nex.ammo)),
        "fireball" => Some((Ammo::Rockets as usize, if secondary { p.fireball.ammo } else { p.fire_mines.ammo })),
        "hlac" => Some((Ammo::Cells as usize, if secondary { p.hlac_secondary.ammo } else { p.hlac_primary.ammo })),
        "hagar" => Some((Ammo::Rockets as usize, if secondary { p.hagar_secondary.ammo } else { p.hagar_primary.ammo })),
        "shotgun" => Some((Ammo::Shells as usize, p.shotgun_primary.ammo)),
        "supershotgun" => Some((Ammo::Shells as usize, if secondary { p.supershotgun_secondary.ammo } else { p.supershotgun_primary.ammo })),
        "uzi" => Some((Ammo::Nails as usize, p.uzi_first.ammo)),
        "hook" => Some((Ammo::Cells as usize, if secondary { p.hook.bomb_ammo } else { p.hook.fuel })),
        "zapper" => Some((Ammo::Cells as usize, if secondary { p.zapper.secondary_ammo } else { p.zapper.ammo })),
        "flak" => Some((Ammo::Shells as usize, if secondary { p.flak.secondary_ammo } else { p.flak.ammo })),
        "campingrifle" => Some((Ammo::Nails as usize, if secondary { p.rifle_secondary.ammo } else { p.rifle_primary.ammo })),
        "rocketlauncher" => Some((Ammo::Rockets as usize, p.rocket.ammo)),
        "grenadelauncher" => Some((Ammo::Rockets as usize, p.grenade_primary.ammo)),
        _ => None,
    }
}

/// The rifle's cheaper fire, in nails.
fn rifle_per_shot(p: &Params) -> f32 {
    p.rifle_primary.ammo.min(p.rifle_secondary.ammo)
}

/// The flak's cheaper fire, in shells.
fn flak_per_shot(p: &Params) -> f32 {
    p.flak.ammo.min(p.flak.secondary_ammo)
}

const SHELLS: usize = crate::pickups::Ammo::Shells as usize;
const NAILS: usize = crate::pickups::Ammo::Nails as usize;
const ROCKETS: usize = crate::pickups::Ammo::Rockets as usize;
const CELLS: usize = crate::pickups::Ammo::Cells as usize;

impl Arsenal {
    pub fn new(weapon: &str, p: &Params) -> Self {
        Self {
            switch_delay: p.switch_delay,
            current: weapon.to_string(),
            switching: None,
            lowering_at: None,
            strength: false,
            last_shot_time: -1.0,
            punch: 0.0,
            previous: "laser".into(),
            attack_finished: 0.0,
            view_scene: (ViewScene::Idle, 0.0),
            ready_at: 0.0,
            burst: None,
            uzi_stream: None,
            chainsaw_stream: None,
            chainsaw_quiet_at: None,
            chainsaw_last_hit: 0.0,
            swings: Vec::new(),
            axe_swing: None,
            axe: None,
            sounds: Vec::new(),
            projectile_id: 0,
            looping: Vec::new(),
            zapper_sound: None,
            praises: Vec::new(),
            fired: Vec::new(),
            grapple: None,
            hook_waiting: false,
            hook_fuel_from: 0.0,
            pulls: Vec::new(),
            porto_flying: (false, false),
            porto_shots: Vec::new(),
            zapper_beam: None,
            lightning: Vec::new(),
            hagar_burst: None,
            hlac_stream: None,
            // `weapon_clip_reset`: full at spawn.
            rifle_clip: Clip::full(&p.rifle),
            flak_clip: Clip::full(&p.flak.magazine),
            flak_charge: 0.0,
            rifle_check_at: None,
            reload_requested: false,
            fireball_charge: None,
            second_barrel: None,
            fire_mine_count: 0,
            burns: Vec::new(),
            effects: Vec::new(),
            casings: Vec::new(),
            flash_models: Vec::new(),
            blasts: Vec::new(),
            time: 0.0,
            last_think: 0.0,
            projectiles: Vec::new(),
            impacts: Vec::new(),
            trails: Vec::new(),
            rl_release: true,
            seed: 0x6d2b_79f5,
        }
    }

    /// Where laser shots exploded and pellets hit walls since the last
    /// call, for the impact effects.
    pub fn take_impacts(&mut self) -> Vec<Impact> {
        std::mem::take(&mut self.impacts)
    }

    /// `punchangle_x`, in degrees: the shots' recoil, added to the drawn
    /// view's pitch only (negative looks up); the aim does not move.
    pub fn punch(&self) -> f32 {
        self.punch
    }

    /// The flak's charge while it charges, unbounded
    /// (`weapon_flak_charge_indicator_customize`: shown while `flak_charge`
    /// is not 0).
    pub fn flak_indicator(&self) -> Option<f32> {
        (self.current == "flak" && self.flak_charge != 0.0).then_some(self.flak_charge)
    }

    /// Where the zapper's beam ends while it is on.
    pub fn zapper_end(&self) -> Option<Vec3> {
        self.zapper_beam.map(|(_, end)| end)
    }

    /// The zapper's lightning segments since the last call, from and to
    /// (`NET_TE_CSQC_ZAPPERLIGHTNING`).
    pub fn take_lightning(&mut self) -> Vec<(Vec3, Vec3)> {
        std::mem::take(&mut self.lightning)
    }

    /// Port-O-Launch balls thrown since the last call.
    pub fn take_porto_shots(&mut self) -> Vec<PortoShot> {
        std::mem::take(&mut self.porto_shots)
    }

    /// Rocket moves since the last call, for their trails.
    pub fn take_trails(&mut self) -> Vec<TrailStep> {
        std::mem::take(&mut self.trails)
    }

    /// Projectiles in flight, for drawing. A ball about to go off as a
    /// combo is still drawn as a ball.
    pub fn projectiles(&self) -> impl Iterator<Item = Flying> + '_ {
        let grapple = self.grapple.map(|g| Flying {
            kind: ImpactKind::Hook,
            origin: g.origin,
            velocity: g.velocity,
            heading: g.heading,
            spin: 0.0,
            start: g.origin,
        });
        self.projectiles
            .iter()
            .map(|p| Flying {
                kind: if p.kind == ImpactKind::PlasmaCombo { ImpactKind::PlasmaBall } else { p.kind },
                origin: p.origin,
                velocity: p.velocity,
                heading: p.heading,
                // Only bouncing grenades spin (`projectile_draw`).
                spin: if p.bounce && p.kind == ImpactKind::Grenade { GRENADE_SPIN * (self.time - p.born) } else { 0.0 },
                start: p.start,
            })
            .chain(grapple)
            .chain(self.axe.map(|a| Flying {
                kind: ImpactKind::PryAxe,
                origin: a.origin,
                velocity: a.velocity,
                heading: a.velocity,
                spin: AXE_SPIN * (self.time - a.thrown_at),
                start: a.origin,
            }))
    }

    /// Where a latched grapple pulls from (`hook_get`), for the player's
    /// physics; `None` while it flies or when there is none.
    pub fn hook_anchor(&self) -> Option<Vec3> {
        self.grapple.filter(|g| g.latched.is_some()).map(|g| g.origin)
    }

    /// The player or corpse the grapple holds, which the rope pulls too
    /// (`hook_pull_aiment`).
    pub fn hooked_body(&self) -> Option<Target> {
        self.grapple.and_then(|g| g.latched.flatten()).map(|(t, _, _)| t)
    }

    /// The rope's ends while a grapple is out: the hand, from the eyes
    /// (`'26 9 -16'` forward, right and up, the client's first-person
    /// `hook_shootorg`), and 9 units behind the grapple along its angles
    /// (`hook_think`'s `pos1`).
    pub fn rope(&self, aim: Aim) -> Option<(Vec3, Vec3)> {
        let g = self.grapple?;
        let (right, up) = view_axes(aim.forward);
        let hand = aim.eye + aim.forward * 26.0 + right * 9.0 - up * 16.0;
        Some((hand, g.origin - g.heading.normalize_or_zero() * 9.0))
    }

    /// The weapon in hand, or the one being switched to.
    pub fn wanted(&self) -> &str {
        self.switching.as_ref().map_or(&self.current, |(n, _)| n)
    }

    /// Start switching to `name` (`weapon_switch`), unless already there.
    pub fn switch_to(&mut self, name: &str) {
        let target = self.switching.as_ref().map_or(&self.current, |(n, _)| n);
        if target == name {
            return;
        }
        self.burst = None;
        self.hagar_burst = None;
        self.hlac_stream = None;
        // Switching away interrupts a reload: the magazine stays to
        // reload (`weapon_clip_reload` lets the weapon switch).
        self.rifle_clip.reload_until = None;
        self.flak_clip.reload_until = None;
        self.rifle_check_at = None;
        let lowers = self.time.max(self.ready_at);
        // Changing the wanted weapon while one already goes down does
        // not lower it again.
        if self.switching.is_none() {
            self.lowering_at = Some(lowers);
        }
        let at = lowers + 2.0 * self.switch_delay;
        self.switching = Some((name.to_string(), at));
    }

    /// The next or previous carried weapon by slot order, for the mouse
    /// wheel (`weapnext`, `weapprev`).
    pub fn cycle(&mut self, carried: &[String], step: i32) {
        let mut order: Vec<&String> = carried.iter().collect();
        order.sort_by_key(|n| (slot(n), (*n).clone()));
        let target = self.switching.as_ref().map_or(self.current.clone(), |(n, _)| n.clone());
        let Some(i) = order.iter().position(|n| **n == target) else { return };
        let next = (i as i32 + step).rem_euclid(order.len() as i32) as usize;
        let name = order[next].clone();
        self.switch_to(&name);
    }

    fn random(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed >> 8) as f32 / (1u32 << 24) as f32
    }

    /// `randomvec()`: a random point in the unit ball.
    fn random_vec(&mut self) -> Vec3 {
        loop {
            let v = Vec3::new(self.random(), self.random(), self.random()) * 2.0 - Vec3::ONE;
            if v.length_squared() <= 1.0 {
                return v;
            }
        }
    }

    /// `weapon_prepareattack`: whether `refire` lets the weapon fire now,
    /// and if so, book the next shot.
    fn prepare_attack(&mut self, refire: f32) -> bool {
        if self.switching.is_some() || self.time < self.ready_at || self.attack_finished > self.time {
            return false;
        }
        // Not firing continuously: count from now.
        if self.attack_finished <= self.last_think {
            self.attack_finished = self.time;
        }
        self.attack_finished += refire;
        true
    }

    /// Advance by `dt` with the fire buttons held: switch, fire, move the
    /// projectiles. Returns the damage done this step.
    #[allow(clippy::too_many_arguments)]
    pub fn think(
        &mut self,
        dt: f32,
        primary: bool,
        secondary: bool,
        aim: Option<Aim>,
        ammo: &mut [f32],
        p: &Params,
        gravity: f32,
        world: &WorldTrace,
        bodies: &[Body],
        liquid: &dyn Fn(Vec3) -> bool,
        sky: &dyn Fn(Vec3, Vec3) -> bool,
    ) -> Vec<Hit> {
        self.last_think = self.time;
        self.time += dt;
        // The grapple can be shot like a corpse, 3 units either side.
        let with_grapple: Vec<Body>;
        let bodies = match self.grapple {
            Some(g) => {
                let grapple = Body {
                    target: Target::Grapple,
                    mins: g.origin - Vec3::splat(3.0),
                    maxs: g.origin + Vec3::splat(3.0),
                    center: g.origin,
                    corpse: true,
                    armored: false,
                    burning: false,
                };
                with_grapple = bodies.iter().copied().chain([grapple]).collect();
                &with_grapple[..]
            }
            None => bodies,
        };
        // `SV_PlayerPhysics`: the punch shrinks by 10 degrees a second.
        self.punch = (self.punch + 10.0 * dt).min(0.0);
        let mut hits = Vec::new();
        let ready_before = self.ready_at;
        let reloading_before = (self.rifle_clip.reload_until, self.flak_clip.reload_until);
        // `weapon_frame`, a ready weapon with another wanted: it goes down
        // with `weapon_switch` on `CHAN_WEAPON2` ("so it can't cut off fire
        // sounds").
        if self.lowering_at.is_some_and(|at| self.time >= at) {
            self.lowering_at = None;
            // `weapon_chainsaw(WEAPON_REQUEST_CLEAR)`: its noise stops.
            if self.current == "chainsaw" {
                self.chainsaw_quiet_at = None;
                self.sound(NULL_SOUND, CHAN_WEAPON);
            }
            self.sound("weapons/weapon_switch.wav", CHAN_WEAPON2);
        }
        if self.chainsaw_quiet_at.is_some_and(|at| self.time >= at) {
            self.chainsaw_quiet_at = None;
            self.sound(NULL_SOUND, CHAN_WEAPON);
        }
        if let Some((name, at)) = self.switching.clone() {
            if self.time >= at {
                self.previous = std::mem::replace(&mut self.current, name);
                self.switching = None;
                // `weapon_setup`: `bulletcounter = 0`.
                if self.current == "fireball" {
                    self.fire_mine_count = 0;
                }
                // `weapon_hook(WEAPON_REQUEST_SETUP)`.
                if self.current == "hook" {
                    self.hook_waiting = false;
                }
                // `weapon_setup`: `weapon_clip_setup`.
                if self.current == "campingrifle" {
                    self.rifle_clip.setup(&p.rifle, ammo[NAILS], rifle_per_shot(p));
                }
                // `weapon_flak(WEAPON_REQUEST_SETUP)`.
                if self.current == "flak" {
                    self.flak_charge = 0.0;
                    self.flak_clip.setup(&p.flak.magazine, ammo[SHELLS], flak_per_shot(p));
                }
            }
        }
        // `weapon_campingrifle_reloadandready`.
        self.rifle_clip.finish_reload(&p.rifle, ammo[NAILS], rifle_per_shot(p), self.time);
        self.flak_clip.finish_reload(&p.flak.magazine, ammo[SHELLS], flak_per_shot(p), self.time);
        // `hook_player_think`: without the hook in hand, no grapple;
        // `hook_player_clear`: nor once dead.
        if self.current != "hook" || aim.is_none() {
            self.grapple = None;
        }
        // `weapon_zapper_beam_expired`: another weapon, or dead.
        if self.current != "zapper" || aim.is_none() {
            self.zapper_beam = None;
        }
        if let Some(aim) = aim {
            let (first_hit, first_projectile) = (hits.len(), self.projectiles.len());
            self.fire(primary, secondary, aim, ammo, p, gravity, world, bodies, sky, &mut hits);
            // What the weapon in hand fired and hit this step. Each
            // projectile counts as a shot (`maxhits`), but the grapple and
            // the gravity bomb (0).
            let weapon = weapon_name(&self.current);
            tag(&mut hits[first_hit..], weapon);
            let mut shots = 0.0;
            for pr in &mut self.projectiles[first_projectile..] {
                pr.weapon = pr.weapon.or(weapon);
                if !matches!(pr.kind, ImpactKind::Hook | ImpactKind::HookBomb) {
                    shots += 1.0;
                }
            }
            self.count_fired(weapon, shots);
        } else {
            self.burst = None;
            self.uzi_stream = None;
            self.chainsaw_stream = None;
            self.swings.clear();
            self.axe_swing = None;
            self.hagar_burst = None;
            self.hlac_stream = None;
            self.fireball_charge = None;
            self.second_barrel = None;
        }
        // `weapon_thinkf` with a fire or reload frame restarts that
        // scene: an attack or a reload delays the weapon's readiness.
        let reloading = (self.rifle_clip.reload_until, self.flak_clip.reload_until);
        let reload_started = |before: Option<f32>, after: Option<f32>| after.is_some() && after != before;
        if reload_started(reloading_before.0, reloading.0) || reload_started(reloading_before.1, reloading.1) {
            self.view_scene = (ViewScene::Reload, self.time);
            // `weapon_clip_reload`: every magazine sounds the rifle's.
            self.sound("weapons/campingrifle_reload.wav", CHAN_WEAPON2);
        } else if self.ready_at != ready_before && self.ready_at > self.time {
            self.view_scene = (if secondary && !primary { ViewScene::Fire2 } else { ViewScene::Fire1 }, self.time);
        }
        self.move_projectiles(dt, aim, p, gravity, world, bodies, liquid, &mut hits);
        self.sound_projectiles();
        self.move_grapple(dt, world, bodies);
        let first_hit = hits.len();
        self.move_axe(dt, world, bodies, sky, &mut hits);
        tag(&mut hits[first_hit..], Some("pryaxe"));
        let first_hit = hits.len();
        self.gravity_pulls(p, bodies, &mut hits);
        tag(&mut hits[first_hit..], Some("hook"));
        hits
    }

    /// `weapon_score_fires`: `shots` more for `weapon`.
    fn count_fired(&mut self, weapon: Option<&'static str>, shots: f32) {
        if let Some(weapon) = weapon
            && shots > 0.0
        {
            self.fired.push((weapon, shots));
        }
    }

    /// The shots fired since the last call, by weapon.
    pub fn take_fired(&mut self) -> Vec<(&'static str, f32)> {
        std::mem::take(&mut self.fired)
    }

    /// The first-person weapon now. A switch takes two `switch_delay`s
    /// once the weapon is ready: the old weapon turns down
    /// (`f = 1 - left / delay`), then the new one comes up (`f = left /
    /// delay`), idle. Otherwise an attack's or reload's scene plays until
    /// the weapon is ready, then the looping idle (`weapon_ready`).
    pub fn view(&self) -> WeaponView {
        let delay = self.switch_delay.max(1e-6);
        if let Some((name, at)) = &self.switching {
            let left = at - self.time;
            if left <= delay {
                return WeaponView { weapon: name.clone(), scene: ViewScene::Idle, seconds: delay - left, lowered: (left / delay).clamp(0.0, 1.0) };
            }
            if left <= 2.0 * delay {
                let (scene, seconds) = self.scene_now();
                return WeaponView { weapon: self.current.clone(), scene, seconds, lowered: (1.0 - (left - delay) / delay).clamp(0.0, 1.0) };
            }
        }
        let (scene, seconds) = self.scene_now();
        WeaponView { weapon: self.current.clone(), scene, seconds, lowered: 0.0 }
    }

    /// The scene of the weapon in hand and the seconds into it.
    fn scene_now(&self) -> (ViewScene, f32) {
        let (scene, since) = self.view_scene;
        let busy = self.time < self.ready_at || matches!(scene, ViewScene::Reload) && self.reloading();
        if scene != ViewScene::Idle && busy {
            (scene, self.time - since)
        } else {
            (ViewScene::Idle, self.time - self.ready_at.max(since))
        }
    }

    /// The weapon in hand is reloading its magazine.
    fn reloading(&self) -> bool {
        match self.current.as_str() {
            "campingrifle" => self.rifle_clip.reload_until.is_some(),
            "flak" => self.flak_clip.reload_until.is_some(),
            _ => false,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn fire(
        &mut self,
        primary: bool,
        secondary: bool,
        aim: Aim,
        ammo: &mut [f32],
        p: &Params,
        gravity: f32,
        world: &WorldTrace,
        bodies: &[Body],
        sky: &dyn Fn(Vec3, Vec3) -> bool,
        hits: &mut Vec<Hit>,
    ) {
        // Swings go on whatever the weapon does.
        self.swing(aim, p, world, bodies, hits);
        // `weapon_pryaxe_attack1` or `_attack2`, `delay` after the press.
        if let Some((at, second)) = self.axe_swing
            && self.time >= at
        {
            self.axe_swing = None;
            let fire = if second { p.pryaxe_secondary } else { p.pryaxe_primary };
            if fire.throws(if second { secondary } else { primary }) {
                self.axe_throw(aim, &fire, p, world);
                // `weapon_ready` at once.
                self.ready_at = self.time;
            } else {
                self.axe_strike(aim, &fire, p, world, bodies, hits);
            }
        }
        // A burst goes on by itself (`weapon_shotgun_fire2_02`, `_03`).
        if let Some((left, at)) = self.burst {
            if self.time >= at {
                self.burst = (left > 1).then_some((left - 1, at + p.shotgun_secondary.animtime));
                self.ready_at = self.time + p.shotgun_secondary.animtime;
                if ammo[SHELLS] >= p.shotgun_secondary.ammo {
                    ammo[SHELLS] -= p.shotgun_secondary.ammo;
                    self.fire_sound("weapons/shotgun_fire.wav");
                    self.muzzle("shotgun_muzzleflash", aim, p.shotgun_shot_tag, p, world, 1000.0, p.shotgun_primary.ammo);
                    self.bullets(aim, &p.shotgun_secondary, p.shotgun_shot_tag, ImpactKind::Pellet, p, gravity, world, bodies, hits);
                    self.casing(aim, p.shotgun_shot_tag, p.shell_tags.shotgun, true);
                    self.flash_models.push(FlashModel::Shotgun);
                }
            }
            return;
        }
        let reload = std::mem::take(&mut self.reload_requested);
        // The super shotgun's second barrel, if a shell is left, then
        // ready after `refire - animtime`.
        if let Some(at) = self.second_barrel {
            if self.time < at {
                return;
            }
            self.second_barrel = None;
            let s = &p.supershotgun_secondary;
            if ammo[SHELLS] < s.ammo {
                self.ready_at = self.time;
                return;
            }
            ammo[SHELLS] -= s.ammo;
            self.scatter(aim, s, Barrels::Right, p, world);
            self.ready_at = at + s.refire - s.animtime;
            return;
        }
        // The fireball charges for 4 frames of `animtime`, then leaves
        // along the view of that moment (`weapon_fireball_attack2_frame0`
        // to `_frame4`).
        if let Some((frame, at)) = self.fireball_charge {
            if self.time < at {
                return;
            }
            let f = &p.fireball;
            self.ready_at = at + f.animtime;
            if frame < 4 {
                self.fireball_charge = Some((frame + 1, at + f.animtime));
                return;
            }
            self.fireball_charge = None;
            self.fire_sound("weapons/fireball_fire2.wav");
            self.muzzle("fireball_muzzleflash", aim, p.fireball_shot_tag, p, world, 1000.0, 1.0);
            let (origin, dir) = shot_setup(aim, p.fireball_shot_tag, p, world);
            let velocity = newton_velocity(aim.velocity, dir * f.speed);
            self.projectiles.push(Projectile {
                health: f.health,
                force_scale: f.force_scale,
                laser: Some(f.laser),
                next_think: self.time,
                ..Projectile::new(ImpactKind::Fireball, origin, velocity, self.time + f.lifetime, f.splash)
            });
            return;
        }
        // A held HLAC primary goes on every `refire`, each step scheduled
        // from the last (`weapon_hlack_fire1_02`).
        if let Some((at, counter)) = self.hlac_stream {
            if self.time < at {
                return;
            }
            let h = &p.hlac_primary;
            self.hlac_stream = None;
            if self.current != "hlac" || self.switching.is_some() {
                self.ready_at = self.time;
                return;
            }
            if !primary {
                // Released: ready after `animtime`.
                self.ready_at = at + h.animtime;
                return;
            }
            if ammo[CELLS] < h.ammo {
                self.ready_at = self.time;
                self.switch_to("laser");
                return;
            }
            ammo[CELLS] -= h.ammo;
            self.attack_finished = self.time + h.refire;
            self.hlac_bolts(aim, h, counter, p, world);
            self.hlac_stream = Some((at + h.refire, counter + 1));
            self.ready_at = at + h.refire;
            return;
        }
        // A hagar burst goes on by itself, each shot scheduled from the
        // last, and stops without rockets for the next (`weapon_ready`).
        if let Some((left, at)) = self.hagar_burst {
            if self.time < at {
                return;
            }
            let m = &p.hagar_secondary;
            if ammo[ROCKETS] < m.ammo {
                self.hagar_burst = None;
                self.ready_at = self.time;
                return;
            }
            ammo[ROCKETS] -= m.ammo;
            self.hagar_mine(aim, p, world);
            self.hagar_burst = (left > 1).then_some((left - 1, at + m.refire));
            self.ready_at = at + m.refire;
            return;
        }
        // A held chainsaw goes on every 0.05 s, each step scheduled from
        // the last, until released or switched away from
        // (`weapon_chainsaw_attack`).
        if let Some(at) = self.chainsaw_stream {
            if self.time < at {
                return;
            }
            self.chainsaw_stream = None;
            if !primary || self.current != "chainsaw" || self.switching.is_some() {
                self.ready_at = self.time;
                // `weapon_chainsaw_ready` with `g_balance_chainsaw_noise 0`.
                self.sound(NULL_SOUND, CHAN_WEAPON);
                return;
            }
            self.saw(at, aim, p, world, bodies, hits);
            return;
        }
        // A held uzi primary goes on every `sustained_refire`
        // (`weapon_uzi_fire1_02`), each step scheduled from the last.
        if let Some(at) = self.uzi_stream {
            if self.time < at {
                return;
            }
            let s = &p.uzi_sustained;
            if self.current != "uzi" || self.switching.is_some() {
                // A switch was asked for: ready at once.
                self.uzi_stream = None;
                self.ready_at = self.time;
                return;
            }
            if !primary {
                // Released: ready one more step later.
                self.uzi_stream = None;
                self.ready_at = at + s.refire;
                return;
            }
            if ammo[NAILS] < s.ammo {
                // `weapon_switch_force(self, weapon_best(self))`.
                self.uzi_stream = None;
                self.ready_at = self.time;
                self.switch_to("laser");
                return;
            }
            ammo[NAILS] -= s.ammo;
            self.attack_finished = self.time + p.uzi_first.refire;
            self.uzi_stream = Some(at + s.refire);
            self.ready_at = at + s.refire;
            self.fire_sound("weapons/uzi_fire.wav");
            self.muzzle("uzi_muzzleflash", aim, p.uzi_shot_tag, p, world, 1000.0, 1.0);
            self.bullets(aim, s, p.uzi_shot_tag, ImpactKind::Bullet, p, gravity, world, bodies, hits);
            self.casing(aim, p.uzi_shot_tag, p.shell_tags.uzi, false);
            self.flash_models.push(FlashModel::Uzi);
            return;
        }
        if !fires(&self.current) {
            return;
        }
        // The rocket launcher's secondary detonates without ammunition
        // (`WEAPON_REQUEST_THINK`), and its primary fires once per press.
        if self.current == "rocketlauncher" {
            if secondary {
                // `rocket_det` when a rocket was not asked to yet.
                let mut found = false;
                for r in self.projectiles.iter_mut().filter(|r| r.kind == ImpactKind::Rocket && !r.detonate) {
                    r.detonate = true;
                    found = true;
                }
                if found {
                    self.sound("weapons/rocket_det.wav", CHAN_WEAPON2);
                }
            }
            if !primary {
                self.rl_release = true;
            }
        }
        // Out of ammunition: `weapon_prepareattack` switches to the best
        // weapon left, the laser.
        // The hook checks its primary's fuel only when it throws.
        let uses_ammo = (primary && self.current != "hook")
            || (secondary && matches!(self.current.as_str(), "shotgun" | "uzi" | "grenadelauncher" | "electro" | "crylink" | "hagar" | "hlac" | "campingrifle" | "fireball" | "supershotgun" | "hook" | "zapper" | "flak"));
        if let Some((kind, needed)) = ammo_per_shot(&self.current, p, !primary)
            && uses_ammo
            && ammo[kind] < needed
        {
            // `weapon_zapper_beam_expired`: no beam without cells.
            self.zapper_beam = None;
            if self.prepare_check_only() {
                self.switch_to("laser");
            }
            return;
        }
        match self.current.as_str() {
            "laser" => {
                if primary && self.prepare_attack(p.laser_refire) {
                    self.ready_at = self.time + p.laser_animtime;
                    self.fire_sound("weapons/lasergun_fire.wav");
                    self.muzzle("laser_muzzleflash", aim, p.laser_shot_tag, p, world, 1000.0, 1.0);
                    let (origin, dir) = shot_setup(aim, p.laser_shot_tag, p, world);
                    let velocity = newton_velocity(aim.velocity, dir * p.laser_speed);
                    self.projectiles.push(Projectile::new(ImpactKind::Laser, origin, velocity, self.time + p.laser_lifetime, p.laser));
                } else if secondary && self.switching.is_none() && self.time >= self.ready_at {
                    let previous = self.previous.clone();
                    self.switch_to(&previous);
                }
            }
            "shotgun" => {
                if primary && self.prepare_attack(p.shotgun_primary.refire) {
                    self.ready_at = self.time + p.shotgun_primary.animtime;
                    ammo[SHELLS] -= p.shotgun_primary.ammo;
                    self.fire_sound("weapons/shotgun_fire.wav");
                    self.muzzle("shotgun_muzzleflash", aim, p.shotgun_shot_tag, p, world, 1000.0, p.shotgun_primary.ammo);
                    self.bullets(aim, &p.shotgun_primary, p.shotgun_shot_tag, ImpactKind::Pellet, p, gravity, world, bodies, hits);
                    self.casing(aim, p.shotgun_shot_tag, p.shell_tags.shotgun, true);
                    self.flash_models.push(FlashModel::Shotgun);
                } else if secondary && self.prepare_attack(p.shotgun_secondary.refire) {
                    self.ready_at = self.time + p.shotgun_secondary.animtime;
                    ammo[SHELLS] -= p.shotgun_secondary.ammo;
                    self.fire_sound("weapons/shotgun_fire.wav");
                    self.muzzle("shotgun_muzzleflash", aim, p.shotgun_shot_tag, p, world, 1000.0, p.shotgun_primary.ammo);
                    self.bullets(aim, &p.shotgun_secondary, p.shotgun_shot_tag, ImpactKind::Pellet, p, gravity, world, bodies, hits);
                    self.casing(aim, p.shotgun_shot_tag, p.shell_tags.shotgun, true);
                    self.flash_models.push(FlashModel::Shotgun);
                    self.burst = Some((BURST_EXTRA, self.time + p.shotgun_secondary.animtime));
                }
            }
            "uzi" => {
                // `weapon_prepareattack(…, 0)`: no refire of its own; each
                // shot sets `WEAPON_ATTACK_FINISHED` to `first_refire`.
                let first = &p.uzi_first;
                if (primary || secondary) && self.prepare_attack(0.0) {
                    ammo[NAILS] -= first.ammo;
                    self.attack_finished = self.time + first.refire;
                    if primary {
                        let step = p.uzi_sustained.refire;
                        self.uzi_stream = Some(self.time + step);
                        self.ready_at = self.time + step;
                    } else {
                        self.ready_at = self.time + first.animtime;
                    }
                    self.fire_sound("weapons/uzi_fire.wav");
                    self.muzzle("uzi_muzzleflash", aim, p.uzi_shot_tag, p, world, 1000.0, 1.0);
                    self.bullets(aim, first, p.uzi_shot_tag, ImpactKind::Bullet, p, gravity, world, bodies, hits);
                    self.casing(aim, p.uzi_shot_tag, p.shell_tags.uzi, false);
                    self.flash_models.push(FlashModel::Uzi);
                }
            }
            "rocketlauncher" => {
                let r = &p.rocket;
                if primary && self.rl_release && self.prepare_attack(r.refire) {
                    self.ready_at = self.time + r.animtime;
                    self.rl_release = false;
                    ammo[ROCKETS] -= r.ammo;
                    self.fire_sound("weapons/rocket_fire.wav");
                    self.flash_models.push(FlashModel::Rocket);
                    // `weapon_rocketlauncher_attack`: 3 units back so that
                    // it hits a close wall at the right point.
                    let (origin, dir) = shot_setup(aim, p.rocket_shot_tag, p, world);
                    let origin = origin - aim.forward * 3.0;
                    let velocity = newton_velocity(aim.velocity, dir * r.speed_start);
                    for other in &mut self.projectiles {
                        other.last = false;
                    }
                    self.projectiles.push(Projectile {
                        last: true,
                        guide_from: self.time + r.guide_delay,
                        detonate_from: self.time + r.detonate_delay,
                        health: r.health,
                        force_scale: r.damage_force_scale,
                        ..Projectile::new(ImpactKind::Rocket, origin, velocity, self.time + r.lifetime, r.splash)
                    });
                }
            }
            "grenadelauncher" => {
                let g = if primary { &p.grenade_primary } else { &p.grenade_secondary };
                if (primary || secondary) && self.prepare_attack(g.refire) {
                    self.ready_at = self.time + g.animtime;
                    ammo[ROCKETS] -= g.ammo;
                    self.fire_sound("weapons/grenade_fire.wav");
                    self.muzzle("grenadelauncher_muzzleflash", aim, p.grenade_shot_tag, p, world, 1000.0, 1.0);
                    // `weapon_grenadelauncher_attack`: "no TrueAim for
                    // grenades", the throw follows the view.
                    let (origin, _) = shot_setup(aim, p.grenade_shot_tag, p, world);
                    let right = aim.forward.cross(Vec3::Z).try_normalize().unwrap_or(Vec3::NEG_Y);
                    let up = right.cross(aim.forward);
                    let velocity = newton_velocity(aim.velocity, aim.forward * g.speed + up * g.speed_up);
                    self.projectiles.push(Projectile {
                        health: g.health,
                        force_scale: g.damage_force_scale,
                        gravity: true,
                        bounce: g.bounce,
                        born: self.time,
                        ..Projectile::new(ImpactKind::Grenade, origin, velocity, self.time + g.lifetime, g.splash)
                    });
                }
            }
            "electro" => {
                let (beam, balls) = (&p.electro_beam, &p.electro_balls);
                if primary && self.prepare_attack(beam.refire) {
                    // `weapon_electro_attack`: aimed at the crosshair.
                    self.ready_at = self.time + beam.animtime;
                    ammo[CELLS] -= beam.ammo;
                    self.fire_sound("weapons/electro_fire.wav");
                    self.muzzle("electro_muzzleflash", aim, p.electro_shot_tag, p, world, 1000.0, 1.0);
                    let (origin, dir) = shot_setup(aim, p.electro_shot_tag, p, world);
                    let velocity = newton_velocity(aim.velocity, dir * beam.speed);
                    self.projectiles.push(Projectile::new(ImpactKind::Plasma, origin, velocity, self.time + beam.lifetime, beam.splash));
                } else if secondary && self.prepare_attack(balls.refire) {
                    // `weapon_electro_attack2`: "no TrueAim for grenades",
                    // along the view with some spread.
                    self.ready_at = self.time + balls.animtime;
                    ammo[CELLS] -= balls.ammo;
                    self.fire_sound("weapons/electro_fire2.wav");
                    self.muzzle("electro_muzzleflash", aim, p.electro_shot_tag, p, world, 1000.0, 1.0);
                    let (origin, _) = shot_setup(aim, p.electro_shot_tag, p, world);
                    let right = aim.forward.cross(Vec3::Z).try_normalize().unwrap_or(Vec3::NEG_Y);
                    let up = right.cross(aim.forward);
                    let dir = aim.forward + self.random_vec() * balls.spread;
                    let velocity = newton_velocity(aim.velocity, dir * balls.speed + up * balls.speed_up);
                    self.projectiles.push(Projectile {
                        health: balls.health,
                        force_scale: balls.damage_force_scale,
                        gravity: true,
                        bounce: balls.bounce,
                        born: self.time,
                        ..Projectile::new(ImpactKind::PlasmaBall, origin, velocity, self.time + balls.lifetime, balls.splash)
                    });
                }
            }
            "crylink" => {
                let c = if primary { &p.crylink_primary } else { &p.crylink_secondary };
                if (primary || secondary) && self.prepare_attack(c.refire) {
                    self.ready_at = self.time + c.animtime;
                    ammo[CELLS] -= c.ammo;
                    self.fire_sound(if primary { "weapons/crylink_fire.wav" } else { "weapons/crylink_fire2.wav" });
                    self.muzzle("crylink_muzzleflash", aim, p.crylink_shot_tag, p, world, 1000.0, c.shots as f32);
                    let (origin, dir) = shot_setup(aim, p.crylink_shot_tag, p, world);
                    let right = aim.forward.cross(Vec3::Z).try_normalize().unwrap_or(Vec3::NEG_Y);
                    let up = right.cross(aim.forward);
                    let kind = if primary { ImpactKind::CrylinkBig } else { ImpactKind::Crylink };
                    for n in 0..c.shots {
                        let offset = if primary { crylink_star(n, c.shots) } else { crylink_line(n, c.shots) };
                        let spread = right * offset.x + up * offset.y;
                        let velocity = newton_velocity(aim.velocity, (dir + spread * c.spread) * c.speed);
                        // The middle one lives longer (`counter == (shots - 1) / 2`
                        // with QuakeC's float division; the star's middle is the first).
                        let middle = if primary { n == 0 } else { n as f32 == (c.shots as f32 - 1.0) / 2.0 };
                        let life = if middle { c.middle_lifetime } else { c.other_lifetime };
                        self.projectiles.push(Projectile {
                            reflect: c.bounce_damage_factor != 0.0,
                            wall_bounces: c.bounces,
                            bounce_splash: c.bounce_damage_factor,
                            straighten: (c.spread_time > 0.0).then_some((self.time + c.spread_time, dir * c.speed)),
                            ..Projectile::new(kind, origin, velocity, self.time + life, c.splash)
                        });
                    }
                }
            }
            "hagar" => {
                let h = &p.hagar_primary;
                if primary && self.prepare_attack(h.refire) {
                    self.ready_at = self.time + h.refire;
                    ammo[ROCKETS] -= h.ammo;
                    self.fire_sound("weapons/hagar_fire.wav");
                    self.muzzle("hagar_muzzleflash", aim, p.hagar_shot_tag, p, world, 1000.0, 1.0);
                    let (origin, dir) = shot_setup(aim, p.hagar_shot_tag, p, world);
                    let velocity = newton_velocity(aim.velocity, (dir + self.random_vec() * h.spread) * h.speed);
                    self.projectiles.push(Projectile::new(ImpactKind::Hagar, origin, velocity, self.time + h.lifetime, h.splash));
                }
                let m = &p.hagar_secondary;
                if secondary && self.prepare_attack(m.animtime) {
                    ammo[ROCKETS] -= m.ammo;
                    self.hagar_mine(aim, p, world);
                    self.ready_at = self.time + m.refire;
                    self.hagar_burst = (m.burst > 0).then_some((m.burst, self.time + m.refire));
                }
            }
            "chainsaw" => {
                if primary {
                    if self.prepare_attack(0.0) {
                        self.sound(CHAINSAW_ACTIVE, CHAN_WEAPON);
                        let now = self.time;
                        self.saw(now, aim, p, world, bodies, hits);
                    }
                } else if (secondary || reload) && self.prepare_attack(p.melee.refire) {
                    self.sound(CHAINSAW_ACTIVE, CHAN_WEAPON);
                    // `weapon_thinkf(.., animtime, weapon_chainsaw_ready)`.
                    self.chainsaw_quiet_at = Some(self.time + p.melee.animtime);
                    // `weapon_melee_attack(1, secondary_damage, "")`; the
                    // reload key does the same (`WEAPON_REQUEST_RELOAD`).
                    let m = &p.melee;
                    self.swings.push(Swing {
                        at: self.time + m.delay,
                        left: (1.0 + (m.time / m.ticrate).ceil()).max(1.0) as i32,
                        count: (1.0 + (m.time / m.ticrate).ceil()).max(1.0),
                        damage: p.chainsaw.secondary_damage,
                    });
                    self.ready_at = self.time + m.animtime;
                }
            }
            "hook" => {
                let h = &p.hook;
                let mut throw = false;
                let mut remove = false;
                // `weapon_prepareattack(0, -1)`: no refire, only the fuel.
                if primary && self.grapple.is_none() && !self.hook_waiting && self.switching.is_none() {
                    if ammo[CELLS] < h.fuel {
                        self.switch_to("laser");
                    } else {
                        ammo[CELLS] -= h.fuel;
                        throw = true;
                        self.ready_at = self.time + h.animtime;
                    }
                }
                if secondary && self.prepare_attack(h.bomb_refire) {
                    ammo[CELLS] -= h.bomb_ammo;
                    self.ready_at = self.time + h.bomb_animtime;
                    self.fire_sound("weapons/hookbomb_fire.wav");
                    let (origin, _) = shot_setup(aim, p.hook_shot_tag, p, world);
                    // `secondary_speed 0`: it only keeps the thrower's
                    // speed.
                    let velocity = newton_velocity(aim.velocity, Vec3::Z * 0.0);
                    self.projectiles.push(Projectile {
                        gravity: true,
                        gravity_scale: h.bomb_gravity,
                        born: self.time,
                        ..Projectile::new(ImpactKind::HookBomb, origin, velocity, self.time + h.bomb_lifetime, h.bomb)
                    });
                }
                // Latched: free for a while, then burning cells.
                if self.grapple.is_some_and(|g| g.latched.is_some()) {
                    if self.time > self.hook_fuel_from {
                        let burnt = (self.time - self.hook_fuel_from) * h.hooked_fuel;
                        if ammo[CELLS] >= burnt {
                            ammo[CELLS] -= burnt;
                            self.hook_fuel_from = self.time;
                        } else {
                            ammo[CELLS] = 0.0;
                            remove = true;
                            self.switch_to("laser");
                        }
                    }
                } else {
                    self.hook_fuel_from = self.time + h.free_time;
                }
                // Crouching keeps the grapple whatever the button.
                if !aim.crouch_key {
                    if primary {
                        if self.grapple.is_some() {
                            self.hook_waiting = true;
                        }
                    } else {
                        remove = true;
                        self.hook_waiting = false;
                    }
                }
                if throw {
                    // `hook_fire`, on `CHAN_WEAPON2` "so it can't cut off
                    // fire sounds".
                    self.sound("weapons/hook_fire.wav", CHAN_WEAPON2);
                    let (origin, dir) = shot_setup(aim, p.hook_shot_tag, p, world);
                    let velocity = newton_velocity(aim.velocity, dir * h.speed);
                    self.effects.push(PointEffect { name: "grapple_muzzleflash", at: origin, velocity: Vec3::ZERO, count: 1.0 });
                    self.grapple = Some(Grapple { origin, velocity, heading: velocity, health: p.hook.health, latched: None });
                } else if remove {
                    self.grapple = None;
                }
            }
            "zapper" => {
                let z = &p.zapper;
                if primary {
                    // `weapon_prepareattack(0, beam ? -1 : 0)`: a beam on
                    // only needs the weapon in hand.
                    let ready = if self.zapper_beam.is_some() { self.switching.is_none() } else { self.prepare_attack(0.0) };
                    if ready {
                        if self.zapper_beam.is_none() {
                            // `weapon_zapper_attack1`: the first tick at once.
                            // `weapon_zapper_attack1`: a plain sound.
                            self.sound("weapons/zapper_fire.wav", CHAN_WEAPON);
                            self.zapper_beam = Some((self.time - z.refire, Vec3::ZERO));
                        }
                        self.ready_at = self.time + z.secondary_animtime;
                    }
                } else if secondary && self.prepare_attack(z.secondary_refire) {
                    self.zapper_lightning(aim, p, world, bodies, sky, hits);
                    ammo[CELLS] -= z.secondary_ammo;
                    self.ready_at = self.time + z.secondary_animtime;
                }
                if !primary {
                    self.zapper_beam = None;
                }
                self.zapper_tick(aim, ammo, p, world, bodies, hits);
            }
            "porto" => {
                // The primary throws a red ball, the secondary a blue one
                // (`g_balance_porto_old 0`), one of each at a time.
                let o = &p.porto;
                for (pressed, out) in [(primary, false), (secondary, true)] {
                    let flying = if out { self.porto_flying.1 } else { self.porto_flying.0 };
                    if !pressed || flying || !self.prepare_attack(o.refire) {
                        continue;
                    }
                    if out {
                        self.porto_flying.1 = true;
                    } else {
                        self.porto_flying.0 = true;
                    }
                    // `weapon_porto_attack`: always from the eyes, along
                    // the view, as far ahead as the shot's origin.
                    let (setup, _) = shot_setup(aim, p.porto_shot_tag, p, world);
                    let origin = aim.eye + aim.forward * (setup - aim.eye).dot(aim.forward);
                    let velocity = newton_velocity(aim.velocity, aim.forward * o.speed);
                    self.fire_sound("porto/fire.wav");
                    self.porto_shots.push(PortoShot { origin, velocity, out });
                    self.ready_at = self.time + o.animtime;
                }
            }
            "tuba" => {
                if (primary || secondary) && self.prepare_attack(p.tuba_refire) {
                    self.ready_at = self.time + p.tuba_animtime;
                    self.tuba_note(aim, p, bodies, hits);
                }
            }
            "supershotgun" => {
                let s = &p.supershotgun_primary;
                if primary && self.prepare_attack(s.refire) {
                    ammo[SHELLS] -= s.ammo;
                    self.scatter(aim, s, Barrels::All, p, world);
                    self.ready_at = self.time + s.animtime;
                }
                let s = &p.supershotgun_secondary;
                if secondary && self.prepare_attack(s.refire) {
                    ammo[SHELLS] -= s.ammo;
                    self.scatter(aim, s, Barrels::Left, p, world);
                    self.second_barrel = Some(self.time + s.animtime);
                    self.ready_at = self.time + s.animtime;
                }
            }
            "fireball" => {
                let m = &p.fire_mines;
                if primary && self.prepare_attack(m.refire) {
                    ammo[ROCKETS] -= m.ammo;
                    self.ready_at = self.time + m.animtime;
                    self.fire_sound("weapons/fireball_fire.wav");
                    self.muzzle("fireball_muzzleflash", aim, p.fireball_shot_tag, p, world, 1000.0, 1.0);
                    let (origin, dir) = shot_setup(aim, p.fireball_shot_tag, p, world);
                    let (right, up) = view_axes(aim.forward);
                    let (along_up, along_right) = FIRE_MINE_OFFSETS[(self.fire_mine_count % 4) as usize];
                    self.fire_mine_count += 1;
                    let (_, origin, _) = world(origin, origin + up * along_up + right * along_right);
                    let velocity = newton_velocity(aim.velocity, dir * m.speed + up * m.speed_up);
                    let none = Splash { damage: 0.0, edge_damage: 0.0, radius: 0.0, force: 0.0 };
                    self.projectiles.push(Projectile {
                        gravity: true,
                        bounce: true,
                        laser: Some(m.laser),
                        next_think: self.time,
                        ..Projectile::new(ImpactKind::FireMine, origin, velocity, self.time + m.lifetime, none)
                    });
                }
                let f = &p.fireball;
                if secondary && self.prepare_attack(f.refire) {
                    ammo[ROCKETS] -= f.ammo;
                    // `weapon_fireball_attack2_frame0`.
                    // `weapon_setup_shot(self, 0, "", 0)`: no recoil.
                    self.shot("weapons/fireball_prefire2.wav", 0.0);
                    self.muzzle("fireball_preattack_muzzleflash", aim, p.fireball_shot_tag, p, world, 1000.0, 1.0);
                    self.fireball_charge = Some((1, self.time + f.animtime));
                    self.ready_at = self.time + f.animtime;
                }
            }
            "pryaxe" => {
                // `weapon_pryaxe_weapon_switch_mod`: with the axe away the
                // hands are empty, until it is back and raised.
                if self.axe.is_some() || self.axe_swing.is_some() {
                    return;
                }
                for (held, fire, second) in [(primary, &p.pryaxe_primary, false), (secondary, &p.pryaxe_secondary, true)] {
                    if held && self.prepare_attack(fire.refire) {
                        self.fire_sound("weapons/swing.wav");
                        self.axe_swing = Some((self.time + fire.delay, second));
                        self.ready_at = self.time + fire.animtime;
                    }
                }
            }
            "flak" => {
                let f = &p.flak;
                if reload && self.switching.is_none() {
                    self.flak_reload(ammo, p);
                }
                if self.flak_clip.reload_until.is_some() {
                    return;
                }
                if self.flak_clip.shots < 0.0 || (self.flak_clip.shots == 0.0 && (primary || secondary)) {
                    // A forced reload, once ready.
                    if self.switching.is_none() && self.time >= self.ready_at {
                        self.flak_reload(ammo, p);
                    }
                    return;
                }
                if f.charge > 0.0 {
                    if primary {
                        // `weapon_prepareattack(0, -1)`, then
                        // `weapon_ready`: charging ignores the refire and
                        // cuts the shot's animation short.
                        if self.switching.is_none() {
                            self.flak_charge += (self.time - self.last_think) / f.charge;
                            self.ready_at = self.ready_at.min(self.time);
                        }
                    } else if self.flak_charge > 0.0 {
                        // Released: fire once the refire allows, or switch
                        // away without the shells for it.
                        if ammo[SHELLS] < f.ammo {
                            if self.prepare_check_only() {
                                self.switch_to("laser");
                            }
                        } else if self.prepare_attack(f.refire) {
                            self.flak_attack(aim, ammo, p, world);
                            self.ready_at = self.time + f.animtime;
                        }
                    }
                } else if primary && self.prepare_attack(f.refire) {
                    self.flak_attack(aim, ammo, p, world);
                    self.ready_at = self.time + f.animtime;
                }
                if secondary && self.prepare_attack(f.secondary_refire) {
                    self.flak_bomb(aim, ammo, p, world);
                    self.ready_at = self.time + f.secondary_animtime;
                }
            }
            "campingrifle" => {
                if reload && self.switching.is_none() {
                    self.rifle_reload(ammo, p);
                }
                if let Some(at) = self.rifle_check_at
                    && self.time >= at
                {
                    self.rifle_check_at = None;
                    if self.rifle_clip.shots <= 0.0 {
                        self.rifle_reload(ammo, p);
                    }
                }
                if self.rifle_clip.reload_until.is_some() {
                    return;
                }
                if self.rifle_clip.shots < 0.0 || (self.rifle_clip.shots == 0.0 && (primary || secondary)) {
                    // A forced reload, once ready.
                    if self.switching.is_none() && self.time >= self.ready_at {
                        self.rifle_reload(ammo, p);
                    }
                } else if self.rifle_clip.shots > 0.0 {
                    for (held, s) in [(primary, &p.rifle_primary), (secondary, &p.rifle_secondary)] {
                        if held && self.prepare_attack(s.refire) {
                            ammo[NAILS] -= s.ammo;
                            let secondary = std::ptr::eq(s, &p.rifle_secondary);
                            self.fire_sound(if secondary { "weapons/campingrifle_fire2.wav" } else { "weapons/campingrifle_fire.wav" });
                            self.muzzle("shotgun_muzzleflash", aim, p.rifle_shot_tag, p, world, 2000.0, 1.0);
                            self.bullets(aim, s, p.rifle_shot_tag, ImpactKind::Bullet, p, gravity, world, bodies, hits);
                            self.casing(aim, p.rifle_shot_tag, p.shell_tags.rifle, false);
                            self.rifle_clip.shots -= 1.0;
                            self.rifle_clip.check_max(&p.rifle, ammo[NAILS], rifle_per_shot(p));
                            self.ready_at = self.time + s.animtime;
                            self.rifle_check_at = Some(self.ready_at);
                        }
                    }
                }
            }
            "hlac" => {
                let h = &p.hlac_primary;
                if primary && self.prepare_attack(h.refire) {
                    ammo[CELLS] -= h.ammo;
                    self.hlac_bolts(aim, h, 0, p, world);
                    self.hlac_stream = Some((self.time + h.refire, 0));
                    self.ready_at = self.time + h.refire;
                }
                let s = &p.hlac_secondary;
                if secondary && self.prepare_attack(s.refire) {
                    ammo[CELLS] -= s.ammo;
                    self.hlac_bolts(aim, s, 0, p, world);
                    self.ready_at = self.time + s.animtime;
                }
            }
            "nex" => {
                if !primary || !self.prepare_attack(p.nex.refire) {
                    return;
                }
                self.ready_at = self.time + p.nex.animtime;
                ammo[CELLS] -= p.nex.ammo;
                self.fire_sound("weapons/nexfire.wav");
                self.muzzle("nex_muzzleflash", aim, p.nex_shot_tag, p, world, 1000.0, 1.0);
                self.rail(aim, &p.nex, p.nex_shot_tag, p, world, bodies, hits);
            }
            _ => {}
        }
    }

    /// Whether the weapon is idle and could act this frame.
    fn prepare_check_only(&self) -> bool {
        self.switching.is_none() && self.time >= self.ready_at && self.attack_finished <= self.time
    }


    /// The first player or corpse on the melee line, other than the
    /// shooter, in front of any wall: from 20 units behind the shot origin
    /// to `distance` ahead. Returns it and the aim's direction.
    fn melee_target(aim: Aim, tag: Vec3, p: &Params, world: &WorldTrace, bodies: &[Body]) -> Option<(Target, Vec3, Vec3)> {
        let (origin, dir) = shot_setup(aim, tag, p, world);
        let from = origin - dir * 20.0;
        let (_, end, _) = world(from, origin + dir * p.melee.distance);
        let others: Vec<Body> = bodies.iter().copied().filter(|b| b.target != Target::Player).collect();
        first_body(from, end, &others).map(|(t, b)| (b.target, dir, from + (end - from) * t))
    }

    /// `weapon_chainsaw_attack` at step `at`: hit, then saw again 0.05 s
    /// later.
    fn saw(&mut self, at: f32, aim: Aim, p: &Params, world: &WorldTrace, bodies: &[Body], hits: &mut Vec<Hit>) {
        let c = &p.chainsaw;
        if let Some((target, dir, hit_at)) = Self::melee_target(aim, p.chainsaw_shot_tag, p, world, bodies)
            && self.chainsaw_last_hit <= self.time
        {
            self.chainsaw_last_hit = self.time + c.refire;
            hits.push(Hit { target, damage: c.damage, force: dir * c.force, at: hit_at, weapon: None });
        }
        // `weapon_setup_shot(self, 0, "", ..)`: no sound but the strength's.
        self.fire_sound("");
        self.chainsaw_stream = Some(at + CHAINSAW_STEP);
        self.ready_at = at + CHAINSAW_STEP;
    }

    /// `weapon_melee_attack_think` for the swings due: each hit does
    /// `1 / count` of the damage and force along the current aim.
    fn swing(&mut self, aim: Aim, p: &Params, world: &WorldTrace, bodies: &[Body], hits: &mut Vec<Hit>) {
        let m = &p.melee;
        let mut i = 0;
        while i < self.swings.len() {
            let mut s = self.swings[i];
            while s.left >= 0 && self.time >= s.at {
                s.left -= 1;
                if let Some((target, dir, at)) = Self::melee_target(aim, p.chainsaw_shot_tag, p, world, bodies) {
                    hits.push(Hit { target, damage: s.damage / s.count, force: dir * m.force / s.count, at, weapon: None });
                }
                s.at += m.ticrate;
            }
            if s.left < 0 {
                self.swings.swap_remove(i);
            } else {
                self.swings[i] = s;
                i += 1;
            }
        }
    }

    /// `weapon_zapper_beam_think`: the beam hurts what it meets first,
    /// once for each `refire` since it last did, each tick taking its
    /// cells; the next shot is booked a tick after the last.
    fn zapper_tick(&mut self, aim: Aim, ammo: &mut [f32], p: &Params, world: &WorldTrace, bodies: &[Body], hits: &mut Vec<Hit>) {
        let z = &p.zapper;
        let Some((mut last_damage, _)) = self.zapper_beam else { return };
        if ammo[CELLS] < z.ammo {
            self.zapper_beam = None;
            return;
        }
        let (start, dir) = shot_setup(aim, p.zapper_shot_tag, p, world);
        let (_, wall, _) = world(start, start + dir * z.range);
        let others: Vec<Body> = bodies.iter().copied().filter(|b| b.target != Target::Player).collect();
        let (end, target) = match first_body(start, wall, &others) {
            Some((t, b)) => (start + (wall - start) * t, Some(b.target)),
            None => (wall, None),
        };
        let mut dt = self.time - last_damage;
        // `weapon_zapper_beam_think`: `weapon_setup_shot(self.enemy, 0, "",
        // 0)` each frame, for the strength's sound.
        self.shot("", 0.0);
        while dt >= z.refire {
            self.count_fired(Some("zapper"), 1.0);
            if let Some(target) = target {
                hits.push(Hit { target, damage: z.damage, force: dir * z.force, at: end, weapon: None });
            }
            ammo[CELLS] -= z.ammo;
            last_damage += z.refire;
            dt -= z.refire;
        }
        self.attack_finished = last_damage + z.refire;
        self.zapper_beam = Some((last_damage, end));
    }

    /// `weapon_zapper_attack2_beam`: lightning that hurts the first body it
    /// meets, or else bounces off the wall, up to `bounces` times, with
    /// what is left of its range; not off the sky. Only its first segment
    /// spares you.
    #[allow(clippy::too_many_arguments)]
    fn zapper_lightning(&mut self, aim: Aim, p: &Params, world: &WorldTrace, bodies: &[Body], sky: &dyn Fn(Vec3, Vec3) -> bool, hits: &mut Vec<Hit>) {
        self.count_fired(Some("zapper"), 1.0);
        // `weapon_zapper_attack2`: an arc on `CHAN_WEAPON`, then
        // `weapon_setup_shot` without a sound of its own.
        let arc = if self.random() > 0.5 { "misc/arc1.wav" } else { "misc/arc2.wav" };
        self.sound(arc, CHAN_WEAPON);
        self.fire_sound("");
        let z = &p.zapper;
        let (mut from, dir) = shot_setup(aim, p.zapper_shot_tag, p, world);
        let mut to = from + dir * z.secondary_range;
        let others: Vec<Body> = bodies.iter().copied().filter(|b| b.target != Target::Player).collect();
        let mut fraction = 0.0f32;
        let mut bounces = z.bounces;
        loop {
            let dir = (to - from).normalize_or_zero();
            let (wall_fraction, wall, normal) = world(from, to);
            let targets = if fraction == 0.0 { &others[..] } else { bodies };
            let (end, segment, target) = match first_body(from, wall, targets) {
                Some((t, b)) => (from + (wall - from) * t, wall_fraction * t, Some(b.target)),
                None => (wall, wall_fraction, None),
            };
            fraction += (1.0 - fraction) * segment;
            if let Some(target) = target {
                hits.push(Hit { target, damage: z.secondary_damage, force: dir * z.secondary_force, at: end, weapon: None });
            }
            // `zapper_lightning_read`.
            self.lightning.push((from, end));
            self.effects.push(PointEffect { name: "RM_HG_PLASMA_SHARD_EXPLODE_TEAM2", at: end, velocity: Vec3::ZERO, count: 1.0 });
            self.effects.push(PointEffect { name: "electro_muzzleflash", at: from, velocity: (end - from).normalize_or_zero() * 1000.0, count: 1.0 });
            self.trails.push(TrailStep { effect: "RM_LIGHTNING_TEAM2", from, to: end, velocity: Vec3::ZERO });
            let bounce = target.is_none() && normal != Vec3::ZERO && fraction < 1.0 && !sky(from, to);
            if !bounce || bounces == 0 {
                break;
            }
            bounces -= 1;
            let reflected = dir - normal * (2.0 * dir.dot(normal));
            from = end;
            to = end + reflected * z.secondary_range * (1.0 - fraction);
        }
    }

    /// `hook_damage`: your grapple takes `damage` times
    /// `g_balance_selfdamagepercent` (you are always its attacker). Returns
    /// whether it broke (`hook_remove`), which also hurts you by
    /// `break_damage` times that share, to be dealt as your own shot.
    pub fn damage_grapple(&mut self, damage: f32, p: &Params) -> Option<f32> {
        let g = self.grapple.as_mut()?;
        if g.health <= 0.0 {
            return None;
        }
        g.health -= damage * p.self_damage;
        if g.health > 0.0 {
            return None;
        }
        self.grapple = None;
        Some(p.hook.break_damage * p.self_damage)
    }

    /// The grapple flies until it meets a wall, a player or a corpse
    /// other than its thrower (`hook_touch`), then holds there, following
    /// a body (`hook_follow`) until it dies or is gibbed
    /// (`hook_lost_follow`).
    fn move_grapple(&mut self, dt: f32, world: &WorldTrace, bodies: &[Body]) {
        let Some(mut g) = self.grapple else { return };
        match g.latched {
            None => {
                let end = g.origin + g.velocity * dt;
                let (fraction, wall, _) = world(g.origin, end);
                let others: Vec<Body> = bodies.iter().copied().filter(|b| !matches!(b.target, Target::Player | Target::Grapple)).collect();
                let held = match first_body(g.origin, wall, &others) {
                    Some((t, b)) => {
                        let at = g.origin + (wall - g.origin) * t;
                        Some((at, Some((b.target, at - b.mins, b.corpse))))
                    }
                    None if fraction < 1.0 => Some((wall, None)),
                    None => None,
                };
                match held {
                    Some((at, on)) => {
                        // `hook_stop`.
                        self.impacts.push(Impact { at, backoff: -g.velocity.normalize_or_zero(), kind: ImpactKind::Hook });
                        g.origin = at;
                        g.velocity = Vec3::ZERO;
                        g.latched = Some(on);
                    }
                    None => g.origin = end,
                }
            }
            Some(Some((target, offset, corpse))) => match bodies.iter().find(|b| b.target == target) {
                Some(b) if b.corpse == corpse => g.origin = b.mins + offset,
                _ => {
                    self.grapple = None;
                    return;
                }
            },
            Some(None) => {}
        }
        self.grapple = Some(g);
    }

    /// `weapon_hook_explode_think` for the gravity bombs due: the share of
    /// the blast lost since the last pull, on everyone but the thrower.
    fn gravity_pulls(&mut self, p: &Params, bodies: &[Body], hits: &mut Vec<Hit>) {
        let h = &p.hook;
        let others: Vec<Body> = bodies.iter().copied().filter(|b| b.target != Target::Player).collect();
        let time = self.time;
        let mut fired = 0.0;
        let mut blasts = Vec::new();
        self.pulls.retain_mut(|pull| {
            if time < pull.next {
                return true;
            }
            let t = time - pull.started;
            let left = (1.0 - t / h.bomb_duration).clamp(0.0, 1.0).powf(h.bomb_power);
            let f = pull.left - left;
            pull.left = left;
            // `weapon_hook_explode_think`: each step counts as a shot.
            fired += 1.0;
            // `damage_radius` hurts only with damage or a positive force.
            if f > 0.0 {
                let share = Splash { damage: h.bomb.damage * f, edge_damage: h.bomb.edge_damage * f, radius: h.bomb.radius, force: h.bomb.force * f };
                hits.extend(radius_damage(pull.at, &share, &others, None));
                blasts.push((pull.at, share));
            }
            pull.next = time + GRAVITY_BOMB_STEP;
            t < h.bomb_duration
        });
        self.blasts.extend(blasts);
        self.count_fired(Some("hook"), fired);
    }

    /// `weapon_tuba_attack`: a blast from the centre of the player's box
    /// (the eyes when the player has no body here), sparing the player,
    /// and a smoke ring 45 units above the instrument, taken to be at the
    /// player's origin, rising at 100 units/s.
    fn tuba_note(&mut self, aim: Aim, p: &Params, bodies: &[Body], hits: &mut Vec<Hit>) {
        self.count_fired(Some("tuba"), 1.0);
        // `weapon_setup_shot(self, 2, "", 1)`.
        self.fire_sound("");
        let me = bodies.iter().find(|b| b.target == Target::Player);
        let blast = me.map_or(aim.eye, |b| (b.mins + b.maxs) * 0.5);
        let others: Vec<Body> = bodies.iter().copied().filter(|b| b.target != Target::Player).collect();
        hits.extend(radius_damage(blast, &p.tuba, &others, None));
        self.blasts.push((blast, p.tuba));
        let origin = me.map_or(aim.eye, |b| b.mins - crate::player::STAND_MINS);
        let (right, up) = view_axes(aim.forward);
        self.effects.push(PointEffect { name: "smoke_ring", at: origin + up * 45.0 - right * 6.0 + aim.forward * 8.0, velocity: up * 100.0, count: 1.0 });
    }

    /// `weapon_supershotgun_attack` with `ballistic 0`: a barrel's pellets
    /// (`weapon_supershotgun_pellet`).
    fn scatter(&mut self, aim: Aim, s: &Scatter, barrels: Barrels, p: &Params, world: &WorldTrace) {
        self.fire_sound("weapons/shotgun_fire.wav");
        self.muzzle("shotgun_muzzleflash", aim, p.supershotgun_shot_tag, p, world, 1000.0, p.shotgun_primary.ammo);
        self.flash_models.push(FlashModel::Shotgun);
        // Two shells for both barrels, one for each of the secondary's.
        for _ in 0..if matches!(barrels, Barrels::All) { 2 } else { 1 } {
            self.casing(aim, p.supershotgun_shot_tag, p.shell_tags.supershotgun, true);
        }
        let (origin, dir) = shot_setup(aim, p.supershotgun_shot_tag, p, world);
        let (right, _) = view_axes(aim.forward);
        let (across, shift) = match barrels {
            Barrels::All => (s.spread * 1.5, 0.0),
            Barrels::Right => (0.0, s.spread * 0.25),
            Barrels::Left => (0.0, -s.spread * 0.25),
        };
        let dir = dir + right * shift;
        let hit = Splash { damage: s.damage, edge_damage: 0.0, radius: 0.0, force: s.force };
        for _ in 0..s.pellets {
            let barrel = dir + right * (across * (self.random() - 0.5));
            let speed = s.speed + s.speed * self.random() * s.spread * 5.0;
            let velocity = (barrel + self.random_vec() * s.spread).normalize_or_zero() * speed;
            let velocity = newton_velocity(aim.velocity, velocity);
            self.projectiles.push(Projectile {
                reflect: s.bounces > 0,
                wall_bounces: s.bounces,
                ..Projectile::new(ImpactKind::BigPellet, origin, velocity, self.time + SCATTER_LIFETIME, hit)
            });
        }
    }

    /// Fire to set since the last call.
    pub fn take_burns(&mut self) -> Vec<Burn> {
        std::mem::take(&mut self.burns)
    }

    /// Effects to start since the last call.
    pub fn take_effects(&mut self) -> Vec<PointEffect> {
        std::mem::take(&mut self.effects)
    }

    /// `weapon_fireball_laser_play`: set fire to one player within the
    /// laser's radius of `o` and in sight. Each is aimed at a random point
    /// of `ENTITY_CENTER(e) + e.mins + random() * e.size`: the box's own
    /// mins are added to its centre, so up to half a box below and beside
    /// it. Those not burning are chosen first, then at random weighted by
    /// `1 / (1 + distance)`. `spare_shooter`: the projectile still has its
    /// owner, who is neither chosen nor in the way.
    fn fire_laser(&mut self, o: Vec3, l: &FireLaser, spare_shooter: bool, world: &WorldTrace, bodies: &[Body]) {
        let seen: Vec<Body> = bodies.iter().copied().filter(|b| !(spare_shooter && b.target == Target::Player)).collect();
        // `random_selection_*`.
        let (mut chosen, mut best_priority, mut total_weight) = (None, -1, 0.0);
        for b in &seen {
            if box_distance(o, b.mins, b.maxs) >= l.radius {
                continue;
            }
            let r = Vec3::new(self.random(), self.random(), self.random());
            let point = (b.mins + b.maxs) * 0.5 + crate::player::STAND_MINS + r * (b.maxs - b.mins);
            let d = (o - point).length();
            if d >= l.radius || !in_sight(o, point, b.target, world, &seen) {
                continue;
            }
            let (weight, priority) = (1.0 / (1.0 + d), if b.burning { 0 } else { 1 });
            if priority > best_priority {
                (best_priority, total_weight, chosen) = (priority, weight, Some((b.target, point)));
            } else if priority == best_priority {
                total_weight += weight;
                if self.random() * total_weight <= weight {
                    chosen = Some((b.target, point));
                }
            }
        }
        if let Some((target, point)) = chosen {
            let d = (o - point).length();
            let rate = l.damage + (l.edge_damage - l.damage) * (d / l.radius);
            self.burns.push(Burn { target, damage: rate * l.burn_time, seconds: l.burn_time });
            self.effects.push(PointEffect { name: "fireball_laser", at: o, velocity: point - o, count: 1.0 });
        }
    }

    /// `weapon_fireball_explode` on contact: everyone but the shooter in
    /// sight within `bfgradius` of `o` takes `bfgdamage * (1 - sqrt(d /
    /// bfgradius))`, `d` the distance to their box's centre.
    fn fireball_bfg(&mut self, o: Vec3, f: &Fireball, world: &WorldTrace, bodies: &[Body], hits: &mut Vec<Hit>) {
        let seen: Vec<Body> = bodies.iter().copied().filter(|b| b.target != Target::Player).collect();
        for b in &seen {
            if box_distance(o, b.mins, b.maxs) >= f.bfg_radius {
                continue;
            }
            let center = (b.mins + b.maxs) * 0.5;
            if !in_sight(o, center, b.target, world, &seen) {
                continue;
            }
            let points = 1.0 - ((o - center).length() / f.bfg_radius).sqrt();
            if points <= 0.0 {
                continue;
            }
            let dir = (center - o).normalize_or_zero();
            hits.push(Hit { target: b.target, damage: f.bfg_damage * points, force: dir * f.bfg_force, at: center, weapon: None });
            self.effects.push(PointEffect { name: "fireball_bfgdamage", at: center, velocity: -dir, count: 1.0 });
        }
    }

    /// Ask for a reload (`WEAPON_REQUEST_RELOAD`), done at the next step
    /// if the weapon in hand has a magazine.
    pub fn request_reload(&mut self) {
        self.reload_requested = true;
    }

    /// Shots left in the rifle's magazine, -1 when it must be reloaded,
    /// and whether it is reloading.
    pub fn rifle_magazine(&self) -> (f32, bool) {
        (self.rifle_clip.shots, self.rifle_clip.reload_until.is_some())
    }

    /// The same for the flak's magazine.
    pub fn flak_magazine(&self) -> (f32, bool) {
        (self.flak_clip.shots, self.flak_clip.reload_until.is_some())
    }

    /// `pointparticles(<weapon>_muzzleflash, weapon_shotorg_visual,
    /// weapon_shotdir * speed, count)`: the visual origin is the shot tag
    /// 48 units further forward, with right-handed `cl_gunalign`, not kept
    /// out of walls.
    #[allow(clippy::too_many_arguments)]
    fn muzzle(&mut self, name: &'static str, aim: Aim, tag: Vec3, p: &Params, world: &WorldTrace, speed: f32, count: f32) {
        let (_, dir) = shot_setup(aim, tag, p, world);
        let (right, up) = view_axes(aim.forward);
        let tag = if tag.x > 0.0 { tag } else { Vec3::ZERO };
        let at = aim.eye + aim.forward * (p.shoot_forward + 48.0) + right * -tag.y + up * tag.z;
        self.effects.push(PointEffect { name, at, velocity: dir * speed, count });
    }

    /// `casing_spawn` with `g_casings 2`: a shotgun `shell` or a bullet's
    /// brass from the gun's `shell` tag (`spawnorigin`; `cl_gunalign 3`
    /// without the centring bit leaves it where the model has it), or from
    /// its shot tag without one. It flies right at 50 to 100 units/s, back
    /// at 25 to 50 and up at `lift` less 0 to 5 (30 for shells, 70 for
    /// brass).
    fn casing(&mut self, aim: Aim, shot: Vec3, shell_tag: Vec3, shell: bool) {
        let (right, up) = view_axes(aim.forward);
        let o = if shell_tag != Vec3::ZERO { shell_tag } else { shot };
        // The tag's Y points left.
        let at = aim.eye + aim.forward * o.x - right * o.y + up * o.z;
        let lift = if shell { 30.0 } else { 70.0 };
        let velocity = (self.random() * 50.0 + 50.0) * right - aim.forward * (self.random() * 25.0 + 25.0) - (self.random() * 5.0 - lift) * up;
        let f = aim.forward;
        let angles = Vec3::new(f.z.clamp(-1.0, 1.0).asin().to_degrees(), f.y.atan2(f.x).to_degrees(), 0.0);
        self.casings.push(Casing { shell, at, velocity, angles });
    }

    /// The flash models shown since the last call.
    pub fn take_flash_models(&mut self) -> Vec<FlashModel> {
        std::mem::take(&mut self.flash_models)
    }

    /// The casings thrown since the last call.
    pub fn take_casings(&mut self) -> Vec<Casing> {
        std::mem::take(&mut self.casings)
    }

    /// The blasts since the last call, for what else they reach (the
    /// portals).
    pub fn take_blasts(&mut self) -> Vec<(Vec3, Splash)> {
        std::mem::take(&mut self.blasts)
    }

    /// The hits to praise since the last call, see [`Praise`].
    pub fn take_praises(&mut self) -> Vec<Praise> {
        std::mem::take(&mut self.praises)
    }

    /// The sounds played since the last call.
    pub fn take_sounds(&mut self) -> Vec<SoundEvent> {
        std::mem::take(&mut self.sounds)
    }

    /// `sound(self, channel, name, VOL_BASE, ATTN_NORM)`, from the shooter.
    fn sound(&mut self, name: &'static str, channel: i32) {
        self.sounds.push(SoundEvent { name, channel, at: None, volume: VOL_BASE, attenuation: ATTN_NORM, projectile: None });
    }

    /// Where each projectile with an id is, for its sounds to follow it
    /// (`cl_gameplayfix_soundsmovewithentities`).
    pub fn projectile_origins(&self) -> impl Iterator<Item = (u32, Vec3)> + '_ {
        let beam = self.zapper_sound.zip(self.zapper_beam).map(|(id, (_, end))| (id, end));
        self.projectiles.iter().filter(|pr| pr.id != 0).map(|pr| (pr.id, pr.origin)).chain(beam)
    }

    /// Number the new projectiles, start the fly loop of those that have
    /// one (`projectile_loopsound` in the client's `projectile_read`), and
    /// silence the loops of those gone (`projectile_remove` plays
    /// `misc/null.wav` on `CHAN_PROJECTILE`). Ids are 1 to 65535 and wrap.
    fn sound_projectiles(&mut self) {
        // The zapper's beam entity (`zapper_read`): `zapper_fly.wav` from
        // where it ends while on, `misc/null.wav` once gone
        // (`Zapper_Remove`).
        match (self.zapper_beam, self.zapper_sound) {
            (Some((_, end)), None) => {
                self.projectile_id = self.projectile_id % 0xFFFF + 1;
                let id = self.projectile_id;
                self.zapper_sound = Some(id);
                self.projectile_sound(id, end, "weapons/zapper_fly.wav");
            }
            (None, Some(id)) => {
                self.zapper_sound = None;
                self.projectile_sound(id, Vec3::ZERO, NULL_SOUND);
            }
            _ => {}
        }
        let gone: Vec<u32> = self.looping.iter().copied().filter(|&id| !self.projectiles.iter().any(|pr| pr.id == id)).collect();
        for id in gone {
            self.looping.retain(|&l| l != id);
            self.projectile_sound(id, Vec3::ZERO, NULL_SOUND);
        }
        for i in 0..self.projectiles.len() {
            if self.projectiles[i].id != 0 {
                continue;
            }
            self.projectile_id = self.projectile_id % 0xFFFF + 1;
            let pr = &mut self.projectiles[i];
            pr.id = self.projectile_id;
            let (id, at) = (pr.id, pr.origin);
            if let Some(name) = pr.kind.fly_sound() {
                self.looping.push(id);
                self.projectile_sound(id, at, name);
            }
        }
    }

    /// `sound(projectile, CHAN_PROJECTILE, name, VOL_BASE, ATTN_NORM)`.
    fn projectile_sound(&mut self, id: u32, at: Vec3, name: &'static str) {
        self.sounds.push(SoundEvent { name, channel: CHAN_PROJECTILE, at: Some(at), volume: VOL_BASE, attenuation: ATTN_NORM, projectile: Some(id) });
    }

    /// `weapon_setup_shot`'s sound (none if empty), on `CHAN_WEAPON`, and with the
    /// strength `strength_fire.wav` on `CHAN_AUTO`: once a frame
    /// (`lastshot_time < time`).
    fn fire_sound(&mut self, name: &'static str) {
        self.shot(name, recoil(&self.current));
    }

    /// `weapon_setup_shot` with its `recoil`: with `g_norecoil 0` and
    /// `g_recoil_extra 0`, the view kicks up to at least `recoil` degrees
    /// (`punchangle_x = min(punchangle_x, -recoil)`); then the sound.
    fn shot(&mut self, name: &'static str, recoil: f32) {
        self.punch = self.punch.min(-recoil);
        if self.last_shot_time >= self.time {
            return;
        }
        self.last_shot_time = self.time;
        if !name.is_empty() {
            self.sound(name, CHAN_WEAPON);
        }
        if self.strength {
            self.sound("weapons/strength_fire.wav", CHAN_AUTO);
        }
    }

    /// The flak's charge, 0 to 1 (the HUD's charge indicator).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn flak_charge(&self) -> f32 {
        self.flak_charge.clamp(0.0, 1.0)
    }

    /// `weapon_pryaxe_melee`: the first player or corpse on the line from
    /// 10 units behind the shot origin to the primary's `range` ahead,
    /// in front of any wall, takes the fire's damage, pushed along the
    /// aim; a wall shows the axe's impact.
    fn axe_strike(&mut self, aim: Aim, fire: &AxeFire, p: &Params, world: &WorldTrace, bodies: &[Body], hits: &mut Vec<Hit>) {
        self.count_fired(Some("pryaxe"), 1.0);
        let (origin, dir) = shot_setup(aim, p.pryaxe_shot_tag, p, world);
        let from = origin - dir * 10.0;
        let (fraction, wall, _) = world(from, origin + dir * p.pryaxe_primary.range);
        let others: Vec<Body> = bodies.iter().copied().filter(|b| b.target != Target::Player).collect();
        if let Some((t, body)) = first_body(from, wall, &others) {
            let at = from + (wall - from) * t;
            hits.push(Hit { target: body.target, damage: fire.damage, force: dir * fire.force, at, weapon: None });
        } else if fraction < 1.0 {
            self.impacts.push(Impact { at: wall, backoff: -dir, kind: ImpactKind::PryAxe });
        }
    }

    /// `weapon_pryaxe_throw`: the axe leaves the shot origin along the
    /// shot, its speed gaining the thrower's.
    fn axe_throw(&mut self, aim: Aim, fire: &AxeFire, p: &Params, world: &WorldTrace) {
        self.count_fired(Some("pryaxe"), 1.0);
        let (origin, dir) = shot_setup(aim, p.pryaxe_shot_tag, p, world);
        self.axe = Some(ThrownAxe {
            origin,
            velocity: newton_velocity(aim.velocity, dir * fire.throw_speed),
            speed: fire.throw_speed,
            damage: fire.throw_damage,
            force: fire.throw_force,
            thrown_at: self.time,
            die_at: self.time + 10.0,
            returning: false,
        });
    }

    /// The thrown axe's flight (`weapon_pryaxe_touch`, `_flyback_think`).
    /// Its first touch hurts a player or corpse, or shows its impact on a
    /// wall that is not the sky, then it flies back. Caught, the axe is
    /// raised again (`g_balance_weaponswitchdelay`) once it was put down.
    fn move_axe(&mut self, dt: f32, world: &WorldTrace, bodies: &[Body], sky: &dyn Fn(Vec3, Vec3) -> bool, hits: &mut Vec<Hit>) {
        let Some(axe) = &mut self.axe else { return };
        if axe.returning {
            let Some(owner) = bodies.iter().find(|b| b.target == Target::Player) else {
                self.axe = None;
                return;
            };
            let to = (owner.mins + owner.maxs) * 0.5 - axe.origin;
            if to.length() < axe.speed * SYS_TICRATE {
                let thrown_at = axe.thrown_at;
                self.axe = None;
                if self.current == "pryaxe" && self.switching.is_none() {
                    let put_down = (thrown_at + self.switch_delay).max(self.time);
                    self.ready_at = self.ready_at.max(put_down + self.switch_delay);
                }
                return;
            }
            axe.velocity = to.normalize() * axe.speed;
            axe.origin += axe.velocity * dt;
            return;
        }
        if self.time >= axe.die_at {
            axe.returning = true;
            return;
        }
        let end = axe.origin + axe.velocity * dt;
        let (fraction, wall, _) = world(axe.origin, end);
        let others: Vec<Body> = bodies
            .iter()
            .filter(|b| b.target != Target::Player)
            .map(|b| Body { mins: b.mins - AXE_SIZE, maxs: b.maxs + AXE_SIZE, ..*b })
            .collect();
        let dir = axe.velocity.normalize_or_zero();
        if let Some((t, body)) = first_body(axe.origin, wall, &others) {
            axe.origin += (wall - axe.origin) * t;
            axe.returning = true;
            hits.push(Hit { target: body.target, damage: axe.damage, force: dir * axe.force, at: axe.origin, weapon: None });
        } else if fraction < 1.0 {
            let from = axe.origin;
            axe.origin = wall;
            axe.returning = true;
            if !sky(from, end) {
                self.impacts.push(Impact { at: wall, backoff: -dir, kind: ImpactKind::PryAxe });
            }
        } else {
            axe.origin = end;
        }
    }

    /// `weapon_clip_reload` for the flak; without shells for a shot, the
    /// laser.
    fn flak_reload(&mut self, ammo: &[f32], p: &Params) {
        if self.flak_clip.reload(&p.flak.magazine, ammo[SHELLS], flak_per_shot(p), self.time) == Reload::SwitchAway {
            self.switch_to("laser");
        }
    }

    /// `weapon_flak_attack`: a shot from the magazine, its pellets spread
    /// by the charge, which is spent.
    fn flak_attack(&mut self, aim: Aim, ammo: &mut [f32], p: &Params, world: &WorldTrace) {
        let f = &p.flak;
        self.flak_clip.shots -= 1.0;
        self.fire_sound("weapons/shotgun_fire.wav");
        self.muzzle("shotgun_muzzleflash", aim, p.flak_shot_tag, p, world, 1000.0, p.shotgun_primary.ammo);
        self.casing(aim, p.flak_shot_tag, p.shell_tags.flak, true);
        self.flash_models.push(FlashModel::Shotgun);
        let mut pellets = f.primary;
        if f.charge > 0.0 {
            let c = self.flak_charge.clamp(0.0, 1.0);
            pellets.spread_side *= (1.0 - c) + f.charge_spreadmod_side * c;
            pellets.spread_vertical *= (1.0 - c) + f.charge_spreadmod_vertical * c;
        }
        let (origin, dir) = shot_setup(aim, p.flak_shot_tag, p, world);
        let (right, up) = view_axes(aim.forward);
        for _ in 0..pellets.bullets {
            self.flak_pellet(origin, dir, right, up, &pellets, aim.velocity, false);
        }
        ammo[SHELLS] -= f.ammo;
        self.flak_charge = 0.0;
    }

    /// `weapon_flak_bomb`: a bomb thrown with gravity, from the magazine.
    fn flak_bomb(&mut self, aim: Aim, ammo: &mut [f32], p: &Params, world: &WorldTrace) {
        let f = &p.flak;
        ammo[SHELLS] -= f.secondary_ammo;
        self.flak_clip.shots -= 1.0;
        self.fire_sound("weapons/grenade_fire.wav");
        self.muzzle("grenadelauncher_muzzleflash", aim, p.flak_shot_tag, p, world, 1000.0, 1.0);
        let (origin, dir) = shot_setup(aim, p.flak_shot_tag, p, world);
        let (_, up) = view_axes(aim.forward);
        let velocity = newton_velocity(aim.velocity, dir * f.bomb_speed + up * f.bomb_speed_up);
        let none = Splash { damage: 0.0, edge_damage: 0.0, radius: 0.0, force: 0.0 };
        self.projectiles.push(Projectile {
            gravity: true,
            ..Projectile::new(ImpactKind::FlakBomb, origin, velocity, self.time + f.bomb_lifetime, none)
        });
    }

    /// `weapon_flak_pellet`: a pellet (`PROJECTILE_BULLET_BIG`) with
    /// gravity that bounces (`MOVETYPE_BOUNCE`, as `projectile_setup`
    /// makes of `MOVETYPE_BOUNCEMISSILE` with a gravity factor), or that
    /// stops at the first wall without bounces (`MOVETYPE_TOSS`). `right`
    /// and `up` are the global `v_right` and `v_up` of the moment; its
    /// speed gains that of `carrier`, the shooter or the bursting bomb
    /// (`weapon_setup_projectile_velocity` with the pellet's owner).
    /// `hits_owner`: the bomb's pellets, without an owner, can hit their
    /// shooter at once. They vanish after 10 s.
    #[allow(clippy::too_many_arguments)]
    fn flak_pellet(&mut self, origin: Vec3, dir: Vec3, right: Vec3, up: Vec3, f: &FlakPellets, carrier: Vec3, hits_owner: bool) {
        let side = (self.random() * 2.0 - 1.0) * f.spread_side;
        let vertical = (self.random() * 2.0 - 1.0) * f.spread_vertical;
        let velocity = (dir + right * side + up * vertical).normalize_or_zero() * f.speed + Vec3::Z * f.speed_up;
        let velocity = newton_velocity(carrier, velocity);
        let hit = Splash { damage: f.damage, edge_damage: 0.0, radius: 0.0, force: f.force };
        self.projectiles.push(Projectile {
            gravity: true,
            gravity_scale: f.gravity,
            bounce: f.bounces > 0,
            wall_bounces: f.bounces,
            hits_owner,
            // A bomb's pellets are the flak's too (counted as the super
            // shotgun's number, which the flak takes).
            weapon: Some("flak"),
            ..Projectile::new(ImpactKind::BigPellet, origin, velocity, self.time + SCATTER_LIFETIME, hit)
        });
    }

    /// `weapon_clip_reload` for the rifle; without nails for a shot, the
    /// laser.
    fn rifle_reload(&mut self, ammo: &[f32], p: &Params) {
        if self.rifle_clip.reload(&p.rifle, ammo[NAILS], rifle_per_shot(p), self.time) == Reload::SwitchAway {
            self.switch_to("laser");
        }
    }

    /// `weapon_hlac_attack` or `_attack2`: `shots` bolts, spread by
    /// `spread + spread_add * counter`, up to `spread_max`.
    fn hlac_bolts(&mut self, aim: Aim, h: &Hlac, counter: u32, p: &Params, world: &WorldTrace) {
        self.fire_sound("weapons/lasergun_fire.wav");
        self.muzzle("laser_muzzleflash", aim, p.hlac_shot_tag, p, world, 1000.0, 1.0);
        let spread = hlac_spread(h, counter, aim.crouching);
        let (origin, dir) = shot_setup(aim, p.hlac_shot_tag, p, world);
        for _ in 0..h.shots {
            let velocity = newton_velocity(aim.velocity, (dir + self.random_vec() * spread) * h.speed);
            self.projectiles.push(Projectile::new(ImpactKind::Hlac, origin, velocity, self.time + h.lifetime, h.splash));
        }
    }

    /// `weapon_hagar_attack2`: a sticky mine along the view, not the true
    /// aim (`weapon_shotdir = v_forward`), thrown up a little.
    fn hagar_mine(&mut self, aim: Aim, p: &Params, world: &WorldTrace) {
        self.fire_sound("weapons/hagar_fire.wav");
        self.muzzle("hagar_muzzleflash", aim, p.hagar_shot_tag, p, world, 1000.0, 1.0);
        let m = &p.hagar_secondary;
        let (origin, _) = shot_setup(aim, p.hagar_shot_tag, p, world);
        let velocity = newton_velocity(aim.velocity, (aim.forward + self.random_vec() * m.spread) * m.speed + Vec3::Z * m.up);
        self.projectiles.push(Projectile {
            gravity: true,
            stick: true,
            ..Projectile::new(ImpactKind::HagarMine, origin, velocity, self.time + m.lifetime, m.splash)
        });
    }

    /// `bullet_railgun`: a line from the shot origin to the first wall, a
    /// unit into it (`end + dir`), through every other player on the way.
    #[allow(clippy::too_many_arguments)]
    fn rail(&mut self, aim: Aim, r: &Rail, tag: Vec3, p: &Params, world: &WorldTrace, bodies: &[Body], hits: &mut Vec<Hit>) {
        self.count_fired(weapon_name(&self.current), 1.0);
        let (start, dir) = shot_setup(aim, tag, p, world);
        let (fraction, end, _) = world(start, start + dir * (MAX_SHOT_DISTANCE + 1.0));
        for b in bodies.iter().filter(|b| b.target != Target::Player) {
            if let Some(t) = segment_box(start, end, b.mins, b.maxs) {
                let at = start + (end - start) * t;
                hits.push(Hit { target: b.target, damage: r.damage, force: dir * r.force, at, weapon: None });
            }
        }
        // "flash and burn the wall", with the force along the rail.
        if fraction < 1.0 {
            self.impacts.push(Impact { at: end, backoff: -dir, kind: ImpactKind::Nex });
        }
        self.trails.push(TrailStep { effect: "nex_beam", from: start, to: end, velocity: Vec3::ZERO });
    }

    /// `bullet` for each pellet or bullet: a tossed trace in 200 segments
    /// over its lifetime (`warpzone_trace_toss_through_zone`), up to 100
    /// times (`checks`): each wall or other player it meets is hit, then
    /// it goes on beyond if it can leave it (`bullet_leave_solid`).
    /// `tag` is the weapon's shot tag, `kind` the impact on walls.
    #[allow(clippy::too_many_arguments)]
    fn bullets(
        &mut self,
        aim: Aim,
        s: &Pellets,
        tag: Vec3,
        kind: ImpactKind,
        p: &Params,
        gravity: f32,
        world: &WorldTrace,
        bodies: &[Body],
        hits: &mut Vec<Hit>,
    ) {
        let (start, forward) = shot_setup(aim, tag, p, world);
        let others: Vec<Body> = bodies.iter().copied().filter(|b| b.target != Target::Player).collect();
        // `dmg_radius`: `g_ballistics_materialconstant / bulletconstant`.
        let constant = p.material_constant / s.bullet_constant;
        let step = PELLET_LIFETIME / PELLET_SEGMENTS as f32;
        self.count_fired(weapon_name(&self.current), s.count as f32);
        for _ in 0..s.count {
            let dir = forward + self.random_vec() * s.spread;
            let launch = newton_velocity(aim.velocity, dir * s.speed);
            let (mut origin, mut velocity) = (start, launch);
            // `self.enemy`: the player last hit, not hit again until the
            // bullet meets a wall.
            let mut enemy = None;
            let mut drawn = 0.0;
            'checks: for _ in 0..BULLET_CHECKS {
                for _ in 0..PELLET_SEGMENTS {
                    let next_velocity = velocity - Vec3::Z * gravity * s.gravity_factor * step;
                    let end = origin + (velocity + next_velocity) * 0.5 * step;
                    let (fraction, wall, _) = world(origin, end);
                    let candidates: Vec<Body> = others.iter().copied().filter(|b| Some(b.target) != enemy).collect();
                    // `bullet_hit`: damage scaled by the share of the
                    // launch speed left, squared.
                    let f = (next_velocity.length() / launch.length()).clamp(0.0, 1.0).powi(2);
                    if let Some((t, body)) = first_body(origin, wall, &candidates) {
                        let at = origin + (wall - origin) * t;
                        self.bullet_trail(s, origin, at, velocity, &mut drawn);
                        // `damage`: a head shot is judged on the bullet's
                        // line 0.1 s either side of the hit.
                        let head = !body.corpse && head_hit(&body, at - velocity * 0.1, at + velocity * 0.1);
                        let damage = s.damage * f * if head { 1.0 + s.headshot_bonus } else { 1.0 };
                        hits.push(Hit { target: body.target, damage, force: velocity.normalize_or_zero() * s.force * f, at, weapon: None });
                        // `bullet_hit` with a `dmg_edge` (head shot bonus):
                        // a living player's head, or a flying player.
                        if s.headshot_bonus != 0.0 && matches!(body.target, Target::Figure(_)) && damage > 0.0 {
                            let target = body.target;
                            if head {
                                self.praises.push(Praise { target, sound: "announcer/male/headshot.wav", needs_alive: true, needs_flying: false });
                            }
                            self.praises.push(Praise { target, sound: "announcer/male/awesome.wav", needs_alive: true, needs_flying: true });
                        }
                        enemy = Some(body.target);
                        if body.armored {
                            break 'checks;
                        }
                        match leave_solid(at, velocity, constant, p.ballistics_min_distance, true, world, &others) {
                            Some((exit, v)) => {
                                (origin, velocity) = (exit, v);
                                continue 'checks;
                            }
                            None => break 'checks,
                        }
                    }
                    if fraction < 1.0 {
                        self.bullet_trail(s, origin, wall, velocity, &mut drawn);
                        // `bullet` sends `EFFECT_IMPACT_PELLET` (or
                        // `_BULLET`) where it enters a wall...
                        let d = velocity.normalize_or_zero();
                        self.impacts.push(Impact { at: wall, backoff: -d, kind });
                        enemy = None;
                        // A unit in, already out of a thinner surface
                        // (`trace_startsolid` false).
                        let inside = world(wall + d, wall - d).0 >= 1.0;
                        match leave_solid(wall, velocity, constant, p.ballistics_min_distance, inside, world, &others) {
                            Some((exit, v)) => {
                                // ...and `bullet_leave_solid_think` where
                                // it leaves it.
                                self.impacts.push(Impact { at: exit, backoff: d, kind });
                                (origin, velocity) = (exit, v);
                                continue 'checks;
                            }
                            None => break 'checks,
                        }
                    }
                    self.bullet_trail(s, origin, end, velocity, &mut drawn);
                    origin = end;
                    velocity = next_velocity;
                }
                break;
            }
        }
    }

    /// The trail of a bullet's flight, along its first
    /// [`BULLET_TRAIL_REACH`] units only.
    fn bullet_trail(&mut self, s: &Pellets, from: Vec3, to: Vec3, velocity: Vec3, drawn: &mut f32) {
        let length = (to - from).length();
        if *drawn >= BULLET_TRAIL_REACH || length == 0.0 {
            return;
        }
        let to = from + (to - from) * ((BULLET_TRAIL_REACH - *drawn) / length).min(1.0);
        *drawn += length;
        self.trails.push(TrailStep { effect: s.trail, from, to, velocity });
    }

    /// Fly the projectiles: steer and detonate rockets
    /// (`weapon_rocketlauncher_think`), then explode on the first wall or
    /// other player, or at the end of a rocket's life.
    #[allow(clippy::too_many_arguments)]
    fn move_projectiles(
        &mut self,
        dt: f32,
        aim: Option<Aim>,
        p: &Params,
        gravity: f32,
        world: &WorldTrace,
        bodies: &[Body],
        liquid: &dyn Fn(Vec3) -> bool,
        hits: &mut Vec<Hit>,
    ) {
        let time = self.time;
        let r = p.rocket;
        let holding_launcher = self.current == "rocketlauncher";
        // `self.lastrocket.lastrocket`: older rockets only detonate while
        // the last one fired still flies.
        let last_flying = self.projectiles.iter().any(|q| q.last);
        // The shooter is the projectiles' owner: never touched.
        let others: Vec<Body> = bodies.iter().copied().filter(|b| b.target != Target::Player).collect();
        // Fire mines (`SOLID_CORPSE`) pass through corpses.
        let living: Vec<Body> = bodies.iter().copied().filter(|b| !b.corpse).collect();
        let living_others: Vec<Body> = others.iter().copied().filter(|b| !b.corpse).collect();
        let shooter_center = bodies.iter().find(|b| b.target == Target::Player).map(|b| (b.mins + b.maxs) * 0.5);
        let mut i = 0;
        // The hits of the projectile moved last, to give its weapon.
        let mut moved: Option<(usize, Option<&'static str>)> = None;
        let mut bounce_sounds = Vec::new();
        let mut guide_sound = false;
        let mut guide_effects = Vec::new();
        while i < self.projectiles.len() {
            if let Some((first, weapon)) = moved.take() {
                tag(&mut hits[first..], weapon);
            }
            moved = Some((hits.len(), self.projectiles[i].weapon));
            let pr = &mut self.projectiles[i];
            let mut explode_at = None;
            if time >= pr.die_at {
                // Laser, crylink shots and fire mines vanish
                // (`stdproc_remove`); the others explode.
                if matches!(pr.kind, ImpactKind::Laser | ImpactKind::Hlac | ImpactKind::Crylink | ImpactKind::CrylinkBig | ImpactKind::FireMine | ImpactKind::BigPellet) {
                    self.projectiles.swap_remove(i);
                    continue;
                }
                explode_at = Some((pr.origin, None));
            }
            // `weapon_fireball_mine_think` and `weapon_fireball_think`.
            if let Some(laser) = pr.laser
                && explode_at.is_none()
                && time >= pr.next_think
            {
                pr.next_think = time + FIRE_THINK;
                if pr.kind == ImpactKind::FireMine {
                    // `waterlevel`, at a point's feet.
                    if liquid(pr.origin + Vec3::Z) {
                        self.projectiles.swap_remove(i);
                        continue;
                    }
                    // Hot once far from its shooter for 3 thinks in a row.
                    if !pr.hits_owner && let Some(center) = shooter_center {
                        if (pr.origin - center).length() > laser.radius {
                            pr.far_count += 1;
                            if pr.far_count == 3 {
                                pr.hits_owner = true;
                            }
                        } else {
                            pr.far_count = 0;
                        }
                    }
                }
                let (o, spare) = (pr.origin, !pr.hits_owner);
                self.fire_laser(o, &laser, spare, world, bodies);
            }
            let pr = &mut self.projectiles[i];
            if pr.shot_down_at.is_some_and(|at| time > at) {
                explode_at = Some((pr.origin, None));
            }
            // `weapon_hagar_sticked_think`: anyone who can take damage
            // within half the splash radius sets a stuck mine off, its
            // shooter included.
            if pr.stuck
                && explode_at.is_none()
                && bodies.iter().any(|b| !b.corpse && box_distance(pr.origin, b.mins, b.maxs) < pr.splash.radius / 2.0)
            {
                explode_at = Some((pr.origin, None));
            }
            if let Some((at, velocity)) = pr.straighten
                && time >= at
            {
                pr.velocity = velocity;
                pr.straighten = None;
            }
            if pr.kind == ImpactKind::Rocket && explode_at.is_none() {
                // Speed up towards the cruise speed.
                let dir = pr.velocity.normalize_or_zero();
                let missing = r.speed - pr.velocity.dot(dir);
                if missing > 0.0 {
                    pr.velocity += dir * (r.speed_accel * dt).min(missing);
                }
                if holding_launcher && let Some(aim) = aim {
                    if pr.last && !self.rl_release && r.guide_rate > 0.0 && time > pr.guide_from {
                        let f = if r.guide_rate_delay > 0.0 { ((time - pr.guide_from) / r.guide_rate_delay).clamp(0.0, 1.0) } else { 1.0 };
                        let speed = pr.velocity.length();
                        let (shot_origin, shot_dir) = shot_setup(aim, p.rocket_shot_tag, p, world);
                        // Aim `guidegoal` units ahead of the rocket's
                        // place along the line of sight.
                        let goal = shot_origin + ((pr.origin - shot_origin).dot(shot_dir) + r.guide_goal) * shot_dir;
                        let turn = (r.guide_rate * f * dt).min(180.0);
                        let new_dir = steer_to(pr.velocity.normalize_or_zero(), (goal - pr.origin).normalize_or_zero(), turn);
                        pr.velocity = new_dir * speed;
                        // The first steering step: `rocket_guide` particles
                        // and `rocket_mode.wav` from the shooter on
                        // `CHAN_WEAPON2` ("TODO add a better sound here").
                        if !pr.guided {
                            pr.guided = true;
                            guide_sound = true;
                            guide_effects.push(PointEffect { name: "rocket_guide", at: pr.origin, velocity: pr.velocity, count: 1.0 });
                        }
                    }
                    if pr.detonate && last_flying && time >= pr.detonate_from {
                        explode_at = Some((pr.origin, None));
                    }
                }
            }
            let mut bounced = Vec::new();
            // Exploding by touching something, not by time or damage.
            let mut touched = false;
            if explode_at.is_none() && (pr.gravity || pr.reflect) {
                let was_stuck = pr.stuck;
                let mine = pr.kind == ImpactKind::FireMine;
                let (some, all): (&[Body], &[Body]) = if mine { (&living_others, &living) } else { (&others, bodies) };
                let (moved, hit, bounces) = toss(pr, dt, gravity * pr.gravity_scale, world, some, all);
                if pr.stuck && !was_stuck {
                    pr.die_at = time + p.hagar_secondary.sticked_lifetime;
                }
                if let Some(trail) = pr.kind.trail() {
                    if mine {
                        // `projectile_draw`: a fire mine's trail ends a
                        // unit above it, so it shows at rest too.
                        self.trails.push(TrailStep { effect: trail, from: moved.0, to: moved.1 + Vec3::Z, velocity: pr.velocity });
                    } else if moved.0 != moved.1 {
                        self.trails.push(TrailStep { effect: trail, from: moved.0, to: moved.1, velocity: pr.velocity });
                    }
                }
                touched = hit.is_some();
                explode_at = hit;
                bounced = bounces;
                // `weapon_grenadelauncher_touch2`, `weapon_electro_touch`:
                // a bounce off a wall sounds (`sound_spam`: once a frame).
                if pr.bounced && explode_at.is_none() && matches!(pr.kind, ImpactKind::Grenade | ImpactKind::PlasmaBall) {
                    bounce_sounds.push((pr.id, pr.origin, pr.kind));
                }
            } else if explode_at.is_none() {
                let end = pr.origin + pr.velocity * dt;
                let (fraction, wall, _) = world(pr.origin, end);
                let direct = first_body(pr.origin, wall, &others);
                if direct.is_some() || fraction < 1.0 {
                    let at = direct.map_or(wall, |(t, _)| pr.origin + (wall - pr.origin) * t);
                    explode_at = Some((at, direct.map(|(_, b)| b.target)));
                    touched = true;
                } else {
                    if let Some(trail) = pr.kind.trail() {
                        self.trails.push(TrailStep { effect: trail, from: pr.origin, to: end, velocity: pr.velocity });
                    }
                    pr.origin = end;
                }
            }
            // `weapon_crylink_touch` on a wall with bounces left: a weaker
            // splash where it touched (`EFFECT_IMPACT_CRYLINK_BIG`).
            if pr.kind == ImpactKind::BigPellet {
                // `weapoon_supershotgun_touch`: each wall touch shows an
                // impact.
                for (at, velocity) in bounced.drain(..) {
                    self.impacts.push(Impact { at, backoff: -velocity.normalize_or_zero(), kind: ImpactKind::BigPellet });
                }
            }
            if !bounced.is_empty() {
                let f = pr.bounce_splash;
                let s = Splash { damage: pr.splash.damage * f, edge_damage: pr.splash.edge_damage * f, radius: pr.splash.radius, force: pr.splash.force * f };
                for (at, velocity) in bounced {
                    let backoff = -velocity.normalize_or_zero();
                    self.impacts.push(Impact { at, backoff, kind: ImpactKind::CrylinkBig });
                    hits.extend(radius_damage(at, &s, bodies, None));
                    self.blasts.push((at, s));
                    blast_projectiles(&mut self.projectiles, at, &s, ImpactKind::CrylinkBig, time, p);
                }
            }
            let pr = &mut self.projectiles[i];
            // `weapon_hook_touch2` or its lifetime over: the gravity bomb
            // stops and pulls (`weapon_hook_explode2`), showing its impact
            // with the first pull.
            if pr.kind == ImpactKind::HookBomb
                && let Some((at, _)) = explode_at
            {
                let backoff = -pr.velocity.try_normalize().unwrap_or(Vec3::NEG_Z);
                self.impacts.push(Impact { at, backoff, kind: ImpactKind::HookBomb });
                self.pulls.push(Pull { at, started: time, next: time, left: 1.0 });
                self.projectiles.swap_remove(i);
                continue;
            }
            // `weapon_flak_bomb_touch` on anything, or its lifetime over
            // (`weapon_flak_bomb_explode`): it bursts into pellets, along
            // its flight mirrored off a wall, along its flight into a
            // player, or in random directions without a touch.
            if pr.kind == ImpactKind::FlakBomb
                && let Some((at, target)) = explode_at
            {
                let (velocity, normal) = (pr.velocity, pr.touch_normal);
                self.projectiles.swap_remove(i);
                let movedir = if !touched {
                    Vec3::ZERO
                } else if target.is_some() {
                    velocity.normalize_or_zero()
                } else {
                    (velocity - normal * (normal.dot(velocity) * 2.0)).normalize_or_zero()
                };
                if touched {
                    self.effects.push(PointEffect { name: "hagar_explode", at, velocity, count: 1.0 });
                }
                let f = p.flak.secondary;
                if movedir != Vec3::ZERO {
                    let (right, up) = view_axes(movedir);
                    for _ in 0..f.bullets {
                        self.flak_pellet(at, movedir, right, up, &f, velocity, true);
                    }
                } else {
                    let still = FlakPellets { spread_side: 0.0, spread_vertical: 0.0, ..f };
                    for _ in 0..f.bullets {
                        let dir = self.random_vec();
                        self.flak_pellet(at, dir, Vec3::ZERO, Vec3::ZERO, &still, velocity, true);
                    }
                }
                continue;
            }
            // `weapoon_supershotgun_touch` on the last wall or anyone: the
            // pellet's own damage, no blast.
            if pr.kind == ImpactKind::BigPellet
                && let Some((at, target)) = explode_at
            {
                let dir = pr.velocity.normalize_or_zero();
                match target {
                    Some(target) => hits.push(Hit { target, damage: pr.splash.damage, force: dir * pr.splash.force, at, weapon: None }),
                    None => self.impacts.push(Impact { at, backoff: -dir, kind: ImpactKind::BigPellet }),
                }
                self.projectiles.swap_remove(i);
                continue;
            }
            // `weapon_fireball_mine_touch`: a living player catches fire,
            // and the mine is gone.
            if pr.kind == ImpactKind::FireMine
                && let Some((_, Some(target))) = explode_at
            {
                let m = &p.fire_mines;
                self.burns.push(Burn { target, damage: m.damage, seconds: m.damage_time });
                self.projectiles.swap_remove(i);
                continue;
            }
            if let Some((at, direct)) = explode_at {
                let (splash, kind) = (pr.splash, pr.kind);
                // The explode functions, before the damage: a direct hit
                // may be an airshot, for the caller to judge.
                if let Some(target @ Target::Figure(_)) = direct
                    && let Some((sound, needs_alive)) = kind.airshot()
                {
                    self.praises.push(Praise { target, sound, needs_alive, needs_flying: true });
                }
                // `damage_radius`: the blast faces along the velocity, or
                // down for a projectile at rest.
                let backoff = -pr.velocity.try_normalize().unwrap_or(Vec3::NEG_Z);
                if let Some(trail) = pr.kind.trail()
                    && at != pr.origin
                {
                    self.trails.push(TrailStep { effect: trail, from: pr.origin, to: at, velocity: pr.velocity });
                }
                self.projectiles.swap_remove(i);
                // `weapon_fireball_explode` hits everyone in sight first.
                if kind == ImpactKind::Fireball && touched {
                    self.fireball_bfg(at, &p.fireball, world, bodies, hits);
                }
                self.impacts.push(Impact { at, backoff, kind });
                hits.extend(radius_damage(at, &splash, bodies, direct));
                self.blasts.push((at, splash));
                blast_projectiles(&mut self.projectiles, at, &splash, kind, time, p);
                continue;
            }
            i += 1;
        }
        if let Some((first, weapon)) = moved {
            tag(&mut hits[first..], weapon);
        }
        if guide_sound {
            self.sound("weapons/rocket_mode.wav", CHAN_WEAPON2);
        }
        self.effects.extend(guide_effects);
        // `weapon_grenadelauncher_touch2`, `weapon_electro_touch`: a bounce
        // off a wall sounds (`sound_spam`: once a frame at most).
        for (id, at, kind) in bounce_sounds {
            let name = match kind {
                ImpactKind::Grenade => GRENADE_BOUNCES[((self.random() * 6.0) as usize).min(5)],
                _ => "weapons/electro_bounce.wav",
            };
            self.projectile_sound(id, at, name);
        }
    }
}

/// The other projectiles with health around a blast (rockets, bouncing
/// grenades, electro balls) take it too, and leave the ground if pushed.
fn blast_projectiles(projectiles: &mut [Projectile], at: Vec3, splash: &Splash, kind: ImpactKind, time: f32, p: &Params) {
    for other in projectiles.iter_mut().filter(|o| o.health > 0.0 && o.shot_down_at.is_none()) {
        let size = if other.kind == ImpactKind::Rocket { ROCKET_SIZE } else { Vec3::ZERO };
        let body = Body { target: Target::Player, mins: other.origin - size, maxs: other.origin + size, center: other.origin, corpse: false, armored: false, burning: false };
        for hit in radius_damage(at, splash, &[body], None) {
            other.velocity += hit.force * other.force_scale;
            if hit.force != Vec3::ZERO && other.force_scale != 0.0 {
                other.on_ground = false;
            }
            other.health -= hit.damage;
            if other.health <= 0.0 {
                other.shot_down_at = Some(time);
                // `weapon_electro_damage`: a ball killed by a beam
                // (`plasma_prim`) or a combo (`plasma_chain`) becomes a
                // combo.
                if other.kind == ImpactKind::PlasmaBall && matches!(kind, ImpactKind::Plasma | ImpactKind::PlasmaCombo) {
                    other.kind = ImpactKind::PlasmaCombo;
                    other.splash = p.electro_combo;
                }
            }
        }
    }
}

/// Where the `n`th of `shots` crylink primary projectiles goes, on the
/// view's (right, up) axes before `spread`: the first along the aim, the
/// others on a circle at yaws `360 * (0.75 + (n - 0.5) / (shots - 1))`.
fn crylink_star(n: u32, shots: u32) -> glam::Vec2 {
    if n == 0 || shots < 2 {
        return glam::Vec2::ZERO;
    }
    let yaw = (360.0 * (0.75 + (n as f32 - 0.5) / (shots - 1) as f32)).to_radians();
    glam::Vec2::new(yaw.cos(), yaw.sin())
}

/// The secondary's line: from -1 to 1 along the right axis, centred
/// (`((n + 0.5) / shots) * 2 - 1`).
fn crylink_line(n: u32, shots: u32) -> glam::Vec2 {
    glam::Vec2::new((n as f32 + 0.5) / shots as f32 * 2.0 - 1.0, 0.0)
}

/// `SV_Physics_Toss` for a grenade (`MOVETYPE_TOSS`, or `MOVETYPE_BOUNCE`
/// when it bounces), with `sv_gameplayfix_slidemoveprojectiles 1` (the move
/// goes on after a bounce, up to 5 times) and
/// `sv_gameplayfix_grenadebouncedownslopes 1`. On the ground it stays put
/// unless moving up by at least 1/32 unit/s. A grenade that does not
/// bounce explodes on the first wall; any grenade explodes on a player.
/// A crylink projectile (`reflect`, `MOVETYPE_BOUNCEMISSILE`) has no
/// gravity and is mirrored off walls (overbounce 2) while it has bounces
/// left. `others` are the bodies it can hit, `bodies` everyone, its
/// shooter included once it has bounced.
/// Returns where it went this step, where it exploded, if it did, and
/// where it bounced with its velocity then.
#[allow(clippy::type_complexity)]
fn toss(
    pr: &mut Projectile,
    dt: f32,
    gravity: f32,
    world: &WorldTrace,
    others: &[Body],
    bodies: &[Body],
) -> ((Vec3, Vec3), Option<(Vec3, Option<Target>)>, Vec<(Vec3, Vec3)>) {
    let from = pr.origin;
    let mut bounced = Vec::new();
    pr.bounced = false;
    if pr.stuck {
        return ((from, from), None, bounced);
    }
    if pr.on_ground {
        if pr.velocity.z < 1.0 / 32.0 {
            return ((from, from), None, bounced);
        }
        pr.on_ground = false;
    }
    if pr.gravity {
        pr.velocity.z -= gravity * dt;
    }
    let mut left = dt;
    for _ in 0..5 {
        if left <= 0.0 {
            break;
        }
        if let Some(dir) = pr.velocity.try_normalize() {
            pr.heading = dir;
        }
        let end = pr.origin + pr.velocity * left;
        let (fraction, wall, normal) = world(pr.origin, end);
        let targets = if pr.hits_owner { bodies } else { others };
        if let Some((t, body)) = first_body(pr.origin, wall, targets) {
            let at = pr.origin + (wall - pr.origin) * t;
            return ((from, at), Some((at, Some(body.target))), bounced);
        }
        pr.origin = wall;
        if fraction >= 1.0 {
            break;
        }
        if pr.reflect {
            // `weapon_crylink_touch`: explode without bounces left.
            if pr.wall_bounces == 0 {
                return ((from, wall), Some((wall, None)), bounced);
            }
            pr.wall_bounces -= 1;
            bounced.push((wall, pr.velocity));
            pr.hits_owner = true;
            pr.straighten = None;
            left *= 1.0 - fraction.min(1.0);
            // `ClipVelocity` with overbounce 1 + `bouncefactor` 1.
            pr.velocity -= normal * (pr.velocity.dot(normal) * 2.0);
            continue;
        }
        if pr.stick {
            // `weapon_hagar_touch_stick`: held where it touched the world.
            pr.velocity = Vec3::ZERO;
            pr.stuck = true;
            return ((from, wall), None, bounced);
        }
        if !pr.bounce {
            pr.touch_normal = normal;
            return ((from, wall), Some((wall, None)), bounced);
        }
        // `weapoon_flak_pellet_touch`, before the bounce: gone at the
        // touch after its last bounce; each touch before counts down,
        // shows an impact and lets it hit its shooter (`owner = world`).
        if pr.kind == ImpactKind::BigPellet {
            if pr.wall_bounces == 0 {
                return ((from, wall), Some((wall, None)), bounced);
            }
            pr.wall_bounces -= 1;
            bounced.push((wall, pr.velocity));
            pr.hits_owner = true;
        }
        pr.bounced = true;
        left *= 1.0 - fraction.min(1.0);
        // `ClipVelocity` with overbounce 1 + `bouncefactor`.
        pr.velocity -= normal * (pr.velocity.dot(normal) * (1.0 + BOUNCE_FACTOR));
        if normal.z > 0.7 && pr.velocity.dot(normal).abs() < gravity * BOUNCE_STOP {
            pr.on_ground = true;
            pr.velocity = Vec3::ZERO;
            break;
        }
    }
    ((from, pr.origin), None, bounced)
}

/// Half the size of a rocket's box (`sv_projectile_rocket_size "3 -3 3"`).
const ROCKET_SIZE: Vec3 = Vec3::splat(3.0);

/// `weapon_rocketlauncher_rocket_steerto`: turn `this` towards `goal` by at
/// most `max_degrees`, in steps of at most 45°.
fn steer_to(this: Vec3, goal: Vec3, max_degrees: f32) -> Vec3 {
    let mut this = this;
    let mut max = max_degrees.to_radians();
    if this.dot(goal) > max.cos() {
        return goal;
    }
    while max > 45f32.to_radians() {
        this = steer_to(this, goal, 45.0);
        max -= 45f32.to_radians();
    }
    let v = goal - this;
    let steer = (v + v.dot(goal) * this).normalize_or_zero();
    (steer * max.tan() + this).normalize_or_zero()
}

/// `weapon_setup_shotdir` with `g_shootfromeye 0` and `g_shootfromcenter
/// 0`: the shot leaves `g_shootforward` units in front of the eyes, moved
/// right and up by the weapon's `shot` tag (its forward part is not used),
/// or just before a wall closer than that, and flies towards the point the
/// crosshair is on. Without a tag it leaves from the eyes along the view.
/// Returns the origin and the unit direction.
fn shot_setup(aim: Aim, tag: Vec3, p: &Params, world: &WorldTrace) -> (Vec3, Vec3) {
    let (right, up) = view_axes(aim.forward);
    let tag = if tag.x > 0.0 { tag } else { Vec3::ZERO };
    // The tag's Y points left, `v_right` right.
    let wanted = aim.eye + aim.forward * p.shoot_forward + right * -tag.y + up * tag.z;
    let (fraction, end, _) = world(aim.eye, wanted);
    let origin = if fraction < 1.0 { end + (aim.eye - end).normalize_or_zero() } else { wanted };
    if tag == Vec3::ZERO {
        return (origin, aim.forward);
    }
    let (_, point, _) = world(aim.eye, aim.eye + aim.forward * MAX_SHOT_DISTANCE);
    (origin, (point - origin).try_normalize().unwrap_or(aim.forward))
}

/// `weapon_calculate_projectile_velocity` with `g_projectiles_newton_style
/// 2`: the projectile keeps its direction, and its speed gains the
/// shooter's speed along it, between 1 and 5 times its own.
pub fn newton_velocity(shooter: Vec3, projectile: Vec3) -> Vec3 {
    let dir = projectile.normalize_or_zero();
    let speed = projectile.length();
    let pcos = shooter.dot(dir);
    let pspeed = shooter.length();
    let out = pcos + (speed * speed - pspeed * pspeed + pcos * pcos).max(0.0).sqrt();
    dir * out.clamp(speed, speed * 5.0)
}

/// The spread of an HLAC shot after `counter` stream shots.
fn hlac_spread(h: &Hlac, counter: u32, crouching: bool) -> f32 {
    let spread = (h.spread + h.spread_add * counter as f32).min(h.spread_max);
    if crouching { spread * h.crouch_spread } else { spread }
}

/// The super shotgun's barrels fired together.
#[derive(Debug, Clone, Copy)]
enum Barrels {
    /// All three: the primary.
    All,
    /// The left, then the right one: the secondary.
    Left,
    Right,
}

/// Where fire mines leave from in turn, along the view's up and right
/// axes from the shot origin (`f_diff` in `weapon_fireball_attack1`).
const FIRE_MINE_OFFSETS: [(f32, f32); 4] = [(-1.25, -3.75), (1.25, -3.75), (-1.25, 3.75), (1.25, 3.75)];
/// Seconds between a fire mine's or fireball's thinks.
const FIRE_THINK: f32 = 0.1;

/// The view's right and up axes (`makevectors`, without roll).
fn view_axes(forward: Vec3) -> (Vec3, Vec3) {
    let right = forward.cross(Vec3::Z).try_normalize().unwrap_or(Vec3::NEG_Y);
    (right, right.cross(forward))
}

/// `trace_line(o, to)` stops nowhere, or first at `target`: nothing else
/// of `bodies` or the world is in the way (`trace_fraction < 1 &&
/// trace_ent != e`).
fn in_sight(o: Vec3, to: Vec3, target: Target, world: &WorldTrace, bodies: &[Body]) -> bool {
    let (fraction, end, _) = world(o, to);
    match first_body(o, end, bodies) {
        Some((_, first)) => first.target == target,
        None => fraction >= 1.0,
    }
}

/// `bullet_leave_solid`: how a bullet at `at` with `velocity` comes out
/// of the wall or player it entered, losing `constant` energy (per unit
/// of mass) per unit travelled inside, and with what velocity. `inside`
/// says whether a unit in is still inside; if so, the way out is the
/// first face met tracing back from the farthest reach,
/// `0.5 * |velocity|² / constant`, to `at`. `None` when that reach is not
/// beyond `min_distance` or no way out is found within it.
fn leave_solid(
    at: Vec3,
    velocity: Vec3,
    constant: f32,
    min_distance: f32,
    inside: bool,
    world: &WorldTrace,
    bodies: &[Body],
) -> Option<(Vec3, Vec3)> {
    let v0 = velocity.length();
    let energy = 0.5 * v0 * v0;
    let reach = energy / constant;
    if reach <= min_distance {
        return None;
    }
    let dir = velocity / v0;
    let exit = if inside {
        let far = at + dir * reach;
        let (fraction, end, _) = world(far, at);
        // Boxes containing the far point are not met (a trace leaving a
        // solid does not hit it).
        let met: Vec<Body> = bodies.iter().copied().filter(|b| segment_box(far, far, b.mins, b.maxs).is_none()).collect();
        match first_body(far, end, &met) {
            Some((t, _)) => far + (end - far) * t,
            None if fraction < 1.0 => end,
            // `trace_fraction == 1`: it never got out.
            None => return None,
        }
    } else {
        at + dir
    };
    let left = energy - constant * (exit - at).length();
    if left <= 0.0 {
        return None;
    }
    Some((exit, velocity * ((2.0 * left).sqrt() / v0)))
}

/// `damage`'s head shot test for a standing player's box: whether the
/// segment crosses its head, above `1.3 * view_ofs_z - 0.3 * maxs_z` and
/// within 60 % of its width.
fn head_hit(b: &Body, from: Vec3, to: Vec3) -> bool {
    use crate::player::{STAND_MINS, STAND_VIEW_HEIGHT};
    let origin = Vec3::new((b.mins.x + b.maxs.x) * 0.5, (b.mins.y + b.maxs.y) * 0.5, b.mins.z - STAND_MINS.z);
    let half = (b.maxs - b.mins) * 0.5;
    let top = b.maxs.z - origin.z;
    let mins = Vec3::new(origin.x - 0.6 * half.x, origin.y - 0.6 * half.y, origin.z + 1.3 * STAND_VIEW_HEIGHT - 0.3 * top);
    let maxs = Vec3::new(origin.x + 0.6 * half.x, origin.y + 0.6 * half.y, b.maxs.z);
    segment_box(from, to, mins, maxs).is_some()
}

/// Distance from `point` to the nearest point of a box, as `findradius`
/// measures it.
fn box_distance(point: Vec3, mins: Vec3, maxs: Vec3) -> f32 {
    (point - point.clamp(mins, maxs)).length()
}

/// The first body the segment `from..to` enters, with its fraction.
fn first_body(from: Vec3, to: Vec3, bodies: &[Body]) -> Option<(f32, Body)> {
    bodies
        .iter()
        .filter_map(|b| segment_box(from, to, b.mins, b.maxs).map(|t| (t, *b)))
        .min_by(|a, b| a.0.total_cmp(&b.0))
}

/// Fraction where a segment enters a box (0 if it starts inside).
pub fn segment_box(from: Vec3, to: Vec3, mins: Vec3, maxs: Vec3) -> Option<f32> {
    let d = to - from;
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for k in 0..3 {
        if d[k].abs() < 1e-9 {
            if from[k] < mins[k] || from[k] > maxs[k] {
                return None;
            }
        } else {
            let (a, b) = ((mins[k] - from[k]) / d[k], (maxs[k] - from[k]) / d[k]);
            t0 = t0.max(a.min(b));
            t1 = t1.min(a.max(b));
            if t0 > t1 {
                return None;
            }
        }
    }
    Some(t0)
}

/// `damage_radius` with the through-floor factors at 1: every body whose
/// nearest point is within the radius takes damage falling off from the
/// centre value to the edge value, pushed away from the blast; the body
/// touched directly takes the full damage.
/// Give `weapon` to the hits that have none.
fn tag(hits: &mut [Hit], weapon: Option<&'static str>) {
    for hit in hits.iter_mut().filter(|h| h.weapon.is_none()) {
        hit.weapon = weapon;
    }
}

pub fn radius_damage(blast: Vec3, s: &Splash, bodies: &[Body], direct: Option<Target>) -> Vec<Hit> {
    let mut hits = Vec::new();
    for b in bodies {
        if Some(b.target) == direct {
            // `entity_nearest_point_on_box`.
            let center = (b.mins + b.maxs) * 0.5;
            let at = blast.clamp(b.mins, b.maxs);
            hits.push(Hit { target: b.target, damage: s.damage, force: (center - blast).normalize_or_zero() * s.force, at, weapon: None });
            continue;
        }
        let nearest = blast.clamp(b.mins, b.maxs);
        // Round up a little to ensure full damage on contact.
        let power = (1.0 - ((nearest - blast).length() - 2.0) / s.radius).min(1.0);
        if power <= 0.0 {
            continue;
        }
        let damage = s.damage * power + s.edge_damage * (1.0 - power);
        let scale = if s.damage != 0.0 { damage / s.damage } else { 1.0 };
        let force = (b.center - blast).normalize_or_zero() * scale * s.force;
        hits.push(Hit { target: b.target, damage, force, at: nearest, weapon: None });
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(start: Vec3, end: Vec3) -> (f32, Vec3, Vec3) {
        let _ = start;
        (1.0, end, Vec3::ZERO)
    }

    /// A wall at `x` facing back along -X.
    fn wall_at(x: f32) -> impl Fn(Vec3, Vec3) -> (f32, Vec3, Vec3) {
        move |s: Vec3, e: Vec3| {
            if e.x <= x {
                (1.0, e, Vec3::ZERO)
            } else {
                let f = (x - s.x) / (e.x - s.x);
                (f, s + (e - s) * f, Vec3::NEG_X)
            }
        }
    }

    /// A floor at z = 0.
    fn floor(s: Vec3, e: Vec3) -> (f32, Vec3, Vec3) {
        if e.z >= 0.0 {
            (1.0, e, Vec3::ZERO)
        } else {
            let f = s.z / (s.z - e.z);
            (f, s + (e - s) * f, Vec3::Z)
        }
    }

    fn body(target: Target, origin: Vec3) -> Body {
        Body {
            target,
            mins: origin + Vec3::new(-16.0, -16.0, -24.0),
            maxs: origin + Vec3::new(16.0, 16.0, 45.0),
            center: origin + Vec3::new(0.0, 0.0, 10.5),
            corpse: false,
            armored: false,
            burning: false,
        }
    }

    fn aim_x() -> Aim {
        Aim { eye: Vec3::new(0.0, 0.0, 35.0), forward: Vec3::X, velocity: Vec3::ZERO, crouching: false, crouch_key: false }
    }

    fn run(a: &mut Arsenal, seconds: f32, primary: bool, secondary: bool, shells: &mut f32, bodies: &[Body]) -> Vec<Hit> {
        let mut ammo = [0.0; 5];
        ammo[SHELLS] = *shells;
        let hits = run_with(a, seconds, primary, secondary, &mut ammo, aim_x(), &open, bodies);
        *shells = ammo[SHELLS];
        hits
    }

    #[allow(clippy::too_many_arguments)]
    fn run_with(
        a: &mut Arsenal,
        seconds: f32,
        primary: bool,
        secondary: bool,
        ammo: &mut [f32; 5],
        aim: Aim,
        world: &WorldTrace,
        bodies: &[Body],
    ) -> Vec<Hit> {
        let p = Params::default();
        let mut hits = Vec::new();
        let dt = 1.0 / 125.0;
        for _ in 0..(seconds / dt).round() as usize {
            hits.extend(a.think(dt, primary, secondary, Some(aim), ammo, &p, 800.0, world, bodies, &|_| false, &|_, _| false));
        }
        hits
    }

    fn rockets(n: f32) -> [f32; 5] {
        let mut ammo = [0.0; 5];
        ammo[ROCKETS] = n;
        ammo
    }

    #[test]
    fn a_rocket_fires_once_per_press_and_explodes_on_a_player() {
        let target = body(Target::Figure(1), Vec3::new(1000.0, 0.0, 24.0));
        let mut a = Arsenal::new("rocketlauncher", &Params::default());
        let mut ammo = rockets(20.0);
        // Held 2 s: one rocket, 850 units/s, on the player within 1.2 s.
        let hits = run_with(&mut a, 2.0, true, false, &mut ammo, aim_x(), &open, &[target]);
        assert_eq!(ammo[ROCKETS], 15.0);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].target, Target::Figure(1));
        // A direct hit: the full 105.
        assert!((hits[0].damage - 105.0).abs() < 1e-3, "{:?}", hits[0]);
        let impacts = a.take_impacts();
        assert_eq!(impacts.len(), 1);
        assert_eq!(impacts[0].kind, ImpactKind::Rocket);
        assert!(!a.take_trails().is_empty());
        // A direct hit: maybe an airshot, even on a dead player.
        assert_eq!(a.take_praises(), [Praise { target: Target::Figure(1), sound: "announcer/male/airshot.wav", needs_alive: false, needs_flying: true }]);
        // Released, then pressed again: a second rocket.
        run_with(&mut a, 0.1, false, false, &mut ammo, aim_x(), &open, &[]);
        run_with(&mut a, 0.1, true, false, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(ammo[ROCKETS], 10.0);
    }

    #[test]
    fn a_rocket_loops_its_fly_sound_until_it_explodes() {
        let mut a = Arsenal::new("rocketlauncher", &Params::default());
        let mut ammo = rockets(10.0);
        run_with(&mut a, 0.008, true, false, &mut ammo, aim_x(), &wall_at(300.0), &[]);
        let id = a.projectiles[0].id;
        assert_ne!(id, 0);
        let fly: Vec<SoundEvent> = a.take_sounds().into_iter().filter(|s| s.projectile.is_some()).collect();
        assert_eq!(fly.len(), 1);
        assert_eq!((fly[0].name, fly[0].channel, fly[0].projectile), ("weapons/rocket_fly.wav", CHAN_PROJECTILE, Some(id)));
        assert_eq!(a.projectile_origins().collect::<Vec<_>>(), [(id, a.projectiles[0].origin)]);
        // Into the wall: silenced with misc/null.wav on the same channel.
        run_with(&mut a, 0.5, false, false, &mut ammo, aim_x(), &wall_at(300.0), &[]);
        assert!(a.projectiles.is_empty());
        let after: Vec<SoundEvent> = a.take_sounds().into_iter().filter(|s| s.projectile.is_some()).collect();
        assert_eq!(after.len(), 1);
        assert_eq!((after[0].name, after[0].channel, after[0].projectile), (NULL_SOUND, CHAN_PROJECTILE, Some(id)));
        // The next rocket takes the next id.
        run_with(&mut a, 1.0, true, false, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(a.projectiles[0].id, id + 1);
    }

    #[test]
    fn holding_the_primary_steers_the_rocket_to_the_crosshair() {
        let mut a = Arsenal::new("rocketlauncher", &Params::default());
        let mut ammo = rockets(5.0);
        run_with(&mut a, 0.2, true, false, &mut ammo, aim_x(), &open, &[]);
        // Look 90° to the left and keep holding: it turns at up to 90°/s.
        let left = Aim { forward: Vec3::Y, ..aim_x() };
        run_with(&mut a, 0.5, true, false, &mut ammo, left, &open, &[]);
        let f = a.projectiles().next().unwrap();
        let turned = f.velocity.normalize().angle_between(Vec3::X).to_degrees();
        assert!(turned > 35.0 && turned < 46.0, "{turned}");
        assert!((f.velocity.length() - 850.0).abs() < 0.1);
        // Released: it flies straight on.
        run_with(&mut a, 0.2, false, false, &mut ammo, left, &open, &[]);
        let g = a.projectiles().next().unwrap();
        assert!(g.velocity.normalize().angle_between(f.velocity.normalize()) < 1e-3);
    }

    #[test]
    fn the_secondary_detonates_rockets_once_they_are_old_enough() {
        let target = body(Target::Figure(0), Vec3::new(180.0, 100.0, 35.0));
        let mut a = Arsenal::new("rocketlauncher", &Params::default());
        let mut ammo = rockets(5.0);
        run_with(&mut a, 0.1, true, false, &mut ammo, aim_x(), &open, &[]);
        // Asked at 0.1 s, it waits until it is 0.2 s old: 170 units from
        // where it left, 11 units ahead of the eyes (14 forward, 3 back).
        let hits = run_with(&mut a, 0.2, false, true, &mut ammo, aim_x(), &open, &[target]);
        assert_eq!(a.projectiles().count(), 0);
        let impact = a.take_impacts()[0];
        assert!((impact.at.x - 181.0).abs() < 1.0, "{:?}", impact.at);
        // Splash on the player 100 units aside: less than the full damage.
        let on_figure: Vec<_> = hits.iter().filter(|h| h.target == Target::Figure(0)).collect();
        assert_eq!(on_figure.len(), 1);
        assert!(on_figure[0].damage < 105.0 && on_figure[0].damage > 40.0, "{:?}", on_figure[0]);
    }

    #[test]
    fn a_rocket_hits_the_wall_and_without_rockets_the_laser_comes_out() {
        let wall = wall_at(300.0);
        let mut a = Arsenal::new("rocketlauncher", &Params::default());
        let mut ammo = rockets(5.0);
        run_with(&mut a, 0.5, true, false, &mut ammo, aim_x(), &wall, &[]);
        let impacts = a.take_impacts();
        assert_eq!(impacts.len(), 1);
        assert!((impacts[0].at.x - 300.0).abs() < 1e-3);
        // No rockets left: the next press switches to the laser.
        run_with(&mut a, 0.1, false, false, &mut ammo, aim_x(), &open, &[]);
        run_with(&mut a, 1.0, true, false, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(a.current, "laser");
    }

    #[test]
    fn an_explosion_sets_off_the_rockets_around_it() {
        let mut a = Arsenal::new("rocketlauncher", &Params::default());
        let mut ammo = rockets(15.0);
        // Two rockets, one second apart.
        run_with(&mut a, 0.05, true, false, &mut ammo, aim_x(), &open, &[]);
        run_with(&mut a, 1.0, false, false, &mut ammo, aim_x(), &open, &[]);
        run_with(&mut a, 0.05, true, false, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(a.projectiles().count(), 2);
        // Put the second one 100 units behind the first one, then detonate
        // only the first.
        let first = a.projectiles.iter().position(|p| !p.last).unwrap();
        let ahead = a.projectiles[first].origin;
        let second = 1 - first;
        a.projectiles[second].origin = ahead - Vec3::X * 100.0;
        a.projectiles[first].detonate = true;
        a.projectiles[first].detonate_from = 0.0;
        // The detonation needs the launcher held and the last rocket alive.
        let step = |a: &mut Arsenal, ammo: &mut [f32; 5]| run_with(a, 0.008, false, false, ammo, aim_x(), &open, &[]);
        step(&mut a, &mut ammo);
        assert_eq!(a.take_impacts().len(), 1);
        // 100 units away: (1 - 95/150) of 105 plus the rest of 40, more than
        // its 40 health. Pushed back, it explodes at the next step.
        let pushed = a.projectiles().next().unwrap();
        assert!(pushed.velocity.x < 850.0, "{:?}", pushed.velocity);
        step(&mut a, &mut ammo);
        assert_eq!(a.take_impacts().len(), 1);
        assert_eq!(a.projectiles().count(), 0);
    }

    fn grenades(n: f32) -> [f32; 5] {
        rockets(n)
    }

    #[test]
    fn a_primary_grenade_arcs_and_explodes_on_the_first_wall() {
        let mut a = Arsenal::new("grenadelauncher", &Params::default());
        let mut ammo = grenades(20.0);
        let wall = wall_at(1000.0);
        run_with(&mut a, 0.008, true, false, &mut ammo, aim_x(), &wall, &[]);
        assert_eq!(ammo[ROCKETS], 16.0);
        // Along the view, not at the crosshair, with 200 up.
        let g = a.projectiles().next().unwrap();
        assert!((g.velocity.x - 2000.0).abs() < 1.0, "{:?}", g.velocity);
        assert!(g.velocity.z > 190.0 && g.velocity.z < 200.0, "{:?}", g.velocity);
        assert_eq!(g.spin, 0.0);
        // Refire 0.8 s: held on for 0.5 s more, still one grenade.
        run_with(&mut a, 0.5, true, false, &mut ammo, aim_x(), &wall, &[]);
        let impacts = a.take_impacts();
        assert_eq!(impacts.len(), 1);
        assert_eq!(impacts[0].kind, ImpactKind::Grenade);
        assert!((impacts[0].at.x - 1000.0).abs() < 1e-3);
        // Up by 200, then back down by gravity: half a second later it is
        // back at eye height (35 + 100 - 100).
        assert!((impacts[0].at.z - 35.0).abs() < 1.0, "{:?}", impacts[0].at);
        assert_eq!(ammo[ROCKETS], 16.0);
        assert!(a.take_trails().iter().all(|t| t.effect == "TR_KNIGHTSPIKE"));
    }

    #[test]
    fn a_secondary_grenade_bounces_rests_and_explodes_after_two_and_a_half_seconds() {
        let mut a = Arsenal::new("grenadelauncher", &Params::default());
        let mut ammo = grenades(4.0);
        // Thrown from 35 units up over a floor: it bounces, then rests.
        let hits = run_with(&mut a, 2.4, false, true, &mut ammo, aim_x(), &floor, &[]);
        assert!(hits.is_empty());
        assert_eq!(ammo[ROCKETS], 0.0);
        let g = a.projectiles().next().unwrap();
        assert_eq!(g.velocity, Vec3::ZERO, "resting: {g:?}");
        assert!(g.origin.z.abs() < 0.1 && g.origin.x > 500.0, "{g:?}");
        assert!(g.spin < -1000.0);
        assert!(a.take_impacts().is_empty());
        // `weapon_grenadelauncher_touch2`: its bounces sound, from it.
        let bounces: Vec<SoundEvent> = a.take_sounds().into_iter().filter(|s| s.projectile.is_some()).collect();
        assert!(!bounces.is_empty());
        assert!(bounces.iter().all(|s| GRENADE_BOUNCES.contains(&s.name) && s.channel == CHAN_PROJECTILE && s.projectile == Some(a.projectiles[0].id)), "{bounces:?}");
        run_with(&mut a, 0.2, false, false, &mut ammo, aim_x(), &floor, &[]);
        let impacts = a.take_impacts();
        assert_eq!(impacts.len(), 1);
        // At rest, the blast faces up.
        assert_eq!(impacts[0].backoff, Vec3::Z);
    }

    #[test]
    fn a_bouncing_grenade_explodes_on_a_player_and_is_set_off_by_explosions() {
        let target = body(Target::Figure(0), Vec3::new(300.0, 0.0, 24.0));
        let mut a = Arsenal::new("grenadelauncher", &Params::default());
        let mut ammo = grenades(8.0);
        let hits = run_with(&mut a, 0.5, false, true, &mut ammo, aim_x(), &open, &[target]);
        assert!(hits.iter().any(|h| h.target == Target::Figure(0) && (h.damage - 70.0).abs() < 1e-3), "{hits:?}");
        // Two resting grenades side by side: one explodes, the other
        // takes the blast (10 health) and follows at the next step.
        let mut a = Arsenal::new("grenadelauncher", &Params::default());
        run_with(&mut a, 0.008, false, true, &mut ammo, aim_x(), &floor, &[]);
        a.projectiles[0].origin = Vec3::ZERO;
        a.projectiles.push(a.projectiles[0].clone());
        // A little above the blast: pushed straight sideways, a resting
        // grenade would stop at once against the floor, as in the engine.
        a.projectiles[1].origin = Vec3::new(60.0, 0.0, 10.0);
        for g in &mut a.projectiles {
            g.velocity = Vec3::ZERO;
            g.on_ground = true;
        }
        a.projectiles[0].die_at = 0.0;
        let step = |a: &mut Arsenal, ammo: &mut [f32; 5]| run_with(a, 0.008, false, false, ammo, aim_x(), &floor, &[]);
        step(&mut a, &mut ammo);
        assert_eq!(a.take_impacts().len(), 1);
        // Pushed off the ground, away from the blast.
        let pushed = a.projectiles().next().unwrap();
        assert!(pushed.velocity.x > 0.0 && pushed.velocity.z > 0.0, "{pushed:?}");
        step(&mut a, &mut ammo);
        assert_eq!(a.take_impacts().len(), 1);
        assert_eq!(a.projectiles().count(), 0);
    }

    #[test]
    #[ignore = "needs the Rexuiz game data"]
    fn grenades_explode_on_a_real_map_and_their_explosion_shows() {
        use rexuiz_assets::bsp::CONTENTS_SOLID;
        use rexuiz_assets::{Map, ShaderLibrary, Vfs};
        let mut vfs = Vfs::new();
        for dir in rexuiz_assets::default_game_dirs() {
            vfs.mount_game_dir(&dir).unwrap();
        }
        // `accident` by default. `GRENADE_MAP=revdm1` tries another map,
        // also from the download cache: revdm1's floors are curved
        // surfaces, which a point trace once went through.
        let map_name = std::env::var("GRENADE_MAP").unwrap_or_else(|_| "accident".into());
        if vfs.read(&format!("maps/{map_name}.bsp")).is_none() {
            vfs.mount_cached_map(&rexuiz_assets::default_game_dirs(), &map_name);
        }
        let map = Map::load(&vfs, &ShaderLibrary::load(&vfs), &map_name).unwrap();
        // The viewer's trace: brushes, curved surfaces and movers.
        let movers = crate::movers::Movers::new(&map);
        let world = |s: Vec3, e: Vec3| {
            let t = movers.trace_mask(&map.collision, s, e, Vec3::ZERO, Vec3::ZERO, CONTENTS_SOLID);
            (t.fraction, Vec3::from(t.end), Vec3::from(t.normal))
        };
        let ptrace = |s: Vec3, e: Vec3| {
            let t = movers.trace_mask(&map.collision, s, e, Vec3::ZERO, Vec3::ZERO, CONTENTS_SOLID);
            (t.fraction, Vec3::from(t.end), Vec3::from(t.normal), t.start_solid)
        };
        let params = Params { grenade_shot_tag: crate::shot_tag(&vfs, "grenadelauncher"), ..Params::default() };
        let text = String::from_utf8_lossy(&vfs.read(crate::particles::EFFECT_INFO).unwrap()).into_owned();
        let effects = crate::particles::EffectInfo::parse(&text);
        let spawns: Vec<Vec3> = map
            .entities
            .iter()
            .filter(|e| e.classname().starts_with("info_player_"))
            .filter_map(|e| e.vec3("origin"))
            .map(Vec3::from)
            .collect();
        assert!(!spawns.is_empty());
        for spawn in spawns {
            // A spawn stands on a floor: shots and particles are points,
            // and stop on it too.
            let down = world(spawn, spawn - Vec3::Z * 4096.0);
            assert!(down.0 < 1.0 && spawn.z - down.1.z < 512.0, "{map_name}: under {spawn}, {down:?}");
            let eye = spawn + Vec3::Z * 35.0;
            // Thrown from the gun in 8 directions, level and 30° down.
            for (primary, pitch) in [(true, -30f32), (true, 0.0), (false, -30.0), (false, 0.0)] {
                for yaw in (0..360).step_by(45) {
                    let (yaw, pitch) = ((yaw as f32).to_radians(), pitch.to_radians());
                    let forward = Vec3::new(yaw.cos() * pitch.cos(), yaw.sin() * pitch.cos(), pitch.sin());
                    let aim = Aim { eye, forward, velocity: Vec3::ZERO, crouching: false, crouch_key: false };
                    let mut a = Arsenal::new("grenadelauncher", &params);
                    let mut ammo = grenades(100.0);
                    let mut hits = Vec::new();
                    for i in 0..400 {
                        // One click, then 3.2 s.
                        hits.extend(a.think(0.008, primary && i == 0, !primary && i == 0, Some(aim), &mut ammo, &params, 800.0, &world, &[], &|_| false, &|_, _| false));
                    }
                    // Within 3.2 s, the left click explodes on the first
                    // wall or floor and the right click after 2.5 s.
                    let impacts = a.take_impacts();
                    let at = format!("{map_name} from {spawn} primary {primary} yaw {:.0} pitch {:.0}", yaw.to_degrees(), pitch.to_degrees());
                    assert_eq!(impacts.len(), 1, "{at}");
                    assert!(hits.is_empty(), "{at}");
                    // Inside the map, not under its floor.
                    let bounds = &map.bsp.models[0];
                    assert!((0..3).all(|i| impacts[0].at[i] > bounds.mins[i] && impacts[0].at[i] < bounds.maxs[i]), "{at}: {:?}", impacts[0].at);
                    // The explosion's particles survive their first step.
                    let mut particles = crate::particles::Particles::new(effects.clone(), crate::particles::font_tiles(None));
                    let surface = |s: Vec3, e: Vec3| {
                        let (f, end, n, _) = ptrace(s, e);
                        (f, end, n)
                    };
                    let backoff = crate::decals::backoff(impacts[0].at, impacts[0].backoff, &surface);
                    particles.effect("grenade_explode", impacts[0].at + backoff * 12.0, Vec3::ZERO, false);
                    let spawned = particles.len();
                    particles.update(0.008, &ptrace, &|_| false);
                    assert!(spawned > 50 && particles.len() > spawned / 2, "{at}: {spawned} -> {}", particles.len());
                }
            }
        }
    }

    #[test]
    fn steering_turns_by_at_most_the_given_angle() {
        let d = steer_to(Vec3::X, Vec3::Y, 30.0);
        assert!((d.angle_between(Vec3::X).to_degrees() - 30.0).abs() < 1e-3);
        let d = steer_to(Vec3::X, -Vec3::X + Vec3::Y * 0.01, 100.0);
        // In 45° steps the game's formula lands near, not exactly on, 100°.
        assert!((d.angle_between(Vec3::X).to_degrees() - 100.0).abs() < 1.0, "{d:?}");
        assert_eq!(steer_to(Vec3::X, Vec3::X, 10.0), Vec3::X);
    }

    #[test]
    fn the_shotgun_fires_six_pellets_every_half_second() {
        let target = body(Target::Figure(0), Vec3::new(500.0, 0.0, 24.0));
        let mut a = Arsenal::new("shotgun", &Params::default());
        let mut shells = 40.0;
        let hits = run(&mut a, 1.0, true, false, &mut shells, &[target]);
        // Shots at 0, 0.5 (and not yet 1.0): 2 shells, up to 12 pellets.
        assert_eq!(shells, 38.0);
        assert!(hits.len() >= 10 && hits.len() <= 12, "{}", hits.len());
        assert!(hits.iter().all(|h| (h.damage - 10.0).abs() < 0.1 && h.force.x > 59.0));
    }

    #[test]
    fn the_secondary_burst_fires_three_shots() {
        let mut a = Arsenal::new("shotgun", &Params::default());
        let mut shells = 40.0;
        run(&mut a, 1.0, false, true, &mut shells, &[]);
        assert_eq!(shells, 37.0);
        // Refire 1.35 s: nothing more before then.
        run(&mut a, 0.3, false, true, &mut shells, &[]);
        assert_eq!(shells, 37.0);
        run(&mut a, 0.1, false, true, &mut shells, &[]);
        assert_eq!(shells, 36.0);
    }

    fn nails(n: f32) -> [f32; 5] {
        let mut ammo = [0.0; 5];
        ammo[NAILS] = n;
        ammo
    }

    #[test]
    fn a_held_uzi_fires_a_first_bullet_then_sustained_ones_every_tenth_of_a_second() {
        // Close enough that even the sustained spread hits.
        let target = body(Target::Figure(0), Vec3::new(100.0, 0.0, 0.0));
        let mut a = Arsenal::new("uzi", &Params::default());
        let mut ammo = nails(100.0);
        let hits = run_with(&mut a, 1.0, true, false, &mut ammo, aim_x(), &open, &[target]);
        // Shots at 0, 0.1, …, 0.9: one nail each.
        assert_eq!(ammo[NAILS], 90.0);
        assert_eq!(hits.len(), 10);
        assert!((hits[0].damage - 35.0).abs() < 0.1 && (hits[0].force.x - 50.0).abs() < 0.1, "{:?}", hits[0]);
        assert!(hits[1..].iter().all(|h| (h.damage - 20.0).abs() < 0.1 && (h.force.length() - 27.0).abs() < 0.1), "{hits:?}");
        // The bullets also hit walls: one impact each.
        let mut a = Arsenal::new("uzi", &Params::default());
        run_with(&mut a, 1.0, true, false, &mut nails(100.0), aim_x(), &wall_at(500.0), &[]);
        let impacts = a.take_impacts();
        assert_eq!(impacts.len(), 10);
        assert!(impacts.iter().all(|i| i.kind == ImpactKind::Bullet && (i.at.x - 500.0).abs() < 0.1));
    }

    #[test]
    fn the_uzi_waits_a_fifth_of_a_second_after_a_shot_and_its_secondary_fires_first_bullets() {
        let p = Params::default();
        let mut a = Arsenal::new("uzi", &p);
        let mut ammo = nails(100.0);
        // A tap, released before the stream's next step.
        run_with(&mut a, 0.008, true, false, &mut ammo, aim_x(), &open, &[]);
        run_with(&mut a, 0.144, false, false, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(ammo[NAILS], 99.0);
        // Pressed again 0.15 s after the shot: held back until 0.2 s.
        run_with(&mut a, 0.040, true, false, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(ammo[NAILS], 99.0);
        run_with(&mut a, 0.016, true, false, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(ammo[NAILS], 98.0);

        // The secondary: one first bullet every 0.2 s.
        let target = body(Target::Figure(0), Vec3::new(100.0, 0.0, 0.0));
        let mut a = Arsenal::new("uzi", &p);
        let mut ammo = nails(100.0);
        let hits = run_with(&mut a, 1.0, false, true, &mut ammo, aim_x(), &open, &[target]);
        assert_eq!(ammo[NAILS], 95.0);
        assert_eq!(hits.len(), 5);
        assert!(hits.iter().all(|h| (h.damage - 35.0).abs() < 0.1), "{hits:?}");
    }

    #[test]
    fn an_uzi_running_dry_switches_to_the_laser() {
        let mut a = Arsenal::new("uzi", &Params::default());
        let mut ammo = nails(3.0);
        run_with(&mut a, 1.0, true, false, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(ammo[NAILS], 0.0);
        assert_eq!(a.current, "laser");
    }

    fn cells(n: f32) -> [f32; 5] {
        let mut ammo = [0.0; 5];
        ammo[CELLS] = n;
        ammo
    }

    /// The floor at z = 0 and a wall at x = 120.
    fn floor_and_wall(s: Vec3, e: Vec3) -> (f32, Vec3, Vec3) {
        let a = floor(s, e);
        let b = wall_at(120.0)(s, e);
        if b.0 < a.0 { b } else { a }
    }

    #[test]
    fn the_electro_beam_flies_straight_and_explodes_on_the_wall() {
        let mut a = Arsenal::new("electro", &Params::default());
        let mut ammo = cells(100.0);
        run_with(&mut a, 1.0, true, false, &mut ammo, aim_x(), &wall_at(500.0), &[]);
        // Shots at 0 and 0.6 s, 3 cells each, both on the wall by 1 s.
        assert_eq!(ammo[CELLS], 94.0);
        let impacts = a.take_impacts();
        assert_eq!(impacts.len(), 2);
        assert!(impacts.iter().all(|i| i.kind == ImpactKind::Plasma && (i.at.x - 500.0).abs() < 0.1 && (i.at.z - 35.0).abs() < 0.1), "{impacts:?}");
        // A beam on a player: 65 damage.
        let target = body(Target::Figure(0), Vec3::new(300.0, 0.0, 24.0));
        let mut a = Arsenal::new("electro", &Params::default());
        let hits = run_with(&mut a, 0.2, true, false, &mut cells(100.0), aim_x(), &open, &[target]);
        assert!(hits.iter().any(|h| h.target == Target::Figure(0) && (h.damage - 65.0).abs() < 1e-3), "{hits:?}");
    }

    #[test]
    fn an_electro_ball_bounces_explodes_after_five_seconds_or_on_a_player() {
        let p = Params::default();
        let mut a = Arsenal::new("electro", &p);
        let mut ammo = cells(100.0);
        run_with(&mut a, 0.008, false, true, &mut ammo, aim_x(), &floor, &[]);
        assert_eq!(ammo[CELLS], 98.0);
        run_with(&mut a, 4.9, false, false, &mut ammo, aim_x(), &floor, &[]);
        // Still there, resting on the floor, and not spinning.
        let ball = a.projectiles().next().unwrap();
        assert_eq!(ball.kind, ImpactKind::PlasmaBall);
        assert!(ball.origin.z.abs() < 0.1 && ball.spin == 0.0, "{ball:?}");
        run_with(&mut a, 0.2, false, false, &mut ammo, aim_x(), &floor, &[]);
        let impacts = a.take_impacts();
        assert_eq!(impacts.len(), 1);
        assert_eq!(impacts[0].kind, ImpactKind::PlasmaBall);
        // Thrown at a player: 50 damage.
        let target = body(Target::Figure(0), Vec3::new(150.0, 0.0, 24.0));
        let mut a = Arsenal::new("electro", &p);
        let hits = run_with(&mut a, 0.5, false, true, &mut cells(100.0), aim_x(), &open, &[target]);
        assert!(hits.iter().any(|h| h.target == Target::Figure(0) && (h.damage - 50.0).abs() < 1e-3), "{hits:?}");
    }

    /// An electro with resting balls at `places`, ready to fire.
    fn electro_with_balls(places: &[Vec3]) -> (Arsenal, [f32; 5]) {
        let mut a = Arsenal::new("electro", &Params::default());
        let mut ammo = cells(100.0);
        run_with(&mut a, 0.008, false, true, &mut ammo, aim_x(), &floor_and_wall, &[]);
        let ball = a.projectiles[0].clone();
        a.projectiles.clear();
        for &at in places {
            a.projectiles.push(Projectile { origin: at, velocity: Vec3::ZERO, on_ground: true, ..ball.clone() });
        }
        // Let the weapon get ready again.
        run_with(&mut a, 0.3, false, false, &mut ammo, aim_x(), &floor_and_wall, &[]);
        (a, ammo)
    }

    #[test]
    fn a_beam_sets_off_balls_as_combos_that_chain() {
        // The beam explodes on the wall at x = 120, 40 units from the first
        // ball; the second one is out of the beam's reach (150) but within
        // the combo's (250).
        let (mut a, mut ammo) = electro_with_balls(&[Vec3::new(100.0, 0.0, 0.0), Vec3::new(-100.0, 0.0, 0.0)]);
        let target = body(Target::Figure(0), Vec3::new(-100.0, 100.0, 24.0));
        let mut kinds = Vec::new();
        let mut hits = Vec::new();
        for i in 0..20 {
            hits.extend(run_with(&mut a, 0.008, i == 0, false, &mut ammo, aim_x(), &floor_and_wall, &[target]));
            kinds.extend(a.take_impacts().iter().map(|i| i.kind));
        }
        assert_eq!(kinds, [ImpactKind::Plasma, ImpactKind::PlasmaCombo, ImpactKind::PlasmaCombo]);
        assert_eq!(a.projectiles().count(), 0);
        // The second combo, 84 units from the player's box: about
        // 80 * (1 - 84 / 250), the ball having been pushed a little.
        assert!(hits.iter().any(|h| (h.damage - 53.0).abs() < 1.0), "{hits:?}");
    }

    #[test]
    fn a_ball_killed_by_another_ball_explodes_as_a_ball() {
        let (mut a, mut ammo) = electro_with_balls(&[Vec3::new(0.0, 0.0, 0.0), Vec3::new(60.0, 0.0, 0.0)]);
        a.projectiles[0].die_at = 0.0;
        let mut kinds = Vec::new();
        for _ in 0..3 {
            run_with(&mut a, 0.008, false, false, &mut ammo, aim_x(), &floor, &[]);
            kinds.extend(a.take_impacts().iter().map(|i| i.kind));
        }
        assert_eq!(kinds, [ImpactKind::PlasmaBall, ImpactKind::PlasmaBall]);
    }

    #[test]
    fn the_electro_needs_three_cells_for_a_beam_and_two_for_a_ball() {
        let mut a = Arsenal::new("electro", &Params::default());
        let mut ammo = cells(2.0);
        run_with(&mut a, 0.008, false, true, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(ammo[CELLS], 0.0);
        let mut a = Arsenal::new("electro", &Params::default());
        let mut ammo = cells(2.0);
        run_with(&mut a, 0.5, true, false, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(ammo[CELLS], 2.0);
        assert_eq!(a.current, "laser");
    }

    /// Walls at x = 500 and x = -500, facing each other.
    fn corridor(s: Vec3, e: Vec3) -> (f32, Vec3, Vec3) {
        for (x, normal) in [(500.0, Vec3::NEG_X), (-500.0, Vec3::X)] {
            if (e.x - x) * normal.x < 0.0 {
                let f = (x - s.x) / (e.x - s.x);
                return (f, s + (e - s) * f, normal);
            }
        }
        (1.0, e, Vec3::ZERO)
    }

    #[test]
    fn the_crylink_star_and_line_follow_their_formulas() {
        // The star: along the aim, then 315°, 45°, 135° and 225°.
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let expected = [(0.0, 0.0), (h, -h), (h, h), (-h, h), (-h, -h)];
        for (n, (x, y)) in expected.into_iter().enumerate() {
            let v = crylink_star(n as u32, 5);
            assert!((v.x - x).abs() < 1e-5 && (v.y - y).abs() < 1e-5, "{n}: {v}");
        }
        // The line: 7 evenly spaced from -6/7 to 6/7.
        for (n, x) in [(0, -6.0 / 7.0), (3, 0.0), (6, 6.0 / 7.0)] {
            assert!((crylink_line(n, 7).x - x).abs() < 1e-6, "{n}");
        }
    }

    #[test]
    fn the_crylink_primary_bounces_once_then_explodes_on_the_next_wall() {
        let mut a = Arsenal::new("crylink", &Params::default());
        let mut ammo = cells(100.0);
        let mut kinds = Vec::new();
        let mut impacts = Vec::new();
        for i in 0..40 {
            run_with(&mut a, 0.008, i == 0, false, &mut ammo, aim_x(), &corridor, &[]);
            for imp in a.take_impacts() {
                kinds.push(imp.kind);
                impacts.push(imp);
            }
        }
        assert_eq!(ammo[CELLS], 97.0);
        // 5 bounces on the far wall, then 5 explosions on the near one.
        assert_eq!(kinds, [ImpactKind::CrylinkBig; 10]);
        assert!(impacts[..5].iter().all(|i| (i.at.x - 500.0).abs() < 0.1), "{impacts:?}");
        assert!(impacts[5..].iter().all(|i| (i.at.x + 500.0).abs() < 0.1), "{impacts:?}");
        assert_eq!(a.projectiles().count(), 0);
    }

    #[test]
    fn a_bounced_crylink_can_hit_its_shooter_and_pulls() {
        // Back from the wall, the middle projectile hits the shooter.
        let me = body(Target::Player, Vec3::new(0.0, 0.0, 24.0));
        let mut a = Arsenal::new("crylink", &Params::default());
        let hits = run_with(&mut a, 0.3, true, false, &mut cells(100.0), aim_x(), &wall_at(500.0), &[me]);
        let direct: Vec<_> = hits.iter().filter(|h| h.target == Target::Player && (h.damage - 18.0).abs() < 1e-3).collect();
        assert!(!direct.is_empty(), "{hits:?}");
        // Force -55: towards where it came from, the wall.
        assert!(direct.iter().all(|h| h.force.x > 0.0), "{direct:?}");
        // Before bouncing, the shooter is never hit.
        let mut a = Arsenal::new("crylink", &Params::default());
        let hits = run_with(&mut a, 0.3, true, false, &mut cells(100.0), aim_x(), &open, &[me]);
        assert!(hits.is_empty(), "{hits:?}");
    }

    #[test]
    fn the_crylink_line_straightens_and_vanishes_without_exploding() {
        let p = Params::default();
        let mut a = Arsenal::new("crylink", &p);
        let mut ammo = cells(100.0);
        run_with(&mut a, 0.008, false, true, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(ammo[CELLS], 96.0);
        assert_eq!(a.projectiles().count(), 7);
        assert!(a.projectiles().any(|f| f.velocity.y.abs() > 100.0));
        // After 0.3 s, all parallel to the aim.
        run_with(&mut a, 0.3, false, false, &mut ammo, aim_x(), &open, &[]);
        assert!(a.projectiles().all(|f| f.velocity == Vec3::X * 7000.0));
        // The outer ones vanish at 2 s, the middle one at 5 s, silently.
        run_with(&mut a, 1.8, false, false, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(a.projectiles().count(), 1);
        run_with(&mut a, 3.0, false, false, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(a.projectiles().count(), 0);
        assert!(a.take_impacts().is_empty());
        // On a wall: 7 small explosions, no bounce.
        let mut a = Arsenal::new("crylink", &p);
        run_with(&mut a, 0.2, false, true, &mut cells(100.0), aim_x(), &wall_at(500.0), &[]);
        let impacts = a.take_impacts();
        assert_eq!(impacts.len(), 7);
        assert!(impacts.iter().all(|i| i.kind == ImpactKind::Crylink));
        // A player hit is pulled towards the shooter.
        let target = body(Target::Figure(0), Vec3::new(300.0, 0.0, 24.0));
        let mut a = Arsenal::new("crylink", &p);
        let hits = run_with(&mut a, 0.2, false, true, &mut cells(100.0), aim_x(), &open, &[target]);
        assert!(!hits.is_empty() && hits.iter().all(|h| (h.damage - 18.0).abs() < 1e-3 && h.force.x < 0.0), "{hits:?}");
    }

    #[test]
    fn the_nex_rail_goes_through_players_and_stops_at_the_wall() {
        let figures = [
            body(Target::Figure(0), Vec3::new(200.0, 0.0, 0.0)),
            body(Target::Figure(1), Vec3::new(400.0, 0.0, 0.0)),
            // Behind the wall.
            body(Target::Figure(2), Vec3::new(700.0, 0.0, 0.0)),
            // Off the line.
            body(Target::Figure(3), Vec3::new(300.0, 200.0, 0.0)),
        ];
        let me = body(Target::Player, Vec3::new(0.0, 0.0, 0.0));
        let mut all = figures.to_vec();
        all.push(me);
        let mut a = Arsenal::new("nex", &Params::default());
        let mut ammo = cells(100.0);
        let hits = run_with(&mut a, 2.0, true, false, &mut ammo, aim_x(), &wall_at(500.0), &all);
        // Shots at 0 and 1.5 s, 10 cells each.
        assert_eq!(ammo[CELLS], 80.0);
        let targets: Vec<_> = hits.iter().map(|h| h.target).collect();
        assert_eq!(targets, [Target::Figure(0), Target::Figure(1), Target::Figure(0), Target::Figure(1)]);
        assert!(hits.iter().all(|h| h.damage == 110.0 && h.force == Vec3::X * 600.0));
        // The wall: `nex_impact`, backed off along the rail.
        let impacts = a.take_impacts();
        assert_eq!(impacts.len(), 2);
        assert!(impacts.iter().all(|i| i.kind == ImpactKind::Nex && (i.at.x - 500.0).abs() < 0.1 && i.backoff == Vec3::NEG_X));
        assert!(!ImpactKind::Nex.uses_wall_normal() && ImpactKind::Laser.uses_wall_normal());
        // The beam, from the gun to the wall.
        let trails = a.take_trails();
        assert_eq!(trails.len(), 2);
        assert!(trails.iter().all(|t| t.effect == "nex_beam" && t.from.x < 20.0 && (t.to.x - 500.0).abs() < 0.1));
    }

    #[test]
    fn a_nex_rail_into_the_open_has_no_impact_and_needs_ten_cells() {
        let mut a = Arsenal::new("nex", &Params::default());
        run_with(&mut a, 0.008, true, false, &mut cells(10.0), aim_x(), &open, &[]);
        assert!(a.take_impacts().is_empty());
        let trails = a.take_trails();
        assert!(trails[0].to.x > MAX_SHOT_DISTANCE);
        // With 9 cells: no shot, the laser instead.
        let mut a = Arsenal::new("nex", &Params::default());
        let mut ammo = cells(9.0);
        run_with(&mut a, 0.5, true, false, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(ammo[CELLS], 9.0);
        assert_eq!(a.current, "laser");
    }

    #[test]
    fn hagar_missiles_fly_straight_every_eighth_of_a_second() {
        let target = body(Target::Figure(0), Vec3::new(300.0, 0.0, 35.0));
        let mut a = Arsenal::new("hagar", &Params::default());
        let mut ammo = rockets(10.0);
        // Shots at 0, 0.125, 0.25 and 0.375 s, the last arriving at 0.44.
        let hits = run_with(&mut a, 0.45, true, false, &mut ammo, aim_x(), &open, &[target]);
        assert_eq!(ammo[ROCKETS], 6.0);
        let direct: Vec<_> = hits.iter().filter(|h| (h.damage - 37.0).abs() < 1e-3).collect();
        assert_eq!(direct.len(), 4, "{hits:?}");
        let impacts = a.take_impacts();
        assert!(impacts.iter().all(|i| i.kind == ImpactKind::Hagar), "{impacts:?}");
        // Into the open: no gravity, still flying long after.
        let mut a = Arsenal::new("hagar", &Params::default());
        run_with(&mut a, 2.0, true, false, &mut rockets(1.0), aim_x(), &open, &[]);
        let missile = a.projectiles().next().unwrap();
        assert_eq!(missile.kind, ImpactKind::Hagar);
        assert!((missile.origin.z - 35.0).abs() < 1e-3 && missile.velocity == Vec3::X * 4500.0, "{missile:?}");
    }

    #[test]
    fn a_hagar_burst_throws_three_mines_that_explode_in_the_air() {
        let mut a = Arsenal::new("hagar", &Params::default());
        let mut ammo = rockets(10.0);
        let mut exploded = Vec::new();
        for step in 0..125 {
            run_with(&mut a, 0.008, false, step == 0, &mut ammo, aim_x(), &open, &[]);
            if !a.take_impacts().is_empty() {
                exploded.push(a.time);
            }
        }
        assert_eq!(ammo[ROCKETS], 4.0);
        // Shot at the first step and 0.2 s apart, each exploding 0.5 s
        // later (to a step).
        assert_eq!(exploded.len(), 3, "{exploded:?}");
        for (t, expected) in exploded.iter().zip([0.508, 0.708, 0.908]) {
            assert!((t - expected).abs() <= 0.0161, "{exploded:?}");
        }
        // Held, the next burst waits for the 1.2 s booked by the first.
        let mut a = Arsenal::new("hagar", &Params::default());
        let mut ammo = rockets(100.0);
        run_with(&mut a, 1.19, false, true, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(ammo[ROCKETS], 94.0);
        run_with(&mut a, 0.02, false, true, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(ammo[ROCKETS], 92.0);
        // With 3 rockets, the burst stops after one mine.
        let mut a = Arsenal::new("hagar", &Params::default());
        let mut ammo = rockets(3.0);
        run_with(&mut a, 0.5, false, true, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(ammo[ROCKETS], 1.0);
    }

    #[test]
    fn hagar_mines_stick_to_walls_and_explode_a_second_later() {
        let mut a = Arsenal::new("hagar", &Params::default());
        let mut ammo = rockets(10.0);
        run_with(&mut a, 0.6, false, true, &mut ammo, aim_x(), &wall_at(100.0), &[]);
        // Past their 0.5 s of flight, held on the wall.
        let mines: Vec<_> = a.projectiles().collect();
        assert_eq!(mines.len(), 3);
        assert!(mines.iter().all(|m| m.kind == ImpactKind::HagarMine && (m.origin.x - 100.0).abs() < 0.1 && m.velocity == Vec3::ZERO), "{mines:?}");
        assert!(a.take_impacts().is_empty());
        // Stuck at about 0.04, 0.24 and 0.44 s: gone 1 s after each.
        run_with(&mut a, 0.4, false, false, &mut ammo, aim_x(), &wall_at(100.0), &[]);
        assert_eq!(a.projectiles().count(), 3);
        run_with(&mut a, 0.1, false, false, &mut ammo, aim_x(), &wall_at(100.0), &[]);
        assert_eq!(a.projectiles().count(), 2);
        run_with(&mut a, 0.4, false, false, &mut ammo, aim_x(), &wall_at(100.0), &[]);
        assert_eq!(a.projectiles().count(), 0);
        assert!(a.take_impacts().iter().all(|i| i.kind == ImpactKind::HagarMine));
    }

    #[test]
    fn a_stuck_hagar_mine_goes_off_when_someone_comes_near() {
        let p = Params::default();
        let stuck_with = |bodies: &[Body]| {
            let mut a = Arsenal::new("hagar", &p);
            let mut ammo = rockets(2.0);
            let hits = run_with(&mut a, 0.1, false, true, &mut ammo, aim_x(), &wall_at(100.0), bodies);
            (a.projectiles().count(), hits)
        };
        // 34 units from a box: off at once, damaging it.
        let near = body(Target::Figure(0), Vec3::new(150.0, 0.0, 35.0));
        let (left, hits) = stuck_with(&[near]);
        assert_eq!(left, 0);
        assert!(hits.iter().any(|h| h.target == Target::Figure(0) && h.damage > 37.0), "{hits:?}");
        // 84 units: it waits.
        assert_eq!(stuck_with(&[body(Target::Figure(0), Vec3::new(200.0, 0.0, 35.0))]).0, 1);
        // A corpse does not set it off.
        assert_eq!(stuck_with(&[Body { corpse: true, ..near }]).0, 1);
        // Its shooter does, 44 units away.
        let me = body(Target::Player, Vec3::new(0.0, 0.0, 35.0));
        let mut a = Arsenal::new("hagar", &p);
        let hits = run_with(&mut a, 0.1, false, true, &mut rockets(2.0), aim_x(), &wall_at(60.0), &[me]);
        assert_eq!(a.projectiles().count(), 0);
        assert!(hits.iter().any(|h| h.target == Target::Player), "{hits:?}");
    }

    #[test]
    fn the_hlac_spread_grows_along_a_stream_and_shrinks_crouched() {
        let p = Params::default();
        let h = &p.hlac_primary;
        assert_eq!(hlac_spread(h, 0, false), 0.01);
        assert!((hlac_spread(h, 10, false) - 0.055).abs() < 1e-6);
        assert_eq!(hlac_spread(h, 1000, false), 0.25);
        assert!((hlac_spread(h, 1000, true) - 0.0625).abs() < 1e-6);
        let s = &p.hlac_secondary;
        assert_eq!(hlac_spread(s, 0, false), 0.07);
        assert!((hlac_spread(s, 0, true) - 0.0525).abs() < 1e-6);
    }

    #[test]
    fn the_hlac_primary_streams_while_held() {
        let p = Params::default();
        let mut a = Arsenal::new("hlac", &p);
        let mut ammo = cells(100.0);
        // Shots at the first step, then every 0.1 s.
        run_with(&mut a, 0.35, true, false, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(ammo[CELLS], 96.0);
        assert_eq!(a.hlac_stream.map(|(_, counter)| counter), Some(3));
        assert!(a.projectiles().all(|f| f.kind == ImpactKind::Hlac && (f.velocity.length() - 9000.0).abs() <= 9000.0 * 0.0191));
        // Released: no secondary before 0.4 s after the next scheduled
        // shot (0.408 s + 0.4).
        run_with(&mut a, 0.4, false, true, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(ammo[CELLS], 96.0);
        run_with(&mut a, 0.1, false, true, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(ammo[CELLS], 90.0);
        // Bolts that hit nothing vanish after 5 s, silently.
        run_with(&mut a, 6.0, false, false, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(a.projectiles().count(), 0);
        assert!(a.take_impacts().is_empty());
        // Out of cells mid-stream: the laser.
        let mut a = Arsenal::new("hlac", &p);
        let mut ammo = cells(2.0);
        run_with(&mut a, 0.5, true, false, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(ammo[CELLS], 0.0);
        assert!(a.current == "laser" || a.switching.as_ref().is_some_and(|(n, _)| n == "laser"));
    }

    #[test]
    fn the_hlac_secondary_fires_six_bolts_that_explode_on_walls() {
        let target = body(Target::Figure(0), Vec3::new(1000.0, 0.0, 35.0));
        let mut a = Arsenal::new("hlac", &Params::default());
        let mut ammo = cells(100.0);
        let hits = run_with(&mut a, 0.3, false, true, &mut ammo, aim_x(), &wall_at(2000.0), &[target]);
        assert_eq!(ammo[CELLS], 94.0);
        let impacts = a.take_impacts();
        assert_eq!(impacts.len(), 6, "{impacts:?}");
        assert!(impacts.iter().all(|i| i.kind == ImpactKind::Hlac));
        // At 1000 units a spread of 0.07 can miss the box: some hit it.
        assert!(hits.iter().any(|h| h.target == Target::Figure(0)), "{hits:?}");
        assert!(hits.iter().all(|h| h.damage <= 23.0 + 1e-3));
        // Every 0.8 s.
        let mut a = Arsenal::new("hlac", &Params::default());
        let mut ammo = cells(100.0);
        run_with(&mut a, 0.79, false, true, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(ammo[CELLS], 94.0);
        run_with(&mut a, 0.02, false, true, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(ammo[CELLS], 88.0);
    }

    /// A wall filling `x0 < x < x1`, traced as DarkPlaces does: a trace
    /// starting inside it and leaving it does not hit it, one staying
    /// inside stops at once.
    fn slab(x0: f32, x1: f32) -> impl Fn(Vec3, Vec3) -> (f32, Vec3, Vec3) {
        move |s: Vec3, e: Vec3| {
            let inside = |p: Vec3| p.x > x0 && p.x < x1;
            if inside(s) {
                return if inside(e) { (0.0, s, Vec3::ZERO) } else { (1.0, e, Vec3::ZERO) };
            }
            let face = if s.x <= x0 && e.x > x0 {
                Some((x0, Vec3::NEG_X))
            } else if s.x >= x1 && e.x < x1 {
                Some((x1, Vec3::X))
            } else {
                None
            };
            match face {
                Some((x, normal)) => {
                    let f = (x - s.x) / (e.x - s.x);
                    // Stopped a little before the face, as traces are.
                    let at = s + (e - s) * f + normal * 0.03125;
                    (f, at, normal)
                }
                None => (1.0, e, Vec3::ZERO),
            }
        }
    }

    #[test]
    fn bullets_go_as_far_into_walls_as_their_constant_allows() {
        let p = Params::default();
        let reach = |s: &Pellets| 0.5 * s.speed * s.speed * s.bullet_constant / p.material_constant;
        assert!((reach(&p.rifle_primary) - 56.3).abs() < 0.1);
        assert!((reach(&p.rifle_secondary) - 18.4).abs() < 0.1);
        assert!((reach(&p.uzi_first) - 13.1).abs() < 0.1);
        assert!((reach(&p.shotgun_primary) - 3.8).abs() < 0.1);
        let target = body(Target::Figure(0), Vec3::new(300.0, 0.0, 20.0));
        let fire = |weapon: &str, primary: bool, wall: &dyn Fn(Vec3, Vec3) -> (f32, Vec3, Vec3)| {
            let mut a = Arsenal::new(weapon, &p);
            let mut ammo = [0.0; 5];
            ammo[NAILS] = 100.0;
            let hits = run_with(&mut a, 0.05, primary, !primary, &mut ammo, aim_x(), wall, &[target]);
            (hits, a.take_impacts())
        };
        // The primary through 40 units: an impact either side, and the
        // energy left, 1 - 40 / 56.3, scales the damage.
        let (hits, impacts) = fire("campingrifle", true, &slab(100.0, 140.0));
        assert_eq!(impacts.len(), 2, "{impacts:?}");
        assert!((impacts[0].at.x - 100.0).abs() < 0.1 && impacts[0].backoff.x < 0.0);
        assert!((impacts[1].at.x - 140.0).abs() < 0.1 && impacts[1].backoff.x > 0.0);
        assert_eq!(hits.len(), 1);
        let left = 1.0 - 40.0 / reach(&p.rifle_primary);
        assert!((hits[0].damage - 60.0 * left).abs() < 0.5, "{hits:?}");
        // The secondary stops in 40 units, not in 10.
        assert!(fire("campingrifle", false, &slab(100.0, 140.0)).0.is_empty());
        let (hits, _) = fire("campingrifle", false, &slab(100.0, 110.0));
        let left = 1.0 - 10.0 / reach(&p.rifle_secondary);
        assert!(hits.len() == 1 && (hits[0].damage - 35.0 * left).abs() < 0.5, "{hits:?}");
        // The uzi never goes through.
        let (hits, impacts) = fire("uzi", true, &slab(100.0, 101.0));
        assert!(hits.is_empty() && impacts.len() == 1);
    }

    #[test]
    fn rifle_bullets_go_through_players_without_armour_and_reward_head_shots() {
        let p = Params::default();
        let shoot = |bodies: &[Body]| {
            let mut a = Arsenal::new("campingrifle", &p);
            run_with(&mut a, 0.05, true, false, &mut nails(100.0), aim_x(), &open, bodies)
        };
        let first = body(Target::Figure(0), Vec3::new(200.0, 0.0, 20.0));
        let second = body(Target::Figure(1), Vec3::new(300.0, 0.0, 20.0));
        let hits = shoot(&[first, second]);
        assert_eq!(hits.len(), 2, "{hits:?}");
        assert!((hits[0].damage - 60.0).abs() < 0.1);
        // 32 units through the first.
        let left = 1.0 - 32.0 / 56.3;
        assert!(hits[1].target == Target::Figure(1) && (hits[1].damage - 60.0 * left).abs() < 0.5, "{hits:?}");
        // Armour stops it.
        let hits = shoot(&[Body { armored: true, ..first }, second]);
        assert_eq!(hits.len(), 1);
        // The eyes' line at 35 crosses the head of a player standing at 0
        // (above 32): 60 + 100.
        let hits = shoot(&[body(Target::Figure(0), Vec3::ZERO.with_x(200.0))]);
        assert!((hits[0].damage - 160.0).abs() < 0.1, "{hits:?}");
        // Praised: a head shot, and `awesome` if the player flies.
        let mut a = Arsenal::new("campingrifle", &p);
        run_with(&mut a, 0.05, true, false, &mut nails(100.0), aim_x(), &open, &[body(Target::Figure(0), Vec3::ZERO.with_x(200.0))]);
        let said: Vec<(&str, bool)> = a.take_praises().iter().map(|r| (r.sound, r.needs_flying)).collect();
        assert_eq!(said, [("announcer/male/headshot.wav", false), ("announcer/male/awesome.wav", true)]);
        // Not on a corpse.
        let hits = shoot(&[Body { corpse: true, ..body(Target::Figure(0), Vec3::ZERO.with_x(200.0)) }]);
        assert!((hits[0].damage - 60.0).abs() < 0.1, "{hits:?}");
    }

    #[test]
    fn the_rifle_reloads_its_magazine_of_eight() {
        let p = Params::default();
        let mut a = Arsenal::new("campingrifle", &p);
        let mut ammo = nails(100.0);
        // The secondary, every 0.12 s: 8 shots by 0.85 s, then the reload
        // from the end of the last one's animation (0.95 s) to 2.95 s.
        run_with(&mut a, 1.0, false, true, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(ammo[NAILS], 60.0);
        assert_eq!(a.rifle_magazine(), (-1.0, true));
        run_with(&mut a, 1.9, false, true, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(ammo[NAILS], 60.0);
        run_with(&mut a, 0.2, false, true, &mut ammo, aim_x(), &open, &[]);
        assert!(ammo[NAILS] < 60.0);
        // Its bullets leave a `tr_rifle` trail, drawn so far only.
        let trails = a.take_trails();
        assert!(trails.iter().all(|t| t.effect == "tr_rifle"));
        assert!(trails.iter().map(|t| (t.to - t.from).length()).sum::<f32>() <= BULLET_TRAIL_REACH * 11.0 + 1.0);
        // The R key reloads a magazine that is not full.
        let mut a = Arsenal::new("campingrifle", &p);
        let mut ammo = nails(100.0);
        run_with(&mut a, 0.3, false, true, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(a.rifle_magazine(), (5.0, false));
        a.take_sounds();
        a.request_reload();
        run_with(&mut a, 0.1, false, false, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(a.rifle_magazine(), (-1.0, true));
        let sounds: Vec<(&str, i32)> = a.take_sounds().iter().map(|s| (s.name, s.channel)).collect();
        assert_eq!(sounds, [("weapons/campingrifle_reload.wav", CHAN_WEAPON2)]);
        run_with(&mut a, 2.0, false, false, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(a.rifle_magazine(), (8.0, false));
        // With 12 nails: two shots, then the laser.
        let mut a = Arsenal::new("campingrifle", &p);
        let mut ammo = nails(12.0);
        run_with(&mut a, 1.0, false, true, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(ammo[NAILS], 2.0);
        assert!(a.current == "laser" || a.switching.as_ref().is_some_and(|(n, _)| n == "laser"));
    }

    #[test]
    fn fire_mines_bounce_from_four_points_and_vanish_after_seven_seconds() {
        let p = Params::default();
        let mut a = Arsenal::new("fireball", &p);
        let mut ammo = rockets(100.0);
        // Every 0.5 s, 8 rockets each.
        run_with(&mut a, 1.9, true, false, &mut ammo, aim_x(), &floor, &[]);
        assert_eq!(ammo[ROCKETS], 68.0);
        let starts: Vec<Vec3> = a.projectiles().map(|f| f.start).collect();
        assert_eq!(starts.len(), 4);
        // Below and left, above and left, below and right, above and
        // right of the shot origin (the view's right is -Y).
        let shot = Vec3::new(p.shoot_forward, 0.0, 35.0);
        let offsets: Vec<(f32, f32)> = starts.iter().map(|s| ((s.z - shot.z), -(s.y - shot.y))).collect();
        assert_eq!(offsets, FIRE_MINE_OFFSETS.to_vec(), "{starts:?}");
        // On the floor, they rest and keep their trail going.
        let trails = a.take_trails();
        assert!(trails.iter().all(|t| t.effect == "firemine"));
        run_with(&mut a, 2.0, false, false, &mut ammo, aim_x(), &floor, &[]);
        assert!(a.projectiles().all(|f| f.origin.z >= 0.0 && f.origin.z < 1.0), "{:?}", a.projectiles().collect::<Vec<_>>());
        assert!(!a.take_trails().is_empty());
        // Gone after 7 s, without exploding.
        run_with(&mut a, 5.2, false, false, &mut ammo, aim_x(), &floor, &[]);
        assert_eq!(a.projectiles().count(), 0);
        assert!(a.take_impacts().is_empty());
        // And at once in a liquid.
        let mut a = Arsenal::new("fireball", &p);
        let mut ammo = rockets(8.0);
        a.think(0.008, true, false, Some(aim_x()), &mut ammo, &p, 800.0, &floor, &[], &|_| false, &|_, _| false);
        assert_eq!(a.projectiles().count(), 1);
        a.think(0.1, false, false, Some(aim_x()), &mut ammo, &p, 800.0, &floor, &[], &|at: Vec3| at.z < 100.0, &|_, _| false);
        assert_eq!(a.projectiles().count(), 0);
    }

    #[test]
    fn a_fire_mine_sets_fire_to_the_living_player_it_touches() {
        let p = Params::default();
        let target = body(Target::Figure(0), Vec3::new(120.0, 0.0, 20.0));
        let mut a = Arsenal::new("fireball", &p);
        run_with(&mut a, 0.3, true, false, &mut rockets(8.0), aim_x(), &open, &[target]);
        assert_eq!(a.projectiles().count(), 0);
        let burns = a.take_burns();
        let touch = Burn { target: Target::Figure(0), damage: 100.0, seconds: 5.0 };
        assert!(burns.contains(&touch), "{burns:?}");
        // A corpse lets it through.
        let mut a = Arsenal::new("fireball", &p);
        run_with(&mut a, 0.3, true, false, &mut rockets(8.0), aim_x(), &open, &[Body { corpse: true, ..target }]);
        assert_eq!(a.projectiles().count(), 1);
        assert!(!a.take_burns().contains(&touch));
    }

    #[test]
    fn fire_lasers_burn_one_player_in_sight_preferring_those_not_burning() {
        let p = Params::default();
        let laser = p.fire_mines.laser;
        let o = Vec3::new(0.0, 0.0, 30.0);
        let near = body(Target::Figure(0), Vec3::new(60.0, 0.0, 20.0));
        let other = body(Target::Figure(1), Vec3::new(-60.0, 0.0, 20.0));
        let mut a = Arsenal::new("fireball", &p);
        for _ in 0..50 {
            a.fire_laser(o, &laser, true, &open, &[Body { burning: true, ..near }, other]);
        }
        let burns = a.take_burns();
        assert_eq!(burns.len(), 50);
        assert!(burns.iter().all(|b| b.target == Target::Figure(1) && b.seconds == 0.5));
        // 80 damage per second at the centre to 20 at the edge, for 0.5 s.
        assert!(burns.iter().all(|b| b.damage > 10.0 && b.damage < 40.0), "{burns:?}");
        let effects = a.take_effects();
        assert!(effects.iter().all(|e| e.name == "fireball_laser" && e.at == o && e.velocity.x < 0.0));
        // Both burning or both not: either may be chosen.
        for _ in 0..200 {
            a.fire_laser(o, &laser, true, &open, &[near, other]);
        }
        let chosen = a.take_burns();
        assert!(chosen.iter().any(|b| b.target == Target::Figure(0)) && chosen.iter().any(|b| b.target == Target::Figure(1)));
        // Not through a wall, and the shooter is spared while it owns it.
        a.fire_laser(o, &laser, true, &wall_at(30.0), &[near]);
        let me = body(Target::Player, Vec3::new(0.0, 0.0, 20.0));
        a.fire_laser(o, &laser, true, &open, &[me]);
        assert!(a.take_burns().is_empty());
        a.fire_laser(o, &laser, false, &open, &[me]);
        assert_eq!(a.take_burns()[0].target, Target::Player);
    }

    #[test]
    fn a_fire_mine_turns_on_its_shooter_once_far_away() {
        let p = Params::default();
        let me = body(Target::Player, Vec3::new(0.0, 0.0, 11.0));
        let mut a = Arsenal::new("fireball", &p);
        // Thrown ahead onto the floor, about 350 units away.
        run_with(&mut a, 1.0, true, false, &mut rockets(8.0), aim_x(), &floor, &[me]);
        assert!(a.take_burns().is_empty());
        let mine = a.projectiles().next().unwrap().origin;
        assert!(mine.x > 128.0, "{mine}");
        // Walking to it: now it burns you.
        let close = body(Target::Player, Vec3::new(mine.x - 40.0, 0.0, 24.0));
        run_with(&mut a, 0.3, false, false, &mut rockets(0.0), aim_x(), &floor, &[close]);
        assert!(a.take_burns().iter().any(|b| b.target == Target::Player));
    }

    #[test]
    fn the_fireball_charges_then_hits_everyone_in_sight() {
        let p = Params::default();
        let f = &p.fireball;
        let mut a = Arsenal::new("fireball", &p);
        let mut ammo = rockets(100.0);
        run_with(&mut a, 0.59, false, true, &mut ammo, aim_x(), &wall_at(400.0), &[]);
        assert_eq!(ammo[ROCKETS], 75.0);
        assert_eq!(a.projectiles().count(), 0);
        // Fired at 0.608 s, 0.6 s after the press.
        run_with(&mut a, 0.03, false, false, &mut ammo, aim_x(), &wall_at(400.0), &[]);
        let ball = a.projectiles().next().unwrap();
        assert_eq!(ball.kind, ImpactKind::Fireball);
        assert!((ball.velocity.length() - 650.0).abs() < 1.0);
        // It explodes on the wall at x = 400. A player 600 units behind
        // the shooter is in sight; one behind the wall, beyond the 200
        // units of the explosion's splash, is not.
        let seen = body(Target::Figure(0), Vec3::new(-200.0, 0.0, 11.0));
        let hidden = body(Target::Figure(1), Vec3::new(700.0, 0.0, 11.0));
        let hits = run_with(&mut a, 1.0, false, false, &mut ammo, aim_x(), &wall_at(400.0), &[seen, hidden]);
        assert!(a.take_impacts().iter().any(|i| i.kind == ImpactKind::Fireball));
        let center = (seen.mins + seen.maxs) * 0.5;
        let d = (center - Vec3::new(400.0, 0.0, 35.0)).length();
        let bfg = f.bfg_damage * (1.0 - (d / f.bfg_radius).sqrt());
        assert!(hits.iter().any(|h| h.target == Target::Figure(0) && (h.damage - bfg).abs() < 2.0), "{bfg} {hits:?}");
        assert!(hits.iter().all(|h| h.target != Target::Figure(1)), "{hits:?}");
        assert!(a.take_effects().iter().any(|e| e.name == "fireball_bfgdamage"));
        // After 15 s in the open, it explodes without hitting the others.
        let mut a = Arsenal::new("fireball", &p);
        let hits = run_with(&mut a, 16.0, false, true, &mut rockets(25.0), aim_x(), &open, &[body(Target::Figure(0), Vec3::new(0.0, 500.0, 11.0))]);
        assert!(a.take_impacts().iter().any(|i| i.kind == ImpactKind::Fireball));
        assert!(hits.is_empty(), "{hits:?}");
    }

    fn shells(n: f32) -> [f32; 5] {
        let mut ammo = [0.0; 5];
        ammo[SHELLS] = n;
        ammo
    }

    #[test]
    fn the_flak_fires_on_release_and_its_charge_narrows_then_widens_the_spread() {
        let p = Params::default();
        let f = &p.flak;
        // Held, it charges without firing.
        let mut a = Arsenal::new("flak", &p);
        let mut ammo = shells(20.0);
        run_with(&mut a, 0.496, true, false, &mut ammo, aim_x(), &corridor, &[]);
        assert_eq!((ammo[SHELLS], a.projectiles().count()), (20.0, 0));
        assert!((a.flak_charge() - 0.496).abs() < 1e-3);
        // Released: 12 pellets at 4000 units/s plus 140 up. At half a
        // charge, `1 - 2c` leaves almost no spread across.
        run_with(&mut a, 0.008, false, false, &mut ammo, aim_x(), &corridor, &[]);
        assert_eq!((ammo[SHELLS], a.flak_magazine()), (17.0, (5.0, false)));
        assert_eq!(a.flak_charge(), 0.0);
        let pellets: Vec<Flying> = a.projectiles().collect();
        assert_eq!(pellets.len(), 12);
        for v in pellets.iter().map(|f| f.velocity) {
            assert!(v.y.abs() < 0.34 * 0.008 * 4000.0 + 1.0, "{v}");
            assert!((v.truncate().length() - f.primary.speed).abs() < 10.0 && (v.z - 140.0).abs() < 4000.0 * 0.035 + 10.0, "{v}");
        }
        // Each shows an impact on the far wall, bounces once (back at half
        // its speed, `MOVETYPE_BOUNCE`'s `bouncefactor` 0.5), and is gone
        // at the near one with another.
        run_with(&mut a, 0.7, false, false, &mut ammo, aim_x(), &corridor, &[]);
        let impacts = a.take_impacts();
        assert_eq!(impacts.len(), 24, "{impacts:?}");
        assert_eq!(impacts.iter().filter(|i| i.at.x > 0.0).count(), 12);
        assert_eq!(a.projectiles().count(), 0);
        // A tap (one step of charge) spreads them across.
        let mut a = Arsenal::new("flak", &p);
        run_with(&mut a, 0.008, true, false, &mut ammo, aim_x(), &open, &[]);
        run_with(&mut a, 0.008, false, false, &mut ammo, aim_x(), &open, &[]);
        assert!(a.projectiles().map(|f| f.velocity.y.abs()).fold(0.0, f32::max) > 300.0);
        // The next shot waits for the 0.8 s refire, charging meanwhile.
        run_with(&mut a, 0.3, true, false, &mut ammo, aim_x(), &open, &[]);
        run_with(&mut a, 0.2, false, false, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(ammo[SHELLS], 14.0);
        run_with(&mut a, 0.32, false, false, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(ammo[SHELLS], 11.0);
    }

    #[test]
    fn the_flak_reloads_after_six_shots() {
        let p = Params::default();
        let mut a = Arsenal::new("flak", &p);
        let mut ammo = shells(40.0);
        // Bombs every 0.6 s, 4 shells each: 6 by 3.2 s.
        run_with(&mut a, 3.2, false, true, &mut ammo, aim_x(), &open, &[]);
        assert_eq!((ammo[SHELLS], a.flak_magazine()), (16.0, (0.0, false)));
        // Held on an empty magazine: the reload, once the last shot's
        // animation is over, for 2 s.
        run_with(&mut a, 0.2, false, true, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(a.flak_magazine(), (-1.0, true));
        run_with(&mut a, 1.85, false, true, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(ammo[SHELLS], 16.0);
        // The 16 shells left fill only `floor(16 / 3)` = 5 shots.
        run_with(&mut a, 0.15, false, true, &mut ammo, aim_x(), &open, &[]);
        assert_eq!((ammo[SHELLS], a.flak_magazine()), (12.0, (4.0, false)));
        // With 7 shells, the reload fills 2 shots (`floor(7 / 3)`); one
        // bomb leaves 3 shells, too few for another, and the laser comes
        // out.
        let mut a = Arsenal::new("flak", &p);
        let mut ammo = shells(7.0);
        a.request_reload();
        run_with(&mut a, 0.1, false, false, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(a.flak_magazine(), (-1.0, true));
        run_with(&mut a, 2.0, false, false, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(a.flak_magazine(), (2.0, false));
        run_with(&mut a, 3.0, false, true, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(ammo[SHELLS], 3.0);
        assert!(a.current == "laser" || a.switching.as_ref().is_some_and(|(n, _)| n == "laser"));
    }

    #[test]
    fn the_flak_bomb_bursts_into_pellets_off_what_it_touches() {
        let p = Params::default();
        let mut a = Arsenal::new("flak", &p);
        let mut ammo = shells(4.0);
        run_with(&mut a, 0.008, false, true, &mut ammo, aim_x(), &floor, &[]);
        let bomb: Vec<Flying> = a.projectiles().collect();
        assert_eq!(bomb.len(), 1);
        assert!(bomb[0].kind == ImpactKind::FlakBomb && bomb[0].velocity.x > 1100.0 && bomb[0].velocity.z > 150.0);
        // On the floor: a `hagar_explode` and 18 pellets, mirrored up and
        // on, at least at 500 units/s.
        while a.projectiles().any(|f| f.kind == ImpactKind::FlakBomb) {
            run_with(&mut a, 0.008, false, false, &mut ammo, aim_x(), &floor, &[]);
        }
        assert!(a.take_effects().iter().any(|e| e.name == "hagar_explode"));
        let pellets: Vec<Flying> = a.projectiles().collect();
        assert_eq!(pellets.len(), 18);
        assert!(pellets.iter().all(|f| f.kind == ImpactKind::BigPellet && f.velocity.x > 0.0 && f.velocity.z > 0.0 && f.velocity.length() > 499.0));
        // Untouched for 10 s, it bursts every way, without the effect.
        let mut a = Arsenal::new("flak", &p);
        run_with(&mut a, 0.008, false, true, &mut shells(4.0), aim_x(), &open, &[]);
        run_with(&mut a, 9.98, false, false, &mut shells(0.0), aim_x(), &open, &[]);
        assert_eq!(a.projectiles().count(), 1);
        a.take_effects();
        run_with(&mut a, 0.03, false, false, &mut shells(0.0), aim_x(), &open, &[]);
        assert_eq!(a.projectiles().count(), 18);
        assert!(a.take_effects().iter().all(|e| e.name != "hagar_explode"));
        // Off a wall ahead, its pellets can hit their own shooter.
        let me = body(Target::Player, Vec3::new(0.0, 0.0, 11.0));
        let mut a = Arsenal::new("flak", &p);
        let hits = run_with(&mut a, 0.6, false, true, &mut shells(4.0), aim_x(), &wall_at(100.0), &[me]);
        assert!(hits.iter().any(|h| h.target == Target::Player && h.damage == 18.0 && h.force.x < 0.0), "{hits:?}");
    }

    #[test]
    fn the_pry_axe_strikes_three_tenths_of_a_second_after_the_press() {
        let p = Params::default();
        let target = body(Target::Figure(0), Vec3::new(60.0, 0.0, 11.0));
        let mut a = Arsenal::new("pryaxe", &p);
        let mut ammo = [0.0; 5];
        assert!(run_with(&mut a, 0.29, true, false, &mut ammo, aim_x(), &open, &[target]).is_empty());
        let hits = run_with(&mut a, 0.032, true, false, &mut ammo, aim_x(), &open, &[target]);
        assert_eq!(hits.len(), 1);
        assert!(hits[0].target == Target::Figure(0) && hits[0].damage == 120.0 && (hits[0].force - Vec3::X * 400.0).length() < 1e-3);
        // Once a second.
        assert!(run_with(&mut a, 0.68, true, false, &mut ammo, aim_x(), &open, &[target]).is_empty());
        assert_eq!(run_with(&mut a, 0.336, true, false, &mut ammo, aim_x(), &open, &[target]).len(), 1);
        // Out of reach (60 units past the shot origin), nothing; a wall
        // there shows the axe's impact.
        let far = body(Target::Figure(0), Vec3::new(120.0, 0.0, 11.0));
        let mut a = Arsenal::new("pryaxe", &p);
        assert!(run_with(&mut a, 0.4, true, false, &mut ammo, aim_x(), &open, &[far]).is_empty());
        assert!(a.take_impacts().is_empty());
        let mut a = Arsenal::new("pryaxe", &p);
        run_with(&mut a, 0.4, true, false, &mut ammo, aim_x(), &wall_at(50.0), &[]);
        let impacts = a.take_impacts();
        assert!(impacts.len() == 1 && impacts[0].kind == ImpactKind::PryAxe && (impacts[0].at.x - 50.0).abs() < 1e-3);
        assert_eq!(ImpactKind::PryAxe.count(), 5.0);
    }

    #[test]
    fn the_pry_axe_secondary_strikes_on_a_tap_and_throws_when_held() {
        let p = Params::default();
        let me = body(Target::Player, Vec3::new(0.0, 0.0, 11.0));
        let near = body(Target::Figure(0), Vec3::new(60.0, 0.0, 11.0));
        // Released before the strike: a strike.
        let mut a = Arsenal::new("pryaxe", &p);
        let mut ammo = [0.0; 5];
        run_with(&mut a, 0.008, false, true, &mut ammo, aim_x(), &open, &[me, near]);
        let hits = run_with(&mut a, 0.4, false, false, &mut ammo, aim_x(), &open, &[me, near]);
        assert!(hits.len() == 1 && hits[0].target == Target::Figure(0));
        assert_eq!(a.projectiles().count(), 0);
        // Held: thrown at 2000 units/s, spinning; it hits someone 500
        // units away and comes back.
        let far = body(Target::Figure(1), Vec3::new(500.0, 0.0, 11.0));
        let mut a = Arsenal::new("pryaxe", &p);
        run_with(&mut a, 0.32, false, true, &mut ammo, aim_x(), &open, &[me, far]);
        let axe: Vec<Flying> = a.projectiles().collect();
        assert!(axe.len() == 1 && axe[0].kind == ImpactKind::PryAxe && (axe[0].velocity.length() - 2000.0).abs() < 1.0);
        let hits = run_with(&mut a, 0.3, false, false, &mut ammo, aim_x(), &open, &[me, far]);
        assert_eq!(hits.len(), 1);
        assert!(hits[0].target == Target::Figure(1) && hits[0].damage == 120.0 && hits[0].force.x > 399.0);
        assert!(a.projectiles().next().is_some_and(|f| f.velocity.x < 0.0));
        // Away, the hands are empty: no strike.
        assert!(run_with(&mut a, 0.1, true, false, &mut ammo, aim_x(), &open, &[me, near]).is_empty());
        run_with(&mut a, 0.2, false, false, &mut ammo, aim_x(), &open, &[me]);
        assert_eq!(a.projectiles().count(), 0);
        // Caught, then raised: striking again after the refire.
        let hits = run_with(&mut a, 0.8, true, false, &mut ammo, aim_x(), &open, &[me, near]);
        assert_eq!(hits.len(), 1);
        // Thrown at a wall, it shows its impact; at the sky, none.
        for (sky, impacts) in [(false, 1), (true, 0)] {
            let mut a = Arsenal::new("pryaxe", &p);
            let world = wall_at(300.0);
            for _ in 0..60 {
                a.think(0.008, false, true, Some(aim_x()), &mut ammo, &p, 800.0, &world, &[me], &|_| false, &|_, _| sky);
            }
            assert_eq!(a.take_impacts().len(), impacts);
            assert!(a.projectiles().next().is_some_and(|f| f.velocity.x < 0.0));
        }
    }

    #[test]
    fn the_super_shotgun_primary_fires_twelve_pellets_that_bounce_once() {
        let p = Params::default();
        let s = &p.supershotgun_primary;
        let mut a = Arsenal::new("supershotgun", &p);
        let mut ammo = shells(10.0);
        run_with(&mut a, 0.008, true, false, &mut ammo, aim_x(), &corridor, &[]);
        assert_eq!(ammo[SHELLS], 8.0);
        let pellets: Vec<Flying> = a.projectiles().collect();
        assert_eq!(pellets.len(), 12);
        for f in &pellets {
            let speed = f.velocity.length();
            assert!(f.kind == ImpactKind::BigPellet && speed >= s.speed && speed <= s.speed * (1.0 + s.spread * 5.0), "{speed}");
            assert!(f.velocity.x > 0.0);
        }
        // Each shows an impact on the far wall, bounces, and stops on the
        // near one with another.
        run_with(&mut a, 1.5, false, false, &mut ammo, aim_x(), &corridor, &[]);
        let impacts = a.take_impacts();
        assert_eq!(impacts.len(), 24, "{impacts:?}");
        assert!(impacts.iter().all(|i| i.kind == ImpactKind::BigPellet && (i.at.x.abs() - 500.0).abs() < 0.1));
        assert_eq!(impacts.iter().filter(|i| i.at.x > 0.0).count(), 12);
        assert_eq!(a.projectiles().count(), 0);
        // Every 0.8 s.
        let mut a = Arsenal::new("supershotgun", &p);
        let mut ammo = shells(10.0);
        run_with(&mut a, 0.79, true, false, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(ammo[SHELLS], 8.0);
        run_with(&mut a, 0.02, true, false, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(ammo[SHELLS], 6.0);
    }

    #[test]
    fn super_shotgun_pellets_hit_once_and_can_come_back_at_their_shooter() {
        let p = Params::default();
        let target = body(Target::Figure(0), Vec3::new(200.0, 0.0, 35.0));
        let mut a = Arsenal::new("supershotgun", &p);
        let hits = run_with(&mut a, 0.3, true, false, &mut shells(2.0), aim_x(), &open, &[target]);
        assert!(!hits.is_empty() && hits.len() <= 12);
        assert!(hits.iter().all(|h| h.target == Target::Figure(0) && h.damage == 18.0 && (h.force.length() - 60.0).abs() < 1e-3 && h.force.x > 0.0));
        // Off a wall 100 units ahead, back into the shooter.
        let me = body(Target::Player, Vec3::new(0.0, 0.0, 11.0));
        let mut a = Arsenal::new("supershotgun", &p);
        let hits = run_with(&mut a, 0.3, true, false, &mut shells(2.0), aim_x(), &wall_at(100.0), &[me]);
        assert!(hits.iter().any(|h| h.target == Target::Player && h.force.x < 0.0), "{hits:?}");
    }

    #[test]
    fn the_super_shotgun_secondary_fires_its_barrels_a_fifth_of_a_second_apart() {
        let p = Params::default();
        let mut a = Arsenal::new("supershotgun", &p);
        let mut ammo = shells(10.0);
        run_with(&mut a, 0.1, false, true, &mut ammo, aim_x(), &open, &[]);
        assert_eq!((ammo[SHELLS], a.projectiles().count()), (9.0, 6));
        // Left of the aim, then right.
        assert!(a.projectiles().map(|f| f.velocity.y).sum::<f32>() > 0.0);
        run_with(&mut a, 0.12, false, false, &mut ammo, aim_x(), &open, &[]);
        assert_eq!((ammo[SHELLS], a.projectiles().count()), (8.0, 12));
        // Slower, bouncing twice.
        assert!(a.projectiles().all(|f| f.velocity.length() < 1500.0 * 1.76));
        // Ready again 0.6 s after the press.
        run_with(&mut a, 0.36, false, true, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(ammo[SHELLS], 8.0);
        run_with(&mut a, 0.04, false, true, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(ammo[SHELLS], 7.0);
        // With one shell, one barrel.
        let mut a = Arsenal::new("supershotgun", &p);
        let mut ammo = shells(1.0);
        run_with(&mut a, 0.5, false, true, &mut ammo, aim_x(), &open, &[]);
        assert_eq!((ammo[SHELLS], a.projectiles().count()), (0.0, 6));
    }

    #[test]
    fn a_held_chainsaw_saws_whoever_is_close_every_half_second() {
        let p = Params::default();
        let near = body(Target::Figure(0), Vec3::new(100.0, 0.0, 11.0));
        let mut a = Arsenal::new("chainsaw", &p);
        let mut ammo = [0.0; 5];
        let hits = run_with(&mut a, 1.2, true, false, &mut ammo, aim_x(), &open, &[near]);
        // At 0, 0.5 and 1 s, along the aim.
        assert_eq!(hits.len(), 3, "{hits:?}");
        assert!(hits.iter().all(|h| h.target == Target::Figure(0) && h.damage == 100.0 && h.force == Vec3::new(100.0, 0.0, 0.0)));
        // Out of reach, behind a wall, or yourself: nothing.
        let far = body(Target::Figure(0), Vec3::new(200.0, 0.0, 11.0));
        let me = body(Target::Player, Vec3::new(0.0, 0.0, 11.0));
        let mut a = Arsenal::new("chainsaw", &p);
        assert!(run_with(&mut a, 1.0, true, false, &mut ammo, aim_x(), &open, &[far, me]).is_empty());
        let mut a = Arsenal::new("chainsaw", &p);
        assert!(run_with(&mut a, 1.0, true, false, &mut ammo, aim_x(), &wall_at(50.0), &[near]).is_empty());
        // A corpse is sawn too.
        let mut a = Arsenal::new("chainsaw", &p);
        assert_eq!(run_with(&mut a, 0.1, true, false, &mut ammo, aim_x(), &open, &[Body { corpse: true, ..near }]).len(), 1);
    }

    #[test]
    fn the_chainsaw_secondary_hits_six_times_a_fifth_of_its_damage() {
        let p = Params::default();
        let near = body(Target::Figure(0), Vec3::new(100.0, 0.0, 11.0));
        let mut a = Arsenal::new("chainsaw", &p);
        let mut ammo = [0.0; 5];
        // Nothing before 0.2 s.
        assert!(run_with(&mut a, 0.19, false, true, &mut ammo, aim_x(), &open, &[near]).is_empty());
        let hits = run_with(&mut a, 0.6, false, false, &mut ammo, aim_x(), &open, &[near]);
        assert_eq!(hits.len(), 6, "{hits:?}");
        assert!(hits.iter().all(|h| h.damage == 60.0 && (h.force - Vec3::new(24.0, 0.0, 0.0)).length() < 1e-4));
        // Ready again 1.2 s after the swing; the reload key swings too.
        let mut a = Arsenal::new("chainsaw", &p);
        let hits = run_with(&mut a, 1.19, false, true, &mut ammo, aim_x(), &open, &[near]);
        assert_eq!(hits.len(), 6);
        let hits = run_with(&mut a, 0.3, false, true, &mut ammo, aim_x(), &open, &[near]);
        assert_eq!(hits.len(), 1);
        let mut a = Arsenal::new("chainsaw", &p);
        a.request_reload();
        assert_eq!(run_with(&mut a, 1.0, false, false, &mut ammo, aim_x(), &open, &[near]).len(), 6);
    }

    #[test]
    fn each_tuba_note_hurts_those_around_but_not_the_player() {
        let p = Params::default();
        let me = body(Target::Player, Vec3::new(0.0, 0.0, 24.0));
        let close = body(Target::Figure(0), Vec3::new(50.0, 0.0, 24.0));
        let behind = body(Target::Figure(1), Vec3::new(-100.0, 0.0, 24.0));
        let far = body(Target::Figure(2), Vec3::new(300.0, 0.0, 24.0));
        let mut a = Arsenal::new("tuba", &p);
        let mut ammo = [0.0; 5];
        // Every 0.25 s, with either button, through walls.
        let hits = run_with(&mut a, 0.6, true, true, &mut ammo, aim_x(), &wall_at(20.0), &[me, close, behind, far]);
        assert_eq!(hits.iter().filter(|h| h.target == Target::Figure(0)).count(), 3, "{hits:?}");
        assert!(hits.iter().all(|h| h.target != Target::Player && h.target != Target::Figure(2)));
        // 25 damage less 1/200 a unit from the box's nearest point (34
        // units away for the one in front, 2 rounded off).
        let front = hits.iter().find(|h| h.target == Target::Figure(0)).unwrap();
        assert!((front.damage - 25.0 * (1.0 - 32.0 / 200.0)).abs() < 1e-3, "{front:?}");
        assert!(front.force.x > 0.0);
        let back = hits.iter().find(|h| h.target == Target::Figure(1)).unwrap();
        assert!(back.force.x < 0.0);
        let effects = a.take_effects();
        assert_eq!(effects.len(), 3);
        assert!(effects.iter().all(|e| e.name == "smoke_ring" && e.at == Vec3::new(8.0, 6.0, 69.0) && e.velocity == Vec3::new(0.0, 0.0, 100.0)));
    }

    #[test]
    fn the_zappers_beam_hurts_sixteen_times_a_second_while_held() {
        let p = Params::default();
        let target = body(Target::Figure(0), Vec3::new(300.0, 0.0, 24.0));
        // Beyond its 900 units.
        let far = body(Target::Figure(1), Vec3::new(1000.0, 0.0, 24.0));
        let mut a = Arsenal::new("zapper", &p);
        let mut ammo = cells(100.0);
        // The first tick at once, then every 1/16 s.
        let hits = run_with(&mut a, 1.0, true, false, &mut ammo, aim_x(), &open, &[target, far]);
        assert_eq!(hits.len(), 16, "{hits:?}");
        let expected = Hit { target: Target::Figure(0), damage: 13.0, force: Vec3::new(65.0, 0.0, 0.0), at: Vec3::ZERO, weapon: Some("zapper") };
        assert!(hits.iter().all(|h| Hit { at: Vec3::ZERO, ..*h } == expected));
        // Where the beam enters the box's front, 16 units before it.
        assert!((hits[0].at.x - 284.0).abs() < 1e-3, "{:?}", hits[0].at);
        assert_eq!(ammo[CELLS], 84.0);
        let end = a.zapper_end().unwrap();
        assert!((end.x - 284.0).abs() < 1e-3, "{end}");
        // `zapper_fly.wav` loops from the beam's end while on.
        let beam: Vec<SoundEvent> = a.take_sounds().into_iter().filter(|s| s.projectile.is_some()).collect();
        assert_eq!(beam.len(), 1);
        assert_eq!((beam[0].name, beam[0].channel), ("weapons/zapper_fly.wav", CHAN_PROJECTILE));
        assert_eq!(a.projectile_origins().collect::<Vec<_>>(), [(beam[0].projectile.unwrap(), end)]);
        // Released: off, and silenced; pressed again, back on 0.3 s after
        // it was last held.
        run_with(&mut a, 0.1, false, false, &mut ammo, aim_x(), &open, &[target]);
        assert!(a.zapper_end().is_none());
        let off: Vec<SoundEvent> = a.take_sounds().into_iter().filter(|s| s.projectile.is_some()).collect();
        assert_eq!(off.iter().map(|s| (s.name, s.projectile)).collect::<Vec<_>>(), [(NULL_SOUND, beam[0].projectile)]);
        assert_eq!(a.projectile_origins().count(), 0);
        assert!(run_with(&mut a, 0.15, true, false, &mut ammo, aim_x(), &open, &[target]).is_empty());
        assert!(!run_with(&mut a, 0.2, true, false, &mut ammo, aim_x(), &open, &[target]).is_empty());
        // Out of cells: off, and the laser comes out.
        let mut ammo = cells(1.0);
        let mut a = Arsenal::new("zapper", &p);
        assert_eq!(run_with(&mut a, 0.5, true, false, &mut ammo, aim_x(), &open, &[target]).len(), 1);
        assert!(a.zapper_end().is_none());
        assert_eq!(a.wanted(), "laser");
    }

    #[test]
    fn the_zappers_lightning_sounds_an_arc() {
        let mut a = Arsenal::new("zapper", &Params::default());
        let mut ammo = cells(100.0);
        run_with(&mut a, 0.008, false, true, &mut ammo, aim_x(), &open, &[]);
        let names: Vec<&str> = a.take_sounds().iter().map(|s| s.name).collect();
        assert!(names == ["misc/arc1.wav"] || names == ["misc/arc2.wav"], "{names:?}");
    }

    #[test]
    fn the_zappers_lightning_bounces_off_walls_and_can_come_back_at_you() {
        let p = Params::default();
        let me = body(Target::Player, Vec3::new(0.0, 0.0, 24.0));
        let mut a = Arsenal::new("zapper", &p);
        let mut ammo = cells(100.0);
        // Off the wall 100 units ahead and back into you: only its first
        // segment spares you.
        let hits = run_with(&mut a, 0.5, false, true, &mut ammo, aim_x(), &wall_at(100.0), &[me]);
        assert_eq!(hits.len(), 1);
        assert_eq!(Hit { at: Vec3::ZERO, ..hits[0] }, Hit { target: Target::Player, damage: 80.0, force: Vec3::new(-200.0, 0.0, 0.0), at: Vec3::ZERO, weapon: Some("zapper") });
        assert_eq!(ammo[CELLS], 93.0);
        let segments = a.take_lightning();
        assert_eq!(segments.len(), 2, "{segments:?}");
        assert!((segments[0].1.x - 100.0).abs() < 1e-3 && (segments[1].1.x - 16.0).abs() < 1e-3, "{segments:?}");
        let effects = a.take_effects();
        assert_eq!(effects.iter().filter(|e| e.name == "RM_HG_PLASMA_SHARD_EXPLODE_TEAM2").count(), 2);
        // Once a second.
        assert!(run_with(&mut a, 0.4, false, true, &mut ammo, aim_x(), &wall_at(100.0), &[me]).is_empty());
        assert_eq!(run_with(&mut a, 0.2, false, true, &mut ammo, aim_x(), &wall_at(100.0), &[me]).len(), 1);
        // Someone before the wall takes it all: no bounce.
        let front = body(Target::Figure(0), Vec3::new(60.0, 0.0, 24.0));
        let mut a = Arsenal::new("zapper", &p);
        let hits = run_with(&mut a, 0.1, false, true, &mut ammo, aim_x(), &wall_at(100.0), &[me, front]);
        assert_eq!(hits.len(), 1);
        assert_eq!(Hit { at: Vec3::ZERO, ..hits[0] }, Hit { target: Target::Figure(0), damage: 80.0, force: Vec3::new(200.0, 0.0, 0.0), at: Vec3::ZERO, weapon: Some("zapper") });
        assert_eq!(a.take_lightning().len(), 1);
    }

    #[test]
    fn the_zappers_lightning_bounces_five_times_but_not_off_the_sky() {
        let p = Params::default();
        // Walls at x = 100 and x = -100.
        let corridor = |s: Vec3, e: Vec3| {
            for (x, n) in [(100.0, Vec3::NEG_X), (-100.0, Vec3::X)] {
                let f = (x - s.x) / (e.x - s.x);
                if e.x != s.x && f > 1e-4 && f <= 1.0 {
                    return (f, s + (e - s) * f, n);
                }
            }
            (1.0, e, Vec3::ZERO)
        };
        for (sky, segments) in [(false, 6), (true, 1)] {
            let mut a = Arsenal::new("zapper", &p);
            let mut ammo = cells(100.0);
            a.think(0.008, false, true, Some(aim_x()), &mut ammo, &p, 800.0, &corridor, &[], &|_| false, &|_, _| sky);
            assert_eq!(a.take_lightning().len(), segments, "sky {sky}");
        }
    }

    #[test]
    fn every_weapon_fires_with_its_sound_and_all_sounds_are_precached() {
        let p = Params::default();
        let mut ammo = [500.0; 5];
        let me = body(Target::Player, Vec3::new(0.0, 0.0, 11.0));
        let expected = [
            ("laser", true, "weapons/lasergun_fire.wav"),
            ("shotgun", true, "weapons/shotgun_fire.wav"),
            ("uzi", true, "weapons/uzi_fire.wav"),
            ("campingrifle", true, "weapons/campingrifle_fire.wav"),
            ("campingrifle", false, "weapons/campingrifle_fire2.wav"),
            ("grenadelauncher", true, "weapons/grenade_fire.wav"),
            ("electro", false, "weapons/electro_fire2.wav"),
            ("crylink", true, "weapons/crylink_fire.wav"),
            ("nex", true, "weapons/nexfire.wav"),
            ("hagar", false, "weapons/hagar_fire.wav"),
            ("rocketlauncher", true, "weapons/rocket_fire.wav"),
            ("fireball", false, "weapons/fireball_prefire2.wav"),
            ("hlac", true, "weapons/lasergun_fire.wav"),
            ("supershotgun", true, "weapons/shotgun_fire.wav"),
            ("hook", true, "weapons/hook_fire.wav"),
            ("hook", false, "weapons/hookbomb_fire.wav"),
            ("zapper", true, "weapons/zapper_fire.wav"),
            ("porto", true, "porto/fire.wav"),
            ("pryaxe", true, "weapons/swing.wav"),
            ("flak", false, "weapons/grenade_fire.wav"),
        ];
        for (weapon, primary, sound) in expected {
            let mut a = Arsenal::new(weapon, &p);
            run_with(&mut a, 1.5, primary, !primary, &mut ammo, aim_x(), &floor, &[me]);
            // Released, for the fireball's launch and the flak's charge.
            run_with(&mut a, 1.0, false, false, &mut ammo, aim_x(), &floor, &[me]);
            let sounds = a.take_sounds();
            assert!(sounds.iter().any(|s| s.name == sound), "{weapon}: {sounds:?}");
            for s in sounds {
                assert!(SOUNDS.contains(&s.name) || DLC_SOUNDS.contains(&s.name), "{weapon}: {} is not precached", s.name);
                // From the shooter, or from a projectile where it is.
                assert_eq!((s.at.is_some(), s.volume, s.attenuation), (s.projectile.is_some(), VOL_BASE, ATTN_NORM));
            }
        }
        for kind in [
            ImpactKind::Laser,
            ImpactKind::Pellet,
            ImpactKind::Bullet,
            ImpactKind::Grenade,
            ImpactKind::Plasma,
            ImpactKind::PlasmaBall,
            ImpactKind::PlasmaCombo,
            ImpactKind::Crylink,
            ImpactKind::CrylinkBig,
            ImpactKind::Nex,
            ImpactKind::Hagar,
            ImpactKind::Hlac,
            ImpactKind::Fireball,
            ImpactKind::BigPellet,
            ImpactKind::Hook,
            ImpactKind::HookBomb,
            ImpactKind::PryAxe,
            ImpactKind::Rocket,
        ] {
            for r in [0.0, 0.07, 0.15, 0.5, 0.99] {
                if let Some((name, _)) = kind.sound(r) {
                    assert!(SOUNDS.contains(&name) || DLC_SOUNDS.contains(&name), "{kind:?}: {name}");
                }
            }
        }
        // Ricochets one time in five; the fireball's boom carries far.
        assert_eq!(ImpactKind::Bullet.sound(0.5), None);
        assert_eq!(ImpactKind::Fireball.sound(0.5), Some(("weapons/fireball_impact2.wav", ATTN_NORM * 0.25)));
    }

    #[test]
    fn the_porto_throws_one_ball_of_each_colour_at_a_time() {
        let p = Params::default();
        let mut a = Arsenal::new("porto", &p);
        // No ammunition needed: a red ball from the eyes, along the view.
        let mut ammo = [0.0; 5];
        run_with(&mut a, 0.1, true, false, &mut ammo, aim_x(), &open, &[]);
        let shots = a.take_porto_shots();
        assert_eq!(shots, [PortoShot { origin: Vec3::new(p.shoot_forward, 0.0, 35.0), velocity: Vec3::new(2000.0, 0.0, 0.0), out: false }]);
        // While it flies, no other red one; the blue one waits 1.5 s.
        run_with(&mut a, 1.3, true, true, &mut ammo, aim_x(), &open, &[]);
        assert!(a.take_porto_shots().is_empty());
        run_with(&mut a, 0.2, true, true, &mut ammo, aim_x(), &open, &[]);
        let shots = a.take_porto_shots();
        assert_eq!(shots.len(), 1);
        assert!(shots[0].out);
        // Both landed: the primary goes first at the next refire.
        a.porto_flying = (false, false);
        run_with(&mut a, 1.6, true, true, &mut ammo, aim_x(), &open, &[]);
        let shots = a.take_porto_shots();
        assert_eq!(shots.len(), 1);
        assert!(!shots[0].out);
    }

    fn cells_and(n: f32) -> [f32; 5] {
        let mut ammo = [0.0; 5];
        ammo[CELLS] = n;
        ammo
    }

    #[test]
    fn the_grapple_latches_onto_the_first_wall_and_lets_go_on_release() {
        let p = Params::default();
        let mut a = Arsenal::new("hook", &p);
        let mut ammo = cells_and(20.0);
        run_with(&mut a, 0.1, true, false, &mut ammo, aim_x(), &wall_at(500.0), &[]);
        assert_eq!(ammo[CELLS], 15.0);
        // 1800 units/s: still flying after 0.1 s, latched by 0.3 s.
        assert!(a.hook_anchor().is_none());
        let flying = a.projectiles().find(|f| f.kind == ImpactKind::Hook).unwrap();
        assert!((flying.velocity.length() - 1800.0).abs() < 1.0);
        run_with(&mut a, 0.2, true, false, &mut ammo, aim_x(), &wall_at(500.0), &[]);
        let anchor = a.hook_anchor().unwrap();
        assert!((anchor.x - 500.0).abs() < 0.1, "{anchor}");
        assert!(a.take_impacts().iter().any(|i| i.kind == ImpactKind::Hook));
        let (hand, end) = a.rope(aim_x()).unwrap();
        assert_eq!(hand, Vec3::new(26.0, -9.0, 19.0));
        assert!((end.x - 491.0).abs() < 0.1, "{end}");
        // Held: free for 2 s from the latch (about 0.28 s), then 5 cells
        // a second.
        run_with(&mut a, 1.9, true, false, &mut ammo, aim_x(), &wall_at(500.0), &[]);
        assert_eq!(ammo[CELLS], 15.0);
        run_with(&mut a, 1.0, true, false, &mut ammo, aim_x(), &wall_at(500.0), &[]);
        assert!(ammo[CELLS] > 10.0 && ammo[CELLS] < 11.0, "{}", ammo[CELLS]);
        // Crouching keeps it without the button; releasing lets go.
        let crouch = Aim { crouch_key: true, ..aim_x() };
        run_with(&mut a, 0.1, false, false, &mut ammo, crouch, &wall_at(500.0), &[]);
        assert!(a.hook_anchor().is_some());
        run_with(&mut a, 0.01, false, false, &mut ammo, aim_x(), &wall_at(500.0), &[]);
        assert!(a.hook_anchor().is_none() && a.projectiles().count() == 0);
    }

    #[test]
    fn the_grapple_can_be_blasted_and_breaks_at_130_health() {
        let p = Params::default();
        let mut a = Arsenal::new("hook", &p);
        let mut ammo = cells_and(20.0);
        run_with(&mut a, 0.3, true, false, &mut ammo, aim_x(), &wall_at(500.0), &[]);
        let anchor = a.hook_anchor().unwrap();
        // A gravity bomb's blast reaches it as a target of its own.
        let grapple = a.grapple.map(|g| g.origin).unwrap();
        assert_eq!(grapple, anchor);
        // 100 of yours is 60 for it; 130 more breaks it, hurting you by
        // 10 times the share.
        assert_eq!(a.damage_grapple(100.0, &p), None);
        assert!(a.hook_anchor().is_some());
        assert_eq!(a.damage_grapple(130.0, &p), Some(6.0));
        assert!(a.hook_anchor().is_none() && a.damage_grapple(500.0, &p).is_none());
    }

    #[test]
    fn a_gravity_bomb_pulls_at_the_latched_grapple_too() {
        let p = Params::default();
        let mut a = Arsenal::new("hook", &p);
        let mut ammo = cells_and(100.0);
        // A floor at 0 and a wall at 400: the grapple latches within the
        // bomb's 500 units.
        let wall = wall_at(400.0);
        let room = move |s: Vec3, e: Vec3| {
            let (a, b) = (floor(s, e), wall(s, e));
            if a.0 <= b.0 { a } else { b }
        };
        run_with(&mut a, 0.3, true, false, &mut ammo, aim_x(), &room, &[]);
        assert!(a.hook_anchor().is_some());
        // Crouching keeps the grapple while the bomb drops and pulls.
        let crouch = Aim { crouch_key: true, ..aim_x() };
        let hits = run_with(&mut a, 2.0, false, true, &mut ammo, crouch, &room, &[]);
        assert!(hits.iter().any(|h| h.target == Target::Grapple), "{hits:?}");
    }

    #[test]
    fn a_held_button_needs_a_new_press_after_the_grapple_is_gone() {
        let p = Params::default();
        let mut a = Arsenal::new("hook", &p);
        let mut ammo = cells_and(20.0);
        let target = body(Target::Figure(0), Vec3::new(200.0, 0.0, 11.0));
        run_with(&mut a, 0.3, true, false, &mut ammo, aim_x(), &open, &[target]);
        // Latched onto the player, it follows them.
        assert_eq!(a.hooked_body(), Some(Target::Figure(0)));
        let moved = body(Target::Figure(0), Vec3::new(250.0, 10.0, 11.0));
        run_with(&mut a, 0.1, true, false, &mut ammo, aim_x(), &open, &[moved]);
        let anchor = a.hook_anchor().unwrap();
        assert!((anchor - Vec3::new(234.0, 10.0, 35.0)).length() < 1.0, "{anchor}");
        // Dead, the player lets the grapple go; the button still held
        // throws no new one.
        run_with(&mut a, 0.5, true, false, &mut ammo, aim_x(), &open, &[Body { corpse: true, ..moved }]);
        assert!(a.projectiles().count() == 0);
        assert_eq!(ammo[CELLS], 15.0);
        run_with(&mut a, 0.01, false, false, &mut ammo, aim_x(), &open, &[]);
        run_with(&mut a, 0.01, true, false, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(ammo[CELLS], 10.0);
        // Not enough for a throw: out comes the laser.
        let mut a = Arsenal::new("hook", &p);
        run_with(&mut a, 0.5, true, false, &mut cells_and(4.0), aim_x(), &open, &[]);
        assert_eq!(a.current, "laser");
    }

    #[test]
    fn the_gravity_bomb_drops_and_pulls_the_others_for_a_second_and_a_half() {
        let p = Params::default();
        let me = body(Target::Player, Vec3::new(0.0, 0.0, 30.0));
        let near = body(Target::Figure(0), Vec3::new(300.0, 0.0, 24.0));
        let mut a = Arsenal::new("hook", &p);
        let mut ammo = cells_and(100.0);
        let mut hits = run_with(&mut a, 0.05, false, true, &mut ammo, aim_x(), &floor, &[me, near]);
        assert_eq!(ammo[CELLS], 50.0);
        let bomb = a.projectiles().find(|f| f.kind == ImpactKind::HookBomb).unwrap();
        assert!(bomb.velocity.z < -150.0 && bomb.velocity.x == 0.0, "{bomb:?}");
        hits.extend(run_with(&mut a, 2.0, false, false, &mut ammo, aim_x(), &floor, &[me, near]));
        let landed = a.take_impacts().into_iter().find(|i| i.kind == ImpactKind::HookBomb).unwrap().at;
        assert!(hits.iter().all(|h| h.target == Target::Figure(0)), "{hits:?}");
        // Pulled towards the bomb, and the shares add up to one blast.
        assert!(hits.iter().all(|h| h.force.x < 0.0));
        let total: f32 = hits.iter().map(|h| h.damage).sum();
        // From the shot origin, 14 units ahead, to the nearest point of
        // the box.
        let nearest = landed.clamp(near.mins, near.maxs);
        let power = 1.0 - ((nearest - landed).length() - 2.0) / 500.0;
        let whole = 25.0 * power + 5.0 * (1.0 - power);
        assert!((total - whole).abs() < 0.5, "{total} {whole}");
        // Every 0.05 s or so for 1.5 s: about 30 pulls.
        assert!((25..=31).contains(&hits.len()), "{}", hits.len());
        // Refire 3 s.
        run_with(&mut a, 0.9, false, true, &mut ammo, aim_x(), &floor, &[]);
        assert_eq!(ammo[CELLS], 50.0);
        run_with(&mut a, 0.1, false, true, &mut ammo, aim_x(), &floor, &[]);
        assert_eq!(ammo[CELLS], 0.0);
    }

    #[test]
    fn a_slot_key_cycles_its_weapons_with_ammunition_in_priority_order() {
        let p = Params::default();
        let carried: Vec<String> = ["laser", "tuba", "chainsaw", "shotgun", "hook"].map(String::from).to_vec();
        let ammo = cells_and(0.0);
        assert_eq!(weapon_on_impulse(1, &carried, "laser", &ammo, &p).as_deref(), Some("chainsaw"));
        assert_eq!(weapon_on_impulse(1, &carried, "chainsaw", &ammo, &p).as_deref(), Some("tuba"));
        assert_eq!(weapon_on_impulse(1, &carried, "tuba", &ammo, &p).as_deref(), Some("laser"));
        // From another slot: the first of this one.
        assert_eq!(weapon_on_impulse(1, &carried, "hook", &ammo, &p).as_deref(), Some("tuba"));
        // Without shells or cells, no shotgun nor hook.
        assert_eq!(weapon_on_impulse(2, &carried, "laser", &ammo, &p), None);
        assert_eq!(weapon_on_impulse(0, &carried, "laser", &ammo, &p), None);
        assert_eq!(weapon_on_impulse(0, &carried, "laser", &cells_and(5.0), &p).as_deref(), Some("hook"));
    }

    #[test]
    fn a_slot_key_complains_by_turns_about_its_weapons_missing() {
        let p = Params::default();
        let carried: Vec<String> = ["laser", "hagar"].map(String::from).to_vec();
        let spawned: Vec<String> = ["hagar", "supershotgun", "uzi"].map(String::from).to_vec();
        let ammo = rockets(10.0);
        let mut index = 0;
        // Slot 8 holds the hagar (carried) and the super shotgun (on the
        // map): from the hagar, the turn lands on each by turns.
        let presses: Vec<bool> = (0..4).map(|_| slot_key_complains(8, &carried, &spawned, "hagar", &ammo, &p, &mut index)).collect();
        assert_eq!(presses.iter().filter(|&&c| c).count(), 2, "{presses:?}");
        assert_ne!(presses[0], presses[1]);
        // A slot with nothing carried nor placed: silent.
        assert!(!slot_key_complains(7, &carried, &spawned, "laser", &ammo, &p, &mut index));
        // The uzi only on the map: it always complains.
        assert!((0..2).all(|_| slot_key_complains(3, &carried, &spawned, "laser", &ammo, &p, &mut index)));
        // No rockets: the hagar carried complains too.
        assert!((0..2).all(|_| slot_key_complains(8, &carried, &["hagar".to_string()], "laser", &cells_and(0.0), &p, &mut index)));
    }


    #[test]
    fn without_shells_the_shotgun_switches_to_the_laser() {
        let mut a = Arsenal::new("shotgun", &Params::default());
        let mut shells = 0.0;
        run(&mut a, 0.5, true, false, &mut shells, &[]);
        assert_eq!(a.current, "laser");
    }

    #[test]
    fn a_laser_shot_at_the_feet_hurts_and_lifts_its_shooter() {
        let p = Params::default();
        let me = body(Target::Player, Vec3::new(0.0, 0.0, 24.0));
        let me = Body { center: Vec3::new(0.0, 0.0, 24.0 + 35.0), ..me };
        // Exploding on the floor right below.
        let hits = radius_damage(Vec3::ZERO, &p.laser, &[me], None);
        assert_eq!(hits.len(), 1);
        let h = hits[0];
        assert!((h.damage - 35.0).abs() < 1e-3, "{h:?}");
        assert!(h.force.z > 399.0, "{h:?}");
        // Out of range: nothing.
        assert!(radius_damage(Vec3::new(0.0, 0.0, -100.0), &p.laser, &[me], None).is_empty());
    }

    #[test]
    fn a_laser_projectile_flies_and_explodes_on_a_player() {
        let target = body(Target::Figure(3), Vec3::new(2000.0, 0.0, 24.0));
        let mut a = Arsenal::new("laser", &Params::default());
        let mut shells = 0.0;
        let hits = run(&mut a, 0.4, true, false, &mut shells, &[target]);
        // 2000 units at 9000 units/s: hit within the first quarter second.
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].target, Target::Figure(3));
        assert_eq!(hits[0].damage, 35.0);
        assert_eq!(a.projectiles().count(), 0);
        let impacts = a.take_impacts();
        assert_eq!(impacts.len(), 1);
        assert!((impacts[0].backoff - -Vec3::X).length() < 1e-5);
        assert_eq!(impacts[0].kind, ImpactKind::Laser);
        assert!(a.take_impacts().is_empty());
    }

    #[test]
    fn with_a_shot_tag_the_laser_leaves_from_the_gun_towards_the_crosshair() {
        // A wall 1000 units ahead along +X.
        let wall = wall_at(1000.0);
        let p = Params { laser_shot_tag: Vec3::new(34.6, -8.3, -12.7), ..Params::default() };
        let mut a = Arsenal::new("laser", &p);
        let shells = 0.0;
        let mut ammo = [shells; 5];
        a.think(0.008, true, false, Some(aim_x()), &mut ammo, &p, 800.0, &wall, &[], &|_| false, &|_, _| false);
        let Flying { origin, velocity, start, .. } = a.projectiles().next().unwrap();
        // Fired 14 forward, 8.3 right (-Y looking along +X) and 12.7 down.
        assert!((start - Vec3::new(14.0, -8.3, 35.0 - 12.7)).length() < 1e-3, "{start:?}");
        // Aimed at the crosshair point on the wall, (1000, 0, 35).
        let at_wall = start + velocity * ((1000.0 - start.x) / velocity.x);
        assert!((at_wall - Vec3::new(1000.0, 0.0, 35.0)).length() < 0.01, "{at_wall:?}");
        assert!(origin.x > start.x);
    }

    #[test]
    fn a_switch_sounds_once_as_the_weapon_goes_down() {
        let p = Params::default();
        let mut a = Arsenal::new("laser", &p);
        let mut ammo = rockets(0.0);
        a.switch_to("shotgun");
        // Changing its mind while it goes down: no second sound.
        a.switch_to("hagar");
        run_with(&mut a, 0.5, false, false, &mut ammo, aim_x(), &open, &[]);
        let sounds: Vec<&str> = a.take_sounds().iter().map(|s| s.name).collect();
        assert_eq!(sounds, ["weapons/weapon_switch.wav"]);
        assert_eq!(a.current, "hagar");
    }

    #[test]
    fn strength_adds_its_sound_to_each_shot_and_guiding_a_rocket_sounds_once() {
        let mut a = Arsenal::new("rocketlauncher", &Params::default());
        a.strength = true;
        let mut ammo = rockets(10.0);
        // Held: the rocket is guided from 0.2 s (`guidedelay`) on.
        run_with(&mut a, 1.0, true, false, &mut ammo, aim_x(), &open, &[]);
        let names: Vec<&str> = a.take_sounds().iter().filter(|s| s.projectile.is_none()).map(|s| s.name).collect();
        assert_eq!(names, ["weapons/rocket_fire.wav", "weapons/strength_fire.wav", "weapons/rocket_mode.wav"]);
        assert_eq!(a.take_effects().iter().filter(|e| e.name == "rocket_guide").count(), 1);
    }

    #[test]
    fn the_chainsaw_runs_while_held_and_falls_quiet_when_ready() {
        let p = Params::default();
        let mut a = Arsenal::new("chainsaw", &p);
        let mut ammo = rockets(0.0);
        let names = |a: &mut Arsenal| a.take_sounds().iter().map(|s| (s.name, s.channel)).collect::<Vec<_>>();
        run_with(&mut a, 0.5, true, false, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(names(&mut a), [(CHAINSAW_ACTIVE, CHAN_WEAPON)]);
        run_with(&mut a, 0.1, false, false, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(names(&mut a), [(NULL_SOUND, CHAN_WEAPON)]);
        // The swing: running, then quiet after `animtime`.
        run_with(&mut a, 0.008, false, true, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(names(&mut a), [(CHAINSAW_ACTIVE, CHAN_WEAPON)]);
        run_with(&mut a, p.melee.animtime + 0.01, false, false, &mut ammo, aim_x(), &open, &[]);
        assert_eq!(names(&mut a), [(NULL_SOUND, CHAN_WEAPON)]);
    }

    #[test]
    fn the_strength_triples_damage_on_others_and_adds_half_on_you() {
        let p = Params::default();
        let mut hits = [
            Hit { target: Target::Figure(0), damage: 10.0, force: Vec3::X, at: Vec3::ZERO, weapon: None },
            Hit { target: Target::Player, damage: 10.0, force: Vec3::X, at: Vec3::ZERO, weapon: None },
        ];
        strengthen(&mut hits, &p);
        assert_eq!((hits[0].damage, hits[0].force), (30.0, Vec3::X * 4.0));
        assert_eq!((hits[1].damage, hits[1].force), (15.0, Vec3::X * 1.5));
    }

    #[test]
    fn a_shot_flashes_48_units_ahead_of_its_tag() {
        let p = Params { laser_shot_tag: Vec3::new(10.0, -5.0, -3.0), ..Params::default() };
        let mut a = Arsenal::new("laser", &p);
        a.think(0.008, true, false, Some(aim_x()), &mut [0.0; 5], &p, 800.0, &open, &[], &|_| false, &|_, _| false);
        let flash = a.take_effects().into_iter().find(|e| e.name == "laser_muzzleflash").unwrap();
        // Right is -Y, up +Z: the tag's -5 left is 5 right.
        assert_eq!(flash.at, Vec3::new(14.0 + 48.0, -5.0, 35.0 - 3.0));
        assert_eq!((flash.velocity.length().round(), flash.count), (1000.0, 1.0));
    }

    #[test]
    fn a_shot_kicks_the_view_up_and_it_settles_at_10_degrees_a_second() {
        let p = Params::default();
        let mut a = Arsenal::new("laser", &p);
        let mut ammo = [0.0; 5];
        a.think(0.008, true, false, Some(aim_x()), &mut ammo, &p, 800.0, &open, &[], &|_| false, &|_, _| false);
        // `g_balance_laser_recoil 3`, less this frame's 0.08 settling.
        assert!((a.punch() + 3.0).abs() < 0.1, "{}", a.punch());
        let kicked = a.punch();
        a.think(0.1, false, false, Some(aim_x()), &mut ammo, &p, 800.0, &open, &[], &|_| false, &|_, _| false);
        assert!((a.punch() - (kicked + 1.0)).abs() < 1e-4, "{}", a.punch());
        a.think(1.0, false, false, Some(aim_x()), &mut ammo, &p, 800.0, &open, &[], &|_| false, &|_, _| false);
        assert_eq!(a.punch(), 0.0);
        assert_eq!(recoil("uzi"), 0.0);
    }

    #[test]
    fn a_shotgun_shell_leaves_its_tag_to_the_right_and_back() {
        let p = Params { shell_tags: ShellTags { shotgun: Vec3::new(25.0, -12.0, -15.0), ..ShellTags::default() }, ..Params::default() };
        let mut a = Arsenal::new("shotgun", &p);
        let mut ammo = [100.0, 0.0, 0.0, 0.0, 0.0];
        for _ in 0..50 {
            a.think(0.008, true, false, Some(aim_x()), &mut ammo, &p, 800.0, &open, &[], &|_| false, &|_, _| false);
        }
        // One shot so far, one shell.
        assert_eq!(ammo[SHELLS], 99.0);
        let casings = a.take_casings();
        assert_eq!(casings.len(), 1, "{casings:?}");
        let c = casings[0];
        // The eye at (0, 0, 35) looking along +X: right is -Y.
        assert!(c.shell && c.at == Vec3::new(25.0, -12.0, 20.0), "{c:?}");
        assert!(c.velocity.y <= -50.0 && c.velocity.y >= -100.0 && c.velocity.x <= -25.0 && c.velocity.z > 24.0, "{c:?}");
        assert_eq!(c.angles, Vec3::ZERO);
    }

    #[test]
    fn the_flash_models_play_and_go() {
        assert_eq!(FlashModel::Shotgun.at(0.05), Some((0, 1.0)));
        assert_eq!(FlashModel::Shotgun.at(0.06), None);
        assert_eq!(FlashModel::Uzi.at(0.0), Some((2, 1.0)));
        let (frame, alpha) = FlashModel::Uzi.at(0.085).unwrap();
        assert!(frame == 10 && (alpha - 0.2).abs() < 1e-5);
        assert_eq!(FlashModel::Uzi.at(0.1), None);
        assert!((FlashModel::Rocket.at(0.05).unwrap().1 - 0.5).abs() < 1e-5);
        assert_eq!(FlashModel::Rocket.at(0.1), None);
        // A shot shows its weapon's.
        let p = Params::default();
        let mut a = Arsenal::new("shotgun", &p);
        let mut ammo = [100.0, 0.0, 0.0, 0.0, 0.0];
        for _ in 0..50 {
            a.think(0.008, true, false, Some(aim_x()), &mut ammo, &p, 800.0, &open, &[], &|_| false, &|_, _| false);
        }
        assert_eq!(a.take_flash_models(), [FlashModel::Shotgun]);
    }

    #[test]
    fn the_flak_indicator_closes_then_crosses_as_it_charges() {
        let f = Params::default().flak;
        let open = flak_indicator_angle(&f, 0.0);
        assert!((open - 0.34f32.asin().to_degrees()).abs() < 1e-4);
        assert!(flak_indicator_angle(&f, 0.5).abs() < 1e-4);
        assert!((flak_indicator_angle(&f, 2.0) + open).abs() < 1e-4);
    }

    #[test]
    fn switching_takes_two_switch_delays() {
        let mut a = Arsenal::new("shotgun", &Params::default());
        let mut shells = 40.0;
        a.switch_to("laser");
        run(&mut a, 0.29, false, false, &mut shells, &[]);
        assert_eq!(a.current, "shotgun");
        run(&mut a, 0.02, false, false, &mut shells, &[]);
        assert_eq!(a.current, "laser");
        // Right click on the laser goes back. Release it once the switch has
        // started: held on, it would fire the shotgun's secondary burst,
        // which delays the next switch.
        run(&mut a, 0.008, false, true, &mut shells, &[]);
        run(&mut a, 0.4, false, false, &mut shells, &[]);
        assert_eq!(a.current, "shotgun");
        assert_eq!(shells, 40.0);
        let carried = vec!["laser".to_string(), "shotgun".to_string(), "nex".to_string()];
        a.cycle(&carried, 1);
        run(&mut a, 0.4, false, false, &mut shells, &[]);
        assert_eq!(a.current, "nex");
    }

    #[test]
    fn the_first_person_weapon_fires_goes_down_and_comes_up() {
        let p = Params::default();
        let mut a = Arsenal::new("shotgun", &p);
        let mut shells = 40.0;
        run(&mut a, 0.1, false, false, &mut shells, &[]);
        assert_eq!(a.view().scene, ViewScene::Idle);
        // A shot plays the fire scene from its start until the weapon is
        // ready, then the idle loop.
        run(&mut a, 0.008, true, false, &mut shells, &[]);
        let v = a.view();
        assert_eq!((v.scene, v.lowered), (ViewScene::Fire1, 0.0));
        assert!(v.seconds < 0.01);
        run(&mut a, p.shotgun_primary.animtime + 0.05, false, false, &mut shells, &[]);
        assert_eq!(a.view().scene, ViewScene::Idle);
        // A switch: the shotgun turns down for one delay, then the laser
        // comes up for the next.
        a.switch_to("laser");
        let d = p.switch_delay;
        run(&mut a, d * 0.5, false, false, &mut shells, &[]);
        let v = a.view();
        assert_eq!(v.weapon, "shotgun");
        assert!((v.lowered - 0.5).abs() < 0.06, "{v:?}");
        run(&mut a, d * 0.75, false, false, &mut shells, &[]);
        let v = a.view();
        assert_eq!((v.weapon.as_str(), v.scene), ("laser", ViewScene::Idle));
        assert!((v.lowered - 0.75).abs() < 0.06, "{v:?}");
        run(&mut a, d, false, false, &mut shells, &[]);
        assert_eq!(a.view().lowered, 0.0);
    }

    #[test]
    fn shots_and_hits_are_counted_for_the_weapon_that_made_them() {
        let p = Params::default();
        let target = body(Target::Figure(0), Vec3::new(300.0, 0.0, 20.0));
        // The shotgun: its pellets count as shots, its hits are its own.
        let mut a = Arsenal::new("shotgun", &p);
        let mut shells = 40.0;
        let hits = run(&mut a, 0.008, true, false, &mut shells, &[target]);
        assert_eq!(a.take_fired(), [("shotgun", p.shotgun_primary.count as f32)]);
        assert!(!hits.is_empty() && hits.iter().all(|h| h.weapon == Some("shotgun")), "{hits:?}");
        // A rocket: one shot, and its blast is the launcher's even after a
        // switch to another weapon.
        let mut a = Arsenal::new("rocketlauncher", &p);
        let mut ammo = rockets(8.0);
        run_with(&mut a, 0.008, true, false, &mut ammo, aim_x(), &open, &[target]);
        assert_eq!(a.take_fired(), [("rocketlauncher", 1.0)]);
        a.switch_to("laser");
        let hits = run_with(&mut a, 1.0, false, false, &mut ammo, aim_x(), &open, &[target]);
        assert!(!hits.is_empty() && hits.iter().all(|h| h.weapon == Some("rocketlauncher")), "{hits:?}");
        assert!(a.take_fired().is_empty());
    }

    #[test]
    fn newton_style_two_adds_the_shooters_speed_along_the_shot() {
        let v = newton_velocity(Vec3::new(400.0, 0.0, 0.0), Vec3::new(9000.0, 0.0, 0.0));
        assert!((v.x - 9400.0).abs() < 1e-2, "{v:?}");
        // Running backwards never slows it below its own speed.
        let v = newton_velocity(Vec3::new(-400.0, 0.0, 0.0), Vec3::new(9000.0, 0.0, 0.0));
        assert!((v.x - 9000.0).abs() < 1e-2, "{v:?}");
    }
}
