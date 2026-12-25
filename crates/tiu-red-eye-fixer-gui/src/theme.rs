//! Farben und Abschnittsköpfe – gleicher Aufbau wie TIU Audio Leveler und TIU
//! Audio Ducker (eigene Projekte, MIT OR Apache-2.0), hier mit blauer Palette.

use eframe::egui::{self, Color32, CornerRadius, Stroke, Visuals};

/// Kobaltblau (Icon oben).
pub const ACCENT: Color32 = Color32::from_rgb(0x17, 0x57, 0xB8);
/// Cyan (Icon unten).
pub const ACCENT2: Color32 = Color32::from_rgb(0x0B, 0x78, 0xA8);
pub const OK: Color32 = Color32::from_rgb(0x1B, 0x8A, 0x4B);
pub const WARN: Color32 = Color32::from_rgb(0xD9, 0x8A, 0x0E);
pub const ERROR: Color32 = Color32::from_rgb(0xB3, 0x26, 0x1E);
/// Hintergrund der unteren Leiste.
pub const BAR: Color32 = Color32::from_rgb(0xE6, 0xEF, 0xFB);
/// Hintergrund des Drop-Felds.
pub const DROP: Color32 = Color32::from_rgb(0xF0, 0xF5, 0xFD);
/// Drop-Feld, während Dateien darüber gezogen werden.
pub const DROP_HOVER: Color32 = Color32::from_rgb(0xD3, 0xE3, 0xF8);

/// Palette fest anwenden: helles Thema erzwingen und die Farben für Hell
/// *und* Dunkel setzen. Nur `ctx.set_visuals(visuals())` reicht nicht – eframe
/// übernimmt beim Start die Systemvorgabe und ersetzt dann Hintergrund,
/// Auswahl und Widgets durch die egui-Standardfarben (in Test-Screenshots
/// unsichtbar, nur im echten Fenster). In `App::new`: `theme::apply(&cc.egui_ctx)`.
pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::ThemePreference::Light);
    ctx.set_visuals_of(egui::Theme::Light, visuals());
    ctx.set_visuals_of(egui::Theme::Dark, visuals());
}

pub fn visuals() -> Visuals {
    let mut v = Visuals::light();
    v.panel_fill = Color32::from_rgb(0xF7, 0xF9, 0xFC);
    v.window_fill = Color32::WHITE;
    v.faint_bg_color = Color32::from_rgb(0xED, 0xF2, 0xFA);
    v.extreme_bg_color = Color32::WHITE;
    v.hyperlink_color = ACCENT;
    v.error_fg_color = ERROR;
    v.warn_fg_color = WARN;
    v.selection.bg_fill = Color32::from_rgb(0xC3, 0xD8, 0xF5);
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    let r = CornerRadius::same(6);
    let w = &mut v.widgets;
    w.inactive.weak_bg_fill = Color32::from_rgb(0xDF, 0xE9, 0xF8);
    w.inactive.bg_fill = Color32::from_rgb(0xCC, 0xDD, 0xF3);
    w.hovered.weak_bg_fill = Color32::from_rgb(0xD2, 0xE1, 0xF6);
    w.hovered.bg_fill = Color32::from_rgb(0xB8, 0xCF, 0xEF);
    w.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
    w.active.weak_bg_fill = Color32::from_rgb(0x9D, 0xBC, 0xE8);
    w.active.bg_fill = ACCENT;
    w.active.bg_stroke = Stroke::new(1.0, ACCENT);
    for s in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        s.corner_radius = r;
    }
    v.slider_trailing_fill = true;
    v
}

/// Abschnittsüberschrift mit farbiger Nummer.
pub fn section(ui: &mut egui::Ui, nr: &str, title: &str) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        egui::Frame::new()
            .fill(ACCENT)
            .corner_radius(CornerRadius::same(11))
            .inner_margin(egui::Margin::symmetric(7, 1))
            .show(ui, |ui| {
                ui.label(egui::RichText::new(nr).strong().color(Color32::WHITE));
            });
        ui.label(egui::RichText::new(title).heading().strong().color(ACCENT));
    });
    ui.add_space(2.0);
}

/// Hauptknopf (Kobaltblau, weiße Schrift), wenn aktiv.
pub fn primary_button(text: &str, enabled: bool) -> egui::Button<'static> {
    let label = egui::RichText::new(text.to_string()).strong().size(15.0);
    let b = if enabled {
        egui::Button::new(label.color(Color32::WHITE)).fill(ACCENT)
    } else {
        egui::Button::new(label)
    };
    b.min_size([150.0, 32.0].into())
        .corner_radius(CornerRadius::same(8))
}
