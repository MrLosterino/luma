//! Die Oberfläche: dunkles Design im Stil von Blitz, Seitenleiste links,
//! Statusleiste oben, Spielerlisten mit eingebetteten Statistiken.

use crate::ddragon;
use crate::i18n::tr;
use crate::icons::Icons;
use crate::party::{self, Mate, PartyInfo};
use crate::monitor::{self, BuildState, Cmd, GameState, Shared, Slot, StatsState};
use crate::settings::Settings;
use crate::stats::{self, PlayerStats, Tone};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Rect, RichText, ScrollArea, Sense, Stroke, Ui,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// Sichtbarer Text in der eingestellten Sprache.
fn rt(t: impl AsRef<str>) -> RichText {
    RichText::new(tr(t))
}

#[path = "profile.rs"]
mod profile;
#[path = "pages.rs"]
mod pages;
#[path = "overview.rs"]
mod overview;
#[path = "champs.rs"]
mod champs;
#[path = "extras.rs"]
mod extras;
#[path = "glyphs.rs"]
pub mod glyphs;
use glyphs::Icon;

/// Das LUMA-Fenster ist gerade vorne (dann keine Windows-Meldungen).
pub static WINDOW_ACTIVE: AtomicBool = AtomicBool::new(false);

// Farben (ab 3.2.9 „Glas“: neutrales Graphit wie die dunklen Systemfarben von Apple statt
// blaustichiger Flächen, ruhigeres Indigo statt Neon-Violett, gedämpfte Signalfarben).
pub const BG: Color32 = Color32::from_rgb(0x0b, 0x0b, 0x0f);
pub const SIDEBAR: Color32 = Color32::from_rgb(0x13, 0x13, 0x18);
pub const CARD: Color32 = Color32::from_rgb(0x1c, 0x1c, 0x21);
pub const CARD2: Color32 = Color32::from_rgb(0x28, 0x28, 0x2e);
pub const BORDER: Color32 = Color32::from_rgb(0x3a, 0x3a, 0x42);
/// Haarlinie (Ränder von Karten und Kacheln) und Fläche beim Überfahren.
pub const HAIRLINE: Color32 = Color32::from_rgb(0x2e, 0x2e, 0x35);
pub const HOVER: Color32 = Color32::from_rgb(0x32, 0x32, 0x3a);
pub const TEXT: Color32 = Color32::from_rgb(0xf5, 0xf5, 0xf7);
pub const SUB: Color32 = Color32::from_rgb(0xc8, 0xc8, 0xd0);
pub const MUTED: Color32 = Color32::from_rgb(0x8e, 0x8e, 0x97);
/// LUMA-Indigo (aus dem Verlauf des Programmsymbols #5878ff → #b054f6, ruhiger).
pub const ACCENT: Color32 = Color32::from_rgb(0x6e, 0x6a, 0xf0);
/// Hellere Variante für Links und Text auf dunklem Grund.
pub const ACCENT_LIGHT: Color32 = Color32::from_rgb(0xa8, 0xa5, 0xff);
pub const TEAL: Color32 = Color32::from_rgb(0x40, 0xc8, 0xe0);
pub const WIN: Color32 = Color32::from_rgb(0x0a, 0x84, 0xff);
pub const LOSS: Color32 = Color32::from_rgb(0xff, 0x45, 0x3a);
pub const GOOD: Color32 = Color32::from_rgb(0x30, 0xd1, 0x58);
pub const GOLD: Color32 = Color32::from_rgb(0xe8, 0xc0, 0x6a);
/// Glas: Kartenfläche (durchscheinend), Rand und Lichtkante oben (geschätzt, auf Ruhe abgestimmt).
pub const GLASS_FILL: Color32 = Color32::from_rgba_premultiplied(0x1d, 0x1d, 0x22, 0xb0);
pub const GLASS_EDGE_ALPHA: u8 = 18;
pub const GLASS_LIGHT_ALPHA: u8 = 38;

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    Live,
    Search,
    Profile,
    Build,
    PickBan,
    TierList,
    Augments,
    Tft,
    News,
    Settings,
    Log,
}

#[derive(Default, Clone, Debug)]
pub struct DrawStats {
    /// Update-Karte in den Einstellungen gezeichnet
    pub update_card: bool,
    /// Zeilen der Selbstprüfung (Protokoll-Seite)
    pub self_check_rows: usize,
    pub status_bar: bool,
    pub player_rows: usize,
    pub rows_with_stats: usize,
    pub build_card: bool,
    pub detail: bool,
    pub ready_check: bool,
    /// Zeilen der Anzeigetafel eines geöffneten Spiels.
    pub scoreboard_rows: usize,
    /// Spielernamen in der Anzeigetafel, die ein Profil öffnen.
    pub player_links: usize,
    /// Profilseite gezeichnet, ihre Abschnitte, Spielkarten, Champion-Karten, LP-Diagramm.
    pub profile: bool,
    pub profile_sections: usize,
    pub match_cards: usize,
    pub pool_cards: usize,
    pub lp_chart: bool,
    /// Meta-Seiten: gezeichnet, Champions der Tier-Liste, Augment-Karten, TFT-Items, News-Blöcke, Pick-&-Ban-Listen.
    pub meta_page: bool,
    pub tier_rows: usize,
    pub augment_cards: usize,
    pub tft_items: usize,
    pub news_blocks: usize,
    pub pickban_lists: usize,
    /// Elemente, die in diesem Bild noch einblenden.
    pub animating: usize,
    /// Karte „Heute“ gezeichnet.
    pub today_card: bool,
    /// Sichtbare Einträge der Seitenleiste und wie weit sie eingeklappt ist (0..1).
    pub nav_items: usize,
    pub nav_collapsed: f32,
    /// Übersicht (Banner + Build) gezeichnet, ihre Items und Augment-Zeilen.
    pub overview: bool,
    pub overview_items: usize,
    /// Wählbare Build-Stile (Chips) und ob der Standard-Kern bei anderem Stil mit gezeigt wird.
    pub style_chips: usize,
    pub standard_row: bool,
    /// Kacheln im Bento-Raster auf „Runen & Items“.
    pub bento_tiles: usize,
    /// Champion-Seite: gezeichnet, Champion-Kacheln, Modus-Reiter, Meta-Build, Off-Meta-Builds.
    pub champ_page: bool,
    pub champ_tiles: usize,
    pub champ_modes: usize,
    pub champ_meta: bool,
    pub champ_offmeta: usize,
    /// Champion-Liste: Modus-Filter-Knöpfe, Kacheln mit Stufe, Stufen-Abschnitte (wie eine Tier-Liste).
    pub champ_pills: usize,
    /// Sortier-Knöpfe und ob die ersten Kacheln wirklich nach Stufe sortiert sind.
    pub champ_sorts: usize,
    /// Rollen-Knöpfe der Champion-Liste (nur Kluft).
    pub champ_roles: usize,
    pub champ_sorted: bool,
    /// Champion-Seite: Hinweis „Build aus anderem Modus“ gezeigt.
    pub champ_borrowed: bool,
    pub champ_tier_tags: usize,
    pub champ_tier_sections: usize,
    /// Startansicht der Suche (Suchfeld mittig), ihre Verlaufs-Chips und Spieler-Karten.
    pub search_home: bool,
    pub search_chips: usize,
    pub search_cards: usize,
    pub overview_augments: usize,
    /// Davon nur von ähnlichen Champions bekannt.
    pub similar_augments: usize,
    /// Die Übersicht kam vor der ersten Spielerzeile.
    pub overview_first: bool,
    /// Sichtbare Kurzmeldungen unten rechts.
    pub toasts: usize,
    /// Schimmernde Platzhalter (Statistik lädt).
    pub skeletons: usize,
    /// Spielerzeilen mit Party-Markierung.
    pub party_rows: usize,
    /// Karte „Letztes Spiel“ gezeichnet.
    pub last_game_card: bool,
    /// Abschnitt „Form“ (Kurve + letzte 20) gezeichnet.
    pub form_section: bool,
    /// Spielerzeilen mit „Kennst du schon“-Hinweis.
    pub known_rows: usize,
    /// Gezeichnete Symbole in der Seitenleiste (statt Emoji).
    pub nav_icons: usize,
    /// Startseite (kein Spiel): nur Status und Profilkopf.
    pub idle_profile: bool,
    /// Symbole an den Werten der Karte „Letztes Spiel“.
    pub stat_icons: usize,
}

/// Farben der Partys (Gold bleibt dir selbst vorbehalten).
const PARTY_COLORS: [Color32; 4] = [
    Color32::from_rgb(0x38, 0xbd, 0xf8),
    Color32::from_rgb(0xf4, 0x72, 0xb6),
    Color32::from_rgb(0xa3, 0xe6, 0x35),
    Color32::from_rgb(0xfb, 0x92, 0x3c),
];

fn party_color(i: usize) -> Color32 {
    PARTY_COLORS[i % PARTY_COLORS.len()]
}

/// „Duo“, „Trio“ oder „Party ×4“.
fn party_label(size: usize) -> String {
    match size {
        2 => tr("Duo"),
        3 => tr("Trio"),
        n => tr(format!("Party ×{n}")),
    }
}

/// Hinweis beim Überfahren: mit wem und woher LUMA das weiß.
fn party_tooltip(p: &PartyInfo) -> String {
    let mut t = format!("{} – {}", party_label(p.size), tr("spielt zusammen mit:"));
    for (name, how) in &p.mates {
        let why = match how {
            Mate::Lobby => tr("in deiner Lobby"),
            Mate::Games(n) => tr(format!("{n} gemeinsame Spiele im selben Team")),
            Mate::ViaParty => tr("über die Party verbunden"),
        };
        t += &format!("\n• {name} ({why})");
    }
    t += &format!("\n\n{}", tr(format!("LUMA erkennt Partys an deiner Lobby und daran, wer zuletzt mindestens {}× im selben Team war.", party::MIN_SHARED_GAMES)));
    t
}

/// Zwei verschränkte Ringe (Kettenglied) als Party-Zeichen.
fn link_icon(p: &egui::Painter, c: egui::Pos2, col: Color32) {
    let s = Stroke::new(1.4, col);
    p.circle_stroke(c - vec2(2.3, 0.0), 2.9, s);
    p.circle_stroke(c + vec2(2.3, 0.0), 2.9, s);
}

/// Kurzmeldung unten rechts: seit wann (egui-Zeit), Text, geklappt.
struct Toast {
    at: f64,
    text: String,
    ok: bool,
}

/// So lange bleibt eine Kurzmeldung stehen (Sekunden), höchstens so viele auf einmal.
const TOAST_LIFE: f64 = 4.2;
const TOAST_MAX: usize = 3;

pub struct Screenshot {
    pub path: PathBuf,
    pub ready_at: Option<Instant>,
    pub frames: u32,
    pub requested: bool,
    pub done: Arc<AtomicBool>,
}

pub struct App {
    shared: Arc<Mutex<Shared>>,
    tx: Sender<Cmd>,
    pub settings: Settings,
    icons: Icons,
    pub page: Page,
    /// Nur Selbsttest: so zeichnen, als wäre der Client in dieser Phase.
    pub test_phase: Option<String>,
    pub selected: Option<(String, String)>,
    search_text: String,
    /// Suchfeld oben in der Seitenleiste.
    focus_search: bool,
    /// Spiel, dessen Anzeigetafel aufgeklappt ist.
    pub open_game: Option<i64>,
    screenshot: Option<Screenshot>,
    started: Instant,
    pub drawn: DrawStats,
    /// Wird gesetzt, wenn der League-Client geschlossen wurde → Fenster schließen.
    close: Arc<AtomicBool>,
    /// Spiegelt die Einstellung "mit League öffnen/schließen" für den Wächter.
    auto_launch: Arc<AtomicBool>,
    /// Einblend-Animationen: erstes und letztes Mal gesehen (Sekunden, egui-Zeit).
    /// Einblend-Animationen: Startzeit (egui-Zeit) und zuletzt gezeichnet in Bild Nr.
    anim: HashMap<egui::Id, (f64, u64)>,
    /// Neue Fenstergröße und seit wann (gespeichert, wenn sie 1 s gleich bleibt).
    pending_size: Option<([f32; 2], Instant)>,
    /// Laufende Nummer des gezeichneten Bildes.
    frame: u64,
    last_page: Page,
    page_at: f64,
    last_phase: String,
    phase_at: f64,
    /// Zuletzt gezeigter Spieler im Seitenfeld (damit es beim Zuklappen nicht leer ist).
    detail_shown: Option<(String, String)>,
    /// Autostart-Eintrag vorhanden.
    autostart_on: bool,
    /// Profilseite: Reiter (0 Übersicht, 1 Champion-Pool, 2 LP-Verlauf).
    pub profile_tab: u8,
    /// Champion-Pool: Rolle (0 = alle, 1..=5 Top..Support).
    pool_role: usize,
    /// Spieler, deren ganze Spiele schon angefordert wurden.
    details_requested: HashSet<String>,
    /// Wessen Profil gerade gezeigt wird und wie viele Spiele die Liste zeigt.
    profile_for: String,
    profile_games: usize,
    /// Ausgewertete Profilzahlen; neu berechnet nur, wenn sich Spiele ändern.
    profile_cache: Option<profile::ProfileCache>,
    /// Abstand der Ortszeit zu UTC in Minuten.
    tz_offset: i32,
    /// Das LUMA-Zeichen als Bild.
    logo_tex: egui::TextureHandle,
    /// Zustand der Meta-Seiten (Tier-Liste, Augmente, TFT, News, Pick & Ban).
    pub meta: pages::MetaUi,
    /// Updates: Prüfen und Einspielen im Hintergrund.
    pub updater: crate::update::Updater,
    /// Update-Quelle beim Start schon geprüft.
    update_checked: bool,
    /// Start dieses Fensters (Unix-Sekunden): danach eingespielte Updates melden
    update_since: u64,
    /// Zuletzt nach einem Update von außen (Installer) geschaut
    update_poll: Instant,
    /// Kurzmeldungen (Runen gesetzt, Spiel angenommen …) und bis wohin das Protokoll gelesen ist.
    toasts: Vec<Toast>,
    toast_seen: Instant,
    /// Partys der Spieler im aktuellen Spiel (nach puuid), je Bild neu bestimmt.
    parties: HashMap<String, PartyInfo>,
    /// Spieler aus deinen letzten Spielen (nach puuid).
    known: HashMap<String, extras::Known>,
}

impl App {
    pub fn new(ctx: &egui::Context, shared: Arc<Mutex<Shared>>, tx: Sender<Cmd>, settings: Settings, screenshot: Option<PathBuf>) -> Self {
        setup_style(ctx);
        let settings_auto_launch = settings.auto_launch && !settings.demo;
        let shot_toasts = screenshot.is_some() && std::env::var("LUMA_SHOT_TOAST").as_deref() == Ok("1");
        Self {
            shared,
            tx,
            settings,
            icons: Icons::new(ctx.clone()),
            page: Page::Live,
            test_phase: None,
            selected: None,
            search_text: String::new(),
            focus_search: false,
            open_game: None,
            screenshot: screenshot.map(|path| Screenshot { path, ready_at: None, frames: 0, requested: false, done: Arc::new(AtomicBool::new(false)) }),
            started: Instant::now(),
            drawn: DrawStats::default(),
            close: Arc::new(AtomicBool::new(false)),
            auto_launch: Arc::new(AtomicBool::new(settings_auto_launch)),
            anim: HashMap::new(),
            pending_size: None,
            frame: 0,
            last_page: Page::Live,
            page_at: 0.0,
            last_phase: String::new(),
            phase_at: -10.0,
            detail_shown: None,
            autostart_on: autostart_present(),
            profile_tab: std::env::var("LUMA_SHOT_TAB").ok().and_then(|t| t.parse().ok()).unwrap_or(0),
            pool_role: 0,
            details_requested: HashSet::new(),
            profile_for: String::new(),
            profile_games: profile::MATCHES_STEP,
            profile_cache: None,
            tz_offset: profile::utc_offset(),
            logo_tex: ctx.load_texture("luma_logo", egui::ColorImage::from_rgba_unmultiplied([128, 128], &crate::icon_art::rgba(128)), egui::TextureOptions::LINEAR),
            meta: pages::MetaUi::default(),
            updater: crate::update::Updater::default(),
            update_checked: false,
            update_since: crate::update::now(),
            update_poll: Instant::now(),
            toasts: Vec::new(),
            parties: HashMap::new(),
            known: HashMap::new(),
            // Prüfbild mit Kurzmeldungen: auch die Meldungen von vor dem Fensterstart zeigen
            toast_seen: if shot_toasts {
                Instant::now().checked_sub(std::time::Duration::from_secs(3600)).unwrap_or_else(Instant::now)
            } else {
                Instant::now()
            },
        }
    }

