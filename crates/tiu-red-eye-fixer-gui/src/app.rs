//! Fensterinhalt: Ordner wählen, Werte einstellen, Ergebnis prüfen, Stapellauf.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    thread,
};

use eframe::egui::{
    self, Color32, ColorImage, CornerRadius, Pos2, Rect, RichText, Stroke, StrokeKind,
    TextureHandle, TextureOptions, Vec2,
};
use image::{RgbImage, imageops};
use rayon::prelude::*;
use tiu_red_eye_fixer_core::{
    Error, ErrorKind,
    correct::{self, Spot},
    detect::{Detector, Face},
    files::{self, Options, Outcome},
    jpeg,
};

use crate::header::header;
use crate::i18n::{Lang, error_text};
use crate::settings::{self, Settings, Values};
use crate::{open_files, theme};

/// Name des Programms (Fenstertitel, App-Bundle).
pub const APP_NAME: &str = "TIU Red-Eye Fixer";
/// Fenstertitel: Programmname plus Verfahren.
pub const WINDOW_TITLE: &str = "TIU Red-Eye Fixer – Smart Red-Eye Correction";
/// Phase 1: statt der Website das Repository (FRAMEWORK.md §10).
pub const WEBSITE: &str = "https://github.com/Marduk4all/tiu-red-eye-fixer";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const PREVIEW_MAX: u32 = 1600;

enum Message {
    Scanned(u64, Vec<PathBuf>),
    Preview(u64, Box<Result<Preview, Error>>),
    Done(usize, Outcome),
    /// Prüfung für den Filter: Lauf, Bild, Zahl der Augen.
    Found(u64, usize, usize),
    Analysed(u64),
    Finished,
}

/// Ergebnis der Vorschau, noch ohne Texturen.
struct Preview {
    before: ColorImage,
    after: ColorImage,
    /// Verkleinerung gegenüber dem Original.
    scale: f32,
    faces: Vec<Face>,
    spots: Vec<Spot>,
    /// Ausschnitte je korrigiertem Auge: vorher, nachher.
    crops: Vec<(ColorImage, ColorImage)>,
}

struct Shown {
    before: TextureHandle,
    after: TextureHandle,
    scale: f32,
    faces: Vec<Face>,
    spots: Vec<Spot>,
    crops: Vec<(TextureHandle, TextureHandle)>,
}

pub struct App {
    pub lang: Lang,
    logo: Option<(f32, TextureHandle)>,
    flags: Option<(f32, [TextureHandle; 2])>,
    detector: Result<Arc<Detector>, Error>,
    source: Option<PathBuf>,
    target: Option<PathBuf>,
    settings: Settings,
    settings_file: Option<PathBuf>,
    images: Vec<(PathBuf, Option<Outcome>)>,
    selected: Option<usize>,
    /// Liste auf Bilder mit Fund beschränken.
    only_found: bool,
    /// Gefundene Augen je Bild, soweit schon geprüft.
    found: Vec<Option<usize>>,
    analysing: bool,
    analysis_id: u64,
    analysis_cancel: Arc<AtomicBool>,
    preview: Option<Result<Shown, Error>>,
    preview_id: u64,
    preview_busy: bool,
    /// Zeile, die beim nächsten Zeichnen sichtbar werden soll.
    reveal: Option<usize>,
    /// Die Zieldatei des gezeigten Bildes gibt es schon.
    target_exists: bool,
    scan_id: u64,
    scanning: bool,
    running: bool,
    /// Ein Stapellauf ist gelaufen; unten steht seine Zusammenfassung.
    finished: bool,
    cancel: Arc<AtomicBool>,
    done: usize,
    problem: Option<String>,
    tx: Sender<Message>,
    rx: Receiver<Message>,
}

