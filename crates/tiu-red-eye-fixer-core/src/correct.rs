//! Rote Pupillen finden und entfärben. Geändert werden nur Pixel im Augenbereich.

use image::{RgbImage, imageops};

use crate::detect::Face;

/// Ein korrigierter Fleck (Mittelpunkt und Radius in Bildpixeln).
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
}

/// `sensitivity` 0..=100: höher erfasst auch blasseres Rot.
pub fn correct_faces(img: &mut RgbImage, faces: &[Face], sensitivity: u8) -> Vec<Spot> {
    let mut spots = Vec::new();
    for face in faces {
        let [a, b] = face.eyes;
        // Bei Profilaufnahmen rücken die Augen zusammen; die Gesichtsgröße stützt das Maß.
        let dist = (a.0 - b.0).hypot(a.1 - b.1).max(face.w * 0.3);
        let found = face
            .eyes
            .map(|eye| find_pupils(img, eye, dist, sensitivity));
        // Blasses Rot zählt nur, wenn auch das andere Auge etwas zeigt.
        let both = found
            .iter()
            .all(|f| !f.sure.is_empty() || !f.pale.is_empty());
        let before = spots.len();
        for f in found {
            let chosen = if f.sure.is_empty() && both {
                f.pale
            } else {
                f.sure
            };
            let chosen = chosen
                .into_iter()
                .map(|spot| deeper_neighbour(img, spot, dist).unwrap_or(spot))
                .collect();
            repaint(img, chosen, dist, &mut spots);
        }
        // Fehlt ein Auge, liegt der Augenpunkt vielleicht weit daneben
        // (geneigter Kopf, Profil, Brille).
        if spots.len() - before < 2 {
            let stray: Vec<Spot> = find_stray(img, &face.eyes, dist, &ALONE)
                .into_iter()
                .filter(|s| {
                    spots[before..]
                        .iter()
                        .all(|k| (k.x - s.x).hypot(k.y - s.y) > dist * 0.3)
                })
                .collect();
            repaint(img, stray, dist, &mut spots);
        }
        // Dunkle Aufnahmen: kleine Pupillen leuchten rot, aber ohne weißen
        // Reflex. Als Beleg müssen beide Augen so einen Punkt zeigen.
        if spots.len() == before
            && let (Some(p), Some(q)) = (find_glow(img, a, dist), find_glow(img, b, dist))
            && p.radius.max(q.radius) <= p.radius.min(q.radius) * 2.2
        {
            repaint(img, vec![p, q], dist, &mut spots);
        }
        if spots.len() - before == 1 {
            let known = spots[before];
            // Der Augenpunkt, der weiter vom Fund entfernt ist, gehört zum anderen Auge.
            let away = |e: &(f32, f32)| (e.0 - known.x).hypot(e.1 - known.y);
            let other = if away(&a) > away(&b) { a } else { b };
            let partner: Vec<Spot> = find_stray(img, &[other], dist, &PARTNER)
                .into_iter()
                .filter(|s| (known.x - s.x).hypot(known.y - s.y) > dist * 0.6)
                // Nur der Fund nächst dem Augenpunkt: ein Auge, eine Pupille.
                .min_by(|p, q| {
                    (p.x - other.0)
                        .hypot(p.y - other.1)
                        .total_cmp(&(q.x - other.0).hypot(q.y - other.1))
                })
                .into_iter()
                .collect();
            repaint(img, partner, dist, &mut spots);
        }
    }
    spots
}

/// Abstand des Rotkanals vom Mittel aus Grün und Blau.
/// Mischt Korrektur und Original: 100 lässt die Korrektur, 0 das Original.
pub fn apply_strength(original: &RgbImage, fixed: &mut RgbImage, strength: u8) {
    if strength >= 100 {
        return;
    }
    let k = strength as f32 / 100.0;
    for (new, old) in fixed.pixels_mut().zip(original.pixels()) {
        for c in 0..3 {
            let (a, b) = (old.0[c] as f32, new.0[c] as f32);
            new.0[c] = (a + (b - a) * k).round() as u8;
        }
    }
}

fn excess(p: &[u8; 3]) -> f32 {
    p[0] as f32 - (p[1] as f32 + p[2] as f32) / 2.0
}

/// Wie deutlich der Rotanteil über Grün und Blau liegt.
fn redness(p: &[u8; 3]) -> f32 {
    p[0] as f32 / ((p[1] as f32 + p[2] as f32) / 2.0).max(1.0)
}

fn is_red(p: &[u8; 3], ratio: f32) -> bool {
    p[0] >= 50 && redness(p) >= ratio && p[0] as f32 >= 1.25 * p[1].max(p[2]) as f32
}

