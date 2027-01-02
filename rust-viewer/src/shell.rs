//! The window: the menus, drawn with egui, and the game in it.
//!
//! The shell owns the window and its GPU ([`Gpu`]). With no game, it draws
//! the main menu on a dark background; a game takes the GPU while it runs
//! and gives it back when it ends ([`App::detach`]). Esc opens the game
//! menu over a running game, which keeps running (a server's connection
//! must keep polling) but gets no input until the menu closes.
//!
//! Joining a server runs in a thread (the sign-on and the DLC downloads,
//! [`crate::join`]); loading a map then blocks the window for a moment,
//! after one frame that says so.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread::JoinHandle;

use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, ElementState, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Fullscreen, Icon, Window, WindowId};

/// The Rexuiz logo (the launcher's `rexuiz_icon.png`, 128 by 128), built
/// into the binary: the window's icon and the main menu's header.
const LOGO_PNG: &[u8] = include_bytes!("../assets/rexuiz_icon.png");

/// The logo's pixels: width, height and RGBA, or `None` if it does not
/// decode (it always does; checked by a test).
fn logo() -> Option<rexuiz_assets::image::Image> {
    rexuiz_assets::image::decode(LOGO_PNG, "png")
}

/// The display settings chosen in the menus.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Display {
    /// The fullscreen mode: width, height (pixels) and refresh rate
    /// (millihertz) of one of the screen's video modes, which the screen
    /// switches to (exclusive fullscreen); `None` keeps the desktop's
    /// resolution (borderless).
    mode: Option<(u32, u32, u32)>,
}

/// The screen's video mode matching `mode`, if it has one.
fn video_mode(window: &Window, mode: (u32, u32, u32)) -> Option<winit::monitor::VideoModeHandle> {
    let monitor = window.current_monitor()?;
    monitor.video_modes().find(|m| (m.size().width, m.size().height, m.refresh_rate_millihertz()) == mode)
}

/// Fullscreen as `display` says: in the chosen video mode, else borderless
/// at the desktop's resolution.
fn fullscreen(window: &Window, display: &Display) -> Fullscreen {
    match display.mode.and_then(|m| video_mode(window, m)) {
        Some(mode) => Fullscreen::Exclusive(mode),
        None => Fullscreen::Borderless(None),
    }
}

/// Fullscreen as `display` says, or a window again.
fn toggle_fullscreen(window: &Window, display: &Display) {
    let full = window.fullscreen().is_some();
    window.set_fullscreen((!full).then(|| fullscreen(window, display)));
}

/// The screen's video modes, largest and fastest first, one per size
/// (its fastest refresh rate).
fn video_modes(window: &Window) -> Vec<(u32, u32, u32)> {
    let Some(monitor) = window.current_monitor() else { return Vec::new() };
    let mut modes: Vec<(u32, u32, u32)> = monitor.video_modes().map(|m| (m.size().width, m.size().height, m.refresh_rate_millihertz())).collect();
    modes.sort_by(|a, b| b.cmp(a));
    modes.dedup_by_key(|m| (m.0, m.1));
    modes
}

/// Window sizes offered, those that fit on `screen` (width, height).
/// The window size to open at, from the saved one and the screen's
/// (pixels, `None` when unknown), and whether to maximise it: a saved
/// size larger than the screen (from a bigger monitor, or another
/// computer's settings) is cut down to it and the window maximised, so
/// none of it, the menus' edges included, is off the screen.
fn fit_window(saved: (u32, u32), screen: Option<(u32, u32)>) -> ((u32, u32), bool) {
    match screen {
        Some((w, h)) if w > 0 && h > 0 && (saved.0 > w || saved.1 > h) => ((saved.0.min(w), saved.1.min(h)), true),
        _ => (saved, false),
    }
}

fn window_sizes(screen: (u32, u32)) -> Vec<(u32, u32)> {
    const SIZES: [(u32, u32); 10] = [(800, 600), (1024, 768), (1280, 720), (1280, 800), (1366, 768), (1440, 900), (1600, 900), (1920, 1080), (2560, 1440), (3840, 2160)];
    SIZES.into_iter().filter(|&(w, h)| w <= screen.0 && h <= screen.1).collect()
}

/// The centred messages (`print_center_draw`): under the middle of the
/// screen, each line centred, fading by `alpha`.
fn center_overlay(ctx: &egui::Context, lines: &[String], alpha: f32) {
    if lines.is_empty() {
        return;
    }
    egui::Area::new(egui::Id::unique("centre print"))
        .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, ctx.content_rect().height() * 0.5 + 16.0))
        .default_width(ctx.content_rect().width() * 0.75)
        .interactable(false)
        .show(ctx, |ui| {
        ui.set_max_width(ctx.content_rect().width() * 0.75);
        ui.multiply_opacity(alpha);
        ui.vertical_centered(|ui| {
            for line in lines {
                if line.is_empty() {
                    ui.add_space(9.0);
                } else {
                    ui.add(egui::Label::new(coloured(line, 18.0)).wrap());
                }
            }
        });
    });
}

/// The low or no ammunition tag (warning mode 1), a little under the
/// crosshair where the eyes are, pulsing on a dark backing so it reads
/// on any wall; the game's version draws big letters near the top.
fn ammo_warning_overlay(ctx: &egui::Context, text: &str, [r, g, b]: [u8; 3], pulse: f32) {
    let screen = ctx.content_rect();
    egui::Area::new(egui::Id::unique("ammo warning"))
        .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, screen.height() * 0.5 + screen.height() * 0.07))
        .interactable(false)
        .show(ctx, |ui| {
            ui.multiply_opacity(0.55 + 0.45 * pulse);
            egui::Frame::NONE
                .fill(egui::Color32::from_black_alpha(150))
                .stroke(egui::Stroke::new(1.5, egui::Color32::from_rgb(r, g, b)))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::symmetric(10, 3))
                .show(ui, |ui| {
                    ui.label(egui::RichText::new(text).size(20.0).strong().color(egui::Color32::from_rgb(r, g, b)));
                });
        });
}

/// The console over the top of the screen: the lines, newest at the
/// bottom, and the input line (`]`); Enter runs it, Up and Down recall
/// the commands typed before.
fn console_overlay(ctx: &egui::Context, console: &mut Console, actions: &mut Vec<Action>) {
    let screen = ctx.content_rect();
    let height = (screen.height() * 0.45).max(160.0);
    egui::Area::new(egui::Id::unique("console")).fixed_pos(screen.min).order(egui::Order::Foreground).show(ctx, |ui| {
        egui::Frame::NONE.fill(egui::Color32::from_black_alpha(215)).inner_margin(8.0).show(ui, |ui| {
            ui.set_width(screen.width() - 16.0);
            ui.set_height(height);
            let font = egui::TextStyle::Monospace.resolve(ui.style()).size;
            egui::ScrollArea::vertical().id_salt("console lines").max_height(height - 32.0).stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                for line in &console.lines {
                    let mut job = coloured(line, font);
                    for section in &mut job.sections {
                        section.format.font_id = egui::FontId::monospace(font);
                    }
                    ui.add(egui::Label::new(job).wrap());
                }
            });
            ui.horizontal(|ui| {
                ui.monospace("]");
                let field = ui.add(egui::TextEdit::singleline(&mut console.input).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY).lock_focus(true));
                field.request_focus();
                let (enter, up, down) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::ArrowDown)));
                if enter {
                    let text = std::mem::take(&mut console.input);
                    if !text.trim().is_empty() {
                        actions.push(Action::Console(text));
                    }
                }
                if (up || down) && !console.history.is_empty() {
                    let newest = console.history.len() - 1;
                    console.recall = match (console.recall, up) {
                        (None, true) => Some(0),
                        (Some(n), true) => Some((n + 1).min(newest)),
                        (Some(0), false) | (None, false) => None,
                        (Some(n), false) => Some(n - 1),
                    };
                    console.input = console.recall.map(|n| console.history[newest - n].clone()).unwrap_or_default();
                }
            });
        });
    });
}

/// egui's built-in fonts, with Hack (its monospace font) as the last
/// fallback of the proportional one: without egui's emoji fonts, the
/// proportional font only falls back to `egui-icons`, which lacks the
/// geometric shapes (▲, ▼, ■...) Hack has.
fn fonts() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
        family.push("Hack".to_owned());
    }
    // Chinese, Japanese and Korean menus draw with a system font, last in
    // both families (egui's own fonts lack the characters); without one,
    // their texts show as boxes ([`crate::i18n::cjk_font`]).
    let language = crate::i18n::current();
    if crate::i18n::needs_cjk(language) {
        if let Some((bytes, index)) = crate::i18n::cjk_font(language) {
            let mut data = egui::FontData::from_owned(bytes);
            data.index = index;
            fonts.font_data.insert("cjk".to_owned(), std::sync::Arc::new(data));
            for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                fonts.families.entry(family).or_default().push("cjk".to_owned());
            }
        } else {
            eprintln!("no font with the characters of {language} was found");
        }
    }
    fonts
}

/// The language choice (`dialog_language.qc`'s `prvm_language`): the
/// menus change at once, the fonts too when the script needs it.
fn language_choice(ui: &mut egui::Ui, c: &mut crate::config::Config) {
    let now = crate::i18n::current();
    // A name in a script the fonts lack (CJK without the system font
    // loaded) shows in English.
    let cjk = crate::i18n::needs_cjk(now);
    let name = |code: &str, name: &'static str| match code {
        "zh" if !cjk => "Chinese (simplified)",
        "ja" if !cjk => "Japanese",
        "ko" if !cjk => "Korean",
        _ => name,
    };
    let shown = crate::i18n::LANGUAGES.iter().find(|(code, _, _)| *code == now).map_or("English", |(code, n, _)| name(code, n));
    egui::ComboBox::from_id_salt("prvm_language").selected_text(shown).show_ui(ui, |ui| {
        for (code, native, _) in crate::i18n::LANGUAGES {
            if ui.selectable_label(code == now, name(code, native)).clicked() && code != now {
                c.set_game("prvm_language", code.to_string());
                crate::i18n::set(code);
                ui.ctx().set_fonts(fonts());
            }
        }
    });
}

/// `text` with its colour codes as an egui text, `size` points high.
fn coloured(text: &str, size: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    for (piece, [r, g, b]) in crate::chat::spans(text) {
        let format = egui::TextFormat { font_id: egui::FontId::proportional(size), color: egui::Color32::from_rgb(r, g, b), ..Default::default() };
        job.append(&piece, 0.0, format);
    }
    job
}

/// The notify lines at the top left, the chat lines at the bottom left
/// (`con_chatpos`: above the HUD), and the chat line being typed under
/// them: Enter sends it (`say`, or `say_team`), Esc closes it.
fn chat_overlay(ctx: &egui::Context, chat: &[String], notify: &[String], typing: &mut Option<(bool, String)>, actions: &mut Vec<Action>) {
    let shade = egui::Frame::NONE.fill(egui::Color32::from_black_alpha(110)).inner_margin(egui::Margin::symmetric(6, 3)).corner_radius(3.0);
    if !notify.is_empty() {
        // Lines as wide as the screen (`con_notify`), not the area's
        // default width.
        let wide = ctx.content_rect().width() - 16.0;
        egui::Area::new(egui::Id::unique("notify lines")).anchor(egui::Align2::LEFT_TOP, egui::vec2(8.0, 8.0)).default_width(wide).interactable(false).show(ctx, |ui| {
            ui.set_max_width(wide);
            shade.show(ui, |ui| {
                for line in notify {
                    ui.label(coloured(line, 14.0));
                }
            });
        });
    }
    let width = ctx.content_rect().width() * 0.6;
    if chat.is_empty() && typing.is_none() {
        return;
    }
    egui::Area::new(egui::Id::unique("chat lines")).anchor(egui::Align2::LEFT_BOTTOM, egui::vec2(8.0, -140.0)).default_width(width).show(ctx, |ui| {
        ui.set_max_width(width);
        if !chat.is_empty() {
            shade.show(ui, |ui| {
                for line in chat {
                    ui.add(egui::Label::new(coloured(line, 15.0)).wrap());
                }
            });
        }
        if let Some((team, text)) = typing {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(if *team { "say_team:" } else { "say:" }).strong());
                let field = ui.add(egui::TextEdit::singleline(text).desired_width(width - 90.0).char_limit(256));
                field.request_focus();
                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    actions.push(Action::Say(*team, std::mem::take(text)));
                }
            });
        }
    });
}

/// The 16 player colours (`_cl_color`'s shirt and pants), roughly as the
/// palette's middle shade of each row shows them.
const PLAYER_COLOURS: [(u8, u8, u8); 16] = [
    (139, 139, 139),
    (119, 91, 59),
    (107, 107, 155),
    (83, 107, 47),
    (155, 43, 43),
    (143, 99, 51),
    (167, 123, 59),
    (167, 107, 91),
    (131, 83, 111),
    (175, 107, 143),
    (171, 151, 107),
    (115, 151, 95),
    (203, 191, 79),
    (79, 107, 171),
    (207, 127, 59),
    (127, 0, 0),
];

/// The player, view and mouse settings. The name and colours are sent at
/// the next join.
/// The model selector's entries with their preview pictures, made once.
pub type PlayerModels = Vec<(rexuiz_assets::playermodel::PlayerModel, Option<egui::TextureHandle>)>;

/// The Player section's model choice, as the game menu's selector:
/// each model of `models/player/*.txt` as its picture and title; a click
/// sets `_cl_playermodel` and `_cl_playerskin`, sent to the server at
/// once and used by your figure from the next local game.
fn player_model_settings(ui: &mut egui::Ui, c: &mut crate::config::Config, dirs: &[std::path::PathBuf], models: &mut Option<PlayerModels>) {
    let models = models.get_or_insert_with(|| {
        let Ok(vfs) = crate::open_vfs(dirs) else { return Vec::new() };
        rexuiz_assets::playermodel::list(&vfs)
            .into_iter()
            .map(|m| {
                let picture = rexuiz_assets::image::load(&vfs, &m.image).map(|image| {
                    let pixels = egui::ColorImage::from_rgba_unmultiplied([image.width as usize, image.height as usize], &image.rgba);
                    ui.ctx().load_texture(&m.image, pixels, egui::TextureOptions::LINEAR)
                });
                (m, picture)
            })
            .collect()
    });
    if models.is_empty() {
        return;
    }
    ui.separator();
    ui.label(crate::i18n::tr("Model"));
    let current = c.player_model();
    let skin = c.game_cvar("_cl_playerskin").and_then(|s| s.trim().parse::<f32>().ok()).unwrap_or(0.0) as i32;
    ui.horizontal_wrapped(|ui| {
        for (m, picture) in models.iter() {
            let chosen = current.as_deref() == Some(m.model.as_str()) && skin == m.skin;
            let title = strip_colours(&m.title);
            let picked = ui
                .vertical(|ui| {
                    ui.set_width(72.0);
                    let clicked = match picture {
                        Some(t) => {
                            let button = egui::Button::image(egui::Image::new((t.id(), egui::vec2(64.0, 88.0)))).selected(chosen);
                            ui.add(button).clicked()
                        }
                        None => ui.add(egui::Button::new(&title).selected(chosen).min_size(egui::vec2(64.0, 88.0))).clicked(),
                    };
                    ui.label(egui::RichText::new(&title).small());
                    // glTF: drawn by the Rust viewer only, kept by Rust
                    // servers only.
                    if rexuiz_assets::playermodel::rust_only(&m.model) {
                        ui.label(egui::RichText::new(crate::i18n::tr("Rust servers only")).small().weak());
                    }
                    clicked
                });
            picked.response.on_hover_text(format!("{}\n\n{}", m.description, m.model));
            if picked.inner {
                c.set_game("_cl_playermodel", m.model.clone());
                c.set_game("_cl_playerskin", m.skin.to_string());
            }
        }
    });
}

fn player_settings(ui: &mut egui::Ui, c: &mut crate::config::Config) {
    // Left: name, colours, view and mouse; right: phone aiming and touch.
    two_columns(ui, |ui, part| {
        if part == 0 {
            egui::Grid::new("player settings").num_columns(2).show(ui, |ui| {
                ui.label(crate::i18n::tr("Name"));
                ui.add(egui::TextEdit::singleline(&mut c.name).desired_width(180.0).char_limit(64));
                ui.end_row();
                for (label, shift) in [("Shirt", 4), ("Pants", 0)] {
                    ui.label(crate::i18n::tr(label));
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for (n, (r, g, b)) in PLAYER_COLOURS.iter().enumerate() {
                            let chosen = (c.color >> shift) & 15 == n as i32;
                            let size = if chosen { 18.0 } else { 14.0 };
                            let button = egui::Button::new("").fill(egui::Color32::from_rgb(*r, *g, *b)).min_size(egui::vec2(size, size));
                            let button = if chosen { button.stroke(egui::Stroke::new(2.0, egui::Color32::WHITE)) } else { button };
                            if ui.add(button).on_hover_text(n.to_string()).clicked() {
                                c.color = (c.color & !(15 << shift)) | ((n as i32) << shift);
                            }
                        }
                    });
                    ui.end_row();
                }
                ui.label(crate::i18n::tr("Field of view"));
                ui.add(egui::Slider::new(&mut c.fov, 60.0..=130.0).step_by(1.0).suffix("°"));
                ui.end_row();
                ui.label(crate::i18n::tr("Mouse sensitivity"));
                ui.add(egui::Slider::new(&mut c.sensitivity, 0.5..=20.0).step_by(0.1));
                ui.end_row();
                ui.label("");
                let mut inverted = c.m_pitch < 0.0;
                if ui.checkbox(&mut inverted, crate::i18n::tr("Invert mouse")).changed() {
                    c.m_pitch = if inverted { -c.m_pitch.abs() } else { c.m_pitch.abs() };
                }
                ui.end_row();
            });
        } else {
            egui::Grid::new("player settings 2").num_columns(2).show(ui, |ui| {
                // Aiming by turning the phone, where there is a gyroscope.
                if cfg!(target_os = "android") {
                    ui.label(crate::i18n::tr("Gyroscope"));
                    ui.checkbox(&mut c.gyro, crate::i18n::tr("Aim by turning the phone"));
                    ui.end_row();
                    ui.label(crate::i18n::tr("Gyro sensitivity"));
                    ui.add(egui::Slider::new(&mut c.gyro_sensitivity, 0.2..=4.0).step_by(0.1));
                    ui.end_row();
                    ui.label("");
                    ui.checkbox(&mut c.gyro_invert, crate::i18n::tr("Invert gyro pitch"));
                    ui.end_row();
                    ui.label(crate::i18n::tr("Vibration"));
                    ui.checkbox(&mut c.vibrate, crate::i18n::tr("Vibrate when hit"));
                    ui.end_row();
                    joycon_settings(ui, c);
                }
                // The game's Input tab's touch options (`vid_touchscreen_*`).
                ui.label(crate::i18n::tr("Touch controls"));
                let mut on = c.touch_enabled();
                if ui.checkbox(&mut on, crate::i18n::tr("Show them in the game")).on_hover_text(crate::i18n::tr("vid_touchscreen: from the next map or join")).changed() {
                    c.set_game("vid_touchscreen", if on { "1" } else { "0" }.into());
                }
                ui.end_row();
                if on {
                    ui.label(crate::i18n::tr("Touch aim sensitivity"));
                    game_slider(ui, c, "vid_touchscreen_sensitivity", 0.05..=2.0, 0.05, 0.25);
                    ui.end_row();
                    ui.label(crate::i18n::tr("Touch controls scale"));
                    game_slider(ui, c, "vid_touchscreen_scale", 0.3..=1.3, 0.1, 1.0);
                    ui.end_row();
                    ui.label(crate::i18n::tr("Touch controls opacity"));
                    game_slider(ui, c, "vid_touchscreen_overlayalpha", 0.1..=1.0, 0.05, 0.5);
                    ui.end_row();
                    ui.label("");
                    game_check(ui, c, "vid_touchscreen_mirror", "Mirror touch controls", false);
                    ui.end_row();
                }
            });
        }
    });
    ui.small(crate::i18n::tr("The name and colours are sent when you next join a server."));
}

/// The name of the option of cvar `cvar` (already translated), explained
/// under the mouse.
fn named(ui: &mut egui::Ui, cvar: &str, label: &str) {
    explain(ui.label(label), cvar);
}

/// A slider for the game cvar `name` (its value or the game's default,
/// else `fallback`); a move sets it.
fn game_slider(ui: &mut egui::Ui, c: &mut crate::config::Config, name: &str, range: std::ops::RangeInclusive<f32>, step: f64, fallback: f32) {
    let mut v = c.game_number(name, fallback);
    let mut slider = egui::Slider::new(&mut v, range).step_by(step);
    // Whole steps (counts, players) show no decimals.
    if step >= 1.0 {
        slider = slider.fixed_decimals(0);
    }
    if explain(ui.add(slider), name).changed() {
        c.set_game(name, format!("{}", (v * 1000.0).round() / 1000.0));
    }
}

/// A checkbox for the game cvar `name`: on when not 0 (`inverted`: on
/// when 0, as the game menu's inverted checkboxes).
fn game_check(ui: &mut egui::Ui, c: &mut crate::config::Config, name: &str, label: &str, inverted: bool) {
    let mut on = (c.game_number(name, 0.0) != 0.0) != inverted;
    if explain(ui.checkbox(&mut on, crate::i18n::tr_owned(label)), name).changed() {
        c.set_game(name, if on != inverted { "1" } else { "0" }.into());
    }
}

/// A choice among `choices` (value, title) for the game cvar `name`.
fn game_choice(ui: &mut egui::Ui, c: &mut crate::config::Config, name: &str, choices: &[(i32, &str)], fallback: f32) {
    let now = c.game_number(name, fallback) as i32;
    let shown = choices.iter().find(|(n, _)| *n == now).map_or("?", |(_, t)| t);
    egui::ComboBox::from_id_salt(name).selected_text(crate::i18n::tr_owned(shown)).show_ui(ui, |ui| {
        for (n, title) in choices {
            if ui.selectable_label(now == *n, crate::i18n::tr_owned(title)).clicked() {
                c.set_game(name, n.to_string());
            }
        }
    });
}

/// A choice among `choices` (title, value) for the game cvar `name`, its
/// values numbers compared within 0.001.
fn game_float_choice(ui: &mut egui::Ui, c: &mut crate::config::Config, name: &str, choices: &[(&str, &str)], fallback: f32) {
    let now = c.game_number(name, fallback);
    let shown = choices.iter().find(|(_, v)| v.parse::<f32>().is_ok_and(|v| (v - now).abs() < 0.001)).map_or("?", |(t, _)| t);
    let shown = egui::ComboBox::from_id_salt(name).selected_text(crate::i18n::tr_owned(shown)).show_ui(ui, |ui| {
        for (title, value) in choices {
            if ui.selectable_label(shown == *title, crate::i18n::tr_owned(title)).clicked() {
                c.set_game(name, value.to_string());
            }
        }
    });
    explain(shown.response, name);
}

/// A choice among `choices` (title, value) for the game cvar `name`
/// holding numbers ("1 0"), compared number by number.
fn game_vector_choice(ui: &mut egui::Ui, c: &mut crate::config::Config, name: &str, choices: &[(&str, &str)]) {
    let numbers = |t: &str| t.split_whitespace().map(|w| w.parse::<f32>().unwrap_or(0.0)).collect::<Vec<_>>();
    let now = numbers(&c.game_cvar(name).unwrap_or_default());
    let shown = choices.iter().find(|(_, v)| numbers(v) == now).map_or("?", |(t, _)| t);
    egui::ComboBox::from_id_salt(name).selected_text(crate::i18n::tr_owned(shown)).show_ui(ui, |ui| {
        for (title, value) in choices {
            if ui.selectable_label(shown == *title, crate::i18n::tr_owned(title)).clicked() {
                c.set_game(name, value.to_string());
            }
        }
    });
}

/// A volume as the game's decibel sliders (`slider_decibels.qc`): −20 to
/// 0 dB in half steps, the cvar being `10^(dB / 10)`, and a box that
/// mutes it (0) or gives it back. `others` take the same value (the
/// game's `gui_make_multi`).
fn volume_slider(ui: &mut egui::Ui, c: &mut crate::config::Config, label: &str, name: &str, others: &[&str], fallback: f32) {
    let value = c.game_number(name, fallback);
    let set = |c: &mut crate::config::Config, v: f32| {
        let text = format!("{}", (v * 10000.0).round() / 10000.0);
        for n in std::iter::once(&name).chain(others) {
            c.set_game(n, text.clone());
        }
    };
    let mut on = value > 0.0;
    if ui.checkbox(&mut on, crate::i18n::tr_owned(label)).on_hover_text(name).changed() {
        set(c, if on { 1.0 } else { 0.0 });
    }
    let mut db = if value > 0.0 { (10.0 * value.log10()).clamp(-20.0, 0.0) } else { -20.0 };
    if ui.add_enabled(on, egui::Slider::new(&mut db, -20.0..=0.0).step_by(0.5).suffix(" dB")).changed() {
        set(c, 10f32.powf(db / 10.0));
    }
}

/// The game's Audio tab: the volumes, the speakers, the voices and the
/// sounds the server plays for you, heard at once.
fn audio_settings(ui: &mut egui::Ui, c: &mut crate::config::Config) {
    // Left: volumes; right: output, voices and taunts.
    two_columns(ui, |ui, part| {
        if part == 0 {
            egui::Grid::new("audio settings").num_columns(2).show(ui, |ui| {
                volume_slider(ui, c, "Master", "mastervolume", &[], 1.0);
                ui.end_row();
                volume_slider(ui, c, "Effects", "volume", &[], 0.5);
                ui.end_row();
                volume_slider(ui, c, "Ambient", "snd_staticvolume", &[], 1.0);
                ui.end_row();
                // `bgmvolume`: the menu's and the maps' music.
                volume_slider(ui, c, "Music", "bgmvolume", &[], 1.0);
                ui.end_row();
                // The viewer's: the menus' music (`menu_cdtrack`) on or off.
                game_check(ui, c, "viewer_menu_music", "Menu music", false);
                ui.end_row();
                // `_radio` (the radio dialog's "Play next track").
                game_check(ui, c, "_radio", "Server radio", false);
                ui.end_row();
                game_check(ui, c, "snd_perchannelvolumecontrol", "Per-channel volumes", false);
                ui.end_row();
                if c.game_number("snd_perchannelvolumecontrol", 0.0) != 0.0 {
                    // The game's groups: a slider sets every channel of its group.
                    for (label, name, others) in [
                        ("  Info", "snd_worldchannel0volume", &["snd_csqcchannel0volume"][..]),
                        ("  Items", "snd_entchannel3volume", &["snd_entchannel0volume", "snd_playerchannel0volume", "snd_playerchannel3volume"][..]),
                        ("  Pain", "snd_playerchannel6volume", &["snd_csqcchannel6volume", "snd_entchannel6volume"][..]),
                        ("  Player", "snd_playerchannel7volume", &["snd_entchannel7volume"][..]),
                        ("  Shots", "snd_entchannel4volume", &["snd_playerchannel4volume", "snd_csqcchannel4volume"][..]),
                        ("  Voice", "snd_playerchannel2volume", &["snd_entchannel2volume"][..]),
                        ("  Weapons", "snd_playerchannel1volume", &["snd_playerchannel5volume", "snd_entchannel1volume", "snd_entchannel5volume"][..]),
                    ] {
                        volume_slider(ui, c, label, name, others, 1.0);
                        ui.end_row();
                    }
                }
            });
        } else {
            egui::Grid::new("audio settings 2").num_columns(2).show(ui, |ui| {
                ui.label(crate::i18n::tr("Channels"));
                // Real speakers, one signal each (`snd_channels`); the
                // device reopens at once.
                game_choice(ui, c, "snd_channels", &[(1, "Mono"), (2, "Stereo"), (4, "4.0 surround"), (6, "5.1 surround"), (8, "7.1 surround")], 2.0);
                ui.end_row();
                if c.game_number("snd_channels", 2.0) >= 6.0 {
                    ui.label(crate::i18n::tr("Speaker order"));
                    game_choice(ui, c, "snd_channellayout", &[(0, "Automatic"), (1, "Windows, macOS, Android"), (2, "Linux (ALSA)")], 0.0);
                    ui.end_row();
                }
                if c.game_number("snd_channels", 2.0) >= 4.0 {
                    ui.label("");
                    ui.label(crate::i18n::tr("Set the sound card to its surround profile in the system's sound settings too."));
                    ui.end_row();
                }
                game_check(ui, c, "snd_swapstereo", "Swap stereo", false);
                ui.end_row();
                game_check(ui, c, "snd_spatialization_control", "Headphone friendly mode", false);
                ui.end_row();
                // Sent to the server, which plays the voices and taunts.
                ui.label(crate::i18n::tr("Spatial voices"));
                game_choice(ui, c, "cl_voice_directional", &[(0, "None"), (2, "Taunts"), (1, "All")], 1.0);
                ui.end_row();
                if c.game_number("cl_voice_directional", 1.0) != 0.0 {
                    ui.label(crate::i18n::tr("Taunt range"));
                    game_float_choice(
                        ui,
                        c,
                        "cl_voice_directional_taunt_attenuation",
                        &[("Very short", "3"), ("Short", "2"), ("Normal", "0.5"), ("Long", "0.25"), ("Very long", "0.015625")],
                        0.5,
                    );
                    ui.end_row();
                }
                // `cl_autotaunt`: 0 off, else the chance (the menu's 0.65 when
                // turned on).
                let mut taunt = c.game_number("cl_autotaunt", 0.0);
                let mut on = taunt > 0.0;
                if ui.checkbox(&mut on, crate::i18n::tr("Automatic taunts")).on_hover_text("cl_autotaunt").changed() {
                    c.set_game("cl_autotaunt", if on { "0.65" } else { "0" }.into());
                }
                if ui.add_enabled(on, egui::Slider::new(&mut taunt, 0.15..=1.0).step_by(0.05).text("frequency")).changed() {
                    c.set_game("cl_autotaunt", format!("{}", (taunt * 100.0).round() / 100.0));
                }
                ui.end_row();
                ui.label("");
                ui.checkbox(&mut c.hit_sound, crate::i18n::tr("Hit indicator")).on_hover_text("cl_hitsound");
                ui.end_row();
                game_check(ui, c, "con_chatsound", "Chat beep", false);
                ui.end_row();
            });
        }
    });
}

/// The weapons by their number (`common/weapon.qh`), as the game's menu
/// names them, for the priority list.
const WEAPON_TITLES: [(u32, &str); 19] = [
    (1, "Laser"),
    (2, "Shotgun"),
    (3, "Machine Gun"),
    (4, "Mortar"),
    (5, "Electro"),
    (6, "Crylink"),
    (7, "Nex"),
    (8, "Hagar"),
    (9, "Rocket Launcher"),
    (10, "Port-O-Launch"),
    (11, "MinstaNex"),
    (12, "Grappling Hook"),
    (13, "Heavy Laser Assault Cannon"),
    (14, "@!#%'n Tuba"),
    (15, "Rifle"),
    (16, "Fireball"),
    (17, "Super Shotgun"),
    (18, "Zapper"),
    (19, "Melee"),
];

/// Settings > Game (`tab_settings_game`): the zoom and the crosshair.
/// The crosshairs' pictures are made once into `crosshairs` from the game
/// data in `dirs` (the engine's own for 1 to 6).
/// The Advanced settings editor's state: the filter, and the setting
/// being edited with its text.
#[derive(Default)]
struct CvarEditor {
    filter: String,
    editing: Option<(String, String)>,
}

/// The cvars whose name or description holds every word of `filter`
/// (case ignored), with their description; all when it is empty.
fn filter_cvars(names: &[String], filter: &str, description: impl Fn(&str) -> Option<String>) -> Vec<(String, Option<String>)> {
    let words: Vec<String> = filter.split_whitespace().map(str::to_lowercase).collect();
    names
        .iter()
        .map(|n| (n.clone(), description(n)))
        .filter(|(n, d)| {
            let d = d.as_deref().unwrap_or_default().to_lowercase();
            words.iter().all(|w| n.contains(w.as_str()) || d.contains(w.as_str()))
        })
        .collect()
}

/// The game's Advanced tab's settings list (`gui_rexuiz_cvarlist`): every
/// game cvar, filtered by name or description, a changed one in yellow
/// with a button back to the game's default. A value is set on Enter or
/// when the field is left. Some take effect at the next join or launch.
fn advanced_settings(ui: &mut egui::Ui, c: &mut crate::config::Config, editor: &mut CvarEditor) {
    ui.horizontal(|ui| {
        ui.label(crate::i18n::tr("Filter"));
        ui.add(egui::TextEdit::singleline(&mut editor.filter).hint_text("name or description").desired_width(240.0));
        if ui.button(crate::i18n::tr("Clear")).clicked() {
            editor.filter.clear();
        }
        let changed = c.game.len();
        ui.label(crate::i18n::trf("{} changed", &[&changed]));
    });
    let names = crate::cvars::names();
    let shown = filter_cvars(&names, &editor.filter, crate::cvars::description);
    if names.is_empty() {
        ui.label(crate::i18n::tr("The game data's settings are not loaded yet."));
        return;
    }
    ui.label(crate::i18n::trf("{} of {} settings", &[&shown.len(), &names.len()]));
    let row = ui.text_style_height(&egui::TextStyle::Body) + 6.0;
    egui::ScrollArea::vertical().id_salt("cvars").max_height(320.0).show_rows(ui, row, shown.len(), |ui, range| {
        egui::Grid::new("cvar_rows").num_columns(3).striped(true).min_col_width(60.0).show(ui, |ui| {
            for (name, description) in &shown[range] {
                let changed = c.game.contains_key(name);
                let label = egui::RichText::new(name.as_str()).monospace();
                let label = if changed { label.color(egui::Color32::YELLOW) } else { label };
                let response = ui.label(label);
                if let Some(d) = description {
                    response.on_hover_text(d);
                }
                let value = c.game_cvar(name).or_else(|| crate::cvars::engine_default(name).map(str::to_string)).unwrap_or_default();
                let text = match &mut editor.editing {
                    Some((n, text)) if n == name => text,
                    // Others show their value; what is typed in one goes
                    // once it has the focus.
                    _ => &mut value.clone(),
                };
                let edit = ui.add(egui::TextEdit::singleline(text).desired_width(180.0));
                if edit.gained_focus() {
                    editor.editing = Some((name.clone(), value.clone()));
                }
                if edit.lost_focus() {
                    if let Some((n, text)) = editor.editing.take()
                        && n == *name
                        && text != value
                    {
                        c.set_game(name, text);
                    }
                }
                if ui.add_enabled(changed, egui::Button::new(crate::i18n::tr("Default"))).on_hover_text(crate::cvars::default(name).or_else(|| crate::cvars::engine_default(name).map(str::to_string)).unwrap_or_default()).clicked() {
                    c.game.remove(name);
                    editor.editing = None;
                }
                ui.end_row();
            }
        });
    });
}

