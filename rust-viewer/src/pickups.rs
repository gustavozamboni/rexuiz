//! Items lying on the map and what picking them up gives, ported from
//! `item_give_to`, `item_touch` and the `spawnfunc_item_*` and
//! `weapon_defaultspawnfunc` functions of `1vs1/qcsrc/server/item.qc` and
//! `weapon.qc`, with the defaults of `1vs1/cfg/pickup.in` and `player.in`.
//!
//! An item is taken when the player's box overlaps its box (`-16 -16 0`
//! to `16 16 32`, or 48 high for health, armour and powerups) and it gives
//! something: health, armour and ammunition go up to their `_max` (999
//! by default, so they are nearly always taken), a weapon adds itself and
//! its ammunition, a powerup adds its 30 seconds (`g_powerup_addition 1`).
//! The item then disappears for its `g_pickup_respawntime_*`, plus a
//! random jitter for powerups. `g_weapon_stay 0`: weapons disappear too.
//!
//! Not ported: keys, the mushroom, team-linked items (`team` key), bot
//! ratings, sounds and the effects of powerups (they only count down).

use glam::Vec3;
use rexuiz_assets::Map;

use crate::health::{self, Health};
use crate::player::{Player, STAND_MINS};

/// Ammunition types (`IT_SHELLS`, `IT_NAILS`, …).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ammo {
    Shells,
    Nails,
    Rockets,
    Cells,
    Fuel,
}

impl Ammo {
    pub const ALL: [Ammo; 5] = [Ammo::Shells, Ammo::Nails, Ammo::Rockets, Ammo::Cells, Ammo::Fuel];

    /// `g_pickup_<ammo>`: what an ammunition box or a weapon gives.
    fn pickup(self) -> f32 {
        match self {
            Ammo::Shells => 15.0,
            Ammo::Nails => 40.0,
            Ammo::Rockets => 25.0,
            Ammo::Cells => 50.0,
            Ammo::Fuel => 25.0,
        }
    }
}

/// `g_pickup_*_max` for ammunition, health and armour.
const PICKUP_MAX: f32 = 999.0;

/// Ammunition type of each weapon (`WEAPON_REGISTER` in
/// `menu-server/weapon.qc`), by entity name.
fn weapon_ammo(name: &str) -> Option<Ammo> {
    match name {
        "shotgun" | "supershotgun" | "flak" => Some(Ammo::Shells),
        "uzi" | "campingrifle" => Some(Ammo::Nails),
        "grenadelauncher" | "hagar" | "rocketlauncher" | "fireball" => Some(Ammo::Rockets),
        "electro" | "crylink" | "nex" | "minstanex" | "hook" | "hlac" | "zapper" => Some(Ammo::Cells),
        _ => None,
    }
}

/// What an item gives.
#[derive(Debug, Clone, PartialEq)]
pub enum Gift {
    Health(f32),
    Armor(f32),
    Ammo(Ammo, f32),
    Weapon(String),
    /// A powerup and its seconds; the jetpack also gives fuel.
    Powerup(&'static str, f32),
    Jetpack,
}

impl Gift {
    /// The gift and respawn time of an item class, with an entity's
    /// `count` overriding the amount, or `None` for classes not handled.
    pub fn for_class(class: &str, count: Option<f32>) -> Option<(Gift, f32)> {
        let n = |default: f32| count.filter(|&c| c != 0.0).unwrap_or(default);
        let powerup = |name: &'static str| Some((Gift::Powerup(name, n(30.0)), 120.0));
        match class {
            "item_health_small" => Some((Gift::Health(5.0), 15.0)),
            "item_health_medium" => Some((Gift::Health(25.0), 15.0)),
            "item_health_large" => Some((Gift::Health(50.0), 20.0)),
            "item_health_mega" => Some((Gift::Health(100.0), 30.0)),
            "item_armor_small" => Some((Gift::Armor(5.0), 15.0)),
            "item_armor_medium" => Some((Gift::Armor(25.0), 20.0)),
            "item_armor_big" => Some((Gift::Armor(50.0), 30.0)),
            "item_armor_large" => Some((Gift::Armor(100.0), 30.0)),
            "item_shells" => Some((Gift::Ammo(Ammo::Shells, n(15.0)), 15.0)),
            "item_bullets" => Some((Gift::Ammo(Ammo::Nails, n(40.0)), 15.0)),
            "item_rockets" => Some((Gift::Ammo(Ammo::Rockets, n(25.0)), 15.0)),
            "item_cells" => Some((Gift::Ammo(Ammo::Cells, n(50.0)), 15.0)),
            "item_strength" => powerup("strength"),
            "item_akimbo" => powerup("akimbo"),
            "item_invincible" => powerup("invincible"),
            "item_invisibility" => powerup("invisibility"),
            "item_speed" => powerup("speed"),
            "item_jetpack" => Some((Gift::Jetpack, 120.0)),
            _ => {
                let weapon = class.strip_prefix("weapon_")?;
                rexuiz_assets::items::model_for(class)?;
                Some((Gift::Weapon(weapon.to_string()), 15.0))
            }
        }
    }

