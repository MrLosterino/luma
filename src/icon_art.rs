//! Das LUMA-Zeichen als Pixelbild (Fenster-, Taskleisten- und Programm-Symbol):
//! ein flaches oranges Quadrat mit einem dunklen „L“ und einem hellen Quadrat oben rechts
//! (das Licht in „Luma“). Wird auch von build.rs und vom Installer benutzt, deshalb ohne
//! Abhängigkeiten.

/// Grundfläche, Buchstabe und Lichtpunkt (RGB) – dieselben Farben wie im Design-System.
pub const BASE: [f32; 3] = [255.0, 107.0, 26.0];
pub const INK: [f32; 3] = [23.0, 19.0, 15.0];
pub const LIGHT: [f32; 3] = [244.0, 239.0, 230.0];

/// RGBA-Pixel des Zeichens in `size`×`size` (geglättet über 4×4 Unterabtastung).
pub fn rgba(size: u32) -> Vec<u8> {
    const SS: u32 = 4;
    let n = size as f32;
    let mut out = vec![0u8; (size * size * 4) as usize];
    let (m, radius) = (0.02, 0.13); // Rand und Eckenradius
    let within = |v: f32, a: f32, b: f32| v >= a && v < b;
    for y in 0..size {
        for x in 0..size {
            let (mut hit, mut sum) = (0u32, [0.0f32; 3]);
            for sy in 0..SS {
                for sx in 0..SS {
                    let px = (x as f32 + (sx as f32 + 0.5) / SS as f32) / n;
                    let py = (y as f32 + (sy as f32 + 0.5) / SS as f32) / n;
                    if !within(px, m, 1.0 - m) || !within(py, m, 1.0 - m) {
                        continue;
                    }
                    let cx = px.clamp(m + radius, 1.0 - m - radius);
                    let cy = py.clamp(m + radius, 1.0 - m - radius);
                    if (px - cx).powi(2) + (py - cy).powi(2) > radius * radius {
                        continue;
                    }
                    hit += 1;
                    let stem = within(px, 0.25, 0.43) && within(py, 0.20, 0.80);
                    let foot = within(px, 0.25, 0.75) && within(py, 0.62, 0.80);
                    let dot = within(px, 0.57, 0.75) && within(py, 0.20, 0.38);
                    let c = if dot { LIGHT } else if stem || foot { INK } else { BASE };
                    for k in 0..3 {
                        sum[k] += c[k];
                    }
                }
            }
            if hit == 0 {
                continue;
            }
            let i = ((y * size + x) * 4) as usize;
            for k in 0..3 {
                out[i + k] = (sum[k] / hit as f32).round() as u8;
            }
            out[i + 3] = (255.0 * hit as f32 / (SS * SS) as f32).round() as u8;
        }
    }
    out
}