/// Korrigiert ein einzelnes Auge. `dist` ist der Augenabstand in Pixeln.
pub fn correct_eye(
    img: &mut RgbImage,
    eye: (f32, f32),
    dist: f32,
    sensitivity: u8,
    spots: &mut Vec<Spot>,
) {
    let found = find_pupils(img, eye, dist, sensitivity);
    repaint(img, found.sure, dist, spots);
}

/// Passt an die Funde eines Auges Kreise an und entfärbt sie.
fn repaint(img: &mut RgbImage, found: Vec<Spot>, dist: f32, spots: &mut Vec<Spot>) {
    // Erst alle Kreise bestimmen, dann malen: sonst sieht der zweite das Ergebnis des ersten.
    let mut circles: Vec<(Spot, f32, f32)> = Vec::new();
    for spot in found {
        let (circle, core, body) = fit_circle(img, spot, dist);
        let overlaps = circles
            .iter()
            .any(|(c, _, _)| (c.x - circle.x).hypot(c.y - circle.y) < c.radius.max(circle.radius));
        if !overlaps {
            circles.push((circle, core, body));
        }
    }
    for (circle, core, body) in circles {
        paint(img, (circle.x, circle.y), circle.radius, core, body);
        spots.push(circle);
    }
}

/// Funde in einem Auge: eindeutige und blasse.
#[derive(Default)]
struct Found {
    sure: Vec<Spot>,
    pale: Vec<Spot>,
}

#[derive(PartialEq)]
enum Verdict {
    No,
    Pale,
    Sure,
}

/// Entscheidet, ob und wo im Auge eine Blitz-Pupille sitzt. Ändert nichts.
fn find_pupils(img: &RgbImage, eye: (f32, f32), dist: f32, sensitivity: u8) -> Found {
    let mut found = Found::default();
    let (iw, ih) = (img.width() as i64, img.height() as i64);
    let half = (dist * 0.25).ceil() as i64;
    let (cx, cy) = (eye.0.round() as i64, eye.1.round() as i64);
    let (x0, y0) = ((cx - half).max(0), (cy - half).max(0));
    let (x1, y1) = ((cx + half + 1).min(iw), (cy + half + 1).min(ih));
    if half < 2 || x1 - x0 < 3 || y1 - y0 < 3 {
        return found;
    }
    let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
    let px = |img: &RgbImage, i: usize| {
        img.get_pixel((x0 as usize + i % w) as u32, (y0 as usize + i / w) as u32)
            .0
    };

    // Braune Iris liegt bei etwa 1,6; auch die höchste Stufe bleibt darüber.
    let strong = 2.4 - sensitivity.min(100) as f32 / 100.0 * 0.7;
    // Purpurrot (mehr Blau als Grün) kommt bei brauner Iris und Haut kaum vor und
    // darf deshalb blasser sein.
    let mask: Vec<bool> = (0..w * h)
        .map(|i| {
            let p = px(img, i);
            is_red(&p, strong) || (is_crimson(&p) && is_red(&p, strong - 0.6))
        })
        .collect();

    let mut mask = mask;
    for pass in 0..2 {
        // Zweiter Anlauf nur ohne Fund: dünne rote Lidränder abtrennen, die mit
        // der Pupille zu einem unförmigen Fleck zusammengewachsen sind.
        if pass == 1 {
            if !found.sure.is_empty() {
                break;
            }
            mask = open_mask(&mask, w, h, ((dist * 0.012).round() as usize).max(1));
        }
        let mut seen = vec![false; w * h];
        let max_area = std::f32::consts::PI * (dist * 0.13).powi(2);
        for start in 0..w * h {
            if !mask[start] || seen[start] {
                continue;
            }
            let mut blob = vec![start];
            seen[start] = true;
            let mut next = 0;
            while next < blob.len() {
                for n in neighbours(blob[next], w, h) {
                    if mask[n] && !seen[n] {
                        seen[n] = true;
                        blob.push(n);
                    }
                }
                next += 1;
            }

            let min_x = blob.iter().map(|i| i % w).min().unwrap_or(0);
            let max_x = blob.iter().map(|i| i % w).max().unwrap_or(0);
            let min_y = blob.iter().map(|i| i / w).min().unwrap_or(0);
            let max_y = blob.iter().map(|i| i / w).max().unwrap_or(0);
            // Flecken am Fensterrand gehören zu Haut, Brille oder Ähnlichem.
            if min_x == 0 || min_y == 0 || max_x == w - 1 || max_y == h - 1 {
                continue;
            }
            let (bw, bh) = (max_x - min_x + 1, max_y - min_y + 1);
            let filled = fill_holes(&blob, w, (min_x, min_y), (bw, bh));
            let area = filled.len() as f32;
            let aspect = bw as f32 / bh as f32;
            let mx =
                blob.iter().map(|i| (i % w) as f32).sum::<f32>() / blob.len() as f32 + x0 as f32;
            let my =
                blob.iter().map(|i| (i / w) as f32).sum::<f32>() / blob.len() as f32 + y0 as f32;
            // Die Augenpunkte des Modells liegen oft daneben; bei eindeutigem
            // Purpurrot darf die Pupille weiter entfernt sein.
            let crimson =
                blob.iter().filter(|&&i| is_crimson(&px(img, i))).count() * 3 >= blob.len() * 2;
            let reach = if crimson { 0.18 } else { 0.11 };
            // Kräftiges Rot: die Mehrheit besteht auch die normale Schwelle.
            let strict = |blob: &[usize]| {
                blob.iter()
                    .filter(|&&i| is_red(&px(img, i), strong))
                    .count()
                    * 3
                    >= blob.len() * 2
            };
            if blob.len() < 4
                || area > max_area
                || !(0.5..=2.0).contains(&aspect)
                // Lidränder und Wimpern sind länglich; blasses Rot muss rund sein.
                || (crimson && !strict(&blob) && !(0.65..=1.55).contains(&aspect))
                || area / ((bw * bh) as f32) < if crimson { 0.4 } else { 0.5 }
                || (mx - eye.0).hypot(my - eye.1) > dist * reach
            {
                continue;
            }

            let radius = (area / std::f32::consts::PI).sqrt();
            if !(dist * 0.015..=dist * 0.1).contains(&radius) {
                continue;
            }
            let verdict = looks_like_flash(
                img,
                &blob,
                (x0, y0, w, h),
                &Spot {
                    x: mx,
                    y: my,
                    radius,
                },
                if pass == 0 { 80 } else { 150 },
                // Bei blassem Rot ist der Fleck oft nur ein Teil der Pupille;
                // die Umgebung beginnt dann erst weiter außen.
                if crimson { dist * 0.075 } else { 0.0 },
                sensitivity,
            );
            let spot = Spot {
                x: mx,
                y: my,
                radius,
            };
            match verdict {
                // Weit vom Augenpunkt entfernt braucht es das zweite Auge als Beleg.
                Verdict::Sure if (mx - eye.0).hypot(my - eye.1) > dist * 0.11 => {
                    found.pale.push(spot)
                }
                Verdict::Sure => found.sure.push(spot),
                Verdict::Pale => found.pale.push(spot),
                Verdict::No => {}
            }
        }
    }
    found
}

