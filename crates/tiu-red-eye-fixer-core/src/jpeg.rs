//! JPG laden (nach EXIF-Orientierung gedreht) und mit den Metadaten speichern.

use std::io::Cursor;

use image::{
    DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbImage, codecs::jpeg::JpegEncoder,
    metadata::Orientation,
};
use img_parts::{Bytes, jpeg::Jpeg};

use crate::{Error, ErrorKind, Result};

fn broken(e: impl std::fmt::Display) -> Error {
    Error::new(ErrorKind::Jpeg, e)
}

const QUALITY: u8 = 95;

/// Liefert das aufrecht gedrehte Bild und ob dafür gedreht wurde.
pub fn decode(bytes: &[u8]) -> Result<(RgbImage, bool)> {
    let reader = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Jpeg);
    let mut decoder = reader.into_decoder().map_err(broken)?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(decoder).map_err(broken)?;
    img.apply_orientation(orientation);
    Ok((img.into_rgb8(), orientation != Orientation::NoTransforms))
}

/// Kodiert neu und übernimmt EXIF, Farbprofil, XMP, IPTC und Kommentar des Originals.
pub fn encode(img: &RgbImage, original: &[u8], rotated: bool) -> Result<Vec<u8>> {
    let mut plain = Vec::new();
    JpegEncoder::new_with_quality(&mut plain, QUALITY)
        .encode_image(img)
        .map_err(broken)?;
    let mut out = Jpeg::from_bytes(Bytes::from(plain)).map_err(broken)?;
    let source = Jpeg::from_bytes(Bytes::copy_from_slice(original)).map_err(broken)?;

    let mut at = 1; // hinter APP0 (JFIF)
    for segment in source.segments() {
        let marker = segment.marker();
        let data = segment.contents();
        let keep = match marker {
            0xE1 | 0xED | 0xFE => true,
            // Nur ein RGB-Farbprofil passt zum neu kodierten Bild.
            0xE2 => data.starts_with(b"ICC_PROFILE\0") && rgb_profile(data),
            _ => false,
        };
        if !keep {
            continue;
        }
        let mut copy = segment.clone();
        if marker == 0xE1 {
            let mut data = data.to_vec();
            if data.starts_with(b"Exif\0\0") {
                patch_exif(&mut data[6..], rotated.then(|| img.dimensions()));
            } else if rotated {
                patch_xmp(&mut data);
            }
            copy = img_parts::jpeg::JpegSegment::new_with_contents(marker, Bytes::from(data));
        }
        let at_now = at.min(out.segments().len());
        out.segments_mut().insert(at_now, copy);
        at += 1;
    }
    Ok(out.encoder().bytes().to_vec())
}

fn rgb_profile(data: &[u8]) -> bool {
    // Der erste Teil beginnt mit dem Profilkopf; der Farbraum steht bei Byte 16.
    data.get(12) != Some(&1) || data.get(14 + 16..14 + 20) == Some(b"RGB ".as_slice())
}

/// Entfernt das eingebettete Vorschaubild (es zeigt noch die roten Augen) und
/// setzt nach dem Drehen Orientierung und Bildmaße.
fn patch_exif(tiff: &mut [u8], rotated: Option<(u32, u32)>) {
    let le = match tiff.get(..2) {
        Some(b"II") => true,
        Some(b"MM") => false,
        _ => return,
    };
    let u16_at = |d: &[u8], i: usize| -> Option<u16> {
        let b: [u8; 2] = d.get(i..i + 2)?.try_into().ok()?;
        Some(if le {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        })
    };
    let u32_at = |d: &[u8], i: usize| -> Option<u32> {
        let b: [u8; 4] = d.get(i..i + 4)?.try_into().ok()?;
        Some(if le {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        })
    };
    let put = |d: &mut [u8], at: usize, value: u32| {
        // Typ 3 = SHORT, 4 = LONG
        let long = u16_at(d, at + 2) == Some(4);
        let bytes: Vec<u8> = match (long, le) {
            (true, true) => value.to_le_bytes().to_vec(),
            (true, false) => value.to_be_bytes().to_vec(),
            (false, true) => (value as u16).to_le_bytes().to_vec(),
            (false, false) => (value as u16).to_be_bytes().to_vec(),
        };
        if let Some(slot) = d.get_mut(at + 8..at + 8 + bytes.len()) {
            slot.copy_from_slice(&bytes);
        }
    };
    let entries = |d: &[u8], ifd: usize| -> Vec<(u16, usize)> {
        let count = u16_at(d, ifd).unwrap_or(0) as usize;
        (0..count)
            .map(|i| ifd + 2 + i * 12)
            .filter_map(|at| Some((u16_at(d, at)?, at)))
            .collect()
    };

    let Some(ifd0) = u32_at(tiff, 4).map(|v| v as usize) else {
        return;
    };
    let Some(count) = u16_at(tiff, ifd0).map(|v| v as usize) else {
        return;
    };
    if let Some(next) = tiff.get_mut(ifd0 + 2 + count * 12..ifd0 + 6 + count * 12) {
        next.fill(0);
    }
    let Some((w, h)) = rotated else { return };
    let mut exif_ifd = None;
    for (tag, at) in entries(tiff, ifd0) {
        match tag {
            0x0112 => put(tiff, at, 1),
            0x8769 => exif_ifd = u32_at(tiff, at + 8),
            _ => {}
        }
    }
    if let Some(ifd) = exif_ifd {
        for (tag, at) in entries(tiff, ifd as usize) {
            match tag {
                0xA002 => put(tiff, at, w),
                0xA003 => put(tiff, at, h),
                _ => {}
            }
        }
    }
}

fn patch_xmp(data: &mut [u8]) {
    for key in [
        b"tiff:Orientation=\"".as_slice(),
        b"<tiff:Orientation>".as_slice(),
    ] {
        if let Some(i) = data.windows(key.len()).position(|w| w == key)
            && let Some(digit) = data.get_mut(i + key.len())
            && digit.is_ascii_digit()
        {
            *digit = b'1';
        }
    }
}
