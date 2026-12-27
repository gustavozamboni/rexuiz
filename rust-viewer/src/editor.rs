//! The map editor of realtime mode: on a map opened from its `.map`
//! source, flying, the point entities (spawns, items, weapons, lights,
//! cars...) are picked with the crosshair and moved, turned, copied and
//! deleted; each change goes into the `.map` text in memory
//! ([`rexuiz_assets::mapfile::set_key`] and the others: only the keys
//! changed, the rest as it was), the viewer builds the map again from it
//! in place, and Save writes it into the file ([`Editor::write`]).
//! Brushes are picked by the side aimed at, moved, carried, turned,
//! copied, deleted, resized by that side, retextured, and boxes added.
//!
//! The computations (picking, moving on the grid) are here and tested;
//! the keys, the drawing and the file are the viewer's
//! ([`crate::App`]).

use glam::Vec3;
use rexuiz_assets::mapfile;
use std::path::PathBuf;

/// Whether the view goes to what changes in the file (V toggles it).
pub static FOLLOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
/// A change larger than this (its box's diagonal, units) is not flown
/// to: the map written again whole.
pub const FOLLOW_REACH: f32 = 4096.0;
/// Seconds the view takes to get there.
pub const FOLLOW_TIME: f32 = 0.8;

/// Where the view goes to see the box `lo`..`hi` from `eye`: from its
/// side toward `eye`, 30 degrees above, far enough for all of it; the
/// place, yaw and pitch (radians, positive up).
pub fn view_of(lo: Vec3, hi: Vec3, eye: Vec3) -> (Vec3, f32, f32) {
    let centre = (lo + hi) / 2.0;
    let flat = Vec3::new(centre.x - eye.x, centre.y - eye.y, 0.0);
    let flat = if flat.length() < 1.0 { Vec3::X } else { flat.normalize() };
    let pitch = -30f32.to_radians();
    let dir = Vec3::new(flat.x * pitch.cos(), flat.y * pitch.cos(), pitch.sin());
    let distance = (hi - lo).length() * 0.9 + 160.0;
    (centre - dir * distance, flat.y.atan2(flat.x), pitch)
}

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

use mapfile::number;

/// What the editor has selected.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Selected {
    /// A point entity, by its number in the file (the worldspawn 0).
    Point(usize),
    /// A brush, by its number among the file's brushes
    /// ([`mapfile::brush_spans`]), and the side aimed at when it was
    /// picked: the one [`Editor::resize`] moves.
    Brush { brush: usize, side: Option<usize> },
}

/// The textures a brush can take: each `textures/SET/NAME` picture and
/// each shader named so, by name without `textures/` and the picture
/// that shows it (a shader's first image), sorted; `common/` ones too.
pub fn texture_list(vfs: &rexuiz_assets::vfs::Vfs, shaders: &rexuiz_assets::ShaderLibrary) -> Vec<(String, String)> {
    let mut list = std::collections::BTreeMap::new();
    for path in vfs.search("textures/*/*", true).unwrap_or_default() {
        let Some((stem, ext)) = path.rsplit_once('.') else { continue };
        if ["jpg", "tga", "png", "dds"].contains(&ext.to_ascii_lowercase().as_str())
            && let Some(name) = stem.strip_prefix("textures/")
        {
            list.entry(name.to_ascii_lowercase()).or_insert((name.to_string(), stem.to_string()));
        }
    }
    for shader in shaders.iter() {
        let Some(name) = shader.name.strip_prefix("textures/") else { continue };
        if name.contains('/') && !shader.sky {
            let image = shader.image.as_deref().map_or(shader.name.clone(), |i| i.rsplit_once('.').map_or(i, |(stem, _)| stem).to_string());
            list.insert(name.to_ascii_lowercase(), (name.to_string(), image));
        }
    }
    list.into_values().collect()
}

/// A new box brush's size, each way.
pub const NEW_BOX: f32 = 64.0;

/// The editor's state on one `.map`.
pub struct Editor {
    pub path: PathBuf,
    /// The file's text as last read or written.
    pub text: String,
    pub points: Vec<Point>,
    pub brushes: Vec<mapfile::BrushSpan>,
    pub selected: Option<Selected>,
    /// Moving the selection with the view: its distance from the eye.
    pub grab: Option<f32>,
    /// A brush's move not written yet (carried, nudged), and its centre
    /// when the carrying started.
    carry: Vec3,
    carry_from: Vec3,
    /// The texture of the last brush side picked or given: a new box's.
    texture: Option<String>,
    /// What [`texture_list`] found, for the panel (set by the viewer).
    pub textures: Vec<(String, String)>,
    /// Texts before each change, the last last.
    undo: Vec<String>,
    /// The text as the file has it (last read or written).
    saved: String,
    /// The text differs from the file's: Save ([`Editor::write`]) to
    /// keep it.
    pub dirty: bool,
    /// The text changed since the view last took it: the viewer builds
    /// the map again from it, in place.
    pub changed: bool,
}