fn is_crimson(p: &[u8; 3]) -> bool {
    p[2] as f32 >= p[1] as f32 * 1.02
}

/// Anteil, um den Rot die anderen Kanäle übertrifft (0..1).
fn saturation(p: &[u8; 3]) -> f32 {
    (p[0] as f32 - p[1].max(p[2]) as f32) / (p[0] as f32).max(1.0)
}

/// Trennt Blitz-Pupillen von Haut, Brauen und brauner Iris. Die Schwellen sind an
/// echten Fotos ermittelt.
fn looks_like_flash(
    img: &RgbImage,
    blob: &[usize],
    (x0, y0, w, h): (i64, i64, usize, usize),
    &Spot {
        x: mx,
        y: my,
        radius,
    }: &Spot,
    min_glint: u8,
    min_inner: f32,
    sensitivity: u8,
) -> Verdict {
    let s = sensitivity.min(100) as f32;
    let px = |i: usize| {
        img.get_pixel((x0 as usize + i % w) as u32, (y0 as usize + i / w) as u32)
            .0
    };
    let median = |mut v: Vec<f32>| {
        v.sort_by(f32::total_cmp);
        v.get(v.len() / 2).copied().unwrap_or(0.0)
    };

    let mut ring = Vec::new();
    let mut glint = 0u8;
    for i in 0..w * h {
        let x = (x0 as usize + i % w) as f32;
        let y = (y0 as usize + i / w) as f32;
        let d = (x - mx).hypot(y - my);
        let p = px(i);
        // Bei Purpurrot muss der Reflex wirklich im Fleck oder dicht daneben liegen.
        let near = if min_inner > 0.0 {
            (radius * 1.1).max(min_inner * 0.8)
        } else {
            radius * 1.6
        };
        if d <= near {
            glint = glint.max(p[1].min(p[2]));
        }
        let inner = (radius * 1.5).max(min_inner);
        if d > inner && d <= inner * 1.85 {
            ring.push(saturation(&p));
        }
    }
    // Der Blitz hinterlässt immer einen hellen Reflex.
    if glint < min_glint {
        return Verdict::No;
    }
    // Die Pupille ist deutlich röter als ihre Umgebung.
    let core = median(blob.iter().map(|&i| saturation(&px(i))).collect());
    let needed = if min_inner > 0.0 { 0.15 } else { 0.21 };
    let contrast = core - median(ring);
    if contrast < needed - s * 0.001 {
        // Purpurrot mit sehr hellem Reflex, aber wenig Abstand zur Umgebung.
        return if min_inner > 0.0 && glint >= 200 && contrast >= 0.05 {
            Verdict::Pale
        } else {
            Verdict::No
        };
    }
    // Dunkles Rot mit Gelbstich ist fast immer eine braune Iris.
    let mean = |c: usize| blob.iter().map(|&i| px(i)[c] as f32).sum::<f32>() / blob.len() as f32;
    if mean(0) >= 100.0 - s * 0.5 || (mean(2) >= mean(1) && core >= 0.5) {
        Verdict::Sure
    } else {
        Verdict::No
    }
}