/// The game's Network tab (`tab_settings_network.qc`): used from the next
/// join.
fn network_settings(ui: &mut egui::Ui, c: &mut crate::config::Config) {
    egui::Grid::new("network").num_columns(2).show(ui, |ui| {
        ui.label(crate::i18n::tr("Net graph"));
        game_check(ui, c, "shownetgraph", "Show", false);
        ui.end_row();
        ui.label(crate::i18n::tr("Network speed")).on_hover_text("_cl_rate");
        let rate = c.rate();
        let speeds = [(8000, "Low"), (24000, "Medium"), (64000, "High"), (128000, "Unlimited")];
        let shown = speeds.iter().find(|(r, _)| *r == rate).map_or_else(|| format!("{rate} B/s"), |(_, t)| t.to_string());
        egui::ComboBox::from_id_salt("_cl_rate").selected_text(shown).show_ui(ui, |ui| {
            for (r, title) in speeds {
                if ui.selectable_label(rate == r, title).clicked() {
                    c.set_game("_cl_rate", r.to_string());
                }
            }
        });
        ui.end_row();
        ui.label(crate::i18n::tr("Input packets/s"));
        game_slider(ui, c, "cl_netfps", 20.0..=125.0, 1.0, 72.0);
        ui.end_row();
        ui.label(crate::i18n::tr("HTTP downloads"));
        game_slider(ui, c, "cl_curl_maxdownloads", 1.0..=5.0, 1.0, 5.0);
        ui.end_row();
        ui.label(crate::i18n::tr("Download speed (KiB/s)"));
        game_slider(ui, c, "cl_curl_maxspeed", 100.0..=10000.0, 100.0, 10000.0);
        ui.end_row();
        ui.label(crate::i18n::tr("Client UDP port")).on_hover_text(crate::i18n::tr("cl_port: keep 0 (any port) unless a firewall needs a fixed one"));
        let mut port = c.game_number("cl_port", 0.0) as i64;
        if ui.add(egui::DragValue::new(&mut port).range(0..=65535)).changed() {
            c.set_game("cl_port", port.to_string());
        }
        ui.end_row();
    });
}

/// The game's Interface tab (`tab_settings_interface.qc`, without its
/// menu skins, languages and big-print font), DarkPlaces' info lines and
/// the console's chat and notify lines (`infobar`, `chat`).
fn interface_settings(ui: &mut egui::Ui, c: &mut crate::config::Config) {
    // Left: counters and waypoints; right: the HUD, radar and messages.
    two_columns(ui, |ui, part| {
        if part == 0 {
            egui::Grid::new("interface").num_columns(2).show(ui, |ui| {
                ui.label(crate::i18n::tr("Language")).on_hover_text("prvm_language");
                language_choice(ui, c);
                ui.end_row();
                ui.label(crate::i18n::tr("Frame rate"));
                game_choice(ui, c, "showfps", &[(0, "Hidden"), (1, "Frames per second"), (2, "Milliseconds per frame")], 0.0);
                ui.end_row();
                ui.label(crate::i18n::tr("Clock"));
                ui.horizontal(|ui| {
                    game_check(ui, c, "showtime", "Time", false);
                    game_check(ui, c, "showdate", "Date", false);
                });
                ui.end_row();
                ui.label(crate::i18n::tr("Speedometer"));
                ui.horizontal(|ui| {
                    game_check(ui, c, "cl_showspeed", "Show", false);
                    ui.add_enabled_ui(c.game_number("cl_showspeed", 0.0) != 0.0, |ui| {
                        game_choice(ui, c, "cl_showspeed_unit", &[(0, "qu/s (hidden)"), (1, "qu/s"), (2, "m/s"), (3, "km/h"), (4, "mph"), (5, "knots")], 0.0);
                        game_check(ui, c, "cl_showspeed_z", "Vertical too", false);
                    });
                });
                ui.end_row();
                ui.label(crate::i18n::tr("Accelerometer"));
                ui.horizontal(|ui| {
                    game_check(ui, c, "cl_showacceleration", "Show", false);
                    ui.add_enabled_ui(c.game_number("cl_showacceleration", 0.0) != 0.0, |ui| {
                        game_slider(ui, c, "cl_showacceleration_scale", 1.0..=10.0, 0.5, 5.0);
                        game_check(ui, c, "cl_showacceleration_z", "Vertical too", false);
                    });
                });
                ui.end_row();
                ui.label(crate::i18n::tr("Pressed keys"));
                game_choice(ui, c, "cl_showpressedkeys", &[(0, "Never"), (1, "When spectating"), (2, "Always")], 1.0);
                ui.end_row();
                // Rexuiz 2026-12 (`sbar_ammo_warning`, its game settings).
                ui.label(crate::i18n::tr("Low ammo warning"));
                game_choice(ui, c, "sbar_ammo_warning", &[(-1, "Never"), (0, "When the server asks"), (1, "Under the crosshair"), (2, "Centred message")], 0.0);
                ui.end_row();
                // The game's HUD & Waypoints dialog (`dialog_hud.qc`): the
                // waypoint sprites ([`crate::markers`]).
                ui.label(crate::i18n::tr("Waypoints")).on_hover_text(crate::i18n::tr("cl_hidewaypoints: 1 hides the fixed ones (bases, control points), 2 all"));
                game_choice(ui, c, "cl_hidewaypoints", &[(0, "All"), (1, "Team waypoints only"), (2, "None")], 0.0);
                ui.end_row();
                let shown = c.game_number("cl_hidewaypoints", 0.0) == 0.0;
                ui.label(crate::i18n::tr("Power-up glow")).on_hover_text(crate::i18n::tr("viewer_powerup_glow: strength glows blue and the shield purple, on servers that offer it"));
                game_check(ui, c, "viewer_powerup_glow", "Show", true);
                ui.end_row();
                ui.label(crate::i18n::tr("Names over players")).on_hover_text(crate::i18n::tr("cl_shownames: the name of the player you point at"));
                game_choice(ui, c, "cl_shownames", &[(0, "Never"), (1, "Your team in team games"), (2, "Always")], 1.0);
                ui.end_row();
                ui.label(crate::i18n::tr("Country flags before names")).on_hover_text(crate::i18n::tr("viewer_name_flags: each player's flag before the name over them"));
                game_check(ui, c, "viewer_name_flags", "Show", false);
                ui.end_row();
                ui.label(crate::i18n::tr("Country flags on players")).on_hover_text(crate::i18n::tr("viewer_player_flags: each player's flag on their back, on servers that offer it"));
                game_check(ui, c, "viewer_player_flags", "Show", true);
                ui.end_row();
                ui.label(crate::i18n::tr("Waypoint scale"));
                ui.add_enabled_ui(shown, |ui| game_slider(ui, c, "g_waypointsprite_scale", 0.5..=1.5, 0.01, 1.0));
                ui.end_row();
                ui.label(crate::i18n::tr("Waypoint alpha"));
                ui.add_enabled_ui(shown, |ui| game_slider(ui, c, "g_waypointsprite_alpha", 0.1..=1.0, 0.01, 1.0));
                ui.end_row();
            });
        } else {
            egui::Grid::new("interface 2").num_columns(2).show(ui, |ui| {
                // The dialog's status bar backgrounds ([`crate::hud::Backgrounds`]).
                ui.label(crate::i18n::tr("HUD")).on_hover_text(crate::i18n::tr("viewsize: 110 drops the panels' backgrounds, 120 the whole status bar"));
                game_choice(ui, c, "viewsize", &[(100, "With backgrounds"), (110, "Without backgrounds"), (120, "Hidden")], 100.0);
                ui.end_row();
                let backgrounds = c.game_number("viewsize", 100.0) <= 100.0;
                ui.label(crate::i18n::tr("Background alpha"));
                ui.add_enabled_ui(backgrounds, |ui| game_slider(ui, c, "sbar_alpha_bg", 0.0..=1.0, 0.05, 0.8));
                ui.end_row();
                ui.label(crate::i18n::tr("Background colour")).on_hover_text(crate::i18n::tr("Without teams"));
                ui.add_enabled_ui(backgrounds, |ui| {
                    ui.horizontal(|ui| {
                        for (name, label, fallback) in [("sbar_color_bg_r", "R", 0.0), ("sbar_color_bg_g", "G", 0.25), ("sbar_color_bg_b", "B", 0.17)] {
                            ui.label(label);
                            game_slider(ui, c, name, 0.0..=1.0, 0.01, fallback);
                        }
                    });
                });
                ui.end_row();
                ui.label(crate::i18n::tr("Team colour")).on_hover_text(crate::i18n::tr("sbar_color_bg_team: how much of your team's colour, in team games"));
                ui.add_enabled_ui(backgrounds, |ui| game_slider(ui, c, "sbar_color_bg_team", 0.1..=1.0, 0.05, 0.5));
                ui.end_row();
                // The dialog's team radar ([`crate::radar`]), with its other
                // cvars; `m` (`radar`) shows the big one.
                ui.label(crate::i18n::tr("Team radar")).on_hover_text(crate::i18n::tr("cl_teamradar; the radar command (m) shows the whole map"));
                game_choice(ui, c, "cl_teamradar", &[(0, "Never"), (1, "Team games"), (2, "Always")], 1.0);
                ui.end_row();
                let radar = c.game_number("cl_teamradar", 1.0) != 0.0;
                ui.label(crate::i18n::tr("Radar position"));
                ui.add_enabled_ui(radar, |ui| {
                    let corners = [
                        ("Left top", "0 0"),
                        ("Left middle", "0 0.5"),
                        ("Left bottom", "0 1"),
                        ("Middle top", "0.5 0"),
                        ("Middle bottom", "0.5 1"),
                        ("Right top", "1 0"),
                        ("Right middle", "1 0.5"),
                        ("Right bottom", "1 1"),
                    ];
                    game_vector_choice(ui, c, "cl_teamradar_position", &corners);
                });
                ui.end_row();
                ui.label(crate::i18n::tr("Radar size"));
                ui.add_enabled_ui(radar, |ui| {
                    let sizes = [("Small (96)", "96 96"), ("Normal (128)", "128 128"), ("Large (192)", "192 192"), ("Huge (256)", "256 256")];
                    game_vector_choice(ui, c, "cl_teamradar_size", &sizes);
                });
                ui.end_row();
                ui.label(crate::i18n::tr("Radar turns"));
                ui.add_enabled_ui(radar, |ui| {
                    game_choice(ui, c, "cl_teamradar_rotation", &[(0, "With the view"), (1, "West up"), (2, "South up"), (3, "East up"), (4, "North up")], 0.0);
                });
                ui.end_row();
                ui.label(crate::i18n::tr("Radar zoom")).on_hover_text(crate::i18n::tr("cl_teamradar_zoommode: the part of the map it covers"));
                ui.add_enabled_ui(radar, |ui| {
                    game_choice(ui, c, "cl_teamradar_zoommode", &[(0, "Near, whole map when zooming"), (1, "Whole map, near when zooming"), (2, "Always near"), (3, "Always whole map")], 0.0);
                });
                ui.end_row();
                ui.label(crate::i18n::tr("Show binds")).on_hover_text(crate::i18n::tr("How messages name a command's key"));
                game_choice(ui, c, "sbar_showbinds", &[(0, "Actions"), (1, "Bound keys"), (2, "Both")], 1.0);
                ui.end_row();
                ui.label(crate::i18n::tr("Chat lines"));
                ui.horizontal(|ui| {
                    game_slider(ui, c, "con_chat", 0.0..=20.0, 1.0, crate::chat::CHAT_LINES as f32);
                    ui.label("for");
                    game_slider(ui, c, "con_chattime", 1.0..=120.0, 1.0, crate::chat::CHAT_TIME);
                    ui.label("s");
                });
                ui.end_row();
                ui.label(crate::i18n::tr("Notify lines"));
                ui.horizontal(|ui| {
                    game_slider(ui, c, "con_notify", 0.0..=20.0, 1.0, crate::chat::NOTIFY_LINES as f32);
                    ui.label("for");
                    game_slider(ui, c, "con_notifytime", 1.0..=60.0, 1.0, crate::chat::NOTIFY_TIME);
                    ui.label("s");
                });
                ui.end_row();
            });
        }
    });
}

fn game_settings(ui: &mut egui::Ui, c: &mut crate::config::Config, dirs: &[std::path::PathBuf], crosshairs: &mut Option<Vec<(String, egui::TextureHandle)>>) {
    egui::Grid::new("game settings").num_columns(2).show(ui, |ui| {
        ui.label(crate::i18n::tr("Zoom factor"));
        ui.add(egui::Slider::new(&mut c.zoom_factor, 2.0..=16.0).step_by(0.5)).on_hover_text("cl_zoomfactor");
        ui.end_row();
        ui.label(crate::i18n::tr("Zoom speed"));
        ui.horizontal(|ui| {
            let mut instant = c.zoom_speed < 0.0;
            if !instant {
                ui.add(egui::Slider::new(&mut c.zoom_speed, 1.0..=8.0).step_by(0.5)).on_hover_text("cl_zoomspeed");
            }
            if ui.checkbox(&mut instant, crate::i18n::tr("Instant")).changed() {
                c.zoom_speed = if instant { -1.0 } else { 3.5 };
            }
        });
        ui.end_row();
        ui.label("");
        let mut slower = c.zoom_sensitivity < 1.0;
        if ui.checkbox(&mut slower, crate::i18n::tr("Decreased sensitivity when zoomed")).on_hover_text("cl_zoomsensitivity").changed() {
            c.zoom_sensitivity = if slower { 0.0 } else { 1.0 };
        }
        ui.end_row();
        ui.label("");
        let mut nex = !c.nex_zoom_disabled;
        if ui.checkbox(&mut nex, crate::i18n::tr("Nex secondary fire zooms")).on_hover_text("cl_nex_secondary_zoom_disable").changed() {
            c.nex_zoom_disabled = !nex;
        }
        ui.end_row();
    });
    ui.separator();
    ui.label(crate::i18n::tr("Crosshair"));
    // The numbered pictures, then each weapon's own, by their style.
    let pictures = crosshairs.get_or_insert_with(|| {
        let vfs = crate::open_vfs(dirs).ok();
        let styles = (1..=21).map(|n| n.to_string()).chain(CROSSHAIR_WEAPONS.iter().map(|(w, _)| w.to_string()));
        styles
            .filter_map(|style| {
                let name = format!("gfx/crosshair{style}");
                let image = vfs.as_ref().and_then(|v| rexuiz_assets::image::load(v, &name)).or_else(|| crate::hud::embedded(&name))?;
                let pixels = egui::ColorImage::from_rgba_unmultiplied([image.width as usize, image.height as usize], &image.rgba);
                Some((style, ui.ctx().load_texture(&name, pixels, egui::TextureOptions::LINEAR)))
            })
            .collect()
    });
    let style = c.game_cvar("crosshair").unwrap_or_else(|| "1".into());
    let color = crosshair_tint(c, "crosshair");
    let numbered: Vec<&(String, egui::TextureHandle)> = pictures.iter().filter(|(s, _)| s.parse::<u32>().is_ok()).collect();
    if let Some(chosen) = crosshair_grid(ui, &numbered, style.trim(), color, Some(("0", "None"))) {
        c.set_game("crosshair", chosen);
    }
    egui::Grid::new("crosshair settings").num_columns(2).show(ui, |ui| {
        ui.label(crate::i18n::tr("Size"));
        game_slider(ui, c, "crosshair_size", 0.2..=4.0, 0.05, 1.0);
        ui.end_row();
        ui.label(crate::i18n::tr("Opacity"));
        game_slider(ui, c, "crosshair_color_alpha", 0.0..=1.0, 0.01, 1.0);
        ui.end_row();
        ui.label(crate::i18n::tr("Colour"));
        let mut rgb = [c.game_number("crosshair_color_red", 1.0), c.game_number("crosshair_color_green", 0.0), c.game_number("crosshair_color_blue", 0.0)];
        if ui.color_edit_button_rgb(&mut rgb).changed() {
            for (name, v) in ["crosshair_color_red", "crosshair_color_green", "crosshair_color_blue"].iter().zip(rgb) {
                c.set_game(name, format!("{}", (v * 100.0).round() / 100.0));
            }
        }
        ui.end_row();
        ui.label("");
        game_check(ui, c, "crosshair_per_weapon", "Per weapon crosshairs", false);
        ui.end_row();
        ui.label("");
        game_check(ui, c, "crosshair_color_override", "... in the colour above", false);
        ui.end_row();
    });
    if c.game_number("crosshair_per_weapon", 0.0) != 0.0 {
        weapon_crosshair(ui, c, pictures);
    }
}

/// The weapons with a crosshair of their own (`crosshair_<weapon>*` in
/// the game's config), with the menu's titles.
const CROSSHAIR_WEAPONS: [(&str, &str); 16] = [
    ("laser", "Laser"),
    ("shotgun", "Shotgun"),
    ("uzi", "Machine Gun"),
    ("grenadelauncher", "Mortar"),
    ("electro", "Electro"),
    ("crylink", "Crylink"),
    ("nex", "Nex"),
    ("hagar", "Hagar"),
    ("rocketlauncher", "Rocket Launcher"),
    ("porto", "Port-O-Launch"),
    ("minstanex", "MinstaNex"),
    ("hook", "Grappling Hook"),
    ("hlac", "Heavy Laser Assault Cannon"),
    ("tuba", "@!#%'n Tuba"),
    ("campingrifle", "Rifle"),
    ("fireball", "Fireball"),
];

/// The colour of the crosshair cvars `prefix_color_*` (red when unset).
fn crosshair_tint(c: &crate::config::Config, prefix: &str) -> egui::Color32 {
    let channel = |n: &str, f: f32| (c.game_number(&format!("{prefix}_color_{n}"), f).clamp(0.0, 1.0) * 255.0) as u8;
    egui::Color32::from_rgb(channel("red", 1.0), channel("green", 0.0), channel("blue", 0.0))
}

/// The crosshairs' pictures to pick from, tinted `color`, `current`
/// marked, with a text choice first (its value and title); returns the
/// style clicked.
fn crosshair_grid(ui: &mut egui::Ui, pictures: &[&(String, egui::TextureHandle)], current: &str, color: egui::Color32, first: Option<(&str, &str)>) -> Option<String> {
    let mut chosen = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(2.0, 2.0);
        if let Some((value, title)) = first
            && ui.selectable_label(current == value, title).clicked()
        {
            chosen = Some(value.to_string());
        }
        for (style, texture) in pictures {
            let image = egui::Image::new((texture.id(), egui::vec2(28.0, 28.0))).tint(color);
            let button = egui::Button::image(image).selected(current == style).min_size(egui::vec2(34.0, 34.0));
            if ui.add(button).on_hover_text(format!("crosshair {style}")).clicked() {
                chosen = Some(style.clone());
            }
        }
    });
    chosen
}

/// The crosshair of one weapon, picked in a list (`crosshair_<weapon>`:
/// empty for its own picture, else a number; its `_size` and
/// `_color_alpha` factors and its colour, unless the common colour
/// overrides it).
fn weapon_crosshair(ui: &mut egui::Ui, c: &mut crate::config::Config, pictures: &[(String, egui::TextureHandle)]) {
    let id = egui::Id::unique("crosshair weapon");
    let mut weapon: usize = ui.data(|d| d.get_temp(id)).unwrap_or(6);
    ui.horizontal(|ui| {
        ui.label(crate::i18n::tr("Weapon"));
        egui::ComboBox::from_id_salt(id).selected_text(CROSSHAIR_WEAPONS[weapon].1).show_ui(ui, |ui| {
            for (i, (_, title)) in CROSSHAIR_WEAPONS.iter().enumerate() {
                ui.selectable_value(&mut weapon, i, *title);
            }
        });
    });
    ui.data_mut(|d| d.insert_temp(id, weapon));
    let name = CROSSHAIR_WEAPONS[weapon].0;
    let cvar = format!("crosshair_{name}");
    let override_color = c.game_number("crosshair_color_override", 0.0) != 0.0;
    let color = crosshair_tint(c, if override_color { "crosshair" } else { &cvar });
    // Its own picture first (an empty style), then the numbered ones.
    let style = c.game_cvar(&cvar).unwrap_or_default();
    let own = if style.trim().is_empty() { name } else { style.trim() };
    let mut choices: Vec<&(String, egui::TextureHandle)> = pictures.iter().filter(|(s, _)| s == name).collect();
    choices.extend(pictures.iter().filter(|(s, _)| s.parse::<u32>().is_ok()));
    if let Some(chosen) = crosshair_grid(ui, &choices, own, color, None) {
        c.set_game(&cvar, if chosen == name { String::new() } else { chosen });
    }
    egui::Grid::new("weapon crosshair").num_columns(2).show(ui, |ui| {
        ui.label(crate::i18n::tr("Size"));
        game_slider(ui, c, &format!("{cvar}_size"), 0.1..=2.0, 0.05, 1.0);
        ui.end_row();
        ui.label(crate::i18n::tr("Opacity"));
        game_slider(ui, c, &format!("{cvar}_color_alpha"), 0.0..=1.0, 0.01, 1.0);
        ui.end_row();
        if !override_color {
            ui.label(crate::i18n::tr("Colour"));
            let names = ["red", "green", "blue"].map(|n| format!("{cvar}_color_{n}"));
            let mut rgb = [c.game_number(&names[0], 1.0), c.game_number(&names[1], 0.0), c.game_number(&names[2], 0.0)];
            if ui.color_edit_button_rgb(&mut rgb).changed() {
                for (n, v) in names.iter().zip(rgb) {
                    c.set_game(n, format!("{}", (v * 100.0).round() / 100.0));
                }
            }
            ui.end_row();
        }
    });
    ui.small(crate::i18n::tr("Size and opacity multiply the ones above."));
}

/// Settings > Game > Weapon settings (`dialog_weapons`): the priority
/// list, the switch on pickup, the gun on the server, the models.
fn weapon_settings(ui: &mut egui::Ui, c: &mut crate::config::Config) {
    ui.label(crate::i18n::tr("Weapon priority, best first")).on_hover_text(crate::i18n::tr("cl_weaponpriority: the server switches to the best weapon you carry by it"));
    let list = c.game_cvar("cl_weaponpriority").unwrap_or_default();
    let mut order: Vec<u32> = list.split_whitespace().filter_map(|w| w.parse().ok()).filter(|n| WEAPON_TITLES.iter().any(|(w, _)| w == n)).collect();
    // The weapons the list leaves out go last (`weapon_fix_order`).
    for (n, _) in WEAPON_TITLES {
        if !order.contains(&n) {
            order.push(n);
        }
    }
    let mut moved = None;
    egui::Grid::new("weapon priority").num_columns(3).striped(true).show(ui, |ui| {
        for (i, n) in order.iter().enumerate() {
            ui.label(WEAPON_TITLES.iter().find(|(w, _)| w == n).map_or("?", |(_, t)| *t));
            if ui.add_enabled(i > 0, egui::Button::new(crate::i18n::tr("Up"))).clicked() {
                moved = Some((i, i - 1));
            }
            if ui.add_enabled(i + 1 < order.len(), egui::Button::new(crate::i18n::tr("Down"))).clicked() {
                moved = Some((i, i + 1));
            }
            ui.end_row();
        }
    });
    if let Some((a, b)) = moved {
        order.swap(a, b);
        c.set_game("cl_weaponpriority", order.iter().map(u32::to_string).collect::<Vec<_>>().join(" "));
    }
    ui.separator();
    egui::Grid::new("weapon settings").num_columns(2).show(ui, |ui| {
        ui.label("");
        game_check(ui, c, "cl_autoswitch", "Auto switch weapons on pickup", false);
        ui.end_row();
        ui.label(crate::i18n::tr("Weapon opacity"));
        game_slider(ui, c, "cl_gunalpha", 0.05..=1.0, 0.05, 1.0);
        ui.end_row();
        ui.label(crate::i18n::tr("Align"));
        game_choice(ui, c, "cl_gunalign", &[(1, "Right"), (2, "Left"), (3, "Center or right"), (4, "Center or left")], 3.0);
        ui.end_row();
        ui.label("");
        game_check(ui, c, "cl_gunalign_force_center", "Force center position", false);
        ui.end_row();
        ui.label("");
        game_check(ui, c, "cl_showweaponspawns", "Weapon location hint", false);
        ui.end_row();
        ui.label(crate::i18n::tr("Simple items"));
        game_choice(ui, c, "cl_simpleitems", &[(0, "Off"), (1, "On"), (2, "Luma")], 0.0);
        ui.end_row();
        ui.label("");
        game_check(ui, c, "cl_brightskins", "Bright player skins", false);
        ui.end_row();
        // `cl_*model`: each weapon's model, from its DLC.
        let models: [(usize, &str, &[(i32, &str)]); 8] = [
            (0, "Nex", &[(0, "Default"), (1, "Classic"), (2, "Nexuiz 1.1"), (-1, "Xonotic")]),
            (1, "Laser", &[(0, "Default"), (1, "Xonotic")]),
            (2, "Mortar", &[(0, "Default"), (1, "Xonotic"), (-1, "Nexuiz 2.3")]),
            (3, "Rocket Launcher", &[(0, "Default"), (1, "Xonotic"), (2, "QuanRL"), (-1, "Nexuiz 2.3")]),
            (4, "Hagar", &[(0, "Default"), (1, "Xonotic"), (-1, "Nexuiz 2.3")]),
            (5, "Shotgun", &[(0, "Default"), (-1, "Nexuiz 2.3"), (-2, "Nexuiz 1.1")]),
            (6, "Machine Gun", &[(0, "Default"), (-1, "Nexuiz 2.3"), (-2, "Nexuiz 1.1")]),
            (7, "Electro", &[(0, "Default"), (-1, "Nexuiz 2.3")]),
        ];
        for (i, weapon, choices) in models {
            ui.label(crate::i18n::trf("{} model", &[&weapon]));
            let now = c.weapon_models[i];
            let shown = choices.iter().find(|(n, _)| *n == now).map_or("?", |(_, t)| t);
            egui::ComboBox::from_id_salt(crate::config::WEAPON_MODEL_CVARS[i]).selected_text(shown).show_ui(ui, |ui| {
                for (n, title) in choices {
                    if ui.selectable_label(now == *n, *title).clicked() {
                        c.weapon_models[i] = *n;
                    }
                }
            });
            ui.end_row();
        }
    });
    ui.small(crate::i18n::tr("Models, simple items and bright skins come from DLCs, loaded when you next join or start a map."));
}

/// How far the menus' pointer moves for a Joy-Con turn of `yaw` and
/// `pitch` (radians, left and up positive) over `dt` seconds on a screen
/// `width` points wide, at `speed` (`viewer_joycon_pointer`, 1 = a fast
/// sweep of about 70 degrees crosses the screen). Like a mouse's
/// acceleration: under 0.03 rad/s nothing (hand tremor), slow turns move
/// it down to a fifth as far per degree, for small buttons.
fn pointer_step(yaw: f32, pitch: f32, dt: f32, width: f32, speed: f32) -> egui::Vec2 {
    let rate = (yaw * yaw + pitch * pitch).sqrt() / dt;
    if rate < 0.03 {
        return egui::Vec2::ZERO;
    }
    let gain = (rate / 1.5).clamp(0.2, 1.0);
    egui::vec2(-yaw, -pitch) * (width / 1.2) * gain * speed
}

/// The Switch 2 Joy-Cons (Android): connect, what they do, and their aim.
fn joycon_settings(ui: &mut egui::Ui, c: &mut crate::config::Config) {
    use crate::joycon::Status;
    ui.label(crate::i18n::tr("Joy-Cons (Switch 2)"));
    ui.horizontal_wrapped(|ui| {
        let status = crate::joycon::status();
        let busy = matches!(status, Status::Searching | Status::Permission);
        if ui.add_enabled(!busy, egui::Button::new(crate::i18n::tr("Connect"))).clicked() {
            crate::joycon::connect();
        }
        ui.label(match status {
            Status::Off => "Press the small pairing button on the Joy-Con's rail, then Connect.".into(),
            Status::Permission => "Allow Nearby devices (or Location) when Android asks.".into(),
            Status::BluetoothOff => "Turn Bluetooth on, then Connect.".into(),
            Status::LocationOff => "Android 11 and older find Bluetooth devices only with Location on.".into(),
            Status::Searching => "Searching: press the pairing button on the Joy-Con's rail.".into(),
            Status::Connected(right, left) => format!(
                "Connected: {}. Point it at the ceiling and press Home to set the aim; + opens the menu.",
                match (right, left) {
                    (true, true) => "right and left",
                    (true, false) => "right",
                    _ => "left",
                }
            ),
            Status::Failed(e) => crate::i18n::trf("Failed: {}", &[&e]),
        });
    });
    ui.end_row();
    // What the Joy-Cons send, live: to try them without a game.
    let readout = crate::joycon::readout();
    if !readout.is_empty() || matches!(crate::joycon::status(), Status::Connected(..)) {
        ui.label("");
        ui.vertical(|ui| {
            if readout.is_empty() {
                ui.small(crate::i18n::tr("No report received yet."));
            }
            for line in readout {
                ui.label(egui::RichText::new(line).monospace().small());
            }
        });
        ui.end_row();
        ui.ctx().request_repaint();
    }
    ui.label(crate::i18n::tr("Joy-Con menu pointer"));
    ui.add(egui::Slider::new(&mut c.joycon_pointer, 0.2..=3.0).step_by(0.1));
    ui.end_row();
    ui.label(crate::i18n::tr("Joy-Con sensitivity"));
    ui.add(egui::Slider::new(&mut c.joycon_sensitivity, 0.2..=4.0).step_by(0.1));
    ui.end_row();
    ui.label("");
    ui.checkbox(&mut c.joycon_invert, crate::i18n::tr("Invert Joy-Con pitch"));
    ui.end_row();
}

/// The binds: each command with its keys; a click on one waits for the
/// key or button to bind (Esc cancels), the cross removes a key.
fn controls_settings(ui: &mut egui::Ui, c: &mut crate::config::Config, binding: &mut Option<String>, labels: &std::collections::HashMap<String, String>) {
    let shown = |key: &str| match labels.get(key) {
        Some(label) if !label.eq_ignore_ascii_case(key) => format!("{label} ({key})"),
        _ => key.to_string(),
    };
    egui::ScrollArea::vertical().id_salt("controls").max_height(320.0).show(ui, |ui| {
        egui::Grid::new("controls").num_columns(2).striped(true).show(ui, |ui| {
            for (command, what) in crate::config::BINDABLE.iter().chain(crate::config::VIEWER_BINDABLE.iter()) {
                ui.label(crate::i18n::tr(what));
                ui.horizontal(|ui| {
                    for key in c.keys_for(command) {
                        ui.label(egui::RichText::new(shown(&key)).monospace());
                        if ui.small_button("×").on_hover_text(crate::i18n::tr("Unbind")).clicked() {
                            c.binds.remove(&key);
                        }
                    }
                    let waiting = binding.as_deref() == Some(*command);
                    let text = if waiting { crate::i18n::tr("Press a key…") } else { "+" };
                    if ui.add(egui::Button::new(text).selected(waiting)).on_hover_text(crate::i18n::tr("Bind a key or a mouse button")).clicked() {
                        *binding = if waiting { None } else { Some(command.to_string()) };
                    }
                });
                ui.end_row();
            }
        });
    });
    ui.horizontal(|ui| {
        if ui.button(crate::i18n::tr("Default keys")).clicked() {
            c.binds = crate::config::default_binds();
        }
        ui.small(crate::i18n::tr("Keys go by their place on the keyboard."));
    });
}

