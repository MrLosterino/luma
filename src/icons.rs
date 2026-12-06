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

fn decode(bytes: &[u8]) -> Option<ColorImage> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, img.as_raw()))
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
                    let path = file_for(&key);
                    let mut img = std::fs::read(&path).ok().and_then(|b| decode(&b));
                    if img.is_none() {
                        if let Ok(resp) = agent.get(&url).call() {
                            let mut bytes = Vec::new();
                            if std::io::Read::read_to_end(&mut resp.into_reader(), &mut bytes).is_ok() {
                                img = decode(&bytes);
                                if img.is_some() {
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
        Self { map: HashMap::new(), queue, rx }
    }

    /// Fertig geladene Bilder übernehmen (einmal pro Bild).
    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((key, img)) = self.rx.try_recv() {
            let state = match img {
                Some(img) => State::Ready(ctx.load_texture(&key, img, TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)))),
                None => State::Missing,
            };
            self.map.insert(key, state);
        }
    }

    pub fn get(&mut self, key: &str, url: Option<String>) -> Option<TextureHandle> {
        match self.map.get(key) {
            Some(State::Ready(t)) => return Some(t.clone()),
            Some(_) => return None,
            None => {}
        }
        let url = url?;
        self.map.insert(key.to_string(), State::Loading);
        self.queue.push((key.to_string(), url));
        None
    }

    pub fn pending(&self) -> usize {
        self.map.values().filter(|s| matches!(s, State::Loading)).count()
    }
}