    /// Powerups wait an extra random time (`g_pickup_respawntimejitter_powerup`).
    fn jitter(&self) -> f32 {
        match self {
            Gift::Powerup(..) | Gift::Jetpack => 10.0,
            _ => 0.0,
        }
    }
}

/// What the player carries.
#[derive(Debug, Clone, PartialEq)]
pub struct Inventory {
    pub ammo: [f32; 5],
    pub weapons: Vec<String>,
    pub jetpack: bool,
    /// Powerups and their seconds left.
    pub powerups: Vec<(&'static str, f32)>,
}

impl Inventory {
    /// `g_start_weapon_laser 1`, `g_start_weapon_shotgun 1` and
    /// `g_start_ammo_shells 40`.
    pub fn start() -> Self {
        let mut ammo = [0.0; 5];
        ammo[Ammo::Shells as usize] = 40.0;
        Self { ammo, weapons: vec!["laser".into(), "shotgun".into()], jetpack: false, powerups: Vec::new() }
    }

    pub fn ammo(&self, kind: Ammo) -> f32 {
        self.ammo[kind as usize]
    }

    /// `PICK_AMMO`: add up to `g_pickup_<ammo>_max`.
    fn add_ammo(&mut self, kind: Ammo, amount: f32) -> bool {
        let value = &mut self.ammo[kind as usize];
        let max = PICKUP_MAX.max(amount);
        if amount <= 0.0 || *value >= max {
            return false;
        }
        *value = (*value + amount).min(max);
        true
    }

    /// `item_powerup_give_to` with `g_powerup_addition 1`.
    fn add_powerup(&mut self, name: &'static str, seconds: f32) -> bool {
        match self.powerups.iter_mut().find(|(n, _)| *n == name) {
            Some((_, left)) => *left = left.max(0.0) + seconds,
            None => self.powerups.push((name, seconds)),
        }
        true
    }

    /// Count powerups down.
    pub fn tick(&mut self, dt: f32) {
        for (_, left) in &mut self.powerups {
            *left -= dt;
        }
        self.powerups.retain(|(_, left)| *left > 0.0);
    }

