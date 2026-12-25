use std::env;
use std::fs;
use std::io::{ErrorKind, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use rustix::fs::{FlockOperation, flock};
use serde::{Deserialize, Serialize};

use crate::config::Config;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Settings {
    pub(crate) config: Config,
    pub(crate) compact: bool,
    pub(crate) always_on_top: bool,
    pub(crate) auto_scroll: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            config: Config::default(),
            compact: false,
            always_on_top: false,
            auto_scroll: true,
        }
    }
}

fn settings_path(xdg: Option<PathBuf>, home: Option<PathBuf>) -> Result<PathBuf> {
    let base = xdg
        .filter(|path| path.is_absolute())
        .or_else(|| {
            home.filter(|path| path.is_absolute())
                .map(|path| path.join(".config"))
        })
        .context(
            "Cannot locate fisherwatch/settings.toml: neither XDG_CONFIG_HOME nor HOME is absolute",
        )?;
    Ok(base.join("fisherwatch/settings.toml"))
}

#[derive(Debug)]
pub(crate) struct SettingsStore {
    path: PathBuf,
    saved: Settings,
    existed: bool,
}

impl SettingsStore {
    pub(crate) fn open() -> Result<(Self, Settings)> {
        Self::open_at(settings_path(
            env::var_os("XDG_CONFIG_HOME").map(PathBuf::from),
            env::var_os("HOME").map(PathBuf::from),
        )?)
    }

    fn open_at(path: PathBuf) -> Result<(Self, Settings)> {
        let loaded = load(&path).with_context(|| format!("Cannot load {}", path.display()))?;
        let existed = loaded.is_some();
        let saved = loaded.unwrap_or_default();
        let settings = saved.clone();
        Ok((
            Self {
                path,
                saved,
                existed,
            },
            settings,
        ))
    }

    pub(crate) fn is_saved(&self, settings: &Settings) -> bool {
        self.saved == *settings
    }

    pub(crate) fn save(&mut self, settings: &Settings) -> Result<()> {
        self.write_atomic(settings)
            .with_context(|| format!("Cannot save {}", self.path.display()))?;
        self.saved.clone_from(settings);
        self.existed = true;
        Ok(())
    }

    fn write_atomic(&self, settings: &Settings) -> Result<()> {
        settings.config.validate().map_err(anyhow::Error::msg)?;
        let dir = self.path.parent().context("Missing settings directory")?;
        fs::create_dir_all(dir)?;
        // The settings inode is replaced on every save. Lock the directory,
        // which stays stable even when two windows both do their first save.
        let directory = fs::File::open(dir)?;
        flock(&directory, FlockOperation::NonBlockingLockExclusive)
            .context("Another dashboard is saving settings. Retry when it finishes.")?;
        let current = load(&self.path)?;
        if current.as_ref() == Some(settings) {
            return Ok(());
        }
        ensure!(
            current.as_ref() == self.existed.then_some(&self.saved),
            "Settings changed outside this window. Restart to load them before editing."
        );
        ensure!(!self.path.is_symlink(), "Cannot replace a settings symlink");
        let contents = toml::to_string_pretty(settings)?;
        let temp = dir.join(format!(".settings-{:032x}.tmp", rand::random::<u128>()));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)?;
        let result = (|| -> Result<()> {
            file.write_all(contents.as_bytes())?;
            file.sync_all()?;

            if self.existed {
                fs::rename(&temp, &self.path)?;
            } else {
                // Publish without replacing a concurrent first save or dangling symlink.
                fs::hard_link(&temp, &self.path)?;
                fs::remove_file(&temp)?;
            }
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result?;
        directory.sync_all()?;
        Ok(())
    }
}

fn load(path: &Path) -> Result<Option<Settings>> {
    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    ensure!(
        contents.lines().any(|line| {
            let line = line.trim_start();
            !line.is_empty() && !line.starts_with('#')
        }),
        "Empty settings file"
    );
    let settings: Settings = toml::from_str(&contents)?;
    settings.config.validate().map_err(anyhow::Error::msg)?;
    Ok(Some(settings))
}

#[cfg(test)]
mod tests {
    use super::*;
    use evdev::KeyCode;
    use std::time::Duration;

    struct TestDir(PathBuf);

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn tempdir() -> Result<TestDir> {
        let path = env::temp_dir().join(format!("fisherwatch-{:032x}", rand::random::<u128>()));
        fs::create_dir(&path)?;
        Ok(TestDir(path))
    }

    #[test]
    fn only_absolute_xdg_paths_override_home() {
        let home = Some(PathBuf::from("/home/test"));
        for xdg in [None, Some(PathBuf::new()), Some(PathBuf::from("relative"))] {
            assert_eq!(
                settings_path(xdg, home.clone()).unwrap(),
                Path::new("/home/test/.config/fisherwatch/settings.toml")
            );
        }
        assert_eq!(
            settings_path(Some("/custom".into()), home).unwrap(),
            Path::new("/custom/fisherwatch/settings.toml")
        );
        assert!(settings_path(None, None).is_err());
    }

