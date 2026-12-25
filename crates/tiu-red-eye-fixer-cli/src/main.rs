//! Kommandozeile: einen Ordner mit JPGs verarbeiten.

use std::path::PathBuf;

use anyhow::Result;
use clap::Parser;
use tiu_red_eye_fixer_core::{
    detect::Detector,
    files::{self, Options, Outcome},
};

/// Removes red eyes from all JPG photos in a folder. Originals are never changed.
#[derive(Parser)]
#[command(version)]
struct Args {
    /// Folder with the photos.
    source: PathBuf,
    /// Target folder [default: <SOURCE>/REF].
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// Higher values also catch paler red.
    #[arg(long, default_value_t = 50, value_parser = clap::value_parser!(u8).range(0..=100))]
    sensitivity: u8,
    /// Strength of the correction in percent.
    #[arg(long, default_value_t = 100, value_parser = clap::value_parser!(u8).range(0..=100))]
    strength: u8,
    /// Do not look into subfolders.
    #[arg(long)]
    no_subfolders: bool,
    /// Also copy photos without red eyes to the target.
    #[arg(long)]
    copy_unchanged: bool,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let target = args
        .output
        .unwrap_or_else(|| args.source.join(files::OUTPUT_DIR));
    let options = Options {
        subfolders: !args.no_subfolders,
        sensitivity: args.sensitivity,
        strength: args.strength,
        copy_unchanged: args.copy_unchanged,
    };
    files::check_folders(&args.source, &target)?;
    let detector = Detector::new()?;
    let mut failed = 0;
    for path in files::scan(&args.source, Some(&target), options.subfolders) {
        let text = match files::process(&detector, &args.source, &target, &path, options) {
            Outcome::Corrected(n) => format!("corrected ({n} eyes)"),
            Outcome::NothingFound => "nothing found".into(),
            Outcome::Exists => "already exists, skipped".into(),
            Outcome::Failed(e) => {
                failed += 1;
                format!("error: {e}")
            }
        };
        println!("{}: {text}", path.display());
    }
    if failed > 0 {
        anyhow::bail!("{failed} file(s) failed");
    }
    Ok(())
}
