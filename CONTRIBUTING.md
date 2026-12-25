# Contributing to TIU Red-Eye Fixer

Thanks for your interest! Bug reports, ideas, scans that compress badly, documentation fixes and code are all welcome. You can write in **English or German**.

## Ways to help

- **Report a bug:** [open an issue](https://github.com/Marduk4all/tiu-red-eye-fixer/issues/new/choose) with the bug template. Include your operating system, the version (`tiu-red-eye-fixer --version`), the profile you used and the error message.
- **A page that looks wrong after compression:** describe what you see (text missing or too thin, halos around letters, colors wrong, photo treated as text …). If you can, run `tiu-red-eye-fixer compress page.jpg --debug-dir debug/` and attach the mask and background images. **Only share documents you are allowed to share** – scans often contain personal data.
- **Questions and ideas:** use [Discussions](https://github.com/Marduk4all/tiu-red-eye-fixer/discussions).
- **Documentation:** the user guide exists in English ([docs/GUIDE.md](docs/GUIDE.md)) and German ([docs/ANLEITUNG.md](docs/ANLEITUNG.md)). Please keep both in sync.

## Development setup

You need [Rust](https://rustup.rs) (stable, edition 2024). On Linux the desktop app needs a few system packages:

```bash
sudo apt-get install -y libxkbcommon-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev
```

```bash
cargo run --release -p tiu-red-eye-fixer-gui                      # desktop app
cargo run --release -p tiu-red-eye-fixer-cli -- compress scan.jpg # command line
```

## Before you open a pull request

```bash
cargo fmt --all
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
cargo deny check
```

If your change affects compression, measure it with the evaluation tool and put the A/B table in the pull request:

```bash
cargo run --release -p tiu-red-eye-fixer-eval -- run my-scans/ -p standard -o results/before
# … change …
cargo run --release -p tiu-red-eye-fixer-eval -- run my-scans/ -p standard -o results/after
cargo run --release -p tiu-red-eye-fixer-eval -- ab results/before results/after
```

Guidelines:

- **Keep changes focused:** one topic per pull request.
- **Pure Rust, few dependencies:** no C/C++ libraries, no external programs. Codecs (CCITT G4, JBIG2, PDF writer) are written in-house on purpose. Please open an issue before adding a crate.
- **Deterministic output:** same input and settings must give a byte-identical PDF, independent of thread count (see `docs/adr/0006-determinism-rules.md`).
- **Lossless text:** no lossy symbol substitution in the text mask (the "swapped digits" problem of some JBIG2 encoders).
- **Add a test** for new behavior or a fixed bug. Codecs need round-trip tests and, where possible, a cross-check with an independent decoder.
- **New pipeline stage variants:** see [ARCHITECTURE.md](ARCHITECTURE.md) and [ALGORITHMS.md](ALGORITHMS.md) – one new file plus one line in `register()`.
- **User-facing text:** the desktop app uses `l.t("Deutsch", "English")`.
- **Screenshots:** regenerate with `cargo run --release -p tiu-red-eye-fixer-gui --example screenshots -- docs/images`.
- **Licenses:** after changing dependencies, run `scripts/licenses.sh`.

## Project layout

| Crate | Purpose |
|---|---|
| `tiu-red-eye-fixer-core` | data types, stage traits, configuration, registry, page pipeline (no I/O) |
| `tiu-red-eye-fixer-segment` | binarization, connected components, classification, foreground, inpainting |
| `tiu-red-eye-fixer-codecs` | JBIG2 generic region, CCITT G4, Flate, JPEG |
| `tiu-red-eye-fixer-io` | PNG, JPEG, TIFF and image-PDF input |
| `tiu-red-eye-fixer-pdf` | PDF writer (object streams, cross-reference streams) |
| `tiu-red-eye-fixer-engine` | profiles, file processing |
| `tiu-red-eye-fixer-cli` | command line tool `tiu-red-eye-fixer` |
| `tiu-red-eye-fixer-gui` | desktop app (egui) |
| `tiu-red-eye-fixer-eval` | quality metrics, A/B reports, regression checks (developer tool) |

Design decisions are documented in [PLAN.md](PLAN.md) (German) and `docs/adr/`.

## License of contributions

Unless you state otherwise, any contribution you submit is dual-licensed under MIT OR Apache-2.0, like the project itself, without additional terms.

## Code of conduct

Please be kind and constructive. See [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).