    /// Update-Quelle beim Start prüfen (nicht in Testläufen); eine ins Fenster gezogene
    /// .exe als Update-Datei prüfen.
    fn update_tick(&mut self, ctx: &egui::Context) {
        if self.screenshot.is_some() || self.settings.demo {
            // Prüfbild der Update-Karte: LUMA_SHOT_UPDATE=found
            if !self.update_checked && std::env::var("LUMA_SHOT_UPDATE").as_deref() == Ok("found") {
                self.update_checked = true;
                *self.updater.status.lock().unwrap() = crate::update::Status::Found(crate::update::Candidate {
                    version: "3.3.0".into(),
                    file: PathBuf::from(r"D:\LUMA-Updates\LUMA.exe"),
                    setup: false,
                    origin: r"D:\LUMA-Updates\LUMA.exe".into(),
                });
            }
            return;
        }
        if !self.update_checked {
            self.update_checked = true;
            if self.settings.update_auto {
                let c = ctx.clone();
                self.updater.check(self.settings.update_source.clone(), move || c.request_repaint());
            }
        }
        // Hat der Installer LUMA erneuert, während dieses Fenster offen ist? Startet er das neue
        // LUMA gleich selbst, schließt sich dieses Fenster; sonst „Neu starten“ anbieten.
        if self.update_poll.elapsed() >= std::time::Duration::from_secs(2) {
            self.update_poll = Instant::now();
            if let Some(exe) = crate::update::updated_since(self.update_since) {
                let st = self.updater.get();
                if !matches!(st, crate::update::Status::Applying | crate::update::Status::Ready(..)) {
                    if crate::update::restart_requested(self.update_since) {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        return;
                    }
                    let v = crate::update::file_version(&exe).unwrap_or_default();
                    *self.updater.status.lock().unwrap() = crate::update::Status::Ready(exe, v);
                }
            }
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if let Some(p) = dropped.into_iter().find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))) {
            let c = ctx.clone();
            self.updater.check_file(p, move || c.request_repaint());
            self.page = Page::Settings;
        }
    }

    /// Hinweis oben auf jeder Seite, wenn ein Update bereitliegt oder eingespielt ist.
    fn update_banner(&mut self, ui: &mut Ui) {
        let st = self.updater.get();
        let (text, button) = match &st {
            crate::update::Status::Found(c) => (format!("Update verfügbar: LUMA {} (du hast {})", c.version, crate::VERSION), "Jetzt aktualisieren"),
            crate::update::Status::Ready(_, v) => (format!("LUMA {v} ist eingespielt."), "Neu starten"),
            _ => return,
        };
        Frame::NONE.fill(alpha(ACCENT, 34)).stroke(Stroke::new(1.0, alpha(ACCENT, 150))).corner_radius(10).inner_margin(Margin::symmetric(14, 8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(rt("⬆").size(15.0).color(ACCENT));
                ui.label(rt(text).size(13.5).color(TEXT));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(egui::Button::new(rt(button).size(13.0).strong().color(Color32::WHITE)).fill(ACCENT).corner_radius(7)).clicked() {
                        self.update_action(ui.ctx());
                    }
                });
            });
        });
        ui.add_space(10.0);
    }

    /// Knopf "Jetzt aktualisieren" / "Neu starten".
    fn update_action(&mut self, ctx: &egui::Context) {
        if self.screenshot.is_some() || self.settings.demo {
            return;
        }
        match self.updater.get() {
            crate::update::Status::Found(c) => {
                let cx = ctx.clone();
                self.updater.apply(c, move || cx.request_repaint());
            }
            crate::update::Status::Ready(exe, _) => {
                crate::update::restart(&exe);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            _ => {}
        }
    }

    /// Einstellungen → Updates.
    fn update_card(&mut self, ui: &mut Ui) -> bool {
        let mut changed = false;
        let st = self.updater.get();
        self.drawn.update_card = true;
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(rt("Updates").size(15.0).strong().color(TEXT));
            ui.label(rt(format!("Installiert: LUMA {}", crate::VERSION)).size(12.5).color(SUB));
            ui.add_space(4.0);
            ui.label(rt("Update-Quelle: leer lassen für GitHub (Standard) – oder ein Ordner (z. B. ein mit Freunden geteilter OneDrive-, Dropbox- oder Netzwerk-Ordner), eine Web-Adresse oder eine Datei.").size(11.5).color(MUTED));
            ui.horizontal(|ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut self.settings.update_source).hint_text(format!("{} {}", tr("GitHub (Standard):"), crate::update::GITHUB_REPO)).desired_width((ui.available_width() - 150.0).max(200.0)));
                if r.lost_focus() {
                    changed = true;
                }
                let busy = matches!(st, crate::update::Status::Checking | crate::update::Status::Applying);
                if ui.add_enabled(!busy, egui::Button::new(rt("Jetzt prüfen"))).clicked() {
                    changed = true;
                    let c = ui.ctx().clone();
                    self.updater.check(self.settings.update_source.clone(), move || c.request_repaint());
                }
            });
            changed |= setting_toggle(ui, "Beim Start nach Updates suchen", &mut self.settings.update_auto);
            ui.label(rt("Oder einfach eine neuere LUMA.exe oder LUMA-Setup.exe ins LUMA-Fenster ziehen.").size(11.5).color(MUTED));
            ui.add_space(6.0);
            // Zustand
            let (line, col) = match &st {
                crate::update::Status::Idle => (String::new(), MUTED),
                crate::update::Status::Checking => ("Suche nach Updates …".to_string(), SUB),
                crate::update::Status::UpToDate(v) => (format!("✓ Du hast die neueste Version (gefunden: {v})."), GOOD),
                crate::update::Status::Found(c) => (format!("Neue Version {} gefunden ({}).", c.version, if c.setup { "Installer" } else { "Programmdatei" }), ACCENT),
                crate::update::Status::Applying => ("Update wird eingespielt …".to_string(), SUB),
                crate::update::Status::Ready(_, v) => (format!("✓ LUMA {v} ist eingespielt – zum Abschließen neu starten."), GOOD),
                crate::update::Status::Failed(e) => (format!("✗ {e}"), LOSS),
                crate::update::Status::Shared(t) => (format!("✓ {t}"), GOOD),
            };
            if !line.is_empty() {
                ui.horizontal(|ui| {
                    if matches!(st, crate::update::Status::Checking | crate::update::Status::Applying) {
                        ui.add(egui::Spinner::new().size(14.0).color(ACCENT));
                    }
                    ui.label(rt(line).size(12.5).color(col));
                    let button = match st {
                        crate::update::Status::Found(_) => Some("Jetzt aktualisieren"),
                        crate::update::Status::Ready(..) => Some("Neu starten"),
                        _ => None,
                    };
                    if let Some(b) = button {
                        if ui.add(egui::Button::new(rt(b).strong().color(Color32::WHITE)).fill(ACCENT).corner_radius(7)).clicked() {
                            self.update_action(ui.ctx());
                        }
                    }
                });
            }
            // Für andere bereitstellen
            let folder = PathBuf::from(self.settings.update_source.trim().trim_matches('"'));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let can = self.settings.update_source.trim().len() > 0 && folder.is_dir();
                if ui.add_enabled(can, egui::Button::new(rt("Diese Version für andere bereitstellen"))).on_hover_text(tr("Legt dieses LUMA als LUMA.exe in den Update-Ordner. Jedes LUMA, das diesen Ordner als Update-Quelle hat, findet es dann.")).clicked() && self.screenshot.is_none() {
                    self.updater.share(folder.clone());
                }
                ui.label(rt("Andere tragen denselben Ordner als Update-Quelle ein.").size(11.5).color(MUTED));
            });
        });
        changed
    }

    /// 0 → 1, sanft auslaufend: wie weit ein Element seit seinem ersten Auftauchen
    /// eingeblendet ist (`delay` für Staffelung, `dur` Dauer in Sekunden).
    fn appear(&mut self, ui: &Ui, key: impl std::hash::Hash + std::fmt::Debug, delay: f64, dur: f64) -> f32 {
        let id = egui::Id::new(key);
        // kurz und knapp: Staffelung höchstens 0,15 s, Einblenden höchstens ~0,2 s
        let delay = (delay * 0.5).min(0.15);
        let dur = (dur * 0.6).clamp(0.08, 0.24);
        let now = ui.input(|i| i.time);
        let e = self.anim.entry(id).or_insert((now, self.frame));
        e.1 = self.frame;
        let t = ((now - e.0 - delay) / dur).clamp(0.0, 1.0) as f32;
        if t < 1.0 {
            self.drawn.animating += 1;
            ui.ctx().request_repaint();
        }
        ease_out(t)
    }

    /// Wie `appear`, aber nur in der ersten Sekunde nach dem Öffnen der Seite: was danach dazukommt
    /// (neue Daten vom Daten-Sammler), steht sofort da, damit die Seite ruhig bleibt.
    fn appear_late(&mut self, ui: &Ui, key: impl std::hash::Hash + std::fmt::Debug, delay: f64, dur: f64) -> f32 {
        let id = egui::Id::new(&key);
        let now = ui.input(|i| i.time);
        if !self.anim.contains_key(&id) && now - self.page_at > 1.0 {
            self.anim.insert(id, (now - 10.0, self.frame));
        }
        self.appear(ui, key, delay, dur)
    }

    /// Zahl, die beim Erscheinen hochzählt und Änderungen weich nachzieht.
    fn count(&mut self, ui: &Ui, key: impl std::hash::Hash + Clone + std::fmt::Debug, target: f32) -> f32 {
        let t = self.appear(ui, ("count", key.clone()), 0.05, 0.7);
        let smooth = ui.ctx().animate_value_with_time(egui::Id::new(("countv", key)), target, 0.25);
        smooth * t
    }

    pub fn close_flag(&self) -> Arc<AtomicBool> {
        self.close.clone()
    }
    pub fn auto_launch_flag(&self) -> Arc<AtomicBool> {
        self.auto_launch.clone()
    }

    fn send(&self, cmd: Cmd) {
        let _ = self.tx.send(cmd);
    }

    /// Standard-Tag aus der Region (euw1 → EUW, eun1 → EUNE, na1 → NA …).
    fn default_tag(&self) -> String {
        let r: String = self.settings.region.chars().filter(|c| c.is_alphabetic()).collect::<String>().to_uppercase();
        match r.as_str() {
            "EUN" => "EUNE".into(),
            "" => "EUW".into(),
            _ => r,
        }
    }

    /// Spieler über die Riot-ID suchen und das Ergebnis auf der Suchseite zeigen.
    pub fn start_search(&mut self, text: &str) {
        let mut q = text.trim().to_string();
        if q.is_empty() {
            return;
        }
        if !q.contains('#') {
            q = format!("{q}#{}", self.default_tag());
        }
        self.search_text = q.clone();
        self.page = Page::Search;
        self.open_game = None;
        self.remember_search(&q);
        self.send(Cmd::Search(q));
    }

    /// Profil eines bekannten Spielers öffnen (z.B. aus einer Anzeigetafel).
    fn open_player(&mut self, puuid: &str, name: &str, game: Option<i64>) {
        if puuid.is_empty() {
            if !name.is_empty() && name.contains('#') {
                self.start_search(name);
            }
            return;
        }
        self.page = Page::Search;
        self.search_text = name.to_string();
        self.open_game = game;
        if name.contains('#') {
            self.remember_search(name);
        }
        self.send(Cmd::OpenPlayer { puuid: puuid.into(), name: name.into() });
        if let Some(id) = game {
            self.send(Cmd::LoadGame(id));
        }
    }

    fn remember_search(&mut self, q: &str) {
        let list = &mut self.settings.recent_searches;
        list.retain(|x| !x.eq_ignore_ascii_case(q));
        list.insert(0, q.to_string());
        list.truncate(8);
        if self.screenshot.is_none() {
            self.settings.save();
        }
    }

    fn save_settings(&mut self) {
        // Im Prüfbild-Modus nichts dauerhaft speichern
        if self.screenshot.is_none() {
            self.settings.save();
            let on = self.settings.auto_launch && !self.settings.demo;
            if on != self.auto_launch.swap(on, Ordering::SeqCst) || !on {
                #[cfg(windows)]
                crate::autolaunch::apply(self.settings.auto_launch);
            }
            self.autostart_on = autostart_present();
        }
        self.send(Cmd::Settings(self.settings.clone()));
    }

    /// Zeichnet die ganze App (auch ohne Fenster nutzbar, für den Selbsttest).
    pub fn draw(&mut self, root: &mut Ui) {
        let ctx = root.ctx().clone();
        self.icons.poll(&ctx);
        self.drawn = DrawStats::default();
        self.update_tick(&ctx);
        let focused = ctx.input(|i| i.viewport().focused.unwrap_or(i.focused));
        WINDOW_ACTIVE.store(focused && self.screenshot.is_none(), Ordering::Relaxed);
        let mut s = self.shared.lock().unwrap().clone();
        if let Some(p) = &self.test_phase {
            s.phase = p.clone();
        }
        let now = ctx.input(|i| i.time);
        // Nur was im letzten Bild fehlte (andere Seite, zugeklappt), blendet wieder ein.
        // Nicht nach Zeit: im Ruhezustand wird selten gezeichnet, und neue Daten
        // dürfen dann nicht die ganze Seite neu einblenden.
        self.frame += 1;
        let frame = self.frame;
        self.anim.retain(|_, (_, seen)| *seen + 1 >= frame);
        if self.page != self.last_page {
            self.last_page = self.page;
            self.page_at = now;
        }
        if s.phase != self.last_phase {
            self.last_phase = s.phase.clone();
            self.phase_at = now;
            // Spiel gefunden, LUMA im Hintergrund: Taskleiste blinken lassen
            if s.phase == "ReadyCheck" && !focused && self.settings.notify_desktop && self.screenshot.is_none() {
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Critical));
            }
        }

        // Seitenleiste: aufgeklappt 224 px, eingeklappt nur Symbole (64 px)
        let c = ctx.animate_bool_with_time(egui::Id::new("nav_collapsed"), self.settings.nav_collapsed, 0.2);
        egui::Panel::left("nav")
            .exact_size(224.0 - c * 160.0)
            .resizable(false)
            .frame(Frame::NONE.fill(SIDEBAR).inner_margin(Margin::symmetric((14.0 - c * 4.0) as i8, 16)))
            .show(root, |ui| {
                // Seitenleiste als Glasfläche: ein Hauch Indigo von oben, Haarlinie rechts
                let r = ui.max_rect().expand2(vec2(14.0, 16.0));
                soft_blob(ui.painter(), r.left_top() + vec2(40.0, 10.0), 260.0, ACCENT, 16);
                ui.painter().vline(r.right() - 0.5, r.y_range(), Stroke::new(1.0, Color32::from_white_alpha(10)));
                self.sidebar(ui, &s, c)
            });

        let mut detail_open = self.selected.is_some() && self.page == Page::Live;
        if self.selected.is_some() {
            self.detail_shown = self.selected.clone();
        }
        if detail_open || self.detail_shown.is_some() {
            egui::Panel::right("detail")
                .exact_size(440.0)
                .resizable(false)
                .frame(Frame::NONE.fill(SIDEBAR).inner_margin(Margin::same(14)))
                .show_collapsible(root, &mut detail_open, |ui| {
                    let Some((puuid, name)) = self.detail_shown.clone() else { return };
                    ui.horizontal(|ui| {
                        ui.label(rt("SPIELER-STATISTIK").size(12.0).strong().color(MUTED));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.add(egui::Button::new(rt("✕").color(SUB)).frame(false)).clicked() {
                                self.selected = None;
                            }
                        });
                    });
                    ui.add_space(4.0);
                    ScrollArea::vertical().id_salt("detail_scroll").auto_shrink([false, false]).show(ui, |ui| {
                        self.player_detail(ui, &s, &puuid, &name, true);
                    });
                });
        }

        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(BG).inner_margin(Margin::symmetric(22, 16)))
            .show(root, |ui| {
                top_glow(ui);
                self.status_bar(ui, &s);
                ui.add_space(12.0);
                // Seitenwechsel: kurz einblenden und von unten hereingleiten
                let t = ease_out(((now - self.page_at) / 0.28).clamp(0.0, 1.0) as f32);
                if t < 1.0 {
                    ctx.request_repaint();
                }
                ui.multiply_opacity(t);
                ui.add_space((1.0 - t) * 18.0);
                self.update_banner(ui);
                let players = self.page == Page::Live && !(s.team.is_empty() && s.enemies.is_empty());
                self.parties = if players { party::detect(&s) } else { HashMap::new() };
                self.known = if players { extras::known_players(&s) } else { HashMap::new() };
                // „Kennst du schon“ braucht deine letzten ganzen Spiele: einmal laden
                if players {
                    if let Some(StatsState::Ready(me)) = s.stats.get(&s.me_puuid) {
                        if self.details_requested.insert(me.puuid.clone()) {
                            let ids: Vec<i64> = me.counted().take(monitor::PROFILE_DETAIL_GAMES).map(|g| g.game_id).collect();
                            if !ids.is_empty() {
                                self.send(Cmd::LoadGames(ids));
                            }
                        }
                    }
                }
                let mut area = ScrollArea::vertical().id_salt("main_scroll").auto_shrink([false, false]);
                // Prüfbild der Spielerliste: LUMA_SHOT_PLAYERS=<Pixel> scrollt so weit nach unten
                if let Some(y) = self.screenshot.as_ref().and_then(|_| std::env::var("LUMA_SHOT_PLAYERS").ok()).and_then(|v| v.parse::<f32>().ok()) {
                    area = area.vertical_scroll_offset(y);
                }
                area.show(ui, |ui| match self.page {
                    Page::Live => self.page_live(ui, &s),
                    Page::Search => self.page_search(ui, &s),
                    Page::Profile => self.page_profile(ui, &s),
                    Page::Build => self.page_build(ui, &s),
                    Page::PickBan => self.page_pickban(ui, &s),
                    Page::TierList => self.page_tierlist(ui, &s),
                    Page::Augments => self.page_augments(ui, &s),
                    Page::Tft => self.page_tft(ui),
                    Page::News => self.page_news(ui),
                    Page::Settings => self.page_settings(ui),
                    Page::Log => self.page_log(ui, &s),
                });
            });

        self.draw_toasts(&ctx, &s, now);
        self.screenshot_step(&ctx, &s);
        if self.close.load(Ordering::SeqCst) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// Neue Erfolgs- und Fehlermeldungen aus dem Protokoll als kleine Karten unten rechts:
    /// gleiten von rechts herein und blenden nach gut 4 s aus.
    fn draw_toasts(&mut self, ctx: &egui::Context, s: &Shared, now: f64) {
        let shot = self.screenshot.is_some();
        let shot_toasts = shot && std::env::var("LUMA_SHOT_TOAST").as_deref() == Ok("1");
        let newest = s.log.front().map(|e| e.0);
        let fresh: Vec<(String, bool)> = s
            .log
            .iter()
            .take_while(|(at, _)| *at > self.toast_seen)
            .filter_map(|(_, m)| {
                if let Some(r) = m.strip_prefix("✓ ") {
                    Some((r.to_string(), true))
                } else if let Some(r) = m.strip_prefix("✗ ") {
                    Some((r.to_string(), false))
                } else if m == "Spiel automatisch angenommen." {
                    Some((m.clone(), true))
                } else {
                    None
                }
            })
            .collect();
        if let Some(n) = newest {
            self.toast_seen = self.toast_seen.max(n);
        }
        // Prüfbild: das Demo-Spiel läuft dort schon, die Meldungen aus der Champion-Auswahl
        // fehlen also – zwei Beispiele zeigen, wie sie aussehen.
        let fresh = if shot_toasts && fresh.is_empty() && self.toasts.is_empty() && self.frame <= 2 {
            vec![("Item-Set „LUMA Lux“ gesetzt.".to_string(), true), ("Zauber gesetzt: Blitz + Zünden".to_string(), true)]
        } else {
            fresh
        };
        if !shot || shot_toasts {
            for (text, ok) in fresh.into_iter().rev() {
                self.toasts.push(Toast { at: now, text, ok });
            }
        }
        // Prüfbild: Meldungen stehen bleiben lassen
        let age = |t: &Toast| if shot_toasts { (now - t.at).min(1.0) } else { now - t.at };
        self.toasts.retain(|t| age(t) < TOAST_LIFE);
        let extra = self.toasts.len().saturating_sub(TOAST_MAX);
        self.toasts.drain(..extra);
        if self.toasts.is_empty() {
            return;
        }
        let screen = ctx.content_rect();
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("luma_toasts")));
        let mut y = screen.bottom() - 18.0;
        let mut moving = false;
        let mut next_change = TOAST_LIFE;
        for t in self.toasts.iter().rev() {
            let a = age(t);
            let slide_in = ease_out((a / 0.28).clamp(0.0, 1.0) as f32);
            let fade = ((TOAST_LIFE - a) / 0.45).clamp(0.0, 1.0) as f32;
            if slide_in < 1.0 || fade < 1.0 {
                moving = true;
            } else {
                next_change = next_change.min(TOAST_LIFE - 0.45 - a);
            }
            let o = slide_in.min(fade);
            let col = if t.ok { GOOD } else { LOSS };
            let galley = p.layout(crate::i18n::tr(&t.text), FontId::proportional(13.0), TEXT.gamma_multiply(o), 300.0);
            let size = vec2(galley.size().x + 52.0, (galley.size().y + 20.0).max(40.0));
            let x = screen.right() - 18.0 - size.x + (1.0 - slide_in) * 60.0;
            let rect = Rect::from_min_size(pos2(x, y - size.y), size);
            let rad = CornerRadius::same(10);
            p.add(egui::Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha((110.0 * o) as u8) }.as_shape(rect, rad));
            p.rect_filled(rect, rad, Color32::from_rgb(0x1b, 0x21, 0x2e).gamma_multiply(o));
            p.rect_stroke(rect, rad, Stroke::new(1.0, alpha(col, (90.0 * o) as u8)), egui::StrokeKind::Inside);
            p.rect_filled(Rect::from_min_size(rect.min, vec2(4.0, size.y)), CornerRadius { nw: 10, sw: 10, ne: 0, se: 0 }, col.gamma_multiply(o));
            let ic = pos2(rect.left() + 24.0, rect.center().y);
            p.circle_filled(ic, 10.0, alpha(col, (46.0 * o) as u8));
            p.text(ic, Align2::CENTER_CENTER, if t.ok { "✓" } else { "✗" }, FontId::proportional(13.0), col.gamma_multiply(o));
            p.galley(pos2(rect.left() + 42.0, rect.center().y - galley.size().y / 2.0), galley, TEXT);
            y -= size.y + 8.0;
        }
        self.drawn.toasts = self.toasts.len();
        if shot_toasts {
            return;
        }
        if moving {
            ctx.request_repaint_after(std::time::Duration::from_millis(AMBIENT_MS));
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(next_change.max(0.02)));
        }
    }

    // ------------------------------------------------------------------
    fn screenshot_step(&mut self, ctx: &egui::Context, s: &Shared) {
        // Prüfbild der Spielersuche: LUMA_SHOT_PAGE=search
        if self.screenshot.is_some() && std::env::var("LUMA_SHOT_PAGE").as_deref() == Ok("search") && self.page != Page::Search && s.phase == "InProgress" && s.stats.values().filter(|v| matches!(v, StatsState::Ready(_))).count() >= 10 {
            if let Some(StatsState::Ready(p)) = s.stats.get("demo-2") {
                let (pu, na, g) = (p.puuid.clone(), p.name.clone(), p.games.first().map(|g| g.game_id));
                self.open_player(&pu, &na, g);
            }
        }
        // Prüfbild der leeren Suche: LUMA_SHOT_PAGE=searchhome
        if self.screenshot.is_some() && std::env::var("LUMA_SHOT_PAGE").as_deref() == Ok("searchhome") && self.page != Page::Search && s.phase == "InProgress" && s.stats.values().filter(|v| matches!(v, StatsState::Ready(_))).count() >= 10 {
            self.page = Page::Search;
            if self.settings.recent_searches.is_empty() {
                self.settings.recent_searches = vec!["Kaffeesatz#1337".into(), "Nachtfalke#EUW".into(), "Gegelmo#EUW".into()];
            }
            if let Some(shot) = self.screenshot.as_mut() {
                shot.ready_at = None;
                shot.frames = 0;
            }
        }
        // Prüfbild der Profilseite: LUMA_SHOT_PAGE=profile (Reiter mit LUMA_SHOT_TAB=0/1/2)
        if self.screenshot.is_some() && std::env::var("LUMA_SHOT_PAGE").as_deref() == Ok("profile") && self.page != Page::Profile && s.phase == "InProgress" && matches!(s.stats.get(&s.me_puuid), Some(StatsState::Ready(_))) {
            self.page = Page::Profile;
            if let Some(shot) = self.screenshot.as_mut() {
                shot.ready_at = None;
                shot.frames = 0;
            }
        }
        // Prüfbilder der Meta-Seiten: LUMA_SHOT_PAGE=tier|augments|tft|news|pickban
        if self.screenshot.is_some() && s.phase == "InProgress" {
            let target = match std::env::var("LUMA_SHOT_PAGE").as_deref() {
                Ok("tier") => Some(Page::TierList),
                Ok("augments") => Some(Page::Augments),
                Ok("tft") => Some(Page::Tft),
                Ok("news") => Some(Page::News),
                Ok("pickban") => Some(Page::PickBan),
                Ok("build") => Some(Page::Build),
                Ok("settings") => Some(Page::Settings),
                Ok("log") => Some(Page::Log),
                _ => None,
            };
            if let Some(p) = target.filter(|p| *p != self.page) {
                self.page = p;
                // LUMA_SHOT_ROLE=0…4: Rollen-Filter der Kluft (Top … Support)
                let shot_role = std::env::var("LUMA_SHOT_ROLE").ok().and_then(|t| t.parse::<u8>().ok()).filter(|r| *r < 5);
                if p == Page::TierList {
                    self.meta.tier_mode = std::env::var("LUMA_SHOT_TAB").ok().and_then(|t| t.parse().ok()).unwrap_or(0);
                    self.meta.tier_role = shot_role;
                }
                if p == Page::Build && std::env::var("LUMA_SHOT_SEL").is_err() {
                    // Champion-Liste: Modus-Filter aus LUMA_SHOT_TAB, Sortierung aus LUMA_SHOT_SORT
                    if let Some(t) = std::env::var("LUMA_SHOT_TAB").ok().and_then(|t| t.parse::<usize>().ok()) {
                        self.meta.champ_list_mode = t.min(4);
                        self.meta.champ_list_init = true;
                    }
                    self.meta.champ_sort = std::env::var("LUMA_SHOT_SORT").ok().and_then(|t| t.parse().ok()).unwrap_or(0).min(3);
                    self.meta.champ_role = shot_role;
                }
                if p == Page::Tft {
                    self.meta.tft_tab = std::env::var("LUMA_SHOT_TAB").ok().and_then(|t| t.parse().ok()).unwrap_or(0);
                }
                if p == Page::PickBan && self.settings.ban_list.is_empty() {
                    self.settings.auto_ban = true;
                    self.settings.auto_pick = true;
                    self.settings.ban_list = vec![238, 157, 555];
                    self.settings.pick_lists.insert("ANY".into(), vec![103, 1]);
                    self.settings.pick_lists.insert("MIDDLE".into(), vec![61, 4]);
                }
                if let Some(shot) = self.screenshot.as_mut() {
                    shot.ready_at = None;
                    shot.frames = 0;
                }
            }
            if self.page == Page::Build && self.meta.champ_sel.is_none() && std::env::var("LUMA_SHOT_SEL").is_ok() {
                let pick = std::env::var("LUMA_SHOT_SEL").ok().and_then(|v| v.parse::<i64>().ok()).filter(|c| *c > 0);
                if let Some(c) = pick.or_else(|| s.team.iter().find(|t| t.is_me).map(|t| t.champion)) {
                    self.open_champ(c);
                    self.meta.champ_mode = std::env::var("LUMA_SHOT_TAB").ok().and_then(|t| t.parse().ok());
                }
            }
            if self.page == Page::TierList && self.meta.tier_sel.is_none() && std::env::var("LUMA_SHOT_SEL").is_ok() {
                // LUMA_SHOT_SEL=<Champion-Nummer> wählt diesen, sonst den eigenen
                let pick = std::env::var("LUMA_SHOT_SEL").ok().and_then(|v| v.parse::<i64>().ok()).filter(|c| *c > 0);
                self.meta.tier_sel = pick.or_else(|| s.team.iter().find(|t| t.is_me).map(|t| t.champion));
            }
        }
        let Some(shot) = self.screenshot.as_mut() else { return };
        ctx.request_repaint();
        if shot.done.load(Ordering::SeqCst) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        let loaded = s.stats.values().filter(|v| matches!(v, StatsState::Ready(_))).count();
        let in_game = s.phase == "InProgress" && s.team.len() + s.enemies.len() >= 10;
        let data_ready = in_game && loaded >= 10 && self.icons.pending() == 0;
        if shot.ready_at.is_none() && (data_ready || self.started.elapsed().as_secs() > 25) {
            shot.ready_at = Some(Instant::now());
        }
        if self.selected.is_none() && in_game && loaded >= 3 && std::env::var("LUMA_SHOT_PLAYERS").is_err() {
            if let Some(t) = s.team.iter().find(|t| t.puuid == "demo-2") {
                self.selected = Some((t.puuid.clone(), t.name.clone()));
            }
        }
        if shot.ready_at.is_some() {
            shot.frames += 1;
            if shot.frames >= 120 && shot.ready_at.is_some_and(|t| t.elapsed().as_secs_f32() >= 2.5) && !shot.requested {
                shot.requested = true;
                let path = shot.path.clone();
                let done = shot.done.clone();
                let ctx2 = ctx.clone();
                ctx.request_screenshot(move |img: Arc<egui::ColorImage>| {
                    let [w, h] = img.resolution();
                    let mut raw = Vec::with_capacity(w * h * 4);
                    for p in img.pixels() {
                        raw.extend_from_slice(&[p.r(), p.g(), p.b(), 255]);
                    }
                    if let Some(parent) = path.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    if let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, raw) {
                        let _ = buf.save(&path);
                    }
                    done.store(true, Ordering::SeqCst);
                    ctx2.request_repaint();
                });
            }
        }
    }

    // ------------------------------------------------------------------
    fn sidebar(&mut self, ui: &mut Ui, s: &Shared, c: f32) {
        let ctx = ui.ctx().clone();
        // Strg+K: zur Spielersuche, Strg+B: Leiste ein-/ausklappen
        if ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::K)) {
            self.page = Page::Search;
            self.focus_search = true;
        }
        if ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::B)) {
            self.settings.nav_collapsed = !self.settings.nav_collapsed;
            self.save_settings();
        }
        self.drawn.nav_collapsed = c;
        let text_a = (1.0 - c * 1.6).clamp(0.0, 1.0);

        // Kopf: Zeichen, Name und Version
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
            logo(ui, rect, &self.logo_tex);
            if text_a > 0.0 {
                ui.vertical(|ui| {
                    ui.multiply_opacity(text_a);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(rt("LUMA").size(17.0).strong().color(TEXT));
                    ui.label(rt(format!("Version {}", crate::VERSION)).size(11.0).color(MUTED));
                });
            }
        });
        ui.add_space(18.0);

        let main: [(Page, Icon, &str); 5] = [
            (Page::Live, Icon::Live, "Live"),
            (Page::Search, Icon::Search, "Spieler suchen"),
            (Page::Profile, Icon::Profile, "Mein Profil"),
            (Page::Build, Icon::Build, "Champions"),
            (Page::PickBan, Icon::PickBan, "Pick & Ban"),
        ];
        let meta: [(Page, Icon, &str); 4] = [
            (Page::TierList, Icon::Tier, "Tier-Liste"),
            (Page::Augments, Icon::Augment, "Augmente"),
            (Page::Tft, Icon::Tft, "TFT-Items"),
            (Page::News, Icon::News, "News"),
        ];
        let mut active_rect = None;
        let indicator_layer = ui.painter().add(egui::Shape::Noop);
        for (n, (page, glyph, label)) in main.into_iter().enumerate() {
            let t = self.appear(ui, ("nav", n), n as f64 * 0.04, 0.35);
            if let Some(r) = self.nav_item(ui, page, glyph, label, c, t, 1.0) {
                active_rect = Some(r);
            }
        }

        // Gruppe "Meta": eingeklappt nur eine Zeile, die aktive Meta-Seite bleibt sichtbar
        ui.add_space(8.0);
        let meta_active = meta.iter().any(|(p, _, _)| *p == self.page);
        let open = self.settings.nav_meta_open || meta_active;
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tr(&(if open { "Meta-Seiten einklappen" } else { "Meta-Seiten: Tier-Liste, Augmente, TFT-Items, News" })));
        let h = ctx.animate_bool_with_time(resp.id.with("hover"), resp.hovered(), 0.15);
        let o = ctx.animate_bool_with_time(egui::Id::new("nav_meta_open"), open, 0.22);
        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::same(6), alpha(CARD, (h * 200.0) as u8));
        let col = lerp_color(MUTED, SUB, h);
        let chev_x = rect.left() + 16.0 + c * (rect.width() / 2.0 - 16.0);
        chevron(painter, pos2(chev_x, rect.center().y), o, col);
        if text_a > 0.0 {
            painter.text(rect.left_center() + vec2(30.0, 0.0), Align2::LEFT_CENTER, tr("META"), FontId::proportional(11.0), alpha(col, (text_a * 255.0) as u8));
            if !open {
                // eingeklappt: wie viele Seiten darin liegen
                let badge = Rect::from_center_size(pos2(rect.right() - 16.0, rect.center().y), vec2(20.0, 16.0));
                painter.rect_filled(badge, CornerRadius::same(8), alpha(CARD2, (text_a * (1.0 - o) * 255.0) as u8));
                painter.text(badge.center(), Align2::CENTER_CENTER, tr("4"), FontId::proportional(10.5), alpha(MUTED, (text_a * (1.0 - o) * 255.0) as u8));
            }
        }
        if resp.clicked() {
            if meta_active && open {
                // aktive Seite bleibt erreichbar: nur die Merke umstellen
                self.settings.nav_meta_open = false;
            } else {
                self.settings.nav_meta_open = !self.settings.nav_meta_open;
            }
            self.save_settings();
        }
        ui.add_space(2.0);
        if o > 0.001 {
            for (page, glyph, label) in meta {
                if let Some(r) = self.nav_item(ui, page, glyph, label, c, o, o) {
                    active_rect = Some(r);
                }
            }
        }

        // Markierung der aktiven Seite gleitet zur neuen Seite
        if let Some(r) = active_rect {
            let y = ctx.animate_value_with_time(egui::Id::new("nav_indicator"), r.top(), 0.22);
            let ind = Rect::from_min_size(pos2(r.left(), y), r.size());
            ui.painter().set(
                indicator_layer,
                egui::Shape::Vec(vec![
                    egui::Shape::rect_filled(ind, CornerRadius::same(8), CARD2),
                    egui::Shape::rect_filled(Rect::from_min_size(ind.min + vec2(0.0, 7.0), vec2(3.0, 19.0)), CornerRadius::same(2), ACCENT),
                ]),
            );
        }

        // Fuß: Verbindung, Einstellungen, Protokoll, Einklappen
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            let live = s.connected && matches!(s.phase.as_str(), "Matchmaking" | "ReadyCheck" | "ChampSelect" | "InProgress" | "GameStart");
            let (dot, text) = if s.connected { (GOOD, "Mit League verbunden") } else { (MUTED, "League-Client nicht gefunden") };
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
            resp.on_hover_text(tr(&(text)));
            let dot_x = r.left() + 7.0 + c * (r.width() / 2.0 - 7.0);
            pulse_dot(ui, pos2(dot_x, r.center().y), dot, live);
            if text_a > 0.0 {
                ui.painter().with_clip_rect(r).text(pos2(r.left() + 22.0, r.center().y), Align2::LEFT_CENTER, tr(&(text)), FontId::proportional(11.5), alpha(SUB, (text_a * 255.0) as u8));
            }
            ui.add_space(10.0);
            let tools: [(Option<Page>, Icon, &str); 3] = [
                (Some(Page::Settings), Icon::Settings, "Einstellungen"),
                (Some(Page::Log), Icon::Log, "Protokoll"),
                (None, Icon::Settings, if self.settings.nav_collapsed { "Leiste ausklappen (Strg+B)" } else { "Leiste einklappen (Strg+B)" }),
            ];
            let size = 34.0;
            let tool = |ui: &mut Ui, this: &mut Self, (page, glyph, tip): (Option<Page>, Icon, &str)| {
                let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
                let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tr(&(tip)));
                let active = page.is_some_and(|p| p == this.page);
                let h = ui.ctx().animate_bool_with_time(resp.id.with("hover"), resp.hovered() || active, 0.15);
                let p = ui.painter();
                p.rect_filled(rect, CornerRadius::same(8), if active { CARD2 } else { alpha(CARD, (h * 255.0) as u8) });
                let col = if active { ACCENT } else { lerp_color(MUTED, TEXT, h) };
                if page.is_some() {
                    glyphs::draw(p, rect.center(), 16.0, glyph, col, h);
                    this.drawn.nav_icons += 1;
                } else {
                    collapse_icon(p, rect.center(), this.settings.nav_collapsed, col);
                }
                if resp.clicked() {
                    match page {
                        Some(pg) => this.page = pg,
                        None => {
                            this.settings.nav_collapsed = !this.settings.nav_collapsed;
                            this.save_settings();
                        }
                    }
                }
            };
            if c < 0.5 {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for t in tools {
                        tool(ui, self, t);
                    }
                });
            } else {
                ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    for t in tools.into_iter().rev() {
                        tool(ui, self, t);
                    }
                });
            }
        });
    }

    /// Ein Eintrag der Seitenleiste. `c` = eingeklappt (0..1), `t` = Einblenden,
    /// `o` = Höhe (für die aufklappende Gruppe). Gibt das Feld der aktiven Seite zurück.
    #[allow(clippy::too_many_arguments)]
    fn nav_item(&mut self, ui: &mut Ui, page: Page, glyph: Icon, label: &str, c: f32, t: f32, o: f32) -> Option<Rect> {
        let active = self.page == page;
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 33.0 * o), Sense::click());
        let mut resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        if c > 0.5 {
            resp = resp.on_hover_text(tr(&(label)));
        }
        let h = ui.ctx().animate_bool_with_time(resp.id.with("hover"), resp.hovered() || active, 0.15);
        let a = ui.ctx().animate_bool_with_time(resp.id.with("active"), active, 0.2);
        let dx = (1.0 - t) * -14.0 + h * 3.0 * (1.0 - c);
        let col_icon = lerp_color(MUTED, ACCENT, a);
        let col_text = lerp_color(SUB, TEXT, h.max(a));
        let mut painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        painter.multiply_opacity(t);
        if !active {
            painter.rect_filled(rect, CornerRadius::same(8), alpha(CARD, (h * 255.0) as u8));
        }
        let icon_x = 16.0 + c * (rect.width() / 2.0 - 16.0);
        let cy = rect.top() + 16.5 * o;
        // Symbol: bewegt sich beim Überfahren; die aktive Seite kurz „antippen“ (größer, dann zurück)
        let pop = ui.ctx().animate_bool_with_time(resp.id.with("pop"), active, 0.12);
        let bump = 1.0 + 0.18 * (pop * std::f32::consts::PI).sin();
        glyphs::draw(&painter, pos2(rect.left() + icon_x + dx, cy), 16.0 * bump * o.max(0.01), glyph, col_icon, h);
        if o > 0.5 {
            self.drawn.nav_icons += 1;
        }
        let text_a = (1.0 - c * 1.6).clamp(0.0, 1.0);
        if text_a > 0.0 {
            painter.text(pos2(rect.left() + 34.0 + dx, cy), Align2::LEFT_CENTER, tr(&(label)), FontId::proportional(14.0), alpha(col_text, (text_a * 255.0) as u8));
        }
        if o > 0.5 {
            self.drawn.nav_items += 1;
        }
        if resp.clicked() {
            self.page = page;
        }
        ui.add_space(1.0);
        (active && o > 0.5).then_some(rect)
    }

    fn status_bar(&mut self, ui: &mut Ui, s: &Shared) {
        self.drawn.status_bar = true;
        ui.horizontal(|ui| {
            let label = if s.connected { monitor::phase_label(&s.phase) } else { "Nicht verbunden".into() };
            let color = if s.connected { rgb(monitor::phase_color(&s.phase)) } else { MUTED };
            // Phasenwechsel: der Status blitzt kurz auf und gleitet herein
            let now = ui.input(|i| i.time);
            let t = ease_out(((now - self.phase_at) / 0.45).clamp(0.0, 1.0) as f32);
            if t < 1.0 {
                ui.ctx().request_repaint();
            }
            let live = s.connected && matches!(s.phase.as_str(), "Matchmaking" | "ReadyCheck" | "ChampSelect" | "InProgress" | "GameStart");
            ui.add_space((1.0 - t) * 10.0);
            pill_ex(ui, &label, color, 15.0, (1.0 - t) * 90.0, live);
            if !s.game_mode.is_empty() && s.connected {
                ui.add_space(6.0);
                ui.label(rt(stats::queue_name(s.queue_id, &s.game_mode)).size(14.0).color(SUB));
            }
            if let Some(q) = s.queue_secs {
                ui.add_space(6.0);
                ui.label(rt(format!("⏱ {}:{:02}", q as i64 / 60, q as i64 % 60)).size(14.0).color(SUB));
            }
            if let Some(t) = s.game_time {
                ui.add_space(6.0);
                ui.label(rt(format!("Spielzeit {}:{:02}", t as i64 / 60, t as i64 % 60)).size(14.0).color(SUB));
            }
            if let (Some(t), "ChampSelect") = (s.cs_timer, s.phase.as_str()) {
                ui.add_space(6.0);
                ui.label(rt(format!("⏱ {:.0} s", t)).size(14.0).color(SUB));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !s.me_name.is_empty() {
                    ui.label(rt(&s.me_name).size(13.0).color(SUB));
                }
            });
        });
    }

    // ------------------------------------------------------------------
    fn page_live(&mut self, ui: &mut Ui, s: &Shared) {
        if !s.connected {
            self.waiting_card(ui);
            return;
        }
        match s.phase.as_str() {
            "ChampSelect" => self.champ_select_view(ui, s),
            "GameStart" | "InProgress" | "Reconnect" => self.in_game_view(ui, s),
            "ReadyCheck" => {
                self.drawn.ready_check = true;
                let sub = if s.ready_note.is_empty() { "Wird angenommen …".to_string() } else { s.ready_note.clone() };
                hero_ex(ui, "Spiel gefunden!", &sub, rgb(monitor::phase_color("ReadyCheck")), true);
                self.idle_extras(ui, s);
            }
            "Matchmaking" => {
                let sub = if self.settings.auto_accept {
                    if self.settings.accept_delay > 0.0 {
                        format!("Auto-Accept ist an – nimmt nach {:.1} s an.", self.settings.accept_delay)
                    } else {
                        "Auto-Accept ist an – das Spiel wird sofort angenommen.".into()
                    }
                } else {
                    "Auto-Accept ist aus.".into()
                };
                hero_ex(ui, "Suche nach einem Spiel …", &sub, rgb(monitor::phase_color("Matchmaking")), true);
                self.idle_extras(ui, s);
            }
            "EndOfGame" | "PreEndOfGame" | "WaitingForStats" => {
                hero(ui, "Spielende", "Deine Statistik und die Item-Daten werden aktualisiert.", MUTED);
                self.idle_extras(ui, s);
            }
            _ => {
                hero(ui, "Bereit", "Starte eine Suche – das Spiel wird automatisch angenommen und dein Build gesetzt.", TEAL);
                self.idle_extras(ui, s);
            }
        }
    }

    fn waiting_card(&mut self, ui: &mut Ui) {
        hero(ui, "Warte auf den League-Client …", "Starte League of Legends. Die App verbindet sich von selbst – kein Login, kein API-Key nötig.", MUTED);
        ui.add_space(12.0);
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(rt("Was die App für dich macht").size(15.0).strong().color(TEXT));
            ui.add_space(6.0);
            for line in [
                "✓  Nimmt gefundene Spiele automatisch an (mit optionaler Verzögerung).",
                "✓  Setzt in der Championauswahl Runen, Beschwörerzauber und einen Item-Build.",
                "✓  Zeigt alle Mitspieler mit Rang, Siegquote, KDA und letzten Spielen – hier im Fenster.",
            ] {
                ui.label(rt(line).size(13.5).color(SUB));
            }
        });
    }

    /// Startseite außerhalb eines Spiels: nur der Status (darüber) und welches Profil angemeldet
    /// ist. Spiele, Form und „Letztes Spiel“ stehen auf „Mein Profil“.
    fn idle_extras(&mut self, ui: &mut Ui, s: &Shared) {
        ui.add_space(14.0);
        if s.me_puuid.is_empty() {
            return;
        }
        self.drawn.idle_profile = true;
        if let Some(StatsState::Ready(p)) = s.stats.get(&s.me_puuid).cloned() {
            self.profile_header(ui, s, &p, true);
            ui.add_space(8.0);
            let r = glass_button(ui, rt("Spiele, Form und Statistik auf „Mein Profil“ ›").size(12.5).color(TEXT), ACCENT);
            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.page = Page::Profile;
            }
        } else {
            let me = s.me_puuid.clone();
            let name = s.me_name.clone();
            self.player_detail(ui, s, &me, &name, false);
        }
    }

    fn champ_select_view(&mut self, ui: &mut Ui, s: &Shared) {
        // Erst Build und Runen (wie in der alten LUMA), dann die Spieler
        self.game_overview(ui, s);
        ui.add_space(16.0);
        let width = ui.available_width();
        let enemies: Vec<i64> = s.enemies.iter().map(|e| e.champion).filter(|c| *c > 0).collect();
        let draw_team = |app: &mut App, ui: &mut Ui| {
            team_header(ui, "Dein Team", WIN, &s.team);
            for slot in &s.team {
                app.player_row(ui, s, slot, false);
            }
            if s.team.iter().any(|t| t.hidden) {
                ui.label(rt("Namen bis zum Spielstart verborgen.").size(12.0).color(MUTED));
            }
        };
        let draw_enemies = |app: &mut App, ui: &mut Ui| {
            team_header(ui, "Gegner", LOSS, &s.enemies);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                for c in &enemies {
                    app.champ_icon(ui, *c, 44.0);
                }
            });
        };
        if !enemies.is_empty() && width >= 1000.0 {
            let right = (width * 0.26).clamp(240.0, 340.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.allocate_ui_with_layout(vec2(width - right - 16.0, 0.0), Layout::top_down(Align::Min), |ui| draw_team(self, ui));
                ui.add_space(16.0);
                ui.allocate_ui_with_layout(vec2(right, 0.0), Layout::top_down(Align::Min), |ui| draw_enemies(self, ui));
            });
        } else {
            draw_team(self, ui);
            if !enemies.is_empty() {
                ui.add_space(10.0);
                draw_enemies(self, ui);
            }
        }
    }

    fn in_game_view(&mut self, ui: &mut Ui, s: &Shared) {
        // Erst Build und Runen, dann beide Teams
        if s.build.is_some() {
            self.game_overview(ui, s);
            ui.add_space(16.0);
        }
        let width = ui.available_width();
        let col = (width - 16.0) / 2.0;
        // zwei Spalten nur, wenn eine Zeile mit allen Werten hineinpasst (~490 px)
        if col > 500.0 {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.allocate_ui_with_layout(vec2(col, 0.0), Layout::top_down(Align::Min), |ui| {
                    team_header(ui, "Dein Team", WIN, &s.team);
                    for slot in &s.team {
                        self.player_row(ui, s, slot, true);
                    }
                });
                ui.add_space(16.0);
                ui.allocate_ui_with_layout(vec2(col, 0.0), Layout::top_down(Align::Min), |ui| {
                    team_header(ui, "Gegner", LOSS, &s.enemies);
                    for slot in &s.enemies {
                        self.player_row(ui, s, slot, true);
                    }
                });
            });
        } else {
            team_header(ui, "Dein Team", WIN, &s.team);
            for slot in &s.team {
                self.player_row(ui, s, slot, true);
            }
            ui.add_space(8.0);
            team_header(ui, "Gegner", LOSS, &s.enemies);
            for slot in &s.enemies {
                self.player_row(ui, s, slot, true);
            }
        }
        ui.add_space(6.0);
    }

    // ------------------------------------------------------------------
    fn player_row(&mut self, ui: &mut Ui, s: &Shared, slot: &Slot, in_game: bool) {
        // Zeilen erscheinen nacheinander (leicht versetzt) und gleiten von rechts herein
        let idx = self.drawn.player_rows;
        let t = self.appear(ui, ("row", self.page as u8, slot.puuid.clone(), slot.champion), idx as f64 * 0.045, 0.35);
        ui.scope(|ui| {
            ui.multiply_opacity(t);
            self.player_row_inner(ui, s, slot, in_game, t);
        });
    }

    fn player_row_inner(&mut self, ui: &mut Ui, s: &Shared, slot: &Slot, in_game: bool, t: f32) {
        self.drawn.player_rows += 1;
        let st = s.stats_of(&slot.puuid).cloned();
        let selected = self.selected.as_ref().is_some_and(|(p, _)| *p == slot.puuid && !p.is_empty());
        let height = 66.0;
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
        let party = self.parties.get(&slot.puuid).cloned();
        let known = self.known.get(&slot.puuid).copied().filter(|_| !slot.is_me);
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        let tip: Vec<String> = [party.as_ref().map(party_tooltip), known.map(|k| k.long())].into_iter().flatten().collect();
        let resp = if tip.is_empty() { resp } else { resp.on_hover_text(tip.join("\n\n")) };
        let h = ui.ctx().animate_bool_with_time(resp.id.with("hover"), resp.hovered(), 0.15);
        let sel = ui.ctx().animate_bool_with_time(resp.id.with("sel"), selected, 0.2);
        // beim Überfahren leicht anheben, beim Erscheinen von rechts hereingleiten
        let rect = rect.translate(vec2((1.0 - t) * 24.0, -h * 2.0));
        if h > 0.01 {
            ui.painter().add(egui::Shadow { offset: [0, 4], blur: 14, spread: 0, color: Color32::from_black_alpha((h * 110.0) as u8) }.as_shape(rect, CornerRadius::same(10)));
        }
        let fill = lerp_color(lerp_color(CARD, Color32::from_rgb(0x1e, 0x24, 0x31), h), CARD2, sel);
        ui.painter().rect_filled(rect, CornerRadius::same(10), fill);
        ui.painter().rect_stroke(rect, CornerRadius::same(10), Stroke::new(1.0, alpha(ACCENT, (sel * 170.0) as u8)), egui::StrokeKind::Inside);
        if slot.is_me {
            ui.painter().rect_filled(Rect::from_min_size(rect.min + vec2(0.0, 10.0), vec2(3.0, height - 20.0)), CornerRadius::same(2), GOLD);
        }
        // Party: farbige Kante rechts, in jeder Zeile derselben Party gleich
        if let Some(p) = &party {
            let col = party_color(p.color);
            let edge = Rect::from_min_size(pos2(rect.right() - 3.0, rect.top() + 10.0), vec2(3.0, height - 20.0));
            ui.painter().rect_filled(edge, CornerRadius::same(2), col);
            ui.painter().rect_stroke(rect, CornerRadius::same(10), Stroke::new(1.0, alpha(col, 60)), egui::StrokeKind::Inside);
            self.drawn.party_rows += 1;
        }
        if resp.clicked() && !slot.puuid.is_empty() {
            self.selected = if selected { None } else { Some((slot.puuid.clone(), slot.name.clone())) };
            self.page = Page::Live;
        }
        ui.add_space(5.0);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(10.0, 8.0))).layout(Layout::left_to_right(Align::Center)));
        let ui = &mut child;
        self.champ_icon(ui, slot.champion, 48.0);
        ui.add_space(4.0);
        // Namensspalte: was die Zahlen-Spalten (und etwas Platz für Hinweise) übrig lassen
        let stats_w = if in_game && slot.live.is_some() { 254.0 } else { 232.0 };
        let name_w = (ui.available_width() - stats_w - 96.0).clamp(110.0, 240.0);
        ui.allocate_ui_with_layout(vec2(name_w, 50.0), Layout::top_down(Align::Min), |ui| {
            // feste Breite, damit die Zahlen-Spalten aller Zeilen untereinander stehen
            ui.set_min_width(name_w);
            ui.spacing_mut().item_spacing.y = 1.0;
            // Name (fehlt er, aus der geladenen Statistik), daneben klein die Stufe
            let ready = match &st {
                Some(StatsState::Ready(p)) => Some(p.clone()),
                _ => None,
            };
            let mut name = if slot.name.is_empty() || slot.name == "…" { ready.as_ref().map(|p| p.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| "…".into()) } else { slot.name.clone() };
            if slot.hovering {
                name += &format!("  {}", crate::i18n::tr("(wählt …)"));
            }
            let level = ready.as_ref().filter(|p| p.level > 0).map(|p| format!("Lv {}", p.level));
            name_line(ui, &name, level.as_deref(), if slot.is_me { GOLD } else { TEXT });
            match &st {
                Some(StatsState::Ready(p)) => {
                    let (txt, col) = match p.main_rank() {
                        Some(r) => (r.short(), rgb(stats::tier_color(&r.tier))),
                        None => ("Ohne Rang".to_string(), MUTED),
                    };
                    ui.label(rt(txt).size(12.5).color(col));
                    match known {
                        // Kennst du schon: aus deinen letzten Spielen
                        Some(k) => {
                            self.drawn.known_rows += 1;
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                ui.label(rt(ddragon::champion_name(slot.champion)).size(11.5).color(MUTED));
                                ui.add(egui::Label::new(rt(format!("· {}", k.short())).size(11.5).color(TEAL)).truncate());
                            });
                        }
                        None => {
                            ui.label(rt(ddragon::champion_name(slot.champion)).size(11.5).color(MUTED));
                        }
                    }
                }
                Some(StatsState::Loading) => {
                    ui.add_space(3.0);
                    skeleton(ui, 92.0, 9.0);
                    ui.add_space(4.0);
                    skeleton(ui, 64.0, 8.0);
                    self.drawn.skeletons += 1;
                }
                Some(StatsState::Failed(e)) => {
                    ui.add(egui::Label::new(rt(e).size(11.5).color(LOSS)).truncate());
                }
                None => {
                    ui.label(rt(ddragon::champion_name(slot.champion)).size(12.0).color(MUTED));
                }
            }
        });
        if let Some(StatsState::Ready(p)) = &st {
            self.drawn.rows_with_stats += 1;
            let rec = p.record();
            let cr = p.champ_record(slot.champion);
            stat_col(ui, &format!("{:.0}%", rec.winrate()), &format!("{} Spiele", rec.games), wr_color(rec.winrate()), 62.0);
            stat_col(ui, &format!("{:.1}", rec.kda()), "KDA", kda_color(rec.kda()), 46.0);
            let champ_txt = if cr.games > 0 { format!("{:.0}%", cr.winrate()) } else { "–".into() };
            stat_col(ui, &champ_txt, &format!("{}× Champ", cr.games), if cr.games > 0 { wr_color(cr.winrate()) } else { MUTED }, 62.0);
            if let Some(score) = slot.live.as_ref().filter(|_| in_game) {
                stat_col(ui, &format!("{}/{}/{}", score.kills, score.deaths, score.assists), &format!("Lvl {} · {} CS", score.level, score.cs), TEXT, 84.0);
            } else if let Some((lvl, pts)) = p.mastery_of(slot.champion) {
                stat_col(ui, &format!("M{lvl}"), &format!("{}k Pkt.", pts / 1000), if pts >= stats::MAIN_THRESHOLD { GOLD } else { SUB }, 62.0);
            }
            // Hinweise (Main, Serie, …) klein und übereinander am rechten Rand
            let free_left = ui.cursor().min.x + 4.0;
            let right = rect.right() - 10.0;
            // Party zuerst (mit Kettenglied), dann höchstens noch ein Hinweis
            let mut tags: Vec<(String, Color32, bool)> = Vec::new();
            if let Some(pi) = &party {
                tags.push((party_label(pi.size), party_color(pi.color), true));
            }
            let room = 2 - tags.len();
            tags.extend(p.tags(slot.champion).into_iter().take(room).map(|(t, tone)| (tr(&t), if tone == Tone::Good { GOOD } else { LOSS }, false)));
            let n = tags.len() as f32;
            let chip_h = 19.0;
            let mut y = rect.center().y - (n * chip_h + (n - 1.0).max(0.0) * 4.0) / 2.0;
            for (text, col, link) in tags {
                // zu breit: erst etwas kleiner schreiben (bis 80 %), sonst weglassen
                let icon_w = if link { 14.0 } else { 0.0 };
                let size = fit_size(ui, &text, 11.0, right - free_left - 14.0 - icon_w);
                let galley = ui.painter().layout_no_wrap(text, FontId::proportional(size), col);
                let w = galley.size().x + 14.0 + icon_w;
                if right - w < free_left {
                    continue;
                }
                let r = Rect::from_min_size(pos2(right - w, y), vec2(w, chip_h));
                ui.painter().rect_filled(r, CornerRadius::same(5), alpha(col, if link { 40 } else { 30 }));
                if link {
                    link_icon(ui.painter(), pos2(r.left() + 12.0, r.center().y), col);
                }
                ui.painter().galley(pos2(r.left() + 7.0 + icon_w, r.center().y - galley.size().y / 2.0), galley, col);
                y += chip_h + 4.0;
            }
        } else if matches!(st, Some(StatsState::Loading)) {
            ui.add(egui::Spinner::new().size(18.0).color(MUTED));
        }
    }

    fn player_detail(&mut self, ui: &mut Ui, s: &Shared, puuid: &str, name: &str, compact: bool) {
        self.drawn.detail = true;
        let st = s.stats_of(puuid).cloned();
        match st {
            Some(StatsState::Ready(p)) => {
                if compact {
                    self.stats_view(ui, s, &p, true)
                } else {
                    let own = !s.me_puuid.is_empty() && p.puuid == s.me_puuid;
                    self.profile_view(ui, s, &p, own)
                }
            }
            Some(StatsState::Loading) => {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().color(MUTED));
                    ui.label(rt(format!("Lade Statistik von {name} …")).color(SUB));
                });
            }
            Some(StatsState::Failed(e)) => {
                ui.label(rt(format!("Keine Statistik: {e}")).color(LOSS));
                if ui.button(tr("Erneut versuchen")).clicked() {
                    self.send(Cmd::LoadStats { puuid: puuid.into(), name: name.into(), force: true });
                }
            }
            None => {
                if ui.add(accent_button("Statistik laden")).clicked() {
                    self.send(Cmd::LoadStats { puuid: puuid.into(), name: name.into(), force: false });
                }
            }
        }
    }

    fn stats_view(&mut self, ui: &mut Ui, s: &Shared, p: &PlayerStats, narrow: bool) {
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let key = format!("profile_{}", p.profile_icon);
                self.icon(ui, &key, (p.profile_icon > 0).then(|| ddragon::profile_icon_url(p.profile_icon)), 54.0, "");
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.label(rt(&p.name).size(17.0).strong().color(TEXT));
                    ui.label(rt(format!("Stufe {}", p.level)).size(12.0).color(MUTED));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if profile::refresh_button(ui, s, &p.puuid, false) {
                        self.send(Cmd::LoadStats { puuid: p.puuid.clone(), name: p.name.clone(), force: true });
                    }
                });
            });
            ui.add_space(10.0);
            // Rang wie auf der Profilseite: Wappen, Stufe, LP-Balken, Siegquote
            let (solo, flex, id) = (p.solo.clone(), p.flex.clone(), p.puuid.clone());
            self.rank_block(ui, &format!("side-solo-{id}"), "Solo/Duo", solo.as_ref(), false);
            ui.add_space(6.0);
            let y = ui.cursor().top();
            let x0 = ui.cursor().left();
            ui.painter().line_segment([pos2(x0, y), pos2(x0 + ui.available_width(), y)], Stroke::new(1.0, alpha(BORDER, 90)));
            ui.add_space(6.0);
            self.rank_block(ui, &format!("side-flex-{id}"), "Flex 5v5", flex.as_ref(), false);
        });
        ui.add_space(8.0);
        let rec = p.record();
        let wr = self.count(ui, ("wr", p.puuid.clone()), rec.winrate());
        let kda = self.count(ui, ("kda", p.puuid.clone()), rec.kda());
        ui.horizontal_wrapped(|ui| {
            tile(ui, "Siegquote", &format!("{:.0}%", wr), &format!("{}S {}N (letzte {})", rec.wins, rec.games - rec.wins, rec.games), wr_color(rec.winrate()));
            tile(ui, "KDA", &format!("{:.2}", kda), &format!("Ø {:.1} / {:.1} / {:.1}", avg(rec.kills, rec.games), avg(rec.deaths, rec.games), avg(rec.assists, rec.games)), kda_color(rec.kda()));
            let s = p.streak();
            let (st, sc) = if s > 0 { (format!("{s} Siege"), WIN) } else if s < 0 { (format!("{} Niederl.", -s), LOSS) } else { ("–".into(), MUTED) };
            tile(ui, "Serie", &st, "aktuell", sc);
        });
        ui.add_space(8.0);
        let top = p.top_champs(if narrow { 4 } else { 5 });
        if !top.is_empty() {
            section_title(ui, "Meistgespielt (letzte Spiele)");
            for c in top {
                ui.horizontal(|ui| {
                    self.champ_icon(ui, c.champion, 30.0);
                    ui.label(rt(ddragon::champion_name(c.champion)).size(13.0).color(TEXT));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(rt(format!("{:.1} KDA", c.kda())).size(12.0).color(kda_color(c.kda())));
                        ui.add_space(6.0);
                        ui.label(rt(format!("{:.0}% · {} Sp.", c.winrate(), c.games)).size(12.0).color(wr_color(c.winrate())));
                        if let Some((lvl, pts)) = p.mastery_of(c.champion) {
                            ui.add_space(6.0);
                            ui.label(rt(format!("M{lvl} {}k", pts / 1000)).size(11.5).color(if pts >= stats::MAIN_THRESHOLD { GOLD } else { MUTED }));
                        }
                    });
                });
            }
            ui.add_space(8.0);
        }
        section_title(ui, "Letzte Spiele");
        if p.games.is_empty() {
            ui.label(rt("Keine Spiele gefunden.").color(MUTED));
        }
        let count = if narrow { 12 } else { 20 };
        for (gi, g) in p.games.iter().take(count).enumerate() {
            let t_in = self.appear(ui, ("game", p.puuid.clone(), g.game_id, narrow), gi as f64 * 0.035, 0.3);
            ui.scope(|ui| {
            ui.multiply_opacity(t_in);
            let h = 50.0;
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
            let (col, label) = if g.remake() { (MUTED, "Remake") } else if g.win { (WIN, "Sieg") } else { (LOSS, "Niederlage") };
            let open = self.open_game == Some(g.game_id) && !narrow;
            let hv = ui.ctx().animate_bool_with_time(resp.id.with("hover"), resp.hovered() || open, 0.15);
            let rect = rect.translate(vec2((1.0 - t_in) * 18.0 + hv * 3.0, 0.0));
            ui.painter().rect_filled(rect, CornerRadius::same(8), alpha(col, (22.0 + hv * 22.0) as u8));
            if resp.clicked() {
                if narrow {
                    let (pu, na) = (p.puuid.clone(), p.name.clone());
                    self.open_player(&pu, &na, Some(g.game_id));
                } else if open {
                    self.open_game = None;
                } else {
                    self.open_game = Some(g.game_id);
                    self.send(Cmd::LoadGame(g.game_id));
                }
            }
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            if open && self.screenshot.is_some() {
                resp.scroll_to_me(Some(Align::Min));
            }
            ui.painter().rect_filled(Rect::from_min_size(rect.min, vec2(4.0, h)), CornerRadius::same(2), col);
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(10.0, 5.0))).layout(Layout::left_to_right(Align::Center)));
            self.champ_icon(&mut c, g.champion, 38.0);
            c.add_space(4.0);
            c.allocate_ui_with_layout(vec2(92.0, 40.0), Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(rt(label).size(12.5).strong().color(col));
                ui.add(egui::Label::new(rt(stats::queue_name(g.queue_id, &g.mode)).size(11.0).color(MUTED)).truncate());
            });
            c.allocate_ui_with_layout(vec2(78.0, 40.0), Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(rt(format!("{}/{}/{}", g.kills, g.deaths, g.assists)).size(13.0).strong().color(TEXT));
                ui.label(rt(format!("{:.1} KDA", g.kda())).size(11.0).color(kda_color(g.kda())));
            });
            if !narrow {
                c.allocate_ui_with_layout(vec2(74.0, 40.0), Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(rt(format!("{} CS", g.cs)).size(12.0).color(SUB));
                    ui.label(rt(format!("{}:{:02} min", g.duration_s / 60, g.duration_s % 60)).size(11.0).color(MUTED));
                });
                c.spacing_mut().item_spacing.x = 3.0;
                for it in g.items.iter().filter(|i| **i > 0).take(7) {
                    self.item_icon(&mut c, *it, 24.0);
                }
            }
            c.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(rt(if open { "▾" } else { "▸" }).size(13.0).color(MUTED));
                ui.label(rt(ago(g.created_ms)).size(11.0).color(MUTED));
            });
            ui.add_space(2.0);
            if open {
                self.scoreboard(ui, s, g.game_id, &p.puuid);
                ui.add_space(6.0);
            }
            });
        }
    }

    /// Anzeigetafel eines ganzen Spiels: beide Teams mit allen zehn Spielern.
    fn scoreboard(&mut self, ui: &mut Ui, s: &Shared, game_id: i64, me: &str) {
        let g = match s.games.get(&game_id) {
            Some(GameState::Ready(g)) => g.clone(),
            Some(GameState::Failed) => {
                ui.label(rt("Dieses Spiel konnte der Client nicht liefern.").size(12.0).color(LOSS));
                if ui.button(tr("Erneut versuchen")).clicked() {
                    self.send(Cmd::LoadGame(game_id));
                }
                return;
            }
            _ => {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().color(MUTED));
                    ui.label(rt("Lade das ganze Spiel …").size(12.0).color(SUB));
                });
                return;
            }
        };
        let max_dmg = g.max_damage() as f32;
        let mut open: Option<(String, String)> = None;
        let grow = self.appear(ui, ("board", game_id), 0.0, 0.5);
        let mut row_i = 0usize;
        ui.multiply_opacity(grow);
        ui.add_space((1.0 - grow) * 10.0);
        Frame::NONE.fill(CARD).corner_radius(8).inner_margin(Margin::same(8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(rt(format!("{} · {}:{:02} min · {}", stats::queue_name(g.queue_id, &g.mode), g.duration_s / 60, g.duration_s % 60, ago(g.created_ms))).size(11.5).color(MUTED));
            for (n, team) in g.teams.iter().enumerate() {
                let tcol = if team.win { WIN } else { LOSS };
                let tname = if team.team_id == 200 || n == 1 { "Rotes Team" } else { "Blaues Team" };
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(rt(format!("{tname} · {}", if team.win { "Sieg" } else { "Niederlage" })).size(12.5).strong().color(tcol));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(rt(format!("{} Schaden", thousands(team.damage()))).size(11.5).color(MUTED));
                        ui.add_space(8.0);
                        ui.label(rt(format!("{} Gold", thousands(team.gold()))).size(11.5).color(MUTED));
                        ui.add_space(8.0);
                        ui.label(rt(format!("{} Kills", team.kills())).size(11.5).color(MUTED));
                    });
                });
                let team_kills = team.kills().max(1) as f32;
                for pl in &team.players {
                    self.drawn.scoreboard_rows += 1;
                    let h = 36.0;
                    let row_t = self.appear(ui, ("board_row", game_id, row_i), row_i as f64 * 0.04, 0.3);
                    row_i += 1;
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
                    let rect = rect.translate(vec2((1.0 - row_t) * 16.0, 0.0));
                    let mine = !me.is_empty() && pl.puuid == me;
                    ui.painter().rect_filled(rect, CornerRadius::same(6), if mine { alpha(GOLD, 26) } else { alpha(tcol, 12) });
                    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(6.0, 3.0))).layout(Layout::left_to_right(Align::Center)));
                    c.spacing_mut().item_spacing.x = 4.0;
                    let r = self.champ_icon(&mut c, pl.champion, 28.0);
                    c.painter().text(r.rect.right_bottom() + vec2(-1.0, 0.0), Align2::RIGHT_BOTTOM, tr(&(pl.level.to_string())), FontId::proportional(9.5), TEXT);
                    c.allocate_ui_with_layout(vec2(14.0, 30.0), Layout::top_down(Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        self.spell_icon(ui, pl.spells.0, 13.0);
                        self.spell_icon(ui, pl.spells.1, 13.0);
                    });
                    c.allocate_ui_with_layout(vec2(150.0, 30.0), Layout::left_to_right(Align::Center), |ui| {
                        ui.set_min_width(150.0);
                        let shown = pl.name.split('#').next().unwrap_or(&pl.name).to_string();
                        let link = ui.add(egui::Label::new(rt(&shown).size(12.5).color(if mine { GOLD } else { TEXT })).truncate().sense(Sense::click()));
                        self.drawn.player_links += 1;
                        let link = link.on_hover_text(tr(&(format!("{} – Profil öffnen", pl.name)))).on_hover_cursor(egui::CursorIcon::PointingHand);
                        if link.clicked() && !mine {
                            open = Some((pl.puuid.clone(), pl.name.clone()));
                        }
                    });
                    c.spacing_mut().item_spacing.x = 2.0;
                    for slot in 0..7 {
                        match pl.items.get(slot) {
                            Some(it) => {
                                self.item_icon(&mut c, *it, 20.0);
                            }
                            None => {
                                let (r, _) = c.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                                c.painter().rect_filled(r, CornerRadius::same(4), CARD2);
                            }
                        }
                    }
                    c.spacing_mut().item_spacing.x = 4.0;
                    c.add_space(8.0);
                    c.allocate_ui_with_layout(vec2(70.0, 30.0), Layout::top_down(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(rt(format!("{}/{}/{}", pl.kills, pl.deaths, pl.assists)).size(12.0).strong().color(TEXT));
                        ui.label(rt(format!("{:.2} KDA", pl.kda())).size(10.5).color(kda_color(pl.kda())));
                    });
                    c.allocate_ui_with_layout(vec2(62.0, 30.0), Layout::top_down(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(rt(format!("{} CS", pl.cs)).size(11.5).color(SUB));
                        ui.label(rt(format!("{:.0}% KB", (pl.kills + pl.assists) as f32 * 100.0 / team_kills)).size(10.5).color(MUTED));
                    });
                    c.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (bar, _) = ui.allocate_exact_size(vec2(70.0, 26.0), Sense::hover());
                        ui.painter().text(bar.center_top() + vec2(0.0, 1.0), Align2::CENTER_TOP, tr(&(thousands(pl.damage))), FontId::proportional(11.5), TEXT);
                        let track = Rect::from_min_size(pos2(bar.left(), bar.bottom() - 5.0), vec2(bar.width(), 4.0));
                        ui.painter().rect_filled(track, CornerRadius::same(2), CARD2);
                        let fill = Rect::from_min_size(track.min, vec2(track.width() * (pl.damage as f32 / max_dmg).clamp(0.0, 1.0) * row_t, 4.0));
                        ui.painter().rect_filled(fill, CornerRadius::same(2), tcol);
                    });
                    ui.add_space(2.0);
                }
            }
        });
        if let Some((pu, na)) = open {
            self.open_player(&pu, &na, None);
        }
    }

    // ------------------------------------------------------------------
    /// Platzhalter, solange noch kein Champion feststeht.
    fn build_placeholder(&mut self, ui: &mut Ui) {
        self.drawn.build_card = true;
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(rt("Dein Build").size(15.0).strong().color(TEXT));
            ui.label(rt("Sobald dein Champion feststeht, erscheinen hier Runen, Zauber und Items.").color(MUTED));
        });
    }

    // ------------------------------------------------------------------
    /// Spielersuche: ohne Ergebnis eine ruhige Startansicht mit dem Suchfeld in der Mitte,
    /// zuletzt gesuchten Namen und den Spielern deines laufenden Spiels als kleine Karten
    /// (ein Klick öffnet ihr Profil). Mit Ergebnis oben eine schmale Suchleiste mit
    /// „Neue Suche“, darunter das Profil.
    fn page_search(&mut self, ui: &mut Ui, s: &Shared) {
        let Some((name, puuid, err)) = s.search.clone() else {
            self.search_home(ui, s);
            return;
        };
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if glass_button(ui, rt("‹ Neue Suche").size(12.5).color(SUB), MUTED).clicked() {
                self.search_text.clear();
                self.open_game = None;
                self.focus_search = true;
                self.send(Cmd::ClearSearch);
            }
            ui.add_space(8.0);
            let w = (ui.available_width() - 8.0).min(520.0);
            self.search_bar(ui, w, 40.0);
        });
        ui.add_space(14.0);
        if let Some(e) = err {
            ui.label(rt(e).color(LOSS));
        } else if let Some(p) = puuid {
            self.player_detail(ui, s, &p, &name, false);
        } else {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().color(MUTED));
                ui.label(rt(format!("Suche {name} …")).color(SUB));
            });
        }
    }

    /// Suchfeld aus Glas (Pille) mit Lupe, Eingabe und „Suchen“; Enter sucht auch.
    fn search_bar(&mut self, ui: &mut Ui, w: f32, h: f32) {
        let (row, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
        let focused = ui.memory(|m| m.focused()) == Some(egui::Id::new("luma_search_field"));
        let f = ui.ctx().animate_bool_with_time(egui::Id::new("luma_search_focus"), focused, 0.15);
        liquid_glass(ui.painter(), row, h / 2.0, lerp_color(alpha(CARD2, 150), alpha(ACCENT, 70), f * 0.5), f, 0.0);
        if f > 0.0 {
            ui.painter().rect_stroke(row.expand(2.0), CornerRadius::same((h / 2.0 + 2.0) as u8), Stroke::new(1.5, alpha(ACCENT_LIGHT, (f * 120.0) as u8)), egui::StrokeKind::Outside);
        }
        glyphs::draw(ui.painter(), pos2(row.left() + h * 0.5 + 2.0, row.center().y), h * 0.4, Icon::Search, lerp_color(MUTED, ACCENT_LIGHT, f), 0.0);
        let inner = Rect::from_min_max(pos2(row.left() + h + 2.0, row.top()), pos2(row.right() - 6.0, row.bottom()));
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(Layout::left_to_right(Align::Center)));
        let hint = format!("Name#TAG (ohne #TAG: #{})", self.default_tag());
        let btn_w = 96.0;
        let r = c.add(
            egui::TextEdit::singleline(&mut self.search_text)
                .id(egui::Id::new("luma_search_field"))
                .hint_text(tr(&hint))
                .frame(egui::Frame::NONE)
                .font(FontId::proportional((h * 0.38).clamp(13.0, 17.0)))
                .text_color(TEXT)
                .desired_width((inner.width() - btn_w - 8.0).max(60.0)),
        );
        if std::mem::take(&mut self.focus_search) {
            r.request_focus();
        }
        let mut go = r.lost_focus() && c.input(|i| i.key_pressed(egui::Key::Enter));
        c.with_layout(Layout::right_to_left(Align::Center), |ui| {
            go |= glass_button(ui, rt("Suchen").size(13.0).strong().color(TEXT), ACCENT).clicked();
        });
        if go {
            let q = self.search_text.clone();
            self.start_search(&q);
        }
    }

    /// Startansicht der Suche (noch kein Ergebnis).
    fn search_home(&mut self, ui: &mut Ui, s: &Shared) {
        self.drawn.search_home = true;
        let avail = ui.available_width();
        let others: Vec<Slot> = s.team.iter().chain(s.enemies.iter()).filter(|x| !x.puuid.is_empty() && !x.is_me).cloned().collect();
        let top = if others.is_empty() { (ui.available_height() * 0.22).clamp(24.0, 180.0) } else { (ui.available_height() * 0.08).clamp(16.0, 70.0) };
        ui.add_space(top);
        let t = self.appear(ui, "search_home", 0.0, 0.3);
        // Zeichen und Überschrift, mittig
        let (badge_row, _) = ui.allocate_exact_size(vec2(avail, 64.0), Sense::hover());
        let badge = Rect::from_center_size(badge_row.center() + vec2(0.0, (1.0 - t) * 8.0), vec2(56.0, 56.0));
        liquid_glass(ui.painter(), badge, 18.0, alpha(ACCENT, 90), 0.0, 0.0);
        glyphs::draw(ui.painter(), badge.center(), 24.0, Icon::Search, TEXT, 0.0);
        ui.add_space(10.0);
        ui.vertical_centered(|ui| {
            ui.label(rt("Spieler suchen").size(28.0).strong().color(TEXT));
            ui.add_space(2.0);
            ui.label(rt("Riot-ID eingeben – Rang, Form, Champions und letzte Spiele direkt aus deinem League-Client.").size(13.5).color(MUTED));
        });
        ui.add_space(18.0);
        // Suchfeld in der Mitte
        let w = (avail - 40.0).clamp(260.0, 600.0);
        ui.horizontal(|ui| {
            ui.add_space(((avail - w) / 2.0).max(0.0));
            self.search_bar(ui, w, 50.0);
        });
        // Zuletzt gesucht: Glas-Chips, mittig in Zeilen
        let recent = self.settings.recent_searches.clone();
        if !recent.is_empty() {
            ui.add_space(14.0);
            ui.vertical_centered(|ui| ui.label(rt("ZULETZT GESUCHT").size(10.5).strong().color(MUTED)));
            ui.add_space(4.0);
            let font = FontId::proportional(12.5);
            let gals: Vec<_> = recent.iter().map(|r| ui.painter().layout_no_wrap(r.clone(), font.clone(), SUB)).collect();
            let (gap, ch) = (8.0, 30.0);
            let mut rows: Vec<Vec<usize>> = vec![Vec::new()];
            let mut rw = 0.0;
            for (i, g) in gals.iter().enumerate() {
                let cw = g.size().x + 26.0;
                if rw + cw > w && !rows.last().unwrap().is_empty() {
                    rows.push(Vec::new());
                    rw = 0.0;
                }
                rows.last_mut().unwrap().push(i);
                rw += cw + gap;
            }
            let mut pick = None;
            for row in rows {
                let total: f32 = row.iter().map(|&i| gals[i].size().x + 26.0).sum::<f32>() + gap * (row.len() as f32 - 1.0);
                let (line, _) = ui.allocate_exact_size(vec2(avail, ch), Sense::hover());
                let mut x = line.center().x - total / 2.0;
                for i in row {
                    let g = gals[i].clone();
                    let chip = Rect::from_min_size(pos2(x, line.top()), vec2(g.size().x + 26.0, ch));
                    let resp = ui.interact(chip, egui::Id::new(("recent_chip", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    let hv = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
                    liquid_glass(ui.painter(), chip, ch / 2.0, alpha(MUTED, (40.0 + hv * 40.0) as u8), hv, 0.0);
                    ui.painter().galley(chip.center() - g.size() / 2.0, g, SUB);
                    if resp.clicked() {
                        pick = Some(recent[i].clone());
                    }
                    self.drawn.search_chips += 1;
                    x = chip.right() + gap;
                }
                ui.add_space(4.0);
            }
            if let Some(q) = pick {
                self.start_search(&q);
            }
        }
        // Spieler aus deinem Spiel: kleine Karten, ein Klick öffnet das Profil
        if !others.is_empty() {
            ui.add_space(26.0);
            ui.vertical_centered(|ui| ui.label(rt("AUS DEINEM SPIEL").size(10.5).strong().color(MUTED)));
            ui.add_space(6.0);
            let gw = avail.min(1100.0);
            let cols = ((gw + 10.0) / 210.0).floor().clamp(1.0, 5.0) as usize;
            let gap = 10.0;
            let cw = (gw - gap * (cols as f32 - 1.0)) / cols as f32;
            let mut open = None;
            let allies: Vec<Slot> = others.iter().filter(|o| !s.enemies.iter().any(|e| e.puuid == o.puuid)).cloned().collect();
            let foes: Vec<Slot> = others.iter().filter(|o| s.enemies.iter().any(|e| e.puuid == o.puuid)).cloned().collect();
            let rows: Vec<&[Slot]> = allies.chunks(cols).chain(foes.chunks(cols)).collect();
            for (ri, chunk) in rows.into_iter().enumerate() {
                let (line, _) = ui.allocate_exact_size(vec2(avail, 60.0), Sense::hover());
                let x0 = line.center().x - (chunk.len() as f32 * (cw + gap) - gap) / 2.0;
                for (ci, slot) in chunk.iter().enumerate() {
                    let k = ri * cols + ci;
                    let a = self.appear(ui, ("search_card", k), 0.05 + k as f64 * 0.02, 0.25);
                    let card = Rect::from_min_size(pos2(x0 + ci as f32 * (cw + gap), line.top() + (1.0 - a) * 8.0), vec2(cw, 60.0));
                    let resp = ui.interact(card, egui::Id::new(("search_card_i", k)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    let hv = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
                    let enemy = s.enemies.iter().any(|e| e.puuid == slot.puuid);
                    let side = if enemy { LOSS } else { WIN };
                    let card = card.translate(vec2(0.0, -hv * 1.5));
                    liquid_glass(ui.painter(), card, 14.0, alpha(CARD2, (120.0 + hv * 50.0) as u8), hv, 0.0);
                    ui.painter().rect_filled(Rect::from_min_size(card.left_top() + vec2(0.0, 14.0), vec2(3.0, card.height() - 28.0)), CornerRadius::same(2), alpha(side, 200));
                    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(card.shrink2(vec2(12.0, 8.0))).layout(Layout::left_to_right(Align::Center)));
                    c.spacing_mut().item_spacing = vec2(8.0, 0.0);
                    self.champ_icon(&mut c, slot.champion, 40.0);
                    c.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.add(egui::Label::new(rt(&slot.name).size(13.0).color(TEXT)).truncate());
                        let (txt, col) = match s.stats.get(&slot.puuid) {
                            Some(StatsState::Ready(p)) => match p.main_rank() {
                                Some(r) => (r.short(), rgb(stats::tier_color(&r.tier))),
                                None => (tr("Ohne Rang"), MUTED),
                            },
                            _ => (tr("lädt …"), MUTED),
                        };
                        ui.add(egui::Label::new(RichText::new(format!("{txt} · {}", ddragon::champion_name(slot.champion))).size(11.5).color(col)).truncate());
                    });
                    self.drawn.search_cards += 1;
                    if resp.clicked() {
                        open = Some((slot.puuid.clone(), slot.name.clone()));
                    }
                }
                ui.add_space(10.0);
            }
            if let Some((p, n)) = open {
                self.open_player(&p, &n, None);
            }
        }
    }

    fn page_profile(&mut self, ui: &mut Ui, s: &Shared) {
        if s.me_puuid.is_empty() {
            section_title(ui, "Mein Profil");
            ui.label(rt("Verbinde den League-Client, um deine Statistik zu sehen.").color(MUTED));
            return;
        }
        let (p, n) = (s.me_puuid.clone(), s.me_name.clone());
        self.player_detail(ui, s, &p, &n, false);
    }

    /// Früher „Runen & Items“ (im Spiel dasselbe wie „Live“), jetzt die Champion-Builds.
    fn page_build(&mut self, ui: &mut Ui, s: &Shared) {
        self.page_champs(ui, s);
    }

    /// Bento-Raster (nach der Vorlage „Features 8“): woher Runen und Items kommen, als
    /// Glas-Kacheln mit Symbol, großer Zahl, Titel, kurzer Erklärung und kleinem Bild;
    /// breit 3 Spalten (die erste Kachel doppelt breit), sonst 2.
    fn bento(&mut self, ui: &mut Ui, s: &Shared) {
        let mut groups = [0usize; 4];
        for x in &s.db.lock().unwrap().samples {
            groups[match x.g.as_str() {
                "KIWI" => 0,
                "ARAM" => 1,
                "ARENA" => 3,
                _ => 2,
            }] += 1;
        }
        let c = &s.counters;
        // (Spalten, Symbol, Farbe, Zahl, Einheit, Titel, Text, Bild)
        let tiles: [(usize, Icon, Color32, Option<u32>, &str, &str, &str, u8); 5] = [
            (2, Icon::Build, ACCENT_LIGHT, Some(s.item_samples as u32), "Builds", "Items aus echten Spielen", "Deine Spiele, die letzten Spiele aller Mitspieler und ganze Mayhem-Spiele. Kern in Kaufreihenfolge, dazu Stiefel und 3 situative Items.", 0),
            (1, Icon::Tier, TEAL, Some(c.rune_pages), "Seiten gesetzt", "Runen & Zauber", "Riots eigene Empfehlung für Champion, Rolle und Karte – immer zum aktuellen Patch.", 1),
            (1, Icon::Sword, GOLD, None, "", "Build-Stile", "Der Standard bleibt sichtbar; einen anderen Stil wählst du je Champion per Klick.", 2),
            (1, Icon::Augment, Color32::from_rgb(0xc4, 0x9b, 0xff), Some(c.harvested_games), "ganze Mayhem-Spiele", "Augmente", "Alle zehn Spieler je Spiel; seltene Champions ergänzt durch ähnliche (≈).", 3),
            (1, Icon::Bolt, GOOD, Some(c.item_builds), "Item-Sets", "Automatisch gesetzt", "Sobald dein Champion feststeht. Andere Runenseiten und Item-Sets bleiben unberührt.", 4),
        ];
        let w = ui.available_width();
        let cols = if w >= BENTO_WIDE { 3 } else { 2 };
        let gap = 12.0;
        let cw = (w - gap * (cols as f32 - 1.0)) / cols as f32;
        let th = 172.0;
        // Plätze: von links nach rechts, neue Zeile, wenn die Kachel nicht mehr passt
        let mut places = Vec::new();
        let (mut col, mut row) = (0usize, 0usize);
        for t in &tiles {
            if col + t.0 > cols {
                col = 0;
                row += 1;
            }
            places.push((col, row));
            col += t.0;
        }
        let rows = row + 1;
        let (area, _) = ui.allocate_exact_size(vec2(w, rows as f32 * th + (rows as f32 - 1.0) * gap), Sense::hover());
        for (i, (t, &(cx, cy))) in tiles.iter().zip(&places).enumerate() {
            let (span, icon, col, value, unit, title, text, pic) = *t;
            let a = self.appear(ui, ("bento", i), i as f64 * 0.05, 0.3);
            let base = Rect::from_min_size(
                pos2(area.left() + cx as f32 * (cw + gap), area.top() + cy as f32 * (th + gap)),
                vec2(span as f32 * cw + (span as f32 - 1.0) * gap, th),
            );
            let hv = ui.ctx().animate_bool_with_time(ui.id().with(("bento_h", i)), ui.rect_contains_pointer(base), 0.15);
            let rect = base.translate(vec2(0.0, (1.0 - a) * 10.0 - hv * 2.0));
            let shown = value.map(|v| self.count(ui, ("bento_n", i), v as f32).round() as u32);
            self.drawn.bento_tiles += 1;
            let mut p = ui.painter().clone();
            p.multiply_opacity(a);
            p.add(egui::Shadow { offset: [0, 10], blur: 30, spread: 0, color: Color32::from_black_alpha(80) }.as_shape(rect, CornerRadius::same(16)));
            p.rect_filled(rect, CornerRadius::same(16), GLASS_FILL);
            p.rect_stroke(rect, CornerRadius::same(16), Stroke::new(1.0, lerp_color(Color32::from_white_alpha(GLASS_EDGE_ALPHA), alpha(col, 90), hv)), egui::StrokeKind::Inside);
            glass_light(&p, rect, 16.0);
            let p = p.with_clip_rect(rect.shrink(1.0));
            // Symbol im abgerundeten Glasquadrat
            let sq = Rect::from_min_size(rect.left_top() + vec2(16.0, 16.0), vec2(34.0, 34.0));
            liquid_glass(&p, sq, 10.0, alpha(col, 46), hv, 0.0);
            glyphs::draw(&p, sq.center(), 17.0, icon, col, hv);
            // große Zahl mit Einheit, bei den Stilen kleine Chips
            let y = rect.top() + 62.0;
            if let Some(n) = shown {
                let g = p.layout_no_wrap(n.to_string(), FontId::proportional(26.0), TEXT);
                let gw = g.size().x;
                p.galley(pos2(rect.left() + 16.0, y), g, TEXT);
                p.text(pos2(rect.left() + 22.0 + gw, y + 22.0), egui::Align2::LEFT_BOTTOM, tr(unit), FontId::proportional(12.5), MUTED);
            } else {
                let mut x = rect.left() + 16.0;
                for (k, st) in [crate::builds::BuildStyle::Ap, crate::builds::BuildStyle::Ad, crate::builds::BuildStyle::Crit, crate::builds::BuildStyle::OnHit, crate::builds::BuildStyle::Tank].iter().enumerate() {
                    let g = p.layout_no_wrap(tr(st.label()), FontId::proportional(12.0), if k == 0 { TEXT } else { SUB });
                    let chip = Rect::from_min_size(pos2(x, y + 2.0), vec2(g.size().x + 16.0, 24.0));
                    if chip.right() > rect.right() - 12.0 {
                        break;
                    }
                    liquid_glass(&p, chip, 12.0, alpha(if k == 0 { ACCENT } else { MUTED }, if k == 0 { 120 } else { 40 }), 0.0, 0.0);
                    p.galley(chip.center() - g.size() / 2.0, g, TEXT);
                    x = chip.right() + 6.0;
                }
            }
            p.text(pos2(rect.left() + 16.0, rect.top() + 100.0), egui::Align2::LEFT_TOP, tr(title), FontId::proportional(14.5), TEXT);
            let g = p.layout(tr(text), FontId::proportional(12.0), SUB, rect.width() - 32.0);
            p.galley(pos2(rect.left() + 16.0, rect.top() + 122.0), g, SUB);
            // kleines Bild oben rechts
            let tr_c = pos2(rect.right() - 46.0, rect.top() + 46.0);
            match pic {
                0 => {
                    let names = ["Mayhem", "ARAM", "Kluft", "Arena"];
                    let cols4 = [ACCENT_LIGHT, TEAL, WIN, GOLD];
                    let max = groups.iter().copied().max().unwrap_or(0).max(1) as f32;
                    let (bw, bg) = (28.0, 22.0);
                    let x0 = rect.right() - 20.0 - 4.0 * bw - 3.0 * bg;
                    let bottom = rect.top() + 74.0;
                    for k in 0..4 {
                        let x = x0 + k as f32 * (bw + bg);
                        let hgt = 6.0 + 48.0 * (groups[k] as f32 / max) * a;
                        let track = Rect::from_min_max(pos2(x, bottom - 54.0), pos2(x + bw, bottom));
                        p.rect_filled(track, CornerRadius::same(6), Color32::from_white_alpha(8));
                        liquid_glass(&p, Rect::from_min_max(pos2(x, bottom - hgt), pos2(x + bw, bottom)), 6.0, alpha(cols4[k], 150), 0.0, 0.0);
                        p.text(pos2(x + bw / 2.0, bottom + 4.0), egui::Align2::CENTER_TOP, tr(names[k]), FontId::proportional(10.5), MUTED);
                    }
                }
                1 => {
                    for (rad, a2) in [(24.0, 110u8), (16.0, 70), (8.0, 150)] {
                        p.circle_stroke(tr_c, rad, Stroke::new(1.5, alpha(col, a2)));
                    }
                    for k in 0..3 {
                        let ang = -1.2 + k as f32 * 2.1;
                        p.circle_filled(tr_c + vec2(ang.cos(), ang.sin()) * 24.0, 3.5, col);
                    }
                }
                3 => {
                    for (k, hc) in [Color32::from_rgb(0xc4, 0x9b, 0xff), GOLD, Color32::from_rgb(0xb8, 0xc0, 0xcc)].into_iter().enumerate() {
                        let c0 = tr_c + vec2((k as f32 - 1.0) * 20.0, if k == 1 { -8.0 } else { 6.0 });
                        let pts: Vec<egui::Pos2> = (0..6)
                            .map(|j| {
                                let ang = std::f32::consts::FRAC_PI_6 + j as f32 * std::f32::consts::FRAC_PI_3;
                                c0 + vec2(ang.cos(), ang.sin()) * 11.0
                            })
                            .collect();
                        p.add(egui::Shape::convex_polygon(pts, alpha(hc, 60), Stroke::new(1.3, alpha(hc, 200))));
                    }
                }
                4 => {
                    p.circle_filled(tr_c, 20.0, alpha(GOOD, 36));
                    p.circle_stroke(tr_c, 20.0, Stroke::new(1.3, alpha(GOOD, 150)));
                    let pts = vec![tr_c + vec2(-8.0, 0.5), tr_c + vec2(-2.5, 6.0), tr_c + vec2(8.5, -6.0)];
                    p.add(egui::Shape::line(pts, Stroke::new(2.4, GOOD)));
                }
                _ => {}
            }
        }
    }

    /// Fenstergröße merken (erst wenn sie eine Sekunde gleich bleibt, damit Ziehen nicht ständig speichert).
    fn remember_window_size(&mut self, ctx: &egui::Context) {
        if self.screenshot.is_some() {
            return;
        }
        let Some(r) = ctx.input(|i| i.viewport().inner_rect) else { return };
        if ctx.input(|i| i.viewport().minimized.unwrap_or(false)) {
            return;
        }
        let cur = [r.width().round(), r.height().round()];
        if cur == self.settings.window_size || cur[0] < 200.0 {
            self.pending_size = None;
            return;
        }
        match self.pending_size {
            Some((p, since)) if p == cur => {
                if since.elapsed().as_secs_f32() >= 1.0 {
                    self.settings.window_size = cur;
                    self.settings.save();
                    self.pending_size = None;
                } else {
                    ctx.request_repaint_after(std::time::Duration::from_millis(1100));
                }
            }
            _ => {
                self.pending_size = Some((cur, Instant::now()));
                ctx.request_repaint_after(std::time::Duration::from_millis(1100));
            }
        }
    }

    /// Neue Sprache übernehmen: Texte sofort, Spieldaten und News im Hintergrund neu.
    fn apply_language(&mut self) {
        crate::i18n::set_language(&self.settings.language);
        std::thread::spawn(ddragon::load_blocking);
        std::thread::spawn(crate::gamedata::load_blocking);
        self.meta.reset_language();
    }

    fn page_settings(&mut self, ui: &mut Ui) {
        section_title(ui, "Einstellungen");
        let mut changed = false;
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(46.0, 46.0), Sense::hover());
                logo(ui, rect, &self.logo_tex);
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(rt(format!("LUMA {}", crate::VERSION)).size(18.0).strong().color(TEXT));
                    ui.label(rt(crate::TAGLINE).size(12.5).color(SUB));
                    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
                    ui.label(rt(format!("Programm: {exe}")).size(11.0).color(MUTED));
                    ui.label(rt(format!("Einstellungen: {}", crate::settings::app_dir().display())).size(11.0).color(MUTED));
                    ui.label(rt(if self.autostart_on { "Autostart: eingerichtet" } else { "Autostart: aus" }).size(11.0).color(if self.autostart_on { GOOD } else { MUTED }));
                });
            });
        });
        ui.add_space(10.0);
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(rt("Sprache").size(15.0).strong().color(TEXT));
            ui.horizontal(|ui| {
                for (code, name) in crate::i18n::LANGUAGES {
                    let on = self.settings.language == code;
                    if ui.selectable_label(on, RichText::new(name).size(13.0)).clicked() && !on {
                        self.settings.language = code.to_string();
                        self.apply_language();
                        changed = true;
                    }
                }
            });
            ui.label(rt("Gilt sofort für die ganze App; Champion-, Item- und Runennamen werden in der neuen Sprache nachgeladen.").size(11.5).color(MUTED));
        });
        ui.add_space(10.0);
        changed |= self.update_card(ui);
        ui.add_space(10.0);
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(rt("Starten & Beenden").size(15.0).strong().color(TEXT));
            changed |= setting_toggle(ui, "LUMA mit dem League-Client automatisch öffnen und schließen", &mut self.settings.auto_launch);
            ui.label(rt("Öffnet LUMA mit League und schließt es 5 s danach.").size(11.5).color(MUTED));
        });
        ui.add_space(10.0);
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(rt("Spiel annehmen").size(15.0).strong().color(TEXT));
            changed |= setting_toggle(ui, "Spiele automatisch annehmen", &mut self.settings.auto_accept);
            ui.horizontal(|ui| {
                ui.label(rt("Verzögerung (Zeit zum selbst Ablehnen)").color(SUB));
                changed |= ui.add(egui::Slider::new(&mut self.settings.accept_delay, 0.0..=8.0).suffix(" s").step_by(0.5)).changed();
            });
            ui.label(rt("Lehnst du selbst ab, wird nie automatisch angenommen.").size(11.5).color(MUTED));
        });
        ui.add_space(10.0);
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(rt("Windows-Meldungen").size(15.0).strong().color(TEXT));
            changed |= setting_toggle(ui, "Meldung mit Ton, wenn LUMA im Hintergrund ist", &mut self.settings.notify_desktop);
            ui.label(rt("„Spiel gefunden!“ (die Taskleiste blinkt) und „Build gesetzt“ – nur wenn ein anderes Fenster, z. B. League, vorne ist.").size(11.5).color(MUTED));
            if self.settings.notify_desktop {
                let off = self.screenshot.is_none() && crate::notify::windows_off();
                if off {
                    ui.add_space(4.0);
                    ui.label(rt("⚠ Windows-Benachrichtigungen sind ausgeschaltet – LUMA spielt dann nur den Ton. Einschalten: Einstellungen → System → Benachrichtigungen.").size(11.5).color(GOLD));
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(rt("Probemeldung").size(11.5).color(SUB)).fill(CARD2).corner_radius(10)).clicked() {
                        crate::notify::show_async(crate::i18n::tr("LUMA – Test"), crate::i18n::tr("So sehen Meldungen von LUMA aus (Spiel gefunden, Build gesetzt)."), false);
                    }
                    if off && ui.add(egui::Button::new(rt("Windows-Einstellungen öffnen").size(11.5).color(SUB)).fill(CARD2).corner_radius(10)).clicked() {
                        let _ = std::process::Command::new("explorer").arg("ms-settings:notifications").spawn();
                    }
                });
            }
        });
        ui.add_space(10.0);
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(rt("Runen, Zauber & Items").size(15.0).strong().color(TEXT));
            changed |= setting_toggle(ui, "Runenseite automatisch setzen", &mut self.settings.auto_runes);
            changed |= setting_toggle(ui, "Beschwörerzauber mitsetzen", &mut self.settings.auto_spells);
            ui.horizontal(|ui| {
                ui.label(rt("Blitz (Flash) liegt auf").color(SUB));
                let label = match self.settings.flash_key.as_str() {
                    "D" => "Taste D",
                    "F" => "Taste F",
                    _ => "egal",
                };
                egui::ComboBox::from_id_salt("flash").selected_text(rt(label)).show_ui(ui, |ui| {
                    for (v, l) in [("", "egal"), ("D", "Taste D"), ("F", "Taste F")] {
                        changed |= ui.selectable_value(&mut self.settings.flash_key, v.to_string(), rt(l)).changed();
                    }
                });
            });
            changed |= setting_toggle(ui, "Item-Build automatisch in den Shop schreiben", &mut self.settings.auto_items);
            ui.horizontal(|ui| {
                ui.label(rt("Art").color(SUB));
                let label = if self.settings.item_method == "itemset" { "Item-Set im Client" } else { "Empfohlen-Seite im Shop" };
                egui::ComboBox::from_id_salt("itemmethod").selected_text(rt(label)).width(260.0).show_ui(ui, |ui| {
                    changed |= ui.selectable_value(&mut self.settings.item_method, "recommended".to_string(), rt("Empfohlen-Seite im Shop")).changed();
                    changed |= ui.selectable_value(&mut self.settings.item_method, "itemset".to_string(), rt("Item-Set im Client")).changed();
                });
            });
            changed |= setting_toggle(ui, "Aktuelle Runenseite ersetzen, wenn kein Platz frei ist", &mut self.settings.rune_overwrite_current);
        });
        ui.add_space(10.0);
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(rt("Mitspieler").size(15.0).strong().color(TEXT));
            changed |= setting_toggle(ui, "Statistiken aller Mitspieler automatisch laden", &mut self.settings.auto_player_stats);
            ui.horizontal(|ui| {
                ui.label(rt("Spiele pro Spieler").color(SUB));
                changed |= ui.add(egui::Slider::new(&mut self.settings.stats_games, 10..=50)).changed();
            });
            ui.label(rt("Die Anzahl wirkt ab dem nächsten Start.").size(11.5).color(MUTED));
        });
        ui.add_space(10.0);
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(rt("Verbindung").size(15.0).strong().color(TEXT));
            ui.horizontal(|ui| {
                ui.label(rt("Lockfile-Pfad (leer = automatisch)").color(SUB));
                changed |= ui.add(egui::TextEdit::singleline(&mut self.settings.lockfile_path).desired_width(300.0)).lost_focus();
            });
            ui.horizontal(|ui| {
                ui.label(rt("Community-Server (nur lesen)").color(SUB));
                changed |= ui.add(egui::TextEdit::singleline(&mut self.settings.community_url).desired_width(300.0)).lost_focus();
            });
            ui.horizontal(|ui| {
                if ui.button(tr("Einstellungen aus LUMA übernehmen")).clicked() {
                    self.settings.import_luma();
                    changed = true;
                }
            });
        });
        if changed {
            self.save_settings();
        }
    }

    fn page_log(&mut self, ui: &mut Ui, s: &Shared) {
        self.self_check_card(ui);
        ui.add_space(12.0);
        section_title(ui, "Protokoll");
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            if s.log.is_empty() {
                ui.label(rt("Noch keine Ereignisse.").color(MUTED));
            }
            for (t, msg) in s.log.iter().take(250) {
                let a = self.appear(ui, ("log", format!("{t:?}"), msg.len()), 0.0, 0.4);
                ui.horizontal(|ui| {
                    ui.multiply_opacity(a);
                    ui.add_sized([70.0, 18.0], egui::Label::new(rt(since(*t)).size(11.5).color(MUTED)));
                    let col = if msg.starts_with('✗') { LOSS } else if msg.starts_with('✓') { GOOD } else { SUB };
                    ui.label(rt(msg).size(12.5).color(col));
                });
            }
        });
        ui.add_space(8.0);
        let c = &s.counters;
        ui.label(
            rt(format!(
                "Diese Sitzung: {} angenommen · {} Runenseiten · {} Item-Builds · {} Statistiken geladen",
                c.accepted, c.rune_pages, c.item_builds, c.stats_loaded
            ))
            .size(12.0)
            .color(MUTED),
        );
    }

    /// Selbstprüfung: was sich nur mit dem echten Client prüfen lässt und ob es bei dir klappte.
    fn self_check_card(&mut self, ui: &mut Ui) {
        let entries = if self.screenshot.is_some() { crate::checks::demo() } else { crate::checks::cached() };
        section_title(ui, "Selbstprüfung");
        glass_card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(rt("LUMA hält bei deinen Spielen fest, ob diese Dinge mit dem echten League-Client geklappt haben (nur Ergebnis und Anzahlen, keine Namen).").size(12.0).color(MUTED));
            ui.add_space(6.0);
            for (key, label) in crate::checks::POINTS {
                self.drawn.self_check_rows += 1;
                let e = entries.get(key);
                ui.horizontal(|ui| {
                    let (sym, col) = match e {
                        Some(e) if e.ok => ("✓", GOOD),
                        Some(_) => ("✗", LOSS),
                        None => ("○", MUTED),
                    };
                    // feste, linksbündige Spalten
                    let cell = |ui: &mut Ui, w: f32, text: RichText| {
                        ui.allocate_ui_with_layout(vec2(w, 20.0), Layout::left_to_right(Align::Center), |ui| {
                            ui.set_min_width(w);
                            ui.add(egui::Label::new(text).truncate());
                        });
                    };
                    cell(ui, 18.0, RichText::new(sym).size(14.0).color(col));
                    cell(ui, 290.0, rt(label).size(13.0).color(TEXT));
                    match e {
                        Some(e) => {
                            cell(ui, 110.0, rt(crate::checks::ago(e.when)).size(11.5).color(MUTED));
                            fit_label(ui, &e.detail, 12.0, if e.ok { SUB } else { LOSS });
                        }
                        None => {
                            cell(ui, 110.0, RichText::new("–").size(11.5).color(MUTED));
                            fit_label(ui, "noch nicht gesehen – wird beim nächsten passenden Spiel geprüft", 12.0, MUTED);
                        }
                    }
                });
            }
        });
    }

    // ------------------------------------------------------------------
    fn icon(&mut self, ui: &mut Ui, key: &str, url: Option<String>, size: f32, fallback: &str) -> egui::Response {
        let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
        let tex = self.icons.get(key, url);
        let r = CornerRadius::same((size * 0.18) as u8);
        ui.painter().rect_filled(rect, r, CARD2);
        match tex {
            Some(t) => {
                egui::Image::from_texture((t.id(), vec2(size, size))).corner_radius(r).paint_at(ui, rect);
            }
            None => {
                ui.painter().rect_stroke(rect, r, Stroke::new(1.0, BORDER), egui::StrokeKind::Inside);
                if !fallback.is_empty() {
                    ui.painter().text(rect.center(), Align2::CENTER_CENTER, tr(&(fallback)), FontId::proportional((size * 0.34).max(9.0)), SUB);
                }
            }
        }
        resp
    }

    fn champ_icon(&mut self, ui: &mut Ui, champ: i64, size: f32) -> egui::Response {
        let name = ddragon::champion_name(champ);
        let initials: String = name.chars().filter(|c| c.is_alphabetic()).take(2).collect();
        let resp = self.icon(ui, &format!("champ_{champ}"), ddragon::champion_icon_url(champ), size, &initials);
        resp.on_hover_text(tr(&(name)))
    }
    fn item_icon(&mut self, ui: &mut Ui, id: i64, size: f32) -> egui::Response {
        let r = self.icon(ui, &format!("item_{id}"), Some(ddragon::item_icon_url(id)), size, "");
        r.on_hover_text(tr(&(ddragon::item_name(id))))
    }
    fn rune_icon(&mut self, ui: &mut Ui, id: i64, size: f32) -> egui::Response {
        let short: String = ddragon::rune_name(id).chars().take(2).collect();
        self.icon(ui, &format!("rune_{id}"), ddragon::rune_icon_url(id), size, &short)
    }
    fn spell_icon(&mut self, ui: &mut Ui, key: i64, size: f32) -> egui::Response {
        let short: String = ddragon::spell_name(key).chars().take(2).collect();
        let r = self.icon(ui, &format!("spell_{key}"), ddragon::spell_icon_url(key), size, &short);
        r.on_hover_text(tr(&(ddragon::spell_name(key))))
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
        self.remember_window_size(ui.ctx());
        // Sicherheitsnetz: Änderungen melden sich selbst (Monitor, Symbole);
        // ansonsten reicht ein Bild pro Sekunde (Uhrzeiten, Wartezeit).
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(1000));
    }
}