/// The graphics presets: name and the settings they set.
fn presets() -> [(&'static str, crate::render::Quality, bool, bool); 4] {
    use crate::render::Quality;
    let high = Quality::default();
    [
        // As `--low`, without scorch marks.
        ("Low", Quality { picmip: 4, picmip_world: 16, lightmaps: false, sky: false, ..high }, true, false),
        ("Medium", Quality { picmip: 1, picmip_world: 1, ..high }, true, true),
        // The defaults.
        ("High", high, true, true),
        ("Ultra", Quality { anisotropy: 16, ..high }, true, true),
    ]
}

/// The graphics settings, applied when the next map loads (the renderer
/// is built with them): a preset, then each setting.
/// No game data found (no map in the game directories): the base
/// packages from the Rexuiz mirrors ([`crate::gamedata`]), on a click
/// (430 MB: not without asking, on a phone's data plan), with the
/// progress; once there, the maps are listed again.
/// Where the next screenshot goes: `screenshots/rexuizNNNN.jpg` in the
/// user folder (`~/.rexuiz/data`), the first number free, as DarkPlaces
/// names them (`scr_screenshot_name`, JPEG by default).
fn screenshot_path() -> Option<std::path::PathBuf> {
    let dir = crate::config::path()?.parent()?.join("screenshots");
    std::fs::create_dir_all(&dir).ok()?;
    (0..10000).map(|n| dir.join(format!("rexuiz{n:04}.jpg"))).find(|p| !p.exists())
}

/// The viewer's update in the main menu: offered when a newer release is
/// there, then its download; nothing while checking or when up to date (a
/// failed check only goes to the log, the game works without it).
fn update_banner(ui: &mut egui::Ui, progress: &crate::update::Progress, base: &str) {
    use crate::update::State;
    let state = progress.lock().map(|s| s.clone()).unwrap_or_default();
    let own = crate::update::BUILD.unwrap_or("?");
    let notice = egui::Color32::from_rgb(120, 200, 255);
    match state {
        // A failed check (offline) only goes to the log.
        State::Off | State::Checking | State::Latest | State::Failed(_) => {}
        State::Available(release, error) => {
            ui.add_space(6.0);
            if let Some(e) = &error {
                ui.colored_label(egui::Color32::from_rgb(255, 120, 100), crate::i18n::trf("Update: {}", &[e]));
            }
            ui.horizontal(|ui| {
                ui.colored_label(notice, crate::i18n::trf("A new version is available: build {} (this is {}).", &[&release.build, &own]));
                if ui.button(crate::i18n::tr("Update")).clicked() {
                    match crate::update::download_dir() {
                        Some(dir) => crate::update::start(base.to_string(), release, dir, progress.clone()),
                        None => *progress.lock().unwrap() = State::Available(release, Some(crate::i18n::tr("no folder to download to").into())),
                    }
                }
            });
        }
        State::Downloading(done, total) => {
            ui.add_space(6.0);
            let mb = |n: u64| n as f32 / 1_048_576.0;
            let text = match total {
                Some(total) if total > 0 => crate::i18n::trf("Downloading the update: {} of {} MB", &[&format!("{:.1}", mb(done)), &format!("{:.1}", mb(total))]),
                _ => crate::i18n::trf("Downloading the update: {} MB", &[&format!("{:.1}", mb(done))]),
            };
            ui.add(egui::ProgressBar::new(total.map_or(0.0, |t| done as f32 / t.max(1) as f32)).text(text));
            ui.ctx().request_repaint();
        }
        State::Installing => {
            ui.add_space(6.0);
            ui.colored_label(notice, crate::i18n::tr("Confirm the update in Android's window (the game closes and the new version replaces it)."));
        }
    }
}

fn game_data_panel(ui: &mut egui::Ui, menus: &mut Menus, options: &mut crate::Options) {
    use crate::gamedata::State;
    ui.strong(crate::i18n::tr("Game data"));
    let state = menus.download.as_ref().and_then(|p| p.lock().ok().map(|s| s.clone())).unwrap_or_default();
    let dir = crate::gamedata::install_dir();
    match (&state, &dir) {
        (_, None) => {
            ui.label(crate::i18n::tr("No game data, and no home directory to put it in."));
        }
        (State::Idle, Some(dir)) => {
            ui.label(crate::i18n::trf("The Rexuiz game data was not found. It can be downloaded (about 430 MB) to {}.", &[&dir.display()]));
            if ui.button(crate::i18n::tr("Download the game data")).clicked() {
                menus.download = Some(crate::gamedata::start(dir.clone()));
            }
        }
        (State::Index, _) => {
            ui.label(crate::i18n::tr("Looking for a mirror..."));
            ui.ctx().request_repaint();
        }
        (State::Files { done, total, current }, _) => {
            let mb = |b: u64| b as f32 / 1_048_576.0;
            let fraction = if *total > 0 { *done as f32 / *total as f32 } else { 0.0 };
            ui.add(egui::ProgressBar::new(fraction).text(format!("{current}: {:.0} of {:.0} MB", mb(*done), mb(*total))));
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        }
        (State::Done, Some(dir)) => {
            ui.label(crate::i18n::tr("The game data is there."));
            if !options.dirs.contains(dir) {
                options.dirs.insert(0, dir.clone());
            }
            menus.maps = None;
            menus.base_found = None;
            menus.download = None;
        }
        (State::Failed(e), Some(dir)) => {
            ui.colored_label(egui::Color32::from_rgb(255, 120, 100), crate::i18n::trf("The download failed: {}", &[e]));
            if ui.button(crate::i18n::tr("Try again")).clicked() {
                menus.download = Some(crate::gamedata::start(dir.clone()));
            }
        }
    }
}

/// The graphics settings; `actions` is given in a game, for the button
/// that applies them at once.
/// The panel width, in points, from which a long settings section shows
/// in two columns: each keeps room for a label and a slider.
const TWO_COLUMNS_WIDTH: f32 = 760.0;

/// A long settings section in two columns side by side when the panel
/// is at least [`TWO_COLUMNS_WIDTH`] wide, else one under the other:
/// `part` draws part 0 (left, first) and part 1 (right, second).
fn two_columns(ui: &mut egui::Ui, mut part: impl FnMut(&mut egui::Ui, usize)) {
    if ui.available_width() < TWO_COLUMNS_WIDTH {
        part(ui, 0);
        part(ui, 1);
        return;
    }
    ui.columns(2, |cols| {
        for (n, col) in cols.iter_mut().enumerate() {
            col.vertical(|ui| part(ui, n));
        }
    });
}

fn graphics_settings(ui: &mut egui::Ui, options: &mut crate::Options, actions: Option<&mut Vec<Action>>) {
    // Left: quality and effects; right: colours and frame rate.
    ui.small(crate::i18n::tr("Point at an option to see what it does and costs. Measured on an Intel UHD 630 at 2560 × 1440; other graphics chips differ."));
    two_columns(ui, |ui, part| if part == 0 { graphics_quality(ui, options) } else { graphics_video(ui, &mut options.config) });
    match actions {
        Some(actions) => {
            if ui.button(crate::i18n::tr("Apply now")).on_hover_text(crate::i18n::tr("Rebuilds the textures and the map's drawing")).clicked() {
                actions.push(Action::ApplyGraphics);
            }
            ui.small(crate::i18n::tr("Particles and scorch marks change when the next map loads."));
        }
        None => {
            ui.small(crate::i18n::tr("Applied when a map loads."));
        }
    }
}

/// [`graphics_settings`]' left part: the preset, texture detail,
/// antialiasing and filtering, and the effects.
fn graphics_quality(ui: &mut egui::Ui, options: &mut crate::Options) {
    let q = &mut options.quality;
    let current = presets()
        .into_iter()
        .find(|(_, pq, p, d)| (pq.picmip, pq.picmip_world, pq.lightmaps, pq.sky, pq.anisotropy, *p, *d) == (q.picmip, q.picmip_world, q.lightmaps, q.sky, q.anisotropy, options.particles, options.decals))
        .map_or("Custom", |p| p.0);
    let detail = |n: u32| match n {
        0 => "Full".to_string(),
        1 => "Half".to_string(),
        n => format!("1/{}", 1u32 << n.min(16)),
    };
    egui::Grid::new("graphics settings").num_columns(2).show(ui, |ui| {
        named(ui, "preset", crate::i18n::tr("Preset"));
        egui::ComboBox::from_id_salt("graphics preset").selected_text(current).show_ui(ui, |ui| {
            for (name, quality, particles, decals) in presets() {
                if ui.selectable_label(current == name, name).clicked() {
                    // Antialiasing, gloss, relief and reflections are
                    // chosen on their own.
                    let now = &options.quality;
                    options.quality = crate::render::Quality { samples: now.samples, gloss: now.gloss, relief: now.relief, water: now.water, ..quality };
                    options.particles = particles;
                    options.decals = decals;
                }
            }
        });
        ui.end_row();
        let q = &mut options.quality;
        for (label, cvar, value, levels) in [("Model textures", "gl_picmip", &mut q.picmip, [0, 1, 2, 3, 4]), ("Map textures", "gl_picmip_world", &mut q.picmip_world, [0, 1, 2, 3, 16])] {
            named(ui, cvar, crate::i18n::tr(label));
            egui::ComboBox::from_id_salt(label).selected_text(detail(*value)).show_ui(ui, |ui| {
                for n in levels {
                    ui.selectable_value(value, n, detail(n));
                }
            });
            ui.end_row();
        }
        // `vid_samples` (applied when a map loads) and `r_fxaa` (at
        // once), one choice as in the game's menu; only the counts the
        // GPU offers.
        // `viewer_graphics_api`, read when the window opens.
        named(ui, "viewer_graphics_api", crate::i18n::tr("Graphics API"));
        let api = crate::render::GraphicsApi::from_cvar(&options.config.game_cvar("viewer_graphics_api").unwrap_or_default());
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("graphics api").selected_text(crate::i18n::tr(api.label())).show_ui(ui, |ui| {
                for choice in crate::render::GraphicsApi::available() {
                    if ui.selectable_label(api == choice, crate::i18n::tr(choice.label())).clicked() {
                        options.config.set_game("viewer_graphics_api", choice.cvar().to_string());
                    }
                }
            });
            // Cut at the column's edge: a long name pushed the whole
            // column under the next one. Whole when pointed at.
            ui.add(egui::Label::new(crate::i18n::tr("In use: {}").replace("{}", &options.adapter)).truncate()).on_hover_text(crate::i18n::tr("A change applies at the next start."));
        });
        ui.end_row();
        named(ui, "vid_samples", crate::i18n::tr("Antialiasing"));
        let fxaa = options.config.game_number("r_fxaa", 0.0) != 0.0;
        let shown = match (fxaa, options.quality.samples) {
            (true, _) => "FXAA".to_string(),
            (false, 1) => "Off".to_string(),
            (false, n) => format!("{n}× multisampling"),
        };
        egui::ComboBox::from_id_salt("antialiasing").selected_text(shown).show_ui(ui, |ui| {
            let mut choices = vec![(false, 1, "Off".to_string()), (true, 1, "FXAA".to_string())];
            choices.extend(options.multisample.iter().map(|&n| (false, n, format!("{n}× multisampling"))));
            for (f, n, title) in choices {
                if ui.selectable_label((fxaa, options.quality.samples) == (f, n) || (fxaa && f), title).clicked() {
                    options.quality.samples = n;
                    options.config.set_game("r_fxaa", u8::from(f).to_string());
                }
            }
        });
        ui.end_row();
        // `gl_texturecompression`, from the next map.
        named(ui, "gl_texturecompression", crate::i18n::tr("Texture compression"));
        game_float_choice(ui, &mut options.config, "gl_texturecompression", &[("Off", "0"), ("Fast", "1"), ("High quality", "2")], 0.0);
        ui.end_row();
        let q = &mut options.quality;
        named(ui, "gl_texture_anisotropy", crate::i18n::tr("Texture filtering"));
        egui::ComboBox::from_id_salt("anisotropy").selected_text(format!("{}×", q.anisotropy)).show_ui(ui, |ui| {
            for n in [1, 2, 4, 8, 16] {
                ui.selectable_value(&mut q.anisotropy, n, format!("{n}×"));
            }
        });
        ui.end_row();
    });
    ui.horizontal_wrapped(|ui| {
        let q = &mut options.quality;
        for (cvar, value, label) in [
            ("mod_q3bsp_nolightmaps", &mut q.lightmaps, crate::i18n::tr("Lightmaps")),
            ("r_sky", &mut q.sky, crate::i18n::tr("Sky")),
            ("cl_particles", &mut options.particles, crate::i18n::tr("Particles")),
            ("cl_decals", &mut options.decals, crate::i18n::tr("Scorch marks")),
            ("r_shadow_gloss", &mut q.gloss, crate::i18n::tr("Gloss")),
            ("r_glsl_offsetmapping", &mut q.relief, crate::i18n::tr("Relief textures")),
            ("r_water", &mut q.water, crate::i18n::tr("Water reflections")),
        ] {
            explain(ui.checkbox(value, label), cvar);
        }
    });
    let c = &mut options.config;
    // The Video tab's advanced effect limits, applied at once (fewer is
    // faster on a phone).
    ui.add_space(6.0);
    egui::Grid::new("effect settings").num_columns(2).show(ui, |ui| {
        named(ui, "cl_particles_quality", crate::i18n::tr("Particle quality"));
        game_slider(ui, c, "cl_particles_quality", 0.1..=1.0, 0.05, 1.0);
        ui.end_row();
        named(ui, "cl_nogibs", crate::i18n::tr("Gibs"));
        game_float_choice(ui, c, "cl_nogibs", &[("Lots", "0"), ("Many", "0.5"), ("Few", "0.75"), ("None", "1")], 0.0);
        ui.end_row();
        named(ui, "cl_gibs_maxcount", crate::i18n::tr("Gibs count"));
        game_slider(ui, c, "cl_gibs_maxcount", 0.0..=100.0, 10.0, 100.0);
        ui.end_row();
        game_check(ui, c, "cl_casings", "Casings", false);
        game_slider(ui, c, "cl_casings_maxcount", 0.0..=100.0, 10.0, 30.0);
        ui.end_row();
        named(ui, "cl_decals_max", crate::i18n::tr("Scorch marks"));
        game_slider(ui, c, "cl_decals_max", 64.0..=1024.0, 64.0, 4096.0);
        ui.end_row();
        named(ui, "cl_decals_time", crate::i18n::tr("Marks time"));
        game_slider(ui, c, "cl_decals_time", 1.0..=20.0, 1.0, 20.0);
        ui.end_row();
    });
}

/// [`graphics_settings`]' right part: the game's Video tab's colour and
/// frame rate settings, and bloom, applied at once.
fn graphics_video(ui: &mut egui::Ui, c: &mut crate::config::Config) {
    egui::Grid::new("video settings").num_columns(2).show(ui, |ui| {
        // Lower draws the 3D view with fewer pixels, stretched to the
        // window: faster on weak GPUs and high-density phone screens.
        named(ui, "r_viewscale", crate::i18n::tr("Resolution scale"));
        game_slider(ui, c, "r_viewscale", 0.1..=1.0, 0.02, 1.0);
        ui.end_row();
        named(ui, "cl_maxfps", crate::i18n::tr("Max FPS"));
        ui.horizontal(|ui| {
            let mut fps = c.game_number("cl_maxfps", 0.0);
            let mut unlimited = fps <= 0.0;
            if !unlimited && ui.add(egui::Slider::new(&mut fps, 20.0..=500.0).step_by(5.0)).on_hover_text("cl_maxfps").changed() {
                c.set_game("cl_maxfps", format!("{fps}"));
            }
            if ui.checkbox(&mut unlimited, crate::i18n::tr("No limit")).changed() {
                c.set_game("cl_maxfps", if unlimited { "0" } else { "125" }.into());
            }
        });
        ui.end_row();
        for (label, name, range, step, fallback) in [
            ("Brightness", "v_brightness", 0.0..=0.5, 0.02, 0.0),
            ("Contrast", "v_contrast", 1.0..=3.0, 0.05, 1.0),
            ("Gamma", "v_gamma", 0.5..=2.0, 0.05, 1.0),
            ("Contrast boost", "v_contrastboost", 1.0..=5.0, 0.1, 1.0),
            ("Saturation", "r_glsl_saturation", 0.5..=2.0, 0.05, 1.0),
            ("Ambient light", "r_ambient", 0.0..=20.0, 1.0, 0.0),
            // The screen tint from water, damage and powerups.
            ("Tint effect", "gl_polyblend", 0.0..=1.0, 0.05, 1.0),
            ("Motion blur", "r_motionblur", 0.0..=1.0, 0.1, 0.0),
            ("Damage blur", "r_damageblur", 0.0..=1.0, 0.1, 0.0),
        ] {
            named(ui, name, crate::i18n::tr(label));
            game_slider(ui, c, name, range, step, fallback);
            ui.end_row();
        }
    });
    // `r_bloom` (the Video tab's Advanced): bright parts glow.
    game_check(ui, c, "r_bloom", "Bloom", false);
    // `r_shadow_realtime_dlight`: explosions, shots and trails light what
    // is around them, on the graphics chip's time.
    game_check(ui, c, "r_shadow_realtime_dlight", "Realtime dynamic lighting", false);
}

/// The display settings: fullscreen, its resolution and the window's size.
fn display_settings(ui: &mut egui::Ui, window: &Window, display: &mut Display) {
    let mut full = window.fullscreen().is_some();
    if ui.checkbox(&mut full, crate::i18n::tr("Fullscreen (Alt+Enter)")).changed() {
        toggle_fullscreen(window, display);
    }
    let label = |m: Option<(u32, u32, u32)>| match m {
        Some((w, h, mhz)) => format!("{w} × {h}, {} Hz", (mhz + 500) / 1000),
        None => crate::i18n::tr("Desktop").to_string(),
    };
    egui::Grid::new("display settings").num_columns(2).show(ui, |ui| {
        ui.label(crate::i18n::tr("Fullscreen resolution"));
        let before = display.mode;
        egui::ComboBox::from_id_salt("fullscreen resolution").selected_text(label(display.mode)).show_ui(ui, |ui| {
            ui.selectable_value(&mut display.mode, None, label(None));
            for m in video_modes(window) {
                ui.selectable_value(&mut display.mode, Some(m), label(Some(m)));
            }
        });
        // Applied at once when already fullscreen.
        if display.mode != before && window.fullscreen().is_some() {
            window.set_fullscreen(Some(fullscreen(window, display)));
        }
        ui.end_row();
        ui.label(crate::i18n::tr("Window size"));
        let size = window.inner_size();
        let screen = window.current_monitor().map_or((size.width, size.height), |m| (m.size().width, m.size().height));
        let current = format!("{} × {}", size.width, size.height);
        ui.add_enabled_ui(window.fullscreen().is_none(), |ui| {
            egui::ComboBox::from_id_salt("window size").selected_text(current).show_ui(ui, |ui| {
                for (w, h) in window_sizes(screen) {
                    if ui.selectable_label((size.width, size.height) == (w, h), format!("{w} × {h}")).clicked() {
                        let _ = window.request_inner_size(winit::dpi::PhysicalSize::new(w, h));
                    }
                }
            });
        });
        ui.end_row();
    });
}

use crate::graphics_help::explain;
use crate::render::Gpu;
use crate::serverlist;
use crate::{App, Options, Start};

/// The egui side of the window: the context, the winit input and the
/// wgpu painter.
struct Ui {
    ctx: egui::Context,
    state: egui_winit::State,
    painter: egui_wgpu::Renderer,
    /// Texture changes of frames not drawn (no surface frame: a resize,
    /// macOS's first Retina frames), applied with the next one drawn.
    /// Dropped, a later partial update of the font atlas would find no
    /// texture and egui-wgpu panic.
    pending: egui::TexturesDelta,
}

/// A join running in its thread: what it says it does, and its result.
struct Joining {
    /// What is joined: a server, or a demo.
    start: Start,
    status: mpsc::Receiver<String>,
    said: String,
    task: JoinHandle<anyhow::Result<(crate::client::Connection, rexuiz_assets::Vfs)>>,
}

/// What the loading screen says of a game being built.
fn loading_text(what: &Start) -> String {
    match what {
        Start::Map(map) | Start::Host(map) => format!("loading {map}"),
        Start::Join(server) => format!("loading the map of {server}"),
        Start::Demo(name) => format!("loading the map of demo {name}"),
        Start::Menu | Start::DemoFile(..) => String::new(),
    }
}

/// A joined game or a demo being built on a thread of its own: a second or
/// more for a large map's files, while the loading screen still draws.
struct Building {
    said: String,
    task: JoinHandle<anyhow::Result<App>>,
}

/// What a click in a menu asks for, done once the frame is drawn.
enum Action {
    Resume,
    /// The map editor's panel: add an entity of this class.
    EditorAdd(String),
    /// The map editor's panel: give the selection these keys.
    EditorKeys(Vec<(String, String)>),
    EditorClose,
    /// The map editor's panel: a new box brush where the crosshair is.
    EditorBox,
    /// The map editor's Save (Ctrl+S): its text into the `.map`.
    EditorSave,
    /// The map editor's panel: this texture on the brush's aimed side,
    /// or on all its sides.
    EditorTexture(String, bool),
    /// Vote for a map vote's slot ([`crate::mapvote`]).
    VoteMap(usize),
    /// Leave the game for the main menu.
    Leave,
    Quit,
    Join(SocketAddr),
    Map(String),
    /// Host the map (its name, without `maps/`) with the Create tab's
    /// settings, and join it ([`crate::server`]).
    Host(String),
    /// Start a campaign level on Rexuiz's dedicated server and join it.
    Campaign(crate::campaign::Start),
    /// Load the saved game of a slot (1 to 14) and join it
    /// ([`crate::saves`]).
    LoadGame(u32),
    /// Save the hosted game in one of the player's slots (1 to 10).
    SaveGame(u32),
    /// Play a demo: its file, its name, and whether as a timedemo.
    PlayDemo(std::path::PathBuf, String, bool),
    /// The demo played: pause or go on, seek, change its speed.
    Demo(DemoControl),
    /// Send the chat line: to the team, the text.
    Say(bool, String),
    /// Close the chat line without sending.
    CloseChat,
    /// Run a line typed in the console.
    Console(String),
    /// Draw the game with the graphics settings now.
    ApplyGraphics,
}

/// Lines the console keeps (`CON_TEXTSIZE` holds about as many).
const CONSOLE_LINES: usize = 2000;

/// The console (`console.c`): the lines printed, newest last, and the
/// input line with the commands typed before.
#[derive(Default)]
struct Console {
    open: bool,
    lines: std::collections::VecDeque<String>,
    input: String,
    history: Vec<String>,
    /// The command recalled with Up, counted back from the newest.
    recall: Option<usize>,
}

impl Console {
    fn print(&mut self, line: impl Into<String>) {
        self.lines.push_back(line.into());
        while self.lines.len() > CONSOLE_LINES {
            self.lines.pop_front();
        }
    }
}

/// `words` as one console command again, a word with a space or a
/// semicolon quoted.
fn command_text(words: &[String]) -> String {
    words
        .iter()
        .map(|w| if w.is_empty() || w.contains([' ', ';', '"']) { format!("\"{}\"", w.replace('"', "'")) } else { w.clone() })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A server browse running in its thread ([`serverlist::browse_watched`]):
/// the servers that answered so far, best ping first.
struct Browse {
    updates: mpsc::Receiver<Vec<serverlist::Entry>>,
    servers: Vec<serverlist::Entry>,
    task: JoinHandle<()>,
    /// Set to stop the browse early (the menu closed it).
    stop: Arc<AtomicBool>,
}

impl Browse {
    /// Ask the masters for 8 seconds, as `net_slist` does.
    fn start() -> Self {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let task = std::thread::spawn(move || {
            let mut sent = std::time::Instant::now();
            let mut last = 0;
            let result = serverlist::browse_watched(&serverlist::MASTERS, &[], 8.0, &serverlist::Params::default(), &mut |list| {
                let answered = list.answered();
                // A new list four times a second, when it changed.
                if answered.len() != last && sent.elapsed().as_secs_f32() > 0.25 {
                    last = answered.len();
                    sent = std::time::Instant::now();
                    let _ = tx.send(answered.into_iter().cloned().collect());
                }
                !stopped.load(Ordering::Relaxed)
            });
            match result {
                Ok(list) => {
                    let _ = tx.send(list.answered().into_iter().cloned().collect());
                }
                Err(e) => eprintln!("server list: {e}"),
            }
        });
        Self { updates: rx, servers: Vec::new(), task, stop }
    }

    /// Take the thread's news; true while it runs.
    fn poll(&mut self) -> bool {
        while let Ok(servers) = self.updates.try_recv() {
            self.servers = servers;
        }
        !self.task.is_finished()
    }
}

impl Drop for Browse {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// The demo controls (`pausedemo`, `rewind`, `slowmo`).
#[derive(Debug, Clone, Copy, PartialEq)]
enum DemoControl {
    TogglePause,
    /// `rewind SECONDS`: forward when positive, back when negative (the
    /// demo is read again from its start).
    Seek(f64),
    /// `slowmo`: the speed, 1 as recorded.
    Speed(f32),
    /// The demo player's previous (`false`) or next demo.
    Track(bool),
}

/// The demo player's buttons (`demo_hud_draw`): picture, what it does
/// (`None`: not ported) and its tip.
const DEMO_HUD_BUTTONS: [(&str, Option<DemoControl>, &str); 7] = [
    ("gfx/demo_previoustrack", Some(DemoControl::Track(false)), "Previous demo"),
    ("gfx/demo_fastbackward", Some(DemoControl::Seek(-30.0)), "30 s back"),
    ("gfx/demo_pause", Some(DemoControl::TogglePause), "Pause or play"),
    ("gfx/demo_fastforward", Some(DemoControl::Seek(30.0)), "30 s ahead"),
    ("gfx/demo_nexttrack", Some(DemoControl::Track(true)), "Next demo"),
    ("gfx/demo_stop", None, "Stop (Esc)"),
    ("gfx/demo_record", None, "Record a video: not ported"),
];

/// The speeds the demo controls offer.
const DEMO_SPEEDS: [f32; 6] = [0.25, 0.5, 1.0, 1.5, 2.0, 4.0];

/// What [`Shell::host`] starts.
/// The map editor's panel: what it edits now.
#[derive(Default)]
struct EditorPanel {
    /// The selection the keys are of.
    selected: Option<crate::editor::Selected>,
    /// Its keys as the file has them, to see a change made elsewhere.
    shown: Vec<(String, String)>,
    /// Its keys being edited.
    keys: Vec<(String, String)>,
    /// The texture list's filter, and whether a pick goes on every side.
    filter: String,
    whole: bool,
    /// Thumbnails made (`None`: no picture), by picture name.
    thumbnails: std::collections::HashMap<String, Option<egui::TextureHandle>>,
}

/// A thumbnail's size in points, and how many are made in a frame at
/// most (the rest the next frames).
const THUMBNAIL: f32 = 64.0;
const THUMBNAILS_PER_FRAME: usize = 6;

/// `image` cut down to `size` pixels a side at most (nearest pixel).
fn thumbnail_pixels(image: &rexuiz_assets::image::Image, size: u32) -> egui::ColorImage {
    let (w, h) = (image.width.clamp(1, size), image.height.clamp(1, size));
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let (sx, sy) = (x * image.width / w, y * image.height / h);
            let i = ((sy * image.width + sx) * 4) as usize;
            rgba.extend_from_slice(image.rgba.get(i..i + 4).unwrap_or(&[255, 0, 255, 255]));
        }
    }
    egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba)
}

/// The map editor's panel ([`EditorPanel`]): the palette of entities to
/// add where the crosshair is, and the selection's keys to edit.
fn editor_panel(ctx: &egui::Context, panel: &mut EditorPanel, game: &crate::App, actions: &mut Vec<Action>) {
    egui::Window::new(crate::i18n::tr("Map editor")).id(egui::Id::unique("editor panel")).anchor(egui::Align2::RIGHT_TOP, egui::vec2(-8.0, 8.0)).resizable(false).collapsible(false).show(ctx, |ui| {
        ui.label(crate::i18n::tr("Add where the crosshair is:"));
        egui::ScrollArea::vertical().id_salt("palette").max_height(220.0).show(ui, |ui| {
            for (group, classes) in crate::editor::palette() {
                egui::CollapsingHeader::new(crate::i18n::tr(group)).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for class in classes {
                            if ui.small_button(&class).clicked() {
                                actions.push(Action::EditorAdd(class));
                            }
                        }
                    });
                });
            }
        });
        ui.horizontal(|ui| {
            if ui.button(crate::i18n::tr("New box (B)")).clicked() {
                actions.push(Action::EditorBox);
            }
            if ui.button(crate::i18n::tr("Save (Ctrl+S)")).clicked() {
                actions.push(Action::EditorSave);
            }
        });
        ui.separator();
        if panel.selected.is_none() {
            ui.label(crate::i18n::tr("Nothing selected: aim at an entity and click."));
        } else {
            ui.label(crate::i18n::tr("Keys of the selection:"));
            let mut remove = None;
            egui::Grid::new("editor keys").num_columns(3).show(ui, |ui| {
                for (i, (k, v)) in panel.keys.iter_mut().enumerate() {
                    ui.add_sized([120.0, 20.0], egui::TextEdit::singleline(k));
                    ui.add_sized([180.0, 20.0], egui::TextEdit::singleline(v));
                    if ui.small_button("X").clicked() {
                        remove = Some(i);
                    }
                    ui.end_row();
                }
            });
            if let Some(i) = remove {
                panel.keys.remove(i);
            }
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::tr("New key")).clicked() {
                    panel.keys.push((String::new(), String::new()));
                }
                if ui.button(crate::i18n::tr("Apply")).clicked() {
                    actions.push(Action::EditorKeys(panel.keys.clone()));
                }
            });
        }
        // A brush: its aimed side's texture, and the others to choose.
        if let Some(current) = game.editor_side_texture() {
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Texture:"));
                ui.monospace(&current);
            });
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut panel.filter).hint_text(crate::i18n::tr("Filter")).desired_width(160.0));
                ui.checkbox(&mut panel.whole, crate::i18n::tr("Every side"));
            });
            let filter = panel.filter.to_ascii_lowercase();
            let list: Vec<&(String, String)> = game.editor_textures().iter().filter(|(n, _)| n.to_ascii_lowercase().contains(&filter)).collect();
            let per_row = 5;
            let mut made = 0;
            egui::ScrollArea::vertical().id_salt("textures").max_height(THUMBNAIL * 3.5).show_rows(ui, THUMBNAIL + 6.0, list.len().div_ceil(per_row), |ui, rows| {
                for row in rows {
                    ui.horizontal(|ui| {
                        for (name, image) in list.iter().skip(row * per_row).take(per_row) {
                            let thumbnail = match panel.thumbnails.get(image) {
                                Some(t) => t.clone(),
                                None if made < THUMBNAILS_PER_FRAME => {
                                    made += 1;
                                    let t = game.editor_picture(image).map(|i| ctx.load_texture(image.as_str(), thumbnail_pixels(&i, THUMBNAIL as u32), egui::TextureOptions::LINEAR));
                                    panel.thumbnails.insert(image.clone(), t.clone());
                                    t
                                }
                                None => {
                                    ctx.request_repaint();
                                    None
                                }
                            };
                            let size = egui::vec2(THUMBNAIL, THUMBNAIL);
                            let response = match &thumbnail {
                                Some(t) => ui.add(egui::Button::image(egui::Image::new(t).fit_to_exact_size(size)).selected(**name == current)),
                                None => ui.add_sized(size, egui::Button::new(egui::RichText::new(name.rsplit('/').next().unwrap_or(name)).small()).selected(**name == current)),
                            };
                            if response.on_hover_text(name.as_str()).clicked() {
                                actions.push(Action::EditorTexture(name.clone(), panel.whole));
                            }
                        }
                    });
                }
            });
        }
        ui.separator();
        if ui.button(crate::i18n::tr("Close (N)")).clicked() {
            actions.push(Action::EditorClose);
        }
    });
}

/// The map editor over the game ([`crate::editor`]): the selection's box
/// (`edges` from -1 to 1, y up), a card with what is selected and the
/// keys.
fn editor_overlay(ctx: &egui::Context, view: &crate::EditorView) {
    let (edges, selected) = (&view.edges, view.selected.as_deref());
    let screen = ctx.content_rect();
    let to_screen = |p: [f32; 2]| egui::pos2(screen.min.x + (p[0] + 1.0) / 2.0 * screen.width(), screen.min.y + (1.0 - p[1]) / 2.0 * screen.height());
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::unique("editor box")));
    // What the crosshair is on, thin and white, under the selection.
    for (a, b, _) in &view.hover_edges {
        painter.line_segment([to_screen(*a), to_screen(*b)], egui::Stroke::new(1.0, egui::Color32::from_white_alpha(200)));
    }
    // The crosshair, and what a click there selects beside it.
    let centre = screen.center();
    for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
        let d = egui::vec2(dx, dy);
        painter.line_segment([centre + d * 3.0, centre + d * 10.0], egui::Stroke::new(3.0, egui::Color32::from_black_alpha(160)));
        painter.line_segment([centre + d * 3.0, centre + d * 10.0], egui::Stroke::new(1.5, egui::Color32::WHITE));
    }
    if let Some(hover) = &view.hover {
        let at = centre + egui::vec2(14.0, 12.0);
        let font = egui::FontId::proportional(14.0);
        painter.text(at + egui::vec2(1.0, 1.0), egui::Align2::LEFT_TOP, hover, font.clone(), egui::Color32::BLACK);
        painter.text(at, egui::Align2::LEFT_TOP, hover, font, egui::Color32::WHITE);
    }
    // A brush's aimed side over its other edges, in cyan.
    for (a, b, side) in edges.iter().filter(|e| !e.2).chain(edges.iter().filter(|e| e.2)) {
        let colour = if *side { egui::Color32::from_rgb(60, 220, 255) } else { egui::Color32::from_rgb(255, 200, 40) };
        painter.line_segment([to_screen(*a), to_screen(*b)], egui::Stroke::new(2.0, colour));
    }
    egui::Area::new(egui::Id::unique("map editor")).anchor(egui::Align2::LEFT_BOTTOM, egui::vec2(8.0, -8.0)).interactable(false).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.strong(crate::i18n::tr("Map editor"));
            if view.dirty {
                ui.colored_label(egui::Color32::from_rgb(255, 200, 40), crate::i18n::tr("Unsaved changes: Ctrl+S saves them into the .map."));
            }
            ui.label(selected.unwrap_or(crate::i18n::tr("Nothing selected: aim at an entity and click.")));
            // Its properties, the first ones (the panel has them all).
            if selected.is_some() && !view.keys.is_empty() {
                const SHOWN: usize = 12;
                egui::Grid::new("editor card keys").num_columns(2).spacing([12.0, 0.0]).show(ui, |ui| {
                    for (k, v) in view.keys.iter().take(SHOWN) {
                        ui.monospace(k);
                        ui.monospace(if v.chars().count() > 48 { format!("{}…", v.chars().take(48).collect::<String>()) } else { v.clone() });
                        ui.end_row();
                    }
                });
                if view.keys.len() > SHOWN {
                    ui.small(crate::i18n::trf("and {} more", &[&(view.keys.len() - SHOWN)]));
                }
                ui.small(crate::i18n::tr("N: edit them"));
            }
            ui.small(crate::i18n::tr("Click, Enter: select · N: entities and keys · G: carry with the view · R, T: turn · Arrows, Page Up, Page Down: move · Insert: copy · Delete: delete · Backspace: undo · B: new box · Wheel, keypad + −: push the brush's cyan side"));
        });
    });
}

