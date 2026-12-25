//! Gemerkte Einstellungen (`settings.toml`): Sprache, letzte Ordner, Werte für
//! alle und für einzelne Bilder.

use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use tiu_red_eye_fixer_core::files::{OLD_OUTPUT_DIR, OUTPUT_DIR, Options};

use crate::i18n::Lang;

/// So viele Ordnerpaare werden gemerkt.
const RECENT_MAX: usize = 8;

/// Werte, die je Bild abweichen können.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Values {
    pub sensitivity: u8,
    /// Stärke der Korrektur in Prozent.
    pub strength: u8,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Folders {
    pub source: PathBuf,
    pub target: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub lang: Lang,
    pub sensitivity: u8,
    pub strength: u8,
    pub subfolders: bool,
    pub copy_unchanged: bool,
    /// Zuletzt benutzte zuerst.
    pub recent: Vec<Folders>,
    /// Abweichende Werte, je vollständigem Bildpfad.
    pub images: BTreeMap<String, Values>,
}

impl Default for Settings {
    fn default() -> Self {
        let o = Options::default();
        Self {
            lang: Lang::default(),
            sensitivity: o.sensitivity,
            strength: o.strength,
            subfolders: o.subfolders,
            copy_unchanged: o.copy_unchanged,
            recent: Vec::new(),
            images: BTreeMap::new(),
        }
    }
}

impl Settings {
    pub fn remember(&mut self, source: &Path, target: &Path) {
        // TOML kennt nur UTF-8.
        if source.to_str().is_none() || target.to_str().is_none() {
            return;
        }
        self.recent.retain(|f| f.source != source);
        self.recent.insert(
            0,
            Folders {
                source: source.into(),
                target: target.into(),
            },
        );
        self.recent.truncate(RECENT_MAX);
    }

    pub fn own(&self, image: &Path) -> Option<Values> {
        image.to_str().and_then(|p| self.images.get(p)).copied()
    }

    pub fn set_own(&mut self, image: &Path, values: Option<Values>) {
        let Some(key) = image.to_str() else { return };
        match values {
            Some(v) => self.images.insert(key.to_owned(), v),
            None => self.images.remove(key),
        };
    }

    /// Die für dieses Bild gültigen Optionen.
    pub fn options_for(&self, image: &Path) -> Options {
        let values = self.own(image).unwrap_or(Values {
            sensitivity: self.sensitivity,
            strength: self.strength,
        });
        Options {
            subfolders: self.subfolders,
            copy_unchanged: self.copy_unchanged,
            sensitivity: values.sensitivity.min(100),
            strength: values.strength.min(100),
        }
    }

    /// Eine fehlende oder unlesbare Datei ergibt die Vorgaben.
    pub fn load(file: &Path) -> Self {
        let mut settings: Self = fs::read_to_string(file)
            .ok()
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default();
        // Gemerkte Vorgabeziele auf den neuen Ordnernamen umstellen.
        for f in &mut settings.recent {
            if f.target == f.source.join(OLD_OUTPUT_DIR) {
                f.target = f.source.join(OUTPUT_DIR);
            }
        }
        settings
    }

    /// Schreibt erst daneben und benennt um, damit nie eine halbe Datei bleibt.
    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir)?;
        }
        let text = toml::to_string(self).map_err(std::io::Error::other)?;
        let partial = file.with_extension("part");
        fs::write(&partial, text)?;
        fs::rename(partial, file)
    }
}

/// Ort der Einstellungsdatei; `TIU_RED_EYE_FIXER_CONFIG_DIR` hat Vorrang.
pub fn default_file() -> Option<PathBuf> {
    let dir = if let Some(dir) = env::var_os("TIU_RED_EYE_FIXER_CONFIG_DIR") {
        PathBuf::from(dir)
    } else {
        let base = if cfg!(target_os = "macos") {
            PathBuf::from(env::var_os("HOME")?).join("Library/Application Support")
        } else if cfg!(windows) {
            PathBuf::from(env::var_os("APPDATA")?)
        } else {
            env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?
        };
        base.join("tiu-red-eye-fixer")
    };
    Some(dir.join("settings.toml"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_default_target_is_renamed() {
        let dir = env::temp_dir().join(format!("tiu-ref-rename-{}", std::process::id()));
        let file = dir.join("settings.toml");
        let mut settings = Settings::default();
        settings.remember(Path::new("/c"), Path::new("/eigenes Ziel"));
        settings.remember(Path::new("/a"), Path::new("/a/RER"));
        settings.save(&file).unwrap();
        let loaded = Settings::load(&file);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(loaded.recent[0].target, Path::new("/a/REF"));
        assert_eq!(loaded.recent[1].target, Path::new("/eigenes Ziel"));
    }

    #[test]
    fn settings_survive_saving_and_loading() {
        let dir = env::temp_dir().join(format!("tiu-ref-settings-{}", std::process::id()));
        let file = dir.join("settings.toml");
        let mut settings = Settings {
            strength: 70,
            lang: Lang::De,
            ..Default::default()
        };
        settings.remember(Path::new("/a b"), Path::new("/ziel ü"));
        settings.remember(Path::new("/c"), Path::new("/d"));
        settings.remember(Path::new("/a b"), Path::new("/ziel ü"));
        let values = Values {
            sensitivity: 80,
            strength: 40,
        };
        let image = Path::new("/a b/bild \"1\".jpg");
        settings.set_own(image, Some(values));
        settings.save(&file).unwrap();
        let loaded = Settings::load(&file);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(loaded, settings);
        assert_eq!(loaded.recent.len(), 2);
        assert_eq!(loaded.recent[0].source, Path::new("/a b"));
        assert_eq!(loaded.options_for(image).strength, 40);
        assert_eq!(loaded.options_for(Path::new("/x.jpg")).strength, 70);
    }
}
