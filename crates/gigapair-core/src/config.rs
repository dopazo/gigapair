//! `config.toml`: user settings.
//!
//! The database is the source of truth for contacts. `[[contacts]]` entries
//! here are a convenience for servers set up by hand: the service imports
//! (or updates) them into the database at startup.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::lang::Language;

/// Where the node's private key is kept (RNF-05).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyStorage {
    /// Use an existing key file if there is one, otherwise the OS keyring,
    /// falling back to a `0600` file when no keyring is available
    /// (headless servers).
    #[default]
    Auto,
    Keyring,
    File,
}

/// Colour scheme of the desktop app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    /// Follow the operating system.
    #[default]
    System,
    Light,
    Dark,
}

/// How this device paces the data it sends (QUIC congestion control).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Congestion {
    /// Slows down on every lost packet. Best on clean, short links.
    Cubic,
    /// Paces by the measured bandwidth and round trip, so a lost packet
    /// doesn't cut the speed. Best on long or lossy links.
    Bbr,
}

impl Congestion {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cubic => "cubic",
            Self::Bbr => "bbr",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeedContact {
    pub name: String,
    pub node_id: String,
    #[serde(default)]
    pub auto_accept: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Which one-time changes the file already went through (see `migrate`).
    /// Files from before this field count as 0.
    #[serde(default)]
    pub settings_version: u32,
    /// Name shown to contacts. Defaults to the host name.
    pub device_name: Option<String>,
    /// Where received files go. Defaults to `Downloads/Gigapair`.
    pub download_dir: Option<PathBuf>,
    /// Keep the computer awake while transfers are active (RF-07).
    pub keep_awake: bool,
    /// Desktop notifications for requests and finished transfers (RF-13).
    pub notifications: bool,
    /// Sounds for the same events. Only the desktop app plays them.
    pub sounds: bool,
    /// Ask GitHub once a day for a newer release. Off by default: without it
    /// Gigapair contacts GitHub only when the user asks.
    pub auto_check_updates: bool,
    /// Closing the app window keeps the app running in the system tray
    /// (RF-14). Only the desktop app reads it.
    pub close_to_tray: bool,
    /// Colour scheme of the desktop app. Only the desktop app reads it.
    pub theme: Theme,
    /// Language of the desktop app and the notifications. The CLI is always
    /// in English.
    pub language: Language,
    /// Refuse to move data through a relay (fail rather than relay).
    pub direct_only: bool,
    /// When no direct connection can be made, ask before sending through a
    /// relay instead of going ahead. Decided by the sending device.
    pub ask_before_relay: bool,
    /// Custom relay URL instead of the public n0 relays (RF-18).
    pub relay_url: Option<String>,
    /// Publish this device's relay URL (not its IP addresses) to n0's DNS
    /// so contacts can find it after a network change.
    pub discovery: bool,
    /// Upload limit in KiB/s; none means unlimited (RF-17).
    pub upload_limit_kib: Option<u64>,
    /// Congestion control for what this device sends over its local network.
    pub congestion_local: Congestion,
    /// The same over the internet or a relay. Cubic until noq fixes BBR, which
    /// can get stuck near zero after idle time (see docs/transfer-protocol.md).
    pub congestion_internet: Congestion,
    /// Read each received file back from disk before finishing it, on top of
    /// the checks made while it arrives.
    pub verify_on_disk: bool,
    /// How many incoming transfers download at the same time.
    pub max_parallel_downloads: u32,
    pub key_storage: KeyStorage,
    /// Set once the user has seen the explanation of what a relay can see.
    pub relay_notice_shown: bool,
    pub contacts: Vec<SeedContact>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            settings_version: SETTINGS_VERSION,
            device_name: None,
            download_dir: None,
            keep_awake: true,
            notifications: true,
            sounds: true,
            auto_check_updates: false,
            close_to_tray: true,
            theme: Theme::System,
            language: Language::System,
            direct_only: false,
            ask_before_relay: true,
            relay_url: None,
            discovery: true,
            upload_limit_kib: None,
            congestion_local: Congestion::Cubic,
            congestion_internet: Congestion::Cubic,
            verify_on_disk: false,
            max_parallel_downloads: 1,
            key_storage: KeyStorage::Auto,
            relay_notice_shown: false,
            contacts: Vec::new(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("could not read {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path} is not valid: {source}. Fix or delete the file and try again")]
    Parse {
        path: PathBuf,
        source: toml::de::Error,
    },
    #[error("could not write {path}: {source}")]
    Write {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("unknown setting {0:?}. Run `gigapair config get` to list the settings")]
    UnknownKey(String),
    #[error("invalid value {value:?} for {key}: {hint}")]
    InvalidValue {
        key: String,
        value: String,
        hint: &'static str,
    },
}

/// Current `Config::settings_version`.
const SETTINGS_VERSION: u32 = 1;

/// Settings that `config get/set` can read and change.
pub const KEYS: &[&str] = &[
    "device_name",
    "download_dir",
    "keep_awake",
    "notifications",
    "sounds",
    "auto_check_updates",
    "close_to_tray",
    "theme",
    "language",
    "direct_only",
    "ask_before_relay",
    "relay_url",
    "discovery",
    "upload_limit_kib",
    "congestion_local",
    "congestion_internet",
    "verify_on_disk",
    "max_parallel_downloads",
    "key_storage",
];

impl Config {
    /// Loads `path`, or the defaults if it doesn't exist.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                let mut config: Self =
                    toml::from_str(&text).map_err(|source| ConfigError::Parse {
                        path: path.to_path_buf(),
                        source,
                    })?;
                config.migrate();
                Ok(config)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(source) => Err(ConfigError::Read {
                path: path.to_path_buf(),
                source,
            }),
        }
    }

    /// Applies the one-time changes this config hasn't had. The file itself
    /// changes with the next save, so until then this repeats on each load.
    fn migrate(&mut self) {
        // Saving any setting wrote them all, so `bbr` here is almost always
        // the old default and not a choice. Choosing it again sticks.
        if self.settings_version < 1 && self.congestion_internet == Congestion::Bbr {
            self.congestion_internet = Congestion::Cubic;
            tracing::info!(
                "congestion_internet changed from bbr, the old default, to cubic; \
                 `gigapair config set congestion_internet bbr` brings it back"
            );
        }
        self.settings_version = self.settings_version.max(SETTINGS_VERSION);
    }

    /// Writes the config atomically (temp file + rename).
    pub fn save(&self, path: &Path) -> Result<(), ConfigError> {
        let write_err = |source| ConfigError::Write {
            path: path.to_path_buf(),
            source,
        };
        let text = toml::to_string_pretty(self)
            .map_err(|e| write_err(std::io::Error::other(e.to_string())))?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(write_err)?;
        }
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text).map_err(write_err)?;
        std::fs::rename(&tmp, path).map_err(write_err)
    }

    /// The device name to show contacts.
    pub fn effective_device_name(&self) -> String {
        self.device_name
            .clone()
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(host_name)
    }

    pub fn effective_download_dir(&self, default: &Path) -> PathBuf {
        self.download_dir
            .clone()
            .unwrap_or_else(|| default.to_path_buf())
    }

    /// Reads one setting as text. `None` means unset.
    pub fn get(&self, key: &str) -> Result<Option<String>, ConfigError> {
        Ok(match key {
            "device_name" => self.device_name.clone(),
            "download_dir" => self.download_dir.as_ref().map(|p| p.display().to_string()),
            "keep_awake" => Some(self.keep_awake.to_string()),
            "notifications" => Some(self.notifications.to_string()),
            "sounds" => Some(self.sounds.to_string()),
            "auto_check_updates" => Some(self.auto_check_updates.to_string()),
            "close_to_tray" => Some(self.close_to_tray.to_string()),
            "theme" => Some(
                match self.theme {
                    Theme::System => "system",
                    Theme::Light => "light",
                    Theme::Dark => "dark",
                }
                .to_owned(),
            ),
            "language" => Some(self.language.as_str().to_owned()),
            "direct_only" => Some(self.direct_only.to_string()),
            "ask_before_relay" => Some(self.ask_before_relay.to_string()),
            "relay_url" => self.relay_url.clone(),
            "discovery" => Some(self.discovery.to_string()),
            "upload_limit_kib" => self.upload_limit_kib.map(|v| v.to_string()),
            "congestion_local" => Some(self.congestion_local.as_str().to_owned()),
            "congestion_internet" => Some(self.congestion_internet.as_str().to_owned()),
            "verify_on_disk" => Some(self.verify_on_disk.to_string()),
            "max_parallel_downloads" => Some(self.max_parallel_downloads.to_string()),
            "key_storage" => Some(
                match self.key_storage {
                    KeyStorage::Auto => "auto",
                    KeyStorage::Keyring => "keyring",
                    KeyStorage::File => "file",
                }
                .to_owned(),
            ),
            other => return Err(ConfigError::UnknownKey(other.to_owned())),
        })
    }

    /// Changes one setting from text. An empty value unsets optional
    /// settings.
    pub fn set(&mut self, key: &str, value: &str) -> Result<(), ConfigError> {
        let value = value.trim();
        let invalid = |hint| ConfigError::InvalidValue {
            key: key.to_owned(),
            value: value.to_owned(),
            hint,
        };
        let opt = |v: &str| (!v.is_empty()).then(|| v.to_owned());
        let boolean = |v: &str| match v.to_ascii_lowercase().as_str() {
            "true" | "on" | "yes" | "1" => Ok(true),
            "false" | "off" | "no" | "0" => Ok(false),
            _ => Err(invalid("use on or off")),
        };
        let congestion = |v: &str| match v.to_ascii_lowercase().as_str() {
            "cubic" => Ok(Congestion::Cubic),
            "bbr" => Ok(Congestion::Bbr),
            _ => Err(invalid("use cubic or bbr")),
        };
        match key {
            "device_name" => self.device_name = opt(value),
            "download_dir" => self.download_dir = opt(value).map(PathBuf::from),
            "keep_awake" => self.keep_awake = boolean(value)?,
            "notifications" => self.notifications = boolean(value)?,
            "sounds" => self.sounds = boolean(value)?,
            "auto_check_updates" => self.auto_check_updates = boolean(value)?,
            "close_to_tray" => self.close_to_tray = boolean(value)?,
            "theme" => {
                self.theme = match value.to_ascii_lowercase().as_str() {
                    "" | "system" => Theme::System,
                    "light" => Theme::Light,
                    "dark" => Theme::Dark,
                    _ => return Err(invalid("use system, light or dark")),
                }
            }
            "language" => {
                self.language =
                    Language::parse(value).ok_or_else(|| invalid("use system, en or es"))?
            }
            "direct_only" => self.direct_only = boolean(value)?,
            "ask_before_relay" => self.ask_before_relay = boolean(value)?,
            "relay_url" => {
                if let Some(v) = opt(value) {
                    v.parse::<iroh::RelayUrl>()
                        .map_err(|_| invalid("use a full URL such as https://relay.example.com"))?;
                    self.relay_url = Some(v);
                } else {
                    self.relay_url = None;
                }
            }
            "discovery" => self.discovery = boolean(value)?,
            "upload_limit_kib" => {
                self.upload_limit_kib = match opt(value) {
                    None => None,
                    Some(v) => match v.parse::<u64>() {
                        Ok(0) => None,
                        Ok(n) => Some(n),
                        Err(_) => return Err(invalid("use a number of KiB/s, or 0 for no limit")),
                    },
                }
            }
            "congestion_local" => self.congestion_local = congestion(value)?,
            "congestion_internet" => self.congestion_internet = congestion(value)?,
            "verify_on_disk" => self.verify_on_disk = boolean(value)?,
            "max_parallel_downloads" => {
                self.max_parallel_downloads = value
                    .parse::<u32>()
                    .ok()
                    .filter(|n| (1..=8).contains(n))
                    .ok_or_else(|| invalid("use a number from 1 to 8"))?
            }
            "key_storage" => {
                self.key_storage = match value {
                    "auto" => KeyStorage::Auto,
                    "keyring" => KeyStorage::Keyring,
                    "file" => KeyStorage::File,
                    _ => return Err(invalid("use auto, keyring or file")),
                }
            }
            other => return Err(ConfigError::UnknownKey(other.to_owned())),
        }
        Ok(())
    }
}

