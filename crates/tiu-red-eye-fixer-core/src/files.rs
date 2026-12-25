//! Ordner durchsuchen und einzelne Dateien verarbeiten. Originale werden nie verändert.

use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

use walkdir::WalkDir;

use crate::{Error, ErrorKind, Result, correct, detect::Detector, jpeg};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    pub subfolders: bool,
    pub sensitivity: u8,
    /// Stärke der Korrektur in Prozent; 0 lässt das Bild unverändert.
    pub strength: u8,
    pub copy_unchanged: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            subfolders: true,
            sensitivity: 50,
            strength: 100,
            copy_unchanged: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Corrected(usize),
    NothingFound,
    Exists,
    Failed(Error),
}

/// Name des vorgeschlagenen Zielordners innerhalb der Quelle.
pub const OUTPUT_DIR: &str = "REF";
/// Früherer Name; solche Ordner werden weiterhin nicht eingelesen.
pub const OLD_OUTPUT_DIR: &str = "RER";

/// Alle JPGs, als Pfade relativ zu `source`. Versteckte Dateien (auch `._…`), der
/// Zielordner und Ausgaben früherer Läufe (Unterordner `REF`, früher `RER`) werden ausgelassen.
pub fn scan(source: &Path, target: Option<&Path>, subfolders: bool) -> Vec<PathBuf> {
    let target = target.and_then(|t| t.canonicalize().ok());
    let mut found: Vec<PathBuf> = WalkDir::new(source)
        .max_depth(if subfolders { usize::MAX } else { 1 })
        .into_iter()
        .filter_entry(|e| {
            let hidden = e.depth() > 0 && e.file_name().to_string_lossy().starts_with('.');
            let is_output = e.file_type().is_dir()
                && e.depth() > 0
                && (e.file_name() == OUTPUT_DIR
                    || e.file_name() == OLD_OUTPUT_DIR
                    || target
                        .as_ref()
                        .is_some_and(|t| e.path().canonicalize().is_ok_and(|p| &p == t)));
            !hidden && !is_output
        })
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .filter(|e| {
            e.path()
                .extension()
                .and_then(|x| x.to_str())
                .is_some_and(|x| x.eq_ignore_ascii_case("jpg") || x.eq_ignore_ascii_case("jpeg"))
        })
        .filter_map(|e| e.path().strip_prefix(source).ok().map(Path::to_path_buf))
        .collect();
    found.sort();
    found
}

/// Prüft, dass das Ziel nicht der Quellordner selbst ist.
pub fn check_folders(source: &Path, target: &Path) -> Result<()> {
    if !source.is_dir() {
        return Err(Error::new(ErrorKind::NoSource, ""));
    }
    fs::create_dir_all(target).map_err(write_error)?;
    let resolve = |p: &Path| p.canonicalize().map_err(write_error);
    if resolve(source)? == resolve(target)? {
        return Err(Error::new(ErrorKind::SameFolder, ""));
    }
    Ok(())
}

/// Wie viele Augen die Automatik in diesem Bild korrigieren würde; schreibt nichts.
pub fn count_eyes(detector: &Detector, image: &Path, options: Options) -> Result<usize> {
    if options.strength == 0 {
        return Ok(0);
    }
    let bytes = fs::read(image).map_err(|e| Error::new(ErrorKind::Read, e))?;
    let (mut img, _) = jpeg::decode(&bytes)?;
    let faces = detector.detect(&img)?;
    Ok(correct::correct_faces(&mut img, &faces, options.sensitivity).len())
}

pub fn process(
    detector: &Detector,
    source: &Path,
    target: &Path,
    relative: &Path,
    options: Options,
) -> Outcome {
    try_process(detector, source, target, relative, options).unwrap_or_else(Outcome::Failed)
}

fn try_process(
    detector: &Detector,
    source: &Path,
    target: &Path,
    relative: &Path,
    options: Options,
) -> Result<Outcome> {
    let from = source.join(relative);
    let to = target.join(relative);
    if to.exists() {
        return Ok(Outcome::Exists);
    }
    let bytes = fs::read(&from).map_err(|e| Error::new(ErrorKind::Read, e))?;
    let (mut img, rotated) = jpeg::decode(&bytes)?;
    let faces = detector.detect(&img)?;
    let original = (options.strength < 100).then(|| img.clone());
    let mut spots = correct::correct_faces(&mut img, &faces, options.sensitivity);
    if let Some(original) = original {
        correct::apply_strength(&original, &mut img, options.strength);
    }
    if options.strength == 0 {
        spots.clear();
    }
    let (output, outcome) = if !spots.is_empty() {
        (
            jpeg::encode(&img, &bytes, rotated)?,
            Outcome::Corrected(spots.len()),
        )
    } else if options.copy_unchanged {
        (bytes, Outcome::NothingFound)
    } else {
        return Ok(Outcome::NothingFound);
    };
    write_new(&to, &output, &from)?;
    Ok(outcome)
}

fn write_error(e: std::io::Error) -> Error {
    Error::new(ErrorKind::Write, e)
}

/// Schreibt nur, wenn die Datei noch nicht existiert; übernimmt das Änderungsdatum.
fn write_new(path: &Path, data: &[u8], original: &Path) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(write_error)?;
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(write_error)?;
    if let Err(e) = file.write_all(data) {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(write_error(e));
    }
    if let Ok(time) = fs::metadata(original).and_then(|m| m.modified()) {
        let _ = file.set_modified(time);
    }
    Ok(())
}