// ----------------------------------------------------------------------
// Bausteine

pub fn setup_style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    // Hauptschrift etwas größer; Zeilenhöhe und Breiten wachsen mit, das Layout bleibt gleich
    let mut fonts = egui::FontDefinitions::default();
    let main: Vec<String> = [egui::FontFamily::Proportional, egui::FontFamily::Monospace].iter().filter_map(|f| fonts.families.get(f).and_then(|v| v.first().cloned())).collect();
    for name in main {
        if let Some(fd) = fonts.font_data.get_mut(&name) {
            let mut d = (**fd).clone();
            d.tweak.scale *= FONT_SCALE;
            *fd = std::sync::Arc::new(d);
        }
    }
    ctx.set_fonts(fonts);
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.extreme_bg_color = Color32::from_rgb(0x0a, 0x0c, 0x10);
    v.faint_bg_color = CARD;
    v.widgets.inactive.bg_fill = CARD2;
    // Standardknöpfe: durchscheinend mit weißer Haarlinie (Glas)
    v.widgets.inactive.weak_bg_fill = Color32::from_rgba_unmultiplied(0x3a, 0x3a, 0x44, 150);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::from_white_alpha(20));
    v.widgets.hovered.bg_fill = HOVER;
    v.widgets.hovered.weak_bg_fill = Color32::from_rgba_unmultiplied(0x4a, 0x4a, 0x56, 175);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_white_alpha(42));
    v.widgets.active.bg_fill = ACCENT;
    v.selection.bg_fill = Color32::from_rgb(0x3a, 0x38, 0x8c);
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.override_text_color = Some(SUB);
    ctx.set_visuals_of(egui::Theme::Dark, v);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.button_padding = vec2(12.0, 6.0);
        s.animation_time = 0.18;
        for w in [&mut s.visuals.widgets.inactive, &mut s.visuals.widgets.hovered, &mut s.visuals.widgets.active, &mut s.visuals.widgets.noninteractive, &mut s.visuals.widgets.open] {
            w.corner_radius = CornerRadius::same(10);
        }
        s.visuals.widgets.hovered.expansion = 1.5;
        s.visuals.popup_shadow = egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(140) };
    });
}