/// Morphologisches Öffnen: entfernt alles, was schmaler als 2·`k`+1 Pixel ist.
fn open_mask(mask: &[bool], w: usize, h: usize, k: usize) -> Vec<bool> {
    let step = |m: &[bool]| -> Vec<bool> {
        (0..w * h)
            .map(|i| m[i] && neighbours(i, w, h).all(|n| m[n]))
            .collect()
    };
    let mut out = mask.to_vec();
    for _ in 0..k {
        out = step(&out);
    }
    for _ in 0..k {
        out = (0..w * h)
            .map(|i| out[i] || neighbours(i, w, h).any(|n| out[n]))
            .collect();
    }
    out.iter().zip(mask).map(|(&a, &b)| a && b).collect()
}

fn neighbours(i: usize, w: usize, h: usize) -> impl Iterator<Item = usize> {
    let (x, y) = ((i % w) as isize, (i / w) as isize);
    [
        (-1, -1),
        (0, -1),
        (1, -1),
        (-1, 0),
        (1, 0),
        (-1, 1),
        (0, 1),
        (1, 1),
    ]
    .into_iter()
    .filter_map(move |(dx, dy)| {
        let (nx, ny) = (x + dx, y + dy);
        (nx >= 0 && ny >= 0 && nx < w as isize && ny < h as isize)
            .then(|| ny as usize * w + nx as usize)
    })
}

/// Lichtreflexe lassen Löcher im Fleck; alles, was vom Rand des umschließenden
/// Rechtecks nicht erreichbar ist, zählt mit.
fn fill_holes(
    blob: &[usize],
    w: usize,
    (min_x, min_y): (usize, usize),
    (bw, bh): (usize, usize),
) -> Vec<usize> {
    let mut inside = vec![false; bw * bh];
    for &i in blob {
        inside[(i / w - min_y) * bw + (i % w - min_x)] = true;
    }
    let mut outside = vec![false; bw * bh];
    let mut stack: Vec<usize> = (0..bw * bh)
        .filter(|&i| {
            let (x, y) = (i % bw, i / bw);
            (x == 0 || y == 0 || x == bw - 1 || y == bh - 1) && !inside[i]
        })
        .collect();
    for &i in &stack {
        outside[i] = true;
    }
    while let Some(i) = stack.pop() {
        let (x, y) = (i % bw, i / bw);
        let next = [
            (x > 0).then(|| i - 1),
            (x + 1 < bw).then(|| i + 1),
            (y > 0).then(|| i - bw),
            (y + 1 < bh).then(|| i + bw),
        ];
        for n in next.into_iter().flatten() {
            if !inside[n] && !outside[n] {
                outside[n] = true;
                stack.push(n);
            }
        }
    }
    (0..bw * bh)
        .filter(|&i| !outside[i])
        .map(|i| (min_y + i / bw) * w + min_x + i % bw)
        .collect()
}

/// Grenzwerte der weiten Suche.
struct Stray {
    /// Mindestverhältnis Rot zu Grün/Blau.
    ratio: f32,
    /// Umkreis um den Augenpunkt, in Augenabständen.
    reach: f32,
    /// Kleinster Radius, in Augenabständen.
    min_radius: f32,
    aspect: std::ops::RangeInclusive<f32>,
    fill: f32,
    saturation: f32,
    contrast: f32,
    /// Anteil Augenweiß rundherum.
    white: f32,
}

/// Ohne weiteren Beleg.
const ALONE: Stray = Stray {
    ratio: 2.1,
    reach: 0.65,
    min_radius: 0.06,
    aspect: 0.6..=1.7,
    fill: 0.6,
    saturation: 0.52,
    contrast: 0.27,
    white: 0.045,
};

/// Das andere Auge ist sicher rot: dann darf dieses matter, verdeckt und ohne
/// Augenweiß sein.
const PARTNER: Stray = Stray {
    ratio: 1.8,
    reach: 0.4,
    min_radius: 0.05,
    aspect: 0.5..=2.4,
    fill: 0.45,
    saturation: 0.44,
    contrast: 0.12,
    white: 0.0,
};