/// How often live mode looks at the map's file.
const LIVE_POLL: std::time::Duration = std::time::Duration::from_millis(250);
/// How long the file must stay unchanged before the map loads again.
const LIVE_SETTLE: std::time::Duration = std::time::Duration::from_millis(400);

/// Live mode ([`Shell::watch_live`]): a local map's file (its loose BSP
/// or the package holding it), loaded again whenever a build changes it.
struct Live {
    map: String,
    path: std::path::PathBuf,
    /// Modification time and size when loaded; `None` while missing.
    stamp: Option<(std::time::SystemTime, u64)>,
    checked: std::time::Instant,
    /// A different stamp seen, and since when it holds.
    changed: Option<(Option<(std::time::SystemTime, u64)>, std::time::Instant)>,
    /// `--camera` as given: put back once the map loads again (the
    /// reload starts at the camera's place).
    camera_start: Option<[f32; 5]>,
    /// The last change of the file seen, outlined for
    /// [`CHANGE_SHOWN`] seconds, and when.
    shown: Option<(crate::editor::MapChange, std::time::Instant)>,
    /// What the last changes were, the last last ([`CHANGE_LOG`] of
    /// them, each shown [`CHANGE_LOG_TIME`] seconds).
    log: Vec<(Vec<crate::editor::ChangeItem>, std::time::Instant)>,
}

/// Seconds a change of the file stays outlined, fading.
const CHANGE_SHOWN: f32 = 5.0;
/// Lines of the change log, and seconds each stays.
const CHANGE_LOG: usize = 6;
const CHANGE_LOG_TIME: f32 = 15.0;

/// A change's line in the log, in the menus' language.
fn change_line(items: &[crate::editor::ChangeItem]) -> String {
    use crate::editor::ChangeItem;
    use crate::i18n::trf;
    let words: Vec<String> = items
        .iter()
        .map(|i| match i {
            // One apart: languages differ in their plurals.
            ChangeItem::BrushesAdded(1) => crate::i18n::tr("+1 brush").to_string(),
            ChangeItem::BrushesRemoved(1) => crate::i18n::tr("−1 brush").to_string(),
            ChangeItem::Changed(c, 1) => trf("{} changed", &[c]),
            ChangeItem::BrushesAdded(n) => trf("+{} brushes", &[n]),
            ChangeItem::BrushesRemoved(n) => trf("−{} brushes", &[n]),
            ChangeItem::Added(c, n) => trf("+{} {}", &[n, c]),
            ChangeItem::Removed(c, n) => trf("−{} {}", &[n, c]),
            ChangeItem::Changed(c, n) => trf("{} {} changed", &[n, c]),
        })
        .collect();
    if words.is_empty() { crate::i18n::tr("the text only").to_string() } else { words.join(" · ") }
}

/// The file's last change over the game: what changed outlined green,
/// what went red, fading; the log of the last changes at the top left.
fn change_overlay(ctx: &egui::Context, live: &Live, game: &App) {
    let screen = ctx.content_rect();
    let to_screen = |p: [f32; 2]| egui::pos2(screen.min.x + (p[0] + 1.0) / 2.0 * screen.width(), screen.min.y + (1.0 - p[1]) / 2.0 * screen.height());
    if let Some((change, at)) = &live.shown {
        let age = at.elapsed().as_secs_f32();
        if age < CHANGE_SHOWN {
            // Blinking the first two seconds, then fading.
            let blink = if age < 2.0 { 0.55 + 0.45 * (age * 8.0).cos() } else { 1.0 - (age - 2.0) / (CHANGE_SHOWN - 2.0) };
            let a = (blink.clamp(0.0, 1.0) * 255.0) as u8;
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::unique("map changes")));
            for (edges, colour) in [(&change.removed_edges, egui::Color32::from_rgba_unmultiplied(255, 70, 60, a)), (&change.changed_edges, egui::Color32::from_rgba_unmultiplied(80, 255, 120, a))] {
                for (p, q) in game.project_edges(edges) {
                    painter.line_segment([to_screen(p), to_screen(q)], egui::Stroke::new(2.0, colour));
                }
            }
            ctx.request_repaint();
        }
    }
    let lines: Vec<_> = live.log.iter().filter(|(_, at)| at.elapsed().as_secs_f32() < CHANGE_LOG_TIME).collect();
    let follow = crate::editor::FOLLOW.load(std::sync::atomic::Ordering::Relaxed);
    egui::Area::new(egui::Id::unique("map change log")).anchor(egui::Align2::LEFT_TOP, egui::vec2(8.0, 8.0)).interactable(false).show(ctx, |ui| {
        for (items, at) in lines {
            let fade = (1.0 - (at.elapsed().as_secs_f32() - CHANGE_LOG_TIME + 3.0).max(0.0) / 3.0).clamp(0.0, 1.0);
            let text = egui::RichText::new(change_line(items)).color(egui::Color32::from_white_alpha((fade * 255.0) as u8)).background_color(egui::Color32::from_black_alpha((fade * 150.0) as u8));
            ui.label(text);
        }
        ui.small(egui::RichText::new(crate::i18n::tr(if follow { "V: the view follows the file's changes" } else { "V: the view stays put" })).color(egui::Color32::from_white_alpha(160)));
    });
}

impl Live {
    /// Whether the file reads as a map: a `.map` source that converts
    /// (with any textures), a BSP that parses; a package is taken as it
    /// is.
    fn check(path: &std::path::Path) -> anyhow::Result<()> {
        let lower = path.to_string_lossy().to_ascii_lowercase();
        if lower.ends_with(".map") {
            let text = std::fs::read_to_string(path)?;
            rexuiz_assets::mapfile::compile(&text, &mut |_| rexuiz_assets::mapfile::TextureInfo { contents: 1, flags: 0, size: [64.0, 64.0], drawn: true })?;
        } else if lower.ends_with(".bsp") {
            rexuiz_assets::bsp::Bsp::parse(&std::fs::read(path)?)?;
        }
        Ok(())
    }

    fn stamp(path: &std::path::Path) -> Option<(std::time::SystemTime, u64)> {
        let m = std::fs::metadata(path).ok()?;
        Some((m.modified().ok()?, m.len()))
    }
}

enum Hosting {
    /// The Create tab's match on this map.
    Map(String),
    Campaign(crate::campaign::Start),
    /// A saved game: its slot and its map.
    Load(u32, String),
}

/// The menus' state between frames.
#[derive(Default)]
struct Menus {
    /// The logo as an egui texture, made at the first menu.
    logo: Option<egui::TextureHandle>,
    /// The public list was asked for once, when the main menu opened.
    browsed: bool,
    /// The server list's filter: part of a name or a map, any case.
    filter: String,
    /// The display settings.
    display: Display,
    /// The server list's order: the column (0 name, 1 map, 2 game type,
    /// 3 players, 4 ping) and whether it goes down. At start: by players,
    /// most first.
    sort: (usize, bool),
    /// The main menu's tab.
    tab: MenuTab,
    /// The command waiting for a key in the Controls section.
    binding: Option<String>,
    /// Keys' labels on this keyboard's layout, by DarkPlaces name, as they
    /// were pressed (until then, the QWERTY name shows).
    labels: std::collections::HashMap<String, String>,
    /// The settings last written to the cfg file.
    saved: Option<crate::config::Config>,
    /// The server browse, once asked for.
    browse: Option<Browse>,
    /// The address typed in the main menu.
    address: String,
    /// The local maps, listed once.
    maps: Option<Vec<String>>,
    /// Whether Rexuiz's base packages are in a game folder
    /// ([`crate::gamedata::base_found`]), looked for once.
    base_found: Option<bool>,
    /// The base game data's download ([`crate::gamedata`]), once started.
    download: Option<crate::gamedata::Progress>,
    /// The last error, shown in the main menu until the next action.
    error: Option<String>,
    /// The viewer's own update ([`crate::update`]), asked for at launch.
    update: crate::update::Progress,
    /// The team selection (`menu_showteamselect`, F5) shows in the game
    /// menu.
    team_select: bool,
    /// The crosshairs' pictures for the Game settings, made once.
    crosshairs: Option<Vec<(String, egui::TextureHandle)>>,
    /// The player models for the Player settings, made once.
    player_models: Option<PlayerModels>,
    /// The Advanced settings editor's state.
    cvars: CvarEditor,
    /// The Demos tab: the demos found (read when the tab opens, or on
    /// Refresh) and the filter.
    demos: Option<Vec<(String, std::path::PathBuf)>>,
    demo_filter: String,
    /// The Create tab: the maps with their information (read when the
    /// tab opens), the map selected, and the dedicated server found.
    host_maps: Option<Vec<(String, crate::server::MapInfo)>>,
    host_map: Option<String>,
    host_folders: Option<Option<crate::server::Folders>>,
    /// The saved games, read when a list of them shows (`None` reads
    /// again), and the slot selected.
    saves: Option<Vec<crate::saves::Slot>>,
    save_slot: Option<u32>,
    /// The radio dialog is open (`cl_cmd showradio`).
    radio: bool,
    /// The Credits dialog while open: `rexuiz-credits.txt`'s lines and
    /// when it opened (it scrolls a line a second until touched).
    credits: Option<(Vec<String>, std::time::Instant, bool)>,
    /// The winner dialog while open, with `gfx/winner` once loaded
    /// (`None` inside: not yet; `Some(None)`: missing).
    winner: Option<Option<Option<egui::TextureHandle>>>,
    /// The map information dialog: the map it shows (`None` when closed)
    /// and that map's picture, loaded when it opens (`None` inside when
    /// no picture loads).
    host_info: Option<String>,
    host_picture: Option<(String, Option<egui::TextureHandle>)>,
    /// The Campaign: the progress read from the server's `campaign.cfg`
    /// (read again after a game) and the level selected.
    campaign_progress: Option<std::collections::BTreeMap<String, String>>,
    campaign_level: Option<usize>,
    /// The demo player's pictures: [`DEMO_HUD_BUTTONS`]' then
    /// `gfx/demo_play` (`None` for one not found).
    demo_hud_pics: Option<Vec<Option<egui::TextureHandle>>>,
    /// The map vote's pictures by name (`jpeg SLOT NAME` for the
    /// server's), `None` when not found; emptied after a vote.
    vote_pictures: std::collections::HashMap<String, Option<egui::TextureHandle>>,
}

pub struct Shell {
    options: Options,
    /// `record NAME`: the demo file the next join records to.
    record_next: Option<std::path::PathBuf>,
    /// `slowmo` for the demos played: kept from one demo to the next.
    demo_speed: f32,
    /// What to do once the window is open.
    start: Option<Start>,
    window: Option<Arc<Window>>,
    /// The window left its video mode for borderless fullscreen when it
    /// lost the focus ([`Shell::screen_mode_on_focus`]), to take it back
    /// with the focus.
    mode_left: bool,
    /// The GPU, while no game draws with it.
    gpu: Option<Gpu>,
    ui: Option<Ui>,
    game: Option<App>,
    /// The sound output, opened at the first game and kept for the next
    /// ones: `None` before, `Some(None)` without a device.
    audio: Option<Option<(crate::audio::SharedMixer, crate::audio_out::Output)>>,
    /// The game menu is open over the game.
    menu_open: bool,
    /// The menu's music (`menu_cdtrack`) was asked for since the last
    /// game: asked once each time the menus are back.
    menu_music: bool,
    /// The download of the menu music's DLC (`music_intro`), once a run;
    /// when it ends, the music is asked for again.
    music_fetch: Option<std::thread::JoinHandle<()>>,
    /// `viewer_menu_music` as last seen, to follow its changes.
    menu_music_wanted: Option<bool>,
    /// The Joy-Con's pointer in the menus (points), and its clicks for
    /// the next frame.
    joy_pointer: Option<egui::Pos2>,
    joy_events: Vec<egui::Event>,
    /// The text field with the focus, and whether the menus are laid out
    /// above the on-screen keyboard for it (Android).
    keyboard_lift: Option<(egui::Id, bool)>,
    /// When the pointer last moved, and until when it holds still (a
    /// click's press shakes the Joy-Con).
    joy_moved: Option<std::time::Instant>,
    joy_hold: Option<std::time::Instant>,
    /// Alt is held (for Alt+Enter).
    alt: bool,
    /// Ctrl held: Ctrl+S saves the map editor's changes.
    ctrl: bool,
    /// When the next game frame may be drawn (`cl_maxfps`).
    next_frame: std::time::Instant,
    /// The chat line being typed: to the team (`messagemode2`), the text.
    typing: Option<(bool, String)>,
    /// The console, open or not.
    console: Console,
    menus: Menus,
    joining: Option<Joining>,
    building: Option<Building>,
    /// Live mode: the local map's file, watched for a new build.
    live: Option<Live>,
    /// The map editor's panel (N): entities to add, the selection's keys.
    editor_panel: Option<EditorPanel>,
    /// The server the player hosts, stopped when the game ends.
    hosted: Option<crate::server::Hosted>,
    /// The hosted campaign's progress file, watched for its end
    /// (`menu_cmd campaign_won`, a menu command the server cannot reach
    /// here): the campaign, the file, when it was last written, and when
    /// to look again.
    campaign_watch: Option<(&'static crate::campaign::Campaign, std::path::PathBuf, Option<std::time::SystemTime>, std::time::Instant)>,
    /// A game to build after the next frame (which says it is loading):
    /// the map, or the joined connection and its data.
    load: Option<(Start, Option<(crate::client::Connection, rexuiz_assets::Vfs)>)>,
    /// The loading frame was drawn: build now.
    load_shown: bool,
}

impl Shell {
    pub fn new(options: Options, start: Start) -> Self {
        let saved = Some(options.config.clone());
        let mode = options.config.fullscreen_mode;
        let mut shell = Self {
            options,
            record_next: None,
            demo_speed: 1.0,
            start: Some(start),
            window: None,
            mode_left: false,
            gpu: None,
            ui: None,
            game: None,
            audio: None,
            menu_open: false,
            menu_music: false,
            music_fetch: None,
            menu_music_wanted: None,
            joy_pointer: None,
            joy_events: Vec::new(),
            keyboard_lift: None,
            joy_moved: None,
            joy_hold: None,
            alt: false,
            ctrl: false,
            next_frame: std::time::Instant::now(),
            typing: None,
            console: Console::default(),
            menus: Menus { display: Display { mode }, sort: (3, true), ..Menus::default() },
            joining: None,
            building: None,
            live: None,
            editor_panel: None,
            hosted: None,
            campaign_watch: None,
            load: None,
            load_shown: false,
        };
        shell.menus.saved = saved;
        // The game's cvar defaults, for the menus and the server's
        // questions (again at each game, once the data is there).
        if let Ok(vfs) = crate::open_vfs(&shell.options.dirs) {
            crate::cvars::load(&vfs);
        }
        if shell.options.config.update_check {
            shell.menus.update = crate::update::check(shell.options.config.update_url.clone());
        }
        shell
    }

    /// One console command: the viewer's own, a saved cvar or bind, else
    /// the server's when on one (`Cmd_ForwardToServer`).
    /// Where demos are looked for: the user directory's game data, then
    /// the game data folders.
    fn demo_dirs(&self) -> Vec<std::path::PathBuf> {
        let mut dirs: Vec<std::path::PathBuf> = crate::demo::user_dir().into_iter().collect();
        for d in &self.options.dirs {
            if !dirs.contains(d) {
                dirs.push(d.clone());
            }
        }
        dirs
    }

    fn run_console(&mut self, words: &[String], event_loop: &ActiveEventLoop) {
        let Some(first) = words.first() else { return };
        let rest = words[1..].join(" ");
        match first.as_str() {
            "clear" => self.console.lines.clear(),
            "echo" => self.console.print(rest),
            "toggleconsole" => self.console.open = false,
            "help" | "cmdlist" => {
                for line in [
                    "The viewer's commands: clear, echo, help, quit, disconnect, connect HOST:PORT, map NAME,",
                    "name NAME, color SHIRT PANTS, bind KEY COMMAND, unbind KEY, unbindall, set NAME VALUE,",
                    "playdemo NAME, timedemo NAME, record NAME (before joining), stop.",
                    "Saved cvars (type one to see its value): ",
                ] {
                    self.console.print(line);
                }
                let names: Vec<&str> = self.options.config.cvars().into_iter().map(|(n, _)| n).collect();
                self.console.print(names.join(" "));
                self.console.print("On a server, other commands go to it (kill, ready, vote, cmd ...).");
            }
            "quit" | "exit" => self.act(Action::Quit, event_loop),
            // `cmd X`: X to the server as it is (`CL_ForwardToServer_f`).
            "cmd" => match self.game.as_mut().filter(|g| g.on_server()) {
                Some(game) => game.forward(&command_text(&words[1..])),
                None => self.console.print("cmd: not on a server"),
            },
            // The game's aliases (`vyes`, `spec`, `team_auto`...).
            name if crate::config::alias(name).is_some() => match self.game.as_mut().filter(|g| g.on_server()) {
                Some(game) => {
                    let commands = crate::config::alias(name).unwrap_or_default();
                    for (i, command) in commands.iter().enumerate() {
                        // The words typed after the alias (`$*`).
                        let args = if i + 1 == commands.len() { command_text(&words[1..]) } else { String::new() };
                        game.forward(&if args.is_empty() { command.to_string() } else { format!("{command} {args}") });
                    }
                }
                None => self.console.print(format!("{name}: not on a server")),
            },
            // The touch controls' menu button (`*menu`, Escape).
            "togglemenu" if self.game.is_some() => {
                self.menu_open = true;
                self.menus.tab = MenuTab::Game;
                if let Some(game) = &mut self.game {
                    game.release_input();
                }
            }
            "menu_showteamselect" if self.game.as_ref().is_some_and(App::on_server) => {
                self.menus.team_select = true;
                self.menu_open = true;
                if let Some(game) = &mut self.game {
                    game.release_input();
                }
            }
            "screenshot" => match self.window.is_some().then(screenshot_path).flatten() {
                Some(path) => {
                    let gpu = self.game.as_ref().and_then(App::gpu).or(self.gpu.as_ref());
                    match gpu {
                        Some(gpu) => gpu.screenshot.set(Some(path)),
                        None => self.console.print("screenshot: nothing is drawn yet"),
                    }
                }
                None => self.console.print("screenshot: no folder to write to"),
            },
            // The game's `radar` alias (`cl_cmd radar`, and the legacy
            // `ons_map`): the big team radar.
            "radar" | "ons_map" if self.game.is_some() => {
                if let Some(game) = &mut self.game {
                    game.radar_shown = !game.radar_shown;
                }
            }
            // `quickload`: the last quick save (`quickloadslot`), on the
            // game's own program; `load slotN` and `save slotN` too.
            // `CD_f`: the music (the radio's Off is `cd reset`).
            "cd" => match crate::music::Cd::parse(words) {
                Some(cd) => match &mut self.game {
                    Some(game) => game.music(cd),
                    None => {
                        let mixer = self.mixer();
                        if let (Some(mixer), Ok(vfs)) = (mixer, crate::open_local(&self.options.dirs, &[MENU_MUSIC_DLC]))
                            && let Ok(mut m) = mixer.lock()
                        {
                            crate::music::command(&mut m, &vfs, cd);
                        }
                    }
                },
                None => self.console.print("cd: play|loop NAME [START], stop, reset, remap NAME..."),
            },
            // `cl_cmd`: the client game code's commands, those of the
            // server's game menu (`cl_cmd showradio`).
            "cl_cmd" => match words.get(1).map(String::as_str) {
                Some("showradio") => {
                    self.menus.radio = true;
                    self.menu_open = true;
                    if let Some(game) = &mut self.game {
                        game.release_input();
                    }
                }
                Some(_) => self.run_console(&words[1..], event_loop),
                None => {}
            },
            "quickload" => {
                let data = self.menus.host_folders.clone().flatten().or_else(|| server_folders(&self.options)).map(|f| f.data());
                let config = data.and_then(|d| std::fs::read_to_string(d.join("config.cfg")).ok()).unwrap_or_default();
                self.act(Action::LoadGame(crate::saves::quick_slot(&config)), event_loop);
            }
            "load" | "save" if words.len() >= 2 => match words[1].trim_start_matches("slot").trim_end_matches(".sav").parse::<u32>() {
                Ok(n) if first == "load" && (1..=crate::saves::SLOTS).contains(&n) => self.act(Action::LoadGame(n), event_loop),
                Ok(n) if first == "save" && (1..=crate::saves::PLAYER_SLOTS).contains(&n) => self.act(Action::SaveGame(n), event_loop),
                _ => self.console.print(format!("{first} slotN: a slot from 1 to {}", if first == "load" { crate::saves::SLOTS } else { crate::saves::PLAYER_SLOTS })),
            },
            "disconnect" => self.act(Action::Leave, event_loop),
            // The demo controls, as DarkPlaces' console has them.
            "pausedemo" => self.act(Action::Demo(DemoControl::TogglePause), event_loop),
            "rewind" => match words.get(1).and_then(|w| w.parse::<f64>().ok()) {
                Some(seconds) => self.act(Action::Demo(DemoControl::Seek(seconds)), event_loop),
                None => self.console.print("rewind <rewindtime> : rewind a demo"),
            },
            "slowmo" if words.len() >= 2 => match words[1].parse::<f32>() {
                Ok(speed) if speed >= 0.0 => self.act(Action::Demo(DemoControl::Speed(speed)), event_loop),
                _ => self.console.print("slowmo: a speed of 0 or more"),
            },
            // `playdemo NAME`, `timedemo NAME`: a demo of the data
            // folders (`demos/` added to a bare name, `.dem` when missing).
            "playdemo" | "timedemo" if words.len() >= 2 => {
                let wanted = words[1].trim_end_matches(".dem");
                let found = crate::demo::list(&self.demo_dirs())
                    .into_iter()
                    .find(|(n, _)| n.trim_end_matches(".dem") == wanted || n.trim_end_matches(".dem") == format!("demos/{wanted}"));
                match found {
                    Some((name, path)) => {
                        self.console.open = false;
                        self.act(Action::PlayDemo(path, name, first == "timedemo"), event_loop);
                    }
                    None => self.console.print(format!("ERROR: couldn't open {}.", words[1])),
                }
            }
            // `record NAME`: the next join is recorded ("Client demo
            // recording must be started before connecting").
            "record" if words.len() >= 2 => {
                if self.game.as_ref().is_some_and(App::on_server) {
                    self.console.print("Can not record - already connected to server");
                    self.console.print("Client demo recording must be started before connecting");
                } else {
                    match crate::demo::user_dir().and_then(|d| crate::demo::record_path(&d, &words[1])) {
                        Some(path) => {
                            self.console.print(format!("recording to {} from the next join.", path.display()));
                            self.record_next = Some(path);
                        }
                        None => self.console.print("Relative pathnames are not allowed."),
                    }
                }
            }
            "stop" => match self.game.as_mut().and_then(App::stop_recording) {
                Some(Ok(path)) => self.console.print(format!("Completed demo {}", path.display())),
                Some(Err(e)) => self.console.print(format!("^1demo: {e}")),
                None if self.record_next.take().is_some() => self.console.print("The next join will not be recorded."),
                None => self.console.print("Not recording a demo."),
            },
            "connect" => match std::net::ToSocketAddrs::to_socket_addrs(rest.trim()).ok().and_then(|mut a| a.next()) {
                Some(server) => {
                    self.console.open = false;
                    self.act(Action::Join(server), event_loop);
                }
                None => self.console.print(format!("connect: {rest} is not an address")),
            },
            "map" if words.len() >= 2 => {
                let name = if words[1].starts_with("maps/") { words[1].clone() } else { format!("maps/{}.bsp", words[1]) };
                self.console.open = false;
                self.act(Action::Map(name), event_loop);
            }
            // `name` and `color` set the player's and, on a server, tell it
            // (`CL_SetInfo`).
            "name" if words.len() >= 2 => {
                self.options.config.name = rest.clone();
                if let Some(game) = self.game.as_mut().filter(|g| g.on_server()) {
                    game.forward(&command_text(&["name".to_string(), rest]));
                }
            }
            "color" if words.len() >= 2 => {
                let n = |w: &String| w.parse::<i32>().ok().map(|n| n.clamp(0, 15));
                let shirt = n(&words[1]).unwrap_or(0);
                let pants = words.get(2).and_then(n).unwrap_or(shirt);
                self.options.config.color = shirt * 16 + pants;
                if let Some(game) = self.game.as_mut().filter(|g| g.on_server()) {
                    game.forward(&format!("color {shirt} {pants}"));
                }
            }
            name if words.len() == 1 && self.options.config.get(name).is_some() => {
                let value = self.options.config.get(name).unwrap_or_default();
                self.console.print(format!("\"{name}\" is \"{value}\""));
            }
            _ if self.options.config.run(words) => {
                // The graphics and display the menus keep apart.
                let c = &self.options.config;
                self.options.quality = c.quality;
                self.options.particles = c.particles;
                self.options.decals = c.decals;
                self.menus.display.mode = c.fullscreen_mode;
            }
            _ => match self.game.as_mut().filter(|g| g.on_server()) {
                Some(game) => game.forward(&command_text(words)),
                None => self.console.print(format!("Unknown command \"{first}\"")),
            },
        }
    }

    /// The Joy-Cons' buttons since the last frame ([`crate::joycon`]):
    /// one waited for in Controls gets the command, Plus and Minus do
    /// what Esc does, Home makes the direction the Joy-Con points in now
    /// (at the ceiling) its pointing axis, and the game takes the rest
    /// while it has the input (and every release, so none stays held).
    fn joycon_keys(&mut self) {
        let menus_shown = self.game.is_none() || self.menu_open || self.typing.is_some() || self.console.open || self.editor_panel.is_some();
        for (name, pressed) in crate::joycon::take_keys() {
            match name {
                // The menus' pointer clicks with ZR or A.
                "JOY_ZR" | "JOY_A" if menus_shown && self.menus.binding.is_none() => {
                    let pos = *self.joy_pointer.get_or_insert(egui::pos2(200.0, 200.0));
                    self.joy_hold = Some(std::time::Instant::now() + std::time::Duration::from_millis(200));
                    self.joy_events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                }
                _ if pressed && self.menus.binding.is_some() && !matches!(name, "JOY_PLUS" | "JOY_MINUS" | "JOY_HOME") => {
                    if let Some(command) = self.menus.binding.take() {
                        self.options.config.binds.insert(name.into(), command);
                    }
                }
                "JOY_PLUS" | "JOY_MINUS" if pressed => {
                    if self.menus.binding.take().is_some() {
                        continue;
                    }
                    if self.typing.is_some() {
                        self.typing = None;
                        continue;
                    }
                    let Some(game) = &mut self.game else { continue };
                    self.menu_open = !self.menu_open;
                    if self.menu_open {
                        game.release_input();
                    } else {
                        game.set_capture(true);
                    }
                }
                "JOY_HOME" if pressed => {
                    if let Some(up) = crate::joycon::up() {
                        self.options.config.joycon_axis = up;
                        self.keep_settings();
                    }
                }
                _ => {
                    let playing = !self.menu_open && self.typing.is_none() && !self.console.open;
                    if let Some(game) = &mut self.game
                        && (playing || !pressed)
                    {
                        game.joycon_key(name, pressed);
                    }
                }
            }
        }
    }

    /// The settings as the menus and the window have them now.
    fn current_config(&self) -> crate::config::Config {
        let mut c = self.options.config.clone();
        c.quality = self.options.quality;
        c.particles = self.options.particles;
        c.decals = self.options.decals;
        c.fullscreen_mode = self.menus.display.mode;
        if let Some(window) = &self.window {
            c.fullscreen = window.fullscreen().is_some();
            if !c.fullscreen && !window.is_maximized() {
                let size = window.inner_size();
                c.window_size = Some((size.width, size.height)).filter(|s| s.0 > 0 && s.1 > 0);
            }
        }
        c
    }

    /// Write the settings when they changed, and give them to the game.
    fn keep_settings(&mut self) {
        let c = self.current_config();
        if self.menus.saved.as_ref() == Some(&c) {
            return;
        }
        // The settings the server reads, changed: sent now, as the game
        // menu's "Apply immediately" does (`sendcvar`).
        if let Some(game) = self.game.as_mut().filter(|g| g.on_server()) {
            let before = self.menus.saved.as_ref().unwrap_or(&self.options.config);
            for name in crate::cvars::SENT {
                if let Some(value) = c.game_cvar(name).filter(|v| before.game_cvar(name).as_ref() != Some(v)) {
                    game.send_cvar(name, &value);
                }
            }
        }
        // The model, as the game menu's selector sends it (`playermodel`,
        // `playerskin`: `CL_SetInfo`).
        if let Some(game) = self.game.as_mut().filter(|g| g.on_server()) {
            let before = self.menus.saved.as_ref().unwrap_or(&self.options.config);
            if let Some(model) = c.player_model().filter(|m| before.player_model().as_ref() != Some(m)) {
                game.forward(&format!("playermodel {model}"));
                game.forward(&format!("playerskin {}", c.game_cvar("_cl_playerskin").unwrap_or_else(|| "0".into())));
            }
        }
        if let Err(e) = c.save() {
            eprintln!("cannot save the settings: {e}");
        }
        if let Some(game) = &mut self.game {
            game.set_config(&c);
        }
        // The Audio settings, heard at once; another speaker count
        // reopens the device around the same mixer, which the games keep.
        if let Some(Some((mixer, output))) = &mut self.audio {
            let settings = c.sound_settings();
            if let Ok(mut m) = mixer.lock() {
                m.settings = settings;
            }
            if output.requested != settings.channels {
                let mixer = mixer.clone();
                // The old stream closes first: a device may take one.
                self.audio = Some(None);
                self.audio = Some(crate::audio_out::reopen(mixer.clone(), settings.channels).map(|o| (mixer, o)));
            }
        }
        self.options.config = c.clone();
        self.menus.saved = Some(c);
    }

    /// Begin `action` (menus' clicks, the command line's start).
    fn act(&mut self, action: Action, event_loop: &ActiveEventLoop) {
        match action {
            Action::VoteMap(slot) => {
                if let Some(game) = &mut self.game {
                    game.vote_map(slot);
                }
            }
            Action::Resume => {
                self.menu_open = false;
                // Read the slots again at the next menu: F7 saves too.
                self.menus.saves = None;
                self.take_mouse();
            }
            Action::Say(team, text) => {
                self.typing = None;
                if let Some(game) = &mut self.game {
                    game.say(team, &text);
                    game.set_capture(true);
                }
            }
            Action::Console(text) => {
                self.console.print(format!("]{text}"));
                self.console.history.push(text.clone());
                self.console.recall = None;
                for words in crate::client::commands(&text) {
                    self.run_console(&words, event_loop);
                }
            }
            Action::ApplyGraphics => {
                if let Some(game) = &mut self.game
                    && let Err(e) = game.set_quality(self.options.quality)
                {
                    self.console.print(format!("^1cannot apply the graphics settings: {e:#}"));
                }
            }
            Action::EditorAdd(class) => {
                if let Some(game) = &mut self.game {
                    game.editor_add(&class);
                }
            }
            Action::EditorKeys(keys) => {
                if let Some(game) = &mut self.game {
                    game.editor_apply_keys(&keys);
                }
            }
            Action::EditorTexture(texture, whole) => {
                if let Some(game) = &mut self.game {
                    game.editor_set_texture(&texture, whole);
                }
            }
            Action::EditorSave => {
                let saved = self.game.as_mut().and_then(App::editor_save);
                // Live mode knows the file as written: no reload.
                if let (Some(path), Some(live)) = (saved, &mut self.live)
                    && path == live.path
                {
                    live.stamp = Live::stamp(&live.path);
                    live.changed = None;
                }
            }
            Action::EditorBox => {
                if let Some(game) = &mut self.game {
                    game.editor_add_box();
                }
            }
            Action::EditorClose => {
                self.editor_panel = None;
                self.take_mouse();
            }
            Action::CloseChat => {
                self.typing = None;
                if let Some(game) = &mut self.game {
                    game.set_capture(true);
                }
            }
            Action::Leave => self.end_game(None),
            Action::Quit => {
                if let Some(game) = &mut self.game {
                    game.leave();
                }
                event_loop.exit();
            }
            // Without the base game data a server's map draws with
            // its own few textures only (magenta elsewhere): the
            // download comes first.
            Action::Join(_) if !crate::has_game_data(&self.options.dirs) => {
                self.end_game(Some(crate::i18n::tr("The game data is missing: download it first (Game data, at the top of this column).").into()));
            }
            Action::Join(server) => {
                self.end_game(None);
                let (tx, rx) = mpsc::channel();
                let dirs = self.options.dirs.clone();
                let dlcs = self.options.config.client_dlcs();
                let mut player = self.options.config.player_info();
                // `record NAME` typed before the join.
                player.record = self.record_next.take();
                let task = std::thread::spawn(move || {
                    crate::join(server, &dirs, &dlcs, player, &mut |s| {
                        println!("{s}");
                        let _ = tx.send(s);
                    })
                });
                self.joining = Some(Joining { start: Start::Join(server), status: rx, said: format!("joining {server}"), task });
            }
            Action::PlayDemo(_, _, _) if !crate::has_game_data(&self.options.dirs) => {
                self.end_game(Some(crate::i18n::tr("The game data is missing: download it first (Game data, in the Multiplayer tab).").into()));
            }
            Action::PlayDemo(path, name, timedemo) => {
                let resume = crate::demo::Resume { speed: self.demo_speed, ..Default::default() };
                self.start_demo(path, name, timedemo, resume);
            }
            Action::Demo(control) => self.demo_control(control),
            Action::Host(_) if !crate::has_game_data(&self.options.dirs) => {
                self.end_game(Some(crate::i18n::tr("The game data is missing: download it first (Game data, in the Multiplayer tab).").into()));
            }
            Action::Host(map) => {
                self.end_game(None);
                self.host(Hosting::Map(map));
            }
            Action::Campaign(level) => {
                self.end_game(None);
                self.host(Hosting::Campaign(level));
            }
            Action::LoadGame(slot) => {
                self.menus.saves = None;
                let folders = self.menus.host_folders.clone().flatten().or_else(|| server_folders(&self.options));
                // The Rust server loads; Rexuiz's game program only when
                // `viewer_server` asks for it.
                let Some(folders) = folders else {
                    self.menus.error = Some(crate::i18n::tr("The game data is missing: download it first (Game data, in the Multiplayer tab).").into());
                    return;
                };
                let data = folders.data();
                let config = std::fs::read_to_string(data.join("config.cfg")).unwrap_or_default();
                match crate::saves::list(&data, &config).into_iter().find(|s| s.number == slot) {
                    Some(saved) => {
                        self.end_game(None);
                        self.host(Hosting::Load(slot, saved.map));
                    }
                    None => self.console.print(format!("load: slot {slot} holds no game")),
                }
            }
            Action::SaveGame(slot) => {
                self.menus.saves = None;
                let map = self.game.as_ref().map(|g| g.map_short_name.clone()).unwrap_or_default();
                match self.hosted.as_mut().filter(|h| h.saves) {
                    Some(hosted) => {
                        hosted.save(slot, &crate::saves::description(&map));
                        self.console.print(format!("Saved the game in slot {slot}."));
                    }
                    None => self.console.print("save: only a game this computer hosts alone saves"),
                }
            }
            Action::Map(map) => {
                self.end_game(None);
                self.load = Some((Start::Map(map), None));
                self.load_shown = false;
            }
        }
    }

