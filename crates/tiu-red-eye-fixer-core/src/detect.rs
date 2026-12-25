//! Gesichtssuche mit YuNet (OpenCV Zoo, MIT-Lizenz) über ONNX Runtime.

use std::sync::{Mutex, OnceLock};

use image::{RgbImage, imageops};
use ort::{environment::Environment, session::Session, value::Tensor};

use crate::{Error, ErrorKind, Result};

fn model(e: impl std::fmt::Display) -> Error {
    Error::new(ErrorKind::Model, e)
}

const MODEL: &[u8] = include_bytes!("../../../assets/face_detection_yunet_2023mar.onnx");
/// Das Modell hat eine feste Eingabe von 640×640.
const INPUT: u32 = 640;
const SCORE_MIN: f32 = 0.7;
const NMS_IOU: f32 = 0.3;

#[derive(Clone, Debug)]
pub struct Face {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub eyes: [(f32, f32); 2],
    pub score: f32,
}

/// ONNX Runtime erlaubt nur eine Umgebung je Prozess; alle Detektoren teilen sie.
fn environment() -> Result<&'static Environment> {
    static ENVIRONMENT: OnceLock<std::result::Result<Environment, String>> = OnceLock::new();
    ENVIRONMENT
        .get_or_init(|| {
            // Alles bleibt lokal: Telemetrie der Laufzeit aus.
            ort::init()
                .with_telemetry(false)
                .build()
                .map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(model)
}

pub struct Detector {
    session: Mutex<Session>,
}

impl Detector {
    pub fn new() -> Result<Self> {
        let session = Session::builder(environment()?)
            .map_err(model)?
            .commit_from_memory(MODEL)
            .map_err(model)?;
        Ok(Self {
            session: Mutex::new(session),
        })
    }

    /// Sucht im ganzen Bild und bei großen Fotos zusätzlich in Kacheln,
    /// damit auch kleine Gesichter gefunden werden.
    pub fn detect(&self, img: &RgbImage) -> Result<Vec<Face>> {
        let (w, h) = img.dimensions();
        let mut faces = self.detect_region(img, 0, 0, w, h)?;
        let long = w.max(h);
        if long > 1280 {
            let tile = (long / 2).max(INPUT);
            for y in tile_starts(h, tile) {
                for x in tile_starts(w, tile) {
                    faces.extend(self.detect_region(
                        img,
                        x,
                        y,
                        tile.min(w - x),
                        tile.min(h - y),
                    )?);
                }
            }
        }
        Ok(nms(faces))
    }

    fn detect_region(&self, img: &RgbImage, x0: u32, y0: u32, w: u32, h: u32) -> Result<Vec<Face>> {
        let scale = (INPUT as f32 / w.max(h) as f32).min(1.0);
        let nw = ((w as f32 * scale).round() as u32).max(1);
        let nh = ((h as f32 * scale).round() as u32).max(1);
        let view = imageops::crop_imm(img, x0, y0, w, h);
        let small = if scale < 1.0 {
            imageops::thumbnail(&*view, nw, nh)
        } else {
            view.to_image()
        };

        // NCHW, BGR, Werte 0..255; der Rest bleibt schwarz.
        let n = INPUT as usize;
        let mut data = vec![0f32; 3 * n * n];
        for (x, y, p) in small.enumerate_pixels() {
            let i = y as usize * n + x as usize;
            data[i] = p[2] as f32;
            data[n * n + i] = p[1] as f32;
            data[2 * n * n + i] = p[0] as f32;
        }
        let input = Tensor::from_array(([1usize, 3, n, n], data)).map_err(model)?;

        let mut session = self.session.lock().map_err(|_| model("locked"))?;
        let out = session.run(ort::inputs![input]).map_err(model)?;
        let mut faces = Vec::new();
        for stride in [8usize, 16, 32] {
            let get = |name: &str| -> Result<&[f32]> {
                Ok(out[format!("{name}_{stride}").as_str()]
                    .try_extract_tensor::<f32>()
                    .map_err(model)?
                    .1)
            };
            let (cls, obj, bbox, kps) = (get("cls")?, get("obj")?, get("bbox")?, get("kps")?);
            let cols = n / stride;
            let s = stride as f32;
            for i in 0..cols * cols {
                let score = (cls[i].clamp(0.0, 1.0) * obj[i].clamp(0.0, 1.0)).sqrt();
                if score < SCORE_MIN {
                    continue;
                }
                let (col, row) = ((i % cols) as f32, (i / cols) as f32);
                let cx = (col + bbox[i * 4]) * s;
                let cy = (row + bbox[i * 4 + 1]) * s;
                let bw = bbox[i * 4 + 2].exp() * s;
                let bh = bbox[i * 4 + 3].exp() * s;
                let point = |k: usize| {
                    (
                        (col + kps[i * 10 + 2 * k]) * s / scale + x0 as f32,
                        (row + kps[i * 10 + 2 * k + 1]) * s / scale + y0 as f32,
                    )
                };
                faces.push(Face {
                    x: (cx - bw / 2.0) / scale + x0 as f32,
                    y: (cy - bh / 2.0) / scale + y0 as f32,
                    w: bw / scale,
                    h: bh / scale,
                    eyes: [point(0), point(1)],
                    score,
                });
            }
        }
        Ok(faces)
    }
}

fn tile_starts(len: u32, tile: u32) -> Vec<u32> {
    if len <= tile {
        return vec![0];
    }
    let step = tile * 3 / 4;
    let mut v: Vec<u32> = (0..)
        .map(|i| i * step)
        .take_while(|s| s + tile < len)
        .collect();
    v.push(len - tile);
    v
}

/// Überlappende Treffer zusammenfassen. Auch ein Teiltreffer am Kachelrand,
/// der fast ganz in einem anderen liegt, fällt weg.
fn nms(mut faces: Vec<Face>) -> Vec<Face> {
    faces.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut kept: Vec<Face> = Vec::new();
    for f in faces {
        let duplicate = kept.iter().any(|k| {
            let iw = ((f.x + f.w).min(k.x + k.w) - f.x.max(k.x)).max(0.0);
            let ih = ((f.y + f.h).min(k.y + k.h) - f.y.max(k.y)).max(0.0);
            let inter = iw * ih;
            let (a, b) = (f.w * f.h, k.w * k.h);
            inter / (a + b - inter) > NMS_IOU || inter / a.min(b) > 0.7
        });
        if !duplicate {
            kept.push(f);
        }
    }
    kept
}