impl Editor {
    /// The editor on the `.map` at `path`. Errors: the file does not read.
    pub fn open(path: PathBuf) -> std::io::Result<Self> {
        let text = std::fs::read_to_string(&path)?;
        Ok(Self { path, points: points(&text), brushes: mapfile::brush_spans(&text), saved: text.clone(), text, selected: None, grab: None, carry: Vec3::ZERO, carry_from: Vec3::ZERO, texture: None, textures: Vec::new(), undo: Vec::new(), dirty: false, changed: false })
    }

    /// The point entity selected.
    pub fn selection(&self) -> Option<&Point> {
        let Some(Selected::Point(i)) = self.selected else { return None };
        self.points.iter().find(|p| p.index == i)
    }

    fn selection_mut(&mut self) -> Option<&mut Point> {
        let Some(Selected::Point(i)) = self.selected else { return None };
        self.points.iter_mut().find(|p| p.index == i)
    }

    /// The brush selected, its side aimed at, and its move not written
    /// yet.
    pub fn brush(&self) -> Option<(&mapfile::BrushSpan, Option<usize>, Vec3)> {
        let Some(Selected::Brush { brush, side }) = self.selected else { return None };
        Some((self.brushes.get(brush)?, side, self.carry))
    }

    /// The entity the selection is or belongs to (a brush's: the
    /// worldspawn, a door...).
    pub fn entity(&self) -> Option<usize> {
        match self.selected? {
            Selected::Point(i) => Some(i),
            Selected::Brush { brush, .. } => Some(self.brushes.get(brush)?.entity),
        }
    }

    /// Keep a selection given back after a reload when it still is one.
    pub fn select(&mut self, selected: Option<Selected>) {
        self.selected = selected.filter(|s| match *s {
            Selected::Point(i) => self.points.iter().any(|p| p.index == i),
            Selected::Brush { brush, side } => self.brushes.get(brush).is_some_and(|b| side.is_none_or(|k| k < b.sides.len())),
        });
    }

    /// Select what the view aims at ([`Editor::aim`]); a grab ends where
    /// it is.
    pub fn pick(&mut self, eye: Vec3, dir: Vec3) {
        self.grab = None;
        self.carry = Vec3::ZERO;
        self.selected = self.aim(eye, dir);
        if let Some((b, Some(side), _)) = self.brush() {
            self.texture = Some(b.sides[side].texture.clone());
        }
    }