    /// Start the server of `map` with the Create tab's settings, then
    /// join it once its map runs (`gui_rexuiz_maplist_start`).
    fn host(&mut self, what: Hosting) {
        let c = &self.options.config;
        let Some(folders) = self.menus.host_folders.clone().flatten().or_else(|| server_folders(&self.options)) else {
            self.menus.error = Some(crate::i18n::tr("Rexuiz's dedicated server was not found.").into());
            return;
        };
        let name = strip_colours(&c.name);
        let what_campaign = if let Hosting::Campaign(level) = &what { Some(level.campaign) } else { None };
        let (map, started) = match what {
            Hosting::Map(map) => (map.clone(), crate::server::host(c, &folders, &map, &name)),
            Hosting::Campaign(level) => (level.level().map.to_string(), crate::server::host_campaign(c, &folders, level, &name)),
            Hosting::Load(slot, map) => (map.clone(), crate::server::host_load(c, &folders, slot, &map, &name)),
        };
        // The progress may change as the levels are won.
        self.menus.campaign_progress = None;
        self.campaign_watch = match &what_campaign {
            Some(campaign) => {
                let path = folders.data().join(crate::campaign::PROGRESS_FILE);
                let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
                Some((*campaign, path, modified, std::time::Instant::now()))
            }
            None => None,
        };
        let hosted = match started {
            Ok(h) => h,
            Err(e) => {
                eprintln!("{e:#}");
                self.menus.error = Some(format!("{e:#}"));
                return;
            }
        };
        let server = hosted.address;
        println!("started {} (pid {}) on {map}, {server}", hosted.program, hosted.id());
        let log = hosted.log.clone();
        self.hosted = Some(hosted);
        let (tx, rx) = mpsc::channel();
        let dirs = self.options.dirs.clone();
        let dlcs = self.options.config.client_dlcs();
        let mut player = self.options.config.player_info();
        player.record = self.record_next.take();
        let said = format!("starting a server on {map}");
        let task = std::thread::spawn(move || {
            // A first start may write map information for a while.
            crate::server::wait_ready(&log, std::time::Duration::from_secs(90))?;
            crate::join(server, &dirs, &dlcs, player, &mut |s| {
                println!("{s}");
                let _ = tx.send(s);
            })
        });
        self.joining = Some(Joining { start: Start::Join(server), status: rx, said, task });
    }

    /// Play demo `path`, named `name` (as a timedemo when asked), going on
    /// as `resume` says.
    fn start_demo(&mut self, path: std::path::PathBuf, name: String, timedemo: bool, resume: crate::demo::Resume) {
        self.end_game(None);
        let (tx, rx) = mpsc::channel();
        let dirs = self.options.dirs.clone();
        let dlcs = self.options.config.client_dlcs();
        let player = self.options.config.player_info();
        let label = name.clone();
        let task = std::thread::spawn(move || {
            crate::play_demo(&path, &label, timedemo, resume, &dirs, &dlcs, player, &mut |s| {
                println!("{s}");
                let _ = tx.send(s);
            })
        });
        self.joining = Some(Joining { start: Start::Demo(name.clone()), status: rx, said: format!("playing demo {name}"), task });
    }

    /// Apply `control` to the demo played; a note on the console when
    /// none is.
    fn demo_control(&mut self, control: DemoControl) {
        if let DemoControl::Speed(speed) = control {
            self.demo_speed = speed;
        }
        let Some((p, time)) = self.game.as_mut().and_then(App::playback) else {
            if !matches!(control, DemoControl::Speed(_)) {
                self.console.print("No demo playing");
            }
            return;
        };
        match control {
            DemoControl::TogglePause => {
                p.paused = !p.paused;
                let note = if p.paused { "Demo paused" } else { "Demo unpaused" };
                self.console.print(note);
            }
            DemoControl::Speed(speed) => p.speed = speed,
            DemoControl::Track(forward) => {
                let name = p.name.clone();
                self.demo_track(&name, forward);
            }
            DemoControl::Seek(seconds) if seconds >= 0.0 => p.seek_to = Some(time + seconds),
            DemoControl::Seek(seconds) => {
                // Back: from the start again, read up to the time wanted
                // (`CL_RewindDemo_f`).
                let resume = crate::demo::Resume { seek_to: Some((time + seconds).max(0.0)), speed: p.speed, paused: p.paused };
                let (path, name) = (p.path.clone(), p.name.clone());
                if !path.as_os_str().is_empty() {
                    self.start_demo(path, name, false, resume);
                }
            }
        }
    }

    /// `demo_track`: play the demo before or after `current` in
    /// `demos/`, else stop.
    fn demo_track(&mut self, current: &str, forward: bool) {
        let list = crate::demo::list(&self.demo_dirs());
        match crate::demo::track(&list, current, forward).cloned() {
            Some((name, path)) => {
                let resume = crate::demo::Resume { speed: self.demo_speed, ..Default::default() };
                self.start_demo(path, name, false, resume);
            }
            None => self.end_game(None),
        }
    }

    /// Whether the demo player shows (`menu_demo_hud`, "Enable demo
    /// player" in the Demos tab): a demo is played at its speed. It
    /// takes the mouse and Esc, as the game's does.
    /// Give the game the mouse (hidden, its moves aiming) when nothing
    /// over it wants it: no menu, chat line, console or demo player.
    /// Joining, a new level and Resume take it so, without a click; a
    /// window without focus keeps it free (the next click takes it).
    fn take_mouse(&mut self) {
        let free = self.menu_open || self.typing.is_some() || self.console.open || self.demo_hud() || self.voting() || self.editor_panel.is_some();
        if let Some(game) = &mut self.game
            && !free
        {
            game.set_capture(true);
        }
    }

    /// The map vote shows (over the game, no menu open): it has the
    /// mouse and the number keys.
    fn voting(&self) -> bool {
        !self.menu_open && self.game.as_ref().and_then(App::map_vote).is_some()
    }

    fn demo_hud(&self) -> bool {
        self.options.config.game_number("menu_demo_hud", 0.0) != 0.0 && self.game.as_ref().and_then(App::demo_name).is_some()
    }

    /// End the game, if any, back to the main menu with `error`.
    fn end_game(&mut self, error: Option<String>) {
        // The game may have saved (`quicksave`, autosaves).
        self.menus.saves = None;
        // A game still being built is not wanted any more: its thread ends
        // by itself, its game dropped.
        self.building = None;
        if let Some(mut game) = self.game.take() {
            game.leave();
            self.give_back_gpu(game);
        }
        // A listen server ends with its player's game.
        if let Some(hosted) = self.hosted.take() {
            println!("stopping the server (pid {})", hosted.id());
        }
        self.menu_open = false;
        self.menus.error = error;
        if let Some(window) = &self.window {
            window.set_title("Rexuiz viewer");
        }
    }

    /// Take the GPU back from a game that ends.
    fn give_back_gpu(&mut self, mut game: App) {
        if let Some(gpu) = game.detach() {
            self.gpu = Some(gpu);
        }
    }

    /// The server changed level: end the game but keep its connection,
    /// which a thread takes through the new sign-on and DLC packages
    /// ([`crate::settle`]); the next game is then built on the new map.
    fn change_level(&mut self) {
        let Some(mut game) = self.game.take() else { return };
        let connection = game.take_connection();
        self.give_back_gpu(game);
        self.menu_open = false;
        let Some(connection) = connection else { return };
        let server = connection.label();
        let start = match &connection.playback {
            Some(p) => Start::Demo(p.name.clone()),
            None => Start::Join(connection.server),
        };
        println!("{server} changes level");
        let (tx, rx) = mpsc::channel();
        let dirs = self.options.dirs.clone();
        let dlcs = self.options.config.client_dlcs();
        let task = std::thread::spawn(move || {
            crate::settle(connection, &dirs, &dlcs, &mut |s| {
                println!("{s}");
                let _ = tx.send(s);
            })
        });
        self.joining = Some(Joining { start, status: rx, said: format!("{server} changes map"), task });
    }

    /// The map editor changed the map: built again from its text, in
    /// place.
    fn apply_editor_change(&mut self) {
        if let Some(text) = self.game.as_mut().and_then(App::take_editor_change) {
            self.rebuild_in_place(Some(text));
        }
    }

    /// Build the live map again and swap it in without the loading
    /// screen: the camera, the mouse and the GPU carry over. With `text`
    /// (the map editor's, saved or not) the map is read from it and the
    /// editor itself carries over (its undo, selection and unsaved
    /// changes); without, from its file, the editor's selection only. On
    /// an error the game stays as it was.
    fn rebuild_in_place(&mut self, text: Option<String>) -> bool {
        let Some(live) = &self.live else { return false };
        let map = live.map.clone();
        let mixer = self.mixer();
        let Some(old) = &mut self.game else { return false };
        let start = std::time::Instant::now();
        let saved_camera = self.options.camera_start.replace(old.camera_view());
        // The old game's files and sounds: its pictures, decoded, are
        // found again while it lives (the files' cache), and its sounds.
        let (mut vfs, sounds) = old.sounds.take_parts();
        let built = (|| {
            if let Some(text) = &text {
                let name = rexuiz_assets::map::Map::source_name(&vfs, &map).ok_or_else(|| anyhow::anyhow!("{map} not found"))?;
                vfs.overlay(&name, text.clone().into_bytes());
            } else {
                // The file changed on disk: read again, not from memory.
                vfs = crate::open_local(&self.options.dirs, &self.options.config.client_dlcs())?;
            }
            crate::build_game_with(&self.options, vfs, Some(map.clone()), None, mixer, sounds)
        })();
        self.options.camera_start = saved_camera;
        let mut game = match built {
            Ok(game) => game,
            Err(e) => {
                eprintln!("{map}: {e:#}; the map stays as it was");
                if let (Some(old), Ok(vfs)) = (&mut self.game, crate::open_local(&self.options.dirs, &self.options.config.client_dlcs())) {
                    old.sounds.put_files(vfs);
                }
                return false;
            }
        };
        let Some(mut old) = self.game.take() else { return false };
        match (text.is_some(), old.take_editor()) {
            (true, Some(e)) => game.put_editor(e),
            (_, e) => game.set_editor_selected(e.and_then(|e| e.selected)),
        }
        let captured = old.captured;
        let Some(gpu) = old.renderer.take().map(crate::render::Renderer::into_gpu) else {
            self.game = Some(old);
            return false;
        };
        match game.attach(gpu) {
            Ok(()) => {
                if captured {
                    game.set_capture(true);
                }
                self.game = Some(game);
                println!("{map}: built again in place in {} ms", start.elapsed().as_millis());
                true
            }
            Err((gpu, e)) => {
                eprintln!("{e:#}");
                if let Some(e) = game.take_editor() {
                    old.put_editor(e);
                }
                if let Err((_, e)) = old.attach(*gpu) {
                    eprintln!("{e:#}");
                }
                self.game = Some(old);
                false
            }
        }
    }

    /// Live mode: when the local map's file has changed and stayed the
    /// same for [`LIVE_SETTLE`] (a compiler done writing it), load the
    /// map again with the camera where it is.
    fn watch_live(&mut self) {
        let Some(live) = &mut self.live else { return };
        // Only a local map: not a server's, not the menu.
        if self.game.as_ref().is_none_or(|g| g.net.is_some()) || live.checked.elapsed() < LIVE_POLL {
            return;
        }
        live.checked = std::time::Instant::now();
        // The full lighting of a `.map` baked in the background: loaded
        // again, now from it (the file as it is).
        if rexuiz_assets::lightbake::take_refined()
            && let Some(game) = &self.game
        {
            println!("{}: lighting refined", live.path.display());
            // The editor's text, saved or not.
            let text = game.editor.as_ref().map(|e| e.text.clone());
            self.rebuild_in_place(text);
            return;
        }
        let stamp = Live::stamp(&live.path);
        match live.changed {
            _ if stamp == live.stamp => live.changed = None,
            Some((last, since)) if last == stamp => {
                if since.elapsed() < LIVE_SETTLE || stamp.is_none() {
                    return;
                }
                let Some(game) = &self.game else { return };
                // The map editor's own save, or a change elsewhere over
                // its unsaved changes: kept as it is.
                let text = std::fs::read(&live.path).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
                match game.editor_file(&text) {
                    crate::EditorFile::Ours => {
                        live.stamp = stamp;
                        live.changed = None;
                        return;
                    }
                    crate::EditorFile::Conflict => {
                        eprintln!("{} changed on disk, but the map editor has unsaved changes: they stay; Save writes them over it", live.path.display());
                        live.stamp = stamp;
                        live.changed = None;
                        return;
                    }
                    crate::EditorFile::Other => {}
                }
                // A file that does not read (a map saved half way, a
                // typing error) leaves the game as it is, until the next
                // change.
                if let Err(e) = Live::check(&live.path) {
                    eprintln!("{}: {e:#}; the map stays as it was", live.path.display());
                    live.stamp = stamp;
                    live.changed = None;
                    return;
                }
                println!("{} changed: loading {} again", live.path.display(), live.map);
                live.stamp = stamp;
                live.changed = None;
                let before = game.editor.as_ref().map(|e| e.text.clone());
                if self.rebuild_in_place(None)
                    && let (Some(before), Some(live), Some(game)) = (before, &mut self.live, &mut self.game)
                {
                    // What changed: outlined, logged, flown to.
                    let change = crate::editor::diff(&before, &text);
                    if let Some((lo, hi)) = change.region
                        && crate::editor::FOLLOW.load(std::sync::atomic::Ordering::Relaxed)
                        && (hi - lo).length() < crate::editor::FOLLOW_REACH
                    {
                        game.fly_to(lo, hi);
                    }
                    live.log.push((change.items.clone(), std::time::Instant::now()));
                    if live.log.len() > CHANGE_LOG {
                        live.log.remove(0);
                    }
                    live.shown = Some((change, std::time::Instant::now()));
                }
            }
            _ => live.changed = Some((stamp, std::time::Instant::now())),
        }
    }

    /// Build the game asked for and give it the GPU.
    fn build(&mut self) {
        let Some((what, joined)) = self.load.take() else { return };
        let mixer = self.mixer();
        // The map's music follows from its server (`svc_cdtrack`).
        if let Some(Ok(mut m)) = mixer.as_ref().map(|m| m.lock()) {
            m.play_music(None);
        }
        let built = match (what, joined) {
            (what @ (Start::Join(_) | Start::Demo(_)), Some((connection, vfs))) => {
                let options = self.options.clone();
                let build = move || crate::build_game(&options, vfs, None, Some(connection), mixer);
                // (As much stack as the main thread's.)
                match std::thread::Builder::new().stack_size(8 << 20).spawn(build) {
                    Ok(task) => self.building = Some(Building { said: loading_text(&what), task }),
                    Err(e) => self.menus.error = Some(e.to_string()),
                }
                return;
            }
            (Start::Map(map), _) => crate::open_local(&self.options.dirs, &self.options.config.client_dlcs()).and_then(|vfs| {
                // Live mode: watch the file the map came from.
                let path = rexuiz_assets::map::Map::source_name(&vfs, &map).and_then(|name| vfs.source_path(&name));
                let old = self.live.take().filter(|l| l.map == map);
                let camera = old.as_ref().map_or(self.options.camera_start, |l| l.camera_start);
                self.live = path.map(|path| Live { stamp: Live::stamp(&path), map: map.clone(), path, checked: std::time::Instant::now(), changed: None, camera_start: camera, shown: None, log: Vec::new() });
                let built = crate::build_game(&self.options, vfs, Some(map), None, mixer);
                self.options.camera_start = camera;
                built
            }),
            _ => return,
        };
        self.start_built(built);
    }

    /// The game built in the background, once it is there.
    fn poll_build(&mut self) {
        let Some(b) = self.building.take_if(|b| b.task.is_finished()) else { return };
        let built = b.task.join().unwrap_or_else(|_| Err(anyhow::anyhow!("the loading thread panicked")));
        self.start_built(built);
    }

    /// Give a game built the GPU and play it.
    fn start_built(&mut self, built: anyhow::Result<App>) {
        match built {
            Ok(mut game) => {
                let Some(gpu) = self.gpu.take() else { return };
                match game.attach(gpu) {
                    Ok(()) => {
                        self.game = Some(game);
                        self.menus.error = None;
                        self.take_mouse();
                    }
                    Err((gpu, e)) => {
                        eprintln!("{e:#}");
                        self.gpu = Some(*gpu);
                        self.menus.error = Some(format!("{e:#}"));
                    }
                }
            }
            Err(e) => {
                eprintln!("{e:#}");
                self.menus.error = Some(format!("{e:#}"));
            }
        }
    }

    /// Check the join thread: its news, and its end.
    fn poll_join(&mut self) {
        let Some(j) = &mut self.joining else { return };
        while let Ok(s) = j.status.try_recv() {
            j.said = s;
        }
        if !j.task.is_finished() {
            return;
        }
        let j = self.joining.take().expect("checked above");
        match j.task.join() {
            Ok(Ok(joined)) => {
                self.load = Some((j.start, Some(joined)));
                self.load_shown = false;
            }
            Ok(Err(e)) => {
                eprintln!("{e:#}");
                self.menus.error = Some(format!("{e:#}"));
                self.hosted = None;
            }
            Err(_) => {
                self.menus.error = Some(crate::i18n::tr("the join thread panicked").into());
                self.hosted = None;
            }
        }
    }

    /// The menus of this frame; returns the actions clicked.
    fn menus(&mut self, ui: &mut egui::Ui) -> Vec<Action> {
        let mut actions = Vec::new();
        self.menu_music();
        self.watch_campaign();
        let busy = if let Some(j) = &self.joining {
            Some(j.said.clone())
        } else {
            self.building.as_ref().map(|b| b.said.clone()).or_else(|| self.load.as_ref().map(|(what, _)| loading_text(what)))
        };
        let ctx = ui.ctx().clone();
        // The demo played (not a timedemo): name, clock, paused, speed;
        // the demo player's pictures once it shows.
        let demo = self.game.as_mut().and_then(App::playback).filter(|(p, _)| p.timedemo.is_none()).map(|(p, t)| (p.name.clone(), t, p.paused, p.speed));
        // The slots of a game this computer hosts on the game's own
        // program, which saves.
        let save_data = self.hosted.as_ref().filter(|h| h.saves).and(self.menus.host_folders.clone().flatten().or_else(|| server_folders(&self.options))).map(|f| f.data());
        let hud = self.demo_hud();
        if hud && self.menus.demo_hud_pics.is_none() {
            let vfs = crate::open_vfs(&self.options.dirs).ok();
            self.menus.demo_hud_pics = Some(
                DEMO_HUD_BUTTONS
                    .iter()
                    .chain([&("gfx/demo_play", None, "")])
                    .map(|(name, _, _)| {
                        let image = vfs.as_ref().and_then(|v| rexuiz_assets::image::load(v, name))?;
                        let pixels = egui::ColorImage::from_rgba_unmultiplied([image.width as usize, image.height as usize], &image.rgba);
                        Some(ctx.load_texture(*name, pixels, egui::TextureOptions::LINEAR))
                    })
                    .collect(),
            );
        }
        let hud_pics = &self.menus.demo_hud_pics;
        let mut full_menu = false;
        let mut vote_asks = Vec::new();
        let mut vote_shown = false;
        if let Some(busy) = busy {
            card(&ctx, "busy", |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(busy);
                });
            });
        } else if let Some(game) = &self.game {
            let (chat, notify) = game.chat_view();
            chat_overlay(&ctx, &chat, &notify, &mut self.typing, &mut actions);
            let (center, alpha) = game.center_view();
            center_overlay(&ctx, &center, alpha);
            if let Some((text, color, pulse)) = game.ammo_warning_view() {
                ammo_warning_overlay(&ctx, text, color, pulse);
            }
            // Realtime mode's map editor: the selection's box, what it is,
            // the keys.
            if let Some(view) = game.editor_view() {
                editor_overlay(&ctx, &view);
            }
            if let Some(live) = self.live.as_ref().filter(|_| game.editor.is_some()) {
                change_overlay(&ctx, live, game);
            }
            if let (Some(panel), Some((selected, keys))) = (&mut self.editor_panel, game.editor_keys()) {
                if panel.selected != selected || panel.shown != keys {
                    panel.selected = selected;
                    panel.keys.clone_from(&keys);
                    panel.shown = keys;
                }
                editor_panel(&ctx, panel, game, &mut actions);
            }
            // Whether you observe, follow a player or are dead, at the top.
            if let Some(note) = game.mode_note() {
                egui::Area::new(egui::Id::unique("mode note")).anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 24.0)).interactable(false).show(&ctx, |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        // An area stays as narrow as it first was ("Dead",
                        // "Joining...") and would wrap the next note.
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                        let mut lines = note.lines();
                        if let Some(title) = lines.next() {
                            ui.vertical_centered(|ui| {
                                ui.heading(strip_colours(title));
                                for line in lines {
                                    ui.label(line);
                                }
                            });
                        }
                    });
                });
            }
            // The map vote, over the game; the pictures the game data has,
            // else the server's (asked once).
            if let (false, Some((vote, now))) = (self.menu_open, game.map_vote()) {
                let pictures = &mut self.menus.vote_pictures;
                let dirs = &self.options.dirs;
                let mut vfs = None;
                let mut picture = |c: &crate::mapvote::Choice| -> Option<egui::TextureHandle> {
                    if c.picture.is_empty() {
                        return None;
                    }
                    let local = pictures
                        .entry(c.picture.clone())
                        .or_insert_with(|| {
                            let vfs = vfs.get_or_insert_with(|| crate::open_vfs(dirs).ok()).as_ref()?;
                            let image = rexuiz_assets::image::load(vfs, &c.picture)?;
                            Some(vote_texture(&ctx, &c.picture, &image))
                        })
                        .clone();
                    if local.is_some() {
                        return local;
                    }
                    let Some(jpeg) = vote.jpegs.get(&c.slot) else {
                        vote_asks.push(c.slot);
                        return None;
                    };
                    let key = format!("jpeg {} {}", c.slot, c.picture);
                    pictures
                        .entry(key.clone())
                        .or_insert_with(|| rexuiz_assets::image::decode(jpeg, "jpg").map(|image| vote_texture(&ctx, &key, &image)))
                        .clone()
                };
                if let Some(slot) = map_vote_window(&ctx, vote, now, &mut picture) {
                    actions.push(Action::VoteMap(slot));
                }
                vote_shown = true;
            }
            if self.menu_open && self.menus.team_select {
                // `dialog_teamselect`: the best team, the teams the server
                // has (`_teams_available`), or spectating.
                let available = self.game.as_ref().and_then(App::teams).map_or(0, |(_, a)| a);
                let mut chosen = None;
                card(&ctx, "team selection", |ui| {
                    ui.heading(crate::i18n::tr("Team Selection"));
                    ui.add_space(8.0);
                    if wide_button(ui, "Join the best team (auto-select)").clicked() {
                        chosen = Some("cmd selectteam auto; cmd join");
                    }
                    for (bit, name, color, command) in [
                        (1, "Red Team", egui::Color32::from_rgb(255, 128, 128), "cmd selectteam red; cmd join"),
                        (2, "Blue Team", egui::Color32::from_rgb(128, 128, 255), "cmd selectteam blue; cmd join"),
                        (4, "Yellow Team", egui::Color32::from_rgb(255, 255, 128), "cmd selectteam yellow; cmd join"),
                        (8, "Pink Team", egui::Color32::from_rgb(255, 128, 255), "cmd selectteam pink; cmd join"),
                    ] {
                        let button = egui::Button::new(egui::RichText::new(crate::i18n::tr(name)).color(color)).min_size(egui::vec2(ui.available_width(), 32.0));
                        if ui.add_enabled(available & bit != 0, button).clicked() {
                            chosen = Some(command);
                        }
                    }
                    ui.add_space(8.0);
                    if wide_button(ui, "Spectate").clicked() {
                        chosen = Some("cmd spectate");
                    }
                    if wide_button(ui, "Back").clicked() {
                        chosen = Some("");
                    }
                });
                if let Some(command) = chosen {
                    self.menus.team_select = false;
                    if !command.is_empty() {
                        actions.push(Action::Console(command.into()));
                    }
                    actions.push(Action::Resume);
                }
            } else if self.menu_open {
                // The main menu, with its Game tab.
                full_menu = true;
            } else if let (true, Some(demo)) = (hud, &demo) {
                demo_player(&ctx, demo, hud_pics.as_deref().unwrap_or_default(), &mut actions);
            }
        } else {
            full_menu = true;
        }
        // The vote has the mouse (`mouse_enable`); its pictures go with it.
        if let Some(game) = &mut self.game {
            for slot in vote_asks {
                game.ask_map_vote_picture(slot);
            }
            if vote_shown && game.captured() {
                game.release_input();
            }
        }
        if !vote_shown && !self.menu_open {
            self.menus.vote_pictures.clear();
        }
        if full_menu {
            self.main_menu(&ctx, &mut actions, demo.as_ref(), save_data.as_deref());
            if self.game.is_some() {
                radio_window(&ctx, &mut self.menus.radio, &mut self.options.config, &mut actions);
            }
        }
        let dirs = self.options.dirs.clone();
        winner_window(&ctx, &mut self.menus, &dirs);
        credits_window(&ctx, &mut self.menus);
        actions
    }

    /// The output device's mixer, opened at its first use (`None`
    /// without a device), its `cd remap` the game's
    /// (`g_cdtracks_remaplist`, once the game's settings are loaded).
    fn mixer(&mut self) -> Option<crate::audio::SharedMixer> {
        let config = &self.options.config;
        let mixer = self.audio.get_or_insert_with(|| crate::audio_out::open(config.sound_settings())).as_ref().map(|(m, _)| m.clone())?;
        if let Ok(mut m) = mixer.lock()
            && m.music_remap.is_empty()
        {
            m.music_remap = config.game_cvar("g_cdtracks_remaplist").map(|l| l.split_whitespace().map(str::to_string).collect()).unwrap_or_default();
        }
        Some(mixer)
    }

    /// The menu's music while no game runs (`menu.qc`'s `cd loop
    /// $menu_cdtrack`): Rexuiz's `music/rexuiz_intro.ogg`, from the
    /// `music_intro` DLC, downloaded from `sv_dlc_repository` when
    /// missing, as the game's menu does (`dlc_reload`).
    fn menu_music(&mut self) {
        if self.game.is_some() || self.load.is_some() || self.joining.is_some() || self.building.is_some() {
            self.menu_music = false;
            return;
        }
        if self.music_fetch.as_ref().is_some_and(|f| f.is_finished()) {
            if let Some(f) = self.music_fetch.take() {
                let _ = f.join();
            }
            // Tried once a run: no further download.
            self.music_fetch = Some(std::thread::spawn(|| {}));
            self.menu_music = false;
        }
        // `viewer_menu_music 0` silences it at once; back on, it plays.
        let wanted = self.options.config.game_number("viewer_menu_music", 1.0) != 0.0;
        if self.menu_music_wanted != Some(wanted) {
            self.menu_music_wanted = Some(wanted);
            self.menu_music = false;
        }
        if self.menu_music {
            return;
        }
        self.menu_music = true;
        let Some(name) = self.options.config.game_cvar("menu_cdtrack").filter(|n| !n.is_empty()) else { return };
        let Some(mixer) = self.mixer() else { return };
        if !wanted {
            if let Ok(mut m) = mixer.lock()
                && m.music_name() == Some(name.as_str())
            {
                m.play_music(None);
            }
            return;
        }
        let Ok(vfs) = crate::open_local(&self.options.dirs, &[MENU_MUSIC_DLC]) else { return };
        if crate::music::find(&vfs, &name, &[]).is_none() && self.music_fetch.is_none() {
            let repos: Vec<String> = self.options.config.game_cvar("sv_dlc_repository").unwrap_or_default().split_whitespace().map(str::to_string).collect();
            if let Some(cache) = crate::dlc::cache_dir() {
                self.music_fetch = Some(std::thread::spawn(move || {
                    let throttle = crate::dlc::Throttle::new(None);
                    match crate::dlc::find_repo(&repos).map(|repo| crate::dlc::fetch(&repo, MENU_MUSIC_DLC, &cache, &throttle)) {
                        Some(Ok(path)) => println!("DLC {MENU_MUSIC_DLC}: downloaded to {}", path.display()),
                        Some(Err(e)) => eprintln!("DLC {MENU_MUSIC_DLC}: {e:#}"),
                        None => eprintln!("DLC {MENU_MUSIC_DLC}: no repository answered"),
                    }
                }));
            }
            return;
        }
        if let Ok(mut m) = mixer.lock()
            && m.music_name() != Some(name.as_str())
        {
            crate::music::command(&mut m, &vfs, crate::music::Cd::Play { name, looping: true, start: 0.0 });
        }
    }

    /// Every two seconds while a hosted campaign runs: its progress file
    /// written again with `g_campaignNAME_won 1` is its last level won
    /// (`campaign_won`); the winner dialog shows over the game menu.
    fn watch_campaign(&mut self) {
        if self.hosted.is_none() {
            self.campaign_watch = None;
        }
        let Some((campaign, path, modified, next)) = &mut self.campaign_watch else { return };
        if std::time::Instant::now() < *next {
            return;
        }
        *next = std::time::Instant::now() + std::time::Duration::from_secs(2);
        let now = std::fs::metadata(&*path).and_then(|m| m.modified()).ok();
        if now == *modified {
            return;
        }
        *modified = now;
        let progress = std::fs::read_to_string(&*path).map(|t| crate::campaign::read_progress(&t)).unwrap_or_default();
        self.menus.campaign_progress = None;
        if crate::campaign::won(campaign, &progress) {
            println!("the campaign {} is won", campaign.name);
            self.menus.winner = Some(None);
            self.menu_open = true;
            if let Some(game) = &mut self.game {
                game.release_input();
            }
        }
    }

    /// The main menu: join an address, play a local map, quit. In a game
    /// (Esc), the same with a Game tab first and Resume: `demo` the demo
    /// played, `save_data` where a hosted game's saves go.
    fn main_menu(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>, demo: Option<&(String, f64, bool, f32)>, save_data: Option<&std::path::Path>) {
        let dirs = self.options.dirs.clone();
        let in_game = self.game.is_some();
        // The GPU and the textures not found: what a phone with no log
        // to read can tell about a map drawn wrong.
        let texture_report = self.game.as_ref().map(App::texture_report);
        let server_menu = self.game.as_ref().map(App::game_menu).unwrap_or_default();
        if !in_game && self.menus.tab == MenuTab::Game {
            self.menus.tab = MenuTab::Multiplayer;
        }
        let maps = self.menus.maps.get_or_insert_with(|| crate::open_vfs(&dirs).map(|vfs| vfs.list("maps/", ".bsp")).unwrap_or_default()).clone();
        // The base data offered for download when missing, even with maps
        // downloaded from servers there: without it they draw with most
        // of their textures missing.
        let base_found = *self.menus.base_found.get_or_insert_with(|| crate::gamedata::base_found(&dirs));
        let window = self.window.clone();
        let demo_dirs = self.demo_dirs();
        let menus = &mut self.menus;
        let options = &mut self.options;
        // The public list, asked for as the menu first opens.
        if !menus.browsed {
            menus.browsed = true;
            menus.browse = Some(Browse::start());
        }
        let logo = menus
            .logo
            .get_or_insert_with(|| {
                let image = logo().unwrap_or(rexuiz_assets::image::Image { width: 1, height: 1, rgba: std::sync::Arc::new(vec![0; 4]), compressed: None });
                let pixels = egui::ColorImage::from_rgba_unmultiplied([image.width as usize, image.height as usize], &image.rgba);
                ctx.load_texture("rexuiz logo", pixels, egui::TextureOptions::LINEAR)
            })
            .clone();
        // The screen less a margin, at most 1100 by 760 points.
        let screen = ctx.content_rect().size();
        let size = egui::vec2((screen.x - 48.0).clamp(320.0, 1100.0), (screen.y - 48.0).clamp(320.0, 760.0));
        egui::Area::new(egui::Id::unique("main menu")).anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO).show(ctx, |ui| {
            egui::Frame::window(ui.style()).inner_margin(20.0).show(ui, |ui| {
                ui.set_width(size.x);
                ui.set_height(size.y);
                ui.horizontal(|ui| {
                    ui.add(egui::Image::new((logo.id(), egui::vec2(56.0, 56.0))));
                    ui.vertical(|ui| {
                        ui.add_space(6.0);
                        ui.heading(egui::RichText::new(crate::i18n::tr("Rexuiz")).size(30.0).strong());
                        ui.label(crate::i18n::tr("Rust client"));
                        ui.label(egui::RichText::new(crate::update::build_line()).small().weak());
                    });
                });
                if let Some(e) = &menus.error {
                    ui.add_space(6.0);
                    ui.colored_label(egui::Color32::from_rgb(255, 120, 100), e);
                }
                update_banner(ui, &menus.update, &options.config.update_url);
                ui.add_space(6.0);
                // The tabs, and Quit on the right.
                ui.horizontal(|ui| {
                    let game_tab = in_game.then_some((MenuTab::Game, "Game"));
                    let tabs = [(MenuTab::Multiplayer, "Multiplayer"), (MenuTab::Create, "Create"), (MenuTab::Singleplayer, "Singleplayer"), (MenuTab::Demos, "Demos"), (MenuTab::Options, "Options")];
                    // 140 points each, narrower to leave the buttons on the
                    // right their room.
                    let count = tabs.len() + usize::from(in_game);
                    let buttons = if in_game { 3.0 } else { 2.0 } * (90.0 + ui.spacing().item_spacing.x);
                    let width = ((ui.available_width() - buttons) / count as f32 - ui.spacing().item_spacing.x).clamp(60.0, 140.0);
                    for (tab, title) in game_tab.into_iter().chain(tabs) {
                        let text = egui::RichText::new(crate::i18n::tr(title)).size(18.0);
                        if ui.add_sized([width, 34.0], egui::Button::selectable(menus.tab == tab, text)).clicked() {
                            if tab == MenuTab::Demos && menus.tab != tab {
                                menus.demos = None;
                            }
                            // The maps and the server are looked for again
                            // as the tab opens (a download may add some).
                            if tab == MenuTab::Singleplayer && menus.tab != tab {
                                menus.campaign_progress = None;
                                menus.host_folders = None;
                            }
                            if tab == MenuTab::Create && menus.tab != tab {
                                menus.host_maps = None;
                                menus.host_folders = None;
                            }
                            menus.tab = tab;
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add_sized([90.0, 34.0], egui::Button::new(crate::i18n::tr("Quit"))).clicked() {
                            actions.push(Action::Quit);
                        }
                        if ui.add_sized([90.0, 34.0], egui::Button::new(crate::i18n::tr("Credits"))).clicked() {
                            open_credits(menus, &options.dirs);
                        }
                        if in_game && ui.add_sized([90.0, 34.0], egui::Button::new(crate::i18n::tr("Resume"))).clicked() {
                            actions.push(Action::Resume);
                        }
                    });
                });
                ui.separator();
                // What is left below the tabs.
                let left = ui.available_height().max(160.0);
                match menus.tab {
                    MenuTab::Multiplayer => {
                        if maps.is_empty() || !base_found || menus.download.is_some() {
                            game_data_panel(ui, menus, options);
                            ui.add_space(8.0);
                        }
                        join_address(ui, menus, actions);
                        ui.add_space(8.0);
                        servers_column(ui, menus, ui.available_height() - 60.0, actions);
                    }
                    MenuTab::Create => {
                        if maps.is_empty() || !base_found || menus.download.is_some() {
                            game_data_panel(ui, menus, options);
                            ui.add_space(8.0);
                        }
                        if menus.host_folders.is_none() {
                            menus.host_folders = Some(server_folders(options));
                        }
                        create_panel(ui, menus, options, ui.available_height() - 30.0, actions);
                    }
                    MenuTab::Singleplayer => {
                        if maps.is_empty() || !base_found || menus.download.is_some() {
                            game_data_panel(ui, menus, options);
                            ui.add_space(8.0);
                        }
                        if menus.host_folders.is_none() {
                            menus.host_folders = Some(server_folders(options));
                        }
                        // Without a server (phones), its note above the
                        // whole width's map list.
                        if matches!(menus.host_folders, Some(Some(_))) {
                            let height = ui.available_height() - 30.0;
                            ui.columns(2, |cols| {
                                campaign_panel(&mut cols[0], menus, &mut options.config, height, actions);
                                maps_list(&mut cols[1], &maps, height, actions);
                            });
                        } else {
                            campaign_panel(ui, menus, &mut options.config, 0.0, actions);
                            ui.add_space(8.0);
                            maps_list(ui, &maps, ui.available_height() - 30.0, actions);
                        }
                    }
                    MenuTab::Demos => {
                        if menus.demos.is_none() {
                            menus.demos = Some(crate::demo::list(&demo_dirs));
                        }
                        demos_panel(ui, menus, &mut options.config, ui.available_height() - 30.0, actions);
                    }
                    MenuTab::Options => settings_panel(ui, menus, options, window.as_deref(), left, in_game.then_some(&mut *actions)),
                    MenuTab::Game => {
                        // Why most textures are missing, when it is that.
                        let report = texture_report.as_ref().map(|r| {
                            if base_found {
                                r.clone()
                            } else {
                                format!("{r}\n{}", crate::i18n::tr("Rexuiz's base game data was not found: download it in the Multiplayer tab (Game data)."))
                            }
                        });
                        game_panel(ui, menus, report.as_deref(), &server_menu, demo, save_data, left, actions)
                    }
                }
            });
        });
    }

    /// Draw a frame: the game's with the menus over it, or the menus on
    /// a dark background.
    fn redraw(&mut self, event_loop: &ActiveEventLoop) {
        let (Some(window), Some(ui)) = (self.window.clone(), self.ui.as_mut()) else { return };
        let ctx = ui.ctx.clone();
        // Phones (Android): a landscape screen is only about 400 points
        // high at the system's scale, too little for the menus; zoomed out
        // to 600 points at least (not below 0.6, for touch).
        if cfg!(target_os = "android") {
            let points = window.inner_size().height as f32 / window.scale_factor() as f32;
            let zoom = (points / 600.0).clamp(0.6, 1.0);
            if (ctx.zoom_factor() - zoom).abs() > 0.01 {
                ctx.set_zoom_factor(zoom);
            }
        }
        let mut input = ui.state.take_egui_input(&window);
        // A Joy-Con points in the menus: its turn moves a pointer, ZR or A
        // clicks ([`Self::joycon_keys`]), its stick scrolls.
        let (yaw, pitch) = crate::joycon::take_pointer();
        let menus_shown = self.game.is_none() || self.menu_open || self.typing.is_some() || self.console.open;
        let now = std::time::Instant::now();
        let dt = self.joy_moved.map_or(0.016, |t| now.duration_since(t).as_secs_f32()).clamp(0.001, 0.1);
        self.joy_moved = Some(now);
        if let (true, Some(stick)) = (menus_shown, crate::joycon::stick_y()) {
            let screen = ctx.content_rect();
            let start = self.joy_pointer.unwrap_or(screen.center());
            let held = self.joy_hold.is_some_and(|until| now < until);
            let pos = if held {
                start
            } else {
                (start + pointer_step(yaw, pitch, dt, screen.width(), self.options.config.joycon_pointer)).clamp(screen.min, screen.max)
            };
            if pos != start || self.joy_pointer.is_none() {
                input.events.push(egui::Event::PointerMoved(pos));
            }
            self.joy_pointer = Some(pos);
            input.events.append(&mut self.joy_events);
            if stick.abs() > 0.3 {
                input.events.push(egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, stick * 15.0),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            ctx.request_repaint();
        } else {
            self.joy_events.clear();
        }
        let joy_pointer = self.joy_pointer.filter(|_| menus_shown && crate::joycon::stick_y().is_some());
        // The on-screen keyboard covers the window's bottom (Android): the
        // menus are laid out above it, and egui scrolls the focused field
        // into what shows. Android tells how much shows only to windows
        // that are not full-screen; else, while a text field has the focus
        // (the keyboard is up), the top 45%, what a landscape keyboard
        // leaves.
        //
        // Only for a field the keyboard would cover (its bottom below that
        // 45%), decided once per field: re-laying out for a field already
        // in view scrolled the page under it, and on some phones the field
        // lost and took back the focus for ever, the keyboard closing and
        // opening.
        let height = window.inner_size().height;
        let focused = ctx.egui_wants_keyboard_input().then(|| ctx.memory(|m| m.focused())).flatten();
        let lift = match (focused, self.keyboard_lift) {
            (None, _) => None,
            (Some(id), Some((same, lift))) if id == same => Some((id, lift)),
            (Some(id), _) => {
                let bottom = ctx.read_response(id).map_or(f32::MAX, |r| r.rect.bottom());
                Some((id, bottom > ctx.content_rect().height() * 0.45))
            }
        };
        self.keyboard_lift = lift;
        let fraction = (cfg!(target_os = "android") && lift.is_some_and(|(_, lift)| lift))
            .then(|| crate::visible_height(height).map_or(0.45, |v| v as f32 / height as f32));
        if let (Some(fraction), Some(rect)) = (fraction, input.screen_rect.as_mut()) {
            rect.max.y = rect.min.y + rect.height() * fraction;
        }
        let mut actions = Vec::new();
        if let Some(game) = &mut self.game {
            for line in game.take_console_lines() {
                self.console.print(line);
            }
        }
        let egui_start = std::time::Instant::now();
        let output = ctx.run_ui(input, |root| {
            actions = self.menus(root);
            if self.console.open {
                console_overlay(root.ctx(), &mut self.console, &mut actions);
            }
            // The Joy-Con's pointer, over everything.
            if let Some(pos) = joy_pointer {
                let painter = root.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("joycon pointer")));
                painter.circle(pos, 7.0, egui::Color32::from_rgba_unmultiplied(255, 255, 255, 200), egui::Stroke::new(2.0, egui::Color32::BLACK));
            }
        });
        self.keep_settings();
        let ui = self.ui.as_mut().expect("checked above");
        ui.state.handle_platform_output(&window, output.platform_output);
        let primitives = ui.ctx.tessellate(output.shapes, output.pixels_per_point);
        if let Some(game) = &mut self.game {
            game.profile.add("menus and console (egui)", egui_start.elapsed());
        }
        let pixels_per_point = output.pixels_per_point;
        // With those of frames not drawn, oldest first.
        let mut textures = std::mem::take(&mut ui.pending);
        textures.append(output.textures_delta);
        let painter = &mut ui.painter;
        let mut textures_applied = false;
        if self.game.is_none()
            && let Some(gpu) = &self.gpu
        {
            for (id, deltas) in &textures.set {
                for delta in deltas {
                    painter.update_texture(&gpu.device, &gpu.queue, *id, delta);
                }
            }
            textures_applied = true;
        }
        let mut paint = |gpu: &Gpu, encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView| {
            if !textures_applied {
                for (id, deltas) in &textures.set {
                    for delta in deltas {
                        painter.update_texture(&gpu.device, &gpu.queue, *id, delta);
                    }
                }
                textures_applied = true;
            }
            // The size of the surface drawn into, which can lag behind the
            // window's (a switch to fullscreen resizes it at the next
            // Resized event): egui's clip rectangles must stay inside it.
            let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: [gpu.config.width, gpu.config.height], pixels_per_point };
            painter.update_buffers(&gpu.device, &gpu.queue, encoder, &primitives, &screen);
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("menus"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
            painter.render(&mut pass.forget_lifetime(), &primitives, &screen);
        };
        match &mut self.game {
            Some(game) => game.window_event(event_loop, WindowEvent::RedrawRequested, &mut paint),
            None => {
                if let Some(gpu) = &mut self.gpu {
                    let size = window.inner_size();
                    if (size.width, size.height) != (gpu.config.width, gpu.config.height) {
                        gpu.resize(size.width, size.height);
                    }
                }
                if let Some(gpu) = &mut self.gpu
                    && let Some(frame) = gpu.frame()
                {
                    let mut encoder = gpu.device.create_command_encoder(&Default::default());
                    // The background, then the menus.
                    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("background"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &frame.view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.02, g: 0.03, b: 0.05, a: 1.0 }), store: wgpu::StoreOp::Store },
                        })],
                        ..Default::default()
                    });
                    paint(gpu, &mut encoder, &frame.view);
                    gpu.present(encoder, frame);
                }
            }
        }
        if textures_applied {
            for id in &textures.free {
                ui.painter.free_texture(id);
            }
        } else {
            // Nothing drawn (in a game too): kept for the next frame.
            ui.pending = textures;
        }
        if self.load.is_some() {
            self.load_shown = true;
        }
        for action in actions {
            self.act(action, event_loop);
        }
    }
}

