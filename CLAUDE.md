# TIU Red-Eye Fixer – Projektregeln

Es gilt das Framework: `/Volumes/2TB extern/Claude Projekte/Dokumentation/FRAMEWORK.md`
(Kopiervorlagen: `…/Dokumentation/vorlagen/`). Alles dort ist verbindlich; hier steht nur Projektspezifisches.
Abweichungen vom Framework nur hier, mit Begründung.

Entfernt rote Augen in ganzen JPG-Ordnern, lokal und offline. Gesamtplan: `PLAN.md`.

## Steckbrief
- Name / Slug: `TIU Red-Eye Fixer` / `tiu-red-eye-fixer` · Untertitel: „Smart Red-Eye Correction“ / „Intelligente Rote-Augen-Korrektur“
- Palette: ACCENT `#1757B8` (Kobaltblau), ACCENT2 `#0B78A8` (Cyan) – eingetragen in FRAMEWORK.md §7
- Ausgabe: Unterordner `REF` im Quellordner, gleiche Dateinamen; `REF`- (und ältere `RER`-) Ordner werden nie eingelesen
- Repo (geplant, öffentlich): https://github.com/Marduk4all/tiu-red-eye-fixer
- **Phase: 1 – Entwicklung.** Website und ausführliche Doku erst nach ausdrücklicher Freigabe (FRAMEWORK.md §10).

## Fachliche Grundsätze
- Nur Augenpixel ändern; Originale nie ändern; vorhandene Zieldateien nie überschreiben.
- Gesichter und Augenpunkte: YuNet (`assets/face_detection_yunet_2023mar.onnx`, OpenCV Zoo, MIT,
  SHA-256 siehe `shasum -a 256`), ausgeführt mit ONNX Runtime über `ort`, Telemetrie aus.
- Pupillensuche in `core/src/correct.rs`: die Schwellen sind an echten Fotos eingestellt. Änderungen
  immer gegen die Testordner prüfen (Vorher/Nachher ansehen), nicht nur gegen die Unit-Tests.
- Gespeichert wird mit JPG-Qualität 95 und nur bei Änderung; EXIF, Farbprofil, XMP, IPTC bleiben.

## Struktur
- `crates/tiu-red-eye-fixer-core` – `detect`, `correct`, `jpeg`, `files` (Stapelauftrag), `error`
- `crates/tiu-red-eye-fixer-cli` – Binary `tiu-red-eye-fixer`
- `crates/tiu-red-eye-fixer-gui` – `app`, `header`, `theme`, `i18n`, `flags`, `settings`, `open_files`

## Abweichungen vom Framework
- **ONNX Runtime (C++)** statt reinem Rust: die Vorgabe zum Programm verlangt YuNet über `ort`.
  Folgen: macOS nur Apple Silicon ab 13.4 (kein Universal-Binary), Linux ohne statisches
  musl-Binary, `lto = false`.
- **Windows ohne `+crt-static`:** ONNX Runtime verlangt die dynamische C-Runtime; die DLLs liegen
  im Release-Paket neben den Programmen.
- **Ausgabe** in den Unterordner `REF` mit gleichem Namen (Wunsch des Inhabers), vorhandene Ziele
  werden nie überschrieben, auch nicht nach Rückfrage.
- **Fenster** 1100 × 800 (min. 760 × 520): Vorher und Nachher stehen nebeneinander.
- **Keine Presets:** Empfindlichkeit und Stärke, für alle oder je Bild.
- Einziges `unsafe`: `crates/tiu-red-eye-fixer-gui/src/open_files.rs`, Modul `macos` (Apple-Event
  für Ordner auf dem Programm-Icon). Lints der GUI-Crate daher `unsafe_code = "deny"`.

## Befehle (zusätzlich zu den Pflicht-Befehlen aus FRAMEWORK.md §3)
- CLI: `cargo run --release -p tiu-red-eye-fixer-cli -- <Ordner>`
- GUI: `cargo run --release -p tiu-red-eye-fixer-gui` · macOS-Programm: `scripts/macos-app.sh`
- Icon: `swift scripts/make-icon.swift` · Lizenzen: `scripts/licenses.sh`

## Testdaten
- Private Fotos nie ins Repo; sie liegen außerhalb des Projektordners oder in `corpus/private/` (ignoriert).
