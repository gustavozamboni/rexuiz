//! Asking an X11 desktop not to compose a full screen game, as SDL (so
//! the original Rexuiz) does: with `_NET_WM_BYPASS_COMPOSITOR` at 1 the
//! window's frames go straight to the screen. Otherwise a desktop such
//! as Cinnamon copies each of them and redraws the whole screen at every
//! refresh, which takes GPU time and makes a frame in five late.
//! Elsewhere (Wayland, Windows, macOS) the system sees to it.

/// Say whether `window`, now `fullscreen` or not, should go uncomposed.
/// A window on the desktop must not ask: KDE would stop composing
/// everything. Failures are silent: the game only runs slower.
#[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
pub fn bypass(window: &winit::window::Window, fullscreen: bool) {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let id = match window.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Xlib(h)) => h.window as u32,
        Ok(RawWindowHandle::Xcb(h)) => h.window.get(),
        _ => return,
    };
    let set = || -> Result<(), Box<dyn std::error::Error>> {
        use x11rb::connection::Connection;
        use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, PropMode};
        use x11rb::wrapper::ConnectionExt as _;
        let (connection, _) = x11rb::connect(None)?;
        let atom = connection.intern_atom(false, b"_NET_WM_BYPASS_COMPOSITOR")?.reply()?.atom;
        connection.change_property32(PropMode::REPLACE, id, atom, AtomEnum::CARDINAL, &[u32::from(fullscreen)])?;
        connection.flush()?;
        // The server has it before the connection closes.
        connection.sync()?;
        Ok(())
    };
    let _ = set();
}

#[cfg(not(all(unix, not(target_vendor = "apple"), not(target_os = "android"))))]
pub fn bypass(_: &winit::window::Window, _: bool) {}