/// Das LUMA-Zeichen (dasselbe Bild wie das Programmsymbol) mit leichtem Schein.
fn logo(ui: &Ui, rect: Rect, tex: &egui::TextureHandle) {
    ui.painter().rect_filled(rect.expand(3.5), CornerRadius::same(11), alpha(ACCENT, 22));
    ui.painter().rect_filled(rect.expand(1.5), CornerRadius::same(10), alpha(ACCENT, 40));
    egui::Image::from_texture((tex.id(), rect.size())).paint_at(ui, rect);
}

fn card_frame() -> Frame {
    Frame::NONE
        .fill(GLASS_FILL)
        .corner_radius(16)
        .inner_margin(Margin::same(14))
        .stroke(Stroke::new(1.0, Color32::from_white_alpha(GLASS_EDGE_ALPHA)))
        .shadow(egui::Shadow { offset: [0, 10], blur: 30, spread: 0, color: Color32::from_black_alpha(90) })
}

/// Glas-Karte: durchscheinende Fläche über dem ruhigen Farbgrund, Haarlinie und eine feine
/// Lichtkante oben (wie Licht, das auf Glas fällt).
pub(crate) fn glass_card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    let r = Frame::show(card_frame(), ui, add);
    glass_light(ui.painter(), r.response.rect, 16.0);
    r
}