    /// What the view's ray meets first: an entity's box or a brush (by
    /// the side it enters), else the entity nearest the crosshair within
    /// [`PICK_CONE`] when nothing is before it; `None` when there is
    /// nothing. What a click would select, shown before it.
    pub fn aim(&self, eye: Vec3, dir: Vec3) -> Option<Selected> {
        let point = self
            .points
            .iter()
            .filter_map(|p| Some((ray_box(eye, dir, p.origin + p.mins, p.origin + p.maxs)?, p.index)))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        // Not the brush the eye is in.
        let brush = self
            .brushes
            .iter()
            .enumerate()
            .filter_map(|(i, b)| b.ray(eye.into(), dir.into()).filter(|(t, _)| *t > 0.0).map(|(t, side)| (t, i, side)))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let wall = brush.map_or(f32::MAX, |b| b.0);
        let cone = PICK_CONE.to_radians().cos();
        let near = || {
            self.points
                .iter()
                .filter_map(|p| {
                    let to = p.origin + (p.mins + p.maxs) / 2.0 - eye;
                    let c = to.normalize_or_zero().dot(dir);
                    (c >= cone && to.length() < wall).then_some((c, p.index))
                })
                .max_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, i)| i)
        };
        match (point, brush) {
            (Some((t, i)), _) if t <= wall => Some(Selected::Point(i)),
            _ => near().map(Selected::Point).or(brush.map(|(_, brush, side)| Selected::Brush { brush, side: Some(side) })),
        }
    }

    /// A brush's centre: its corners' average.
    fn centre(brush: &mapfile::BrushSpan) -> Vec3 {
        let corners: Vec<Vec3> = brush.polygons().into_iter().flatten().flat_map(|(_, w)| w).map(Vec3::from).collect();
        corners.iter().sum::<Vec3>() / corners.len().max(1) as f32
    }

    /// Start moving the selection with the view, at its distance; or end
    /// it. Returns whether the file must be written (a move ended).
    pub fn toggle_grab(&mut self, eye: Vec3) -> bool {
        if self.grab.take().is_some() {
            return true;
        }
        let at = if let Some(p) = self.selection() {
            p.origin
        } else if let Some((b, ..)) = self.brush() {
            let c = Self::centre(b);
            self.carry_from = c;
            self.carry = Vec3::ZERO;
            c
        } else {
            return false;
        };
        self.grab = Some((at - eye).length().max(64.0));
        self.undo_point();
        false
    }

    /// While grabbed, the selection follows the view, on the grid (a
    /// brush moves by whole grid steps).
    pub fn follow(&mut self, eye: Vec3, dir: Vec3) {
        let Some(distance) = self.grab else { return };
        let to = eye + dir * distance;
        if let Some(p) = self.selection_mut() {
            p.origin = snap(to);
        } else if self.brush().is_some() {
            self.carry = snap(to - self.carry_from);
        }
    }

    /// Move the selection by `delta` (an entity onto the grid).
    pub fn nudge(&mut self, delta: Vec3) -> bool {
        self.undo_point();
        if self.brush().is_some() {
            self.carry += delta;
            return true;
        }
        let Some(p) = self.selection_mut() else { return false };
        p.origin = snap(p.origin + delta);
        true
    }

    /// Turn the selected entity by `degrees` about the vertical (brushes
    /// do not turn).
    pub fn turn(&mut self, degrees: f32) -> bool {
        self.undo_point();
        let Some(p) = self.selection_mut() else { return false };
        p.angle = (p.angle + degrees).rem_euclid(360.0);
        true
    }

    /// Turn the selected brush `quarters` quarter turns (counter-clockwise
    /// seen from above) about the vertical through the middle of its box,
    /// its textures with it; not while it is carried. Whether there was
    /// one to turn. The middle stays where it is, so turning back gives
    /// the brush as it was; a brush of an odd number of grid steps one
    /// way ends half a step off the grid.
    pub fn turn_brush(&mut self, quarters: i32) -> std::io::Result<bool> {
        let Some((b, _, _)) = self.brush() else { return Ok(false) };
        if self.grab.is_some() {
            return Ok(true);
        }
        let corners = b.polygons().into_iter().flatten().flat_map(|(_, w)| w).map(Vec3::from);
        let (lo, hi) = corners.fold((Vec3::MAX, Vec3::MIN), |(lo, hi), c| (lo.min(c), hi.max(c)));
        let text = mapfile::turn_brush(&self.text, b, ((lo + hi) / 2.0).into(), quarters);
        self.undo_point();
        self.set_text(text)?;
        Ok(true)
    }

    /// Write the selection's move into the text and the file: an
    /// entity's origin and angle, a brush's points. Errors: the file
    /// cannot be written.
    pub fn write_selection(&mut self) -> std::io::Result<()> {
        if let Some((b, _, carry)) = self.brush() {
            if carry == Vec3::ZERO {
                return Ok(());
            }
            let text = mapfile::move_brush(&self.text, b, &|_| carry.into());
            self.carry = Vec3::ZERO;
            return self.set_text(text);
        }
        let Some(p) = self.selection().cloned() else { return Ok(()) };
        let origin = format!("{} {} {}", number(p.origin.x), number(p.origin.y), number(p.origin.z));
        let mut text = mapfile::set_key(&self.text, p.index, "origin", Some(&origin)).unwrap_or_else(|| self.text.clone());
        let had_angle = mapfile::entity_spans(&text).get(p.index).is_some_and(|e| e.get("angle").is_some());
        if had_angle || p.angle != 0.0 {
            text = mapfile::set_key(&text, p.index, "angle", Some(&number(p.angle))).unwrap_or(text);
        }
        self.set_text(text)
    }

    /// Push the selected brush's aimed side out (`units` > 0) or in
    /// along its normal; refused (false) when the brush would vanish.
    pub fn resize(&mut self, units: f32) -> std::io::Result<bool> {
        let Some((b, Some(side), _)) = self.brush() else { return Ok(false) };
        let Some((n, _)) = b.polygons().get(side).cloned().flatten() else { return Ok(false) };
        let d: [f32; 3] = (Vec3::from(n) * units).into();
        let text = mapfile::move_brush(&self.text, b, &|k| if k == side { d } else { [0.0; 3] });
        // Every side still on the brush, and its side too.
        let index = self.brushes.iter().position(|x| x.range == b.range);
        let after = mapfile::brush_spans(&text);
        let whole = index.and_then(|i| after.get(i)).is_some_and(|b| b.polygons().iter().filter(|p| p.is_some()).count() >= 4 && b.polygons()[side].is_some());
        if !whole {
            return Ok(false);
        }
        self.undo_point();
        self.set_text(text)?;
        Ok(true)
    }

    /// The keys of the selection's entity, in the file's order.
    pub fn keys(&self) -> Vec<(String, String)> {
        let Some(index) = self.entity() else { return Vec::new() };
        mapfile::entity_spans(&self.text).into_iter().nth(index).map(|e| e.keys).unwrap_or_default()
    }

    /// Give the selection's entity exactly `keys`: those it has and
    /// `keys` lacks go, the others are set (an empty key is skipped).
    pub fn set_keys(&mut self, keys: &[(String, String)]) -> std::io::Result<()> {
        let Some(index) = self.entity() else { return Ok(()) };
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
        self.set_text(text)
    }

    /// Add an entity of `class` at `origin`, and select it.
    pub fn add(&mut self, class: &str, origin: Vec3) -> std::io::Result<()> {
        let mut keys = vec![("classname".to_string(), class.to_string()), ("origin".to_string(), format!("{} {} {}", number(origin.x), number(origin.y), number(origin.z)))];
        if class == "light" {
            keys.push(("light".into(), "300".into()));
        }
        let (text, index) = mapfile::insert_entity(&self.text, &keys);
        self.undo_point();
        self.set_text(text)?;
        self.selected = Some(Selected::Point(index));
        Ok(())
    }

    /// The texture a new box gets: the last one picked, else the
    /// world's most used (not a `common/` one), else `common/caulk`.
    pub fn box_texture(&self) -> String {
        if let Some(t) = &self.texture {
            return t.clone();
        }
        let mut count = std::collections::HashMap::<&str, usize>::new();
        for side in self.brushes.iter().flat_map(|b| &b.sides) {
            if !side.texture.starts_with("common/") {
                *count.entry(&side.texture).or_default() += 1;
            }
        }
        count.into_iter().max_by_key(|(t, n)| (*n, std::cmp::Reverse(*t))).map_or("common/caulk".into(), |(t, _)| t.to_string())
    }

    /// Add a [`NEW_BOX`] box brush to the world at `hit`, a point of a
    /// surface facing `normal`: on a floor, under a ceiling or against a
    /// wall, on the grid; select it, aimed at its top.
    pub fn add_box(&mut self, hit: Vec3, normal: Vec3) -> std::io::Result<()> {
        let half = Vec3::splat(NEW_BOX / 2.0);
        let axis = normal.abs().max_element();
        // Its centre half a box off the surface, on the grid across it.
        let mut c = snap(hit);
        for k in 0..3 {
            if normal[k].abs() == axis && axis > 0.5 {
                c[k] = hit[k].round() + normal[k].signum() * half[k];
            }
        }
        let text = mapfile::insert_brush(&self.text, 0, &mapfile::box_brush((c - half).into(), (c + half).into(), &self.box_texture())).unwrap_or_else(|| self.text.clone());
        self.undo_point();
        self.set_text(text)?;
        // The world's last brush.
        let brush = self.brushes.iter().rposition(|b| b.entity == 0);
        self.selected = brush.map(|brush| Selected::Brush { brush, side: Some(0) });
        Ok(())
    }

    /// Give the selected brush's aimed side `texture` (every side when
    /// `whole`); it becomes a new box's too.
    pub fn set_texture(&mut self, texture: &str, whole: bool) -> std::io::Result<()> {
        self.texture = Some(texture.to_string());
        let Some((b, side, _)) = self.brush() else { return Ok(()) };
        let sides: Vec<usize> = if whole { (0..b.sides.len()).collect() } else { side.into_iter().collect() };
        let text = mapfile::retexture(&self.text, b, &sides, texture);
        if text == self.text {
            return Ok(());
        }
        self.undo_point();
        self.set_text(text)
    }

    /// Delete the selection: an entity, or a brush (with its entity
    /// when it was that entity's only one, not the world's).
    pub fn delete(&mut self) -> std::io::Result<()> {
        self.grab = None;
        self.carry = Vec3::ZERO;
        let text = match self.selected.take() {
            Some(Selected::Point(index)) => mapfile::remove_entity(&self.text, index),
            Some(Selected::Brush { brush, .. }) => self.brushes.get(brush).map(|b| {
                let alone = b.entity != 0 && self.brushes.iter().filter(|x| x.entity == b.entity).count() == 1;
                if alone { mapfile::remove_entity(&self.text, b.entity).unwrap_or_else(|| self.text.clone()) } else { mapfile::remove_brush(&self.text, b) }
            }),
            None => None,
        };
        let Some(text) = text else { return Ok(()) };
        self.undo_point();
        self.set_text(text)
    }

    /// Copy the selection, [`COPY_OFFSET`] along x, and select the copy
    /// (a brush's copy in the same entity, right after it).
    pub fn duplicate(&mut self) -> std::io::Result<()> {
        if let Some((b, side, _)) = self.brush() {
            let copy = mapfile::moved_brush(&self.text, b, &|_| [COPY_OFFSET, 0.0, 0.0]);
            let text = format!("{}{copy}{}", &self.text[..b.range.end], &self.text[b.range.end..]);
            let Some(Selected::Brush { brush, .. }) = self.selected else { return Ok(()) };
            self.undo_point();
            self.set_text(text)?;
            self.selected = Some(Selected::Brush { brush: brush + 1, side });
            return Ok(());
        }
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
        self.set_text(text)?;
        self.selected = Some(Selected::Point(index));
        Ok(())
    }

    /// Put the text back as it was before the last change.
    pub fn undo(&mut self) -> std::io::Result<()> {
        let Some(text) = self.undo.pop() else { return Ok(()) };
        self.grab = None;
        self.carry = Vec3::ZERO;
        let undo = std::mem::take(&mut self.undo);
        self.set_text(text)?;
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

    /// Take `text` as the map's: unsaved ([`Editor::dirty`]), to show
    /// ([`Editor::changed`]). Never fails; a `Result` as the file once
    /// was written here.
    fn set_text(&mut self, text: String) -> std::io::Result<()> {
        self.dirty = text != self.saved;
        self.changed = true;
        self.points = points(&text);
        self.brushes = mapfile::brush_spans(&text);
        self.text = text;
        let selected = self.selected;
        self.select(selected);
        Ok(())
    }

    /// Write the text into the `.map` (beside it first, then renamed over
    /// it: a watcher never reads half a file). Errors: the file cannot be
    /// written.
    pub fn write(&mut self) -> std::io::Result<()> {
        let part = self.path.with_extension("map.part");
        std::fs::write(&part, &self.text)?;
        std::fs::rename(&part, &self.path)?;
        self.saved = self.text.clone();
        self.dirty = false;
        Ok(())
    }

    /// Whether `text` (the file read again) is what the editor wrote or
    /// read last: a change made elsewhere when not.
    pub fn is_saved_text(&self, text: &str) -> bool {
        text == self.saved
    }

    /// What to draw of the selection: its edges, those of the aimed
    /// side marked; and what it is (class, size for a brush, place,
    /// angle).
    pub fn outline(&self) -> Option<(Vec<(Vec3, Vec3, bool)>, String)> {
        self.outline_of(self.selected?)
    }

    /// [`Editor::outline`] of `what`, selected or not (only the
    /// selection is carried).
    pub fn outline_of(&self, what: Selected) -> Option<(Vec<(Vec3, Vec3, bool)>, String)> {
        let (b, side, carry) = match what {
            Selected::Point(i) => {
                let p = self.points.iter().find(|p| p.index == i)?;
                let edges = box_edges(p.origin + p.mins, p.origin + p.maxs).iter().map(|(a, b)| (*a, *b, false)).collect();
                return Some((edges, format!("{}  ({}, {}, {})  {}°", p.classname, number(p.origin.x), number(p.origin.y), number(p.origin.z), number(p.angle))));
            }
            Selected::Brush { brush, side } => (self.brushes.get(brush)?, side, if self.selected == Some(what) { self.carry } else { Vec3::ZERO }),
        };
        let mut edges = Vec::new();
        let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
        for (k, polygon) in b.polygons().into_iter().enumerate() {
            let Some((_, w)) = polygon else { continue };
            for (i, a) in w.iter().enumerate() {
                let (a, c) = (Vec3::from(*a) + carry, Vec3::from(w[(i + 1) % w.len()]) + carry);
                edges.push((a, c, Some(k) == side));
                (lo, hi) = (lo.min(a), hi.max(a));
            }
        }
        let class = mapfile::entity_spans(&self.text).get(b.entity).and_then(|e| e.get("classname").map(String::from)).unwrap_or_default();
        let size = hi - lo;
        let texture = side.and_then(|k| b.sides.get(k)).map_or("", |s| s.texture.as_str());
        Some((edges, format!("{class}  {} × {} × {}  ({}, {}, {})  {texture}", number(size.x), number(size.y), number(size.z), number(lo.x), number(lo.y), number(lo.z))))
    }
}