/// Weite Suche rund um die Augenpunkte, dafür streng: sattes, rundliches Rot
/// mit Augenweiß direkt daneben. Ein Blitzreflex ist hier nicht nötig.
fn find_stray(img: &RgbImage, eyes: &[(f32, f32)], dist: f32, limits: &Stray) -> Vec<Spot> {
    let reach = dist * limits.reach;
    let mut spots: Vec<Spot> = Vec::new();
    if dist < 30.0 {
        return spots;
    }
    for &eye in eyes {
        let x0 = (eye.0 - reach).max(0.0) as u32;
        let y0 = (eye.1 - reach).max(0.0) as u32;
        let x1 = ((eye.0 + reach) as u32).min(img.width());
        let y1 = ((eye.1 + reach) as u32).min(img.height());
        if x1 <= x0 + 8 || y1 <= y0 + 8 {
            continue;
        }
        let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
        let px = |i: usize| img.get_pixel(x0 + (i % w) as u32, y0 + (i / w) as u32).0;
        let mask: Vec<bool> = (0..w * h).map(|i| is_red(&px(i), limits.ratio)).collect();
        let mut seen = vec![false; w * h];
        for start in 0..w * h {
            if !mask[start] || seen[start] {
                continue;
            }
            let mut blob = vec![start];
            seen[start] = true;
            let mut next = 0;
            while next < blob.len() {
                for n in neighbours(blob[next], w, h) {
                    if mask[n] && !seen[n] {
                        seen[n] = true;
                        blob.push(n);
                    }
                }
                next += 1;
            }
            let min_x = blob.iter().map(|i| i % w).min().unwrap_or(0);
            let max_x = blob.iter().map(|i| i % w).max().unwrap_or(0);
            let min_y = blob.iter().map(|i| i / w).min().unwrap_or(0);
            let max_y = blob.iter().map(|i| i / w).max().unwrap_or(0);
            if min_x == 0 || min_y == 0 || max_x == w - 1 || max_y == h - 1 {
                continue;
            }
            let (bw, bh) = (max_x - min_x + 1, max_y - min_y + 1);
            let area = fill_holes(&blob, w, (min_x, min_y), (bw, bh)).len() as f32;
            let radius = (area / std::f32::consts::PI).sqrt();
            let n = blob.len() as f32;
            let mx = blob.iter().map(|i| (i % w) as f32).sum::<f32>() / n + x0 as f32;
            let my = blob.iter().map(|i| (i / w) as f32).sum::<f32>() / n + y0 as f32;
            let core = blob.iter().map(|&i| saturation(&px(i))).sum::<f32>() / n;
            if !(dist * limits.min_radius..=dist * 0.13).contains(&radius)
                || !limits.aspect.contains(&(bw as f32 / bh as f32))
                || area / ((bw * bh) as f32) < limits.fill
                || core < limits.saturation
            {
                continue;
            }
            let (mut ring, mut total, mut white) = (0.0, 0.0, 0usize);
            for i in 0..w * h {
                let x = x0 as f32 + (i % w) as f32;
                let y = y0 as f32 + (i / w) as f32;
                let d = (x - mx).hypot(y - my);
                if d > radius * 1.3 && d <= radius * 2.3 {
                    let p = px(i);
                    ring += saturation(&p);
                    total += 1.0;
                    if p[1].min(p[2]) >= 100 && saturation(&p) < 0.2 {
                        white += 1;
                    }
                }
            }
            let contrast = core - ring / f32::max(total, 1.0);
            if contrast >= limits.contrast
                && white as f32 >= total * limits.white
                && spots
                    .iter()
                    .all(|k| (k.x - mx).hypot(k.y - my) > dist * 0.2)
            {
                spots.push(Spot {
                    x: mx,
                    y: my,
                    radius,
                });
            }
        }
    }
    spots
}

/// Wie weit Grün hinter Rot zurückbleibt (0..1). Anders als [`saturation`] bleibt
/// auch purpurrotes Pupillenlicht mit viel Blau hoch.
fn depth(p: &[u8; 3]) -> f32 {
    (p[0] as f32 - p[1] as f32) / (p[0] as f32).max(1.0)
}

