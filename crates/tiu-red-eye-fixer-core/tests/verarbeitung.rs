use std::fs;
use std::path::Path;
use tiu_red_eye_fixer_core::correct;

use image::{Rgb, RgbImage, codecs::jpeg::JpegEncoder};
use tiu_red_eye_fixer_core::{
    correct::correct_eye,
    detect::Detector,
    files::{self, Options, Outcome},
    jpeg,
};

const SKIN: Rgb<u8> = Rgb([215, 165, 135]);
const IRIS: Rgb<u8> = Rgb([90, 65, 45]);
const RED: Rgb<u8> = Rgb([200, 30, 40]);
const GLINT: Rgb<u8> = Rgb([255, 250, 250]);

fn disc(img: &mut RgbImage, cx: i32, cy: i32, r: i32, color: Rgb<u8>) {
    for y in cy - r..=cy + r {
        for x in cx - r..=cx + r {
            if (x - cx).pow(2) + (y - cy).pow(2) <= r * r {
                img.put_pixel(x as u32, y as u32, color);
            }
        }
    }
}

/// Auge bei (100, 100), Augenabstand 180 Pixel.
fn eye(pupil: Rgb<u8>) -> RgbImage {
    let mut img = RgbImage::from_pixel(200, 200, SKIN);
    disc(&mut img, 100, 100, 18, IRIS);
    disc(&mut img, 100, 100, 10, pupil);
    disc(&mut img, 103, 97, 2, GLINT);
    img
}

fn run(img: &mut RgbImage, sensitivity: u8) -> usize {
    let mut spots = Vec::new();
    correct_eye(img, (100.0, 100.0), 180.0, sensitivity, &mut spots);
    spots.len()
}

#[test]
fn neutralises_pupil_and_keeps_glint_iris_and_skin() {
    for sensitivity in [0, 50, 100] {
        let original = eye(RED);
        let mut img = original.clone();
        assert_eq!(run(&mut img, sensitivity), 1);
        assert_eq!(img.get_pixel(97, 103), &Rgb([27, 27, 27]));
        assert_eq!(img.get_pixel(103, 97), &GLINT);
        for (x, y, p) in img.enumerate_pixels() {
            let d = ((x as f32 - 100.0).powi(2) + (y as f32 - 100.0).powi(2)).sqrt();
            if d > 13.0 {
                assert_eq!(p, original.get_pixel(x, y), "Pixel {x},{y} geändert");
            }
        }
    }
}

#[test]
fn leaves_normal_and_brown_eyes_alone() {
    for pupil in [Rgb([20, 15, 15]), IRIS] {
        let original = eye(pupil);
        let mut img = original.clone();
        assert_eq!(run(&mut img, 100), 0);
        assert_eq!(img, original);
    }
}

#[test]
fn ignores_red_without_flash_glint() {
    let mut img = eye(RED);
    disc(&mut img, 103, 97, 2, RED);
    assert_eq!(run(&mut img, 100), 0);
}

#[test]
fn finds_pupil_touching_a_red_lid_line() {
    let mut img = eye(RED);
    for x in 40..160 {
        for y in 108..111 {
            img.put_pixel(x, y, RED);
        }
    }
    assert_eq!(run(&mut img, 50), 1);
    assert_eq!(img.get_pixel(97, 103), &Rgb([27, 27, 27]));
    assert_eq!(img.get_pixel(60, 109), &RED);
}

#[test]
fn ignores_large_red_areas() {
    let mut img = RgbImage::from_pixel(200, 200, SKIN);
    disc(&mut img, 100, 100, 70, RED);
    assert_eq!(run(&mut img, 100), 0);
}

fn jpeg_bytes(img: &RgbImage) -> Vec<u8> {
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, 90)
        .encode_image(img)
        .expect("Testbild kodieren");
    out
}

/// Fügt ein EXIF-Segment mit der Orientierung 6 (90° im Uhrzeigersinn) ein.
fn with_orientation(jpg: &[u8]) -> Vec<u8> {
    let tiff: [u8; 26] = [
        b'I', b'I', 42, 0, 8, 0, 0, 0, 1, 0, 0x12, 0x01, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0, 0,
    ];
    let mut out = jpg[..2].to_vec();
    out.extend([0xFF, 0xE1, 0, (2 + 6 + tiff.len()) as u8]);
    out.extend(b"Exif\0\0");
    out.extend(tiff);
    out.extend(&jpg[2..]);
    out
}

#[test]
fn rotates_and_resets_the_orientation() {
    let source = with_orientation(&jpeg_bytes(&RgbImage::from_pixel(40, 20, SKIN)));
    let (img, rotated) = jpeg::decode(&source).unwrap();
    assert!(rotated);
    assert_eq!(img.dimensions(), (20, 40));
    let saved = jpeg::encode(&img, &source, rotated).unwrap();
    assert!(saved.windows(6).any(|w| w == b"Exif\0\0"));
    let (again, rotated) = jpeg::decode(&saved).unwrap();
    assert!(!rotated, "Orientierung wurde nicht zurückgesetzt");
    assert_eq!(again.dimensions(), (20, 40));
}

