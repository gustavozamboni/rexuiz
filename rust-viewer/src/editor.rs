//! The map editor of realtime mode: on a map opened from its `.map`
//! source, flying, the point entities (spawns, items, weapons, lights,
//! cars...) are picked with the crosshair and moved, turned, copied and
//! deleted; each change is written back into the `.map` text at once
//! ([`rexuiz_assets::mapfile::set_key`] and the others: only the keys
//! changed, the rest of the file as it was), and live mode loads the map
//! again from it. Brush entities and brushes are not edited yet.
//!
//! The computations (picking, moving on the grid) are here and tested;
//! the keys, the drawing and the file are the viewer's
//! ([`crate::App`]).

use glam::Vec3;
use rexuiz_assets::mapfile;
use std::path::PathBuf;

/// Units a move snaps to.
pub const GRID: f32 = 8.0;
/// Degrees a turn takes.
pub const TURN: f32 = 15.0;
/// How far a copy goes from what it copies, in units along x.
pub const COPY_OFFSET: f32 = 64.0;
/// How far from the crosshair (degrees) an entity the ray misses is
/// still picked, the nearest to it first.
pub const PICK_CONE: f32 = 4.0;
/// Undo steps kept.
const UNDO: usize = 50;

/// A point entity of the `.map`.
#[derive(Debug, Clone, PartialEq)]
pub struct Point {
    /// Its number in the file, the worldspawn being 0.
    pub index: usize,
    pub classname: String,
    pub origin: Vec3,
    /// `angle`, degrees.
    pub angle: f32,
    /// Its box around the origin, to pick it and to draw it.
    pub mins: Vec3,
    pub maxs: Vec3,
}

/// The box an entity of `class` is picked by: a player's for spawns, a
/// car's, an item's; 16 units each way for the rest.
pub fn class_box(class: &str) -> (Vec3, Vec3) {
    if class.starts_with("info_player") || class.starts_with("info_teleport") {
        (Vec3::new(-16.0, -16.0, -24.0), Vec3::new(16.0, 16.0, 45.0))
    } else if class == "vehicle_car" {
        (Vec3::new(-90.0, -90.0, 5.0), Vec3::new(90.0, 90.0, 105.0))
    } else if class.starts_with("item_") || class.starts_with("weapon_") {
        (Vec3::new(-16.0, -16.0, 0.0), Vec3::new(16.0, 16.0, 32.0))
    } else if class == "light" {
        (Vec3::splat(-8.0), Vec3::splat(8.0))
    } else {
        (Vec3::splat(-16.0), Vec3::splat(16.0))
    }
}

/// The palette of entities to add, by group: spawns, weapons, items,
/// the rest. Group names are menu texts.
pub fn palette() -> Vec<(&'static str, Vec<String>)> {
    vec![
        ("Spawns", ["info_player_deathmatch", "info_player_team1", "info_player_team2", "info_player_team3", "info_player_team4", "info_player_start"].map(String::from).to_vec()),
        ("Weapons", rexuiz_assets::items::weapon_classes().collect()),
        ("Items", rexuiz_assets::items::item_classes().map(String::from).collect()),
        ("Other", ["light", "vehicle_car", "target_position", "info_notnull"].map(String::from).to_vec()),
    ]
}

/// Where an entity of `class` goes when added at `hit`, a point of a
/// surface facing `normal`: standing on a floor (its box's bottom on
/// it), else its box just off the wall or ceiling; on the grid.
pub fn place(class: &str, hit: Vec3, normal: Vec3) -> Vec3 {
    let (mins, maxs) = class_box(class);
    let off = if normal.z > 0.5 {
        Vec3::Z * (-mins.z + 1.0)
    } else if normal.z < -0.5 {
        -Vec3::Z * (maxs.z + 1.0)
    } else {
        normal * (maxs.x.max(maxs.y) + 1.0)
    };
    let p = hit + off;
    // On the grid across the surface, not into it.
    Vec3::new(if normal.x.abs() > 0.5 { p.x.round() } else { snap(p).x }, if normal.y.abs() > 0.5 { p.y.round() } else { snap(p).y }, if normal.z.abs() > 0.5 { p.z.round() } else { snap(p).z })
}