/// Ein blassrosa Fund direkt neben einem satt roten Feld ist ein Glanzpunkt
/// oder der Augenwinkel; die Pupille ist dann das Feld daneben.
fn deeper_neighbour(img: &RgbImage, found: Spot, dist: f32) -> Option<Spot> {
    let reach = dist * 0.22;
    let x0 = (found.x - reach).max(0.0) as u32;
    let y0 = (found.y - reach).max(0.0) as u32;
    let x1 = ((found.x + reach) as u32).min(img.width());
    let y1 = ((found.y + reach) as u32).min(img.height());
    if dist < 30.0 || x1 <= x0 + 8 || y1 <= y0 + 8 {
        return None;
    }
    let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
    let px = |i: usize| img.get_pixel(x0 + (i % w) as u32, y0 + (i / w) as u32).0;
    let distance = |i: usize| {
        (x0 as f32 + (i % w) as f32 - found.x).hypot(y0 as f32 + (i / w) as f32 - found.y)
    };
    let mut own: Vec<f32> = (0..w * h)
        .filter(|&i| distance(i) <= found.radius)
        .map(|i| depth(&px(i)))
        .collect();
    own.sort_by(f32::total_cmp);
    let own = *own.get(own.len() / 2)?;
    // Kräftig rote Funde bleiben, wie sie sind.
    if own >= 0.5 {
        return None;
    }
    let mask: Vec<bool> = (0..w * h).map(|i| is_red(&px(i), 2.0)).collect();
    let mask = open_mask(&mask, w, h, 1);
    let mut seen = vec![false; w * h];
    let mut best: Option<Spot> = None;
    for start in 0..w * h {
        if !mask[start] || seen[start] {
            continue;
        }
        let mut blob = vec![start];
        seen[start] = true;
        let mut next = 0;
        while next < blob.len() {
            for n in neighbours(blob[next], w, h) {
                if mask[n] && !seen[n] {
                    seen[n] = true;
                    blob.push(n);
                }
            }
            next += 1;
        }
        let min_x = blob.iter().map(|i| i % w).min().unwrap_or(0);
        let max_x = blob.iter().map(|i| i % w).max().unwrap_or(0);
        let min_y = blob.iter().map(|i| i / w).min().unwrap_or(0);
        let max_y = blob.iter().map(|i| i / w).max().unwrap_or(0);
        let (bw, bh) = (max_x - min_x + 1, max_y - min_y + 1);
        let area = fill_holes(&blob, w, (min_x, min_y), (bw, bh)).len() as f32;
        let radius = (area / std::f32::consts::PI).sqrt();
        let n = blob.len() as f32;
        let mx = blob.iter().map(|i| (i % w) as f32).sum::<f32>() / n + x0 as f32;
        let my = blob.iter().map(|i| (i / w) as f32).sum::<f32>() / n + y0 as f32;
        let apart = (mx - found.x).hypot(my - found.y);
        let core = blob.iter().map(|&i| depth(&px(i))).sum::<f32>() / n;
        if !(dist * 0.035..=dist * 0.11).contains(&radius)
            || !(0.5..=2.0).contains(&(bw as f32 / bh as f32))
            || area / ((bw * bh) as f32) < 0.5
            || !(dist * 0.07..=dist * 0.2).contains(&apart)
            || core < (own + 0.2).max(0.62)
        {
            continue;
        }
        if best.is_none_or(|b| radius > b.radius) {
            best = Some(Spot {
                x: mx,
                y: my,
                radius,
            });
        }
    }
    best
}