/// Lichtkante oben an einer abgerundeten Fläche: in der Mitte am hellsten, zu den Ecken aus.
pub(crate) fn glass_light(p: &egui::Painter, rect: Rect, radius: f32) {
    if rect.width() < radius * 2.0 + 4.0 {
        return;
    }
    edge_light(p, rect.top() + 0.75, rect.left() + radius * 0.8, rect.right() - radius * 0.8, GLASS_LIGHT_ALPHA);
}

/// Sanft auslaufende Kurve (kubisch).
pub fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()), m(a.a(), b.a()))
}

/// Ruhiger Farbgrund hinter dem Glas: drei große, weich auslaufende Farbflächen (Indigo oben
/// links, Türkis rechts, Blau unten), fest stehend und ohne Bildkosten. Durch die
/// durchscheinenden Karten wirkt er wie gedämpftes Licht hinter Milchglas.
fn top_glow(ui: &Ui) {
    let r = ui.max_rect().expand2(vec2(22.0, 16.0));
    let (w, h) = (r.width(), r.height());
    let p = ui.painter();
    for (cx, cy, rad, col, a) in [
        (0.18, 0.02, 0.62, ACCENT, 34u8),
        (0.92, 0.38, 0.42, TEAL, 12),
        (0.48, 1.05, 0.55, WIN, 11),
    ] {
        soft_blob(p, egui::pos2(r.left() + w * cx, r.top() + h * cy), w.max(h) * rad, col, a);
    }
    aurora(ui, r);
}

