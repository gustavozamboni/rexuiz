//! Model surfaces for the program (`VM_getsurface*` in `prvm_cmds.c`):
//! Rexuiz's warp zones read their trigger brush's faces, to find which
//! DLC they need (`textures/common/warpzone`) and their plane (the sum of
//! their triangles).
//!
//! A surface is a face of the entity's brush model: surface `s` of a
//! submodel `*N` is BSP face `first_face + s` of model `N`, as the
//! engine's `firstmodelsurface`. Its points are placed by the entity's
//! origin, angles and scale (`SV_GetEntityMatrix`); its triangles are
//! indices into its own points. Other models (MD3, skeletal) have no
//! surfaces here: Rexuiz's server code only asks brush entities.

use crate::server::Engine;
use crate::vm::Vm;
use std::sync::Arc;

/// One face's mesh, kept for the calls that follow on the same surface.
#[derive(Debug, Clone)]
pub struct Surface {
    /// The map and BSP face it is.
    pub key: (String, usize),
    /// The shader's name (`texture->name`).
    pub texture: String,
    /// Points, in model space.
    pub points: Arc<Vec<[f32; 3]>>,
    /// Triangles, three indices into `points` each.
    pub triangles: Arc<Vec<u32>>,
}

impl Engine {
    /// `getsurface(getmodel(e), s)`: entity `n`'s surface `s`, or `None`
    /// (no brush model, `s` out of its faces, a face that cannot be read).
    pub fn surface(&mut self, vm: &Vm, n: u32, s: f32) -> Option<Surface> {
        let index = usize::try_from(vm.field_float(n, self.fields.modelindex) as i64).ok().filter(|&i| i >= 1)?;
        let brush = self.models.get(index)?.brush?;
        let world = self.world.as_ref()?;
        let model = world.bsp.models.get(brush)?;
        let s = s as i32;
        if s < 0 || s >= model.face_count {
            return None;
        }
        let face = usize::try_from(model.first_face + s).ok()?;
        let key = (world.name.clone(), face);
        if let Some(c) = self.surface_cache.as_ref().filter(|c| c.key == key) {
            return Some(c.clone());
        }
        let bsp = &world.bsp;
        let (vertices, triangles) = bsp.face_mesh(face)?;
        let texture = usize::try_from(bsp.faces[face].shader).ok().and_then(|i| bsp.shaders.get(i)).map(|s| s.name.clone()).unwrap_or_default();
        let surface = Surface { key, texture, points: Arc::new(vertices.iter().map(|v| v.position).collect()), triangles: Arc::new(triangles) };
        self.surface_cache = Some(surface.clone());
        Some(surface)
    }

    /// The surface built-ins: 434 `getsurfacenumpoints`, 435
    /// `getsurfacepoint`, 437 `getsurfacetexture`, 628
    /// `getsurfacenumtriangles`, 629 `getsurfacetriangle`. No surface:
    /// 0, `'0 0 0'` or the null string, as the engine; a point or
    /// triangle out of range: `'0 0 0'`. A bad entity number is an
    /// error, as `PRVM_G_EDICT`.
    pub fn surface_builtin(&mut self, vm: &mut Vm, number: u32) -> anyhow::Result<()> {
        let n = self.edict(vm, 0)?;
        let surface = self.surface(vm, n, vm.parm_float(1));
        let item = |vm: &Vm| usize::try_from(vm.parm_float(2) as i64).ok();
        match number {
            434 => vm.set_return_float(surface.map_or(0.0, |s| s.points.len() as f32)),
            435 => {
                let point = surface.and_then(|s| item(vm).and_then(|i| s.points.get(i).copied()));
                let out = point.map_or([0.0; 3], |p| {
                    let m = self.placement(vm, n, false);
                    std::array::from_fn(|r| m[r * 4] * p[0] + m[r * 4 + 1] * p[1] + m[r * 4 + 2] * p[2] + m[r * 4 + 3])
                });
                vm.set_return_vector(out);
            }
            437 => match surface {
                Some(s) => vm.set_return_string(s.texture.as_bytes()),
                None => vm.set_return(0),
            },
            628 => vm.set_return_float(surface.map_or(0.0, |s| (s.triangles.len() / 3) as f32)),
            _ => {
                // The engine leaves rotation and scaling out ("FIXME").
                let t = surface.and_then(|s| item(vm).and_then(|i| s.triangles.get(i * 3..i * 3 + 3).map(|t| [t[0] as f32, t[1] as f32, t[2] as f32])));
                vm.set_return_vector(t.unwrap_or([0.0; 3]));
            }
        }
        Ok(())
    }
}
