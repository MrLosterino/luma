//! Das LUMA-Zeichen als Pixelbild (Fenster-, Taskleisten- und Programm-Symbol):
//! ein abgerundetes Quadrat mit blau-violettem Verlauf und einem weißen
//! Lichtstern ("Luma" = Helligkeit), dazu ein kleiner Funke oben rechts.
//! Wird auch von build.rs benutzt, deshalb ohne Abhängigkeiten.

/// Farbe oben links und unten rechts des Verlaufs.
pub const GRAD_A: [f32; 3] = [88.0, 120.0, 255.0];
pub const GRAD_B: [f32; 3] = [176.0, 84.0, 246.0];

/// Liegt (x, y) (in 0..1) im Stern mit Mittelpunkt (cx, cy) und Radius r?
fn in_star(x: f32, y: f32, cx: f32, cy: f32, r: f32) -> bool {
    let dx = ((x - cx) / r).abs();
    let dy = ((y - cy) / r).abs();
    // vierzackiger, nach innen gewölbter Stern: |x|^p + |y|^p <= 1
    dx.powf(0.55) + dy.powf(0.55) <= 1.0
}

/// RGBA-Pixel des Zeichens in `size`×`size` (geglättet über 4×4 Unterabtastung).
pub fn rgba(size: u32) -> Vec<u8> {
    let n = size as f32;
    let mut out = vec![0u8; (size * size * 4) as usize];
    const SS: u32 = 4;
    let m = 0.03; // Rand
    let radius = 0.23;
    for y in 0..size {
        for x in 0..size {
            let (mut bg, mut white) = (0u32, 0u32);
            for sy in 0..SS {
                for sx in 0..SS {
                    let px = (x as f32 + (sx as f32 + 0.5) / SS as f32) / n;
                    let py = (y as f32 + (sy as f32 + 0.5) / SS as f32) / n;
                    let cx = px.clamp(m + radius, 1.0 - m - radius);
                    let cy = py.clamp(m + radius, 1.0 - m - radius);
                    let inside = (px - cx).powi(2) + (py - cy).powi(2) <= radius * radius && px >= m && py >= m && px <= 1.0 - m && py <= 1.0 - m;
                    if !inside {
                        continue;
                    }
                    bg += 1;
                    if in_star(px, py, 0.47, 0.53, 0.33) || in_star(px, py, 0.73, 0.27, 0.11) {
                        white += 1;
                    }
                }
            }
            if bg == 0 {
                continue;
            }
            let a = bg as f32 / (SS * SS) as f32;
            let w = white as f32 / bg as f32;
            let t = ((x + y) as f32 / (2.0 * n)).clamp(0.0, 1.0);
            let i = ((y * size + x) * 4) as usize;
            for c in 0..3 {
                let base = GRAD_A[c] + (GRAD_B[c] - GRAD_A[c]) * t;
                out[i + c] = (base * (1.0 - w) + 255.0 * w).round() as u8;
            }
            out[i + 3] = (a * 255.0).round() as u8;
        }
    }
    out
}