/// Weiche runde Farbfläche: Mitte `a`, nach außen auslaufend (Fächer aus Dreiecken, 3 Ringe).
fn soft_blob(p: &egui::Painter, c: egui::Pos2, radius: f32, col: Color32, a: u8) {
    const SEG: u32 = 40;
    let rings = [(0.0_f32, 1.0_f32), (0.35, 0.72), (0.7, 0.28), (1.0, 0.0)];
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(c, alpha(col, a));
    for (k, &(f, s)) in rings.iter().enumerate().skip(1) {
        let _ = k;
        for i in 0..SEG {
            let ang = i as f32 / SEG as f32 * std::f32::consts::TAU;
            mesh.colored_vertex(c + vec2(ang.cos(), ang.sin()) * radius * f, alpha(col, (a as f32 * s) as u8));
        }
    }
    for i in 0..SEG {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % SEG);
    }
    for ring in 0..2u32 {
        let o = 1 + ring * SEG;
        for i in 0..SEG {
            let j = (i + 1) % SEG;
            mesh.add_triangle(o + i, o + j, o + SEG + i);
            mesh.add_triangle(o + j, o + SEG + j, o + SEG + i);
        }
    }
    p.add(egui::Shape::mesh(mesh));
}

/// Wie oft Aurora-Schleier, Lichtringe im Statusfeld und Glas-Knöpfe gezeichnet wurden (Selbsttest).
pub static AURORA_DRAWS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub static HERO_RINGS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub static GLASS_BUTTONS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Aurora: Wanderung der Lichtbahnen (px/s) und Deckkraft in der Ecke (von 255).
const AURORA_SPEED: f32 = 18.0;
const AURORA_ALPHA: f32 = 44.0;
/// Ab dieser Breite hat das Bento-Raster drei Spalten, sonst zwei.
const BENTO_WIDE: f32 = 720.0;

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Aurora-Schleier (nach der Vorlage „Aurora Background“): schräge, weich auslaufende
/// Lichtbahnen in Blau, Indigo und Violett, die langsam zur Seite wandern; eine runde Maske
/// von der oberen rechten Ecke lässt sie zur Mitte hin auslaufen. Reine Zierde: bewegt sich
/// nur bei aktivem Fenster, sonst steht er still.
fn aurora(ui: &Ui, r: Rect) {
    AURORA_DRAWS.fetch_add(1, Ordering::Relaxed);
    let t = if ambient_decor(ui) { ui.input(|i| i.time) as f32 } else { 0.0 };
    const COLS: [(u8, u8, u8); 5] = [(0x3b, 0x82, 0xf6), (0xa5, 0xb4, 0xfc), (0x93, 0xc5, 0xfd), (0xdd, 0xd6, 0xfe), (0x60, 0xa5, 0xfa)];
    const WIDTHS: [f32; 5] = [1.0, 0.6, 1.3, 0.75, 1.1];
    const ROWS: usize = 10;
    let (w, h) = (r.width(), r.height());
    let diag = (w * w + h * h).sqrt().max(1.0);
    let origin = r.right_top();
    let tilt = 0.18;
    let spacing = (w * 0.075).max(60.0);
    let band = spacing * 0.6;
    let shift = (t * AURORA_SPEED) % (spacing * 5.0);
    let start = r.left() - tilt * h - spacing * 5.0 + shift;
    let n = ((w + tilt * h) / spacing) as usize + 12;
    let mut mesh = egui::Mesh::default();
    for k in 0..n {
        let x0 = start + k as f32 * spacing;
        if x0 + tilt * h + band < r.left() || x0 - band > r.right() {
            continue;
        }
        let (cr, cg, cb) = COLS[k % 5];
        let bw = band * WIDTHS[k % 5];
        let strength = 0.65 + 0.35 * ((k % 5) as f32 * 1.7 + t * 0.35).sin();
        let mut row_a = [0.0f32; ROWS + 1];
        let mut any = false;
        for (j, a) in row_a.iter_mut().enumerate() {
            let y = r.top() + h * j as f32 / ROWS as f32;
            let x = x0 + tilt * (y - r.top());
            let d = (pos2(x, y) - origin).length() / diag;
            *a = AURORA_ALPHA * (1.0 - smoothstep(0.06, 0.6, d)) * strength;
            any |= *a >= 1.0;
        }
        if !any {
            continue;
        }
        let first = mesh.vertices.len() as u32;
        for (j, a) in row_a.iter().enumerate() {
            let y = r.top() + h * j as f32 / ROWS as f32;
            let x = x0 + tilt * (y - r.top());
            let c = Color32::from_rgba_unmultiplied(cr, cg, cb, *a as u8);
            mesh.colored_vertex(pos2(x - bw, y), Color32::TRANSPARENT);
            mesh.colored_vertex(pos2(x, y), c);
            mesh.colored_vertex(pos2(x + bw, y), Color32::TRANSPARENT);
        }
        for j in 0..ROWS as u32 {
            let a = first + j * 3;
            let b = a + 3;
            for c in 0..2 {
                mesh.add_triangle(a + c, a + c + 1, b + c);
                mesh.add_triangle(a + c + 1, b + c + 1, b + c);
            }
        }
    }
    ui.painter().add(egui::Shape::mesh(mesh));
}