/// The main menu's tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum MenuTab {
    /// The public servers and an address to join.
    #[default]
    Multiplayer,
    /// Host a game (`tab_multiplayer_create.qc`).
    Create,
    /// The local maps.
    Singleplayer,
    /// The demos to watch (`tab_multiplayer_demolist.qc`).
    Demos,
    /// The settings.
    Options,
    /// In a game only, first: resume, leave, the server's items, the
    /// demo controls and the saved games.
    Game,
}

/// The dedicated server for `options`' game folders
/// ([`crate::server::find`]), or `viewer_server_binary` when set.
pub(crate) fn server_folders(options: &crate::Options) -> Option<crate::server::Folders> {
    let program = options.config.game_cvar("viewer_server_binary").filter(|p| !p.trim().is_empty()).map(std::path::PathBuf::from);
    crate::server::find(&options.dirs, program.as_deref())
}

/// The bot skills of the menu (`skill`).
const SKILLS: [(i32, &str); 11] = [(0, "Botlike"), (4, "Beginner"), (8, "You will win"), (12, "You can win"), (16, "You might win"), (20, "Advanced"), (24, "Expert"), (28, "Pro"), (32, "Assassin"), (36, "Unhuman"), (40, "Godlike")];

/// A limit's box and slider (`checkbox_slider.qc`, off value 0): off sets
/// `name` to 0, no limit; on gives it the game's default back, else
/// `min`.
fn limit_slider(ui: &mut egui::Ui, c: &mut crate::config::Config, label: &str, name: &str, range: std::ops::RangeInclusive<f32>, step: f64) {
    let value = c.game_number(name, 0.0);
    let mut on = value != 0.0;
    if ui.checkbox(&mut on, crate::i18n::tr_owned(label)).on_hover_text(name).changed() {
        let back = crate::cvars::default(name).and_then(|v| v.parse::<f32>().ok()).filter(|v| *v != 0.0).unwrap_or(*range.start());
        c.set_game(name, if on { format!("{back}") } else { "0".into() });
    }
    ui.add_enabled_ui(on, |ui| game_slider(ui, c, name, range, step, 0.0));
}

/// The Create tab (`tab_multiplayer_create.qc`): the game type; its maps,
/// each ticked into the rotation (`g_maplist`) and one selected; the
/// match settings; and Start, which hosts the selected map on the Rust
/// server or Rexuiz's ([`crate::server::Engine`]) and joins it. `height`: the
/// points it may take.
fn create_panel(ui: &mut egui::Ui, menus: &mut Menus, options: &mut crate::Options, height: f32, actions: &mut Vec<Action>) {
    use crate::server;
    // No folders: no game data to host with.
    let Some(Some(folders)) = &menus.host_folders else {
        ui.label(crate::i18n::tr("The game data is missing: download it first (Game data, in the Multiplayer tab)."));
        return;
    };
    // The Rust server hosts unless `viewer_server` says Rexuiz's.
    let rexuiz = options.config.game_cvar("viewer_server").is_some_and(|v| v.trim() == "rexuiz");
    let server_name = match (&folders.program, rexuiz) {
        (Some(program), true) => program.display().to_string(),
        _ => crate::i18n::tr("the Rust server, in the viewer").to_string(),
    };
    ui.small(crate::i18n::trf("Server: {}", &[&server_name]));
    let c = &mut options.config;
    let dirs = options.dirs.clone();
    let maps = menus.host_maps.get_or_insert_with(|| crate::open_vfs(&dirs).map(|vfs| server::maps(&vfs, &|n| c.game_number(n, 0.0))).unwrap_or_default());
    let kind = c.game_cvar("_gametype").and_then(|n| server::game_type(&n)).unwrap_or(&server::GAME_TYPES[0]);
    let frustrating = c.game_number("g_maplist_allow_frustrating", 0.0);
    let shown: Vec<&(String, server::MapInfo)> = maps.iter().filter(|(_, m)| server::listed(m, kind.maps, frustrating)).collect();
    // The selection goes back to the first map when it is not listed
    // (another game type).
    if !shown.iter().any(|(n, _)| Some(n) == menus.host_map.as_ref()) {
        menus.host_map = shown.first().map(|(n, _)| n.clone());
    }
    ui.horizontal_wrapped(|ui| {
        for t in server::GAME_TYPES {
            if ui.selectable_label(t.name == kind.name, t.title).on_hover_text(format!("_gametype {}", t.name)).clicked() {
                c.set_game("_gametype", t.name.into());
            }
        }
    });
    ui.separator();
    let rotation: Vec<String> = c.game_cvar("g_maplist").unwrap_or_default().split_whitespace().map(str::to_string).collect();
    ui.columns(2, |cols| {
        let ui = &mut cols[0];
        ui.horizontal(|ui| {
            ui.strong(crate::i18n::trf("Maps ({})", &[&shown.len()]));
            if ui.button(crate::i18n::tr("All")).on_hover_text(crate::i18n::tr("Every map in the rotation (g_maplist)")).clicked() {
                let all: Vec<&str> = maps.iter().filter(|(_, m)| server::listed_all(m)).map(|(n, _)| n.as_str()).collect();
                c.set_game("g_maplist", all.join(" "));
            }
            if ui.button(crate::i18n::tr("None")).on_hover_text(crate::i18n::tr("An empty rotation: every map of the type")).clicked() {
                c.set_game("g_maplist", String::new());
            }
        });
        egui::ScrollArea::vertical().id_salt("host maps").max_height((height - 40.0).max(120.0)).auto_shrink([false, true]).show(ui, |ui| {
            for (name, info) in &shown {
                ui.horizontal(|ui| {
                    let mut ticked = rotation.contains(name);
                    if ui.checkbox(&mut ticked, "").on_hover_text(crate::i18n::tr("In the map rotation (g_maplist)")).changed() {
                        let mut list: Vec<String> = rotation.iter().filter(|m| *m != name).cloned().collect();
                        if ticked {
                            list.insert(0, name.clone());
                        }
                        c.set_game("g_maplist", list.join(" "));
                    }
                    let selected = menus.host_map.as_ref() == Some(name);
                    let mut hover = format!("by {}", info.author);
                    if info.description != "<DESCRIPTION>" && !info.description.is_empty() {
                        hover = format!("{}\n{hover}", info.description);
                    }
                    let row = ui.selectable_label(selected, info.label(name)).on_hover_text(hover);
                    if row.clicked() {
                        menus.host_map = Some(name.clone());
                    }
                    // As in the game's list, a double click opens the map's
                    // information, where Play starts it.
                    if row.double_clicked() {
                        menus.host_info = Some(name.clone());
                    }
                });
            }
        });
        let ui = &mut cols[1];
        egui::ScrollArea::vertical().id_salt("host settings").max_height((height - 70.0).max(120.0)).auto_shrink([false, true]).show(ui, |ui| {
        ui.strong(crate::i18n::tr("Match settings"));
        egui::Grid::new("create").num_columns(2).show(ui, |ui| {
            ui.label(crate::i18n::tr("Server mode")).on_hover_text("menu_public");
            game_choice(ui, c, "menu_public", &[(-1, "Single player"), (0, "Private"), (1, "Public")], 0.0);
            ui.end_row();
            ui.label(crate::i18n::tr("PIN code")).on_hover_text(crate::i18n::tr("sv_pin_code: players must give it to join; digits only"));
            let mut pin = c.game_cvar("sv_pin_code").unwrap_or_default();
            if ui.add(egui::TextEdit::singleline(&mut pin).desired_width(120.0)).changed() {
                c.set_game("sv_pin_code", pin.chars().filter(char::is_ascii_digit).collect());
            }
            ui.end_row();
            ui.label(crate::i18n::tr("Server name")).on_hover_text(crate::i18n::tr("hostname; empty for \"NAME's Rexuiz server\""));
            let default_name = c.game_number("menu_use_default_hostname", 1.0) != 0.0;
            let mut host = if default_name { String::new() } else { c.game_cvar("hostname").unwrap_or_default() };
            let hint = format!("{}'s Rexuiz server", strip_colours(&c.name));
            if ui.add(egui::TextEdit::singleline(&mut host).hint_text(hint).desired_width(200.0)).changed() {
                if host.trim().is_empty() {
                    c.set_game("menu_use_default_hostname", "1".into());
                } else {
                    c.set_game("menu_use_default_hostname", "0".into());
                    c.set_game("hostname", host);
                }
            }
            ui.end_row();
            limit_slider(ui, c, "Time limit (min)", "g_timelimit", 1.0..=60.0, 0.5);
            ui.end_row();
            match kind.limit {
                Some(l) => limit_slider(ui, c, l.label, l.cvar, l.min..=l.max, f64::from(l.step)),
                None => {
                    ui.add_enabled(false, egui::Checkbox::new(&mut false, "Point limit"));
                    ui.label(crate::i18n::tr("none in this mode"));
                }
            }
            ui.end_row();
            ui.label(crate::i18n::tr("Player slots")).on_hover_text("menu_maxplayers");
            game_slider(ui, c, "menu_maxplayers", 1.0..=64.0, 1.0, 8.0);
            ui.end_row();
            ui.label(crate::i18n::tr("Humans and bots, at least")).on_hover_text(crate::i18n::tr("menu_minplayers: bots fill the game up to it"));
            game_slider(ui, c, "menu_minplayers", 0.0..=32.0, 1.0, 0.0);
            ui.end_row();
            ui.label(crate::i18n::tr("Extra bots")).on_hover_text("bot_number");
            game_slider(ui, c, "bot_number", 0.0..=32.0, 1.0, 0.0);
            ui.end_row();
            ui.label(crate::i18n::tr("Bot skill")).on_hover_text("skill");
            game_choice(ui, c, "skill", &SKILLS, 4.0);
            ui.end_row();
            ui.label(crate::i18n::tr("Teams"));
            match kind.teams {
                Some(teams) => {
                    let before = c.game_number(teams, 0.0);
                    game_choice(ui, c, teams, &[(0, "Default"), (2, "2 teams"), (3, "3 teams"), (4, "4 teams")], 0.0);
                    let after = c.game_number(teams, 0.0);
                    if after != before {
                        for other in server::TEAMS_ALSO {
                            c.set_game(other, format!("{after}"));
                        }
                    }
                }
                None => {
                    ui.add_enabled(false, egui::Button::new(crate::i18n::tr("Default")));
                }
            }
            ui.end_row();
            ui.label("");
            game_check(ui, c, "rm", "RocketMinsta", false);
            ui.end_row();
            ui.label(crate::i18n::tr("UDP port")).on_hover_text(crate::i18n::tr("port: the next free one is taken when it is busy"));
            let mut port = c.game_number("port", 26000.0) as i64;
            if ui.add(egui::DragValue::new(&mut port).range(1..=65535)).changed() {
                c.set_game("port", port.to_string());
            }
            ui.end_row();
        });
        mutators_section(ui, c);
        old_mutators_section(ui, c);
        });
        ui.add_space(8.0);
        let single = c.game_number("menu_public", 0.0) < 0.0;
        let title = crate::i18n::tr(if single { "Start game!" } else { "Start multiplayer!" });
        let map = menus.host_map.clone();
        let button = ui.add_enabled(map.is_some(), egui::Button::new(egui::RichText::new(title).size(18.0)).min_size(egui::vec2(220.0, 36.0)));
        if let (true, Some(map)) = (button.clicked(), map) {
            actions.push(Action::Host(map));
        }
        ui.small(crate::i18n::tr("The server stops when you leave the game. Double-click a map for its information."));
    });
    map_info_window(ui.ctx(), menus, &dirs, actions);
}

/// The Create tab's Map Information dialog (`dialog_mapinfo.qc`) for
/// `menus.host_info`: the map's picture, title, author, features, the
/// game types it supports among all, its description, Close and Play.
fn map_info_window(ctx: &egui::Context, menus: &mut Menus, dirs: &[std::path::PathBuf], actions: &mut Vec<Action>) {
    use crate::server;
    let Some(map) = menus.host_info.clone() else { return };
    let Some(info) = menus.host_maps.iter().flatten().find(|(n, _)| *n == map).map(|(_, i)| i.clone()) else {
        menus.host_info = None;
        return;
    };
    if menus.host_picture.as_ref().is_none_or(|(n, _)| *n != map) {
        let vfs = crate::open_vfs(dirs).ok();
        let texture = vfs.as_ref().and_then(|v| server::picture_names(&map).iter().find_map(|n| rexuiz_assets::image::load(v, n))).map(|image| {
            let pixels = egui::ColorImage::from_rgba_unmultiplied([image.width as usize, image.height as usize], &image.rgba);
            ctx.load_texture(format!("map picture {map}"), pixels, egui::TextureOptions::LINEAR)
        });
        menus.host_picture = Some((map.clone(), texture));
    }
    let mut open = true;
    let mut close = false;
    egui::Window::new(crate::i18n::tr("Map information")).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
        ui.horizontal_top(|ui| {
            if let Some((_, Some(texture))) = &menus.host_picture {
                // 4:3, as the dialog's picture.
                ui.add(egui::Image::new(texture).fit_to_exact_size(egui::vec2(320.0, 240.0)));
            }
            ui.vertical(|ui| {
                egui::Grid::new("map info grid").num_columns(2).show(ui, |ui| {
                    ui.label(crate::i18n::tr("Map:"));
                    ui.monospace(&map);
                    ui.end_row();
                    ui.label(crate::i18n::tr("Title:"));
                    ui.colored_label(egui::Color32::from_rgb(255, 255, 160), &info.title);
                    ui.end_row();
                    ui.label(crate::i18n::tr("Author:"));
                    ui.colored_label(egui::Color32::from_rgb(160, 200, 255), &info.author);
                    ui.end_row();
                    ui.label(crate::i18n::tr("Features:"));
                    ui.label(server::features_text(info.features));
                    ui.end_row();
                });
                ui.label(crate::i18n::tr("Game types:"));
                egui::Grid::new("map info types").num_columns(2).show(ui, |ui| {
                    for (i, t) in server::GAME_TYPES.iter().enumerate() {
                        let text = egui::RichText::new(t.title);
                        ui.label(if info.types & t.maps != 0 { text.strong() } else { text.weak().strikethrough() });
                        if i % 2 == 1 {
                            ui.end_row();
                        }
                    }
                });
            });
        });
        if !info.description.is_empty() && info.description != "<DESCRIPTION>" {
            ui.add(egui::Label::new(&info.description).wrap());
        }
        ui.horizontal(|ui| {
            if ui.button(crate::i18n::tr("Close")).clicked() {
                close = true;
            }
            if ui.button(crate::i18n::tr("Play")).on_hover_text(crate::i18n::tr("Start the server on this map")).clicked() {
                actions.push(Action::Host(map.clone()));
                close = true;
            }
        });
    });
    if !open || close {
        menus.host_info = None;
    }
}

/// The Create tab's Mutators (`dialog_mutators.qc`): the profiles
/// `g_profile` enables, at most [`crate::server::PROFILES_MAX`], and those
/// to add.
fn mutators_section(ui: &mut egui::Ui, c: &mut crate::config::Config) {
    use crate::server;
    let g_profile = c.game_cvar("g_profile").unwrap_or_default();
    let text = |n: &str| c.game_cvar(n);
    let title = format!("{} {}", crate::i18n::tr("Mutators:"), server::profile_description(&g_profile, &text));
    egui::CollapsingHeader::new(title).id_salt("mutators").default_open(cfg!(test)).show(ui, |ui| {
        let describe = |name: &str| c.game_cvar(&format!("{name}_profile")).filter(|d| !d.is_empty()).map_or_else(|| name.to_string(), |d| format!("{name} ({d})"));
        let enabled: Vec<String> = server::enabled_profiles(&g_profile).into_iter().map(str::to_string).collect();
        let mut change = None;
        ui.columns(2, |cols| {
            cols[0].label(crate::i18n::tr("Available"));
            let full = enabled.len() >= server::PROFILES_MAX;
            egui::ScrollArea::vertical().id_salt("available profiles").max_height(160.0).show(&mut cols[0], |ui| {
                for p in server::profiles(&crate::cvars::names()) {
                    if !enabled.contains(&p) && ui.add_enabled(!full, egui::Button::new(format!("+ {}", describe(&p))).frame(false)).on_hover_text(crate::i18n::tr("Add to g_profile")).clicked() {
                        change = Some(server::profile_add(&g_profile, &p));
                    }
                }
            });
            cols[1].label(crate::i18n::trf("Enabled ({}/{})", &[&enabled.len(), &server::PROFILES_MAX]));
            for p in &enabled {
                if cols[1].add(egui::Button::new(format!("− {}", describe(p))).frame(false)).on_hover_text(crate::i18n::tr("Remove from g_profile")).clicked() {
                    change = Some(server::profile_remove(&g_profile, p));
                }
            }
        });
        if let Some(v) = change {
            c.set_game("g_profile", v);
        }
    });
}

/// The Create tab's Old mutators (`dialog_oldmutators.qc`): rules,
/// start weapons and start ammunition.
fn old_mutators_section(ui: &mut egui::Ui, c: &mut crate::config::Config) {
    use crate::server;
    let title = format!("{} {}", crate::i18n::tr("Old mutators:"), server::old_mutators_summary(&|n| c.game_number(n, 0.0)));
    egui::CollapsingHeader::new(title).id_salt("old mutators").default_open(cfg!(test)).show(ui, |ui| {
        ui.strong(crate::i18n::tr("Gameplay"));
        game_check(ui, c, "g_footsteps", "Footsteps", false);
        ui.horizontal(|ui| {
            // g_gravity in percent of 800, Rexuiz's display.
            let mut percent = (c.game_number("g_gravity", 800.0) / 8.0).round();
            ui.label(crate::i18n::tr("Gravity")).on_hover_text("g_gravity");
            if ui.add(egui::Slider::new(&mut percent, 10.0..=200.0).step_by(1.0).fixed_decimals(0).suffix(" %")).changed() {
                c.set_game("g_gravity", format!("{}", percent * 8.0));
            }
        });
        game_check(ui, c, "g_runes", "Runes", false);
        game_check(ui, c, "g_grappling_hook", "Grappling hook", false);
        game_check(ui, c, "g_jetpack", "Jet pack", false);
        game_check(ui, c, "g_pinata", "Pinata", false);
        let pinata = c.game_number("g_pinata", 0.0) != 0.0;
        ui.indent("pinata", |ui| ui.add_enabled_ui(pinata, |ui| game_check(ui, c, "g_pinata_drop_all", "Drop all weapons", false)));
        game_check(ui, c, "g_pickup_items", "Pickup items", false);
        let items = c.game_number("g_pickup_items", 0.0) != 0.0;
        ui.indent("items", |ui| {
            ui.add_enabled_ui(items, |ui| {
                game_check(ui, c, "g_pickup_weapons", "Pickup weapons", false);
                // checkbox_make2(2, 0): on is the alternative mode 2.
                let mut stay = c.game_number("g_weapon_stay", 0.0) != 0.0;
                if ui.checkbox(&mut stay, crate::i18n::tr("Weapons stay")).on_hover_text("g_weapon_stay").changed() {
                    c.set_game("g_weapon_stay", if stay { "2" } else { "0" }.into());
                }
            })
        });
        game_check(ui, c, "g_use_ammunition", "Use ammunition", false);
        game_check(ui, c, "g_minstagib", "MinstaGib", false);
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Akimbo")).on_hover_text("g_akimbo_weapons");
            let now = c.game_cvar("g_akimbo_weapons").unwrap_or_default();
            for (value, title) in [("none", "None"), ("laser", "Laser"), ("all", "All")] {
                if ui.selectable_label(now == value, title).clicked() {
                    c.set_game("g_akimbo_weapons", value.into());
                }
            }
        });
        ui.strong(crate::i18n::tr("Start weapons"));
        egui::Grid::new("start weapons").num_columns(3).show(ui, |ui| {
            for (i, (title, weapon)) in server::START_WEAPONS.iter().enumerate() {
                game_check(ui, c, &format!("g_start_weapon_{weapon}"), title, false);
                if i % 3 == 2 {
                    ui.end_row();
                }
            }
        });
        ui.strong(crate::i18n::tr("Start ammo"));
        let ammo = c.game_number("g_use_ammunition", 0.0) != 0.0;
        ui.add_enabled_ui(ammo, |ui| {
            egui::Grid::new("start ammo").num_columns(2).show(ui, |ui| {
                for (title, kind) in [("Shells", "shells"), ("Rockets", "rockets"), ("Bullets", "nails"), ("Cells", "cells")] {
                    let name = format!("g_start_ammo_{kind}");
                    ui.label(crate::i18n::tr(title)).on_hover_text(&name);
                    game_slider(ui, c, &name, 0.0..=100.0, 5.0, 0.0);
                    ui.end_row();
                }
            });
        });
    });
}