impl App {
    /// Mit gemerkten Einstellungen und zuletzt benutzten Ordnern.
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut app = Self::with_settings(cc, settings::default_file());
        open_files::set_context(&cc.egui_ctx);
        if let Some(last) = app.settings.recent.first().cloned()
            && last.source.is_dir()
        {
            app.open(&cc.egui_ctx, last.source, Some(last.target));
        }
        app
    }

    /// Ohne Einstellungsdatei (Tests).
    pub fn new_default(cc: &eframe::CreationContext<'_>) -> Self {
        Self::with_settings(cc, None)
    }

    fn with_settings(cc: &eframe::CreationContext<'_>, settings_file: Option<PathBuf>) -> Self {
        theme::apply(&cc.egui_ctx);
        let (tx, rx) = channel();
        let settings = settings_file
            .as_deref()
            .map(Settings::load)
            .unwrap_or_default();
        Self {
            lang: settings.lang,
            logo: None,
            flags: None,
            detector: Detector::new().map(Arc::new),
            source: None,
            target: None,
            settings,
            settings_file,
            images: Vec::new(),
            selected: None,
            only_found: false,
            found: Vec::new(),
            analysing: false,
            analysis_id: 0,
            analysis_cancel: Arc::default(),
            preview: None,
            preview_id: 0,
            preview_busy: false,
            reveal: None,
            target_exists: false,
            scan_id: 0,
            scanning: false,
            running: false,
            finished: false,
            cancel: Arc::default(),
            done: 0,
            problem: None,
            tx,
            rx,
        }
    }

    fn set_source(&mut self, ctx: &egui::Context, dir: PathBuf) {
        let target = Some(dir.join(files::OUTPUT_DIR));
        // Für bekannte Quellen gilt das zuletzt dafür benutzte Ziel.
        let known = self.settings.recent.iter().find(|f| f.source == dir);
        let target = known.map(|f| f.target.clone()).or(target);
        self.open(ctx, dir, target);
    }

    fn open(&mut self, ctx: &egui::Context, source: PathBuf, target: Option<PathBuf>) {
        if let Some(target) = &target {
            self.settings.remember(&source, target);
            self.save_settings();
        }
        self.source = Some(source);
        self.target = target;
        self.rescan(ctx);
    }

    fn save_settings(&mut self) {
        if let Some(file) = &self.settings_file
            && let Err(e) = self.settings.save(file)
        {
            let text = self
                .lang
                .t("Einstellungen nicht gespeichert", "Settings not saved");
            self.problem = Some(format!("{text}: {e}"));
        }
    }

    fn rescan(&mut self, ctx: &egui::Context) {
        let Some(source) = self.source.clone() else {
            return;
        };
        self.scan_id += 1;
        self.preview_id += 1;
        self.images.clear();
        self.found.clear();
        self.stop_analysis();
        self.selected = None;
        self.preview = None;
        self.problem = None;
        self.finished = false;
        self.done = 0;
        self.scanning = true;
        let subfolders = self.settings.subfolders;
        let (id, target) = (self.scan_id, self.target.clone());
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        thread::spawn(move || {
            let found = files::scan(&source, target.as_deref(), subfolders);
            let _ = tx.send(Message::Scanned(id, found));
            ctx.request_repaint();
        });
    }

    fn show_preview(&mut self, ctx: &egui::Context, index: usize) {
        if index >= self.images.len() {
            return;
        }
        self.selected = Some(index);
        self.preview = None;
        self.refresh_preview(ctx);
    }

    /// Berechnet die Vorschau neu. Es läuft immer nur eine Berechnung; was
    /// inzwischen überholt ist, wird danach nachgeholt.
    fn refresh_preview(&mut self, ctx: &egui::Context) {
        self.preview_id += 1;
        if self.preview_busy {
            return;
        }
        let (Ok(detector), Some(source), Some(index)) =
            (&self.detector, &self.source, self.selected)
        else {
            return;
        };
        let Some((relative, _)) = self.images.get(index) else {
            return;
        };
        self.target_exists = self
            .target
            .as_ref()
            .is_some_and(|t| t.join(relative).exists());
        let (id, path, detector) = (self.preview_id, source.join(relative), detector.clone());
        let options = self.settings.options_for(&path);
        self.preview_busy = true;
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                make_preview(&detector, &path, options)
            }))
            .unwrap_or_else(|_| Err(Error::new(ErrorKind::Model, "panic")));
            let _ = tx.send(Message::Preview(id, Box::new(result)));
            ctx.request_repaint();
        });
    }

    /// Bilder, die die Liste zeigt. Das gewählte bleibt auch beim Verstellen sichtbar.
    fn visible(&self) -> Vec<usize> {
        (0..self.images.len())
            .filter(|&i| {
                !self.only_found
                    || self.selected == Some(i)
                    || self.found.get(i).copied().flatten().is_some_and(|n| n > 0)
            })
            .collect()
    }

    fn stop_analysis(&mut self) {
        self.analysis_cancel.store(true, Ordering::Relaxed);
        self.analysis_id += 1;
        self.analysing = false;
    }

    /// Prüft im Hintergrund alle noch unbekannten Bilder, ohne etwas zu schreiben.
    fn analyse(&mut self, ctx: &egui::Context) {
        self.stop_analysis();
        let (Ok(detector), Some(source)) = (&self.detector, &self.source) else {
            return;
        };
        let jobs: Vec<(usize, PathBuf, Options)> = self
            .images
            .iter()
            .zip(&self.found)
            .enumerate()
            .filter(|(_, (_, found))| found.is_none())
            .map(|(i, ((relative, _), _))| {
                let path = source.join(relative);
                let options = self.settings.options_for(&path);
                (i, path, options)
            })
            .collect();
        if jobs.is_empty() {
            return;
        }
        self.analysing = true;
        self.analysis_cancel = Arc::default();
        let (id, cancel) = (self.analysis_id, self.analysis_cancel.clone());
        let detector = detector.clone();
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        thread::spawn(move || {
            let run = || {
                jobs.par_iter()
                    .with_max_len(1)
                    .for_each(|(i, path, options)| {
                        if cancel.load(Ordering::Relaxed) {
                            return;
                        }
                        // Unlesbare Bilder zählen als „ohne Fund“.
                        let n = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            files::count_eyes(&detector, path, *options).unwrap_or(0)
                        }))
                        .unwrap_or(0);
                        let _ = tx.send(Message::Found(id, *i, n));
                        ctx.request_repaint();
                    });
            };
            // Wenige Threads, damit die Vorschau flüssig bleibt.
            match rayon::ThreadPoolBuilder::new().num_threads(3).build() {
                Ok(pool) => pool.install(run),
                Err(_) => run(),
            }
            let _ = tx.send(Message::Analysed(id));
            ctx.request_repaint();
        });
    }

    /// Nach geänderten Werten für alle: Bilder ohne eigene Werte neu prüfen.
    fn forget_found(&mut self, ctx: &egui::Context) {
        let Some(source) = &self.source else { return };
        for ((relative, _), found) in self.images.iter().zip(&mut self.found) {
            if self.settings.own(&source.join(relative)).is_none() {
                *found = None;
            }
        }
        self.stop_analysis();
        if self.only_found {
            self.analyse(ctx);
        }
    }

    /// Zeigt das gewählte Bild nichts, weiter zum ersten mit Fund.
    fn select_first_found(&mut self, ctx: &egui::Context) {
        let current = self
            .selected
            .and_then(|i| self.found.get(i).copied().flatten());
        if !self.only_found || current.is_some_and(|n| n > 0) {
            return;
        }
        // Noch ungeprüft: erst abwarten.
        if self.selected.is_some() && current.is_none() {
            return;
        }
        if let Some(first) = self.found.iter().position(|f| f.is_some_and(|n| n > 0)) {
            self.reveal = Some(first);
            self.show_preview(ctx, first);
        }
    }

    /// Pfeiltasten: links/oben zurück, rechts/unten weiter.
    fn arrow_keys(&mut self, ctx: &egui::Context) {
        // Beim Tippen eines Werts gehören die Pfeile dem Eingabefeld.
        if ctx.text_edit_focused() || self.images.is_empty() {
            return;
        }
        let step = ctx.input_mut(|i| {
            let mut pressed = |key| i.count_and_consume_key(egui::Modifiers::NONE, key) as isize;
            pressed(egui::Key::ArrowDown) + pressed(egui::Key::ArrowRight)
                - pressed(egui::Key::ArrowUp)
                - pressed(egui::Key::ArrowLeft)
        });
        if step == 0 {
            return;
        }
        // Sonst verstellen die Pfeile nebenbei den zuletzt benutzten Regler.
        ctx.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
        let visible = self.visible();
        if visible.is_empty() {
            return;
        }
        let last = visible.len() as isize - 1;
        let current = self
            .selected
            .and_then(|s| visible.iter().position(|&i| i == s))
            .map_or(0, |i| i as isize);
        let next = visible[(current + step).clamp(0, last) as usize];
        if Some(next) != self.selected {
            self.reveal = Some(next);
            self.show_preview(ctx, next);
        }
    }

    fn start(&mut self, ctx: &egui::Context) {
        let (Ok(detector), Some(source), Some(target)) =
            (&self.detector, self.source.clone(), self.target.clone())
        else {
            return;
        };
        if let Err(e) = files::check_folders(&source, &target) {
            self.problem = Some(error_text(self.lang, &e));
            return;
        }
        let detector = detector.clone();
        // Jedes Bild bekommt seine eigenen Werte mit.
        let jobs: Vec<(PathBuf, Options)> = self
            .images
            .iter()
            .map(|(p, _)| (p.clone(), self.settings.options_for(&source.join(p))))
            .collect();
        for (_, outcome) in &mut self.images {
            *outcome = None;
        }
        self.stop_analysis();
        self.done = 0;
        self.running = true;
        self.finished = false;
        self.problem = None;
        self.cancel = Arc::default();
        let cancel = self.cancel.clone();
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        thread::spawn(move || {
            let run = || {
                jobs.par_iter()
                    .enumerate()
                    .with_max_len(1)
                    .for_each(|(i, (path, options))| {
                        if cancel.load(Ordering::Relaxed) {
                            return;
                        }
                        // Ein defektes Bild darf den Stapellauf nicht abbrechen.
                        let outcome =
                            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                files::process(&detector, &source, &target, path, *options)
                            }))
                            .unwrap_or_else(|_| {
                                Outcome::Failed(Error::new(ErrorKind::Model, "panic"))
                            });
                        let _ = tx.send(Message::Done(i, outcome));
                        ctx.request_repaint();
                    });
            };
            // Wenige Threads: jedes große Foto belegt viel Arbeitsspeicher.
            let threads = thread::available_parallelism()
                .map_or(2, |n| n.get())
                .min(6);
            match rayon::ThreadPoolBuilder::new().num_threads(threads).build() {
                Ok(pool) => pool.install(run),
                Err(_) => run(),
            }
            let _ = tx.send(Message::Finished);
            ctx.request_repaint();
        });
    }

    fn receive(&mut self, ctx: &egui::Context) {
        while let Ok(message) = self.rx.try_recv() {
            match message {
                Message::Scanned(id, found) if id == self.scan_id => {
                    self.scanning = false;
                    self.images = found.into_iter().map(|p| (p, None)).collect();
                    self.found = vec![None; self.images.len()];
                    if !self.images.is_empty() {
                        self.show_preview(ctx, 0);
                    }
                    if self.only_found {
                        self.analyse(ctx);
                    }
                }
                Message::Preview(id, result) => {
                    self.preview_busy = false;
                    if id == self.preview_id {
                        self.preview = Some((*result).map(|p| upload(ctx, p)));
                        if let (Some(Ok(shown)), Some(i)) = (&self.preview, self.selected)
                            && let Some(found) = self.found.get_mut(i)
                        {
                            *found = Some(shown.spots.len());
                        }
                    } else if self.selected.is_some() {
                        self.refresh_preview(ctx);
                    }
                }
                Message::Found(id, i, n) if id == self.analysis_id => {
                    if let Some(found) = self.found.get_mut(i) {
                        *found = Some(n);
                    }
                    self.select_first_found(ctx);
                }
                Message::Analysed(id) if id == self.analysis_id => {
                    self.analysing = false;
                    self.select_first_found(ctx);
                }
                Message::Done(i, outcome) => {
                    if let Some(found) = self.found.get_mut(i) {
                        match outcome {
                            Outcome::Corrected(n) => *found = Some(n),
                            Outcome::NothingFound => *found = Some(0),
                            Outcome::Exists | Outcome::Failed(_) => {}
                        }
                    }
                    if let Some(entry) = self.images.get_mut(i) {
                        entry.1 = Some(outcome);
                        self.done += 1;
                    }
                }
                Message::Finished => {
                    self.running = false;
                    self.finished = true;
                    if self.only_found {
                        self.analyse(ctx);
                    }
                }
                _ => {}
            }
        }
    }

    fn summary(&self) -> String {
        let l = self.lang;
        let count = |f: fn(&Outcome) -> bool| {
            self.images
                .iter()
                .filter(|(_, o)| o.as_ref().is_some_and(f))
                .count()
        };
        let mut text = format!(
            "{}: {} {}, {} {}, {} {}, {} {}",
            if self.cancel.load(Ordering::Relaxed) {
                l.t("Abgebrochen", "Cancelled")
            } else {
                l.t("Fertig", "Done")
            },
            count(|o| matches!(o, Outcome::Corrected(_))),
            l.t("korrigiert", "corrected"),
            count(|o| matches!(o, Outcome::NothingFound)),
            l.t("ohne Fund", "without findings"),
            count(|o| matches!(o, Outcome::Exists)),
            l.t("schon vorhanden", "already there"),
            count(|o| matches!(o, Outcome::Failed(_))),
            l.t("Fehler", "errors"),
        );
        let open = self.images.len() - self.done;
        if open > 0 {
            text += &format!(", {open} {}", l.t("nicht bearbeitet", "not processed"));
        }
        text
    }

    /// Abschnitt 1: großes Drop-Feld mit Quelle, Ziel und zuletzt benutzten Ordnern.
    fn files_section(&mut self, ui: &mut egui::Ui) {
        let l = self.lang;
        let ctx = ui.ctx().clone();
        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
        egui::Frame::new()
            .fill(if hovering {
                theme::DROP_HOVER
            } else {
                theme::DROP
            })
            .stroke(Stroke::new(1.0, theme::ACCENT))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(10.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add_enabled_ui(!self.running, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .button(l.t("Quellordner wählen …", "Choose source folder …"))
                            .clicked()
                            && let Some(dir) = rfd::FileDialog::new().pick_folder()
                        {
                            self.set_source(&ctx, dir);
                        }
                        if ui
                            .button(l.t("Zielordner wählen …", "Choose target folder …"))
                            .clicked()
                            && let Some(dir) = rfd::FileDialog::new().pick_folder()
                        {
                            match self.source.clone() {
                                Some(source) => self.open(&ctx, source, Some(dir)),
                                None => self.target = Some(dir),
                            }
                        }
                        if !self.settings.recent.is_empty() {
                            let mut chosen = None;
                            ui.menu_button(l.t("Zuletzt benutzt", "Recent"), |ui| {
                                for f in &self.settings.recent {
                                    let item = ui
                                        .add_enabled(
                                            f.source.is_dir(),
                                            egui::Button::new(f.source.display().to_string()),
                                        )
                                        .on_hover_text(format!(
                                            "{}: {}",
                                            l.t("Ziel", "Target"),
                                            f.target.display()
                                        ));
                                    if item.clicked() {
                                        chosen = Some(f.clone());
                                    }
                                }
                            });
                            if let Some(f) = chosen {
                                self.open(&ctx, f.source, Some(f.target));
                            }
                        }
                    });
                });
                match &self.source {
                    Some(p) => {
                        ui.label(format!("{}: {}", l.t("Quelle", "Source"), p.display()));
                    }
                    None => {
                        ui.weak(l.t(
                            "Oder einen Ordner mit JPG-Fotos hierher ziehen.",
                            "Or drop a folder with JPG photos here.",
                        ));
                    }
                }
                if let Some(p) = &self.target {
                    ui.label(format!("{}: {}", l.t("Ziel", "Target"), p.display()));
                }
                if self.scanning {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(l.t("Ordner wird gelesen …", "Reading folder …"));
                    });
                }
            });
    }

    /// Abschnitt 2: Werte für alle Bilder.
    fn settings_section(&mut self, ui: &mut egui::Ui) {
        let l = self.lang;
        let ctx = ui.ctx().clone();
        ui.add_enabled_ui(!self.running, |ui| {
            let (mut values, mut subfolders, mut copy) = (false, false, false);
            ui.horizontal_wrapped(|ui| {
                values = sliders(
                    ui,
                    l,
                    &mut self.settings.sensitivity,
                    &mut self.settings.strength,
                );
                ui.separator();
                subfolders = ui
                    .checkbox(
                        &mut self.settings.subfolders,
                        l.t("Unterordner", "Subfolders"),
                    )
                    .changed();
                copy = ui
                    .checkbox(
                        &mut self.settings.copy_unchanged,
                        l.t(
                            "Bilder ohne Fund mitkopieren",
                            "Also copy photos without findings",
                        ),
                    )
                    .changed();
            });
            if subfolders {
                self.rescan(&ctx);
            }
            if subfolders || copy || values {
                self.save_settings();
            }
            if values {
                self.forget_found(&ctx);
                self.refresh_preview(&ctx);
            }
        });
    }

    /// Abschnitt 3: links die Bildliste, rechts Vorher und Nachher.
    fn result_section(&mut self, ui: &mut egui::Ui) {
        if self.images.is_empty() {
            ui.weak(self.lang.t("Noch keine Bilder.", "No photos yet."));
            return;
        }
        let height = ui.available_height().max(420.0);
        let width = ui.available_width();
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                Vec2::new((width * 0.24).clamp(180.0, 300.0), height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| self.list(ui),
            );
            ui.separator();
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    self.image_values(ui);
                    self.preview(ui);
                },
            );
        });
    }

    /// Untere Leiste: Fortschritt bzw. Zusammenfassung und der Hauptknopf.
    fn bottom_bar(&mut self, ui: &mut egui::Ui) {
        let l = self.lang;
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            if self.running {
                if ui.button(l.t("Abbrechen", "Cancel")).clicked() {
                    self.cancel.store(true, Ordering::Relaxed);
                }
                let total = self.images.len().max(1);
                ui.add(
                    egui::ProgressBar::new(self.done as f32 / total as f32).text(format!(
                        "{} / {}",
                        self.done,
                        self.images.len()
                    )),
                );
                return;
            }
            let ready = self.detector.is_ok() && self.target.is_some() && !self.images.is_empty();
            let button =
                theme::primary_button(l.t("Rote Augen entfernen", "Remove red eyes"), ready);
            if ui.add_enabled(ready, button).clicked() {
                self.start(&ctx);
            }
            if let Err(e) = &self.detector {
                ui.colored_label(theme::ERROR, error_text(l, e));
            } else if let Some(problem) = &self.problem {
                ui.colored_label(theme::ERROR, problem);
            } else if self.finished {
                ui.label(self.summary());
            } else if self.source.is_some() {
                ui.label(format!(
                    "{} {}",
                    self.images.len(),
                    l.t("JPG-Bilder", "JPG photos")
                ));
            }
        });
    }

    fn list(&mut self, ui: &mut egui::Ui) {
        let row = ui.text_style_height(&egui::TextStyle::Body).max(18.0);
        let mut clicked = None;
        let l = self.lang;
        let hits = self
            .found
            .iter()
            .filter(|f| f.is_some_and(|n| n > 0))
            .count();
        let label = l.t("Nur mit roten Augen", "Only with red eyes");
        let text = if self.only_found {
            format!("{label} ({hits})")
        } else {
            label.to_string()
        };
        if ui.checkbox(&mut self.only_found, text).changed() {
            let ctx = ui.ctx().clone();
            self.reveal = self.selected;
            if !self.only_found {
                self.stop_analysis();
            } else {
                if !self.running {
                    self.analyse(&ctx);
                }
                self.select_first_found(&ctx);
            }
        }
        if self.analysing {
            let checked = self.found.iter().filter(|f| f.is_some()).count();
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(format!(
                    "{} {checked} / {}",
                    l.t("Prüfe", "Checking"),
                    self.found.len()
                ));
            });
        } else if self.only_found && hits == 0 && !self.running {
            ui.weak(l.t("Keine roten Augen gefunden.", "No red eyes found."));
        }
        let visible = self.visible();
        let mut area = egui::ScrollArea::vertical()
            .id_salt("images")
            .auto_shrink(false);
        if let Some(i) = self
            .reveal
            .take()
            .and_then(|r| visible.iter().position(|&i| i == r))
        {
            let pitch = row + ui.spacing().item_spacing.y;
            let middle = (ui.available_height() - pitch) / 2.0;
            area = area.vertical_scroll_offset((i as f32 * pitch - middle).max(0.0));
        }
        area.show_rows(ui, row, visible.len(), |ui, range| {
            for i in visible[range].iter().copied() {
                let (path, outcome) = &self.images[i];
                let (mark, color) = match outcome {
                    None => ("·", ui.visuals().weak_text_color()),
                    Some(Outcome::Corrected(_)) => ("✔", theme::OK),
                    Some(Outcome::NothingFound) => ("–", ui.visuals().weak_text_color()),
                    Some(Outcome::Exists) => ("=", ui.visuals().warn_fg_color),
                    Some(Outcome::Failed(_)) => ("✖", ui.visuals().error_fg_color),
                };
                let status = match outcome {
                    None => l.t("noch nicht bearbeitet", "not processed yet").into(),
                    Some(Outcome::Corrected(n)) => {
                        format!("{}: {n}", l.t("korrigierte Augen", "eyes corrected"))
                    }
                    Some(Outcome::NothingFound) => l.t("ohne Fund", "nothing found").into(),
                    Some(Outcome::Exists) => l
                        .t("im Ziel schon vorhanden", "already in the target folder")
                        .into(),
                    Some(Outcome::Failed(e)) => error_text(l, e),
                };
                ui.horizontal(|ui| {
                    ui.label(RichText::new(mark).color(color));
                    let mut name = path.display().to_string();
                    let own = self
                        .source
                        .as_ref()
                        .is_some_and(|s| self.settings.own(&s.join(path)).is_some());
                    if own {
                        name = format!("* {name}");
                    }
                    let item = egui::Button::selectable(self.selected == Some(i), name).truncate();
                    if ui.add(item).on_hover_text(status).clicked() {
                        clicked = Some(i);
                    }
                });
            }
        });
        if let Some(i) = clicked {
            let ctx = ui.ctx().clone();
            self.show_preview(&ctx, i);
        }
    }

    /// Werte nur für das gewählte Bild.
    fn image_values(&mut self, ui: &mut egui::Ui) {
        let (Some(source), Some(index)) = (&self.source, self.selected) else {
            return;
        };
        let Some((relative, _)) = self.images.get(index) else {
            return;
        };
        let path = source.join(relative);
        let options = self.settings.options_for(&path);
        let own = self.settings.own(&path).is_some();
        let l = self.lang;
        let (mut sensitivity, mut strength) = (options.sensitivity, options.strength);
        let (mut changed, mut reset) = (false, false);
        ui.add_enabled_ui(!self.running, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(l.t("Dieses Bild:", "This photo:"));
                changed = sliders(ui, l, &mut sensitivity, &mut strength);
                reset = ui
                    .add_enabled(own, egui::Button::new(l.t("Wie alle", "Same as all")))
                    .clicked();
            });
        });
        // Während des Ziehens schon anzeigen, gespeichert wird beim Loslassen.
        let values = Values {
            sensitivity,
            strength,
        };
        if reset {
            self.settings.set_own(&path, None);
        } else if (sensitivity, strength) != (options.sensitivity, options.strength) {
            self.settings.set_own(&path, Some(values));
        }
        if changed || reset {
            self.save_settings();
            let ctx = ui.ctx().clone();
            self.refresh_preview(&ctx);
        }
        if self.target_exists {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                l.t(
                    "Im Ziel gibt es dieses Bild schon. Es wird nicht überschrieben.",
                    "This photo already exists in the target folder. It will not be overwritten.",
                ),
            );
        }
    }

    fn preview(&self, ui: &mut egui::Ui) {
        let l = self.lang;
        let shown = match &self.preview {
            Some(Ok(shown)) => shown,
            Some(Err(e)) => {
                ui.colored_label(theme::ERROR, error_text(l, e));
                return;
            }
            None => {
                if self.selected.is_some() {
                    ui.spinner();
                }
                return;
            }
        };
        ui.label(match (shown.faces.len(), shown.spots.len()) {
            (0, _) => l.t("Kein Gesicht gefunden", "No face found").to_string(),
            (f, 0) => format!(
                "{}: {f} · {}",
                l.t("Gesichter", "Faces"),
                l.t("keine roten Augen gefunden", "no red eyes found")
            ),
            (f, n) => format!(
                "{}: {f} · {}: {n}",
                l.t("Gesichter", "Faces"),
                l.t("korrigierte Augen", "eyes corrected")
            ),
        });

        let crop_height = if shown.crops.is_empty() { 0.0 } else { 120.0 };
        let avail = ui.available_size();
        let cell = Vec2::new(
            (avail.x - ui.spacing().item_spacing.x) / 2.0,
            (avail.y - crop_height - 30.0).max(100.0),
        );
        ui.horizontal_top(|ui| {
            for (title, texture, mark) in [
                (l.t("Vorher", "Before"), &shown.before, true),
                (l.t("Nachher", "After"), &shown.after, false),
            ] {
                ui.vertical(|ui| {
                    ui.set_width(cell.x);
                    ui.strong(title);
                    let size = texture.size_vec2();
                    let size = size * (cell.x / size.x).min(cell.y / size.y);
                    let response = ui.add(egui::Image::new(texture).fit_to_exact_size(size));
                    if mark {
                        draw_marks(ui, response.rect, size.x / texture.size_vec2().x, shown);
                    }
                });
            }
        });

        if !shown.crops.is_empty() {
            egui::ScrollArea::horizontal().show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (before, after) in &shown.crops {
                        for t in [before, after] {
                            ui.add(egui::Image::new(t).fit_to_exact_size(Vec2::splat(100.0)));
                        }
                        ui.add_space(14.0);
                    }
                });
            });
        }
    }
}

