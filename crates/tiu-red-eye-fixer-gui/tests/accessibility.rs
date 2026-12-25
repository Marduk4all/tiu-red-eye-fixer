//! Barrierefreiheit: Jedes Bedienelement hat einen Namen für Screenreader
//! (AccessKit), geprüft in beiden Sprachen.
//! Herkunft: Framework-Vorlage aus TIU Audio Ducker (MIT OR Apache-2.0).

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use tiu_red_eye_fixer_gui::app::App;
use tiu_red_eye_fixer_gui::i18n::Lang;

#[test]
fn every_control_has_an_accessible_name() {
    for lang in [Lang::En, Lang::De] {
        let mut h = Harness::builder()
            .with_size(egui::vec2(1100.0, 900.0))
            .build_eframe(move |cc| {
                let mut app = App::new_default(cc);
                app.lang = lang;
                app
            });
        h.run_steps(2);
        for label in [
            lang.t("Quellordner wählen …", "Choose source folder …"),
            lang.t("Empfindlichkeit", "Sensitivity"),
            lang.t("Stärke", "Strength"),
            lang.t("Unterordner", "Subfolders"),
            lang.t("Rote Augen entfernen", "Remove red eyes"),
        ] {
            assert!(
                h.query_all_by_label(label).next().is_some(),
                "{lang:?}: {label} fehlt"
            );
        }
    }
}
