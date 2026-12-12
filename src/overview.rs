//! Übersicht der Live-Seite (Championauswahl und Spiel) im Aufbau der alten LUMA:
//! oben ein Banner mit dem Champion („DU SPIELST …“), darunter nur das, was im
//! jeweiligen Modus zählt – ARAM: Mayhem die besten Augmente, Kluft Runen & Zauber –
//! und daneben der empfohlene Build in Kaufreihenfolge. Die Spieler folgen danach.

use super::*;
use crate::meta;

/// Ab dieser Breite stehen die beiden Karten nebeneinander.
const TWO_COLUMNS_FROM: f32 = 760.0;
/// Augmente je Seltenheit in der Übersicht.
const OVERVIEW_AUGMENTS: usize = 5;

impl App {
    /// Banner, modus-passende Karte und Build. Ohne Champion: Hinweiskarte.
    pub(super) fn game_overview(&mut self, ui: &mut Ui, s: &Shared) {
        let Some(b) = s.build.clone() else {
            self.build_placeholder(ui);
            return;
        };
        self.drawn.overview = true;
        self.drawn.build_card = true;
        // Reihenfolge: Build und Runen stehen über den Spielern
        self.drawn.overview_first = self.drawn.player_rows == 0;
        self.champion_banner(ui, &b);
        ui.add_space(12.0);
        let group = b.group.as_str();
        // Was neben dem Build steht: Mayhem → Augmente, Kluft → Runen & Zauber, sonst nichts
        let side: Option<u8> = match group {
            "KIWI" => Some(0),
            "SR" => Some(1),
            _ => None,
        };
        let w = ui.available_width();
        match side {
            Some(kind) if w >= TWO_COLUMNS_FROM => {
                let gap = 14.0;
                let build_w = ((w - gap) * 0.46).max(340.0);
                let side_w = w - gap - build_w;
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.allocate_ui_with_layout(vec2(side_w, 0.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(side_w);
                        self.side_card(ui, &b, kind);
                    });
                    ui.add_space(gap);
                    ui.allocate_ui_with_layout(vec2(build_w, 0.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(build_w);
                        self.recommended_build(ui, &b);
                    });
                });
            }
            Some(kind) => {
                // schmal: erst der Build, dann Runen bzw. Augmente
                self.recommended_build(ui, &b);
                ui.add_space(12.0);
                self.side_card(ui, &b, kind);
            }
            None => self.recommended_build(ui, &b),
        }
        if !b.messages.is_empty() {
            ui.add_space(8.0);
            Frame::NONE.fill(CARD).corner_radius(10).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                for (ok, m) in &b.messages {
                    ui.add(egui::Label::new(rt(format!("{} {}", if *ok { "✓" } else { "✗" }, tr(m))).size(12.0).color(if *ok { GOOD } else { LOSS })).wrap());
                }
            });
        }
    }

    fn side_card(&mut self, ui: &mut Ui, b: &BuildState, kind: u8) {
        if kind == 0 {
            self.overview_augments(ui, b.champion);
        } else {
            self.overview_runes(ui, b);
        }
    }

    /// „DU SPIELST Champion“ mit Splash-Bild, Modus und Stand des Builds.
    fn champion_banner(&mut self, ui: &mut Ui, b: &BuildState) {
        let t = self.appear(ui, ("banner", b.champion), 0.0, 0.18);
        let h = 104.0;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
        let rad = CornerRadius::same(14);
        let p = ui.painter().with_clip_rect(rect);
        p.rect_filled(rect, rad, CARD);
        // Splash rechts, nach links in die Karte auslaufend
        let splash_id = ddragon::champion(b.champion).map(|c| c.id).unwrap_or_default();
        let tex = if splash_id.is_empty() { None } else { self.icons.get(&format!("splash_{}", b.champion), Some(ddragon::champion_splash_url(&splash_id))) };
        if let Some(tex) = tex {
            let img = tex.resolution_vec2();
            let area = Rect::from_min_max(pos2(rect.left() + rect.width() * 0.32, rect.top()), rect.max).translate(vec2((1.0 - t) * 36.0, 0.0));
            // Bildausschnitt mit dem Seitenverhältnis des Bereichs (Gesichter sitzen meist im oberen Drittel)
            let (aw, ah) = (area.width(), area.height());
            let scale = (aw / img.x).max(ah / img.y);
            let (uw, vh) = ((aw / scale) / img.x, (ah / scale) / img.y);
            let u0 = (1.0 - uw) * 0.5;
            let v0 = ((1.0 - vh) * 0.32).max(0.0);
            let tint = Color32::from_white_alpha((235.0 * t) as u8);
            let mut mesh = egui::Mesh::with_texture(tex.id());
            mesh.add_rect_with_uv(area, Rect::from_min_size(pos2(u0, v0), vec2(uw, vh)), tint);
            p.add(mesh);
            // Verlauf: links deckend, rechts durchsichtig
            let mut g = egui::Mesh::default();
            let (l, r) = (alpha(CARD, 255), alpha(CARD, 70));
            let i = g.vertices.len() as u32;
            for (pos, c) in [(area.left_top(), l), (area.right_top(), r), (area.right_bottom(), r), (area.left_bottom(), l)] {
                g.vertices.push(egui::epaint::Vertex { pos, uv: egui::epaint::WHITE_UV, color: c });
            }
            g.indices.extend_from_slice(&[i, i + 1, i + 2, i, i + 2, i + 3]);
            p.add(g);
        }
        // Akzentkante links
        p.rect_filled(Rect::from_min_size(rect.min, vec2(4.0, h)), CornerRadius { nw: 14, sw: 14, ne: 0, se: 0 }, alpha(ACCENT, (255.0 * t) as u8));
        p.rect_stroke(rect, rad, Stroke::new(1.0, HAIRLINE), egui::StrokeKind::Inside);

        let inner = rect.shrink2(vec2(18.0, 14.0)).translate(vec2(0.0, (1.0 - t) * 6.0));
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(Layout::left_to_right(Align::Center)));
        c.multiply_opacity(t);
        let icon = self.champ_icon(&mut c, b.champion, 64.0);
        c.painter().rect_stroke(icon.rect, CornerRadius::same(11), Stroke::new(1.5, alpha(ACCENT_LIGHT, 160)), egui::StrokeKind::Outside);
        c.add_space(10.0);
        c.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            ui.label(rt("DU SPIELST").size(11.0).strong().color(MUTED));
            ui.label(rt(ddragon::champion_name(b.champion)).size(23.0).strong().color(TEXT));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                chip(ui, group_label(&b.group), ACCENT_LIGHT);
                if b.group == "SR" && !b.position.is_empty() {
                    chip(ui, position_label(&b.position), SUB);
                }
                let (txt, col) = if b.info_only {
                    ("Empfehlung für dieses Spiel", MUTED)
                } else if b.applied {
                    ("✓ automatisch gesetzt", GOOD)
                } else if b.preview {
                    ("Vorschau – wird beim Festlegen gesetzt", MUTED)
                } else {
                    ("wird gleich gesetzt …", MUTED)
                };
                chip(ui, txt, col);
            });
        });
        c.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if !b.info_only && ui.add(egui::Button::new(rt("Jetzt setzen").size(13.0).strong().color(TEXT)).fill(alpha(CARD2, 230)).corner_radius(8).min_size(vec2(0.0, 30.0))).clicked() {
                self.send(Cmd::ApplyBuild);
            }
            if let Some((a, s2)) = b.runes.as_ref().and_then(|r| r.spells) {
                ui.add_space(8.0);
                self.spell_icon(ui, s2, 30.0);
                self.spell_icon(ui, a, 30.0);
            }
        });
    }

    /// „Empfohlener Build“: Kern-Items nummeriert in Kaufreihenfolge, dann situativ und Stiefel.
    fn recommended_build(&mut self, ui: &mut Ui, b: &BuildState) {
        let t = self.appear(ui, ("ov_build", b.champion), 0.04, 0.18);
        ui.scope(|ui| {
            ui.multiply_opacity(t);
            glass_card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(rt(format!("Empfohlener Build · {}", ddragon::champion_name(b.champion))).size(15.5).strong().color(TEXT)).truncate());
                ui.add_space(8.0);
                let Some(plan) = b.items.as_ref().filter(|p| !p.is_empty()) else {
                    ui.add(egui::Label::new(rt(format!("Noch keine Item-Daten für {} – das Spiel zeigt seine eigene Empfehlung.", ddragon::champion_name(b.champion))).size(12.5).color(MUTED)).wrap());
                    return;
                };
                if plan.styles.len() >= 2 {
                    self.style_chips(ui, b.champion, plan);
                    ui.add_space(10.0);
                }
                // Items blenden neu ein, wenn du einen Stil wählst (nicht, wenn nur neue Daten kommen)
                let key = self.settings.build_styles.get(&b.champion.to_string()).cloned().unwrap_or_default();
                let ti = self.appear(ui, ("ov_items", b.champion, key), 0.0, 0.28);
                ui.scope(|ui| {
                    ui.multiply_opacity(ti);
                    let shift = egui::emath::TSTransform::from_translation(vec2((1.0 - ti) * 18.0, 0.0));
                    ui.with_visual_transform(shift, |ui| {
                        if !plan.core.is_empty() {
                            small_caps(ui, "KERN · IN DIESER REIHENFOLGE");
                            self.core_items(ui, &plan.core);
                        }
                        if !plan.situational.is_empty() {
                            ui.add_space(10.0);
                            small_caps(ui, "DANACH / SITUATIV");
                            self.item_grid(ui, &plan.situational);
                        }
                        if let Some(boots) = &plan.boots {
                            ui.add_space(10.0);
                            small_caps(ui, "STIEFEL");
                            self.item_grid(ui, std::slice::from_ref(boots));
                        }
                    });
                });
                // Anderer Stil gewählt: der Standard bleibt zum Vergleich sichtbar
                if plan.custom_style() && !plan.standard_core.is_empty() {
                    ui.add_space(10.0);
                    self.standard_row(ui, b.champion, plan);
                }
                ui.add_space(8.0);
                let champ = ddragon::champion_name(b.champion);
                let mut foot = match plan.style {
                    Some(st) if plan.custom_style() => tr(format!("{:.0} Spiele mit {}-Build auf {champ}", plan.style_games, tr(st.label()))),
                    _ => format!("{} Spiele auf {champ}", plan.games),
                };
                if plan.similar {
                    foot += &tr(" + ähnliche Champions");
                }
                ui.add(egui::Label::new(rt(foot).size(11.5).color(MUTED)).truncate());
            });
        });
        self.drawn.overview_items = b.items.as_ref().map_or(0, |p| p.core.len() + p.situational.len() + p.boots.iter().count());
    }

    /// Build-Stile als Chips: der Standard (häufigster Stil) zuerst und markiert, dann die
    /// anderen, die auf dem Champion oft genug gespielt werden. Der gewählte leuchtet auf;
    /// ein Klick wählt ihn (der Standard setzt die Wahl zurück).
    pub(super) fn style_chips(&mut self, ui: &mut Ui, champ: i64, plan: &crate::builds::ItemPlan) {
        small_caps(ui, "BUILD-STIL");
        let mut pick: Option<Option<String>> = None;
        // eine Einblendung für die ganze Reihe, gestaffelt je Chip (ein neu dazukommender Stil
        // blendet nicht erneut ein)
        let t0 = self.appear(ui, ("stylechips", champ), 0.06, 0.35);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for (i, o) in plan.styles.iter().enumerate() {
                self.drawn.style_chips += 1;
                let standard = plan.standard == Some(o.style);
                let sel = plan.style == Some(o.style);
                let lag = 0.18 * i as f32;
                let t = (t0 * (1.0 + lag) - lag).clamp(0.0, 1.0);
                let label = tr(o.style.label());
                let sub = if standard { format!("{} · {:.0} %", tr("Standard"), o.winrate()) } else { format!("{:.0} %", o.winrate()) };
                let g1 = ui.painter().layout_no_wrap(label.clone(), FontId::proportional(13.0), TEXT);
                let g2 = ui.painter().layout_no_wrap(sub.clone(), FontId::proportional(10.5), MUTED);
                let size = vec2(g1.size().x + g2.size().x + 30.0, 28.0);
                let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                let s = ui.ctx().animate_bool_with_time(egui::Id::new(("stylesel", champ, o.style.key())), sel, 0.18);
                let h = ui.ctx().animate_bool_with_time(egui::Id::new(("stylehov", champ, o.style.key())), resp.hovered(), 0.12);
                let r = rect.translate(vec2(0.0, -h * 1.5 + (1.0 - t) * 6.0));
                let p = ui.painter().clone().with_clip_rect(ui.clip_rect());
                let op = |c: Color32| c.gamma_multiply(t);
                p.rect_filled(r, CornerRadius::same(14), op(lerp_color(lerp_color(CARD2, HOVER, h), lerp_color(CARD2, ACCENT, 0.32), s)));
                p.rect_stroke(r, CornerRadius::same(14), Stroke::new(1.0 + s * 0.4, op(alpha(if sel { ACCENT_LIGHT } else { SUB }, (40.0 + s * 170.0 + h * 50.0) as u8))), egui::StrokeKind::Inside);
                // Punkt links: gefüllt = gewählt, Ring = Standard
                let dot = egui::pos2(r.left() + 12.0, r.center().y);
                p.circle_stroke(dot, 3.6, Stroke::new(1.2, op(if standard { GOLD } else { MUTED })));
                if s > 0.01 {
                    p.circle_filled(dot, 2.4 * s, op(ACCENT_LIGHT));
                }
                p.text(egui::pos2(r.left() + 21.0, r.center().y), Align2::LEFT_CENTER, &label, FontId::proportional(13.0), op(lerp_color(SUB, TEXT, s.max(h))));
                p.text(egui::pos2(r.left() + 25.0 + g1.size().x, r.center().y + 0.5), Align2::LEFT_CENTER, &sub, FontId::proportional(10.5), op(if standard { GOLD } else { wr_color(o.winrate() as f32) }));
                let tip = format!("{}\n{}\n{}", tr(format!("{}-Build", label)), tr(o.style.hint()), tr(format!("{:.0} Spiele · {:.0} % Siege", o.games, o.winrate())));
                let tip = if standard { format!("{tip}\n{}", tr("Standard: der häufigste Build auf diesem Champion")) } else { tip };
                if resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !sel {
                    pick = Some(if standard { None } else { Some(o.style.key().to_string()) });
                }
            }
        });
        if let Some(choice) = pick {
            self.choose_style(champ, choice);
        }
    }

    /// Stil merken (je Champion) und dem Hintergrund-Teil sagen, damit er die Items neu setzt.
    fn choose_style(&mut self, champ: i64, style: Option<String>) {
        match &style {
            Some(k) => {
                self.settings.build_styles.insert(champ.to_string(), k.clone());
            }
            None => {
                self.settings.build_styles.remove(&champ.to_string());
            }
        }
        // im Prüfbild und in der Demo nichts dauerhaft speichern
        if self.screenshot.is_none() && !self.settings.demo {
            self.settings.save();
        }
        self.send(Cmd::BuildStyle { champ, style });
    }

    /// Kleine Zeile mit dem Standard-Kern, wenn ein anderer Stil gewählt ist; Klick wechselt zurück.
    fn standard_row(&mut self, ui: &mut Ui, champ: i64, plan: &crate::builds::ItemPlan) {
        self.drawn.standard_row = true;
        let label = plan.standard.map_or(String::new(), |s| tr(s.label()));
        let mut back = false;
        Frame::NONE.fill(CARD2).corner_radius(8).inner_margin(Margin::symmetric(8, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(rt(format!("{} ({label})", tr("Standard"))).size(11.5).strong().color(GOLD));
                for id in &plan.standard_core {
                    let r = self.item_icon(ui, *id, 24.0);
                    r.on_hover_text(ddragon::item_name(*id));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(egui::Button::new(rt("Zurück zum Standard").size(11.5).color(ACCENT_LIGHT)).fill(CARD)).clicked() {
                        back = true;
                    }
                });
            });
        });
        if back {
            self.choose_style(champ, None);
        }
    }

    /// Kern-Items: Bild mit Nummer, Pfeil dazwischen, Name darunter (bis zu zwei Zeilen).
    fn core_items(&mut self, ui: &mut Ui, core: &[crate::builds::ItemPick]) {
        let n = core.len().max(1) as f32;
        let arrow = 18.0;
        let cell = ((ui.available_width() - arrow * (n - 1.0)) / n).clamp(64.0, 120.0);
        let icon = (cell * 0.5).clamp(38.0, 52.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for (i, p) in core.iter().enumerate() {
                if i > 0 {
                    ui.allocate_ui_with_layout(vec2(arrow, icon), Layout::centered_and_justified(egui::Direction::LeftToRight), |ui| {
                        ui.label(rt("→").size(15.0).color(MUTED));
                    });
                }
                ui.allocate_ui_with_layout(vec2(cell, 0.0), Layout::top_down(Align::Center), |ui| {
                    ui.set_width(cell);
                    ui.spacing_mut().item_spacing.y = 4.0;
                    let r = self.item_icon(ui, p.id, icon);
                    let icon_rect = r.rect;
                    r.on_hover_text(tr(format!("{}\n{:.0} Spiele · {:.0}% Siegquote", ddragon::item_name(p.id), p.games, p.winrate())));
                    // Nummer oben links
                    let badge = Rect::from_center_size(icon_rect.left_top() + vec2(3.0, 3.0), vec2(17.0, 17.0));
                    ui.painter().circle_filled(badge.center(), 8.5, ACCENT);
                    ui.painter().text(badge.center(), Align2::CENTER_CENTER, (i + 1).to_string(), FontId::proportional(10.5), Color32::WHITE);
                    ui.add(egui::Label::new(rt(ddragon::item_name(p.id)).size(11.5).color(SUB)).wrap());
                    ui.label(rt(format!("{:.0} %", p.winrate())).size(10.5).color(wr_color(p.winrate() as f32)));
                });
            }
        });
    }

    /// Items als Kacheln (Bild + Name + Siegquote), so breit, dass Namen nicht gequetscht werden.
    fn item_grid(&mut self, ui: &mut Ui, items: &[crate::builds::ItemPick]) {
        let avail = ui.available_width();
        let per_row = ((avail + 8.0) / 178.0).floor().clamp(1.0, 4.0);
        let w = (avail - 8.0 * (per_row - 1.0)) / per_row;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            for p in items {
                ui.allocate_ui_with_layout(vec2(w, 34.0), Layout::left_to_right(Align::Center), |ui| {
                    ui.set_width(w);
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let r = self.item_icon(ui, p.id, 32.0);
                    r.on_hover_text(tr(format!("{}\n{:.0} Spiele · {:.0}% Siegquote", ddragon::item_name(p.id), p.games, p.winrate())));
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        fit_label(ui, &ddragon::item_name(p.id), 12.0, TEXT);
                        ui.label(rt(format!("{:.0} % · {:.0} Sp.", p.winrate(), p.games)).size(10.5).color(wr_color(p.winrate() as f32)));
                    });
                });
            }
        });
    }

    /// Runen & Zauber (nur Kluft): Hauptrune groß, dann die übrigen mit Namen.
    fn overview_runes(&mut self, ui: &mut Ui, b: &BuildState) {
        let t = self.appear(ui, ("ov_runes", b.champion), 0.0, 0.18);
        ui.scope(|ui| {
            ui.multiply_opacity(t);
            glass_card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(rt("Runen & Zauber").size(15.5).strong().color(TEXT));
                ui.add_space(6.0);
                let Some(r) = &b.runes else {
                    ui.label(rt("Runen: keine Empfehlung erhalten").size(12.5).color(MUTED));
                    return;
                };
                ui.horizontal(|ui| {
                    ui.label(rt(format!("{} + {}", ddragon::style_name(r.primary), ddragon::style_name(r.secondary))).size(12.5).strong().color(rgb(ddragon::style_color(r.primary))));
                    ui.add_space(4.0);
                    ui.add(egui::Label::new(rt(format!("· {}", tr(&r.source))).size(11.5).color(MUTED)).truncate());
                });
                ui.add_space(6.0);
                let w = ui.available_width();
                let two = w >= 380.0;
                let col_w = if two { (w - 12.0) / 2.0 } else { w };
                let rows: Vec<(usize, i64)> = r.perks.iter().copied().enumerate().take(6).collect();
                let draw = |app: &mut App, ui: &mut Ui, list: &[(usize, i64)]| {
                    for (i, id) in list {
                        ui.horizontal(|ui| {
                            ui.set_width(col_w);
                            let size = if *i == 0 { 40.0 } else { 28.0 };
                            app.rune_icon(ui, *id, size);
                            fit_label(ui, &ddragon::rune_name(*id), if *i == 0 { 13.5 } else { 12.5 }, if *i == 0 { TEXT } else { SUB });
                        });
                    }
                };
                if two {
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui_with_layout(vec2(col_w, 0.0), Layout::top_down(Align::Min), |ui| draw(self, ui, &rows[..rows.len().min(4)]));
                        ui.add_space(12.0);
                        ui.allocate_ui_with_layout(vec2(col_w, 0.0), Layout::top_down(Align::Min), |ui| draw(self, ui, &rows[rows.len().min(4)..]));
                    });
                } else {
                    draw(self, ui, &rows);
                }
                // Statuswerte: Data Dragon hat dafür keine Bilder, also als Text
                if r.perks.len() > 6 {
                    ui.add_space(8.0);
                    small_caps(ui, "STATUSWERTE");
                    let names: Vec<String> = r.perks.iter().skip(6).map(|id| tr(ddragon::rune_name(*id))).collect();
                    fit_label(ui, &names.join(" · "), 12.5, SUB);
                }
                if let Some((a, s2)) = r.spells {
                    ui.add_space(8.0);
                    small_caps(ui, "BESCHWÖRERZAUBER");
                    ui.horizontal(|ui| {
                        for k in [a, s2] {
                            self.spell_icon(ui, k, 30.0);
                            ui.add_space(4.0);
                            ui.label(rt(ddragon::spell_name(k)).size(12.5).color(SUB));
                            ui.add_space(8.0);
                        }
                    });
                }
            });
        });
    }

    /// „Beste Augmente für X · ARAM: Mayhem“ – drei Seltenheiten nebeneinander.
    fn overview_augments(&mut self, ui: &mut Ui, champ: i64) {
        let db = self.shared.lock().unwrap().db.clone();
        let data = self.aug_data(&db, champ);
        let t = self.appear(ui, ("ov_augs", champ), 0.0, 0.18);
        let mut open = false;
        ui.scope(|ui| {
            ui.multiply_opacity(t);
            glass_card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(rt(format!("Beste Augmente für {} · ARAM: Mayhem", ddragon::champion_name(champ))).size(15.5).strong().color(TEXT)).truncate());
                if data.0.is_empty() {
                    ui.add_space(6.0);
                    ui.label(rt("Für diesen Champion gibt es noch keine Augment-Daten.").size(12.5).color(MUTED));
                    return;
                }
                ui.label(rt(format!("{} Spiele · {}", data.1, data.2)).size(11.5).color(MUTED));
                ui.add_space(8.0);
                let mut by_rarity: [Vec<meta::AugmentPick>; 3] = Default::default();
                for p in data.0.iter() {
                    let r = crate::gamedata::augment(p.id).map(|a| a.rarity).unwrap_or(0).min(2) as usize;
                    let col = 2 - r;
                    if by_rarity[col].len() < OVERVIEW_AUGMENTS {
                        by_rarity[col].push(p.clone());
                    }
                }
                let w = ui.available_width();
                if w >= 600.0 {
                    // breit: drei Spalten wie in der alten LUMA
                    ui.columns(3, |cols| {
                        for (i, cu) in cols.iter_mut().enumerate() {
                            self.augment_column(cu, i, &by_rarity[i], 1);
                        }
                    });
                } else {
                    // schmaler: Seltenheiten untereinander, je zwei Augmente nebeneinander
                    let per_row = if w >= 400.0 { 2 } else { 1 };
                    for (i, list) in by_rarity.iter().enumerate() {
                        if !list.is_empty() {
                            let n = if per_row == 2 { 4 } else { 3 };
                            self.augment_column(ui, i, &list[..list.len().min(n)], per_row);
                            ui.add_space(4.0);
                        }
                    }
                }
                ui.add_space(6.0);
                if ui.add(egui::Button::new(rt("Alle Augmente ›").size(12.5).color(ACCENT_LIGHT)).fill(CARD2).corner_radius(8)).clicked() {
                    open = true;
                }
            });
        });
        if open {
            self.meta.aug_champ = Some(champ);
            self.page = Page::Augments;
        }
    }

    fn augment_column(&mut self, ui: &mut Ui, rarity: usize, list: &[meta::AugmentPick], per_row: usize) {
        let (label, color) = pages::rarity(rarity);
        ui.label(rt(tr(label).to_uppercase()).size(11.5).strong().color(color));
        ui.add_space(2.0);
        if list.is_empty() {
            ui.label(rt("–").color(MUTED));
        }
        let gap = 6.0;
        let w = (ui.available_width() - gap * (per_row as f32 - 1.0)) / per_row as f32;
        for (ci, chunk) in list.chunks(per_row).enumerate() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (j, p) in chunk.iter().enumerate() {
                    let k = rarity * 4 + ci * per_row + j;
                    ui.allocate_ui_with_layout(vec2(w, 40.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(w);
                        self.augment_row(ui, p, color, k);
                    });
                }
            });
            ui.add_space(4.0);
        }
    }

    /// Eine Augment-Zeile: Bild, Name (abgekürzt mit …), Spiele/Siegquote, Wertung rechts.
    /// Gleitet gestaffelt herein, die Wertung zählt hoch; beim Überfahren hebt sie sich ab.
    fn augment_row(&mut self, ui: &mut Ui, p: &meta::AugmentPick, color: Color32, k: usize) {
        self.drawn.overview_augments += 1;
        if p.from_similar() {
            self.drawn.similar_augments += 1;
        }
        let t = self.appear(ui, ("augrow", k), k as f64 * 0.035, 0.3);
        let shown = self.count(ui, ("augscore", k), p.score as f32);
        let hover_id = ui.id().with(("augrow_h", p.id));
        let h = ui.ctx().animate_bool_with_time(hover_id, ui.ctx().data(|d| d.get_temp::<bool>(hover_id).unwrap_or(false)), 0.12);
        let fill = lerp_color(CARD2, HOVER, h);
        ui.multiply_opacity(t);
        // herein gleiten (von links), beim Überfahren leicht anheben
        let shift = egui::emath::TSTransform::from_translation(vec2(-(1.0 - t) * 14.0, -h * 1.5));
        let resp = ui.with_visual_transform(shift, |ui| Frame::NONE.fill(fill).corner_radius(8).inner_margin(Margin::symmetric(8, 5)).stroke(Stroke::new(1.0, alpha(color, (h * 90.0) as u8))).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 7.0;
                let r = self.augment_icon(ui, p.id, 28.0);
                ui.painter().rect_stroke(r.rect, CornerRadius::same(5), Stroke::new(1.2, alpha(color, 200)), egui::StrokeKind::Outside);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let score = shown.round() as i64;
                    let (br, _) = ui.allocate_exact_size(vec2(32.0, 22.0), Sense::hover());
                    ui.painter().rect_filled(br, CornerRadius::same(6), alpha(wr_color(p.score as f32), 45));
                    ui.painter().text(br.center(), Align2::CENTER_CENTER, score.to_string(), FontId::proportional(12.0), wr_color(p.score as f32));
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        fit_label(ui, &crate::gamedata::augment_name(p.id), 12.5, TEXT);
                        ui.add(egui::Label::new(rt(pages::augment_games_text(p)).size(10.5).color(if p.from_similar() { TEAL } else { MUTED })).truncate());
                    });
                });
            });
        }).response).inner;
        let hovered = resp.hovered();
        ui.ctx().data_mut(|d| d.insert_temp(hover_id, hovered));
        resp.on_hover_text(pages::augment_tooltip(p));
    }
}

/// Anzeigename einer Modus-Gruppe (KIWI, ARAM, ARENA, SR).
fn group_label(group: &str) -> &'static str {
    match group {
        "KIWI" => "ARAM: Mayhem",
        "ARAM" => "ARAM",
        "ARENA" => "Arena",
        _ => "Kluft der Beschwörer",
    }
}

fn position_label(pos: &str) -> &'static str {
    match pos {
        "TOP" => "Top",
        "JUNGLE" => "Jungle",
        "MIDDLE" => "Mid",
        "BOTTOM" => "Bot",
        "UTILITY" => "Support",
        _ => "",
    }
}

/// Kleine Überschrift in Großbuchstaben (übersetzt).
fn small_caps(ui: &mut Ui, t: &str) {
    ui.label(RichText::new(tr(t)).size(10.5).strong().color(MUTED));
    ui.add_space(2.0);
}