/// Die beiden Regler. Meldet `true`, sobald eine Änderung abgeschlossen ist.
fn sliders(ui: &mut egui::Ui, l: Lang, sensitivity: &mut u8, strength: &mut u8) -> bool {
    let mut done = false;
    for (name, value, suffix) in [
        (l.t("Empfindlichkeit", "Sensitivity"), sensitivity, ""),
        (l.t("Stärke", "Strength"), strength, " %"),
    ] {
        let label = ui.label(name);
        let slider = ui
            .add(egui::Slider::new(value, 0..=100).suffix(suffix))
            .labelled_by(label.id);
        done |= slider.drag_stopped() || (slider.changed() && !slider.dragged());
    }
    done
}

/// Gesichter als Rahmen, korrigierte Augen als Kreise.
fn draw_marks(ui: &egui::Ui, rect: Rect, zoom: f32, shown: &Shown) {
    let k = shown.scale * zoom;
    let at = |x: f32, y: f32| Pos2::new(rect.min.x + x * k, rect.min.y + y * k);
    let painter = ui.painter_at(rect);
    for f in &shown.faces {
        painter.rect_stroke(
            Rect::from_min_max(at(f.x, f.y), at(f.x + f.w, f.y + f.h)),
            2.0,
            Stroke::new(1.0, Color32::from_white_alpha(160)),
            StrokeKind::Outside,
        );
    }
    for s in &shown.spots {
        painter.circle_stroke(
            at(s.x, s.y),
            (s.radius * k * 2.0).max(6.0),
            Stroke::new(2.0, Color32::from_rgb(80, 220, 255)),
        );
    }
}