    #[test]
    fn first_save_creates_directories_and_edits_survive_restart() -> Result<()> {
        let dir = tempdir()?;
        let path = dir.0.join("nested/fisherwatch/settings.toml");
        let (mut store, defaults) = SettingsStore::open_at(path.clone())?;
        assert_eq!(defaults, Settings::default());
        assert!(!path.exists());
        store.save(&defaults)?;
        let edited = Settings {
            compact: true,
            auto_scroll: false,
            always_on_top: true,
            config: Config {
                cast_key: KeyCode::KEY_H,
                interact_key: KeyCode::KEY_1,
                lure_enabled: false,
                lure_key: KeyCode::KEY_3,
                fishing_rod_key: KeyCode::KEY_2,
                lure_duration: Duration::from_secs(20),
                post_lure_delay: Duration::ZERO,
                db_threshold: -30.5,
                cast_delay: Duration::from_millis(1234),
                listen_timeout: Duration::from_secs(30),
                react_delay_min: Duration::ZERO,
                react_delay_max: Duration::from_millis(200),
                recast_delay_min: Duration::from_millis(900),
                recast_delay_max: Duration::from_millis(2400),
                detection_cooldown: Duration::from_millis(321),
                app_name_match: "Game \"audio\"".into(),
            },
        };
        store.save(&edited)?;
        assert_eq!(SettingsStore::open_at(path)?.1, edited);
        Ok(())
    }

    #[test]
    fn missing_fields_in_older_files_take_defaults() -> Result<()> {
        let dir = tempdir()?;
        let path = dir.0.join("settings.toml");
        fs::write(&path, "compact = true\n[config]\ncast_delay_ms = 345")?;
        let (_, settings) = SettingsStore::open_at(path)?;
        assert!(settings.compact && settings.auto_scroll);
        assert_eq!(settings.config.cast_delay, Duration::from_millis(345));
        assert_eq!(settings.config.interact_key, Config::default().interact_key);
        Ok(())
    }

    #[test]
    fn broken_files_report_the_path_and_are_not_overwritten() -> Result<()> {
        let dir = tempdir()?;
        let path = dir.0.join("settings.toml");
        let (mut store, defaults) = SettingsStore::open_at(path.clone())?;
        for bad in [
            "",
            "[config",
            "compact = 1",
            "compactt = true",
            "[config]\ndb_threshold = nan",
            "[config]\ndb_threshold = 1.0",
            "[config]\nlisten_timeout_ms = 999",
            "[config]\nlure_duration_secs = 0",
            "[config]\nreact_delay_min_ms = 1000",
            "[config]\ncast_key = 'KEY_RESERVED'",
        ] {
            fs::write(&path, bad)?;
            let err = SettingsStore::open_at(path.clone()).unwrap_err();
            assert!(err.to_string().contains(path.to_str().unwrap()));
            assert!(store.save(&defaults).is_err());
            assert_eq!(fs::read_to_string(&path)?, bad);
        }
        Ok(())
    }

    #[test]
    fn a_stale_window_cannot_silently_replace_new_key_bindings() -> Result<()> {
        let dir = tempdir()?;
        let path = dir.0.join("settings.toml");
        let (mut first, mut settings) = SettingsStore::open_at(path.clone())?;
        for key in [KeyCode::KEY_F5, KeyCode::KEY_F6] {
            let (mut second, mut edits) = SettingsStore::open_at(path.clone())?;
            settings.config.cast_key = key;
            first.save(&settings)?;
            edits.always_on_top = true;
            let error = second.save(&edits).unwrap_err();
            assert!(format!("{error:#}").contains("changed outside"));
            assert_eq!(SettingsStore::open_at(path.clone())?.1, settings);
        }
        Ok(())
    }

    #[test]
    fn a_busy_settings_directory_reports_contention_without_blocking_the_gui() -> Result<()> {
        let dir = tempdir()?;
        let path = dir.0.join("settings.toml");
        let (mut store, mut edits) = SettingsStore::open_at(path.clone())?;
        let lock = fs::File::open(&dir.0)?;
        flock(&lock, FlockOperation::NonBlockingLockExclusive)?;
        edits.compact = true;
        assert!(store.save(&edits).is_err());
        assert!(!path.exists());
        drop(lock);
        store.save(&edits)?;
        assert!(SettingsStore::open_at(path)?.1.compact);
        Ok(())
    }

    #[test]
    fn invalid_edits_preserve_the_last_good_settings() -> Result<()> {
        let dir = tempdir()?;
        let path = dir.0.join("settings.toml");
        let (mut store, mut settings) = SettingsStore::open_at(path.clone())?;
        store.save(&settings)?;
        settings.config.cast_key = KeyCode::KEY_RESERVED;
        assert!(store.save(&settings).is_err());
        assert_eq!(SettingsStore::open_at(path)?.1, Settings::default());
        Ok(())
    }
}
