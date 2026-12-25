//! Sprache der Oberfläche: Englisch (Start) oder Deutsch, live umschaltbar
//! über die Flaggen-Knöpfe oben rechts (FRAMEWORK.md §6).
//! Herkunft: TIU Audio Ducker / Compressed PDF, `crates/*-gui/src/i18n.rs` (MIT OR Apache-2.0).

use tiu_red_eye_fixer_core::{Error, ErrorKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Lang {
    /// Startsprache ist immer Englisch.
    #[default]
    En,
    De,
}

impl Lang {
    /// Text in der gewählten Sprache – Reihenfolge immer (Deutsch, Englisch).
    pub fn t(self, de: &'static str, en: &'static str) -> &'static str {
        match self {
            Lang::De => de,
            Lang::En => en,
        }
    }

    /// Zahl mit Dezimalkomma (Deutsch) bzw. -punkt (Englisch).
    pub fn num(self, v: f64, decimals: usize) -> String {
        let s = format!("{v:.decimals$}");
        match self {
            Lang::De => s.replace('.', ","),
            Lang::En => s,
        }
    }
}

/// Übersetzung der Fehlerarten aus der Bibliothek.
pub fn error_text(l: Lang, e: &Error) -> String {
    let text = match e.kind {
        ErrorKind::Read => l.t("Datei nicht lesbar", "Cannot read the file"),
        ErrorKind::Jpeg => l.t("Kein lesbares JPG", "Not a readable JPG"),
        ErrorKind::Write => l.t("Zieldatei nicht schreibbar", "Cannot write the target file"),
        ErrorKind::Model => l.t("Gesichtssuche fehlgeschlagen", "Face detection failed"),
        ErrorKind::NoSource => l.t("Der Quellordner fehlt", "The source folder is missing"),
        ErrorKind::SameFolder => l.t(
            "Quelle und Ziel müssen verschieden sein",
            "Source and target folder must differ",
        ),
    };
    if e.detail.is_empty() {
        text.to_string()
    } else {
        format!("{text}: {}", e.detail)
    }
}
