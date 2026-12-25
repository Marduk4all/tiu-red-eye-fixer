#!/usr/bin/env bash
# Erzeugt THIRD_PARTY_LICENSES.txt: Modell, ONNX Runtime, eingebettete Schriften und
# Rust-Crates (cargo-about). Bei jeder Änderung der Abhängigkeiten neu ausführen.
set -euo pipefail
cd "$(dirname "$0")/.."
out=THIRD_PARTY_LICENSES.txt
section() { echo; echo "$1"; echo; cat "$2"; }
{
  echo "TIU Red-Eye Fixer – third-party licenses"
  echo "========================================"
  section "YuNet face detection model (face_detection_yunet_2023mar.onnx, OpenCV Zoo) – MIT:" licenses/YuNet-LICENSE.txt
  section "ONNX Runtime (statically linked) – MIT:" licenses/ONNXRuntime-LICENSE.txt
  section "Hack, Noto Emoji (desktop app, via egui) – SIL Open Font License 1.1:" licenses/OFL-1.1-Hack-Noto.txt
  section "Ubuntu Light (desktop app, via egui) – Ubuntu Font Licence 1.0:" licenses/Ubuntu-font-1.0.txt
  echo
  cargo about generate -m crates/tiu-red-eye-fixer-gui/Cargo.toml about.hbs
  cargo about generate -m crates/tiu-red-eye-fixer-cli/Cargo.toml about.hbs
} > "$out"
echo "geschrieben: $out ($(wc -c < "$out" | tr -d ' ') Bytes)"