/// Rundlicher, satt roter Punkt, dessen Umgebung deutlich dunkler ist.
fn find_glow(img: &RgbImage, eye: (f32, f32), dist: f32) -> Option<Spot> {
    let half = dist * 0.35;
    let x0 = (eye.0 - half).max(0.0) as u32;
    let y0 = (eye.1 - half).max(0.0) as u32;
    let x1 = ((eye.0 + half) as u32).min(img.width());
    let y1 = ((eye.1 + half) as u32).min(img.height());
    if dist < 30.0 || x1 <= x0 + 8 || y1 <= y0 + 8 {
        return None;
    }
    let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
    let px = |i: usize| img.get_pixel(x0 + (i % w) as u32, y0 + (i / w) as u32).0;
    let mask: Vec<bool> = (0..w * h)
        .map(|i| px(i)[0] >= 80 && is_red(&px(i), 2.0))
        .collect();
    let mut seen = vec![false; w * h];
    let mut best: Option<(f32, Spot)> = None;
    for start in 0..w * h {
        if !mask[start] || seen[start] {
            continue;
        }
        let mut blob = vec![start];
        seen[start] = true;
        let mut next = 0;
        while next < blob.len() {
            for n in neighbours(blob[next], w, h) {
                if mask[n] && !seen[n] {
                    seen[n] = true;
                    blob.push(n);
                }
            }
            next += 1;
        }
        let min_x = blob.iter().map(|i| i % w).min().unwrap_or(0);
        let max_x = blob.iter().map(|i| i % w).max().unwrap_or(0);
        let min_y = blob.iter().map(|i| i / w).min().unwrap_or(0);
        let max_y = blob.iter().map(|i| i / w).max().unwrap_or(0);
        if min_x == 0 || min_y == 0 || max_x == w - 1 || max_y == h - 1 {
            continue;
        }
        let (bw, bh) = (max_x - min_x + 1, max_y - min_y + 1);
        let area = fill_holes(&blob, w, (min_x, min_y), (bw, bh)).len() as f32;
        let radius = (area / std::f32::consts::PI).sqrt();
        let n = blob.len() as f32;
        let mx = blob.iter().map(|i| (i % w) as f32).sum::<f32>() / n + x0 as f32;
        let my = blob.iter().map(|i| (i / w) as f32).sum::<f32>() / n + y0 as f32;
        let off = (mx - eye.0).hypot(my - eye.1);
        let core = blob.iter().map(|&i| saturation(&px(i))).sum::<f32>() / n;
        if blob.len() < 8
            || off > dist * 0.22
            || !(dist * 0.025..=dist * 0.12).contains(&radius)
            || !(0.6..=1.6).contains(&(bw as f32 / bh as f32))
            || area / ((bw * bh) as f32) < 0.6
            || core < 0.55
        {
            continue;
        }
        let mut ring: Vec<u8> = (0..w * h)
            .filter(|&i| {
                let d = (x0 as f32 + (i % w) as f32 - mx).hypot(y0 as f32 + (i / w) as f32 - my);
                d > radius * 1.5 && d <= radius * 2.5
            })
            .map(|i| px(i)[0])
            .collect();
        if ring.is_empty() {
            continue;
        }
        ring.sort_unstable();
        let around = ring[ring.len() / 2] as f32;
        let red = blob.iter().map(|&i| px(i)[0] as f32).sum::<f32>() / n;
        // Nur bei dunkler Umgebung; in hellen Bildern gilt der Blitzreflex.
        if around > 85.0 || around > red * 0.6 {
            continue;
        }
        if best.as_ref().is_none_or(|(d, _)| off < *d) {
            let spot = Spot {
                x: mx,
                y: my,
                radius,
            };
            best = Some((off, spot));
        }
    }
    best.map(|(_, spot)| spot)
}

/// Rotanteil über dem Mittel aus Grün und Blau; erfasst auch purpurne Pupillen.
fn glow(p: &[u8; 3]) -> f32 {
    excess(p).max(0.0) / (p[0] as f32).max(60.0)
}