/// The Singleplayer tab's Campaign (`tab_singleplayer_campaign.qc`): the
/// campaigns (`g_campaign_name`), their levels as far as the progress
/// shows them, the difficulty (`menu_campaign_skill`) and Start, in
/// `height` points. A level starts on a server of this computer
/// ([`crate::server::Engine`]), which plays the next ones and saves the
/// progress.
fn campaign_panel(ui: &mut egui::Ui, menus: &mut Menus, c: &mut crate::config::Config, height: f32, actions: &mut Vec<Action>) {
    use crate::campaign;
    ui.strong(crate::i18n::tr("Campaign"));
    let Some(Some(folders)) = &menus.host_folders else {
        ui.label(crate::i18n::tr("The game data is missing: download it first (Game data, in the Multiplayer tab)."));
        return;
    };
    let data = folders.data();
    // Rexuiz's Load Game dialog, folded.
    let saved = menus.saves.get_or_insert_with(|| crate::saves::list(&data, &std::fs::read_to_string(data.join("config.cfg")).unwrap_or_default())).len();
    egui::CollapsingHeader::new(crate::i18n::trf("Load game ({} saved)", &[&saved])).id_salt("load game").show(ui, |ui| saved_games(ui, &mut menus.saves, &mut menus.save_slot, &data, false, actions));
    let progress = menus.campaign_progress.get_or_insert_with(|| std::fs::read_to_string(data.join(campaign::PROGRESS_FILE)).map(|t| campaign::read_progress(&t)).unwrap_or_default());
    let current = campaign::find(&c.game_cvar("g_campaign_name").unwrap_or_default());
    ui.horizontal_wrapped(|ui| {
        for camp in &campaign::CAMPAIGNS {
            if ui.selectable_label(camp.name == current.name, camp.button).on_hover_text(format!("g_campaign_name {}", camp.name)).clicked() && camp.name != current.name {
                c.set_game("g_campaign_name", camp.name.into());
                menus.campaign_level = None;
            }
        }
    });
    let reached = campaign::reached(current, progress);
    let listed = campaign::listed(current, reached);
    // The selection never goes past the level reached
    // (`gui_rexuiz_campaign_select`).
    let selected = menus.campaign_level.unwrap_or(reached).min(reached).min(current.levels.len().saturating_sub(1));
    if !current.title.is_empty() {
        ui.label(egui::RichText::new(current.title).weak());
    }
    egui::ScrollArea::vertical().id_salt("campaign levels").max_height((height - 90.0).max(120.0)).auto_shrink([false, true]).show(ui, |ui| {
        for (i, level) in current.levels.iter().enumerate().take(listed) {
            let open = i <= reached;
            let mark = if i < reached { "✔ " } else { "" };
            let head = format!("{mark}Level {}: {}", i + 1, if open { level.title } else { "???" });
            let text = if open { egui::RichText::new(head).strong() } else { egui::RichText::new(head).weak() };
            let row = ui.add_enabled(open, egui::Button::selectable(i == selected, text));
            if row.clicked() {
                menus.campaign_level = Some(i);
            }
            if row.double_clicked() {
                let difficulty = c.game_number("menu_campaign_skill", 1.0) as i32;
                actions.push(Action::Campaign(campaign::Start { campaign: current, level: i, difficulty, reached }));
            }
            if open && !level.text.is_empty() {
                ui.indent(i, |ui| ui.add(egui::Label::new(egui::RichText::new(level.text).weak()).wrap()));
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(crate::i18n::tr("Difficulty")).on_hover_text("menu_campaign_skill");
        let now = c.game_number("menu_campaign_skill", 1.0) as i32;
        for (value, title) in campaign::DIFFICULTIES {
            if ui.radio(now == value, title).clicked() {
                c.set_game("menu_campaign_skill", value.to_string());
            }
        }
    });
    if ui.add(egui::Button::new(egui::RichText::new(crate::i18n::tr("Start game!")).size(18.0)).min_size(egui::vec2(200.0, 34.0))).clicked() {
        let difficulty = c.game_number("menu_campaign_skill", 1.0) as i32;
        actions.push(Action::Campaign(campaign::Start { campaign: current, level: selected, difficulty, reached }));
    }
}

/// Rexuiz's radio dialog (`dialog_radio.qc`): On asks the server for its
/// track (`cmd radiotoggle 1`), Off stops it (`cd reset`), and "Play next
/// track" is `_radio`.
fn radio_window(ctx: &egui::Context, open: &mut bool, c: &mut crate::config::Config, actions: &mut Vec<Action>) {
    if !*open {
        return;
    }
    let mut done = false;
    egui::Window::new(crate::i18n::tr("Radio")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO).show(ctx, |ui| {
        ui.horizontal(|ui| {
            if ui.add_sized([110.0, 30.0], egui::Button::new(egui::RichText::new(crate::i18n::tr("On")).color(egui::Color32::from_rgb(120, 230, 120)))).clicked() {
                actions.push(Action::Console("cmd radiotoggle 1".into()));
            }
            if ui.add_sized([110.0, 30.0], egui::Button::new(egui::RichText::new(crate::i18n::tr("Off")).color(egui::Color32::from_rgb(240, 120, 120)))).clicked() {
                actions.push(Action::Console("cd reset".into()));
            }
        });
        game_check(ui, c, "_radio", "Play next track", false);
        if ui.add_sized([ui.available_width(), 30.0], egui::Button::new(crate::i18n::tr("Done"))).clicked() {
            done = true;
        }
    });
    if done {
        *open = false;
    }
}

/// The DLC holding the menu's music (`menu_dlc_extra`'s `music_intro`).
const MENU_MUSIC_DLC: &str = "music_intro";

/// Open the Credits dialog (`dialog_credits.qc`): `rexuiz-credits.txt`
/// of the game data.
fn open_credits(menus: &mut Menus, dirs: &[std::path::PathBuf]) {
    let vfs = crate::open_local(dirs, &[MENU_MUSIC_DLC]).ok();
    let read = |name: &str| vfs.as_ref().and_then(|v| v.read(name)).map(|d| String::from_utf8_lossy(&d).into_owned());
    let text = read("rexuiz-credits.txt").unwrap_or_default();
    let mut lines: Vec<String> = RUST_CLIENT_CREDITS.iter().map(|l| l.to_string()).collect();
    lines.extend(text.lines().map(|l| l.trim_end().to_string()));
    // The menu music's attribution (CC-BY), from its DLC.
    if let Some(music) = read("music_intro_credits.txt") {
        lines.extend(["".to_string(), "**Menu music".to_string()]);
        lines.extend(music.lines().map(|l| l.trim_end().to_string()).filter(|l| !l.is_empty()));
    }
    menus.credits = Some((lines, std::time::Instant::now(), true));
}

/// The credits of this client, before the game's (`**` a title, `*` a
/// role, as `rexuiz-credits.txt`).
/// kasymovga (802.1ad in the game's credits) leads Rexuiz upstream,
/// the game and engine this client follows.
const RUST_CLIENT_CREDITS: [&str; 10] = [
    "**Rexuiz Rust client",
    "",
    "Gustavo Zamboni (https://github.com/gustavozamboni)",
    "*Project lead",
    "",
    "kasymovga, 802.1ad (https://github.com/kasymovga/rexuiz)",
    "*Rexuiz, the game this client plays",
    "",
    "Claude (Anthropic)",
    "*Programming assistant",
];

/// The Credits dialog: titles (`**`), roles (`*`) and names centred,
/// scrolling a line a second as the game's (`gui_rexuiz_credits_draw`)
/// until a wheel or a drag takes over; OK closes it.
fn credits_window(ctx: &egui::Context, menus: &mut Menus) {
    let Some((lines, opened, scrolling)) = &mut menus.credits else { return };
    let mut open = true;
    let mut close = false;
    egui::Window::new(crate::i18n::tr("Credits")).open(&mut open).collapsible(false).resizable(false).default_width(420.0).anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO).show(ctx, |ui| {
        let row = 22.0;
        let mut area = egui::ScrollArea::vertical().max_height(360.0).auto_shrink([false, false]);
        if *scrolling {
            area = area.vertical_scroll_offset(opened.elapsed().as_secs_f32() * row);
            ctx.request_repaint();
        }
        let out = area.show(ui, |ui| {
            ui.vertical_centered(|ui| {
                if lines.len() <= RUST_CLIENT_CREDITS.len() {
                    ui.label(crate::i18n::tr("rexuiz-credits.txt was not found in the game data."));
                }
                for line in lines.iter() {
                    let text = if let Some(t) = line.strip_prefix("**") {
                        egui::RichText::new(t).strong().size(18.0).color(egui::Color32::from_rgb(255, 210, 120))
                    } else if let Some(t) = line.strip_prefix('*') {
                        egui::RichText::new(t).weak().italics()
                    } else {
                        egui::RichText::new(line.as_str())
                    };
                    ui.add_sized([ui.available_width(), row - 4.0], egui::Label::new(text));
                }
            });
        });
        if out.inner_rect.contains(ctx.input(|i| i.pointer.hover_pos()).unwrap_or_default()) && ctx.input(|i| i.smooth_scroll_delta != egui::Vec2::ZERO || i.pointer.any_down()) {
            *scrolling = false;
        }
        if ui.add_sized([ui.available_width(), 30.0], egui::Button::new(crate::i18n::tr("OK"))).clicked() {
            close = true;
        }
    });
    if !open || close {
        menus.credits = None;
    }
}

/// The winner dialog (`dialog_winner.qc`): `gfx/winner` and the
/// campaign's end; OK opens the credits.
fn winner_window(ctx: &egui::Context, menus: &mut Menus, dirs: &[std::path::PathBuf]) {
    let Some(picture) = &mut menus.winner else { return };
    let texture = picture.get_or_insert_with(|| {
        let image = crate::open_vfs(dirs).ok().and_then(|v| rexuiz_assets::image::load(&v, "gfx/winner"))?;
        let pixels = egui::ColorImage::from_rgba_unmultiplied([image.width as usize, image.height as usize], &image.rgba);
        Some(ctx.load_texture("winner", pixels, egui::TextureOptions::LINEAR))
    });
    let mut ok = false;
    egui::Window::new(crate::i18n::tr("Congratulations!")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO).show(ctx, |ui| {
        ui.vertical_centered(|ui| {
            if let Some(t) = texture {
                ui.add(egui::Image::new(&*t).max_size(egui::vec2(320.0, 320.0)));
            }
            ui.add(egui::Label::new("You have successfully completed the Single Player Campaign!").wrap());
            if ui.add_sized([200.0, 30.0], egui::Button::new(crate::i18n::tr("OK"))).clicked() {
                ok = true;
            }
        });
    });
    if ok {
        menus.winner = None;
        open_credits(menus, dirs);
    }
}

/// Rexuiz's Load Game dialog (`dialog_saveload.qc`): the 14 slots in two
/// columns, the autosaves and quick saves last, then Save (`saving`: in a
/// game this computer hosts; the player's slots 1 to 10) and Load. A
/// double click loads. `saves` is read from `data` when `None`.
fn saved_games(ui: &mut egui::Ui, saves: &mut Option<Vec<crate::saves::Slot>>, selected: &mut Option<u32>, data: &std::path::Path, saving: bool, actions: &mut Vec<Action>) {
    use crate::saves;
    let list = saves.get_or_insert_with(|| saves::list(data, &std::fs::read_to_string(data.join("config.cfg")).unwrap_or_default()));
    let full = |n: u32| list.iter().find(|s| s.number == n);
    egui::Grid::new("save slots").num_columns(2).show(ui, |ui| {
        for row in 0..saves::SLOTS / 2 {
            if row == 5 {
                ui.label(egui::RichText::new(crate::i18n::tr("Autosave:")).weak());
                ui.label(egui::RichText::new(crate::i18n::tr("Quicksave:")).weak());
                ui.end_row();
            }
            for n in [row * 2 + 1, row * 2 + 2] {
                let text = full(n).map_or_else(|| if n <= saves::PLAYER_SLOTS { format!("{} {n}", saves::kind(n)) } else { saves::kind(n).to_string() }, |s| s.description.clone());
                let usable = full(n).is_some() || (saving && n <= saves::PLAYER_SLOTS);
                let text = if full(n).is_some() { egui::RichText::new(text) } else { egui::RichText::new(text).weak() };
                let button = ui.add_enabled(usable, egui::Button::selectable(*selected == Some(n), text).min_size(egui::vec2(170.0, 0.0)));
                if button.clicked() {
                    *selected = Some(n);
                }
                if button.double_clicked() && full(n).is_some() {
                    actions.push(Action::LoadGame(n));
                }
            }
            ui.end_row();
        }
    });
    ui.horizontal(|ui| {
        let chosen = *selected;
        if saving && ui.add_enabled(chosen.is_some_and(|n| n <= saves::PLAYER_SLOTS), egui::Button::new(crate::i18n::tr("Save"))).on_hover_text(crate::i18n::tr("save slotN")).clicked() {
            if let Some(n) = chosen {
                actions.push(Action::SaveGame(n));
                actions.push(Action::Resume);
            }
        }
        if ui.add_enabled(chosen.is_some_and(|n| full(n).is_some()), egui::Button::new(crate::i18n::tr("Load"))).on_hover_text(crate::i18n::tr("load slotN; quickload, the last quick save")).clicked() {
            if let Some(n) = chosen {
                actions.push(Action::LoadGame(n));
            }
        }
    });
}

/// The demo player (`demo_hud_draw`): a bar to drag by its title, with
/// the demo's name and [`DEMO_HUD_BUTTONS`] drawn with `pics` (the
/// button's tip as text when its picture is missing), at the bottom of
/// the screen to begin with.
fn demo_player(ctx: &egui::Context, demo: &(String, f64, bool, f32), pics: &[Option<egui::TextureHandle>], actions: &mut Vec<Action>) {
    let (name, time, paused, _) = demo;
    egui::Window::new(crate::demo::title(name))
        .id(egui::Id::unique("demo player"))
        .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -24.0))
        .collapsible(false)
        .resizable(false)
        .movable(true)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                for (i, (_, control, tip)) in DEMO_HUD_BUTTONS.iter().enumerate() {
                    // Pause shows play while paused.
                    let pic = if i == 2 && *paused { pics.get(DEMO_HUD_BUTTONS.len()) } else { pics.get(i) };
                    let button = match pic.and_then(Option::as_ref) {
                        Some(texture) => egui::Button::image(egui::Image::new(texture).fit_to_exact_size(egui::vec2(40.0, 40.0))),
                        None => egui::Button::new(crate::i18n::tr(tip)),
                    };
                    let enabled = control.is_some() || i == 5;
                    if ui.add_enabled(enabled, button).on_hover_text(crate::i18n::tr(tip)).on_disabled_hover_text(crate::i18n::tr(tip)).clicked() {
                        actions.push(match control {
                            Some(c) => Action::Demo(*c),
                            None => Action::Leave,
                        });
                    }
                }
            });
            let t = time.max(0.0) as u64;
            ui.small(format!("{}:{:02}", t / 60, t % 60));
        });
}

/// The game menu's controls of the demo played `(name, clock seconds,
/// paused, speed)`: pause, seek 10 or 30 s, the speed.
fn demo_controls(ui: &mut egui::Ui, demo: &(String, f64, bool, f32), actions: &mut Vec<Action>) {
    let (name, time, paused, speed) = demo;
    let t = time.max(0.0) as u64;
    ui.strong(format!("{} {name}: {}:{:02}", crate::i18n::tr("Demo"), t / 60, t % 60));
    ui.horizontal_wrapped(|ui| {
        for (label, seconds) in [("◀◀ 30 s", -30.0), ("◀ 10 s", -10.0)] {
            if ui.button(label).on_hover_text(format!("rewind {seconds}")).clicked() {
                actions.push(Action::Demo(DemoControl::Seek(seconds)));
            }
        }
        if ui.button(if *paused { "▶ Play" } else { "Pause" }).on_hover_text("pausedemo").clicked() {
            actions.push(Action::Demo(DemoControl::TogglePause));
        }
        for (label, seconds) in [("10 s ▶", 10.0), ("30 s ▶▶", 30.0)] {
            if ui.button(label).on_hover_text(format!("rewind {seconds}")).clicked() {
                actions.push(Action::Demo(DemoControl::Seek(seconds)));
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(crate::i18n::tr("Speed")).on_hover_text("slowmo");
        for s in DEMO_SPEEDS {
            if ui.selectable_label((s - speed).abs() < 1e-3, format!("×{s}")).clicked() {
                actions.push(Action::Demo(DemoControl::Speed(s)));
            }
        }
    });
}

/// The Demos tab: `cl_autodemo`, the filter, and the demos found, each
/// to play or to run as a timedemo, in `height` points.
fn demos_panel(ui: &mut egui::Ui, menus: &mut Menus, c: &mut crate::config::Config, height: f32, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        game_check(ui, c, "cl_autodemo", "Record demos while playing", false);
        game_check(ui, c, "menu_demo_hud", "Enable demo player", false);
        let format = c.game_cvar("cl_autodemo_nameformat").unwrap_or_else(|| "autodemos/%Y-%m-%d_%H-%M".into());
        ui.label(egui::RichText::new(format!("(to ~/.rexuiz/data/{format}_MAP.dem)")).weak());
    });
    ui.horizontal(|ui| {
        ui.label(crate::i18n::tr("Filter"));
        ui.add(egui::TextEdit::singleline(&mut menus.demo_filter).desired_width(240.0));
        if ui.button(crate::i18n::tr("Clear")).clicked() {
            menus.demo_filter.clear();
        }
        if ui.button(crate::i18n::tr("Refresh")).clicked() {
            menus.demos = None;
        }
    });
    let filter = menus.demo_filter.to_lowercase();
    let demos: Vec<&(String, std::path::PathBuf)> = menus.demos.iter().flatten().filter(|(n, _)| n.to_lowercase().contains(&filter)).collect();
    if demos.is_empty() {
        ui.label(crate::i18n::tr("No demo found in demos/ or autodemos/ of the game data folders."));
        return;
    }
    egui::ScrollArea::vertical().id_salt("demos").max_height(height.max(120.0)).auto_shrink([false, true]).show(ui, |ui| {
        egui::Grid::new("demo_rows").num_columns(3).striped(true).show(ui, |ui| {
            for (name, path) in demos {
                ui.label(name.as_str());
                if ui.button(crate::i18n::tr("Play")).clicked() {
                    actions.push(Action::PlayDemo(path.clone(), name.clone(), false));
                }
                if ui.button(crate::i18n::tr("Timedemo")).on_hover_text(crate::i18n::tr("As fast as it draws, then the frame rate")).clicked() {
                    actions.push(Action::PlayDemo(path.clone(), name.clone(), true));
                }
                ui.end_row();
            }
        });
    });
}

/// The main menu's public servers: a refresh button, a filter and the
/// table, at most `table_height` points high.
fn servers_column(ui: &mut egui::Ui, menus: &mut Menus, table_height: f32, actions: &mut Vec<Action>) {
    let browsing = menus.browse.as_mut().map(Browse::poll);
    ui.horizontal(|ui| {
        ui.strong(crate::i18n::tr("Public servers"));
        let text = crate::i18n::tr(if browsing == Some(true) { "Searching..." } else { "Refresh" });
        if ui.add_enabled(browsing != Some(true), egui::Button::new(text)).clicked() {
            menus.browse = Some(Browse::start());
        }
        if browsing == Some(true) {
            ui.spinner();
        }
    });
    ui.add(egui::TextEdit::singleline(&mut menus.filter).hint_text(crate::i18n::tr("Filter by name or map")).desired_width(f32::INFINITY));
    if let Some(browse) = &menus.browse {
        let filter = menus.filter.trim().to_lowercase();
        let mut shown: Vec<serverlist::Entry> = browse
            .servers
            .iter()
            .filter(|e| filter.is_empty() || strip_colours(&e.info.name).to_lowercase().contains(&filter) || e.info.map.to_lowercase().contains(&filter))
            .cloned()
            .collect();
        if shown.is_empty() && browsing == Some(false) {
            ui.label(crate::i18n::tr(if browse.servers.is_empty() { "No server answered." } else { "No server matches the filter." }));
        }
        sort_servers(&mut shown, menus.sort.0, menus.sort.1);
        server_table(ui, &shown, table_height.max(120.0), &mut menus.sort, actions);
    }
}

/// The Multiplayer tab's field to join a server by its address.
fn join_address(ui: &mut egui::Ui, menus: &mut Menus, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        ui.strong(crate::i18n::tr("Join an address"));
        let field = ui.add(egui::TextEdit::singleline(&mut menus.address).hint_text("host:port").desired_width(200.0));
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if ui.button(crate::i18n::tr("Join")).clicked() || enter {
            match std::net::ToSocketAddrs::to_socket_addrs(menus.address.trim()).ok().and_then(|mut a| a.next()) {
                Some(server) => actions.push(Action::Join(server)),
                None => menus.error = Some(format!("{}: not an address", menus.address.trim())),
            }
        }
    });
}

/// The Singleplayer tab: the local maps, a list at most `height` points
/// high; a click starts one.
fn maps_list(ui: &mut egui::Ui, maps: &[String], height: f32, actions: &mut Vec<Action>) {
    ui.strong(crate::i18n::tr("Play a map"));
    egui::ScrollArea::vertical().id_salt("maps").max_height(height.max(120.0)).auto_shrink([false, true]).show(ui, |ui| {
        for map in maps {
            // "maps/name.bsp" shows as "name".
            let name = map.trim_start_matches("maps/").trim_end_matches(".bsp");
            if ui.selectable_label(false, name).clicked() {
                actions.push(Action::Map(map.clone()));
            }
        }
    });
}
/// The main menu's Game tab, in a game: resume or leave, the server's
/// own items (`game_menu_read`: the radio, an ability class, a nadget,
/// the walkie-talkie...), the demo controls, the saved games of a hosted
/// game (`save_data`) and the GPU report.
#[allow(clippy::too_many_arguments)]
fn game_panel(
    ui: &mut egui::Ui,
    menus: &mut Menus,
    texture_report: Option<&str>,
    server_menu: &[(String, String)],
    demo: Option<&(String, f64, bool, f32)>,
    save_data: Option<&std::path::Path>,
    height: f32,
    actions: &mut Vec<Action>,
) {
    egui::ScrollArea::vertical().id_salt("game tab").max_height(height).auto_shrink([false, true]).show(ui, |ui| {
        ui.horizontal(|ui| {
            let size = [200.0, 34.0];
            if ui.add_sized(size, egui::Button::new(egui::RichText::new(crate::i18n::tr("Resume")).size(16.0))).clicked() {
                actions.push(Action::Resume);
            }
            if ui.add_sized(size, egui::Button::new(egui::RichText::new(crate::i18n::tr("Leave the game")).size(16.0))).clicked() {
                actions.push(Action::Leave);
            }
        });
        if !server_menu.is_empty() {
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                for (title, command) in server_menu {
                    if ui.button(strip_colours(title)).on_hover_text(command).clicked() {
                        actions.push(Action::Console(command.clone()));
                        if !command.contains("showradio") {
                            actions.push(Action::Resume);
                        }
                    }
                }
            });
        }
        if let Some(demo) = demo {
            ui.add_space(8.0);
            demo_controls(ui, demo, actions);
        }
        if let Some(data) = save_data {
            ui.add_space(8.0);
            egui::CollapsingHeader::new(crate::i18n::tr("Save or load game")).default_open(true).show(ui, |ui| saved_games(ui, &mut menus.saves, &mut menus.save_slot, data, true, actions));
        }
        if let Some(report) = texture_report {
            ui.add_space(8.0);
            ui.label(egui::RichText::new(report).small().color(egui::Color32::from_rgb(255, 160, 120)));
        }
    });
}


/// The Options tab: every settings section, scrolling in `height` points.
/// `actions`, in a game: graphics get Apply now.
fn settings_panel(ui: &mut egui::Ui, menus: &mut Menus, options: &mut crate::Options, window: Option<&Window>, height: f32, actions: Option<&mut Vec<Action>>) {
    egui::ScrollArea::vertical().id_salt("settings").max_height(height).auto_shrink([false, true]).show(ui, |ui| {
        if let Some(window) = window {
            egui::CollapsingHeader::new(crate::i18n::tr("Display")).default_open(true).show(ui, |ui| display_settings(ui, window, &mut menus.display));
        }
        egui::CollapsingHeader::new(crate::i18n::tr("Graphics")).show(ui, |ui| graphics_settings(ui, options, actions));
        egui::CollapsingHeader::new(crate::i18n::tr("Player")).show(ui, |ui| {
            player_settings(ui, &mut options.config);
            player_model_settings(ui, &mut options.config, &options.dirs, &mut menus.player_models);
        });
        egui::CollapsingHeader::new(crate::i18n::tr("Audio")).show(ui, |ui| audio_settings(ui, &mut options.config));
        egui::CollapsingHeader::new(crate::i18n::tr("Interface")).show(ui, |ui| interface_settings(ui, &mut options.config));
        egui::CollapsingHeader::new(crate::i18n::tr("Network")).show(ui, |ui| network_settings(ui, &mut options.config));
        egui::CollapsingHeader::new(crate::i18n::tr("Game")).show(ui, |ui| game_settings(ui, &mut options.config, &options.dirs, &mut menus.crosshairs));
        egui::CollapsingHeader::new(crate::i18n::tr("Weapons")).show(ui, |ui| weapon_settings(ui, &mut options.config));
        egui::CollapsingHeader::new(crate::i18n::tr("Controls")).show(ui, |ui| controls_settings(ui, &mut options.config, &mut menus.binding, &menus.labels));
        egui::CollapsingHeader::new(crate::i18n::tr("Advanced")).show(ui, |ui| advanced_settings(ui, &mut options.config, &mut menus.cvars));
    });
}

/// The servers that answered, one row each: a click joins. The columns
/// are the menu's: name, map, game type, players (humans + bots / slots),
/// ping.
/// `servers` in the order of `column` (as [`Menus::sort`] numbers them),
/// reversed with `descending`. Names and maps compare without colour
/// codes or case; players by humans, then bots; an unknown ping last.
fn sort_servers(servers: &mut [serverlist::Entry], column: usize, descending: bool) {
    let key = |e: &serverlist::Entry| -> (String, i64, i64) {
        let i = &e.info;
        match column {
            0 => (strip_colours(&i.name).to_lowercase(), 0, 0),
            1 => (i.map.to_lowercase(), 0, 0),
            2 => (i.game_type().to_lowercase(), 0, 0),
            3 => (String::new(), i64::from(i.humans()), i64::from(i.bots)),
            _ => (String::new(), e.ping.map_or(i64::MAX, i64::from), 0),
        }
    };
    // Equal rows (as many players) keep the closest server first.
    let ping = |e: &serverlist::Entry| e.ping.map_or(u32::MAX, |p| p);
    servers.sort_by(|a, b| {
        let order = key(a).cmp(&key(b));
        let order = if descending { order.reverse() } else { order };
        order.then_with(|| ping(a).cmp(&ping(b)))
    });
}

fn server_table(ui: &mut egui::Ui, servers: &[serverlist::Entry], max_height: f32, sort: &mut (usize, bool), actions: &mut Vec<Action>) {
    if servers.is_empty() {
        return;
    }
    // Fixed columns that fit the width given: name and map share what the
    // game type, players and ping leave; long texts are cut short.
    // A server listed twice (it answered over IPv4 and IPv6) is tagged
    // with the family of each address.
    let mut seen: std::collections::HashMap<(String, u16), (bool, bool)> = std::collections::HashMap::new();
    for e in servers {
        let families = seen.entry((e.info.name.clone(), e.address.port())).or_default();
        if e.address.is_ipv6() { families.1 = true } else { families.0 = true }
    }
    let width = ui.available_width();
    let fixed = [48.0, 72.0, 44.0];
    let rest = (width - fixed.iter().sum::<f32>()).max(120.0);
    let widths = [rest * 0.62, rest * 0.38, fixed[0], fixed[1], fixed[2]];
    let row = 22.0;
    let cells = |ui: &mut egui::Ui, rect: egui::Rect, texts: [String; 5], strong: bool| {
        let mut x = rect.left();
        for (text, w) in texts.into_iter().zip(widths) {
            let cell = egui::Rect::from_min_size(egui::pos2(x + 4.0, rect.top()), egui::vec2((w - 8.0).max(8.0), rect.height()));
            let text = if strong { egui::RichText::new(text).strong() } else { egui::RichText::new(text) };
            ui.scope_builder(egui::UiBuilder::new().max_rect(cell).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
                ui.add(egui::Label::new(text).truncate().selectable(false));
            });
            x += w;
        }
    };
    // The titles: a click sorts by the column, a second click reverses.
    let (header, _) = ui.allocate_exact_size(egui::vec2(width, row), egui::Sense::hover());
    let mut x = header.left();
    for (n, (title, w)) in ["Server", "Map", "Game", "Players", "Ping"].map(crate::i18n::tr).into_iter().zip(widths).enumerate() {
        let cell = egui::Rect::from_min_size(egui::pos2(x, header.top()), egui::vec2(w, header.height()));
        // ▲ and ▼ come from Hack, the proportional font's last fallback
        // ([`fonts`]).
        let arrow = if sort.0 == n { if sort.1 { " ▼" } else { " ▲" } } else { "" };
        let response = ui.interact(cell, egui::Id::unique(("server column", n)), egui::Sense::click());
        if response.hovered() {
            ui.painter().rect_filled(cell, 2.0, ui.visuals().widgets.hovered.weak_bg_fill);
        }
        if response.on_hover_text(crate::i18n::tr("Sort by this column")).clicked() {
            *sort = if sort.0 == n { (n, !sort.1) } else { (n, false) };
        }
        let inner = egui::Rect::from_min_size(egui::pos2(x + 4.0, header.top()), egui::vec2((w - 8.0).max(8.0), header.height()));
        ui.scope_builder(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
            ui.add(egui::Label::new(egui::RichText::new(format!("{title}{arrow}")).strong()).truncate().selectable(false));
        });
        x += w;
    }
    egui::ScrollArea::vertical().id_salt("servers").max_height(max_height).auto_shrink([false, true]).show(ui, |ui| {
        for (n, e) in servers.iter().enumerate() {
            let i = &e.info;
            let mut name = if i.name.is_empty() { e.address.to_string() } else { strip_colours(&i.name) };
            if seen.get(&(i.name.clone(), e.address.port())) == Some(&(true, true)) {
                name = format!("{} {name}", if e.address.is_ipv6() { "IPv6" } else { "IPv4" });
            }
            let (rect, response) = ui.allocate_exact_size(egui::vec2(width, row), egui::Sense::click());
            let visuals = ui.visuals();
            let fill = if response.hovered() { Some(visuals.widgets.hovered.weak_bg_fill) } else { (n % 2 == 1).then_some(visuals.faint_bg_color) };
            if let Some(fill) = fill {
                ui.painter().rect_filled(rect, 2.0, fill);
            }
            let bots = if i.bots > 0 { format!("+{}", i.bots) } else { String::new() };
            let players = format!("{}{bots}/{}", i.humans(), i.max_players);
            let ping = e.ping.map_or("?".into(), |p| p.to_string());
            cells(ui, rect, [name.clone(), i.map.clone(), i.game_type().to_string(), players, ping], false);
            if response.on_hover_text(format!("{name}\n{}", e.address)).clicked() {
                actions.push(Action::Join(e.address));
            }
        }
    });
}

/// A name without its colour codes (`^0`..`^9` and `^xRGB`; `^^` is
/// `^`), its font symbols as look-alikes ([`crate::chat::shown`]).
pub(crate) fn strip_colours(text: &str) -> String {
    crate::chat::shown(&String::from_utf8_lossy(&rexuiz_assets::text::decolorize(text.as_bytes(), false)))
}

/// A centred panel for a menu.
fn card(ctx: &egui::Context, id: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Area::new(egui::Id::unique(id)).anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO).show(ctx, |ui| {
        egui::Frame::window(ui.style()).inner_margin(20.0).show(ui, |ui| {
            ui.set_min_width(320.0);
            add(ui);
        });
    });
}

/// A button as wide as the menu.
fn wide_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add_sized([ui.available_width(), 32.0], egui::Button::new(crate::i18n::tr_owned(text)))
}

impl Shell {
    /// The screen's mode follows the focus: a video mode chosen for
    /// fullscreen (exclusive) is left for borderless fullscreen at the
    /// desktop's resolution when the window loses the focus (switching
    /// to another window, Alt+Tab), and taken again when it comes back.
    /// On X11 the screen keeps a mode set by a program (XRandR) until
    /// someone sets another; winit puts the desktop's back only when the
    /// window itself leaves exclusive fullscreen.
    fn screen_mode_on_focus(&mut self, focused: bool) {
        let Some(window) = &self.window else { return };
        match (focused, window.fullscreen()) {
            (false, Some(Fullscreen::Exclusive(_))) => {
                window.set_fullscreen(Some(Fullscreen::Borderless(None)));
                self.mode_left = true;
            }
            (true, Some(Fullscreen::Borderless(_))) if self.mode_left => {
                window.set_fullscreen(Some(fullscreen(window, &self.menus.display)));
                self.mode_left = false;
            }
            // Out of fullscreen meanwhile: nothing to take back.
            (true, _) => self.mode_left = false,
            _ => {}
        }
    }

    /// Give the screen the desktop's mode back before the window goes
    /// (Quit, closing the window, an error): leaving exclusive
    /// fullscreen is what restores it ([`Shell::screen_mode_on_focus`]).
    fn restore_screen_mode(&self) {
        if let Some(window) = &self.window
            && matches!(window.fullscreen(), Some(Fullscreen::Exclusive(_)))
        {
            window.set_fullscreen(None);
        }
    }
}