fn to_color_image(img: &RgbImage) -> ColorImage {
    ColorImage::from_rgb([img.width() as usize, img.height() as usize], img.as_raw())
}

fn make_preview(detector: &Detector, path: &Path, options: Options) -> Result<Preview, Error> {
    let bytes = fs::read(path).map_err(|e| Error::new(ErrorKind::Read, e))?;
    let (original, _) = jpeg::decode(&bytes)?;
    let faces = detector.detect(&original)?;
    let mut fixed = original.clone();
    let mut spots = correct::correct_faces(&mut fixed, &faces, options.sensitivity);
    correct::apply_strength(&original, &mut fixed, options.strength);
    if options.strength == 0 {
        spots.clear();
    }

    let (w, h) = original.dimensions();
    let scale = (PREVIEW_MAX as f32 / w.max(h) as f32).min(1.0);
    let shrink = |img: &RgbImage| {
        if scale < 1.0 {
            let (nw, nh) = ((w as f32 * scale) as u32, (h as f32 * scale) as u32);
            to_color_image(&imageops::thumbnail(img, nw.max(1), nh.max(1)))
        } else {
            to_color_image(img)
        }
    };
    let crops = spots
        .iter()
        .map(|s| {
            let side = ((s.radius * 8.0) as u32).clamp(24, w.min(h).max(24));
            let x = (s.x as u32)
                .saturating_sub(side / 2)
                .min(w.saturating_sub(side));
            let y = (s.y as u32)
                .saturating_sub(side / 2)
                .min(h.saturating_sub(side));
            let cut = |img: &RgbImage| {
                to_color_image(&imageops::crop_imm(img, x, y, side, side).to_image())
            };
            (cut(&original), cut(&fixed))
        })
        .collect();
    Ok(Preview {
        before: shrink(&original),
        after: shrink(&fixed),
        scale,
        faces,
        spots,
        crops,
    })
}