    /// `item_give_to`: apply `gift`, returning whether anything was taken.
    pub fn give(&mut self, gift: &Gift, health: &mut Health, p: &health::Params) -> bool {
        match gift {
            Gift::Health(n) => health.heal(*n, PICKUP_MAX, false, p),
            Gift::Armor(n) => health.heal(*n, PICKUP_MAX, true, p),
            Gift::Ammo(kind, n) => self.add_ammo(*kind, *n),
            Gift::Weapon(name) => {
                let new = !self.weapons.contains(name);
                if new {
                    self.weapons.push(name.clone());
                }
                let ammo = weapon_ammo(name).is_some_and(|kind| self.add_ammo(kind, kind.pickup()));
                new || ammo
            }
            Gift::Powerup(name, seconds) => self.add_powerup(name, *seconds),
            Gift::Jetpack => {
                let new = !self.jetpack;
                self.jetpack = true;
                // `g_pickup_fuel_jetpack`.
                self.add_ammo(Ammo::Fuel, 50.0) || new
            }
        }
    }
}

pub struct Item {
    pub classname: String,
    pub gift: Gift,
    origin: Vec3,
    height: f32,
    respawn_time: f32,
    /// The model copy that shows it, in the renderer's instance order.
    pub instance: usize,
    /// When it comes back, while taken.
    pub back_at: Option<f32>,
}

/// What happened this step.
pub struct Taken {
    pub classname: String,
}

pub struct Items {
    pub items: Vec<Item>,
    time: f32,
    seed: u32,
}

impl Items {
    /// The items of `placed`: `(entity index, origin on the floor,
    /// renderer instance)` for each entity model.
    pub fn new(map: &Map, placed: &[(usize, [f32; 3], usize)]) -> Self {
        let items = placed
            .iter()
            .filter_map(|&(entity, origin, instance)| {
                let e = map.entities.get(entity)?;
                let class = e.classname();
                let (gift, respawn_time) = Gift::for_class(class, e.float("count"))?;
                Some(Item {
                    classname: class.to_string(),
                    gift,
                    origin: Vec3::from(origin),
                    height: rexuiz_assets::items::box_height(class),
                    respawn_time,
                    instance,
                    back_at: None,
                })
            })
            .collect();
        Self { items, time: 0.0, seed: 0x2545_f491 }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Advance by `dt`: bring back items whose time has come, then let the
    /// player take what it touches (not while dead).
    pub fn update(&mut self, dt: f32, player: Option<&Player>, inv: &mut Inventory, health: &mut Health, p: &health::Params) -> Vec<Taken> {
        self.time += dt;
        for item in &mut self.items {
            if item.back_at.is_some_and(|t| self.time >= t) {
                item.back_at = None;
            }
        }
        let mut taken = Vec::new();
        let Some(player) = player else { return taken };
        if health.is_dead() {
            return taken;
        }
        let (lo, hi) = (player.origin + STAND_MINS, player.origin + player.maxs());
        for item in &mut self.items {
            if item.back_at.is_some() {
                continue;
            }
            let (imin, imax) = (item.origin + Vec3::new(-16.0, -16.0, 0.0), item.origin + Vec3::new(16.0, 16.0, item.height));
            if !(hi.cmpge(imin).all() && lo.cmple(imax).all()) {
                continue;
            }
            if inv.give(&item.gift, health, p) {
                self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let random = (self.seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0;
                item.back_at = Some(self.time + item.respawn_time + random * item.gift.jitter());
                taken.push(Taken { classname: item.classname.clone() });
            }
        }
        taken
    }

    /// Renderer instances of the items taken and not yet back.
    pub fn hidden(&self) -> impl Iterator<Item = usize> + '_ {
        self.items.iter().filter(|i| i.back_at.is_some()).map(|i| i.instance)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(class: &str, origin: Vec3) -> Item {
        let (gift, respawn_time) = Gift::for_class(class, None).unwrap();
        Item {
            classname: class.into(),
            gift,
            origin,
            height: rexuiz_assets::items::box_height(class),
            respawn_time,
            instance: 0,
            back_at: None,
        }
    }

    #[test]
    fn taking_an_item_gives_it_hides_it_and_brings_it_back() {
        let p = health::Params::default();
        let mut health = Health::spawn(&p);
        let mut inv = Inventory::start();
        let mut items = Items { items: vec![item("item_armor_big", Vec3::ZERO)], time: 0.0, seed: 1 };
        // A player standing on it (origin 24 above the floor).
        let player = Player::new(Vec3::new(10.0, 0.0, 24.0));
        let taken = items.update(0.008, Some(&player), &mut inv, &mut health, &p);
        assert_eq!(taken.len(), 1);
        assert_eq!(health.armor, 50.0);
        assert_eq!(items.hidden().count(), 1);
        // Gone for 30 seconds.
        for _ in 0..3700 {
            items.update(0.008, None, &mut inv, &mut health, &p);
        }
        assert_eq!(items.hidden().count(), 1);
        for _ in 0..100 {
            items.update(0.008, None, &mut inv, &mut health, &p);
        }
        assert_eq!(items.hidden().count(), 0);
        // Out of reach: 17 units past the item's edge.
        let far = Player::new(Vec3::new(49.0, 0.0, 24.0));
        assert!(items.update(0.008, Some(&far), &mut inv, &mut health, &p).is_empty());
    }

    #[test]
    fn weapons_give_their_ammo_and_powerups_add_up() {
        let p = health::Params::default();
        let mut health = Health::spawn(&p);
        let mut inv = Inventory::start();
        let nex = Gift::for_class("weapon_nex", None).unwrap().0;
        assert!(inv.give(&nex, &mut health, &p));
        assert!(inv.weapons.contains(&"nex".to_string()));
        assert_eq!(inv.ammo(Ammo::Cells), 50.0);
        // The laser needs no ammunition: a second one gives nothing.
        let laser = Gift::for_class("weapon_laser", None).unwrap().0;
        assert!(!inv.give(&laser, &mut health, &p));
        // A shotgun you have still gives shells.
        let shotgun = Gift::for_class("weapon_shotgun", None).unwrap().0;
        assert!(inv.give(&shotgun, &mut health, &p));
        assert_eq!(inv.ammo(Ammo::Shells), 55.0);
        let strength = Gift::for_class("item_strength", None).unwrap().0;
        inv.give(&strength, &mut health, &p);
        inv.tick(10.0);
        inv.give(&strength, &mut health, &p);
        assert_eq!(inv.powerups, vec![("strength", 50.0)]);
        // Health stacks to 999 and pauses the rot.
        let mega = Gift::for_class("item_health_mega", None).unwrap().0;
        assert!(inv.give(&mega, &mut health, &p));
        assert_eq!(health.health, 250.0);
        // A count key changes the amount.
        assert_eq!(Gift::for_class("item_cells", Some(10.0)).unwrap().0, Gift::Ammo(Ammo::Cells, 10.0));
        assert_eq!(Gift::for_class("item_bullets", None).unwrap(), (Gift::Ammo(Ammo::Nails, 40.0), 15.0));
        assert_eq!(Gift::for_class("weapon_railgun", None), None);
    }

    /// A player standing on each item of a map takes it, and it is hidden.
    #[test]
    #[ignore = "needs the Rexuiz game data"]
    fn every_item_of_real_maps_can_be_taken() {
        use rexuiz_assets::{ShaderLibrary, Vfs};
        let mut vfs = Vfs::new();
        for dir in rexuiz_assets::default_game_dirs() {
            vfs.mount_game_dir(&dir).unwrap();
        }
        let shaders = ShaderLibrary::load(&vfs);
        for name in ["accident", "silvercity", "dieselpower", "toxic"] {
            let map = Map::load(&vfs, &shaders, name).unwrap();
            let placed: Vec<(usize, [f32; 3], usize)> =
                map.entity_models().iter().enumerate().map(|(i, m)| (m.entity, m.origin, i)).collect();
            let mut items = Items::new(&map, &placed);
            assert!(items.len() > 0, "{name} has no items");
            let p = health::Params::default();
            let mut kinds = std::collections::BTreeMap::new();
            for i in 0..items.items.len() {
                // Neighbours taken by the previous player come back.
                for item in &mut items.items {
                    item.back_at = None;
                }
                let (mut inv, mut health) = (Inventory::start(), Health::spawn(&p));
                let player = Player::new(items.items[i].origin - Vec3::Z * STAND_MINS.z + Vec3::Z * 0.1);
                let taken = items.update(0.008, Some(&player), &mut inv, &mut health, &p);
                let class = items.items[i].classname.clone();
                // Only a second laser gives nothing: you spawn with one.
                if class != "weapon_laser" {
                    assert!(taken.iter().any(|t| t.classname == class), "{name}: {class} not taken");
                    assert!(items.items[i].back_at.is_some());
                }
                *kinds.entry(class).or_insert(0) += 1;
            }
            println!("{name}: {} items taken: {kinds:?}", items.len());
        }
    }
}