/// The point entities of a `.map` text: those with an origin and no
/// brushes.
pub fn points(text: &str) -> Vec<Point> {
    mapfile::entity_spans(text)
        .into_iter()
        .enumerate()
        .filter(|(i, e)| *i > 0 && !e.brushes)
        .filter_map(|(index, e)| {
            let o: Vec<f32> = e.get("origin")?.split_whitespace().filter_map(|v| v.parse().ok()).collect();
            let origin = Vec3::new(*o.first()?, *o.get(1)?, *o.get(2)?);
            let classname = e.get("classname").unwrap_or("").to_string();
            let (mins, maxs) = class_box(&classname);
            Some(Point { index, angle: e.get("angle").and_then(|a| a.parse().ok()).unwrap_or(0.0), classname, origin, mins, maxs })
        })
        .collect()
}

/// Where a ray from `eye` along `dir` (a unit vector) enters the box
/// `mins`..`maxs`, as a distance; `None` when it misses or the box is
/// behind.
pub fn ray_box(eye: Vec3, dir: Vec3, mins: Vec3, maxs: Vec3) -> Option<f32> {
    let (mut near, mut far) = (0.0f32, f32::MAX);
    for k in 0..3 {
        if dir[k].abs() < 1e-8 {
            if eye[k] < mins[k] || eye[k] > maxs[k] {
                return None;
            }
            continue;
        }
        let (a, b) = ((mins[k] - eye[k]) / dir[k], (maxs[k] - eye[k]) / dir[k]);
        near = near.max(a.min(b));
        far = far.min(a.max(b));
    }
    (near <= far).then_some(near)
}

/// `v` on the grid.
pub fn snap(v: Vec3) -> Vec3 {
    (v / GRID).round() * GRID
}

/// A whole number when it is one, else two decimals at most: how the
/// editor writes numbers.
fn number(x: f32) -> String {
    let r = (x * 100.0).round() / 100.0;
    if r.fract() == 0.0 { format!("{}", r as i64) } else { format!("{r}") }
}

/// The editor's state on one `.map`.
pub struct Editor {
    pub path: PathBuf,
    /// The file's text as last read or written.
    pub text: String,
    pub points: Vec<Point>,
    /// The entity selected, by its number in the file.
    pub selected: Option<usize>,
    /// Moving the selection with the view: its distance from the eye.
    pub grab: Option<f32>,
    /// Texts before each change, the last last.
    undo: Vec<String>,
}

impl Editor {
    /// The editor on the `.map` at `path`. Errors: the file does not read.
    pub fn open(path: PathBuf) -> std::io::Result<Self> {
        let text = std::fs::read_to_string(&path)?;
        Ok(Self { path, points: points(&text), text, selected: None, grab: None, undo: Vec::new() })
    }

    pub fn selection(&self) -> Option<&Point> {
        self.points.iter().find(|p| Some(p.index) == self.selected)
    }

    fn selection_mut(&mut self) -> Option<&mut Point> {
        let s = self.selected;
        self.points.iter_mut().find(|p| Some(p.index) == s)
    }