/// The edges of a brush's sides, moved by `offset`.
pub fn brush_edges(b: &mapfile::BrushSpan, offset: Vec3) -> Vec<(Vec3, Vec3)> {
    let mut edges = Vec::new();
    for (_, w) in b.polygons().into_iter().flatten() {
        for (i, a) in w.iter().enumerate() {
            edges.push((Vec3::from(*a) + offset, Vec3::from(w[(i + 1) % w.len()]) + offset));
        }
    }
    edges
}

/// One line of what changed between two texts of a map ([`diff`]):
/// counts, and an entity's class. The viewer words them.
#[derive(Debug, Clone, PartialEq)]
pub enum ChangeItem {
    BrushesAdded(usize),
    BrushesRemoved(usize),
    /// An entity class, and how many.
    Added(String, usize),
    Removed(String, usize),
    /// Moved, turned or with other keys.
    Changed(String, usize),
}

/// What changed between two texts of a map: what to say, what to
/// outline (added or changed: in the new map; removed: where it was),
/// and the box around it all.
#[derive(Debug, Clone, Default)]
pub struct MapChange {
    pub items: Vec<ChangeItem>,
    pub changed_edges: Vec<(Vec3, Vec3)>,
    pub removed_edges: Vec<(Vec3, Vec3)>,
    pub region: Option<(Vec3, Vec3)>,
}

