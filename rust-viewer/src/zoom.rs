//! The view's zoom, as the client QuakeC's `view_fov_calculate`
//! (`1vs1/qcsrc/client/view.qc`) does it: `+zoom` held, or the Nex's
//! secondary fire held (`CSQC_UpdateView`, unless the server takes the
//! secondary as a weapon's own or `cl_nex_secondary_zoom_disable` is set),
//! narrows the view by `cl_zoomfactor` at `cl_zoomspeed`, and the mouse
//! turns slower by `cl_zoomsensitivity`.
//!
//! Defaults (`rexuiz-extra.cfg`): `cl_zoomfactor 5` (1 to 16, else 2.5),
//! `cl_zoomspeed 3.5` (0.5 to 16, else 3.5; negative zooms at once),
//! `cl_zoomsensitivity 0` (0 turns slowest while zoomed, 1 as unzoomed).

/// How far in the view is zoomed: `current` is 1 unzoomed, down to
/// `1 / cl_zoomfactor` (`view_zoom_current`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Zoom {
    pub current: f32,
}

impl Default for Zoom {
    fn default() -> Self {
        Self { current: 1.0 }
    }
}

/// `cl_zoomfactor` as the QuakeC takes it: 2.5 outside 1 to 16.
pub fn factor(cvar: f32) -> f32 {
    if (1.0..=16.0).contains(&cvar) { cvar } else { 2.5 }
}

/// `cl_zoomspeed` as the QuakeC takes it: 3.5 outside 0.5 to 16, a
/// negative value kept (an instant zoom).
pub fn speed(cvar: f32) -> f32 {
    if cvar >= 0.0 && !(0.5..=16.0).contains(&cvar) { 3.5 } else { cvar }
}

impl Zoom {
    /// Move `dt` seconds towards zoomed in when `zooming`, else out, with
    /// the cvars' `factor` and `speed` (already checked by [`factor`] and
    /// [`speed`]). Zooming in grows `1 / current` linearly, zooming out
    /// grows `current` linearly, as in the QuakeC.
    pub fn step(&mut self, zooming: bool, dt: f32, factor: f32, speed: f32) {
        let inverse = 1.0 / factor;
        self.current = if speed < 0.0 {
            if zooming { inverse } else { 1.0 }
        } else if zooming {
            1.0 / (1.0 / self.current + dt * speed * (factor - 1.0)).clamp(1.0, factor)
        } else {
            (self.current + dt * speed * (1.0 - inverse)).clamp(inverse, 1.0)
        };
    }

    /// The vertical field of view (radians) for the `fov` cvar (degrees,
    /// horizontal at 4:3), zoomed: `atan(tan(fov / 2) × 0.75 × current)`
    /// doubled, as the QuakeC's `frustumy`.
    pub fn fov_y(&self, fov: f32) -> f32 {
        2.0 * ((fov.clamp(1.0, 170.0).to_radians() / 2.0).tan() * 0.75 * self.current).atan()
    }

    /// The mouse's turn scale (`setsensitivityscale`):
    /// `current ^ (1 - cl_zoomsensitivity)` below 1, else 1.
    pub fn sensitivity_scale(&self, zoom_sensitivity: f32) -> f32 {
        if zoom_sensitivity < 1.0 { self.current.powf(1.0 - zoom_sensitivity) } else { 1.0 }
    }
}

/// Whether the view zooms (`view_anybutton_zoom`): `+zoom` held, or the
/// Nex is the weapon in hand with its secondary fire held, when the
/// server leaves the secondary to the client (`attack2_allowed`, its
/// init flags without 16) and `cl_nex_secondary_zoom_disable` is 0.
pub fn wanted(zoom_held: bool, weapon: &str, attack2_held: bool, attack2_allowed: bool, nex_zoom_disabled: bool) -> bool {
    zoom_held || (attack2_allowed && !nex_zoom_disabled && weapon == "nex" && attack2_held)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zooms_in_and_out_at_the_cvars_speed() {
        let mut z = Zoom::default();
        // `1 / current` grows by speed × (factor - 1) a second: 3.5 × 4.
        z.step(true, 0.1, 5.0, 3.5);
        assert!((1.0 / z.current - 2.4).abs() < 1e-4);
        z.step(true, 1.0, 5.0, 3.5);
        assert_eq!(z.current, 0.2);
        // Out: `current` grows by speed × (1 - 1 / factor) a second.
        z.step(false, 0.1, 5.0, 3.5);
        assert!((z.current - 0.48).abs() < 1e-4);
        z.step(false, 1.0, 5.0, 3.5);
        assert_eq!(z.current, 1.0);
        // A negative speed zooms at once.
        z.step(true, 0.0, 5.0, -1.0);
        assert_eq!(z.current, 0.2);
    }

    #[test]
    fn the_cvars_fall_back_as_in_the_game() {
        assert_eq!(factor(0.5), 2.5);
        assert_eq!(factor(5.0), 5.0);
        assert_eq!(speed(20.0), 3.5);
        assert_eq!(speed(-1.0), -1.0);
    }

    #[test]
    fn the_view_narrows_and_the_mouse_slows() {
        let z = Zoom { current: 0.2 };
        let unzoomed = Zoom::default().fov_y(90.0);
        assert!((unzoomed - 2.0 * 0.75f32.atan()).abs() < 1e-5);
        assert!((z.fov_y(90.0) - 2.0 * 0.15f32.atan()).abs() < 1e-5);
        assert_eq!(z.sensitivity_scale(0.0), 0.2);
        assert_eq!(z.sensitivity_scale(1.0), 1.0);
    }

    #[test]
    fn the_nex_secondary_zooms_only_when_allowed() {
        assert!(wanted(false, "nex", true, true, false));
        assert!(!wanted(false, "nex", true, false, false));
        assert!(!wanted(false, "nex", true, true, true));
        assert!(!wanted(false, "rocketlauncher", true, true, false));
        assert!(wanted(true, "rocketlauncher", false, false, false));
    }
}