    /// Select the nearest entity the view's ray hits, else the one
    /// nearest the crosshair within [`PICK_CONE`] (none when there is
    /// none); a grab ends where it is.
    pub fn pick(&mut self, eye: Vec3, dir: Vec3) {
        self.grab = None;
        let hit = self
            .points
            .iter()
            .filter_map(|p| Some((ray_box(eye, dir, p.origin + p.mins, p.origin + p.maxs)?, p.index)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, i)| i);
        let cone = PICK_CONE.to_radians().cos();
        let near = || {
            self.points
                .iter()
                .filter_map(|p| {
                    let to = (p.origin + (p.mins + p.maxs) / 2.0 - eye).normalize_or_zero();
                    let c = to.dot(dir);
                    (c >= cone).then_some((c, p.index))
                })
                .max_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, i)| i)
        };
        self.selected = hit.or_else(near);
    }

    /// Start moving the selection with the view, at its distance; or end
    /// it. Returns whether the file must be written (a move ended).
    pub fn toggle_grab(&mut self, eye: Vec3) -> bool {
        if self.grab.take().is_some() {
            return true;
        }
        let Some(p) = self.selection() else { return false };
        self.grab = Some((p.origin - eye).length().max(64.0));
        self.undo_point();
        false
    }

    /// While grabbed, the selection follows the view, on the grid.
    pub fn follow(&mut self, eye: Vec3, dir: Vec3) {
        let Some(distance) = self.grab else { return };
        if let Some(p) = self.selection_mut() {
            p.origin = snap(eye + dir * distance);
        }
    }

    /// Move the selection by `delta` (on the grid).
    pub fn nudge(&mut self, delta: Vec3) -> bool {
        self.undo_point();
        let Some(p) = self.selection_mut() else { return false };
        p.origin = snap(p.origin + delta);
        true
    }

    /// Turn the selection by `degrees` about the vertical.
    pub fn turn(&mut self, degrees: f32) -> bool {
        self.undo_point();
        let Some(p) = self.selection_mut() else { return false };
        p.angle = (p.angle + degrees).rem_euclid(360.0);
        true
    }

    /// Write the selection's origin and angle into the text and the
    /// file. Errors: the file cannot be written.
    pub fn write_selection(&mut self) -> std::io::Result<()> {
        let Some(p) = self.selection().cloned() else { return Ok(()) };
        let origin = format!("{} {} {}", number(p.origin.x), number(p.origin.y), number(p.origin.z));
        let mut text = mapfile::set_key(&self.text, p.index, "origin", Some(&origin)).unwrap_or_else(|| self.text.clone());
        let had_angle = mapfile::entity_spans(&text).get(p.index).is_some_and(|e| e.get("angle").is_some());
        if had_angle || p.angle != 0.0 {
            text = mapfile::set_key(&text, p.index, "angle", Some(&number(p.angle))).unwrap_or(text);
        }
        self.save(text)
    }

    /// The selection's keys, in the file's order.
    pub fn keys(&self) -> Vec<(String, String)> {
        let Some(index) = self.selected else { return Vec::new() };
        mapfile::entity_spans(&self.text).into_iter().nth(index).map(|e| e.keys).unwrap_or_default()
    }

    /// Give the selection exactly `keys`: those it has and `keys` lacks
    /// go, the others are set (an empty key is skipped).
    pub fn set_keys(&mut self, keys: &[(String, String)]) -> std::io::Result<()> {
        let Some(index) = self.selected else { return Ok(()) };
        let mut text = self.text.clone();
        for (k, _) in self.keys() {
            if !keys.iter().any(|(n, _)| n.eq_ignore_ascii_case(&k)) {
                text = mapfile::set_key(&text, index, &k, None).unwrap_or(text);
            }
        }
        for (k, v) in keys.iter().filter(|(k, _)| !k.trim().is_empty()) {
            text = mapfile::set_key(&text, index, k.trim(), Some(v)).unwrap_or(text);
        }
        if text == self.text {
            return Ok(());
        }
        self.undo_point();
        self.save(text)
    }

    /// Add an entity of `class` at `origin`, and select it.
    pub fn add(&mut self, class: &str, origin: Vec3) -> std::io::Result<()> {
        let mut keys = vec![("classname".to_string(), class.to_string()), ("origin".to_string(), format!("{} {} {}", number(origin.x), number(origin.y), number(origin.z)))];
        if class == "light" {
            keys.push(("light".into(), "300".into()));
        }
        let (text, index) = mapfile::insert_entity(&self.text, &keys);
        self.undo_point();
        self.save(text)?;
        self.selected = Some(index);
        Ok(())
    }

    /// Delete the selection.
    pub fn delete(&mut self) -> std::io::Result<()> {
        let Some(index) = self.selected.take() else { return Ok(()) };
        self.grab = None;
        let Some(text) = mapfile::remove_entity(&self.text, index) else { return Ok(()) };
        self.undo_point();
        self.save(text)
    }

    /// Copy the selection, [`COPY_OFFSET`] along x, and select the copy.
    pub fn duplicate(&mut self) -> std::io::Result<()> {
        let Some(p) = self.selection().cloned() else { return Ok(()) };
        let Some(e) = mapfile::entity_spans(&self.text).into_iter().nth(p.index) else { return Ok(()) };
        let o = p.origin + Vec3::X * COPY_OFFSET;
        let keys: Vec<(String, String)> = e
            .keys
            .iter()
            .map(|(k, v)| if k.eq_ignore_ascii_case("origin") { (k.clone(), format!("{} {} {}", number(o.x), number(o.y), number(o.z))) } else { (k.clone(), v.clone()) })
            .collect();
        let (text, index) = mapfile::insert_entity(&self.text, &keys);
        self.undo_point();
        self.save(text)?;
        self.selected = Some(index);
        Ok(())
    }

    /// Put the text back as it was before the last change.
    pub fn undo(&mut self) -> std::io::Result<()> {
        let Some(text) = self.undo.pop() else { return Ok(()) };
        self.grab = None;
        let undo = std::mem::take(&mut self.undo);
        self.save(text)?;
        self.undo = undo;
        Ok(())
    }

    fn undo_point(&mut self) {
        if self.undo.last() != Some(&self.text) {
            self.undo.push(self.text.clone());
            if self.undo.len() > UNDO {
                self.undo.remove(0);
            }
        }
    }

    fn save(&mut self, text: String) -> std::io::Result<()> {
        // Written beside, then renamed: live mode never reads half a file.
        let part = self.path.with_extension("map.part");
        std::fs::write(&part, &text)?;
        std::fs::rename(&part, &self.path)?;
        self.points = points(&text);
        self.text = text;
        Ok(())
    }
}