/// This computer's name, or "Gigapair device" if it can't be read.
pub fn host_name() -> String {
    let from_env = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .filter(|s| !s.trim().is_empty());
    if let Some(name) = from_env {
        return name;
    }
    #[cfg(unix)]
    {
        let mut buf = [0u8; 256];
        // SAFETY: the buffer is valid for `buf.len()` bytes.
        let rc = unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) };
        if rc == 0 {
            let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
            let name = String::from_utf8_lossy(&buf[..end]).trim().to_owned();
            if !name.is_empty() {
                return name;
            }
        }
    }
    "Gigapair device".to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let c = Config::load(&dir.path().join("config.toml")).unwrap();
        assert_eq!(c, Config::default());
        assert!(c.keep_awake);
    }

    #[test]
    fn parses_server_example() {
        let text = r#"
download_dir = "/srv/gigapair/incoming"
keep_awake = true

[[contacts]]
name = "workstation"
node_id = "abc"
auto_accept = true
"#;
        let c: Config = toml::from_str(text).unwrap();
        assert_eq!(
            c.download_dir,
            Some(PathBuf::from("/srv/gigapair/incoming"))
        );
        assert_eq!(c.contacts.len(), 1);
        assert!(c.contacts[0].auto_accept);
    }

    /// The old internet default moves to Cubic once; choosing BBR later, or
    /// having chosen it for the local network, is respected.
    #[test]
    fn saved_bbr_default_moves_to_cubic_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(
            &path,
            "theme = \"dark\"\ncongestion_local = \"bbr\"\ncongestion_internet = \"bbr\"",
        )
        .unwrap();
        let mut c = Config::load(&path).unwrap();
        assert_eq!(c.congestion_internet, Congestion::Cubic);
        assert_eq!(c.congestion_local, Congestion::Bbr);
        assert_eq!(c.theme, Theme::Dark);

        c.set("congestion_internet", "bbr").unwrap();
        c.save(&path).unwrap();
        let again = Config::load(&path).unwrap();
        assert_eq!(again.congestion_internet, Congestion::Bbr);
        assert_eq!(again, c);
    }

    #[test]
    fn save_and_load() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/config.toml");
        let mut c = Config::default();
        assert_eq!(c.get("theme").unwrap().as_deref(), Some("system"));
        c.set("theme", "dark").unwrap();
        assert_eq!(c.get("theme").unwrap().as_deref(), Some("dark"));
        assert!(c.set("theme", "blue").is_err());
        assert_eq!(c.get("language").unwrap().as_deref(), Some("system"));
        c.set("language", "es").unwrap();
        assert!(c.set("language", "fr").is_err());
        c.set("direct_only", "on").unwrap();
        c.set("upload_limit_kib", "2048").unwrap();
        assert!(!c.auto_check_updates, "contacting GitHub is opt-in");
        assert!(c.sounds, "on by default");
        c.set("sounds", "off").unwrap();
        assert!(!c.sounds);
        let get = |c: &Config, key| c.get(key).unwrap().unwrap();
        assert_eq!(get(&c, "congestion_local"), "cubic");
        assert_eq!(get(&c, "congestion_internet"), "cubic");
        c.set("congestion_local", "BBR").unwrap();
        c.set("congestion_internet", "bbr").unwrap();
        assert_eq!(c.congestion_local, Congestion::Bbr);
        assert_eq!(c.congestion_internet, Congestion::Bbr);
        assert!(c.set("congestion_local", "reno").is_err());
        // Files from before the setting was split still load.
        let old_path = dir.path().join("old.toml");
        std::fs::write(&old_path, "congestion = \"cubic\"").unwrap();
        assert_eq!(Config::load(&old_path).unwrap(), Config::default());
        assert_eq!(c.get("verify_on_disk").unwrap().as_deref(), Some("false"));
        c.set("verify_on_disk", "on").unwrap();
        assert!(c.verify_on_disk);
        c.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), c);
    }

    #[test]
    fn get_set_validation() {
        let mut c = Config::default();
        assert!(matches!(
            c.set("nope", "1"),
            Err(ConfigError::UnknownKey(_))
        ));
        assert!(c.set("keep_awake", "maybe").is_err());
        assert!(c.set("relay_url", "not a url").is_err());
        c.set("relay_url", "https://relay.example.com").unwrap();
        assert!(c.get("relay_url").unwrap().is_some());
        c.set("relay_url", "").unwrap();
        assert_eq!(c.get("relay_url").unwrap(), None);
        for key in KEYS {
            c.get(key).unwrap();
        }
    }
}