#[test]
fn never_overwrites_and_skips_hidden_files_and_target() {
    let root = std::env::temp_dir().join(format!("rer-test-{}", std::process::id()));
    let (source, target) = (root.join("quelle"), root.join("quelle/ziel"));
    fs::create_dir_all(&target).unwrap();
    let plain = jpeg_bytes(&RgbImage::from_pixel(64, 64, SKIN));
    fs::write(source.join("a.JPG"), &plain).unwrap();
    fs::write(source.join("._a.JPG"), b"x").unwrap();
    fs::write(target.join("alt.jpg"), &plain).unwrap();
    files::check_folders(&source, &target).unwrap();
    assert!(files::check_folders(&source, &source).is_err());

    let found = files::scan(&source, Some(&target), true);
    assert_eq!(found, [std::path::PathBuf::from("a.JPG")]);

    let detector = Detector::new().unwrap();
    let options = Options {
        copy_unchanged: true,
        ..Default::default()
    };
    let process = || files::process(&detector, &source, &target, &found[0], options);
    assert_eq!(process(), Outcome::NothingFound);
    assert_eq!(fs::read(target.join("a.JPG")).unwrap(), plain);
    assert_eq!(process(), Outcome::Exists);
    assert_eq!(fs::read(source.join("a.JPG")).unwrap(), plain);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn finds_pale_purplish_red_in_a_grey_iris() {
    let mut img = RgbImage::from_pixel(200, 200, SKIN);
    disc(&mut img, 100, 100, 18, Rgb([150, 140, 145]));
    disc(&mut img, 100, 100, 10, Rgb([110, 58, 68]));
    disc(&mut img, 103, 97, 2, GLINT);
    assert_eq!(run(&mut img, 50), 1);
    assert_eq!(img.get_pixel(103, 97), &GLINT);
    let p = img.get_pixel(97, 103);
    assert!(p[0] < 65, "Pupille noch rot: {p:?}");
}

#[test]
fn strength_blends_between_original_and_correction() {
    let original = RgbImage::from_pixel(2, 1, Rgb([200, 40, 40]));
    let mut fixed = original.clone();
    fixed.put_pixel(0, 0, Rgb([40, 40, 40]));
    let mut half = fixed.clone();
    correct::apply_strength(&original, &mut half, 50);
    assert_eq!(half.get_pixel(0, 0), &Rgb([120, 40, 40]));
    assert_eq!(half.get_pixel(1, 0), &Rgb([200, 40, 40]));
    let mut none = fixed.clone();
    correct::apply_strength(&original, &mut none, 0);
    assert_eq!(none, original);
}

#[test]
fn scan_skips_earlier_output() {
    let dir = std::env::temp_dir().join(format!("rer-scan-{}", std::process::id()));
    for file in [
        "a.jpg",
        "REF/a.jpg",
        "sub/b.jpg",
        "sub/REF/b.jpg",
        "RER/alt.jpg",
    ] {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"x").unwrap();
    }
    let found = tiu_red_eye_fixer_core::files::scan(&dir, Some(&dir.join("REF")), true);
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(found, [Path::new("a.jpg"), Path::new("sub/b.jpg")]);
}

#[test]
fn glowing_dots_in_the_dark_need_both_eyes() {
    let dark = Rgb([40, 28, 28]);
    let face = tiu_red_eye_fixer_core::detect::Face {
        x: 40.0,
        y: 40.0,
        w: 200.0,
        h: 200.0,
        eyes: [(100.0, 100.0), (180.0, 100.0)],
        score: 0.9,
    };
    let mut one = RgbImage::from_pixel(280, 280, dark);
    disc(&mut one, 100, 100, 5, Rgb([180, 50, 45]));
    let mut both = one.clone();
    disc(&mut both, 180, 100, 5, Rgb([180, 50, 45]));
    assert!(correct::correct_faces(&mut one, std::slice::from_ref(&face), 50).is_empty());
    assert_eq!(correct::correct_faces(&mut both, &[face], 50).len(), 2);
    assert!(both.get_pixel(180, 100)[0] < 90);
}

#[test]
fn counting_eyes_writes_nothing_and_respects_zero_strength() {
    let dir = std::env::temp_dir().join(format!("tiu-ref-count-{}", std::process::id()));
    fs::create_dir_all(&dir).expect("Testordner");
    let file = dir.join("leer.jpg");
    fs::write(&file, jpeg_bytes(&RgbImage::from_pixel(64, 64, SKIN))).expect("Testbild");
    let detector = Detector::new().expect("Modell");
    let mut options = Options::default();
    assert_eq!(files::count_eyes(&detector, &file, options), Ok(0));
    options.strength = 0;
    assert_eq!(
        files::count_eyes(&detector, &dir.join("fehlt.jpg"), options),
        Ok(0)
    );
    assert_eq!(fs::read_dir(&dir).expect("lesen").count(), 1);
    fs::remove_dir_all(&dir).expect("aufräumen");
}

#[test]
fn a_second_detector_works_in_the_same_process() {
    let _first = Detector::new().expect("erster Detektor");
    Detector::new().expect("zweiter Detektor");
}