/// At most this many brushes or entities are outlined (a map written
/// again whole outlines nothing past it).
pub const DIFF_OUTLINES: usize = 400;

/// What changed from `old` to `new`: brushes by their text (a moved
/// brush is one removed and one added), entities by their keys (an
/// entity not found as it was, paired with one of its class not found
/// either, changed; the rest added or removed). The worldspawn's keys
/// count as a change of `worldspawn`.
pub fn diff(old: &str, new: &str) -> MapChange {
    use std::collections::HashMap;
    let mut change = MapChange::default();
    let grow = |lo: Vec3, hi: Vec3, change: &mut MapChange| {
        change.region = Some(change.region.map_or((lo, hi), |(a, b)| (a.min(lo), b.max(hi))));
    };
    // Brushes: as many of each text as before.
    let (ob, nb) = (mapfile::brush_spans(old), mapfile::brush_spans(new));
    let mut count: HashMap<&str, i32> = HashMap::new();
    for b in &ob {
        *count.entry(old[b.range.clone()].trim()).or_default() += 1;
    }
    let mut added = Vec::new();
    for b in &nb {
        let c = count.entry(new[b.range.clone()].trim()).or_default();
        if *c > 0 {
            *c -= 1;
        } else {
            added.push(b);
        }
    }
    let mut seen: HashMap<&str, i32> = HashMap::new();
    for b in &nb {
        *seen.entry(new[b.range.clone()].trim()).or_default() += 1;
    }
    let removed: Vec<&mapfile::BrushSpan> = ob
        .iter()
        .filter(|b| {
            let c = seen.entry(old[b.range.clone()].trim()).or_default();
            if *c > 0 {
                *c -= 1;
                false
            } else {
                true
            }
        })
        .collect();
    for (list, edges) in [(&added, false), (&removed, true)] {
        for b in list.iter().take(DIFF_OUTLINES) {
            let e = brush_edges(b, Vec3::ZERO);
            for (a, c) in &e {
                grow(a.min(*c), a.max(*c), &mut change);
            }
            if edges { change.removed_edges.extend(e) } else { change.changed_edges.extend(e) }
        }
    }
    if !added.is_empty() {
        change.items.push(ChangeItem::BrushesAdded(added.len()));
    }
    if !removed.is_empty() {
        change.items.push(ChangeItem::BrushesRemoved(removed.len()));
    }
    // Entities: by their keys, in order.
    let (oe, ne) = (mapfile::entity_spans(old), mapfile::entity_spans(new));
    let class = |e: &mapfile::EntitySpan| e.get("classname").unwrap_or("").to_string();
    let mut gone: Vec<&mapfile::EntitySpan> = oe.iter().collect();
    let mut fresh = Vec::new();
    for e in &ne {
        match gone.iter().position(|o| o.keys == e.keys) {
            Some(i) => {
                gone.remove(i);
            }
            None => fresh.push(e),
        }
    }
    let point_box = |e: &mapfile::EntitySpan| -> Option<(Vec3, Vec3)> {
        let o: Vec<f32> = e.get("origin")?.split_whitespace().filter_map(|v| v.parse().ok()).collect();
        let origin = Vec3::new(*o.first()?, *o.get(1)?, *o.get(2)?);
        let (mins, maxs) = class_box(e.get("classname").unwrap_or(""));
        (!e.brushes).then_some((origin + mins, origin + maxs))
    };
    let mut tally: Vec<ChangeItem> = Vec::new();
    let mut note = |item: fn(String, usize) -> ChangeItem, c: String| {
        let probe = item(c.clone(), 0);
        let slot = tally.iter_mut().find(|t| std::mem::discriminant(*t) == std::mem::discriminant(&probe) && matches!(t, ChangeItem::Added(n, _) | ChangeItem::Removed(n, _) | ChangeItem::Changed(n, _) if *n == c));
        match slot {
            Some(ChangeItem::Added(_, n) | ChangeItem::Removed(_, n) | ChangeItem::Changed(_, n)) => *n += 1,
            _ => tally.push(item(c, 1)),
        }
    };
    let mut outlined = 0;
    for e in fresh {
        let c = class(e);
        let paired = gone.iter().position(|o| class(o) == c);
        let item: fn(String, usize) -> ChangeItem = if paired.is_some() { ChangeItem::Changed } else { ChangeItem::Added };
        if let Some(i) = paired {
            // Where it was, too, when it moved.
            if let Some((lo, hi)) = point_box(gone[i]) {
                grow(lo, hi, &mut change);
            }
            gone.remove(i);
        }
        if let Some((lo, hi)) = point_box(e)
            && outlined < DIFF_OUTLINES
        {
            outlined += 1;
            change.changed_edges.extend(box_edges(lo, hi));
            grow(lo, hi, &mut change);
        }
        note(item, c);
    }
    for o in gone {
        if let Some((lo, hi)) = point_box(o)
            && outlined < DIFF_OUTLINES
        {
            outlined += 1;
            change.removed_edges.extend(box_edges(lo, hi));
            grow(lo, hi, &mut change);
        }
        note(ChangeItem::Removed, class(o));
    }
    change.items.extend(tally);
    change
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
{\n\"classname\" \"func_door\"\n{\n( 8 8 8 ) ( 8 8 0 ) ( 8 0 0 ) door 0 0 0 1 1 0 0 0\n( 0 8 8 ) ( 0 0 8 ) ( 0 0 0 ) door 0 0 0 1 1 0 0 0\n( 8 8 8 ) ( 0 8 8 ) ( 0 8 0 ) door 0 0 0 1 1 0 0 0\n( 8 0 8 ) ( 8 0 0 ) ( 0 0 0 ) door 0 0 0 1 1 0 0 0\n( 8 8 8 ) ( 8 0 8 ) ( 0 0 8 ) door 0 0 0 1 1 0 0 0\n( 8 8 0 ) ( 0 8 0 ) ( 0 0 0 ) door 0 0 0 1 1 0 0 0\n}\n}\n";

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
    fn the_view_goes_above_what_changed() {
        let (at, yaw, pitch) = view_of(Vec3::splat(-32.0), Vec3::splat(32.0), Vec3::new(-1000.0, 0.0, 0.0));
        // Toward +x, from 30 degrees above: back and up from the middle.
        assert!(yaw.abs() < 1e-6 && (pitch + 30f32.to_radians()).abs() < 1e-6);
        assert!(at.x < -100.0 && at.z > 50.0 && at.y.abs() < 1e-3);
    }

    #[test]
    fn what_changed_between_two_texts_is_told_and_outlined() {
        let mut new = MAP.replace("\"origin\" \"200 0 0\"", "\"origin\" \"264 0 0\"");
        new.push_str("{\n\"classname\" \"light\"\n\"origin\" \"0 0 64\"\n}\n{\n\"classname\" \"light\"\n\"origin\" \"0 0 96\"\n}\n");
        // The door's brush moved up 8; the spawn gone.
        let door = mapfile::brush_spans(&new)[1].clone();
        let new = mapfile::move_brush(&new, &door, &|_| [0.0, 0.0, 8.0]);
        let spawn = mapfile::entity_spans(&new)[1].range.clone();
        let new = format!("{}{}", &new[..spawn.start], &new[spawn.end..]);
        let c = diff(MAP, &new);
        assert_eq!(
            c.items,
            vec![
                ChangeItem::BrushesAdded(1),
                ChangeItem::BrushesRemoved(1),
                ChangeItem::Changed("item_health_mega".into(), 1),
                ChangeItem::Added("light".into(), 2),
                ChangeItem::Removed("info_player_deathmatch".into(), 1),
            ]
        );
        // The door's brush (six sides of four edges) where it is now and
        // where it was; the item's and the lights' boxes; the spawn's.
        assert_eq!(c.changed_edges.len(), 24 + 12 + 2 * 12);
        assert_eq!(c.removed_edges.len(), 24 + 12);
        let (lo, hi) = c.region.unwrap();
        // From the spawn's feet (z 0) to the top light's box (96 + 8).
        assert_eq!((lo.z, hi.z), (0.0, 104.0));
        assert!(diff(MAP, MAP).items.is_empty());
    }

    #[test]
    fn changes_go_into_the_file_and_undo() {
        let dir = std::env::temp_dir().join(format!("rexuiz-editor-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test.map");
        std::fs::write(&path, MAP).unwrap();
        let mut e = Editor::open(path.clone()).unwrap();
        // Aimed at, shown before the click; then selected.
        assert_eq!(e.aim(Vec3::new(-300.0, 0.0, 16.0), Vec3::X), Some(Selected::Point(1)));
        assert_eq!(e.selected, None);
        e.pick(Vec3::new(-300.0, 0.0, 16.0), Vec3::X);
        assert_eq!(e.selected, Some(Selected::Point(1)));
        // A little off the box: still picked, the nearest to the aim.
        e.pick(Vec3::new(-300.0, 0.0, 16.0), Vec3::new(1.0, 0.04, 0.0).normalize());
        assert_eq!(e.selected, Some(Selected::Point(1)));
        e.pick(Vec3::new(-300.0, 0.0, 16.0), Vec3::new(1.0, 0.5, 0.0).normalize());
        assert_eq!(e.selected, None);
        e.pick(Vec3::new(-300.0, 0.0, 16.0), Vec3::X);
        // Grabbed and carried along the view: on the grid.
        assert!(!e.toggle_grab(Vec3::new(-300.0, 0.0, 16.0)));
        e.follow(Vec3::new(-300.0, 0.0, 16.0), Vec3::new(0.0, 1.0, 0.0));
        assert_eq!(e.selection().unwrap().origin, Vec3::new(-304.0, 304.0, 16.0));
        assert!(e.toggle_grab(Vec3::ZERO));
        e.write_selection().unwrap();
        // In memory only until written.
        assert!(e.dirty && e.changed);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), MAP);
        e.write().unwrap();
        assert!(!e.dirty);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"origin\" \"-304 304 16\""), "{text}");
        // A spawn without an angle gets one when turned.
        assert!(e.turn(-TURN));
        e.write_selection().unwrap();
        assert_eq!(points(&e.text)[0].angle, 345.0);
        // Copied, deleted, undone back to the start.
        e.duplicate().unwrap();
        assert_eq!(e.selected, Some(Selected::Point(4)));
        assert_eq!(e.points.len(), 3);
        e.delete().unwrap();
        assert_eq!(e.points.len(), 2);
        // Keys set and removed; an entity added.
        e.selected = Some(Selected::Point(2));
        let mut keys = e.keys();
        keys.retain(|(k, _)| k != "angle");
        keys.push(("spawnflags".into(), "1".into()));
        e.set_keys(&keys).unwrap();
        assert_eq!(e.keys(), vec![("spawnflags".to_string(), "1".to_string()), ("classname".into(), "item_health_mega".into()), ("origin".into(), "200 0 0".into())]);
        e.add("light", Vec3::new(1.0, 200.0, 3.0)).unwrap();
        assert_eq!(e.keys()[2], ("light".to_string(), "300".to_string()));
        // A brush: the door's, picked by its side facing the eye.
        e.pick(Vec3::new(-300.0, 4.0, 4.0), Vec3::X);
        assert_eq!(e.selected, Some(Selected::Brush { brush: 1, side: Some(1) }));
        assert_eq!(e.keys()[0], ("classname".to_string(), "func_door".to_string()));
        // Pushed out 8 toward the eye, then moved up 16 and copied.
        assert!(e.resize(GRID).unwrap());
        // Turned a quarter and back: as it was.
        let before = e.text.clone();
        assert!(e.turn_brush(1).unwrap());
        assert_ne!(e.text, before);
        assert!(e.turn_brush(-1).unwrap());
        assert_eq!(e.text, before);
        assert!(e.nudge(Vec3::Z * 16.0));
        e.write_selection().unwrap();
        e.duplicate().unwrap();
        assert_eq!(e.brushes.len(), 3);
        let (edges, text) = e.outline().unwrap();
        assert_eq!(edges.iter().filter(|e| e.2).count(), 4);
        assert!(text.starts_with("func_door  16 × 8 × 8  (56, 0, 16)"), "{text}");
        // A box added on the floor (z 0, seen from above): its bottom
        // on it, centred on the grid; deleting it leaves the world.
        e.set_texture("base/wall", false).unwrap();
        assert!(e.outline().unwrap().1.ends_with("base/wall"));
        e.set_texture("base/door", true).unwrap();
        e.add_box(Vec3::new(101.0, 99.0, 0.0), Vec3::Z).unwrap();
        assert_eq!(e.brushes.len(), 4);
        let (_, text) = e.outline().unwrap();
        assert!(text.starts_with("worldspawn  64 × 64 × 64  (72, 64, 0)  base/door"), "{text}");
        e.delete().unwrap();
        assert_eq!(e.brushes.len(), 3);
        for _ in 0..15 {
            e.undo().unwrap();
        }
        assert_eq!(e.text, MAP);
        // Undone back to the written text: still unsaved (the file has
        // the first move); written: the file as it was.
        assert!(e.dirty);
        e.write().unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), MAP);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
