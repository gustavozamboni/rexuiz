//! What each graphics option does and costs, shown when the mouse rests on
//! it. The costs are measured: a recorded game replayed as fast as possible
//! on an Intel UHD 630 at 2560x1440, at full quality with that option alone
//! changed. Under 2 % is not told from chance. Reflections were measured
//! from fixed views of `cure_rex` and `starship`, the resolution scale at a
//! half.

use crate::i18n::{tr, trf};

/// An option's effect on the frames per second, in percent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Speed {
    None,
    /// Nothing said: it depends on the value chosen, or was not measured.
    Varies,
    /// Fewer when on.
    OnCosts(&'static str),
    /// Fewer when on, while there is something to show.
    ShownCosts(&'static str),
    /// More when on.
    OnGives(&'static str),
    /// More when off.
    OffGives(&'static str),
    /// More at the lowest setting.
    LowestGives(&'static str),
    /// More at a half.
    HalfGives(&'static str),
    /// Fewer away from the neutral value.
    ChangedCosts(&'static str),
}

impl Speed {
    fn text(self) -> Option<String> {
        Some(match self {
            Speed::Varies => return None,
            Speed::None => tr("No measurable effect on speed.").to_string(),
            Speed::OnCosts(n) => trf("Turned on: about {} % fewer fps.", &[&n]),
            Speed::ShownCosts(n) => trf("Turned on: about {} % fewer fps while it shows.", &[&n]),
            Speed::OnGives(n) => trf("Turned on: about {} % more fps.", &[&n]),
            Speed::OffGives(n) => trf("Turned off: about {} % more fps.", &[&n]),
            Speed::LowestGives(n) => trf("At its lowest: about {} % more fps.", &[&n]),
            Speed::HalfGives(n) => trf("At 0.5: about {} % more fps.", &[&n]),
            Speed::ChangedCosts(n) => trf("Changed from neutral: about {} % fewer fps.", &[&n]),
        })
    }

    fn color(self) -> egui::Color32 {
        match self {
            Speed::None | Speed::Varies => egui::Color32::GRAY,
            Speed::OnCosts(_) | Speed::ShownCosts(_) | Speed::ChangedCosts(_) => egui::Color32::from_rgb(240, 150, 90),
            Speed::OnGives(_) | Speed::OffGives(_) | Speed::LowestGives(_) | Speed::HalfGives(_) => egui::Color32::from_rgb(120, 210, 120),
        }
    }
}

/// What the option of cvar `name` does, and its cost; `None` for a cvar
/// that is no graphics option.
pub fn help(name: &str) -> Option<(&'static str, Speed)> {
    Some(match name {
        "preset" => (tr("Sets several of the options below at once."), Speed::Varies),
        "gl_picmip" => (tr("How sharp players, weapons and items look."), Speed::LowestGives("4")),
        "gl_picmip_world" => (tr("How sharp walls and floors look."), Speed::None),
        "viewer_graphics_api" => (tr("How the game talks to the graphics chip. With OpenGL the fps can be held to the screen's rate."), Speed::Varies),
        "vid_samples" | "r_fxaa" => (tr("Smooths jagged edges. FXAA blurs a little; multisampling is sharper."), Speed::OnCosts("25–30")),
        "gl_texturecompression" => (tr("Smaller textures in video memory, slightly less sharp."), Speed::OnGives("3")),
        "gl_texture_anisotropy" => (tr("Keeps floors and walls sharp in the distance."), Speed::None),
        "mod_q3bsp_nolightmaps" => (tr("The map's detailed light and shadows. Off, the light is coarse."), Speed::None),
        "r_sky" => (tr("Draws the sky. Off, it is black."), Speed::OffGives("7")),
        "cl_particles" => (tr("Smoke, sparks, blood and explosions."), Speed::OffGives("9")),
        "cl_decals" => (tr("Marks that shots and explosions leave on walls."), Speed::None),
        "cl_particles_quality" => (tr("How many particles each effect has."), Speed::LowestGives("7")),
        "cl_nogibs" => (tr("Body parts flying from a killed player. None removes the blood too."), Speed::None),
        "cl_gibs_maxcount" => (tr("How many body parts are shown at once."), Speed::None),
        "cl_casings" | "cl_casings_maxcount" => (tr("Empty cartridges that weapons throw out."), Speed::None),
        "cl_decals_max" => (tr("How many marks stay at once."), Speed::None),
        "cl_decals_time" => (tr("How many seconds marks stay."), Speed::None),
        "r_viewscale" => (tr("Draws the 3D view with fewer pixels, then enlarges it: less sharp."), Speed::HalfGives("8")),
        "cl_maxfps" => (tr("Limits the fps. Fewer keep the computer cooler and quieter."), Speed::Varies),
        "v_brightness" | "v_contrast" | "v_gamma" | "v_contrastboost" | "r_glsl_saturation" => (tr("Changes the colours of the whole picture."), Speed::ChangedCosts("4–5")),
        "r_ambient" => (tr("Light added everywhere, so that dark places are easier to see."), Speed::Varies),
        "gl_polyblend" => (tr("Colours the screen in water, when hurt and with powerups."), Speed::Varies),
        "r_motionblur" => (tr("Blurs the picture when you turn or move fast."), Speed::OnCosts("30")),
        "r_damageblur" => (tr("Blurs the picture when you are hurt."), Speed::ShownCosts("30")),
        "r_bloom" => (tr("Makes bright parts glow."), Speed::OnCosts("30")),
        "r_shadow_realtime_dlight" => (tr("Explosions and shots light what is around them."), Speed::ShownCosts("7")),
        "r_shadow_gloss" => (tr("Metal and polished surfaces shine, on maps made for it."), Speed::None),
        "r_glsl_offsetmapping" => (tr("Bricks, rivets and gaps get real depth."), Speed::OnCosts("9")),
        "r_water" => (tr("Water and mirrors show the world around them."), Speed::ShownCosts("26–31")),
        _ => return None,
    })
}

/// Explain the option of cvar `name` when the mouse rests on `shown`, its
/// name or its control; another cvar just shows its name.
pub fn explain(shown: egui::Response, name: &str) -> egui::Response {
    let Some((text, speed)) = help(name) else { return shown.on_hover_text(name) };
    shown.on_hover_ui(|ui| {
        ui.set_max_width(320.0);
        ui.label(text);
        if let Some(t) = speed.text() {
            ui.colored_label(speed.color(), t);
        }
        if name != "preset" {
            ui.small(name);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every option of the graphics menu explains itself.
    #[test]
    fn every_graphics_option_is_explained() {
        let code = include_str!("shell.rs");
        let from = code.find("fn graphics_quality(").unwrap();
        let to = from + code[from..].find("/// The display settings").unwrap();
        let mut found = std::collections::BTreeSet::new();
        for name in code[from..to].split('"').skip(1).step_by(2) {
            let cvar = ["cl_", "gl_", "r_", "v_", "vid_", "mod_", "viewer_"].iter().any(|p| name.starts_with(p));
            if cvar && !name.contains(' ') {
                assert!(help(name).is_some(), "{name} is not explained");
                found.insert(name);
            }
        }
        assert!(found.len() > 25, "{found:?}");
        assert!(help("cl_hitsound").is_none());
    }

    fn texts(shape: &egui::Shape, out: &mut String) {
        match shape {
            egui::Shape::Text(t) => out.push_str(&format!("{}\n", t.galley.text())),
            egui::Shape::Vec(all) => all.iter().for_each(|s| texts(s, out)),
            _ => {}
        }
    }

    /// The mouse resting on an option shows its text, its cost and its cvar.
    #[test]
    fn the_mouse_over_an_option_explains_it() {
        let ctx = egui::Context::default();
        let mut shown = String::new();
        let mut at = egui::pos2(-1.0, -1.0);
        for frame in 0..40 {
            let input = egui::RawInput { time: Some(f64::from(frame) * 0.1), events: if frame == 2 { vec![egui::Event::PointerMoved(at)] } else { Vec::new() }, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| at = explain(ui.checkbox(&mut false, "Relief"), "r_glsl_offsetmapping").rect.center());
            out.textures_delta.clear();
            shown.clear();
            out.shapes.iter().for_each(|s| texts(&s.shape, &mut shown));
            if frame < 2 {
                assert!(!shown.contains("real depth"), "{shown}");
            }
        }
        for part in ["Bricks, rivets and gaps get real depth.", "Turned on: about 9 % fewer fps.", "r_glsl_offsetmapping"] {
            assert!(shown.contains(part), "{shown}");
        }
    }

    #[test]
    fn costs_read_well() {
        assert_eq!(Speed::OnCosts("9").text().unwrap(), "Turned on: about 9 % fewer fps.");
        assert_eq!(Speed::Varies.text(), None);
    }
}