fn smoothstep(low: f32, high: f32, v: f32) -> f32 {
    let t = ((v - low) / (high - low).max(1e-3)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Passt an den gefundenen Fleck die ganze Pupillenscheibe an. Liefert den Kreis
/// sowie typische Röte und Helligkeit (Grün/Blau) seines Kerns.
fn fit_circle(img: &RgbImage, seed: Spot, dist: f32) -> (Spot, f32, f32) {
    let r0 = seed.radius.max(dist * 0.042).max(2.0);
    let reach = (r0 * 3.5).ceil();
    let x0 = (seed.x - reach).floor().max(0.0) as u32;
    let y0 = (seed.y - reach).floor().max(0.0) as u32;
    let x1 = ((seed.x + reach).ceil() as u32).min(img.width() - 1);
    let y1 = ((seed.y + reach).ceil() as u32).min(img.height() - 1);
    // Große Pupillen auf höchstens rund 10 Pixel Radius verkleinert suchen.
    let scale = (10.0 / r0).min(1.0);
    let crop = imageops::crop_imm(img, x0, y0, x1 - x0 + 1, y1 - y0 + 1).to_image();
    let small = if scale < 1.0 {
        let w = ((crop.width() as f32 * scale) as u32).max(1);
        let h = ((crop.height() as f32 * scale) as u32).max(1);
        imageops::thumbnail(&crop, w, h)
    } else {
        crop
    };
    let (w, h) = (small.width() as i64, small.height() as i64);
    let (sx, sy) = ((seed.x - x0 as f32) * scale, (seed.y - y0 as f32) * scale);
    let r0s = r0 * scale;

    let mut core: Vec<f32> = small
        .enumerate_pixels()
        .filter(|(x, y, p)| {
            (*x as f32 - sx).hypot(*y as f32 - sy) <= r0s * 0.8 && p[1].min(p[2]) < 150
        })
        .map(|(_, _, p)| glow(&p.0))
        .collect();
    core.sort_by(f32::total_cmp);
    let core = core.get(core.len() / 2).copied().unwrap_or(0.5).max(0.2);

    let mut body: Vec<u8> = small
        .enumerate_pixels()
        .filter(|(x, y, p)| {
            (*x as f32 - sx).hypot(*y as f32 - sy) <= r0s * 0.8 && p[1].min(p[2]) < 150
        })
        .map(|(_, _, p)| p[1].min(p[2]))
        .collect();
    body.sort_unstable();
    let body = body.get(body.len() / 2).copied().unwrap_or(40) as f32;

    // Wert eines Pixels: 1 = so rot wie der Kern, 0 = höchstens halb so rot.
    // Der Blitzreflex zählt nicht mit.
    let value = |x: i64, y: i64| -> Option<f32> {
        let p = small.get_pixel(x as u32, y as u32).0;
        (p[1].min(p[2]) < 150).then(|| smoothstep(core * 0.45, core * 0.75, glow(&p)))
    };
    let mean = |cx: f32, cy: f32, from: f32, to: f32| -> f32 {
        let (mut sum, mut n) = (0.0, 0.0);
        for y in ((cy - to).floor() as i64).max(0)..=((cy + to).ceil() as i64).min(h - 1) {
            for x in ((cx - to).floor() as i64).max(0)..=((cx + to).ceil() as i64).min(w - 1) {
                let d = (x as f32 - cx).hypot(y as f32 - cy);
                if d >= from
                    && d <= to
                    && let Some(v) = value(x, y)
                {
                    sum += v;
                    n += 1.0;
                }
            }
        }
        sum / f32::max(n, 1.0)
    };

    let mut best = (f32::MIN, sx, sy, r0s);
    let step = (r0s / 8.0).max(0.5);
    let steps = (r0s * 0.8 / step).round() as i32;
    for iy in -steps..=steps {
        for ix in -steps..=steps {
            let (cx, cy) = (sx + ix as f32 * step, sy + iy as f32 * step);
            let mut r = r0s * 0.8;
            while r <= r0s * 1.5 {
                // Gut gefüllt, außen wenig Rot, und im Zweifel größer.
                let inside = mean(cx, cy, 0.0, r) - 0.6;
                let score = (inside - mean(cx, cy, r * 1.15, r * 1.6) * 0.3) * r * r;
                if score > best.0 {
                    best = (score, cx, cy, r);
                }
                r += step;
            }
        }
    }
    let (_, cx, cy, r) = best;
    let spot = Spot {
        x: x0 as f32 + cx / scale,
        y: y0 as f32 + cy / scale,
        radius: (r / scale).min(dist * 0.13),
    };
    (spot, core, body)
}

/// Entfärbt die Pupille: weicher Kreis, gewichtet mit der Röte, damit Iris,
/// Lid und Reflex stehen bleiben.
fn paint(img: &mut RgbImage, (cx, cy): (f32, f32), radius: f32, core: f32, body: f32) {
    let outer = radius * 1.25 + 1.0;
    let x0 = (cx - outer).floor().max(0.0) as u32;
    let y0 = (cy - outer).floor().max(0.0) as u32;
    let x1 = ((cx + outer).ceil() as u32).min(img.width() - 1);
    let y1 = ((cy + outer).ceil() as u32).min(img.height() - 1);
    let (w, h) = ((x1 - x0 + 1) as usize, (y1 - y0 + 1) as usize);

    let mut alpha = vec![0f32; w * h];
    for (i, a) in alpha.iter_mut().enumerate() {
        let (x, y) = (x0 + (i % w) as u32, y0 + (i / w) as u32);
        let d = (x as f32 - cx).hypot(y as f32 - cy);
        let p = img.get_pixel(x, y).0;
        let q = glow(&p);
        let shape = 1.0 - smoothstep(radius, outer, d);
        // Innen genügt schwaches Rot (Saum um den Reflex), außen nur kräftiges.
        let edge = smoothstep(radius * 0.75, radius * 1.15, d);
        let low = 0.06 + edge * (core * 0.6 - 0.06).max(0.0);
        // Deutlich hellere Pixel als die Pupille sind Haut oder Lid.
        let limit = body * 1.4 + 20.0;
        let skin = smoothstep(limit, limit + 25.0, p[1].min(p[2]) as f32)
            * smoothstep(radius * 0.4, radius * 0.7, d);
        *a = shape * smoothstep(low, low + 0.15, q) * (1.0 - skin);
    }

    // Einmal glätten, damit keine harten Pixelkanten bleiben.
    let smooth: Vec<f32> = (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let (mut sum, mut n) = (0.0, 0.0);
            for yy in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                for xx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                    sum += alpha[yy * w + xx];
                    n += 1.0;
                }
            }
            sum / n
        })
        .collect();

    for (i, &a) in smooth.iter().enumerate() {
        let p = img.get_pixel_mut(x0 + (i % w) as u32, y0 + (i / w) as u32);
        // Neutrale Reflexe bleiben unberührt.
        if a <= 0.0 || excess(&p.0) <= 12.0 {
            continue;
        }
        let neutral = p[0].min(p[1]).min(p[2]) as f32 * 0.9;
        for c in p.0.iter_mut() {
            *c = (*c as f32 + (neutral - *c as f32) * a).round() as u8;
        }
    }
}
