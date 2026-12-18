//! Schnellsuche (Strg+K): ein Feld für alles – Seiten öffnen, Champions nachschlagen, Spieler
//! suchen, häufige Schalter umlegen. Ganz mit der Tastatur bedienbar (Pfeile, Enter, Esc).

use super::*;

/// So viele Champions, zuletzt gesuchte Namen und Zeilen insgesamt zeigt die Liste.
const MAX_CHAMPS: usize = 8;
const MAX_RECENT: usize = 4;
const ROW_H: f32 = 36.0;
const WIDTH: f32 = 580.0;

#[derive(Default)]
pub struct Palette {
    pub open: bool,
    pub query: String,
    sel: usize,
    focus: bool,
    /// Suchtext des letzten Bildes: ändert er sich, springt die Auswahl nach oben.
    last: String,
}

impl Palette {
    pub fn show(&mut self) {
        *self = Palette { open: true, focus: true, ..Default::default() };
    }
    pub fn toggle(&mut self) {
        if self.open { self.open = false } else { self.show() }
    }
}

#[derive(Clone, PartialEq, Debug)]
enum Act {
    Go(Page),
    Champ(i64),
    Player(String),
    AutoAccept,
    ApplyBuild,
    Collapse,
    Language,
    Refresh,
}

struct Row {
    group: &'static str,
    label: String,
    hint: String,
    icon: Option<Icon>,
    act: Act,
    /// Stellen der getroffenen Buchstaben im Text.
    at: Vec<usize>,
}

