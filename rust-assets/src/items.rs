//! Models shown for item and weapon entities.
//!
//! The game code chooses these, not the map: the table mirrors the default
//! models in `1vs1/qcsrc/server/item.qc` (`spawnfunc_item_*`) and the rule in
//! `weapon_register` (`models/weapons/g_<model>.md3`). Servers can replace
//! item models with the `sv_model_*` cvars; the viewer shows the defaults.

const ITEMS: [(&str, &str); 18] = [
    ("item_rockets", "models/items/a_rockets.md3"),
    // An MD3 file despite its extension.
    ("item_bullets", "models/items/a_bullets.mdl"),
    ("item_cells", "models/items/a_cells.md3"),
    ("item_shells", "models/items/a_shells.md3"),
    ("item_armor_small", "models/items/g_a1.md3"),
    ("item_armor_medium", "models/items/g_armormedium.md3"),
    ("item_armor_big", "models/items/g_a50.md3"),
    ("item_armor_large", "models/items/g_a25.md3"),
    ("item_health_small", "models/items/g_h1.md3"),
    ("item_health_medium", "models/items/g_h25.md3"),
    ("item_health_large", "models/items/g_h50.md3"),
    ("item_health_mega", "models/items/g_h100.md3"),
    ("item_strength", "models/items/g_strength.md3"),
    ("item_akimbo", "models/items/g_akimbo.md3"),
    ("item_invincible", "models/items/g_invincible.md3"),
    ("item_invisibility", "models/items/g_invisibility.md3"),
    ("item_speed", "models/items/g_speed.md3"),
    ("item_jetpack", "models/items/g_jetpack.md3"),
];

/// Weapons registered by the game (`WEAPON_REGISTER` in
/// `1vs1/qcsrc/menu-server/weapon.qc`): entity name, then model name.
/// Other `weapon_*` classes, such as Quake 3's `weapon_railgun`, have no
/// spawn function in Rexuiz and are removed by the game, so they get none.
const WEAPONS: [(&str, &str); 21] = [
    ("campingrifle", "campingrifle"),
    ("chainsaw", "chainsaw"),
    ("crylink", "crylink"),
    ("electro", "electro"),
    ("fireball", "fireball"),
    ("grenadelauncher", "gl"),
    ("hagar", "hagar"),
    ("hlac", "hlac"),
    ("hook", "hookgun"),
    ("laser", "laser"),
    ("minstanex", "minstanex"),
    ("nex", "nex"),
    ("porto", "porto"),
    ("pryaxe", "pryaxe2"),
    ("rocketlauncher", "rl"),
    ("flak", "rtzflak"),
    ("shotgun", "shotgun"),
    ("supershotgun", "supershotgun"),
    ("tuba", "tuba"),
    ("uzi", "uzi"),
    ("zapper", "zapper"),
];

/// The DLCs a weapon needs (`dlc_require` in its `WEAPON_REQUEST_PRECACHE`,
/// `1vs1/qcsrc/server/weapon/*.qc`), by entity name: the game requires them
/// when a map places the weapon, and clients download them as packs. Their
/// sources are the directories of the same name in `rexdlc`.
pub fn weapon_dlcs(weapon: &str) -> &'static [&'static str] {
    match weapon {
        "supershotgun" => &["supershotgun"],
        "chainsaw" => &["chainsaw_v2"],
        "zapper" => &["rm_effects_v2", "pryaxe_balls", "rm_arc", "zapper_v2"],
        "flak" => &["flak"],
        "pryaxe" => &["pryaxe_balls", "pryaxe"],
        _ => &[],
    }
}

/// The class a weapon entity spawns as (`spawnfunc_weapon_*`): with
/// `rm 1` the flak (`weapon_flak`) holds the super shotgun's place and the
/// pry axe (`weapon_pryaxe`) the chainsaw's (`WEAPON_REGISTER` of
/// `WEAPON_SUPERSHOTGUN` and `WEAPON_MELEE` depends on `rm_active`), so
/// either name of the pair spawns the weapon of the mode. `None` keeps the
/// class.
pub fn registered_class(classname: &str, rm: bool) -> Option<&'static str> {
    match (classname, rm) {
        ("weapon_supershotgun", true) => Some("weapon_flak"),
        ("weapon_flak", false) => Some("weapon_supershotgun"),
        ("weapon_chainsaw", true) => Some("weapon_pryaxe"),
        ("weapon_pryaxe", false) => Some("weapon_chainsaw"),
        _ => None,
    }
}

