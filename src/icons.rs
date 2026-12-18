//! Bilder (Champions, Items, Runen, Zauber) im Hintergrund laden und als
//! Texturen bereithalten. Einmal geladene Bilder bleiben auf der Festplatte.

use crate::settings::app_dir;
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use crate::queue::WorkQueue;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

enum State {
    Loading,
    Ready(TextureHandle),
    Missing,
}

pub struct Icons {
    /// Nach einem neuen Patch: diese Bilder beim nächsten Zeichnen im Hintergrund erneuern.
    old: std::collections::HashSet<String>,
    map: HashMap<String, State>,
    queue: Arc<WorkQueue<(String, String)>>,
    rx: Receiver<(String, Option<ColorImage>)>,
}

fn cache_dir() -> PathBuf {
    let d = app_dir().join("cache").join("icons");
    let _ = std::fs::create_dir_all(&d);
    d
}

fn file_for(key: &str) -> PathBuf {
    let safe: String = key.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '.' { c } else { '_' }).collect();
    cache_dir().join(format!("{safe}.png"))
}

/// Sehr kleine, stark weichgezeichnete Fassung eines Champion-Bilds in Blau mit den Farben des Bilds
/// (für die Farbstimmung hinter der Seite).
fn soft(bytes: &[u8]) -> Option<ColorImage> {
    let small = image::load_from_memory(bytes).ok()?.thumbnail_exact(64, 36).blur(5.0).to_rgb8();
    let mut px = Vec::with_capacity(64 * 36 * 3);
    for p in small.pixels() {
        let l = p.0.iter().map(|c| *c as f32).sum::<f32>() / 3.0;
        // gut zur Hälfte Blau nach Helligkeit, der Rest die Farben des Bilds: passt immer zu LUMA
        px.extend(p.0.iter().zip([0.35, 0.72, 1.55]).map(|(c, b)| (l * b * 0.58 + (l + (*c as f32 - l) * 1.5) * 0.42).clamp(0.0, 255.0) as u8));
    }
    Some(ColorImage::from_rgb([64, 36], &px))
}

fn decode(bytes: &[u8]) -> Option<ColorImage> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, img.as_raw()))
}

/// Liegt das Bild länger auf der Festplatte als der geladene Patch? Dann kann es sich geändert haben.
fn from_old_patch(path: &std::path::Path) -> bool {
    let at = std::fs::metadata(path).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    at.is_some_and(|d| (d.as_millis() as i64) < crate::ddragon::patch_since())
}

impl Icons {
    pub fn new(ctx: egui::Context) -> Self {
        let (tx, rx): (Sender<(String, Option<ColorImage>)>, _) = channel();
        let queue: Arc<WorkQueue<(String, String)>> = Arc::new(WorkQueue::default());
        for _ in 0..6 {
            let (q, tx, ctx) = (queue.clone(), tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                let agent = crate::lcu::web_agent();
                loop {
                    let (key, url) = q.pop();
                    // „mood_…“ ist dasselbe Bild wie „splash_…“, nur weichgezeichnet
                    let path = file_for(&key.replace("mood_", "splash_"));
                    let decode = if key.starts_with("mood_") { soft } else { decode };
                    let mut img = std::fs::read(&path).ok().and_then(|b| decode(&b));
                    if img.is_none() || (!key.starts_with("mood_") && from_old_patch(&path)) {
                        if let Ok(resp) = agent.get(&url).call() {
                            let mut bytes = Vec::new();
                            if std::io::Read::read_to_end(&mut resp.into_reader(), &mut bytes).is_ok() {
                                // klappt es nicht, bleibt das vorhandene Bild
                                if let Some(new) = decode(&bytes) {
                                    img = Some(new);
                                    let _ = std::fs::write(&path, &bytes);
                                }
                            }
                        }
                    }
                    if tx.send((key, img)).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            });
        }
        Self { old: Default::default(), map: HashMap::new(), queue, rx }
    }

    /// Fertig geladene Bilder übernehmen (einmal pro Bild).
    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((key, img)) = self.rx.try_recv() {
            let state = match img {
                Some(img) => State::Ready(ctx.load_texture(&key, img, TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)))),
                None if matches!(self.map.get(&key), Some(State::Ready(_))) => continue,
                None => State::Missing,
            };
            self.map.insert(key, state);
        }
    }

    pub fn get(&mut self, key: &str, url: Option<String>) -> Option<TextureHandle> {
        match self.map.get(key) {
            Some(State::Ready(t)) => {
                let t = t.clone();
                if let Some(url) = url.filter(|_| self.old.remove(key)) {
                    self.queue.push((key.to_string(), url));
                }
                return Some(t);
            }
            Some(_) => return None,
            None => {}
        }
        let url = url?;
        self.map.insert(key.to_string(), State::Loading);
        self.queue.push((key.to_string(), url));
        None
    }

    /// Neuer Patch: fehlende Bilder noch einmal versuchen, vorhandene erneuern (sie bleiben solange stehen).
    pub fn renew(&mut self) {
        self.map.retain(|_, s| !matches!(s, State::Missing));
        self.old = self.map.iter().filter(|(_, s)| matches!(s, State::Ready(_))).map(|(k, _)| k.clone()).collect();
    }

    pub fn pending(&self) -> usize {
        self.map.values().filter(|s| matches!(s, State::Loading)).count()
    }
}