impl App {
    /// Feld oben in der Seitenleiste, das die Schnellsuche öffnet (eingeklappt nur die Lupe).
    pub(super) fn palette_button(&mut self, ui: &mut Ui, c: f32) {
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tr("Schnellsuche: Seiten, Champions, Spieler und Schalter"));
        let h = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.1);
        let p = ui.painter().with_clip_rect(rect);
        p.rect_filled(rect, CornerRadius::same(R), lerp_color(BG, CARD, h));
        p.rect_stroke(rect, CornerRadius::same(R), Stroke::new(1.0, lerp_color(HAIRLINE, BORDER, h)), egui::StrokeKind::Inside);
        let x = rect.left() + 16.0 + c * (rect.width() / 2.0 - 16.0);
        glyphs::draw(&p, pos2(x, rect.center().y), 14.0, Icon::Search, lerp_color(MUTED, TEXT, h), 0.0);
        let a = (1.0 - c * 1.6).clamp(0.0, 1.0);
        if a > 0.0 {
            p.text(pos2(rect.left() + 34.0, rect.center().y), Align2::LEFT_CENTER, tr("Schnellsuche"), FontId::proportional(13.5), alpha(MUTED, (a * 255.0) as u8));
            p.text(pos2(rect.right() - 10.0, rect.center().y), Align2::RIGHT_CENTER, tr("Strg K"), FontId::proportional(11.5), alpha(MUTED, (a * 200.0) as u8));
        }
        if resp.clicked() {
            self.palette.show();
        }
    }

    fn palette_rows(&self, s: &Shared) -> Vec<Row> {
        let raw = self.palette.query.trim();
        let q = ddragon::normalize(raw);
        let mut rows = Vec::new();
        // Riot-ID eingetippt: der Spieler ist gemeint, also zuerst
        let player = (!raw.is_empty()).then(|| if raw.contains('#') { raw.to_string() } else { format!("{raw}#{}", self.default_tag()) });
        let player_row = |id: String| Row { group: "Spieler", label: tr(format!("Spieler „{id}“ suchen")), hint: String::new(), icon: Some(Icon::Profile), act: Act::Player(id), at: Vec::new() };
        if raw.contains('#') {
            rows.extend(player.clone().map(player_row));
        }
        let pages: [(Page, Icon, &str); 11] = [
            (Page::Live, Icon::Live, "Live"),
            (Page::Search, Icon::Search, "Spieler suchen"),
            (Page::Profile, Icon::Profile, "Mein Profil"),
            (Page::Build, Icon::Build, "Champions"),
            (Page::PickBan, Icon::PickBan, "Pick & Ban"),
            (Page::TierList, Icon::Tier, "Tier-Liste"),
            (Page::Augments, Icon::Augment, "Augmente"),
            (Page::Tft, Icon::Tft, "TFT-Items"),
            (Page::News, Icon::News, "News"),
            (Page::Settings, Icon::Settings, "Einstellungen"),
            (Page::Log, Icon::Log, "Protokoll"),
        ];
        let pages = pages.map(|(p, i, l)| (p, i, tr(l)));
        let on = |b: bool| tr(if b { "an" } else { "aus" });
        let mut actions = vec![
            (Act::AutoAccept, Icon::Live, tr("Spiele automatisch annehmen"), on(self.settings.auto_accept)),
            (Act::Collapse, Icon::Sidebar, tr(if self.settings.nav_collapsed { "Seitenleiste ausklappen" } else { "Seitenleiste einklappen" }), tr("Strg B")),
            (Act::Language, Icon::Language, if crate::i18n::is_en() { "Auf Deutsch umstellen".into() } else { "Switch to English".into() }, String::new()),
            (Act::Refresh, Icon::Bolt, tr("Spieldaten jetzt aktualisieren"), format!("Patch {}", ddragon::version())),
        ];
        if s.build.as_ref().is_some_and(|b| !b.info_only) {
            actions.insert(0, (Act::ApplyBuild, Icon::Build, tr("Runen und Items jetzt setzen"), String::new()));
        }
        // eine Suche über alles: erst genaue Teile, dann Buchstabenfolgen, dann Tippfehler
        let champs: Vec<(i64, String)> = ddragon::with(|d| d.champions.values().map(|c| (c.key, c.name.clone())).collect());
        let recent = &self.settings.recent_searches;
        let all = pages.iter().map(|p| p.2.as_str()).chain(actions.iter().map(|a| a.2.as_str())).chain(recent.iter().map(|r| r.as_str())).chain(champs.iter().map(|c| c.1.as_str()));
        let finder = crate::find::Finder::new(raw, all);
        for (page, icon, label) in pages {
            if let Some((_, at)) = finder.hit(&label) {
                rows.push(Row { at, group: "Seiten", label, hint: if page == self.page { tr("offen") } else { String::new() }, icon: Some(icon), act: Act::Go(page) });
            }
        }
        for (act, icon, label, hint) in actions {
            if let Some((_, at)) = finder.hit(&label) {
                rows.push(Row { at, group: "Aktionen", label, hint, icon: Some(icon), act });
            }
        }
        for (r, at) in recent.iter().filter_map(|r| finder.hit(r).map(|h| (r, h.1))).take(MAX_RECENT) {
            rows.push(Row { at, group: "Zuletzt gesucht", label: r.clone(), hint: String::new(), icon: Some(Icon::Profile), act: Act::Player(r.clone()) });
        }
        if !q.is_empty() {
            for (k, name, at) in finder.rank(champs).into_iter().take(MAX_CHAMPS) {
                rows.push(Row { at, group: "Champions", label: name, hint: tr("Builds"), icon: None, act: Act::Champ(k) });
            }
            if !raw.contains('#') {
                rows.extend(player.map(player_row));
            }
        }
        rows
    }

    pub(super) fn draw_palette(&mut self, ctx: &egui::Context, s: &Shared) {
        if !self.palette.open {
            return;
        }
        // Tasten nehmen, bevor das Textfeld sie bekommt
        let none = egui::Modifiers::NONE;
        let (down, up, enter, esc) = ctx.input_mut(|i| (i.consume_key(none, egui::Key::ArrowDown), i.consume_key(none, egui::Key::ArrowUp), i.consume_key(none, egui::Key::Enter), i.consume_key(none, egui::Key::Escape)));
        if esc {
            self.palette.open = false;
            return;
        }
        if self.palette.query != self.palette.last {
            self.palette.last = self.palette.query.clone();
            self.palette.sel = 0;
        }
        let rows = self.palette_rows(s);
        let n = rows.len();
        if n > 0 {
            if down {
                self.palette.sel = (self.palette.sel + 1) % n;
            }
            if up {
                self.palette.sel = (self.palette.sel + n - 1) % n;
            }
            self.palette.sel = self.palette.sel.min(n - 1);
        }
        self.drawn.palette_rows = n;
        let mut run = (enter && n > 0).then(|| rows[self.palette.sel].act.clone());
        let moved = ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO);
        let keys = down || up;
        let screen = ctx.content_rect();
        let width = WIDTH.min(screen.width() - 40.0);
        let id = egui::Id::new("luma_palette");
        let modal = egui::Modal::new(id)
            .area(egui::Modal::default_area(id).anchor(Align2::CENTER_TOP, vec2(0.0, (screen.height() * 0.13).min(110.0))))
            .backdrop_color(Color32::from_black_alpha(150))
            .frame(Frame::NONE.fill(CARD).stroke(Stroke::new(1.0, BORDER)).corner_radius(R_CARD).inner_margin(Margin::same(8)))
            .show(ctx, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 0.0;
                let (row, _) = ui.allocate_exact_size(vec2(width, 44.0), Sense::hover());
                field(ui.painter(), row, 1.0);
                let inner = Rect::from_min_max(pos2(row.left() + 38.0, row.top()), pos2(row.right() - 10.0, row.bottom()));
                let mut c = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(Layout::left_to_right(Align::Center)));
                let r = c.add(
                    egui::TextEdit::singleline(&mut self.palette.query)
                        .id(id.with("field"))
                        .hint_text(tr("Seite, Champion oder Spieler …"))
                        .frame(Frame::NONE)
                        .font(FontId::proportional(16.0))
                        .text_color(TEXT)
                        .desired_width(inner.width()),
                );
                if std::mem::take(&mut self.palette.focus) || !r.has_focus() {
                    r.request_focus();
                }
                ui.add_space(6.0);
                ScrollArea::vertical().id_salt("palette_scroll").max_height((screen.height() * 0.6).min(470.0)).show(ui, |ui| {
                    let mut group = "";
                    for (i, row) in rows.iter().enumerate() {
                        if row.group != group {
                            group = row.group;
                            let (g, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
                            ui.painter().text(pos2(g.left() + 10.0, g.center().y + 2.0), Align2::LEFT_CENTER, tr(group), bold(12.0), MUTED);
                        }
                        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                        if resp.hovered() && moved {
                            self.palette.sel = i;
                        }
                        let sel = self.palette.sel == i;
                        if sel {
                            ui.painter().rect_filled(rect, CornerRadius::same(R), CARD2);
                            if keys {
                                ui.scroll_to_rect(rect, None);
                            }
                        }
                        let ic = Rect::from_center_size(pos2(rect.left() + 22.0, rect.center().y), vec2(24.0, 24.0));
                        match (&row.act, row.icon) {
                            (Act::Champ(k), _) => {
                                let mut c = ui.new_child(egui::UiBuilder::new().max_rect(ic));
                                self.icon(&mut c, &format!("champ_{k}"), ddragon::champion_icon_url(*k), 24.0, "");
                            }
                            (_, Some(icon)) => glyphs::draw(ui.painter(), ic.center(), 15.0, icon, if sel { ACCENT } else { MUTED }, 0.0),
                            _ => {}
                        }
                        let g = marked(ui.painter(), &row.label, &row.at, 14.0, if sel { TEXT } else { SUB }, sel);
                        ui.painter().galley(pos2(rect.left() + 44.0, rect.center().y - g.size().y / 2.0), g, SUB);
                        if !row.hint.is_empty() {
                            ui.painter().text(pos2(rect.right() - 12.0, rect.center().y), Align2::RIGHT_CENTER, &row.hint, FontId::proportional(12.5), MUTED);
                        }
                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            run = Some(row.act.clone());
                        }
                    }
                });
                ui.add_space(8.0);
                rule(ui);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    ui.label(rt("Pfeiltasten wählen · Enter öffnet · Esc schließt").size(12.0).color(MUTED));
                });
            });
        if modal.should_close() {
            self.palette.open = false;
        }
        if let Some(a) = run {
            self.palette.open = false;
            self.palette_run(a);
        }
    }

    fn palette_run(&mut self, act: Act) {
        match act {
            Act::Go(p) => self.page = p,
            Act::Champ(c) => {
                self.page = Page::Build;
                self.open_champ(c);
            }
            Act::Player(id) => self.start_search(&id),
            Act::AutoAccept => {
                self.settings.auto_accept = !self.settings.auto_accept;
                self.save_settings();
            }
            Act::ApplyBuild => self.send(Cmd::ApplyBuild),
            Act::Refresh => {
                crate::freshen::request_now();
                self.page = Page::Settings;
            }
            Act::Collapse => {
                self.settings.nav_collapsed = !self.settings.nav_collapsed;
                self.save_settings();
            }
            Act::Language => {
                self.settings.language = if crate::i18n::is_en() { "de" } else { "en" }.to_string();
                self.apply_language();
                self.save_settings();
            }
        }
    }
}