/// The twelve edges of the box `mins`..`maxs`.
pub fn box_edges(mins: Vec3, maxs: Vec3) -> [(Vec3, Vec3); 12] {
    let c = |x: bool, y: bool, z: bool| Vec3::new(if x { maxs.x } else { mins.x }, if y { maxs.y } else { mins.y }, if z { maxs.z } else { mins.z });
    [
        (c(false, false, false), c(true, false, false)),
        (c(false, true, false), c(true, true, false)),
        (c(false, false, true), c(true, false, true)),
        (c(false, true, true), c(true, true, true)),
        (c(false, false, false), c(false, true, false)),
        (c(true, false, false), c(true, true, false)),
        (c(false, false, true), c(false, true, true)),
        (c(true, false, true), c(true, true, true)),
        (c(false, false, false), c(false, false, true)),
        (c(true, false, false), c(true, false, true)),
        (c(false, true, false), c(false, true, true)),
        (c(true, true, false), c(true, true, true)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAP: &str = "{\n\"classname\" \"worldspawn\"\n{\n( 0 0 0 ) ( 1 0 0 ) ( 0 1 0 ) a 0 0 0 1 1 0 0 0\n}\n}\n\
{\n\"classname\" \"info_player_deathmatch\"\n\"origin\" \"0 0 24\"\n}\n\
{\n\"classname\" \"item_health_mega\"\n\"origin\" \"200 0 0\"\n\"angle\" \"90\"\n}\n\
{\n\"classname\" \"func_door\"\n\"origin\" \"0 0 0\"\n{\n( 0 0 0 ) ( 1 0 0 ) ( 0 1 0 ) a 0 0 0 1 1 0 0 0\n}\n}\n";

    #[test]
    fn point_entities_are_listed_and_picked() {
        let p = points(MAP);
        // Not the worldspawn, not the door (a brush entity).
        assert_eq!(p.len(), 2);
        assert_eq!((p[0].index, p[1].index), (1, 2));
        assert_eq!(p[1].angle, 90.0);
        // A ray along x from far back hits the spawn first; one aimed
        // above both misses.
        assert_eq!(ray_box(Vec3::new(-100.0, 0.0, 24.0), Vec3::X, Vec3::splat(-1.0), Vec3::splat(1.0)), None);
        assert_eq!(ray_box(Vec3::new(-100.0, 0.0, 0.0), Vec3::X, Vec3::splat(-1.0), Vec3::splat(1.0)), Some(99.0));
        assert_eq!(ray_box(Vec3::new(100.0, 0.0, 0.0), Vec3::X, Vec3::splat(-1.0), Vec3::splat(1.0)), None);
    }

    #[test]
    fn new_entities_stand_on_what_is_aimed_at() {
        // On a floor at z 0: a spawn's box bottom (-24) on it.
        assert_eq!(place("info_player_deathmatch", Vec3::new(13.0, 3.0, 0.0), Vec3::Z), Vec3::new(16.0, 0.0, 25.0));
        // On a wall facing +x: its box off the wall.
        assert_eq!(place("item_health_mega", Vec3::new(100.0, 3.0, 40.0), Vec3::X), Vec3::new(117.0, 0.0, 40.0));
        assert!(palette().iter().any(|(_, c)| c.iter().any(|c| c == "weapon_nex")));
    }

    #[test]
    fn changes_go_into_the_file_and_undo() {
        let dir = std::env::temp_dir().join(format!("rexuiz-editor-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test.map");
        std::fs::write(&path, MAP).unwrap();
        let mut e = Editor::open(path.clone()).unwrap();
        e.pick(Vec3::new(-300.0, 0.0, 16.0), Vec3::X);
        assert_eq!(e.selected, Some(1));
        // A little off the box: still picked, the nearest to the aim.
        e.pick(Vec3::new(-300.0, 0.0, 16.0), Vec3::new(1.0, 0.04, 0.0).normalize());
        assert_eq!(e.selected, Some(1));
        e.pick(Vec3::new(-300.0, 0.0, 16.0), Vec3::new(1.0, 0.5, 0.0).normalize());
        assert_eq!(e.selected, None);
        e.pick(Vec3::new(-300.0, 0.0, 16.0), Vec3::X);
        // Grabbed and carried along the view: on the grid.
        assert!(!e.toggle_grab(Vec3::new(-300.0, 0.0, 16.0)));
        e.follow(Vec3::new(-300.0, 0.0, 16.0), Vec3::new(0.0, 1.0, 0.0));
        assert_eq!(e.selection().unwrap().origin, Vec3::new(-304.0, 304.0, 16.0));
        assert!(e.toggle_grab(Vec3::ZERO));
        e.write_selection().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"origin\" \"-304 304 16\""), "{text}");
        // A spawn without an angle gets one when turned.
        assert!(e.turn(-TURN));
        e.write_selection().unwrap();
        assert_eq!(points(&std::fs::read_to_string(&path).unwrap())[0].angle, 345.0);
        // Copied, deleted, undone back to the start.
        e.duplicate().unwrap();
        assert_eq!(e.selected, Some(4));
        assert_eq!(e.points.len(), 3);
        e.delete().unwrap();
        assert_eq!(e.points.len(), 2);
        // Keys set and removed; an entity added.
        e.selected = Some(2);
        let mut keys = e.keys();
        keys.retain(|(k, _)| k != "angle");
        keys.push(("spawnflags".into(), "1".into()));
        e.set_keys(&keys).unwrap();
        assert_eq!(e.keys(), vec![("spawnflags".to_string(), "1".to_string()), ("classname".into(), "item_health_mega".into()), ("origin".into(), "200 0 0".into())]);
        e.add("light", Vec3::new(1.0, 2.0, 3.0)).unwrap();
        assert_eq!(e.keys()[2], ("light".to_string(), "300".to_string()));
        for _ in 0..6 {
            e.undo().unwrap();
        }
        assert_eq!(std::fs::read_to_string(&path).unwrap(), MAP);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