/// The short name a weapon's model files use (`WEAPON_REGISTER`'s model
/// name): `rl` for `rocketlauncher`, as in `models/weapons/h_rl.dpm`.
/// Every item class with a model (`item_health_mega`...), for an
/// editor's palette.
pub fn item_classes() -> impl Iterator<Item = &'static str> {
    ITEMS.iter().map(|(c, _)| *c)
}

/// Every weapon's class (`weapon_nex`...), for an editor's palette.
pub fn weapon_classes() -> impl Iterator<Item = String> {
    WEAPONS.iter().map(|(w, _)| format!("weapon_{w}"))
}

pub fn weapon_model_name(weapon: &str) -> Option<&'static str> {
    WEAPONS.iter().find(|(w, _)| *w == weapon).map(|(_, m)| *m)
}

/// Model path for an entity class, or `None` if it has no fixed model.
/// A `model` key on the entity (`misc_gamemodel`, `func_static` ...) is
/// handled by the caller and takes priority.
pub fn model_for(classname: &str) -> Option<String> {
    if let Some((_, model)) = ITEMS.iter().find(|(c, _)| *c == classname) {
        return Some((*model).to_string());
    }
    let weapon = classname.strip_prefix("weapon_")?;
    let (_, model) = WEAPONS.iter().find(|(w, _)| *w == weapon)?;
    Some(format!("models/weapons/g_{model}.md3"))
}

/// Whether the game spins this entity's model (`MF_ROTATE` in `item.qc`):
/// weapons and the akimbo, invisibility and speed powerups. The engine
/// then sets the yaw to 100 degrees per second of game time.
pub fn spins(classname: &str) -> bool {
    matches!(classname, "item_akimbo" | "item_invisibility" | "item_speed")
        || (classname.starts_with("weapon_") && model_for(classname).is_some())
}

/// Collision box height used by `item_start`: 48 units for powerups,
/// health and armor, 32 for ammo and weapons.
pub fn box_height(classname: &str) -> f32 {
    let tall = ["item_health", "item_armor", "item_strength", "item_akimbo", "item_invincible",
        "item_invisibility", "item_speed", "item_jetpack"];
    if tall.iter().any(|p| classname.starts_with(p)) { 48.0 } else { 32.0 }
}

#[cfg(test)]
mod tests {
    use super::{model_for, registered_class, spins, weapon_model_name};

    #[test]
    fn rm_mode_swaps_the_super_shotgun_and_the_chainsaw() {
        assert_eq!(registered_class("weapon_supershotgun", true), Some("weapon_flak"));
        assert_eq!(registered_class("weapon_chainsaw", true), Some("weapon_pryaxe"));
        assert_eq!(registered_class("weapon_flak", false), Some("weapon_supershotgun"));
        assert_eq!(registered_class("weapon_pryaxe", false), Some("weapon_chainsaw"));
        assert_eq!(registered_class("weapon_flak", true), None);
        assert_eq!(registered_class("weapon_nex", true), None);
    }

    #[test]
    fn spinning_items() {
        assert!(spins("weapon_nex") && spins("item_speed"));
        assert!(!spins("item_health_mega") && !spins("weapon_railgun"));
    }

    #[test]
    fn maps_items_and_weapons() {
        assert_eq!(model_for("item_health_mega").as_deref(), Some("models/items/g_h100.md3"));
        assert_eq!(model_for("item_bullets").as_deref(), Some("models/items/a_bullets.mdl"));
        assert_eq!(model_for("weapon_rocketlauncher").as_deref(), Some("models/weapons/g_rl.md3"));
        assert_eq!(weapon_model_name("rocketlauncher"), Some("rl"));
        assert_eq!(weapon_model_name("shotgun"), Some("shotgun"));
        assert_eq!(weapon_model_name("railgun"), None);
        assert_eq!(model_for("weapon_nex").as_deref(), Some("models/weapons/g_nex.md3"));
        assert_eq!(model_for("info_player_deathmatch"), None);
        assert_eq!(model_for("weapon_railgun"), None);
    }
}