impl ApplicationHandler for Shell {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        // Back from the background (Android): the same window, with a
        // new native surface to draw on.
        if let Some(window) = &self.window {
            let result = match (&mut self.gpu, &mut self.game) {
                (Some(gpu), _) => gpu.recreate_surface(),
                (None, Some(game)) => game.recreate_surface(),
                (None, None) => Ok(()),
            };
            if let Err(e) = result {
                eprintln!("cannot draw again: {e:#}");
                event_loop.exit();
            }
            window.request_redraw();
            return;
        }
        let icon = logo().and_then(|l| Icon::from_rgba(std::sync::Arc::unwrap_or_clone(l.rgba), l.width, l.height).ok());
        let attributes = Window::default_attributes()
            .with_title("Rexuiz viewer")
            .with_window_icon(icon)
            .with_fullscreen(self.options.fullscreen.then_some(Fullscreen::Borderless(None)));
        // The window's class (X11 WM_CLASS, Wayland app_id) is always
        // `rexuiz-viewer`, the .desktop file's name, whatever the binary
        // is called (rexuiz-viewer-linux-x86_64, an AppImage...): the
        // desktop shows its menu entry's icon and groups its windows.
        #[cfg(target_os = "linux")]
        let attributes = {
            use winit::platform::wayland::WindowAttributesExtWayland;
            use winit::platform::x11::WindowAttributesExtX11;
            let a = WindowAttributesExtX11::with_name(attributes, "rexuiz-viewer", "rexuiz-viewer");
            WindowAttributesExtWayland::with_name(a, "rexuiz-viewer", "rexuiz-viewer")
        };
        // The screen the window opens on: the primary one, else the
        // first (Wayland names no primary screen).
        let screen = event_loop.primary_monitor().or_else(|| event_loop.available_monitors().next()).map(|m| (m.size().width, m.size().height));
        let attributes = match self.options.config.window_size {
            Some(saved) => {
                let ((w, h), maximise) = fit_window(saved, screen);
                if maximise {
                    eprintln!("the saved window size {} × {} is larger than the screen: {w} × {h}, maximised", saved.0, saved.1);
                    self.options.config.window_size = Some((w, h));
                }
                attributes.with_inner_size(winit::dpi::PhysicalSize::new(w, h)).with_maximized(maximise)
            }
            None => attributes,
        };
        // (A video mode needs the window's screen: `--fullscreen` starts
        // borderless; the menus choose a mode.)
        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(e) => {
                eprintln!("cannot create a window: {e}");
                event_loop.exit();
                return;
            }
        };
        // Opened on another screen than the one measured, and larger than
        // it: maximised there.
        if window.fullscreen().is_none()
            && let Some(m) = window.current_monitor()
            && fit_window((window.outer_size().width, window.outer_size().height), Some((m.size().width, m.size().height))).1
        {
            window.set_maximized(true);
        }
        let api = crate::render::GraphicsApi::from_cvar(&self.options.config.game_cvar("viewer_graphics_api").unwrap_or_default());
        let gpu = match Gpu::new(window.clone(), self.options.vsync, api) {
            Ok(gpu) => gpu,
            Err(e) => {
                eprintln!("cannot open the GPU: {e:#}");
                event_loop.exit();
                return;
            }
        };
        println!("GPU: {}", gpu.adapter_name);
        self.options.multisample = gpu.multisample.clone();
        self.options.adapter = gpu.adapter_name.clone();
        let ctx = egui::Context::default();
        ctx.set_visuals(egui::Visuals::dark());
        // The menus' language: prvm_language, else the system's.
        crate::i18n::set(crate::i18n::choose(self.options.config.game_cvar("prvm_language").as_deref()));
        ctx.set_fonts(fonts());
        let max_texture = gpu.device.limits().max_texture_dimension_2d as usize;
        let state = egui_winit::State::new(ctx.clone(), egui::ViewportId::ROOT, &window, Some(window.scale_factor() as f32), None, Some(max_texture));
        let painter = egui_wgpu::Renderer::new(&gpu.device, gpu.config.format, egui_wgpu::RendererOptions::default());
        self.ui = Some(Ui { ctx, state, painter, pending: egui::TexturesDelta::default() });
        // The saved fullscreen mode, now that the window has a screen.
        if self.options.fullscreen && self.menus.display.mode.is_some() {
            window.set_fullscreen(Some(fullscreen(&window, &self.menus.display)));
        }
        self.gpu = Some(gpu);
        self.window = Some(window);
        match self.start.take() {
            Some(Start::Map(map)) => self.act(Action::Map(map), event_loop),
            Some(Start::Join(server)) => self.act(Action::Join(server), event_loop),
            Some(Start::Host(map)) => self.act(Action::Host(map), event_loop),
            Some(Start::DemoFile(path, timedemo)) => {
                let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
                self.act(Action::PlayDemo(path, name, timedemo), event_loop);
            }
            Some(Start::Menu) | Some(Start::Demo(_)) | None => {}
        }
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        self.restore_screen_mode();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        // A phone's Back button (no physical code) does what Esc does: the
        // game menu, the chat line, the console, a bind waiting.
        let mut event = event;
        if let WindowEvent::KeyboardInput { event: key, .. } = &mut event
            && key.logical_key == winit::keyboard::Key::Named(winit::keyboard::NamedKey::BrowserBack)
        {
            key.physical_key = PhysicalKey::Code(KeyCode::Escape);
        }
        // What each key shows on this keyboard, for the Controls section.
        if let WindowEvent::KeyboardInput { event: key, .. } = &event
            && let (PhysicalKey::Code(code), Some(text)) = (key.physical_key, key.text.as_ref())
            && let Some(name) = crate::config::key_name(code)
            && text.chars().all(|c| !c.is_control())
            && !text.is_empty()
        {
            self.menus.labels.insert(name, text.to_uppercase());
        }
        // A key or button for the command waiting in Controls; Esc
        // cancels.
        if let Some(command) = self.menus.binding.clone() {
            let name = match &event {
                WindowEvent::KeyboardInput { event: key, .. } if key.state == ElementState::Pressed && !key.repeat => match key.physical_key {
                    PhysicalKey::Code(KeyCode::Escape) => {
                        self.menus.binding = None;
                        return;
                    }
                    PhysicalKey::Code(code) => crate::config::key_name(code),
                    _ => None,
                },
                WindowEvent::MouseInput { state: ElementState::Pressed, button, .. } => crate::config::mouse_name(*button),
                WindowEvent::MouseWheel { delta, .. } => crate::config::wheel_name(match delta {
                    winit::event::MouseScrollDelta::LineDelta(_, y) => *y,
                    winit::event::MouseScrollDelta::PixelDelta(p) => p.y as f32,
                })
                .map(String::from),
                _ => None,
            };
            if let Some(name) = name {
                self.options.config.binds.insert(name, command);
                self.menus.binding = None;
                return;
            }
        }
        if let WindowEvent::Focused(focused) = event {
            self.screen_mode_on_focus(focused);
        }
        match &event {
            WindowEvent::CloseRequested => {
                self.act(Action::Quit, event_loop);
                return;
            }
            WindowEvent::Resized(size) => {
                if let Some(gpu) = &mut self.gpu {
                    gpu.resize(size.width, size.height);
                }
            }
            WindowEvent::RedrawRequested => {
                self.redraw(event_loop);
                return;
            }
            // The key left of 1 (`toggleconsole`; ² on AZERTY) opens and
            // closes the console; Esc closes it.
            WindowEvent::KeyboardInput { event: key, .. }
                if key.state == ElementState::Pressed
                    && !key.repeat
                    && (key.physical_key == PhysicalKey::Code(KeyCode::Backquote)
                        || (self.console.open && key.physical_key == PhysicalKey::Code(KeyCode::Escape))) =>
            {
                self.console.open = !self.console.open && key.physical_key == PhysicalKey::Code(KeyCode::Backquote);
                if let Some(game) = &mut self.game {
                    if self.console.open {
                        game.release_input();
                    } else if !self.menu_open && self.typing.is_none() {
                        game.set_capture(true);
                    }
                }
                return;
            }
            // Alt+Enter: fullscreen and back, in menus and games (F11 is
            // the game's `disconnect`).
            WindowEvent::KeyboardInput { event: key, .. }
                if key.state == ElementState::Pressed && !key.repeat && key.physical_key == PhysicalKey::Code(KeyCode::Enter) && self.alt =>
            {
                if let Some(window) = &self.window {
                    toggle_fullscreen(window, &self.menus.display);
                }
                return;
            }
            WindowEvent::ModifiersChanged(m) => {
                self.alt = m.state().alt_key();
                self.ctrl = m.state().control_key();
            }
            // Ctrl+S: the map editor's Save, not a step back.
            WindowEvent::KeyboardInput { event: key, .. }
                if key.state == ElementState::Pressed && self.ctrl && key.physical_key == PhysicalKey::Code(KeyCode::KeyS) && self.game.as_ref().is_some_and(|g| g.editor_keys().is_some()) =>
            {
                if !key.repeat {
                    self.act(Action::EditorSave, event_loop);
                }
                return;
            }
            // Esc closes the chat line, else opens and closes the game menu.
            WindowEvent::KeyboardInput { event: key, .. }
                if key.physical_key == PhysicalKey::Code(KeyCode::Escape) && key.state == ElementState::Pressed && !key.repeat && self.game.is_some() =>
            {
                if self.typing.is_some() {
                    self.act(Action::CloseChat, event_loop);
                    return;
                }
                if self.editor_panel.take().is_some() {
                    self.take_mouse();
                    return;
                }
                if self.demo_hud() && !self.menu_open {
                    self.act(Action::Leave, event_loop);
                    return;
                }
                self.menu_open = !self.menu_open;
                // Opened on its Game tab: Resume first.
                if self.menu_open {
                    self.menus.tab = MenuTab::Game;
                }
                if self.menu_open {
                    if let Some(game) = &mut self.game {
                        game.release_input();
                    }
                } else {
                    self.take_mouse();
                }
                return;
            }
            _ => {}
        }
        // The menus take the input while they show; the game the rest.
        let hud = self.demo_hud();
        let voting = self.voting() && self.typing.is_none() && !self.console.open;
        let menus_shown = self.game.is_none() || self.menu_open || self.typing.is_some() || self.console.open || hud || voting || self.editor_panel.is_some();
        // `map_vote_input_event`: 1 to 9 and 0 (the tenth) vote.
        if voting
            && let WindowEvent::KeyboardInput { event: key, .. } = &event
            && key.state == ElementState::Pressed
            && !key.repeat
            && let PhysicalKey::Code(code) = key.physical_key
            && let Some(slot) = vote_key(code)
        {
            self.act(Action::VoteMap(slot), event_loop);
            return;
        }
        // `Key_Event`: F1 to F12 run their binds whatever shows (menus,
        // console, chat line), as in the game; only Controls waiting for
        // a key (handled above) takes them.
        if menus_shown
            && let WindowEvent::KeyboardInput { event: key, .. } = &event
            && let PhysicalKey::Code(code) = key.physical_key
            && FUNCTION_KEYS.contains(&code)
            && let Some(name) = crate::config::key_name(code)
        {
            let pressed = key.state == ElementState::Pressed;
            match &mut self.game {
                // Its commands it does not run go to the console.
                Some(game) => game.bound(&name, pressed, key.repeat),
                None if pressed && !key.repeat => {
                    let bind = self.options.config.binds.get(&name).cloned().unwrap_or_default();
                    if !bind.starts_with('+') {
                        for words in crate::client::commands(&bind) {
                            self.run_console(&words, event_loop);
                        }
                    }
                }
                None => {}
            }
            return;
        }
        if let (Some(window), Some(ui)) = (&self.window, &mut self.ui)
            && menus_shown
        {
            let _ = ui.state.on_window_event(window, &event);
        }
        // The vote's clicks are its own: the game would take the mouse.
        let vote_click = voting && matches!(event, WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. });
        if let Some(game) = &mut self.game
            && ((!self.menu_open && self.typing.is_none() && !self.console.open && !hud && !vote_click) || matches!(event, WindowEvent::Resized(_)))
        {
            game.window_event(event_loop, event, &mut |_, _, _| {});
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: winit::event::DeviceId, event: DeviceEvent) {
        if let Some(game) = &mut self.game
            && !self.menu_open
        {
            game.device_event(event);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.poll_join();
        self.poll_build();
        self.watch_live();
        self.apply_editor_change();
        self.joycon_keys();
        // `--screenshots`, on the game's clock.
        if let Some(game) = &mut self.game
            && self.options.screenshots.last().is_some_and(|&at| game.seconds_played() >= at)
        {
            self.options.screenshots.pop();
            game.request("screenshot");
        }
        // The bound commands the game left to the console (F1 to F12...).
        for line in self.game.as_mut().map(App::take_console_requests).unwrap_or_default() {
            for words in crate::client::commands(&line) {
                self.run_console(&words, event_loop);
            }
        }
        // The panel goes with the editor (walking, another map).
        if self.editor_panel.is_some() && self.game.as_ref().is_some_and(|g| g.editor_keys().is_none()) {
            self.editor_panel = None;
            self.take_mouse();
        }
        // N in the map editor: its panel, the mouse free to click in it.
        if self.game.as_mut().is_some_and(App::take_editor_panel_request) {
            if self.editor_panel.take().is_some() {
                self.take_mouse();
            } else {
                self.editor_panel = Some(EditorPanel::default());
                if let Some(game) = &mut self.game {
                    game.release_input();
                }
            }
        }
        // `messagemode`: open the chat line.
        if let Some(team) = self.game.as_mut().and_then(App::take_chat_request)
            && !self.menu_open
        {
            self.typing = Some((team, String::new()));
        }
        if self.load.is_some() && self.load_shown {
            self.build();
        }
        // The demo player has the mouse: the game lets it go.
        if self.demo_hud()
            && let Some(game) = self.game.as_mut().filter(|g| g.captured())
        {
            game.release_input();
        }
        if self.demo_hud() && self.game.as_ref().is_some_and(App::disconnected) {
            // The demo player goes on with the next demo.
            let name = self.game.as_ref().and_then(App::demo_name).unwrap_or_default().to_string();
            self.demo_track(&name, true);
        } else if self.game.as_ref().is_some_and(App::disconnected) {
            let note = self.game.as_ref().and_then(App::end_note);
            if let Some(note) = &note {
                // On the standard output too, for scripts (a timedemo's
                // frame rate).
                println!("{note}");
                self.console.print(note.clone());
            }
            self.end_game(Some(note.unwrap_or_else(|| "the server closed the connection".into())));
        } else if self.game.as_ref().is_some_and(App::level_changed) {
            self.change_level();
        }
        // `cl_maxfps` (the game's 125, 0 for no limit) while playing:
        // wait for the next frame's time.
        // A timedemo draws as fast as it can.
        let fps = if self.game.as_ref().is_some_and(App::timedemo) { 0.0 } else { self.options.config.game_number("cl_maxfps", 0.0) };
        let now = std::time::Instant::now();
        if let Some(wait) = frame_wait(fps, self.game.is_some(), now, &mut self.next_frame) {
            event_loop.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(wait));
            return;
        }
        event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);
        // The mouse's moves during this wait are read before the redraw.
        if let Some(game) = &mut self.game {
            game.prepare_frame();
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }
}
/// The vote slot of a number key (`map_vote_input_event`): 1 to 9 the
/// first nine, 0 the tenth.
fn vote_key(code: KeyCode) -> Option<usize> {
    let digit = match code {
        KeyCode::Digit1 | KeyCode::Numpad1 => 1,
        KeyCode::Digit2 | KeyCode::Numpad2 => 2,
        KeyCode::Digit3 | KeyCode::Numpad3 => 3,
        KeyCode::Digit4 | KeyCode::Numpad4 => 4,
        KeyCode::Digit5 | KeyCode::Numpad5 => 5,
        KeyCode::Digit6 | KeyCode::Numpad6 => 6,
        KeyCode::Digit7 | KeyCode::Numpad7 => 7,
        KeyCode::Digit8 | KeyCode::Numpad8 => 8,
        KeyCode::Digit9 | KeyCode::Numpad9 => 9,
        KeyCode::Digit0 | KeyCode::Numpad0 => 10,
        _ => return None,
    };
    Some(digit - 1)
}

/// The map vote (`map_vote_draw`): the title and the seconds left, then
/// the maps in up to 3 columns, each its picture and "N. name (votes)",
/// your vote framed in yellow, and "Don't care" below. `picture` gives
/// a texture for a choice (loading it the first time). Returns the
/// clicked slot.
fn map_vote_window(ctx: &egui::Context, vote: &crate::mapvote::MapVote, now: f64, picture: &mut dyn FnMut(&crate::mapvote::Choice) -> Option<egui::TextureHandle>) -> Option<usize> {
    let choices = vote.choices();
    let (dont_care, maps): (Vec<_>, Vec<_>) = choices.into_iter().partition(|c| c.picture.is_empty() && vote.abstain && c.slot + 1 == vote.maps.len());
    let mut clicked = None;
    let screen = ctx.content_rect().size();
    let width = (screen.x * 0.9).min(1100.0);
    let columns = maps.len().clamp(1, 3);
    let rows = maps.len().div_ceil(columns).max(1);
    // Pictures 4:3, as tall as the rows leave room for.
    let cell = width / columns as f32 - 16.0;
    let picture_height = ((screen.y - 220.0) / rows as f32 - 40.0).min(cell * 0.75).max(40.0);
    let picture_size = egui::vec2(picture_height / 0.75, picture_height);
    let label = |c: &crate::mapvote::Choice, name: &str| {
        let votes = c.votes.map_or(String::new(), |n| format!(" ({n})"));
        let text = egui::RichText::new(format!("{}. {}{votes}", c.slot + 1, name)).size(16.0);
        if c.own { text.color(egui::Color32::YELLOW).strong() } else { text }
    };
    egui::Area::new(egui::Id::unique("map vote")).anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO).show(ctx, |ui| {
        egui::Frame::window(ui.style()).inner_margin(16.0).show(ui, |ui| {
            ui.set_width(width);
            ui.vertical_centered(|ui| {
                ui.heading(egui::RichText::new(crate::i18n::trf("Vote for a map ({})", &[&vote.game_type])).size(24.0));
                ui.label(egui::RichText::new(crate::i18n::trf("{} seconds left", &[&vote.seconds_left(now)])).color(egui::Color32::GREEN));
                ui.small(crate::i18n::tr("Click a map or press its number"));
            });
            ui.add_space(8.0);
            egui::Grid::new("map vote grid").num_columns(columns).spacing([16.0, 12.0]).show(ui, |ui| {
                for (n, c) in maps.iter().enumerate() {
                    ui.vertical_centered(|ui| {
                        ui.set_width(cell);
                        let stroke = if c.own { egui::Stroke::new(3.0, egui::Color32::YELLOW) } else { egui::Stroke::new(1.0, egui::Color32::BLACK) };
                        let button = match picture(c) {
                            Some(texture) => egui::Button::image(egui::Image::new((texture.id(), picture_size))).stroke(stroke),
                            None => egui::Button::new(strip_colours(&c.name)).min_size(picture_size).stroke(stroke),
                        };
                        if ui.add(button).clicked() {
                            clicked = Some(c.slot);
                        }
                        if ui.add(egui::Label::new(label(c, &strip_colours(&c.name))).sense(egui::Sense::click())).clicked() {
                            clicked = Some(c.slot);
                        }
                    });
                    if (n + 1) % columns == 0 {
                        ui.end_row();
                    }
                }
            });
            for c in &dont_care {
                ui.add_space(8.0);
                ui.vertical_centered(|ui| {
                    if ui.add(egui::Button::new(label(c, crate::i18n::tr("Don't care"))).min_size(egui::vec2(220.0, 30.0))).clicked() {
                        clicked = Some(c.slot);
                    }
                });
            }
        });
    });
    clicked
}

/// A map vote's picture as an egui texture.
fn vote_texture(ctx: &egui::Context, name: &str, image: &rexuiz_assets::image::Image) -> egui::TextureHandle {
    let pixels = egui::ColorImage::from_rgba_unmultiplied([image.width as usize, image.height as usize], &image.rgba);
    ctx.load_texture(format!("map vote {name}"), pixels, egui::TextureOptions::LINEAR)
}

/// The function keys, whose binds run in menus too.
const FUNCTION_KEYS: [KeyCode; 12] = [
    KeyCode::F1,
    KeyCode::F2,
    KeyCode::F3,
    KeyCode::F4,
    KeyCode::F5,
    KeyCode::F6,
    KeyCode::F7,
    KeyCode::F8,
    KeyCode::F9,
    KeyCode::F10,
    KeyCode::F11,
    KeyCode::F12,
];


/// `cl_maxfps`: when a game draws at most `fps` frames a second (none
/// when `fps` is 0 or less, or out of a game), `Some` time to wait for
/// before the next at `now`; `None` to draw it now, moving `next` a frame
/// on (from `now` when it is late by a frame or more, so a stall is not
/// caught up).
fn frame_wait(fps: f32, playing: bool, now: std::time::Instant, next: &mut std::time::Instant) -> Option<std::time::Instant> {
    if fps <= 0.0 || !playing {
        *next = now;
        return None;
    }
    if now < *next {
        return Some(*next);
    }
    let frame = std::time::Duration::from_secs_f32(1.0 / fps.max(1.0));
    *next = if now - *next >= frame { now + frame } else { *next + frame };
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window saved larger than the screen (a 1366 × 768 laptop) opens
    /// within it, maximised; one that fits keeps its size.
    #[test]
    fn a_window_larger_than_the_screen_is_fitted_to_it() {
        assert_eq!(fit_window((1920, 1080), Some((1366, 768))), ((1366, 768), true));
        assert_eq!(fit_window((1280, 900), Some((1366, 768))), ((1280, 768), true));
        assert_eq!(fit_window((1280, 720), Some((1366, 768))), ((1280, 720), false));
        assert_eq!(fit_window((1920, 1080), None), ((1920, 1080), false));
    }

    /// The look-alikes of the font symbols are in the overlays' fonts:
    /// a missing one would be drawn as a box.
    #[test]
    fn font_symbol_look_alikes_have_glyphs() {
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts());
        ctx.run_ui(egui::RawInput::default(), |_| {}).textures_delta.clear();
        let font = egui::FontId::proportional(14.0);
        for s in crate::chat::SYMBOLS.iter().chain(&crate::chat::SYMBOLS_HIGH) {
            for c in s.chars() {
                assert!(ctx.fonts_mut(|f| f.has_glyph(&font, c)), "no glyph for {c:?}");
            }
        }
    }

    #[test]
    fn the_settings_filter_matches_every_word_in_names_or_descriptions() {
        let names = vec!["cl_showfps".to_string(), "fov".to_string(), "volume".to_string()];
        let describe = |n: &str| (n == "fov").then(|| "Field of View".to_string());
        let names_of = |f: &str| filter_cvars(&names, f, describe).into_iter().map(|(n, _)| n).collect::<Vec<_>>();
        assert_eq!(names_of(""), ["cl_showfps", "fov", "volume"]);
        assert_eq!(names_of("FIELD view"), ["fov"]);
        assert_eq!(names_of("o"), ["cl_showfps", "fov", "volume"]);
        assert_eq!(names_of("show fps"), ["cl_showfps"]);
        assert!(names_of("show volume").is_empty());
    }

    #[test]
    fn cl_maxfps_spaces_the_frames() {
        let start = std::time::Instant::now();
        let ms = |n: u64| start + std::time::Duration::from_millis(n);
        let mut next = start;
        // 100 a second: a frame now, then wait until 10 ms.
        assert_eq!(frame_wait(100.0, true, start, &mut next), None);
        assert_eq!(frame_wait(100.0, true, ms(4), &mut next), Some(ms(10)));
        assert_eq!(frame_wait(100.0, true, ms(11), &mut next), None);
        assert_eq!(next, ms(20));
        // Late by a frame or more: counted from now.
        assert_eq!(frame_wait(100.0, true, ms(45), &mut next), None);
        assert_eq!(next, ms(55));
        // No limit, or the menus.
        assert_eq!(frame_wait(0.0, true, ms(46), &mut next), None);
        assert_eq!(frame_wait(100.0, false, ms(46), &mut next), None);
    }

    #[test]
    fn the_joycon_pointer_is_finer_when_slow() {
        // Tremor: nothing. Left and up move left and up.
        assert_eq!(pointer_step(0.0002, 0.0, 0.016, 1200.0, 1.0), egui::Vec2::ZERO);
        let fast = pointer_step(0.05, 0.0, 0.016, 1200.0, 1.0);
        assert!(fast.x < 0.0 && fast.y == 0.0);
        assert!(pointer_step(0.0, 0.05, 0.016, 1200.0, 1.0).y < 0.0);
        // The same angle turned slowly goes a fifth as far.
        let slow = pointer_step(0.05, 0.0, 0.016 * 30.0, 1200.0, 1.0);
        assert!((slow.x / fast.x - 0.2).abs() < 1e-4, "{slow:?} {fast:?}");
        // A fast sweep of 1.2 rad crosses the screen.
        assert!((pointer_step(1.2, 0.0, 0.1, 1200.0, 1.0).x + 1200.0).abs() < 1e-3);
    }

    #[test]
    fn servers_sort_by_any_column_both_ways() {
        let entry = |name: &str, map: &str, humans: i32, ping: Option<u32>| {
            let mut list = serverlist::ServerList::new();
            list.add(format!("10.0.0.{}:26000", humans + 1).parse().unwrap());
            let mut e = list.entries.remove(0);
            e.info.name = name.into();
            e.info.map = map.into();
            e.info.players = humans;
            e.ping = ping;
            e
        };
        let mut servers = vec![entry("^1beta", "zz", 3, Some(80)), entry("Alpha", "aa", 0, None), entry("gamma", "mm", 7, Some(20))];
        let names = |s: &[serverlist::Entry]| s.iter().map(|e| strip_colours(&e.info.name)).collect::<Vec<_>>();
        sort_servers(&mut servers, 4, false);
        assert_eq!(names(&servers), ["gamma", "beta", "Alpha"]);
        sort_servers(&mut servers, 0, false);
        assert_eq!(names(&servers), ["Alpha", "beta", "gamma"]);
        sort_servers(&mut servers, 3, true);
        assert_eq!(names(&servers), ["gamma", "beta", "Alpha"]);
        // As many players: the closest first.
        let mut tied = vec![entry("far", "x", 2, Some(90)), entry("near", "x", 2, Some(30))];
        tied[1].address = "10.0.0.9:26000".parse().unwrap();
        sort_servers(&mut tied, 3, true);
        assert_eq!(names(&tied), ["near", "far"]);
        sort_servers(&mut servers, 1, true);
        assert_eq!(names(&servers), ["beta", "gamma", "Alpha"]);
    }

    #[test]
    fn console_words_are_quoted_back() {
        let words: Vec<String> = ["say", "hello world", "x;y", ""].iter().map(|w| w.to_string()).collect();
        assert_eq!(command_text(&words), "say \"hello world\" \"x;y\" \"\"");
        assert_eq!(crate::client::commands(&command_text(&words)), [words]);
    }

    #[test]
    fn the_mutator_sections_draw_and_read_the_defaults() {
        crate::cvars::set_defaults_for_tests(&[("minsta_profile", "Minsta+Hook"), ("g_gravity", "800"), ("g_start_weapon_laser", "1")]);
        let mut c = crate::config::Config::default();
        c.set_game("g_profile", "minsta".into());
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts());
        ctx.run_ui(Default::default(), |ui| {
            mutators_section(ui, &mut c);
            old_mutators_section(ui, &mut c);
        })
        .textures_delta
        .clear();
        assert_eq!(crate::server::profile_description(&c.game_cvar("g_profile").unwrap(), &|n| c.game_cvar(n)), "Minsta+Hook");
    }

    #[test]
    fn the_map_information_draws_and_plays() {
        let mut menus = Menus::default();
        let info = crate::server::MapInfo::parse("title Accident\nauthor Morphed\nhas weapons\ntype ctf 300 20 10\n", &|_| 0.0);
        menus.host_maps = Some(vec![("accident".into(), info)]);
        menus.host_info = Some("accident".into());
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts());
        let mut actions = Vec::new();
        ctx.run_ui(Default::default(), |ui| map_info_window(ui.ctx(), &mut menus, &[], &mut actions)).textures_delta.clear();
        // No game data: no picture, the dialog still opens.
        assert!(matches!(&menus.host_picture, Some((m, None)) if m == "accident"));
        assert_eq!(menus.host_info.as_deref(), Some("accident"));
        // A map no longer listed closes it.
        menus.host_maps = Some(Vec::new());
        ctx.run_ui(Default::default(), |ui| map_info_window(ui.ctx(), &mut menus, &[], &mut actions)).textures_delta.clear();
        assert!(menus.host_info.is_none() && actions.is_empty());
    }

    #[test]
    fn the_campaign_panel_lists_the_levels_reached() {
        let dir = std::env::temp_dir().join(format!("viewer-campaign-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("data")).unwrap();
        std::fs::write(dir.join("data").join(crate::campaign::PROGRESS_FILE), "set g_campaignrexuiz_index 2\n").unwrap();
        let mut menus = Menus::default();
        menus.host_folders = Some(Some(crate::server::Folders { program: Some(dir.join("server")), base: dir.clone(), user: None, game: None }));
        let mut c = crate::config::Config::default();
        c.set_game("g_campaign_name", "rexuiz".into());
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts());
        let mut actions = Vec::new();
        ctx.run_ui(Default::default(), |ui| campaign_panel(ui, &mut menus, &mut c, 400.0, &mut actions)).textures_delta.clear();
        assert_eq!(menus.campaign_progress.as_ref().and_then(|p| p.get("g_campaignrexuiz_index")).map(String::as_str), Some("2"));
        assert!(actions.is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_menus_draw_in_every_language() {
        for (code, _, _) in crate::i18n::LANGUAGES {
            crate::i18n::set(code);
            let ctx = egui::Context::default();
            let definitions = fonts();
            // A system CJK font where there is one (this machine's Noto).
            if crate::i18n::needs_cjk(code) && crate::i18n::cjk_font(code).is_some() {
                assert!(definitions.font_data.contains_key("cjk"), "{code}");
            }
            ctx.set_fonts(definitions);
            let mut c = crate::config::Config::default();
            let mut menus = Menus { winner: Some(Some(None)), ..Menus::default() };
            ctx.run_ui(Default::default(), |ui| {
                interface_settings(ui, &mut c);
                player_settings(ui, &mut c);
                winner_window(ui.ctx(), &mut menus, &[]);
            })
            .textures_delta
            .clear();
        }
        crate::i18n::set("fr");
        assert_eq!(crate::i18n::tr("Language"), "Langue");
        crate::i18n::set("en");
    }

    #[test]
    fn the_winner_leads_to_the_credits() {
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts());
        let mut menus = Menus { winner: Some(Some(None)), ..Menus::default() };
        ctx.run_ui(Default::default(), |_| winner_window(&ctx, &mut menus, &[])).textures_delta.clear();
        assert!(menus.winner.is_some());
        menus.credits = Some((vec!["**Team".into(), "Someone".into(), "*Programmer".into()], std::time::Instant::now(), true));
        ctx.run_ui(Default::default(), |_| credits_window(&ctx, &mut menus)).textures_delta.clear();
        assert!(menus.credits.is_some());
        let mut progress = std::collections::BTreeMap::new();
        let camp = crate::campaign::find("rexuiz");
        assert!(!crate::campaign::won(camp, &progress));
        progress.insert("g_campaignrexuiz_won".to_string(), "1".to_string());
        assert!(crate::campaign::won(camp, &progress));
    }

    #[test]
    #[ignore = "needs the Rexuiz game data"]
    fn the_credits_and_winner_picture_are_in_the_game() {
        let mut menus = Menus::default();
        open_credits(&mut menus, &rexuiz_assets::default_game_dirs());
        let lines = &menus.credits.as_ref().unwrap().0;
        assert!(lines.len() > 20 && lines.iter().any(|l| l.starts_with("**")), "{lines:?}");
        assert_eq!(lines[0], "**Rexuiz Rust client");
        let mut vfs = rexuiz_assets::Vfs::new();
        for dir in rexuiz_assets::default_game_dirs() {
            vfs.mount_game_dir(&dir).unwrap();
        }
        assert!(rexuiz_assets::image::load(&vfs, "gfx/winner").is_some());
    }

    #[test]
    fn the_saved_games_list_their_slots_and_load() {
        let dir = std::env::temp_dir().join(format!("viewer-saves-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut save = String::from("5\nx\n");
        for _ in 0..17 {
            save.push_str("0\n");
        }
        save.push_str("e1m1\n");
        std::fs::write(dir.join("slot12.sav"), &save).unwrap();
        std::fs::write(dir.join("config.cfg"), "seta _slot_description12 \"e1m1 - today\"\n").unwrap();
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts());
        let (mut saves, mut selected, mut actions) = (None, Some(12), Vec::new());
        ctx.run_ui(Default::default(), |ui| saved_games(ui, &mut saves, &mut selected, &dir, true, &mut actions)).textures_delta.clear();
        let list = saves.unwrap();
        assert_eq!((list.len(), list[0].number, list[0].description.as_str(), list[0].map.as_str()), (1, 12, "e1m1 - today", "e1m1"));
        assert!(actions.is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    #[ignore = "needs the Rexuiz game data"]
    fn the_demo_player_pictures_are_in_the_game() {
        let mut vfs = rexuiz_assets::Vfs::new();
        for dir in rexuiz_assets::default_game_dirs() {
            vfs.mount_game_dir(&dir).unwrap();
        }
        for name in DEMO_HUD_BUTTONS.iter().map(|b| b.0).chain(["gfx/demo_play"]) {
            assert!(rexuiz_assets::image::load(&vfs, name).is_some(), "{name}");
        }
    }

    #[test]
    fn the_demo_player_draws_and_acts() {
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts());
        let mut actions = Vec::new();
        let demo = ("demos/x.dem".to_string(), 75.0, true, 1.0);
        ctx.run_ui(Default::default(), |ui| {
            demo_player(ui.ctx(), &demo, &[], &mut actions);
            demo_controls(ui, &demo, &mut actions);
        })
        .textures_delta
        .clear();
        assert!(actions.is_empty());
        assert_eq!(DEMO_HUD_BUTTONS[2].1, Some(DemoControl::TogglePause));
    }

    #[test]
    fn labels_have_the_sort_arrows() {
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts());
        // The font atlas' upload is not wanted here: dropped as cleared
        // (epaint's debug builds panic on unapplied deltas).
        ctx.run_ui(Default::default(), |_| {}).textures_delta.clear();
        ctx.fonts_mut(|f| {
            let font = egui::FontId::proportional(14.0);
            for arrow in ['▲', '▼', '▶', '◀', '×'] {
                assert!(f.has_glyph(&font, arrow), "{arrow} has no glyph");
            }
            assert!(!f.has_glyph(&font, '✸'), "the check finds missing glyphs");
        });
    }

    #[test]
    fn the_logo_is_built_in() {
        let logo = logo().unwrap();
        assert_eq!((logo.width, logo.height, logo.rgba.len()), (128, 128, 128 * 128 * 4));
        assert!(Icon::from_rgba(logo.rgba.to_vec(), logo.width, logo.height).is_ok());
    }

    #[test]
    fn colour_codes_leave_the_names() {
        assert_eq!(strip_colours("^1Red^7 ^xF80Orange ^^caret ^xZZnot"), "Red Orange ^caret ^xZZnot");
        assert_eq!(strip_colours("end^"), "end^");
    }
}


