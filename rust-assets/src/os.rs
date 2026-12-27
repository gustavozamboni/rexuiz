//! The operating system a Rust viewer runs on, which it tells the server
//! in its `clientversion` (`rexuiz-rs-b885-linux`) and a Rust server
//! passes on to the Rust viewers for their scoreboard (`rs_os`).

/// The systems a viewer is built for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Os {
    Linux,
    Windows,
    Macos,
    Android,
}

impl Os {
    pub const ALL: [Os; 4] = [Os::Linux, Os::Windows, Os::Macos, Os::Android];

    /// The system this program was built for, `None` for another one.
    pub fn current() -> Option<Os> {
        Self::from_name(std::env::consts::OS)
    }

    /// The name sent: `linux`, `windows`, `macos` or `android`
    /// (`std::env::consts::OS`).
    pub fn name(self) -> &'static str {
        match self {
            Os::Linux => "linux",
            Os::Windows => "windows",
            Os::Macos => "macos",
            Os::Android => "android",
        }
    }

    /// The system named `name` ([`Os::name`]), `None` for another word.
    pub fn from_name(name: &str) -> Option<Os> {
        Self::ALL.into_iter().find(|o| o.name() == name)
    }

    /// The system at the end of a Rust viewer's `clientversion`
    /// (`rexuiz-rs`, then `-bBUILD` and `-SYSTEM`, each optional); `None`
    /// for another client, or a Rust viewer that does not tell it.
    pub fn from_client_version(version: &str) -> Option<Os> {
        let rest = version.strip_prefix("rexuiz-rs")?;
        Self::from_name(rest.rsplit('-').next()?)
    }
}

/// The build number in a Rust viewer's `clientversion`
/// (`rexuiz-rs-b885-linux`: 885), `None` for another client or a build
/// without one.
pub fn build_from_client_version(version: &str) -> Option<u32> {
    let rest = version.strip_prefix("rexuiz-rs-b")?;
    rest.split('-').next()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_is_read_from_the_end_of_a_rust_viewers_version() {
        assert_eq!(Os::from_client_version("rexuiz-rs-b885-linux"), Some(Os::Linux));
        assert_eq!(Os::from_client_version("rexuiz-rs-android"), Some(Os::Android));
        assert_eq!(Os::from_client_version("rexuiz-rs-b885"), None);
        assert_eq!(Os::from_client_version("rexuiz"), None);
        assert_eq!(Os::from_client_version("windows"), None);
        for os in Os::ALL {
            assert_eq!(Os::from_name(os.name()), Some(os));
        }
        assert!(Os::current().is_some());
    }

    #[test]
    fn the_build_is_read_from_a_rust_viewers_version() {
        assert_eq!(build_from_client_version("rexuiz-rs-b885-linux"), Some(885));
        assert_eq!(build_from_client_version("rexuiz-rs-b885"), Some(885));
        assert_eq!(build_from_client_version("rexuiz-rs-linux"), None);
        assert_eq!(build_from_client_version("rexuiz"), None);
    }
}
