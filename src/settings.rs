//! What the user chose, in `settings.json` in the app's data folder.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{coat::Fur, island::Corner};

/// The sizes the tray menu steps through
pub const SIZES: [f64; 13] = [0.4, 0.5, 0.6, 0.75, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0];

/// The same for the island
const ISLAND_SIZES: [f64; 10] = [0.6, 0.7, 0.8, 0.9, 1.0, 1.15, 1.3, 1.5, 1.75, 2.0];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Sends the cat to its island and back, e.g. "Ctrl+Alt+C"
    pub hotkey: Option<String>,
    pub cat: Fur,
    pub sound: bool,
    pub yarn: bool,
    /// Hide the cat in games and full-screen apps
    #[serde(rename = "pauseInGames")]
    pub pause_in_games: bool,
    pub size: f64,
    /// Of the volume pill, 0 to 100
    pub volume: f64,
    /// Where the island is
    pub island: Corner,
    /// 1 is made for the cat's size
    #[serde(rename = "islandSize")]
    pub island_size: f64,
    /// Keys this version doesn't know, kept when saving
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hotkey: None,
            cat: Fur::Black,
            sound: true,
            yarn: true,
            pause_in_games: true,
            size: 1.0,
            volume: 50.0,
            island: Corner::default(),
            island_size: 1.0,
            other: Map::new(),
        }
    }
}

impl Settings {
    /// The next size up or down; the current one may sit between steps
    pub fn next_size(&self, bigger: bool) -> Option<f64> {
        next(&SIZES, self.size, bigger)
    }

    pub fn next_island_size(&self, bigger: bool) -> Option<f64> {
        next(&ISLAND_SIZES, self.island_size, bigger)
    }

    fn cleaned(mut self) -> Self {
        self.hotkey = self.hotkey.filter(|h| !h.is_empty());
        if !(SIZES[0]..=SIZES[SIZES.len() - 1]).contains(&self.size) {
            self.size = 1.0;
        }
        if !(ISLAND_SIZES[0]..=ISLAND_SIZES[ISLAND_SIZES.len() - 1]).contains(&self.island_size) {
            self.island_size = 1.0;
        }
        self.volume = self.volume.clamp(0.0, 100.0);
        self
    }
}

fn next(sizes: &[f64], now: f64, bigger: bool) -> Option<f64> {
    if bigger {
        sizes.iter().copied().find(|s| *s > now + 0.001)
    } else {
        sizes.iter().rev().copied().find(|s| *s < now - 0.001)
    }
}

/// The settings and the file they're kept in
pub struct Store {
    file: PathBuf,
    settings: Mutex<Settings>,
}

impl Store {
    /// Reads `file`, or `electron_file` (the Electron version's settings,
    /// which has some of ours) the first time. Missing or broken settings mean
    /// defaults.
    pub fn load(file: PathBuf, electron_file: &Path) -> Self {
        let read = |file: &Path| fs::read_to_string(file).ok();
        let settings = if file.exists() {
            read(&file).and_then(|text| serde_json::from_str::<Settings>(&text).ok()).unwrap_or_default()
        } else {
            let old =
                read(electron_file).and_then(|text| serde_json::from_str::<Value>(&text).ok()).unwrap_or_default();
            Settings {
                hotkey: old["hotkey"].as_str().map(String::from),
                pause_in_games: old["pauseInGames"].as_bool().unwrap_or(true),
                ..Default::default()
            }
        };
        Self { file, settings: Mutex::new(settings.cleaned()) }
    }

    fn lock(&self) -> MutexGuard<'_, Settings> {
        self.settings.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn get(&self) -> Settings {
        self.lock().clone()
    }

    /// Changes the settings and saves them. When saving fails, the change
    /// lasts until the app closes.
    pub fn change(&self, change: impl FnOnce(&mut Settings)) {
        let mut settings = self.lock();
        change(&mut settings);
        if let Err(err) = save(&settings, &self.file) {
            eprintln!("Couldn't save the settings. {err}");
        }
    }
}

fn save(settings: &Settings, file: &Path) -> io::Result<()> {
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    // Never leaves a half-written file behind
    let new = file.with_extension("new");
    fs::write(&new, serde_json::to_string_pretty(settings)?)?;
    fs::rename(&new, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("cat-native-test-{}-{name}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn imports_the_electron_settings_once_then_uses_its_own_file() {
        let d = dir("import");
        let (own, old) = (d.join("new/settings.json"), d.join("old.json"));
        fs::write(&old, r#"{ "hotkey": "F2", "pauseInGames": false, "extra": 1 }"#).unwrap();
        let store = Store::load(own.clone(), &old);
        assert_eq!(store.get(), Settings { hotkey: Some("F2".into()), pause_in_games: false, ..Default::default() });
        store.change(|s| (s.hotkey, s.cat, s.size) = (None, Fur::Orange, 1.5));
        let again = Store::load(own, &old).get();
        assert_eq!((again.hotkey, again.cat, again.size), (None, Fur::Orange, 1.5));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn keeps_unknown_keys_and_repairs_bad_values() {
        let d = dir("repair");
        let f = d.join("s.json");
        fs::write(&f, r#"{"hotkey":"","size":99,"volume":-3,"cat":"orange","islandSize":0,"later":[1]}"#).unwrap();
        let store = Store::load(f.clone(), &f);
        let s = store.get();
        assert_eq!((s.hotkey, s.size, s.volume, s.cat, s.island_size), (None, 1.0, 0.0, Fur::Orange, 1.0));
        store.change(|s| s.sound = false);
        assert!(fs::read_to_string(&f).unwrap().contains("later"));
        for text in ["not json", "[]", r#"{"size":"big"}"#] {
            fs::write(&f, text).unwrap();
            assert_eq!(Store::load(f.clone(), &f).get(), Settings::default(), "{text}");
        }
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn steps_through_the_sizes() {
        let at = |size| Settings { size, ..Default::default() };
        assert_eq!((at(1.0).next_size(true), at(1.0).next_size(false)), (Some(1.1), Some(0.9)));
        assert_eq!((at(1.3).next_size(true), at(1.3).next_size(false)), (Some(1.5), Some(1.25)));
        assert_eq!((at(3.0).next_size(true), at(0.4).next_size(false)), (None, None));
        assert_eq!((at(3.0).next_island_size(true), at(3.0).next_island_size(false)), (Some(1.15), Some(0.9)));
    }
}