/// Liegt der Punkt in der abgerundeten Fläche?
fn in_rounded(r: Rect, rad: f32, p: egui::Pos2) -> bool {
    if !r.contains(p) {
        return false;
    }
    let c = pos2(p.x.clamp(r.left() + rad, r.right() - rad), p.y.clamp(r.top() + rad, r.bottom() - rad));
    (p - c).length() <= rad
}

/// Lichtringe (nach der Vorlage „Shader Animation“): Ringe laufen vom Zeichen nach außen,
/// jeder in Rot, Grün und Blau leicht versetzt (Farbsaum wie ein Shader), addiert statt
/// deckend und an der Karte abgeschnitten.
fn hero_rings(card: Rect, radius: f32, c: egui::Pos2, time: f32, live: bool) -> Vec<egui::Shape> {
    const N: usize = 5;
    const SEG: usize = 96;
    let speed = if live { 0.32 } else { 0.12 };
    let max_r = card.width().max(card.height()) * 0.75;
    let mut out = Vec::new();
    for i in 0..N {
        let ph = (time * speed + i as f32 / N as f32).fract();
        let fade = (1.0 - ph).powf(1.5) * (ph * 8.0).min(1.0);
        let base_a = if live { 58.0 } else { 42.0 } * fade;
        if base_a < 1.0 {
            continue;
        }
        let rad = 34.0 + ph * max_r;
        for (k, (cr, cg, cb)) in [(1.0f32, 0.25f32, 0.35f32), (0.25, 1.0, 0.55), (0.3, 0.5, 1.0)].into_iter().enumerate() {
            let rr = rad + k as f32 * (2.0 + ph * 6.0);
            // Alpha 0 bei vormultiplizierten Farben = Licht wird addiert
            let stroke = Stroke::new(1.3, Color32::from_rgba_premultiplied((cr * base_a) as u8, (cg * base_a) as u8, (cb * base_a) as u8, 0));
            let pts: Vec<egui::Pos2> = (0..SEG)
                .map(|s| {
                    let a = s as f32 / SEG as f32 * std::f32::consts::TAU;
                    c + vec2(a.cos(), a.sin()) * rr
                })
                .collect();
            let inside: Vec<bool> = pts.iter().map(|p| in_rounded(card, radius, *p)).collect();
            let Some(first_out) = inside.iter().position(|b| !b) else {
                out.push(egui::Shape::closed_line(pts, stroke));
                continue;
            };
            let mut run = Vec::new();
            for s in 1..=SEG {
                let idx = (first_out + s) % SEG;
                if inside[idx] {
                    run.push(pts[idx]);
                } else if run.len() >= 2 {
                    out.push(egui::Shape::line(std::mem::take(&mut run), stroke));
                } else {
                    run.clear();
                }
            }
            if run.len() >= 2 {
                out.push(egui::Shape::line(run, stroke));
            }
        }
    }
    out
}

/// Feine Lichtlinie bei `y` von `l` bis `r`: in der Mitte am hellsten, zu den Enden aus.
fn edge_light(p: &egui::Painter, y: f32, l: f32, r: f32, a: u8) {
    if r - l < 4.0 {
        return;
    }
    let mid = (l + r) * 0.5;
    let mut mesh = egui::Mesh::default();
    let c = Color32::from_white_alpha(a);
    for (x, col) in [(l, Color32::TRANSPARENT), (mid, c), (r, Color32::TRANSPARENT)] {
        mesh.colored_vertex(egui::pos2(x, y - 0.5), col);
        mesh.colored_vertex(egui::pos2(x, y + 0.5), col);
    }
    for i in 0..2u32 {
        let k = i * 2;
        mesh.add_triangle(k, k + 1, k + 2);
        mesh.add_triangle(k + 1, k + 3, k + 2);
    }
    p.add(egui::Shape::mesh(mesh));
}

/// Heller Glanz in der oberen Hälfte einer abgerundeten Fläche, der nach unten ausläuft.
fn sheen(p: &egui::Painter, rect: Rect, radius: f32, a: u8) {
    const COLS: u32 = 24;
    let radius = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let half = rect.height() * 0.5;
    let top = Color32::from_white_alpha(a);
    let mut mesh = egui::Mesh::default();
    for k in 0..=COLS {
        let x = rect.left() + rect.width() * k as f32 / COLS as f32;
        let dx = (rect.left() + radius - x).max(x - (rect.right() - radius)).max(0.0);
        let yt = rect.top() + radius - (radius * radius - dx * dx).max(0.0).sqrt() + 1.0;
        let yb = (rect.top() + half).max(yt);
        mesh.colored_vertex(pos2(x, yt), top);
        mesh.colored_vertex(pos2(x, yb), Color32::TRANSPARENT);
    }
    for k in 0..COLS {
        let i = k * 2;
        mesh.add_triangle(i, i + 1, i + 2);
        mesh.add_triangle(i + 1, i + 3, i + 2);
    }
    p.add(egui::Shape::mesh(mesh));
}