fn upload(ctx: &egui::Context, p: Preview) -> Shown {
    let load = |name: &str, img: ColorImage| ctx.load_texture(name, img, TextureOptions::LINEAR);
    Shown {
        before: load("before", p.before),
        after: load("after", p.after),
        scale: p.scale,
        faces: p.faces,
        spots: p.spots,
        crops: p
            .crops
            .into_iter()
            .map(|(a, b)| (load("crop-before", a), load("crop-after", b)))
            .collect(),
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.receive(&ctx);
        self.arrow_keys(&ctx);

        // Ins Fenster oder aufs Programm-Icon gezogen.
        let mut dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        dropped.extend(open_files::take());
        if let Some(path) = dropped.into_iter().next()
            && !self.running
        {
            let dir = if path.is_dir() {
                Some(path)
            } else {
                path.parent().map(Path::to_path_buf)
            };
            if let Some(dir) = dir.filter(|d| d.is_dir()) {
                self.set_source(&ctx, dir);
            }
        }

        header(ui, &mut self.lang, &mut self.logo, &mut self.flags);
        if self.lang != self.settings.lang {
            self.settings.lang = self.lang;
            self.save_settings();
        }
        egui::Panel::bottom("bar")
            .frame(egui::Frame::new().fill(theme::BAR).inner_margin(10.0))
            .show(ui, |ui| self.bottom_bar(ui));
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| {
                    let l = self.lang;
                    theme::section(ui, "1", l.t("Dateien", "Files"));
                    self.files_section(ui);
                    theme::section(ui, "2", l.t("Einstellungen", "Settings"));
                    self.settings_section(ui);
                    theme::section(ui, "3", l.t("Ergebnis", "Result"));
                    self.result_section(ui);
                });
        });
    }
}