/// Flüssiges Glas (nach der Vorlage „Liquid Glass Button“): weicher Schatten, getönte
/// durchscheinende Fläche `fill`, oben ein heller Glanz, der nach unten ausläuft, unten eine
/// feine Lichtkante (Spiegelung) und eine weiße Haarlinie. `hover` und `press` 0..1.
pub(crate) fn liquid_glass(p: &egui::Painter, rect: Rect, radius: f32, fill: Color32, hover: f32, press: f32) {
    let cr = CornerRadius::same(radius.round().clamp(0.0, 255.0) as u8);
    let shadow = egui::Shadow { offset: [0, (4.0 - press * 2.0) as i8], blur: (14.0 + hover * 6.0) as u8, spread: 0, color: Color32::from_black_alpha((70.0 + hover * 30.0) as u8) };
    p.add(shadow.as_shape(rect, cr));
    p.rect_filled(rect, cr, Color32::from_white_alpha((8.0 + hover * 8.0) as u8));
    p.rect_filled(rect, cr, fill);
    sheen(p, rect, radius, (34.0 + hover * 14.0 - press * 10.0) as u8);
    edge_light(p, rect.bottom() - 1.25, rect.left() + radius * 0.9, rect.right() - radius * 0.9, (28.0 + hover * 14.0) as u8);
    p.rect_stroke(rect, cr, Stroke::new(1.0, Color32::from_white_alpha((32.0 + hover * 26.0) as u8)), egui::StrokeKind::Inside);
    glass_light(p, rect, radius);
}

/// Knopf aus flüssigem Glas (Pille) in der Tönung `tint`: hellt beim Zeigen auf und gibt
/// beim Drücken leicht nach.
pub(crate) fn glass_button(ui: &mut Ui, text: RichText, tint: Color32) -> egui::Response {
    GLASS_BUTTONS.fetch_add(1, Ordering::Relaxed);
    let galley = egui::WidgetText::from(text).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Button);
    let size = vec2(galley.size().x + 28.0, (galley.size().y + 12.0).max(30.0));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let hv = ui.ctx().animate_bool_with_time(resp.id.with("lg_h"), resp.hovered(), 0.14);
        let pr = ui.ctx().animate_bool_with_time(resp.id.with("lg_p"), resp.is_pointer_button_down_on(), 0.08);
        let r = Rect::from_center_size(rect.center(), rect.size() * (1.0 - 0.03 * pr));
        liquid_glass(ui.painter(), r, r.height() / 2.0, alpha(tint, (64.0 + hv * 40.0) as u8), hv, pr);
        ui.painter().galley(r.center() - galley.size() / 2.0, galley, TEXT);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Bildrate für Daueranimationen (Puls, drehendes Zeichen).
pub const AMBIENT_MS: u64 = 33;

/// Daueranimationen: etwa 30 Bilder pro Sekunde, auch wenn das LUMA-Fenster nicht
/// aktiv ist (sonst liefen sie im Hintergrund ruckelnd mit einem Bild pro Sekunde).
/// Nur ein minimiertes Fenster zeichnet nicht.
pub fn ambient(ui: &Ui) {
    if !ui.input(|i| i.viewport().minimized.unwrap_or(false)) {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(AMBIENT_MS));
    }
}

/// Wie oft eine reine Zierde (Puls, Atmen) ein neues Bild angefordert hat (Selbsttest).
pub static DECOR_REPAINTS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Reine Zierde (pulsierender Verbindungspunkt, atmendes Statusfeld, Ring am LP-Verlauf):
/// läuft nur, solange das LUMA-Fenster aktiv ist. Im Hintergrund (z. B. während du
/// spielst) steht sie still in einer ruhigen Lage (springt also nicht, wenn LUMA ab und zu
/// neue Daten zeichnet) und LUMA zeichnet nicht dauernd neu – das spart CPU und GPU.
/// Gibt zurück, ob sie gerade läuft.
pub fn ambient_decor(ui: &Ui) -> bool {
    let (focused, minimized) = ui.input(|i| (i.viewport().focused.unwrap_or(i.focused), i.viewport().minimized.unwrap_or(false)));
    if focused && !minimized {
        DECOR_REPAINTS.fetch_add(1, Ordering::Relaxed);
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(AMBIENT_MS));
        true
    } else {
        false
    }
}

/// Schimmernder Platzhalter, solange Daten laden.
fn skeleton(ui: &mut Ui, w: f32, h: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let p = ui.painter().with_clip_rect(r);
    p.rect_filled(r, CornerRadius::same((h / 2.0) as u8), alpha(MUTED, 38));
    let time = ui.input(|i| i.time) as f32;
    let band = 46.0;
    let x = r.left() - band + (r.width() + band * 2.0) * ((time * 0.8) % 1.0);
    let mut m = egui::Mesh::default();
    let hi = Color32::from_white_alpha(34);
    for (k, (x0, x1, c0, c1)) in [(x - band, x, Color32::TRANSPARENT, hi), (x, x + band, hi, Color32::TRANSPARENT)].into_iter().enumerate() {
        let i = (k * 4) as u32;
        for (pos, c) in [(pos2(x0, r.top()), c0), (pos2(x1, r.top()), c1), (pos2(x1, r.bottom()), c1), (pos2(x0, r.bottom()), c0)] {
            m.vertices.push(egui::epaint::Vertex { pos, uv: egui::epaint::WHITE_UV, color: c });
        }
        m.indices.extend_from_slice(&[i, i + 1, i + 2, i, i + 2, i + 3]);
    }
    p.add(m);
    ambient(ui);
}

/// Schrift um diesen Faktor größer als egui-Standard (Person: besser lesbar).
pub const FONT_SCALE: f32 = 1.12;

/// Kleiner Pfeil: `o` = 0 zeigt nach rechts (zu), 1 nach unten (offen).
fn chevron(p: &egui::Painter, c: egui::Pos2, o: f32, col: Color32) {
    let ang = o * std::f32::consts::FRAC_PI_2;
    let rot = |x: f32, y: f32| c + vec2(x * ang.cos() - y * ang.sin(), x * ang.sin() + y * ang.cos());
    p.line_segment([rot(-2.0, -4.0), rot(2.0, 0.0)], Stroke::new(1.6, col));
    p.line_segment([rot(2.0, 0.0), rot(-2.0, 4.0)], Stroke::new(1.6, col));
}

/// Symbol zum Ein-/Ausklappen der Seitenleiste: Leiste mit Doppelpfeil.
fn collapse_icon(p: &egui::Painter, c: egui::Pos2, collapsed: bool, col: Color32) {
    let s = Stroke::new(1.5, col);
    let r = Rect::from_center_size(c, vec2(16.0, 14.0));
    p.rect_stroke(r, CornerRadius::same(3), s, egui::StrokeKind::Inside);
    p.line_segment([pos2(r.left() + 5.0, r.top() + 1.0), pos2(r.left() + 5.0, r.bottom() - 1.0)], s);
    let d = if collapsed { 1.0 } else { -1.0 };
    let x = r.left() + 10.5;
    p.line_segment([pos2(x - d * 1.5, c.y - 3.0), pos2(x + d * 1.5, c.y)], s);
    p.line_segment([pos2(x + d * 1.5, c.y), pos2(x - d * 1.5, c.y + 3.0)], s);
}

/// Punkt mit pulsierendem Ring (verbunden / aktiv).
fn pulse_dot(ui: &Ui, c: egui::Pos2, color: Color32, live: bool) {
    ui.painter().circle_filled(c, 4.5, color);
    if live {
        let t = if ambient_decor(ui) { (ui.input(|i| i.time) % 1.6 / 1.6) as f32 } else { 0.3 };
        ui.painter().circle_stroke(c, 4.5 + t * 6.0, Stroke::new(1.5, alpha(color, ((1.0 - t) * 200.0) as u8)));
    }
}

fn autostart_present() -> bool {
    #[cfg(windows)]
    {
        crate::autolaunch::autostart_command().is_some()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Großes Statusfeld mit Farbverlauf; `live` lässt das Zeichen sich drehen und pulsieren
/// und zeigt einen laufenden Balken (Suche, Spiel gefunden).
fn hero_ex(ui: &mut Ui, title: &str, sub: &str, color: Color32, live: bool) {
    // Suche / Spiel gefunden laufen immer flüssig; das ruhige Atmen nur bei aktivem Fenster
    let moving = if live {
        ambient(ui);
        true
    } else {
        ambient_decor(ui)
    };
    let time = if moving { ui.input(|i| i.time) as f32 } else { 0.0 };
    let bg = ui.painter().add(egui::Shape::Noop);
    let rings = ui.painter().add(egui::Shape::Noop);
    let mut badge_c = egui::Pos2::ZERO;
    let resp = Frame::NONE.corner_radius(14).inner_margin(Margin::symmetric(22, 20)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let (badge, _) = ui.allocate_exact_size(vec2(58.0, 58.0), Sense::hover());
            let breathe = if live { 0.5 + 0.5 * (time * 3.2).sin() } else { 0.5 + 0.5 * (time * 1.2).sin() };
            ui.painter().rect_filled(badge.expand(breathe * 3.0), CornerRadius::same(16), alpha(color, (30.0 + breathe * 40.0) as u8));
            ui.painter().rect_filled(badge, CornerRadius::same(14), alpha(color, 220));
            // Raute aus dem LUMA-Zeichen, dreht sich bei laufender Suche
            let c = badge.center();
            badge_c = c;
            let ang = if live { time * 1.6 } else { (time * 0.8).sin() * 0.15 };
            let pts: Vec<egui::Pos2> = (0..4)
                .map(|k| {
                    let a = ang + k as f32 * std::f32::consts::FRAC_PI_2;
                    let r = if k % 2 == 0 { 16.0 } else { 14.0 };
                    c + vec2(a.sin() * r, -a.cos() * r)
                })
                .collect();
            ui.painter().add(egui::Shape::convex_polygon(pts, Color32::WHITE, Stroke::NONE));
            ui.painter().circle_filled(c, 5.0, alpha(color, 255));
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.label(rt(if live { "LÄUFT" } else { "STATUS" }).size(11.0).strong().color(alpha(color, 200)));
                ui.label(rt(title).size(24.0).strong().color(TEXT));
                ui.label(rt(sub).size(13.5).color(SUB));
            });
        });
        if live {
            ui.add_space(10.0);
            let (track, _) = ui.allocate_exact_size(vec2(ui.available_width(), 4.0), Sense::hover());
            ui.painter().rect_filled(track, CornerRadius::same(2), alpha(color, 35));
            let w = track.width() * 0.28;
            let x = track.left() - w + (track.width() + w) * ((time * 0.6) % 1.0);
            let seg = Rect::from_min_max(pos2(x.max(track.left()), track.top()), pos2((x + w).min(track.right()), track.bottom()));
            if seg.width() > 0.0 {
                ui.painter().rect_filled(seg, CornerRadius::same(2), color);
            }
        }
    });
    let r = resp.response.rect;
    // Hintergrund: Karte mit weichem Farbschein von links nach rechts
    let left = alpha(color, 46);
    let right = alpha(color, 0);
    let inner = Rect::from_min_max(pos2(r.left() + 14.0, r.top()), pos2(r.right() - 14.0, r.bottom()));
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(inner.left_top(), left);
    mesh.colored_vertex(inner.right_top(), right);
    mesh.colored_vertex(inner.right_bottom(), right);
    mesh.colored_vertex(inner.left_bottom(), left);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    let pulse = if live { (70.0 + 60.0 * (0.5 + 0.5 * (time * 3.2).sin())) as u8 } else { 70 };
    let shapes = vec![
        egui::Shape::rect_filled(r, CornerRadius::same(14), CARD),
        egui::Shape::rect_filled(Rect::from_min_max(r.left_top(), pos2(r.left() + 14.0, r.bottom())), CornerRadius { nw: 14, sw: 14, ne: 0, se: 0 }, left),
        egui::Shape::mesh(mesh),
        egui::Shape::rect_stroke(r, CornerRadius::same(14), Stroke::new(1.0, alpha(color, pulse)), egui::StrokeKind::Inside),
    ];
    ui.painter().set(bg, egui::Shape::Vec(shapes));
    HERO_RINGS.fetch_add(1, Ordering::Relaxed);
    ui.painter().set(rings, egui::Shape::Vec(hero_rings(r.shrink(1.5), 13.0, badge_c, time, live)));
}

/// Statuspille; `flash` hebt sie nach einem Phasenwechsel kurz hervor, `live` zeigt einen pulsierenden Punkt.
fn pill_ex(ui: &mut Ui, text: &str, color: Color32, size: f32, flash: f32, live: bool) {
    Frame::NONE
        .fill(alpha(color, (38.0 + flash) as u8))
        .stroke(Stroke::new(1.0, color))
        .corner_radius(20)
        .inner_margin(Margin::symmetric(12, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if live {
                    let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                    pulse_dot(ui, r.center(), color, true);
                }
                ui.label(rt(text).size(size).strong().color(color));
            });
        });
}


fn hero(ui: &mut Ui, title: &str, sub: &str, color: Color32) {
    hero_ex(ui, title, sub, color, false);
}

fn section_title(ui: &mut Ui, t: &str) {
    ui.add_space(4.0);
    ui.label(rt(tr(t).to_uppercase()).size(12.0).strong().color(MUTED));
    ui.add_space(2.0);
}

/// Name eines Spielers mit kleiner Stufe dahinter. Passt beides nicht in die Spalte, wird der
/// Name erst kleiner geschrieben, dann ohne „#Tag“ gezeigt und erst zuletzt mit „…“ gekürzt;
/// die Stufe bleibt immer sichtbar. Der ganze Name steht dann im Tooltip.
fn name_line(ui: &mut Ui, name: &str, level: Option<&str>, color: Color32) {
    let avail = ui.available_width();
    let lv_w = level.map(|l| ui.painter().layout_no_wrap(l.to_string(), FontId::proportional(10.5), MUTED).size().x + 6.0).unwrap_or(0.0);
    let room = (avail - lv_w).max(40.0);
    let full_w = ui.painter().layout_no_wrap(name.to_string(), FontId::proportional(14.0), color).size().x;
    let mut shown = name.to_string();
    let mut size = 14.0;
    if full_w > room {
        size = fit_size(ui, name, 14.0, room);
        let small_w = ui.painter().layout_no_wrap(name.to_string(), FontId::proportional(size), color).size().x;
        if small_w > room {
            if let Some((game, _)) = name.split_once('#') {
                shown = game.to_string();
                size = fit_size(ui, &shown, 14.0, room);
            }
        }
    }
    let mut job = egui::text::LayoutJob::default();
    job.append(&shown, 0.0, egui::TextFormat { font_id: FontId::proportional(size), color, valign: Align::Center, ..Default::default() });
    job.wrap = egui::text::TextWrapping::truncate_at_width(room);
    let mut lv_job = egui::text::LayoutJob::default();
    if let Some(l) = level {
        lv_job.append(l, 0.0, egui::TextFormat { font_id: FontId::proportional(10.5), color: MUTED, valign: Align::Center, ..Default::default() });
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let r = ui.add(egui::Label::new(job));
        if shown != name {
            r.on_hover_text(name);
        }
        if level.is_some() {
            ui.add(egui::Label::new(lv_job));
        }
    });
}

fn team_header(ui: &mut Ui, title: &str, color: Color32, team: &[Slot]) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (r, _) = ui.allocate_exact_size(vec2(4.0, 18.0), Sense::hover());
        ui.painter().rect_filled(r, CornerRadius::same(2), color);
        ui.label(rt(title).size(15.0).strong().color(TEXT));
        if team.iter().any(|s| s.live.is_some()) {
            let kills: i64 = team.iter().filter_map(|s| s.live.as_ref()).map(|l| l.kills).sum();
            ui.label(rt(format!("{kills} Kills")).size(12.5).color(MUTED));
        }
    });
    ui.add_space(4.0);
}

fn pill(ui: &mut Ui, text: &str, color: Color32, size: f32) {
    Frame::NONE
        .fill(alpha(color, 38))
        .stroke(Stroke::new(1.0, color))
        .corner_radius(20)
        .inner_margin(Margin::symmetric(12, 4))
        .show(ui, |ui| {
            ui.label(rt(text).size(size).strong().color(color));
        });
}

fn chip(ui: &mut Ui, text: &str, color: Color32) {
    Frame::NONE.fill(alpha(color, 30)).corner_radius(6).inner_margin(Margin::symmetric(7, 3)).show(ui, |ui| {
        ui.label(rt(text).size(11.0).color(color));
    });
}

/// Kleinste Schrift, auf die [`fit_label`] einen zu langen Text verkleinert (Anteil der Größe).
pub const FIT_MIN: f32 = 0.8;

/// Schriftgröße, mit der `text` in `width` passt: höchstens `size`, mindestens `size * FIT_MIN`.
pub fn fit_size(ui: &Ui, text: &str, size: f32, width: f32) -> f32 {
    let w = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(size), TEXT).size().x;
    if w <= width || w <= 0.0 { size } else { (size * width / w).max(size * FIT_MIN) }
}

/// Einzeiliger Text in der verfügbaren Breite: zu lange Texte werden erst etwas kleiner
/// geschrieben (bis 80 %) und erst danach mit „…“ gekürzt (der ganze Text steht dann im Tooltip).
pub fn fit_label(ui: &mut Ui, text: &str, size: f32, color: Color32) -> egui::Response {
    let s = tr(text);
    let size = fit_size(ui, &s, size, ui.available_width());
    ui.add(egui::Label::new(RichText::new(s).size(size).color(color)).truncate())
}

fn stat_col(ui: &mut Ui, big: &str, small: &str, color: Color32, w: f32) {
    ui.allocate_ui_with_layout(vec2(w, 46.0), Layout::top_down(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.add_space(5.0);
        ui.label(rt(big).size(15.0).strong().color(color));
        ui.label(rt(small).size(10.5).color(MUTED));
    });
}

fn tile(ui: &mut Ui, label: &str, big: &str, small: &str, color: Color32) {
    Frame::NONE.fill(CARD).corner_radius(10).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
        ui.set_min_width(110.0);
        ui.vertical(|ui| {
            ui.label(rt(label).size(11.0).color(MUTED));
            ui.label(rt(big).size(20.0).strong().color(color));
            ui.label(rt(small).size(10.5).color(SUB));
        });
    });
}

fn accent_button(text: &str) -> egui::Button<'static> {
    egui::Button::new(rt(text.to_string()).size(13.5).strong().color(Color32::WHITE)).fill(ACCENT).corner_radius(8)
}

fn setting_toggle(ui: &mut Ui, label: &str, value: &mut bool) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        changed = toggle(ui, value).changed();
        ui.label(rt(label).color(SUB));
    });
    changed
}

/// Kippschalter (an/aus).
pub fn toggle(ui: &mut Ui, on: &mut bool) -> egui::Response {
    let size = vec2(36.0, 20.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let h = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
    if t > 0.0 {
        ui.painter().rect_filled(rect.expand(2.5 * t), CornerRadius::same(12), alpha(ACCENT, (t * 35.0) as u8));
    }
    ui.painter().rect_filled(rect, CornerRadius::same(10), lerp_color(Color32::from_rgb(0x3a, 0x42, 0x56), ACCENT, t));
    let x = egui::lerp((rect.left() + 10.0)..=(rect.right() - 10.0), t);
    ui.painter().circle_filled(pos2(x, rect.center().y), 7.0 + h, Color32::WHITE);
    resp
}

fn wr_color(wr: f32) -> Color32 {
    if wr >= 60.0 {
        GOOD
    } else if wr >= 50.0 {
        WIN
    } else if wr >= 45.0 {
        SUB
    } else {
        LOSS
    }
}

fn kda_color(k: f32) -> Color32 {
    if k >= 4.0 {
        GOLD
    } else if k >= 3.0 {
        GOOD
    } else if k >= 2.0 {
        SUB
    } else {
        LOSS
    }
}

fn avg(sum: i64, n: usize) -> f32 {
    if n == 0 {
        0.0
    } else {
        sum as f32 / n as f32
    }
}

pub fn ago(ms: i64) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
    let mins = ((now - ms) / 60_000).max(0);
    if mins < 60 {
        format!("vor {mins} min")
    } else if mins < 60 * 24 {
        format!("vor {} Std", mins / 60)
    } else {
        format!("vor {} Tg", mins / 60 / 24)
    }
}

fn since(t: Instant) -> String {
    let s = t.elapsed().as_secs();
    if s < 60 {
        format!("vor {s} s")
    } else if s < 3600 {
        format!("vor {} min", s / 60)
    } else {
        format!("vor {} Std", s / 3600)
    }
}

/// 12345 → "12.345"
fn thousands(n: i64) -> String {
    let s = n.abs().to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(ch);
    }
    if n < 0 { format!("-{out}") } else { out }
}
