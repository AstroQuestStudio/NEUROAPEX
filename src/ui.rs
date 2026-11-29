use crate::brain::{Brain, BrainSnapshot};
use crate::sim::{Car, GenStats, SectorPopup, Simulation, CUP_DRIVERS, F1_POINTS};
use crate::track::{MedalTargets, SurfaceType, Track, TrackDef};
use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Pos2, Rect, Stroke, Vec2};
use std::sync::Arc;

const CHAKRA_FONT: &[u8] = include_bytes!("../assets/fonts/ChakraPetch-SemiBold.ttf");
const JETBRAINS_FONT: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-Medium.ttf");

pub const GOLD: Color32 = Color32::from_rgb(244, 196, 48);
/// Orange signal des commissaires : l'accent principal (remplace l'ancien cyan néon).
pub const ACCENT: Color32 = Color32::from_rgb(255, 112, 48);
pub const CRIMSON: Color32 = Color32::from_rgb(235, 56, 72);
pub const EMERALD: Color32 = Color32::from_rgb(92, 196, 138);
pub const PLATINUM: Color32 = Color32::from_rgb(210, 224, 228);
pub const SILVER: Color32 = Color32::from_rgb(204, 206, 207);
pub const BRONZE: Color32 = Color32::from_rgb(208, 134, 72);

/// Applies a clean, refined European motorsport-telemetry theme + embedded studio fonts.
pub fn apply_motorsport_theme(ctx: &egui::Context) {
    // Load embedded Chakra Petch + JetBrains Mono fonts!
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "chakra".to_owned(),
        Arc::new(FontData::from_static(CHAKRA_FONT)),
    );
    fonts.font_data.insert(
        "jetbrains".to_owned(),
        Arc::new(FontData::from_static(JETBRAINS_FONT)),
    );
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "chakra".to_owned());
    fonts
        .families
        .entry(FontFamily::Monospace)
        .or_default()
        .insert(0, "jetbrains".to_owned());
    ctx.set_fonts(fonts);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 6.0);
    style.spacing.button_padding = Vec2::new(10.0, 5.0);
    style.spacing.slider_width = 132.0;

    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = Color32::from_rgb(18, 17, 13);
    visuals.panel_fill = Color32::from_rgba_unmultiplied(17, 16, 12, 246);
    visuals.faint_bg_color = Color32::from_rgb(24, 23, 19);
    visuals.extreme_bg_color = Color32::from_rgb(13, 11, 6);
    visuals.window_stroke = Stroke::new(1.0_f32, Color32::from_rgb(44, 43, 40));

    visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(27, 26, 22);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(221, 222, 222));
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(32, 31, 27);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(228, 230, 229));
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(45, 44, 41);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(65, 165, 215));
    visuals.widgets.active.bg_fill = Color32::from_rgb(28, 128, 178);
    visuals.selection.bg_fill = Color32::from_rgb(24, 118, 168);
    visuals.selection.stroke = Stroke::new(1.2_f32, ACCENT);

    let r = CornerRadius::same(6);
    visuals.widgets.noninteractive.corner_radius = r;
    visuals.widgets.inactive.corner_radius = r;
    visuals.widgets.hovered.corner_radius = r;
    visuals.widgets.active.corner_radius = r;

    style.visuals = visuals;
    ctx.set_style(style);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Medal {
    None,
    Bronze,
    Silver,
    Gold,
    Platinum,
}

impl Medal {
    pub fn evaluate(best_lap: Option<f32>, targets: MedalTargets) -> Self {
        let Some(t) = best_lap else {
            return Medal::None;
        };
        if t <= targets.platinum {
            Medal::Platinum
        } else if t <= targets.gold {
            Medal::Gold
        } else if t <= targets.silver {
            Medal::Silver
        } else if t <= targets.bronze {
            Medal::Bronze
        } else {
            Medal::None
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Medal::None => "UNRANKED",
            Medal::Bronze => "BRONZE",
            Medal::Silver => "SILVER",
            Medal::Gold => "GOLD",
            Medal::Platinum => "PLATINUM",
        }
    }

    pub fn color(self) -> Color32 {
        match self {
            Medal::None => Color32::from_rgb(105, 108, 110),
            Medal::Bronze => BRONZE,
            Medal::Silver => SILVER,
            Medal::Gold => GOLD,
            Medal::Platinum => PLATINUM,
        }
    }
}

pub fn surface_color(s: SurfaceType) -> Color32 {
    match s {
        SurfaceType::Asphalt => Color32::from_rgb(164, 166, 168),
        SurfaceType::Wet => Color32::from_rgb(80, 175, 240),
        SurfaceType::Ice => Color32::from_rgb(175, 232, 255),
        SurfaceType::Gravel => Color32::from_rgb(212, 152, 92),
        SurfaceType::Boost => EMERALD,
    }
}

/// Renders a live, interactive neural network graph for the focused/leader car.
/// Supports **Live Brain Surgery**: returns `Some((layer, neuron_idx))` if the user clicks a neuron!
pub fn draw_neural_net_widget(
    ui: &mut egui::Ui,
    brain: &Brain,
    snap: &BrainSnapshot,
) -> Option<(usize, usize)> {
    let desired = Vec2::new(ui.available_width(), 230.0);
    let (rect, resp) = ui.allocate_exact_size(desired, egui::Sense::click());
    let click_pos = if resp.clicked() { resp.interact_pointer_pos() } else { None };
    let mut clicked_neuron: Option<(usize, usize)> = None;
    let painter = ui.painter_at(rect);

    painter.rect_filled(rect, 8.0, Color32::from_rgb(14, 13, 9));
    painter.rect_stroke(
        rect,
        8.0,
        Stroke::new(1.0_f32, Color32::from_rgb(43, 42, 39)),
        egui::StrokeKind::Inside,
    );

    let pad_x = 34.0;
    let pad_y = 14.0;
    let inner = rect.shrink2(Vec2::new(pad_x, pad_y));

    // NEAT Dynamic Evolving Topology Visualizer!
    if let Some(neat) = &brain.neat {
        let n = neat.num_nodes.min(48);
        let mut node_pos = vec![Pos2::ZERO; n];

        // Inputs on left, outputs on right, hidden positioned by depth
        for (i, slot) in node_pos.iter_mut().enumerate().take(neat.num_inputs.min(n)) {
            let frac = if neat.num_inputs <= 1 {
                0.5
            } else {
                i as f32 / (neat.num_inputs - 1) as f32
            };
            *slot = Pos2::new(inner.left(), inner.top() + inner.height() * frac);
        }
        for o in 0..neat.num_outputs {
            let idx = neat.num_inputs + o;
            if idx < n {
                let frac = if neat.num_outputs <= 1 {
                    0.5
                } else {
                    o as f32 / (neat.num_outputs - 1) as f32
                };
                node_pos[idx] = Pos2::new(inner.right(), inner.top() + inner.height() * frac);
            }
        }
        let hidden_start = neat.num_inputs + neat.num_outputs;
        let hidden_count = n.saturating_sub(hidden_start);
        for h in 0..hidden_count {
            let idx = hidden_start + h;
            let depth = neat.node_depth[idx].clamp(0.12, 0.88);
            let frac = (h as f32 + 0.5) / hidden_count.max(1) as f32;
            node_pos[idx] = Pos2::new(
                inner.left() + inner.width() * depth,
                inner.top() + inner.height() * frac,
            );
        }

        // Draw active NEAT connections
        for c in &neat.conns {
            if !c.enabled || (c.from as usize) >= n || (c.to as usize) >= n {
                continue;
            }
            let mag = (c.weight.abs() / 2.2).clamp(0.0, 1.0);
            if mag < 0.05 {
                continue;
            }
            let src_act = snap.neat_activations.get(c.from as usize).copied().unwrap_or(0.5);
            let sig = (mag * (0.35 + 0.65 * src_act.abs())).clamp(0.08, 1.0);
            let alpha = (sig * 210.0) as u8;
            let col = if c.weight >= 0.0 {
                Color32::from_rgba_unmultiplied(52, 205, 248, alpha)
            } else {
                Color32::from_rgba_unmultiplied(245, 78, 72, alpha)
            };
            painter.line_segment(
                [node_pos[c.from as usize], node_pos[c.to as usize]],
                Stroke::new(0.6 + mag * 1.7, col),
            );
        }

        // Draw NEAT nodes
        for (i, &pos) in node_pos.iter().enumerate() {
            let act = snap.neat_activations.get(i).copied().unwrap_or(0.0);
            let intensity = act.abs().clamp(0.0, 1.0);
            let fill = if act >= 0.0 {
                Color32::from_rgb(
                    (22.0 + 48.0 * intensity) as u8,
                    (58.0 + 185.0 * intensity) as u8,
                    (88.0 + 165.0 * intensity) as u8,
                )
            } else {
                Color32::from_rgb(
                    (88.0 + 160.0 * intensity) as u8,
                    (32.0 + 62.0 * intensity) as u8,
                    (36.0 + 34.0 * intensity) as u8,
                )
            };
            let is_hidden = i >= hidden_start;
            let radius = if is_hidden { 5.2 } else { 4.2 };
            if let Some(cp) = click_pos
                && cp.distance(pos) <= radius + 4.0 {
                    clicked_neuron = Some((0, i));
                }
            painter.circle_filled(node_pos[i], radius, fill);
            painter.circle_stroke(
                node_pos[i],
                radius,
                Stroke::new(1.0_f32, if is_hidden { GOLD } else { Color32::from_rgb(211, 218, 220) }),
            );

            if i < neat.num_inputs {
                let lbl = input_label(neat.num_inputs, i);
                painter.text(
                    Pos2::new(node_pos[i].x - 7.0, node_pos[i].y),
                    egui::Align2::RIGHT_CENTER,
                    lbl,
                    FontId::monospace(8.0),
                    Color32::from_rgb(162, 167, 172),
                );
            } else if i < hidden_start {
                let lbl = if i == neat.num_inputs { "STR" } else { "THR" };
                painter.text(
                    Pos2::new(node_pos[i].x + 8.0, node_pos[i].y),
                    egui::Align2::LEFT_CENTER,
                    lbl,
                    FontId::monospace(9.5),
                    GOLD,
                );
            }
        }
        return clicked_neuron;
    }

    let num_layers = brain.layers.len();
    if num_layers < 2 {
        return None;
    }

    let mut positions: Vec<Vec<Pos2>> = Vec::with_capacity(num_layers);
    for (l, &count) in brain.layers.iter().enumerate() {
        let x = inner.left() + inner.width() * (l as f32 / (num_layers - 1) as f32);
        let mut layer_pos = Vec::with_capacity(count);
        for i in 0..count {
            let frac = if count <= 1 {
                0.5
            } else {
                i as f32 / (count - 1) as f32
            };
            let y = inner.top() + inner.height() * frac;
            layer_pos.push(Pos2::new(x, y));
        }
        positions.push(layer_pos);
    }

    // 1. Weighted connections
    let mut w_off = 0usize;
    for l in 0..(num_layers - 1) {
        let in_n = brain.layers[l];
        let out_n = brain.layers[l + 1];
        for o in 0..out_n {
            for i in 0..in_n {
                let w = brain.weights[w_off + o * in_n + i];
                let mag = (w.abs() / 2.2).clamp(0.0, 1.0);
                if mag < 0.07 {
                    continue;
                }
                let src_act = snap
                    .layer_activations
                    .get(l)
                    .and_then(|v| v.get(i))
                    .copied()
                    .unwrap_or(0.5);
                let signal = (mag * (0.32 + 0.68 * src_act.abs())).clamp(0.05, 1.0);
                let alpha = (signal * 185.0) as u8;
                let col = if w >= 0.0 {
                    Color32::from_rgba_unmultiplied(52, 205, 248, alpha)
                } else {
                    Color32::from_rgba_unmultiplied(245, 78, 72, alpha)
                };
                let thickness = 0.5 + mag * 1.65;
                painter.line_segment(
                    [positions[l][i], positions[l + 1][o]],
                    Stroke::new(thickness, col),
                );
            }
        }
        w_off += in_n * out_n;
    }

    // 2. Neurons & labels
    for (l, layer_pos) in positions.iter().enumerate() {
        let radius = if layer_pos.len() > 14 { 3.9 } else { 5.3 };
        for (i, &p) in layer_pos.iter().enumerate() {
            let act = snap
                .layer_activations
                .get(l)
                .and_then(|v| v.get(i))
                .copied()
                .unwrap_or(0.0);
            let intensity = act.abs().clamp(0.0, 1.0);
            let fill = if act >= 0.0 {
                Color32::from_rgb(
                    (22.0 + 48.0 * intensity) as u8,
                    (58.0 + 185.0 * intensity) as u8,
                    (88.0 + 165.0 * intensity) as u8,
                )
            } else {
                Color32::from_rgb(
                    (88.0 + 160.0 * intensity) as u8,
                    (32.0 + 62.0 * intensity) as u8,
                    (36.0 + 34.0 * intensity) as u8,
                )
            };

            if let Some(cp) = click_pos
                && cp.distance(p) <= radius + 4.5 {
                    clicked_neuron = Some((l, i));
                }
            painter.circle_filled(p, radius, fill);
            painter.circle_stroke(
                p,
                radius,
                Stroke::new(0.9_f32, Color32::from_rgb(211, 218, 220)),
            );

            if l == 0 {
                let lbl = input_label(brain.input_size(), i);
                painter.text(
                    Pos2::new(p.x - 7.0, p.y),
                    egui::Align2::RIGHT_CENTER,
                    lbl,
                    FontId::monospace(8.0),
                    Color32::from_rgb(162, 167, 172),
                );
            }

            if l == num_layers - 1 {
                let lbl = match i {
                    0 => "STR",
                    1 => "THR",
                    _ => "ERS",
                };
                painter.text(
                    Pos2::new(p.x + 8.0, p.y),
                    egui::Align2::LEFT_CENTER,
                    lbl,
                    FontId::monospace(9.5),
                    GOLD,
                );
            }
        }
    }
    clicked_neuron
}

/// Renders a live multi-series evolution chart (Best & Average Fitness per generation).
/// Courbe d'apprentissage : meilleur tour valide par génération (échelle propre à la course) et
/// part de la population qui boucle un tour (aire verte). Remplace l'ancienne courbe de fitness
/// brute, dont l'échelle n'avait plus de sens avec la fitness lexicographique.
pub fn draw_evolution_chart(ui: &mut egui::Ui, history: &[GenStats]) {
    let desired = Vec2::new(ui.available_width(), 132.0);
    let (rect, _) = ui.allocate_exact_size(desired, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 10.0, Color32::from_rgb(16, 15, 11));
    painter.rect_stroke(rect, 10.0, Stroke::new(1.0_f32, Color32::from_rgb(46, 46, 43)), egui::StrokeKind::Inside);

    if history.len() < 2 {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "Waiting for the first generations…",
            FontId::proportional(11.5),
            Color32::from_rgb(124, 128, 131),
        );
        return;
    }
    let inner = Rect::from_min_max(
        Pos2::new(rect.left() + 12.0, rect.top() + 26.0),
        Pos2::new(rect.right() - 12.0, rect.bottom() - 12.0),
    );
    let n = history.len();
    let x_of = |i: usize| inner.left() + inner.width() * (i as f32 / (n - 1) as f32);

    for i in 0..=3 {
        let y = inner.bottom() - inner.height() * (i as f32 / 3.0);
        painter.line_segment(
            [Pos2::new(inner.left(), y), Pos2::new(inner.right(), y)],
            Stroke::new(0.6_f32, Color32::from_rgba_unmultiplied(86, 91, 98, 60)),
        );
    }

    // Aire : part de la population qui boucle un tour.
    let mut area: Vec<Pos2> = Vec::with_capacity(n + 2);
    area.push(Pos2::new(inner.left(), inner.bottom()));
    for (i, h) in history.iter().enumerate() {
        area.push(Pos2::new(x_of(i), inner.bottom() - inner.height() * h.finisher_rate.clamp(0.0, 1.0)));
    }
    area.push(Pos2::new(inner.right(), inner.bottom()));
    painter.add(egui::Shape::convex_polygon(area, Color32::from_rgba_unmultiplied(58, 224, 145, 26), Stroke::NONE));

    // Courbe : meilleur tour (plus bas = meilleur, donc plus haut sur le graphique).
    let laps: Vec<(usize, f32)> = history.iter().enumerate().filter_map(|(i, h)| h.best_lap.map(|l| (i, l))).collect();
    let mut head = String::from("no valid lap yet");
    if let (Some(&(_, first)), Some(&(_, _))) = (laps.first(), laps.last()) {
        let lo = laps.iter().map(|l| l.1).fold(f32::INFINITY, f32::min);
        let hi = laps.iter().map(|l| l.1).fold(0.0f32, f32::max).max(lo + 0.5);
        let mut best_so_far = f32::INFINITY;
        let pts: Vec<Pos2> = laps
            .iter()
            .map(|&(i, l)| {
                best_so_far = best_so_far.min(l);
                let t = (best_so_far - lo) / (hi - lo);
                Pos2::new(x_of(i), inner.bottom() - inner.height() * (1.0 - t * 0.92 - 0.04).clamp(0.0, 1.0))
            })
            .collect();
        painter.add(egui::Shape::line(pts.clone(), Stroke::new(2.2_f32, GOLD)));
        if let Some(last) = pts.last() {
            painter.circle_filled(*last, 3.4, GOLD);
            painter.circle_stroke(*last, 5.5, Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(245, 190, 48, 90)));
        }
        head = format!("best {lo:.2}s  ·  from {first:.1}s");
    }
    let rate = history.last().map_or(0.0, |h| h.finisher_rate) * 100.0;
    painter.text(Pos2::new(rect.left() + 12.0, rect.top() + 8.0), egui::Align2::LEFT_TOP, head, FontId::monospace(10.5), GOLD);
    painter.text(
        Pos2::new(rect.right() - 12.0, rect.top() + 8.0),
        egui::Align2::RIGHT_TOP,
        format!("{rate:.0}% · G{n}"),
        FontId::monospace(9.5),
        EMERALD,
    );
}

/// Renders compact motorsport telemetry bars for the focused car.
pub fn draw_car_telemetry(ui: &mut egui::Ui, car: &Car) {
    let kmh = (car.speed * 2.45).max(0.0);
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(format!("{:5.0} km/h", kmh))
                .monospace()
                .strong()
                .size(16.0)
                .color(ACCENT),
        );
        ui.label(
            egui::RichText::new(car.surface.name())
                .monospace()
                .size(10.5)
                .color(surface_color(car.surface)),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let status = if !car.alive {
                ("OUT", CRIMSON)
            } else if car.drifting {
                ("DRIFT", GOLD)
            } else {
                ("ON PACE", EMERALD)
            };
            ui.label(
                egui::RichText::new(status.0)
                    .monospace()
                    .strong()
                    .color(status.1),
            );
        });
    });

    ui.add_space(3.0);
    let (thr_rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 9.0), egui::Sense::hover());
    let p = ui.painter_at(thr_rect);
    p.rect_filled(thr_rect, 4.0, Color32::from_rgb(27, 26, 22));
    let mid_x = thr_rect.center().x;
    if car.throttle >= 0.0 {
        let w = (thr_rect.width() * 0.5) * car.throttle.clamp(0.0, 1.0);
        p.rect_filled(
            Rect::from_min_max(
                Pos2::new(mid_x, thr_rect.top()),
                Pos2::new(mid_x + w, thr_rect.bottom()),
            ),
            3.0,
            EMERALD,
        );
    } else {
        let w = (thr_rect.width() * 0.5) * (-car.throttle).clamp(0.0, 1.0);
        p.rect_filled(
            Rect::from_min_max(
                Pos2::new(mid_x - w, thr_rect.top()),
                Pos2::new(mid_x, thr_rect.bottom()),
            ),
            3.0,
            CRIMSON,
        );
    }

    ui.add_space(2.0);
    let (str_rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 7.0), egui::Sense::hover());
    let p2 = ui.painter_at(str_rect);
    p2.rect_filled(str_rect, 4.0, Color32::from_rgb(27, 26, 22));
    let smid = str_rect.center().x;
    let sw = (str_rect.width() * 0.48) * car.steer.clamp(-1.0, 1.0);
    let (x0, x1) = if sw >= 0.0 {
        (smid, smid + sw)
    } else {
        (smid + sw, smid)
    };
    p2.rect_filled(
        Rect::from_min_max(Pos2::new(x0, str_rect.top()), Pos2::new(x1, str_rect.bottom())),
        3.0,
        ACCENT,
    );

    ui.add_space(3.0);
    ui.horizontal(|ui| {
        ui.label(format!("Fit {:.0}", car.fitness));
        ui.separator();
        ui.label(format!("Laps {}", car.laps));
        if let Some(best) = car.best_lap_time {
            ui.separator();
            ui.label(egui::RichText::new(format!("{:.2}s", best)).monospace().color(GOLD));
        }
    });
}

/// Renders a crisp floating telemetry minimap in the corner of the viewport.
pub fn draw_minimap(
    painter: &egui::Painter,
    viewport_rect: Rect,
    track: &Track,
    leader_pos: Option<glam::Vec2>,
    player_pos: Option<glam::Vec2>,
) {
    let size = 136.0;
    let margin = 14.0;
    let mm = Rect::from_min_size(
        Pos2::new(
            viewport_rect.right() - size - margin,
            viewport_rect.bottom() - size - margin,
        ),
        Vec2::splat(size),
    );

    painter.rect_filled(mm, 10.0, Color32::from_rgba_unmultiplied(15, 14, 10, 205));
    painter.rect_stroke(
        mm,
        10.0,
        Stroke::new(1.0_f32, Color32::from_rgb(55, 54, 52)),
        egui::StrokeKind::Inside,
    );

    let inner = mm.shrink(12.0);
    let span = (track.bounds_max - track.bounds_min).max(glam::Vec2::splat(10.0));
    let to_mm = |p: glam::Vec2| -> Pos2 {
        let nx = (p.x - track.bounds_min.x) / span.x;
        let ny = 1.0 - (p.y - track.bounds_min.y) / span.y;
        Pos2::new(inner.left() + nx * inner.width(), inner.top() + ny * inner.height())
    };

    if track.samples.len() > 4 {
        let step = (track.samples.len() / 120).max(1);
        let mut pts: Vec<Pos2> = track
            .samples
            .iter()
            .step_by(step)
            .map(|s| to_mm(s.pos))
            .collect();
        if let Some(&first) = pts.first() {
            pts.push(first);
        }
        painter.add(egui::Shape::line(
            pts,
            Stroke::new(3.0_f32, Color32::from_rgb(91, 91, 90)),
        ));
        let start_p = to_mm(track.samples[0].pos);
        painter.circle_filled(start_p, 3.0, Color32::WHITE);
    }

    if let Some(lp) = leader_pos {
        painter.circle_filled(to_mm(lp), 4.0, GOLD);
    }
    if let Some(pp) = player_pos {
        painter.circle_filled(to_mm(pp), 4.5, CRIMSON);
        painter.circle_stroke(to_mm(pp), 4.5, Stroke::new(1.2_f32, Color32::WHITE));
    }
}

/// Renders a crisp vector silhouette preview of a `TrackDef` inside a Campaign card.
pub fn draw_circuit_preview(ui: &mut egui::Ui, def: &TrackDef, height: f32) {
    let desired = Vec2::new(ui.available_width(), height);
    let (rect, _) = ui.allocate_exact_size(desired, egui::Sense::hover());
    let painter = ui.painter_at(rect);

    painter.rect_filled(rect, 8.0, Color32::from_rgb(14, 13, 9));
    painter.rect_stroke(
        rect,
        8.0,
        Stroke::new(1.0_f32, Color32::from_rgb(38, 37, 34)),
        egui::StrokeKind::Inside,
    );
    paint_circuit_silhouette(&painter, rect, def);
}

/// Silhouette du circuit sans cadre, centrée dans `rect` (réutilisée par les cartes biseautées).
pub fn paint_circuit_silhouette(painter: &egui::Painter, rect: Rect, def: &TrackDef) {
    let pts = &def.control_points;
    let n = pts.len();
    if n < 3 {
        return;
    }

    // Sample Catmull-Rom silhouette
    let sub = 10usize;
    let mut sampled = Vec::with_capacity(n * sub + 1);
    let mut min_p = glam::Vec2::splat(f32::INFINITY);
    let mut max_p = glam::Vec2::splat(f32::NEG_INFINITY);

    for i in 0..n {
        let p0 = pts[(i + n - 1) % n].pos;
        let p1 = pts[i].pos;
        let p2 = pts[(i + 1) % n].pos;
        let p3 = pts[(i + 2) % n].pos;
        let surf = pts[i].surface;
        for s in 0..sub {
            let t = s as f32 / sub as f32;
            let t2 = t * t;
            let t3 = t2 * t;
            let pos = 0.5
                * ((2.0 * p1)
                    + (-p0 + p2) * t
                    + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
                    + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3);
            min_p = min_p.min(pos);
            max_p = max_p.max(pos);
            sampled.push((pos, surf));
        }
    }

    let inner = rect.shrink(14.0);
    let span = (max_p - min_p).max(glam::Vec2::splat(10.0));
    let scale = (inner.width() / span.x).min(inner.height() / span.y);
    let center_w = (min_p + max_p) * 0.5;
    let to_scr = |p: glam::Vec2| -> Pos2 {
        Pos2::new(
            inner.center().x + (p.x - center_w.x) * scale,
            inner.center().y - (p.y - center_w.y) * scale,
        )
    };

    // Draw outer dark tarmac stroke + colored racing line per surface
    let m = sampled.len();
    for i in 0..m {
        let a = to_scr(sampled[i].0);
        let b = to_scr(sampled[(i + 1) % m].0);
        painter.line_segment([a, b], Stroke::new(5.5_f32, Color32::from_rgb(39, 38, 35)));
    }
    for i in 0..m {
        let a = to_scr(sampled[i].0);
        let b = to_scr(sampled[(i + 1) % m].0);
        let col = match sampled[i].1 {
            SurfaceType::Asphalt => Color32::from_rgb(227, 228, 228),
            other => surface_color(other),
        };
        painter.line_segment([a, b], Stroke::new(2.2_f32, col));
    }

    // Start/Finish marker dot
    let start_s = to_scr(sampled[0].0);
    painter.circle_filled(start_s, 3.8, CRIMSON);
    painter.circle_stroke(start_s, 3.8, Stroke::new(1.2_f32, Color32::WHITE));
}

/// Renders an authentic F1 Broadcast Leaderboard Tower during Grand Prix Cup races.
pub fn draw_f1_leaderboard_tower(ui: &mut egui::Ui, sim: &mut Simulation) {
    ui.label(
        egui::RichText::new(format!(
            "GRAND PRIX — ROUND {}/{}",
            sim.cup.round + 1,
            sim.cup.total_rounds
        ))
        .monospace()
        .strong()
        .size(11.5)
        .color(GOLD),
    );
    let leader_laps = sim
        .cup
        .live_order
        .first()
        .and_then(|&idx| sim.cars.get(idx))
        .map(|c| c.laps.min(sim.cup.target_laps))
        .unwrap_or(0);
    ui.label(
        egui::RichText::new(format!(
            "LAP {}/{}  •  REAL F1 COLLISIONS",
            (leader_laps + 1).min(sim.cup.target_laps),
            sim.cup.target_laps
        ))
        .monospace()
        .size(10.0)
        .color(ACCENT),
    );
    ui.add_space(6.0);

    let leader_prog = sim
        .cup
        .live_order
        .first()
        .and_then(|&idx| sim.cars.get(idx))
        .map(|c| c.total_progress)
        .unwrap_or(0.0);

    let order = sim.cup.live_order.clone();
    let mut clicked_car: Option<usize> = None;

    for (rank, &car_idx) in order.iter().enumerate() {
        let Some(car) = sim.cars.get(car_idx) else {
            continue;
        };
        let drv_idx = car.driver_idx.unwrap_or(car_idx % CUP_DRIVERS.len());
        let drv = &CUP_DRIVERS[drv_idx];
        let tc = Color32::from_rgb(
            (drv.color[0] * 255.0) as u8,
            (drv.color[1] * 255.0) as u8,
            (drv.color[2] * 255.0) as u8,
        );
        let is_selected = sim.selected_idx == Some(car_idx);

        let (row, row_resp) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), 24.0),
            egui::Sense::click(),
        );
        let hot = ui.ctx().animate_bool_with_time(row_resp.id, row_resp.hovered(), 0.1);
        let fill = if is_selected {
            Color32::from_rgb(48, 48, 46)
        } else {
            Color32::from_rgb((21.0 + 10.0 * hot) as u8, (20.0 + 10.0 * hot) as u8, (19.0 + 10.0 * hot) as u8)
        };
        let pr = ui.painter();
        pr.add(egui::Shape::convex_polygon(chamfer_poly(row, 6.0), fill, Stroke::NONE));
        pr.rect_filled(Rect::from_min_size(Pos2::new(row.left() + 24.0, row.top() + 4.0), Vec2::new(3.0, 16.0)), 0.0, tc);
        pr.text(
            Pos2::new(row.left() + 14.0, row.center().y),
            egui::Align2::CENTER_CENTER,
            format!("{}", rank + 1),
            FontId::monospace(11.0),
            if rank < 3 { GOLD } else { Color32::from_rgb(199, 200, 201) },
        );
        pr.text(
            Pos2::new(row.left() + 36.0, row.center().y),
            egui::Align2::LEFT_CENTER,
            car.custom_code.as_deref().unwrap_or(drv.code),
            FontId::proportional(12.5),
            Color32::WHITE,
        );
        let status = if car.finished_cup {
            "FIN".to_string()
        } else if !car.alive {
            "OUT".to_string()
        } else if rank == 0 {
            format!("L{}", car.laps + 1)
        } else {
            let gap_s = ((leader_prog - car.total_progress).max(0.0) * 24.0).min(99.9);
            format!("+{:.1}s", gap_s)
        };
        let scol = if car.finished_cup {
            EMERALD
        } else if !car.alive {
            CRIMSON
        } else if car.in_slipstream {
            ACCENT
        } else {
            Color32::from_rgb(168, 171, 175)
        };
        pr.text(
            Pos2::new(row.right() - 8.0, row.center().y),
            egui::Align2::RIGHT_CENTER,
            status,
            FontId::monospace(10.5),
            scol,
        );
        if row_resp.clicked() {
            clicked_car = Some(car_idx);
        }
        ui.add_space(2.0);
    }

    if let Some(idx) = clicked_car {
        sim.selected_idx = Some(idx);
    }
}

/// Renders the overhead F1 5-red-lights starting gantry ("LIGHTS OUT!").
pub fn draw_lights_out_gantry(painter: &egui::Painter, viewport: Rect, stage: u8) {
    if stage == 0 {
        return;
    }
    let gantry = Rect::from_center_size(
        Pos2::new(viewport.center().x, viewport.top() + 98.0),
        Vec2::new(260.0, 62.0),
    );
    painter.rect_filled(gantry, 10.0, Color32::from_rgba_unmultiplied(15, 13, 9, 238));
    painter.rect_stroke(
        gantry,
        10.0,
        Stroke::new(1.5_f32, if stage == 6 { EMERALD } else { Color32::from_rgb(65, 64, 62) }),
        egui::StrokeKind::Inside,
    );

    if stage == 6 {
        painter.text(
            gantry.center(),
            egui::Align2::CENTER_CENTER,
            "LIGHTS OUT — GO!",
            FontId::monospace(18.0),
            EMERALD,
        );
        return;
    }

    for i in 0..5 {
        let x = gantry.left() + 34.0 + i as f32 * 48.0;
        let y = gantry.center().y;
        let lit = (i + 1) <= stage as usize;
        if lit {
            painter.circle_filled(
                Pos2::new(x, y),
                17.0,
                Color32::from_rgba_unmultiplied(245, 32, 38, 65),
            );
            painter.circle_filled(Pos2::new(x, y), 12.0, Color32::from_rgb(255, 42, 48));
        } else {
            painter.circle_filled(Pos2::new(x, y), 12.0, Color32::from_rgb(36, 35, 31));
        }
        painter.circle_stroke(
            Pos2::new(x, y),
            12.0,
            Stroke::new(1.2_f32, Color32::from_rgb(83, 82, 79)),
        );
    }
}

/// Renders an authentic F1 Broadcast Telemetry Halo Pod at bottom-center in Cinema / TV Mode (`H`).
pub fn draw_tv_broadcast_hud(painter: &egui::Painter, viewport: Rect, car: &Car, class_name: &str) {
    let pod = Rect::from_center_size(
        Pos2::new(viewport.center().x, viewport.bottom() - 56.0),
        Vec2::new(390.0, 84.0),
    );
    painter.rect_filled(pod, 14.0, Color32::from_rgba_unmultiplied(16, 14, 10, 224));
    painter.rect_stroke(
        pod,
        14.0,
        Stroke::new(1.2_f32, Color32::from_rgb(59, 58, 56)),
        egui::StrokeKind::Inside,
    );

    let kmh = (car.speed * 2.42).max(0.0);
    let spd_norm = (car.speed / 148.0).clamp(0.0, 1.0);
    let gear = ((spd_norm * 7.2).floor() as u8 + 1).clamp(1, 8);

    // 12-LED RPM shift bar at top of pod
    let rpm_frac = ((spd_norm * 7.2).fract() * 0.65 + 0.35 * spd_norm).clamp(0.0, 1.0);
    let lit_leds = (rpm_frac * 12.0).round() as usize;
    for i in 0..12 {
        let lx = pod.left() + 26.0 + i as f32 * 29.0;
        let ly = pod.top() + 14.0;
        let col = if i < lit_leds {
            if i < 5 {
                EMERALD
            } else if i < 9 {
                CRIMSON
            } else {
                Color32::from_rgb(222, 112, 142)
            }
        } else {
            Color32::from_rgb(34, 33, 29)
        };
        painter.rect_filled(
            Rect::from_center_size(Pos2::new(lx, ly), Vec2::new(22.0, 5.0)),
            2.0,
            col,
        );
    }

    // Center Gear & Digital Speed
    painter.text(
        Pos2::new(pod.center().x - 16.0, pod.center().y + 6.0),
        egui::Align2::RIGHT_CENTER,
        format!("{:3.0}", kmh),
        FontId::monospace(28.0),
        Color32::WHITE,
    );
    painter.text(
        Pos2::new(pod.center().x - 12.0, pod.center().y + 15.0),
        egui::Align2::LEFT_CENTER,
        "KM/H",
        FontId::monospace(9.5),
        Color32::from_rgb(159, 164, 170),
    );
    painter.text(
        Pos2::new(pod.center().x + 42.0, pod.center().y + 6.0),
        egui::Align2::CENTER_CENTER,
        format!("G{}", gear),
        FontId::monospace(22.0),
        GOLD,
    );

    // Throttle (right) & Brake (left) vertical bars
    let brk = if car.throttle < 0.0 { (-car.throttle).clamp(0.0, 1.0) } else { 0.0 };
    let thr = car.throttle.clamp(0.0, 1.0);
    let brk_rect = Rect::from_min_size(Pos2::new(pod.left() + 18.0, pod.top() + 28.0), Vec2::new(14.0, 42.0));
    painter.rect_filled(brk_rect, 3.0, Color32::from_rgb(32, 31, 27));
    if brk > 0.02 {
        let h = brk_rect.height() * brk;
        painter.rect_filled(
            Rect::from_min_max(Pos2::new(brk_rect.left(), brk_rect.bottom() - h), brk_rect.max),
            3.0,
            CRIMSON,
        );
    }

    let thr_rect = Rect::from_min_size(Pos2::new(pod.right() - 32.0, pod.top() + 28.0), Vec2::new(14.0, 42.0));
    painter.rect_filled(thr_rect, 3.0, Color32::from_rgb(32, 31, 27));
    if thr > 0.02 {
        let h = thr_rect.height() * thr;
        painter.rect_filled(
            Rect::from_min_max(Pos2::new(thr_rect.left(), thr_rect.bottom() - h), thr_rect.max),
            3.0,
            EMERALD,
        );
    }

    // Status pills (DRS / SLIPSTREAM / DRIFT / Class) + Tire Life
    let badge = if car.surface == SurfaceType::Boost {
        ("DRS BOOST", EMERALD)
    } else if car.in_slipstream {
        ("SLIPSTREAM", ACCENT)
    } else if car.drifting {
        ("DRIFT", GOLD)
    } else {
        (class_name, Color32::from_rgb(168, 172, 176))
    };
    painter.text(
        Pos2::new(pod.right() - 48.0, pod.center().y - 2.0),
        egui::Align2::RIGHT_CENTER,
        badge.0,
        FontId::monospace(10.5),
        badge.1,
    );
    let tire_pct = ((1.0 - car.tire_wear) * 100.0).clamp(0.0, 100.0);
    let tire_col = if tire_pct > 55.0 { EMERALD } else if tire_pct > 25.0 { GOLD } else { CRIMSON };
    painter.text(
        Pos2::new(pod.right() - 48.0, pod.center().y + 15.0),
        egui::Align2::RIGHT_CENTER,
        format!("TIRES {:3.0}%", tire_pct),
        FontId::monospace(9.5),
        tire_col,
    );

    // Left-side Lap & Surface tag
    painter.text(
        Pos2::new(pod.left() + 42.0, pod.center().y - 2.0),
        egui::Align2::LEFT_CENTER,
        format!("LAP {}", car.laps + 1),
        FontId::monospace(11.0),
        Color32::WHITE,
    );
    painter.text(
        Pos2::new(pod.left() + 42.0, pod.center().y + 15.0),
        egui::Align2::LEFT_CENTER,
        car.surface.name(),
        FontId::monospace(9.5),
        surface_color(car.surface),
    );

    // Live F1 Steering Angle Indicator Bar along bottom of pod
    let sbar = Rect::from_center_size(Pos2::new(pod.center().x, pod.bottom() - 8.0), Vec2::new(130.0, 4.0));
    painter.rect_filled(sbar, 2.0, Color32::from_rgb(32, 31, 27));
    let smid = sbar.center().x;
    let sw = (sbar.width() * 0.48) * (-car.steer).clamp(-1.0, 1.0);
    let (sx0, sx1) = if sw >= 0.0 { (smid, smid + sw) } else { (smid + sw, smid) };
    painter.rect_filled(
        Rect::from_min_max(Pos2::new(sx0, sbar.top()), Pos2::new(sx1, sbar.bottom())),
        2.0,
        ACCENT,
    );
    painter.circle_filled(Pos2::new(smid + sw, sbar.center().y), 3.0, Color32::WHITE);
}

/// Custom-painted slanted F1 parallelogram game button with SILKY smooth hover animation (ZERO teleport!).
pub fn f1_menu_button(
    ui: &mut egui::Ui,
    title: &str,
    subtitle: &str,
    accent: Color32,
    primary: bool,
) -> egui::Response {
    let desired = Vec2::new(348.0, 54.0);
    let (rect, resp) = ui.allocate_exact_size(desired, egui::Sense::click());
    // Smooth 140ms interpolated hover factor [0.0..1.0] — zero teleporting!
    let t = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.14);
    let painter = ui.painter();

    let skew = 12.0;
    let slide = t * 7.0;
    let r = rect.translate(Vec2::new(slide, 0.0));

    let poly = vec![
        Pos2::new(r.left() + skew, r.top()),
        Pos2::new(r.right(), r.top()),
        Pos2::new(r.right() - skew, r.bottom()),
        Pos2::new(r.left(), r.bottom()),
    ];

    let bg = if primary {
        Color32::from_rgb(
            (accent.r() as f32 + (255.0 - accent.r() as f32) * t * 0.25) as u8,
            (accent.g() as f32 + (230.0 - accent.g() as f32) * t * 0.25) as u8,
            (accent.b() as f32 + (90.0 - accent.b() as f32) * t * 0.25) as u8,
        )
    } else {
        Color32::from_rgba_unmultiplied(
            (24.0 + 18.0 * t) as u8,
            (23.0 + 17.0 * t) as u8,
            (21.0 + 15.0 * t) as u8,
            (220.0 + 28.0 * t) as u8,
        )
    };

    let border_col = if primary {
        Color32::from_rgba_unmultiplied(255, 240, 180, (140.0 + 115.0 * t) as u8)
    } else {
        Color32::from_rgb(
            (64.0 + (accent.r() as f32 - 64.0) * t) as u8,
            (60.0 + (accent.g() as f32 - 60.0) * t) as u8,
            (56.0 + (accent.b() as f32 - 56.0) * t) as u8,
        )
    };

    painter.add(egui::Shape::convex_polygon(
        poly,
        bg,
        Stroke::new(1.0 + 0.6 * t, border_col),
    ));

    // Left slanted racing stripe
    let stripe = vec![
        Pos2::new(r.left() + skew, r.top()),
        Pos2::new(r.left() + skew + 6.0, r.top()),
        Pos2::new(r.left() + 6.0, r.bottom()),
        Pos2::new(r.left(), r.bottom()),
    ];
    painter.add(egui::Shape::convex_polygon(
        stripe,
        if primary { Color32::from_rgb(20, 19, 15) } else { accent },
        Stroke::NONE,
    ));

    let title_col = if primary {
        Color32::from_rgb(18, 16, 12)
    } else {
        Color32::WHITE
    };
    let sub_col = if primary {
        Color32::from_rgb(44, 43, 39)
    } else {
        Color32::from_rgb(162, 167, 172)
    };

    painter.text(
        Pos2::new(r.left() + 26.0, r.top() + 19.0),
        egui::Align2::LEFT_CENTER,
        title,
        FontId::proportional(15.5),
        title_col,
    );
    painter.text(
        Pos2::new(r.left() + 26.0, r.bottom() - 14.0),
        egui::Align2::LEFT_CENTER,
        subtitle,
        FontId::monospace(9.5),
        sub_col,
    );

    if t > 0.05 {
        let a = (t * 255.0) as u8;
        let arr_col = if primary {
            Color32::from_rgba_unmultiplied(21, 19, 15, a)
        } else {
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), a)
        };
        painter.text(
            Pos2::new(r.right() - 24.0 + t * 4.0, r.center().y),
            egui::Align2::RIGHT_CENTER,
            "▶",
            FontId::proportional(14.0),
            arr_col,
        );
    }

    resp
}

/// Sleek custom-styled F1 pill button for Top HUD & Floating Docks (smooth hover animation!).
pub fn f1_pill_button(
    ui: &mut egui::Ui,
    label: &str,
    active: bool,
    accent: Color32,
) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        FontId::proportional(12.5),
        Color32::WHITE,
    );
    let desired = Vec2::new((galley.size().x + 20.0).max(36.0), 30.0);
    let (rect, resp) = ui.allocate_exact_size(desired, egui::Sense::click());
    let h = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.12);
    let painter = ui.painter();

    let bg = if active {
        accent
    } else {
        Color32::from_rgba_unmultiplied(
            (26.0 + 18.0 * h) as u8,
            (25.0 + 17.0 * h) as u8,
            (23.0 + 15.0 * h) as u8,
            230,
        )
    };
    let stroke_col = if active {
        Color32::from_rgba_unmultiplied(255, 255, 251, 160)
    } else {
        Color32::from_rgb(
            (64.0 + (accent.r() as f32 - 64.0) * h) as u8,
            (60.0 + (accent.g() as f32 - 60.0) * h) as u8,
            (56.0 + (accent.b() as f32 - 56.0) * h) as u8,
        )
    };
    painter.add(egui::Shape::convex_polygon(chamfer_poly(rect, 7.0), bg, Stroke::new(1.0_f32, stroke_col)));

    let text_col = if active {
        Color32::from_rgb(18, 16, 12)
    } else {
        Color32::from_rgb(238, 239, 237)
    };
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.5),
        text_col,
    );
    resp
}

/// Rectangle aux coins haut-gauche et bas-droit coupés : la forme commune des cartes, boutons et puces
/// (remplace les rectangles arrondis par défaut d'egui). Le polygone est convexe.
pub fn chamfer_poly(r: Rect, cut: f32) -> Vec<Pos2> {
    let c = cut.min(r.width() * 0.5).min(r.height() * 0.5).max(0.0);
    vec![
        Pos2::new(r.left() + c, r.top()),
        Pos2::new(r.right(), r.top()),
        Pos2::new(r.right(), r.bottom() - c),
        Pos2::new(r.right() - c, r.bottom()),
        Pos2::new(r.left(), r.bottom()),
        Pos2::new(r.left(), r.top() + c),
    ]
}

/// Bouton biseauté positionné à la main dans `rect` (utilisé dans les cartes). `filled` = action principale.
pub fn f1_cut_button(
    ui: &mut egui::Ui,
    rect: Rect,
    id_src: impl std::hash::Hash,
    label: &str,
    accent: Color32,
    filled: bool,
) -> egui::Response {
    let resp = ui.interact(rect, ui.id().with(id_src), egui::Sense::click());
    let h = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.12);
    let painter = ui.painter();
    let lerp = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * h) as u8;
    let bg = if filled {
        Color32::from_rgb(lerp(accent.r(), 255), lerp(accent.g(), 255), lerp(accent.b(), 255))
    } else {
        Color32::from_rgba_unmultiplied(lerp(26, 40), lerp(25, 38), lerp(23, 35), 240)
    };
    let edge = if filled {
        Color32::from_rgba_unmultiplied(255, 255, 251, 120)
    } else {
        Color32::from_rgb(lerp(66, accent.r()), lerp(62, accent.g()), lerp(58, accent.b()))
    };
    painter.add(egui::Shape::convex_polygon(chamfer_poly(rect, 8.0), bg, Stroke::new(1.0_f32, edge)));
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.5),
        if filled { Color32::from_rgb(18, 16, 12) } else { Color32::from_rgb(234, 234, 234) },
    );
    resp
}

/// Action choisie sur une carte de circuit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardAction {
    None,
    Train,
    Collisions,
}

/// Barre de progression des médailles : plus la barre est pleine, plus le tour est rapide.
fn medal_bar(painter: &egui::Painter, rect: Rect, best: Option<f32>, m: MedalTargets) {
    let slow = m.bronze * 1.18;
    let fast = (m.platinum * 0.94).min(slow - 1.0);
    let pos = |t: f32| rect.left() + rect.width() * ((slow - t) / (slow - fast)).clamp(0.0, 1.0);
    painter.add(egui::Shape::convex_polygon(chamfer_poly(rect, 3.0), Color32::from_rgb(33, 32, 28), Stroke::NONE));
    if let Some(b) = best {
        let full = Rect::from_min_max(rect.min, Pos2::new(pos(b).max(rect.left() + 4.0), rect.max.y));
        painter.add(egui::Shape::convex_polygon(
            chamfer_poly(full, 3.0),
            Medal::evaluate(best, m).color(),
            Stroke::NONE,
        ));
    }
    for (md, t) in [
        (Medal::Bronze, m.bronze),
        (Medal::Silver, m.silver),
        (Medal::Gold, m.gold),
        (Medal::Platinum, m.platinum),
    ] {
        let x = pos(t);
        let reached = best.is_some_and(|b| b <= t);
        let col = if reached { Color32::from_rgb(16, 14, 10) } else { md.color() };
        painter.line_segment(
            [Pos2::new(x, rect.top() - 3.0), Pos2::new(x, rect.bottom() + 3.0)],
            Stroke::new(1.6_f32, col),
        );
    }
}

/// Carte de circuit biseautée : silhouette, médailles, progression vers la médaille suivante et deux actions.
pub fn draw_circuit_card(ui: &mut egui::Ui, def: &TrackDef, best_lap: Option<f32>, width: f32) -> CardAction {
    let height = 296.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
    let hover = ui.rect_contains_pointer(rect);
    let t = ui.ctx().animate_bool_with_time(ui.id().with(&def.name).with("card"), hover, 0.15);
    let medal = Medal::evaluate(best_lap, def.medals);
    let accent = if medal == Medal::None { ACCENT } else { medal.color() };
    let painter = ui.painter().clone();

    // Fond et contour (le contour s'éclaire au survol ou une fois médaillé).
    let edge_a = (60.0 + 140.0 * t + if medal == Medal::None { 0.0 } else { 40.0 }).min(255.0) as u8;
    painter.add(egui::Shape::convex_polygon(
        chamfer_poly(rect, 18.0),
        Color32::from_rgb((19.0 + 5.0 * t) as u8, (18.0 + 5.0 * t) as u8, (17.0 + 4.0 * t) as u8),
        Stroke::new(1.2_f32, Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), edge_a)),
    ));
    // Liseré vertical de couleur le long du bord gauche.
    painter.rect_filled(
        Rect::from_min_size(Pos2::new(rect.left(), rect.top() + 20.0), Vec2::new(3.0, height - 40.0)),
        0.0,
        Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), (90.0 + 120.0 * t) as u8),
    );

    let x0 = rect.left() + 18.0;
    let x1 = rect.right() - 16.0;
    painter.text(
        Pos2::new(x0, rect.top() + 22.0),
        egui::Align2::LEFT_CENTER,
        def.country.to_uppercase(),
        FontId::monospace(10.5),
        ACCENT,
    );
    // Pastille de médaille.
    let badge = medal.label();
    let bg = painter.layout_no_wrap(badge.to_string(), FontId::monospace(10.0), Color32::WHITE);
    let brect = Rect::from_min_size(
        Pos2::new(x1 - bg.size().x - 16.0, rect.top() + 12.0),
        Vec2::new(bg.size().x + 16.0, 20.0),
    );
    painter.add(egui::Shape::convex_polygon(
        chamfer_poly(brect, 6.0),
        if medal == Medal::None { Color32::from_rgb(33, 32, 28) } else { medal.color() },
        Stroke::NONE,
    ));
    painter.text(
        brect.center(),
        egui::Align2::CENTER_CENTER,
        badge,
        FontId::monospace(10.0),
        if medal == Medal::None { Color32::from_rgb(131, 134, 137) } else { Color32::from_rgb(18, 16, 12) },
    );

    painter.text(
        Pos2::new(x0, rect.top() + 48.0),
        egui::Align2::LEFT_CENTER,
        &def.name,
        FontId::proportional(17.0),
        Color32::WHITE,
    );
    let stars = "★".repeat(def.difficulty as usize) + &"☆".repeat(5usize.saturating_sub(def.difficulty as usize));
    painter.text(Pos2::new(x0, rect.top() + 70.0), egui::Align2::LEFT_CENTER, stars, FontId::proportional(11.5), GOLD);
    if def.real_length_m > 0.0 {
        let info = if def.real_record_s > 0.0 {
            let mins = (def.real_record_s / 60.0).floor() as u32;
            format!("{:.2} km · F1 {}:{:04.1}", def.real_length_m / 1000.0, mins, def.real_record_s - mins as f32 * 60.0)
        } else {
            format!("{:.2} km", def.real_length_m / 1000.0)
        };
        painter.text(
            Pos2::new(x1, rect.top() + 70.0),
            egui::Align2::RIGHT_CENTER,
            info,
            FontId::monospace(10.0),
            Color32::from_rgb(164, 171, 176),
        );
    }

    // Silhouette sur un fond biseauté très sombre.
    let prev = Rect::from_min_max(
        Pos2::new(x0 - 4.0, rect.top() + 86.0),
        Pos2::new(x1 + 2.0, rect.top() + 200.0),
    );
    painter.add(egui::Shape::convex_polygon(chamfer_poly(prev, 10.0), Color32::from_rgb(15, 13, 9), Stroke::NONE));
    paint_circuit_silhouette(&painter.with_clip_rect(prev), prev, def);

    // Progression des médailles.
    let bar = Rect::from_min_max(Pos2::new(x0, rect.top() + 216.0), Pos2::new(x1, rect.top() + 222.0));
    medal_bar(&painter, bar, best_lap, def.medals);
    painter.text(
        Pos2::new(x0, rect.top() + 238.0),
        egui::Align2::LEFT_CENTER,
        best_lap.map_or("BEST  --.--s".to_string(), |b| format!("BEST  {:.2}s", b)),
        FontId::monospace(11.5),
        Color32::WHITE,
    );
    let targets = [
        (Medal::Bronze, def.medals.bronze),
        (Medal::Silver, def.medals.silver),
        (Medal::Gold, def.medals.gold),
        (Medal::Platinum, def.medals.platinum),
    ];
    let (next_txt, next_col) = match targets.into_iter().find(|(_, tt)| best_lap.is_none_or(|b| b > *tt)) {
        Some((md, tt)) => (
            match best_lap {
                Some(b) => format!("-{:.2}s → {}", b - tt, md.label()),
                None => format!("{} ≤ {:.1}s", md.label(), tt),
            },
            md.color(),
        ),
        None => ("ALL TARGETS MET".to_string(), Medal::Platinum.color()),
    };
    painter.text(Pos2::new(x1, rect.top() + 238.0), egui::Align2::RIGHT_CENTER, next_txt, FontId::monospace(10.5), next_col);

    // Actions.
    let by = rect.top() + 254.0;
    let half = (x1 - x0 - 10.0) * 0.5;
    let train = Rect::from_min_size(Pos2::new(x0, by), Vec2::new(half, 30.0));
    let coll = Rect::from_min_size(Pos2::new(x0 + half + 10.0, by), Vec2::new(half, 30.0));
    let mut action = CardAction::None;
    if f1_cut_button(ui, train, (&def.name, "train"), "Train AI", ACCENT, true).clicked() {
        action = CardAction::Train;
    }
    if f1_cut_button(ui, coll, (&def.name, "coll"), "F1 Collisions", GOLD, false).clicked() {
        action = CardAction::Collisions;
    }
    action
}

/// Sleek floating dock icon-pill button for the left edge of the full-screen race viewport.
pub fn f1_dock_button(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    active: bool,
    accent: Color32,
) -> egui::Response {
    let desired = Vec2::new(66.0, 54.0);
    let (rect, resp) = ui.allocate_exact_size(desired, egui::Sense::click());
    let h = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.12);
    let painter = ui.painter();

    let bg = if active {
        Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 36)
    } else {
        Color32::from_rgba_unmultiplied(
            (20.0 + 16.0 * h) as u8,
            (19.0 + 16.0 * h) as u8,
            (18.0 + 15.0 * h) as u8,
            224,
        )
    };
    let border = if active {
        accent
    } else {
        Color32::from_rgb(
            (60.0 + (accent.r() as f32 - 60.0) * h) as u8,
            (58.0 + (accent.g() as f32 - 58.0) * h) as u8,
            (54.0 + (accent.b() as f32 - 54.0) * h) as u8,
        )
    };

    painter.add(egui::Shape::convex_polygon(
        chamfer_poly(rect, 10.0),
        bg,
        Stroke::new(if active { 1.5_f32 } else { 1.0_f32 }, border),
    ));

    if active {
        let bar = Rect::from_min_size(Pos2::new(rect.left() + 2.0, rect.top() + 14.0), Vec2::new(3.5, rect.height() - 28.0));
        painter.rect_filled(bar, 2.0, accent);
    }

    // Pictogrammes tracés à la main (pas d'emoji : ils changent d'une machine à l'autre et font « généré »).
    let ink = if active { accent } else { Color32::from_rgb(222, 222, 218) };
    let c = Pos2::new(rect.center().x, rect.top() + 21.0);
    let st = Stroke::new(1.7_f32, ink);
    match label {
        "AI" => {
            let n = [Pos2::new(c.x - 9.0, c.y - 6.0), Pos2::new(c.x - 9.0, c.y + 6.0), Pos2::new(c.x, c.y), Pos2::new(c.x + 9.0, c.y)];
            for (i, j) in [(0, 2), (1, 2), (2, 3)] {
                painter.line_segment([n[i], n[j]], st);
            }
            for p in n {
                painter.circle_filled(p, 2.6, ink);
            }
        }
        "RACE" => {
            painter.line_segment([Pos2::new(c.x - 8.0, c.y + 9.0), Pos2::new(c.x - 8.0, c.y - 10.0)], st);
            for (i, j) in [(0, 0), (1, 1), (1, 0), (0, 1)] {
                let r = Rect::from_min_size(Pos2::new(c.x - 6.0 + i as f32 * 6.0, c.y - 10.0 + j as f32 * 6.0), Vec2::splat(6.0));
                if (i + j) % 2 == 0 {
                    painter.rect_filled(r, 0.0, ink);
                } else {
                    painter.rect_stroke(r, 0.0, Stroke::new(1.0_f32, ink), egui::StrokeKind::Inside);
                }
            }
        }
        "DATA" => {
            for (k, h) in [8.0, 15.0, 11.0].into_iter().enumerate() {
                let x = c.x - 9.0 + k as f32 * 8.0;
                painter.rect_filled(Rect::from_min_max(Pos2::new(x - 2.5, c.y + 9.0 - h), Pos2::new(x + 2.5, c.y + 9.0)), 0.0, ink);
            }
        }
        "TRACK" => {
            let pts = [
                Pos2::new(c.x - 11.0, c.y + 6.0),
                Pos2::new(c.x - 4.0, c.y - 8.0),
                Pos2::new(c.x + 3.0, c.y + 4.0),
                Pos2::new(c.x + 11.0, c.y - 7.0),
            ];
            painter.add(egui::Shape::line(pts.to_vec(), st));
            painter.circle_filled(pts[3], 2.4, ink);
        }
        _ => {
            painter.text(c, egui::Align2::CENTER_CENTER, icon, FontId::proportional(18.0), ink);
        }
    }
    painter.text(
        Pos2::new(rect.center().x, rect.bottom() - 12.0),
        egui::Align2::CENTER_CENTER,
        label,
        FontId::monospace(9.0),
        if active { accent } else { Color32::from_rgb(184, 188, 191) },
    );
    resp
}

/// Prominent Broadcast Stat Pill (e.g., BEST LAP, GEN, ALIVE, MEDAL) rendered cleanly at top of screen.
pub fn f1_stat_chip(ui: &mut egui::Ui, label: &str, value: &str, accent: Color32) {
    let val_g = ui.painter().layout_no_wrap(value.to_string(), FontId::monospace(13.5), accent);
    let lbl_g = ui.painter().layout_no_wrap(label.to_string(), FontId::monospace(8.5), Color32::GRAY);
    let w = val_g.size().x.max(lbl_g.size().x) + 18.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 34.0), egui::Sense::hover());
    let p = ui.painter();
    p.add(egui::Shape::convex_polygon(
        chamfer_poly(rect, 7.0),
        Color32::from_rgba_unmultiplied(18, 17, 13, 218),
        Stroke::new(1.0_f32, Color32::from_rgb(49, 48, 46)),
    ));
    p.text(
        Pos2::new(rect.center().x, rect.top() + 9.0),
        egui::Align2::CENTER_CENTER,
        label,
        FontId::monospace(8.0),
        Color32::from_rgb(152, 157, 162),
    );
    p.text(
        Pos2::new(rect.center().x, rect.bottom() - 11.0),
        egui::Align2::CENTER_CENTER,
        value,
        FontId::monospace(13.0),
        accent,
    );
}

/// Renders an F1 Broadcast Sector Split popup (Purple = All-Time Best, Green = PB, Yellow = Slower).
pub fn draw_sector_popup(painter: &egui::Painter, viewport: Rect, popup: &SectorPopup) {
    let fade = if popup.age < 0.2 {
        popup.age / 0.2
    } else if popup.age > 2.1 {
        ((2.6 - popup.age) / 0.5).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let alpha = (fade * 235.0) as u8;
    let accent = match popup.kind {
        0 => Color32::from_rgba_unmultiplied(195, 75, 255, alpha), // F1 Purple!
        1 => Color32::from_rgba_unmultiplied(52, 224, 138, alpha), // F1 Green!
        _ => Color32::from_rgba_unmultiplied(245, 195, 50, alpha), // F1 Yellow!
    };

    let slide_y = (1.0 - fade) * 10.0;
    let box_rect = Rect::from_center_size(
        Pos2::new(viewport.center().x, viewport.top() + 34.0 - slide_y),
        Vec2::new(230.0, 32.0),
    );
    painter.rect_filled(
        box_rect,
        6.0,
        Color32::from_rgba_unmultiplied(18, 16, 12, alpha),
    );
    painter.rect_stroke(box_rect, 6.0, Stroke::new(1.4_f32, accent), egui::StrokeKind::Inside);

    let delta_txt = if popup.delta <= -0.005 {
        format!("{:.2}s", popup.delta)
    } else if popup.delta >= 0.005 {
        format!("+{:.2}s", popup.delta)
    } else {
        "BEST".to_string()
    };

    painter.text(
        Pos2::new(box_rect.left() + 12.0, box_rect.center().y),
        egui::Align2::LEFT_CENTER,
        format!("S{}  {:.2}s", popup.sector, popup.time),
        FontId::monospace(12.5),
        Color32::from_rgba_unmultiplied(250, 249, 245, alpha),
    );
    painter.text(
        Pos2::new(box_rect.right() - 12.0, box_rect.center().y),
        egui::Align2::RIGHT_CENTER,
        delta_txt,
        FontId::monospace(12.0),
        accent,
    );
}

/// Pro F1 Telemetry Speed Trace Graph (Current Leader Cyan vs All-Time Best Gold across lap progress).
pub fn draw_speed_telemetry_chart(
    ui: &mut egui::Ui,
    leader_trace: &[(f32, f32)],
    best_trace: &[(f32, f32)],
) {
    let desired = Vec2::new(ui.available_width(), 92.0);
    let (rect, _) = ui.allocate_exact_size(desired, egui::Sense::hover());
    let painter = ui.painter_at(rect);

    painter.rect_filled(rect, 6.0, Color32::from_rgb(14, 13, 9));
    painter.rect_stroke(
        rect,
        6.0,
        Stroke::new(1.0_f32, Color32::from_rgb(43, 42, 39)),
        egui::StrokeKind::Inside,
    );

    let inner = rect.shrink2(Vec2::new(8.0, 14.0));
    let to_pt = |prog: f32, kmh: f32| -> Pos2 {
        Pos2::new(
            inner.left() + prog.clamp(0.0, 1.0) * inner.width(),
            inner.bottom() - (kmh / 380.0).clamp(0.0, 1.0) * inner.height(),
        )
    };

    if best_trace.len() >= 2 {
        for w in best_trace.windows(2) {
            if (w[1].0 - w[0].0).abs() < 0.25 {
                painter.line_segment(
                    [to_pt(w[0].0, w[0].1), to_pt(w[1].0, w[1].1)],
                    Stroke::new(1.5_f32, GOLD),
                );
            }
        }
    }
    if leader_trace.len() >= 2 {
        for w in leader_trace.windows(2) {
            if (w[1].0 - w[0].0).abs() < 0.25 {
                painter.line_segment(
                    [to_pt(w[0].0, w[0].1), to_pt(w[1].0, w[1].1)],
                    Stroke::new(1.8_f32, ACCENT),
                );
            }
        }
    }

    painter.text(
        Pos2::new(inner.left() + 2.0, rect.top() + 2.0),
        egui::Align2::LEFT_TOP,
        "SPEED vs LAP (km/h)",
        FontId::monospace(8.5),
        Color32::from_rgb(158, 164, 169),
    );
}

/// Renders the live Genetic Species Distribution Bar (Phylogenetic Lineage Breakdown).
pub fn draw_species_bar(ui: &mut egui::Ui, counts: &[usize; 6]) {
    let total: usize = counts.iter().sum();
    if total == 0 {
        return;
    }
    let desired = Vec2::new(ui.available_width(), 12.0);
    let (rect, _) = ui.allocate_exact_size(desired, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let palette = [
        ACCENT,
        EMERALD,
        Color32::from_rgb(250, 138, 40),
        Color32::from_rgb(208, 96, 255),
        CRIMSON,
        GOLD,
    ];
    let mut x = rect.left();
    for (i, &c) in counts.iter().enumerate() {
        if c == 0 {
            continue;
        }
        let w = rect.width() * (c as f32 / total as f32);
        painter.rect_filled(
            Rect::from_min_max(Pos2::new(x, rect.top()), Pos2::new(x + w, rect.bottom())),
            2.0,
            palette[i % palette.len()],
        );
        x += w;
    }
}

/// Custom AAA motorsport section header (accent pip + bold monospace label + subtle rule).
pub fn f1_section_header(ui: &mut egui::Ui, title: &str, accent: Color32) {
    ui.add_space(4.0);
    let desired = Vec2::new(ui.available_width(), 18.0);
    let (rect, _) = ui.allocate_exact_size(desired, egui::Sense::hover());
    let p = ui.painter();
    let pip = Rect::from_min_size(Pos2::new(rect.left(), rect.center().y - 5.0), Vec2::new(3.0, 10.0));
    p.rect_filled(pip, 1.5, accent);
    let g = p.layout_no_wrap(title.to_string(), FontId::monospace(10.5), accent);
    let text_right = rect.left() + 10.0 + g.size().x;
    p.galley(Pos2::new(rect.left() + 10.0, rect.center().y - g.size().y * 0.5), g, accent);
    if text_right + 10.0 < rect.right() {
        p.line_segment(
            [Pos2::new(text_right + 8.0, rect.center().y), Pos2::new(rect.right(), rect.center().y)],
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 48)),
        );
    }
    ui.add_space(2.0);
}

/// Custom-painted animated pill toggle switch (replaces ugly default egui checkboxes!).
pub fn f1_toggle(ui: &mut egui::Ui, label: &str, value: &mut bool, accent: Color32) -> bool {
    let desired = Vec2::new(ui.available_width(), 28.0);
    let (rect, resp) = ui.allocate_exact_size(desired, egui::Sense::click());
    let mut changed = false;
    if resp.clicked() {
        *value = !*value;
        changed = true;
    }
    let h = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.12);
    let t = ui.ctx().animate_bool_with_time(resp.id.with("on"), *value, 0.14);
    let p = ui.painter();

    let row_bg = Color32::from_rgba_unmultiplied(
        (24.0 + 12.0 * h) as u8,
        (23.0 + 12.0 * h) as u8,
        (22.0 + 12.0 * h) as u8,
        (110.0 + 70.0 * h) as u8,
    );
    p.rect_filled(rect, 7.0, row_bg);

    p.text(
        Pos2::new(rect.left() + 8.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.5),
        if *value { Color32::from_rgb(247, 247, 244) } else { Color32::from_rgb(185, 188, 191) },
    );

    let sw_w = 34.0;
    let sw_h = 18.0;
    let sw_rect = Rect::from_min_size(
        Pos2::new(rect.right() - sw_w - 6.0, rect.center().y - sw_h * 0.5),
        Vec2::new(sw_w, sw_h),
    );
    let sw_bg = Color32::from_rgb(
        (30.0 + (accent.r() as f32 - 30.0) * t) as u8,
        (38.0 + (accent.g() as f32 - 38.0) * t) as u8,
        (54.0 + (accent.b() as f32 - 54.0) * t) as u8,
    );
    p.rect_filled(sw_rect, sw_h * 0.5, sw_bg);
    p.rect_stroke(
        sw_rect,
        sw_h * 0.5,
        Stroke::new(1.0_f32, if *value { Color32::from_rgba_unmultiplied(255, 255, 251, 90) } else { Color32::from_rgb(70, 70, 68) }),
        egui::StrokeKind::Inside,
    );
    let knob_x = sw_rect.left() + 9.0 + (sw_w - 18.0) * t;
    p.circle_filled(Pos2::new(knob_x, sw_rect.center().y), 6.5, Color32::WHITE);
    changed
}

/// Custom-painted AAA motorsport slider for f32 values (glowing fill + crisp thumb + mono readout).
pub fn f1_slider_f32(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    decimals: usize,
    suffix: &str,
    accent: Color32,
) -> bool {
    let desired = Vec2::new(ui.available_width(), 34.0);
    let (rect, resp) = ui.allocate_exact_size(desired, egui::Sense::click_and_drag());
    let min = *range.start();
    let max = *range.end();
    let mut changed = false;

    let track_rect = Rect::from_min_max(
        Pos2::new(rect.left() + 4.0, rect.bottom() - 10.0),
        Pos2::new(rect.right() - 4.0, rect.bottom() - 4.0),
    );
    if (resp.clicked() || resp.dragged())
        && let Some(pos) = resp.interact_pointer_pos() {
            let norm = ((pos.x - track_rect.left()) / track_rect.width().max(1.0)).clamp(0.0, 1.0);
            *value = min + norm * (max - min);
            changed = true;
        }

    let h = ui.ctx().animate_bool_with_time(resp.id, resp.hovered() || resp.dragged(), 0.12);
    let norm = ((*value - min) / (max - min).max(1e-5)).clamp(0.0, 1.0);
    let p = ui.painter();

    p.text(
        Pos2::new(rect.left() + 4.0, rect.top() + 9.0),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(11.5),
        Color32::from_rgb(199, 202, 205),
    );
    let val_str = format!("{:.*} {}", decimals, *value, suffix).trim().to_string();
    p.text(
        Pos2::new(rect.right() - 4.0, rect.top() + 9.0),
        egui::Align2::RIGHT_CENTER,
        val_str,
        FontId::monospace(11.0),
        accent,
    );

    p.rect_filled(track_rect, 3.0, Color32::from_rgb(33, 32, 28));
    let fill_w = track_rect.width() * norm;
    if fill_w > 1.0 {
        let fill_rect = Rect::from_min_size(track_rect.min, Vec2::new(fill_w, track_rect.height()));
        p.rect_filled(fill_rect, 3.0, accent);
    }
    let knob_x = track_rect.left() + fill_w;
    let knob_r = 5.5 + 1.5 * h;
    p.circle_filled(Pos2::new(knob_x, track_rect.center().y), knob_r, Color32::WHITE);
    p.circle_stroke(Pos2::new(knob_x, track_rect.center().y), knob_r, Stroke::new(1.5_f32, accent));
    changed
}

/// Custom-painted AAA motorsport slider for usize values (supports logarithmic scale for Population!).
pub fn f1_slider_usize(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut usize,
    range: std::ops::RangeInclusive<usize>,
    logarithmic: bool,
    accent: Color32,
) -> bool {
    let min = *range.start() as f32;
    let max = *range.end() as f32;
    let mut norm = if logarithmic && min > 0.0 {
        ((*value as f32).max(min).ln() - min.ln()) / (max.ln() - min.ln()).max(1e-5)
    } else {
        (*value as f32 - min) / (max - min).max(1e-5)
    };
    norm = norm.clamp(0.0, 1.0);

    let desired = Vec2::new(ui.available_width(), 34.0);
    let (rect, resp) = ui.allocate_exact_size(desired, egui::Sense::click_and_drag());
    let mut changed = false;
    let track_rect = Rect::from_min_max(
        Pos2::new(rect.left() + 4.0, rect.bottom() - 10.0),
        Pos2::new(rect.right() - 4.0, rect.bottom() - 4.0),
    );
    if (resp.clicked() || resp.dragged())
        && let Some(pos) = resp.interact_pointer_pos() {
            let n = ((pos.x - track_rect.left()) / track_rect.width().max(1.0)).clamp(0.0, 1.0);
            let raw = if logarithmic && min > 0.0 {
                (min.ln() + n * (max.ln() - min.ln())).exp()
            } else {
                min + n * (max - min)
            };
            let v = (raw.round() as usize).clamp(*range.start(), *range.end());
            if v != *value {
                *value = v;
                changed = true;
            }
            norm = n;
        }

    let h = ui.ctx().animate_bool_with_time(resp.id, resp.hovered() || resp.dragged(), 0.12);
    let p = ui.painter();
    p.text(
        Pos2::new(rect.left() + 4.0, rect.top() + 9.0),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(11.5),
        Color32::from_rgb(199, 202, 205),
    );
    p.text(
        Pos2::new(rect.right() - 4.0, rect.top() + 9.0),
        egui::Align2::RIGHT_CENTER,
        format!("{}", *value),
        FontId::monospace(11.0),
        accent,
    );
    p.rect_filled(track_rect, 3.0, Color32::from_rgb(33, 32, 28));
    let fill_w = track_rect.width() * norm;
    if fill_w > 1.0 {
        let fill_rect = Rect::from_min_size(track_rect.min, Vec2::new(fill_w, track_rect.height()));
        p.rect_filled(fill_rect, 3.0, accent);
    }
    let knob_x = track_rect.left() + fill_w;
    let knob_r = 5.5 + 1.5 * h;
    p.circle_filled(Pos2::new(knob_x, track_rect.center().y), knob_r, Color32::WHITE);
    p.circle_stroke(Pos2::new(knob_x, track_rect.center().y), knob_r, Stroke::new(1.5_f32, accent));
    changed
}

/// Libellé d'une entrée selon le schéma d'observation v2 (rayons + entrées dérivées).
fn input_label(input_len: usize, i: usize) -> String {
    let derived = crate::observe::ObservationSchema::DERIVED;
    let rays = input_len.saturating_sub(derived);
    if i < rays {
        format!("R{}", i + 1)
    } else {
        crate::observe::DERIVED_LABELS.get(i - rays).map(|s| s.to_string()).unwrap_or_else(|| format!("IN{i}"))
    }
}


/// Action choisie sur l'écran de résultats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResultsAction {
    None,
    Next,
    Retry,
    Circuits,
    Menu,
}

fn fmt_race_time(t: f32) -> String {
    let m = (t / 60.0).floor() as u32;
    format!("{}:{:05.2}", m, t - m as f32 * 60.0)
}

fn car_code(car: &Car) -> String {
    car.custom_code
        .clone()
        .unwrap_or_else(|| CUP_DRIVERS[car.driver_idx.unwrap_or(0) % CUP_DRIVERS.len()].code.to_string())
}

fn car_team_color(car: &Car) -> Color32 {
    let c = car.team_color.unwrap_or([0.7, 0.7, 0.7, 1.0]);
    Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8)
}

/// Écran de fin de manche : classement, podium et championnat. Retourne l'action cliquée.
pub fn draw_race_results(ui: &mut egui::Ui, sim: &Simulation, track_name: &str) -> ResultsAction {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(780.0, 548.0), egui::Sense::hover());
    let p = ui.painter().clone();
    p.add(egui::Shape::convex_polygon(
        chamfer_poly(rect, 24.0),
        Color32::from_rgba_unmultiplied(17, 16, 12, 248),
        Stroke::new(1.4_f32, Color32::from_rgb(70, 70, 68)),
    ));
    let cup = &sim.cup;
    let last = cup.round + 1 >= cup.total_rounds;
    let single = cup.total_rounds <= 1;
    let lx = rect.left() + 28.0;

    p.text(
        Pos2::new(lx, rect.top() + 30.0),
        egui::Align2::LEFT_CENTER,
        format!("ROUND {}/{}  ·  {}", cup.round + 1, cup.total_rounds, track_name.to_uppercase()),
        FontId::monospace(11.0),
        ACCENT,
    );
    p.text(
        Pos2::new(lx, rect.top() + 60.0),
        egui::Align2::LEFT_CENTER,
        if last && !single { "FINAL RESULT" } else { "RACE RESULT" },
        FontId::proportional(28.0),
        Color32::WHITE,
    );
    p.rect_filled(Rect::from_min_size(Pos2::new(lx, rect.top() + 82.0), Vec2::new(64.0, 3.0)), 0.0, GOLD);

    // Classement de la manche.
    let winner_time = cup
        .live_order
        .first()
        .and_then(|&i| sim.cars.get(i))
        .filter(|c| c.finished_cup)
        .map(|c| c.finish_time);
    let y0 = rect.top() + 102.0;
    for (x, label, align) in [
        (lx + 6.0, "POS", egui::Align2::LEFT_CENTER),
        (lx + 52.0, "DRIVER", egui::Align2::LEFT_CENTER),
        (lx + 400.0, "TIME", egui::Align2::RIGHT_CENTER),
        (lx + 446.0, "PTS", egui::Align2::RIGHT_CENTER),
    ] {
        p.text(Pos2::new(x, y0 + 8.0), align, label, FontId::monospace(9.0), Color32::from_rgb(133, 138, 142));
    }
    for (rank, &idx) in cup.live_order.iter().take(10).enumerate() {
        let Some(car) = sim.cars.get(idx) else { continue };
        let row = Rect::from_min_size(Pos2::new(lx, y0 + 22.0 + rank as f32 * 29.0), Vec2::new(450.0, 26.0));
        p.add(egui::Shape::convex_polygon(
            chamfer_poly(row, 7.0),
            if rank == 0 { Color32::from_rgb(34, 30, 16) } else if rank % 2 == 0 { Color32::from_rgb(26, 25, 21) } else { Color32::from_rgb(21, 20, 16) },
            Stroke::NONE,
        ));
        p.rect_filled(Rect::from_min_size(Pos2::new(row.left() + 34.0, row.top() + 5.0), Vec2::new(3.0, 16.0)), 0.0, car_team_color(car));
        p.text(
            Pos2::new(row.left() + 18.0, row.center().y),
            egui::Align2::CENTER_CENTER,
            format!("{}", rank + 1),
            FontId::monospace(12.5),
            if rank < 3 { GOLD } else { Color32::from_rgb(209, 210, 211) },
        );
        p.text(Pos2::new(row.left() + 48.0, row.center().y), egui::Align2::LEFT_CENTER, car_code(car), FontId::proportional(14.0), Color32::WHITE);
        let team = CUP_DRIVERS[car.driver_idx.unwrap_or(0) % CUP_DRIVERS.len()].team;
        p.text(Pos2::new(row.left() + 100.0, row.center().y), egui::Align2::LEFT_CENTER, team, FontId::proportional(11.0), Color32::from_rgb(143, 148, 152));
        let (txt, col) = if car.finished_cup {
            match winner_time {
                Some(w) if rank > 0 => (format!("+{:.2}s", (car.finish_time - w).max(0.0)), Color32::from_rgb(209, 210, 211)),
                _ => (fmt_race_time(car.finish_time), Color32::WHITE),
            }
        } else if !car.alive {
            ("DNF".to_string(), CRIMSON)
        } else {
            ("—".to_string(), Color32::from_rgb(143, 148, 152))
        };
        p.text(Pos2::new(row.right() - 54.0, row.center().y), egui::Align2::RIGHT_CENTER, txt, FontId::monospace(11.5), col);
        p.text(
            Pos2::new(row.right() - 10.0, row.center().y),
            egui::Align2::RIGHT_CENTER,
            F1_POINTS.get(rank).map_or(String::new(), |pt| format!("+{pt}")),
            FontId::monospace(11.5),
            EMERALD,
        );
    }

    // Podium (2e, 1er, 3e).
    let px = rect.left() + 508.0;
    let base = rect.top() + 232.0;
    let cx = px + 120.0;
    for (order_idx, dx, h, col, label) in [
        (1usize, -84.0_f32, 86.0_f32, Color32::from_rgb(207, 208, 208), "2"),
        (0, 0.0, 118.0, GOLD, "1"),
        (2, 84.0, 64.0, Color32::from_rgb(205, 127, 80), "3"),
    ] {
        let Some(car) = cup.live_order.get(order_idx).and_then(|&i| sim.cars.get(i)) else { continue };
        let blk = Rect::from_center_size(Pos2::new(cx + dx, base - h * 0.5), Vec2::new(76.0, h));
        p.add(egui::Shape::convex_polygon(
            chamfer_poly(blk, 10.0),
            Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 36),
            Stroke::new(1.4_f32, col),
        ));
        p.text(Pos2::new(blk.center().x, blk.top() + 24.0), egui::Align2::CENTER_CENTER, label, FontId::proportional(26.0), col);
        p.text(Pos2::new(blk.center().x, blk.top() - 10.0), egui::Align2::CENTER_CENTER, car_code(car), FontId::proportional(13.0), Color32::WHITE);
    }

    // Championnat.
    let sy = rect.top() + 262.0;
    p.text(Pos2::new(px, sy), egui::Align2::LEFT_CENTER, "CHAMPIONSHIP", FontId::monospace(10.0), GOLD);
    for (i, e) in cup.standings.iter().take(6).enumerate() {
        let row = Rect::from_min_size(Pos2::new(px, sy + 14.0 + i as f32 * 27.0), Vec2::new(244.0, 24.0));
        p.add(egui::Shape::convex_polygon(chamfer_poly(row, 6.0), Color32::from_rgb(23, 22, 18), Stroke::NONE));
        p.text(Pos2::new(row.left() + 12.0, row.center().y), egui::Align2::CENTER_CENTER, format!("{}", i + 1), FontId::monospace(11.0), if i == 0 { GOLD } else { Color32::from_rgb(199, 200, 201) });
        p.text(Pos2::new(row.left() + 30.0, row.center().y), egui::Align2::LEFT_CENTER, &e.code, FontId::proportional(12.5), Color32::WHITE);
        p.text(Pos2::new(row.left() + 76.0, row.center().y), egui::Align2::LEFT_CENTER, &e.team, FontId::proportional(10.5), Color32::from_rgb(143, 148, 152));
        p.text(Pos2::new(row.right() - 10.0, row.center().y), egui::Align2::RIGHT_CENTER, format!("{} pts", e.points), FontId::monospace(11.0), Color32::WHITE);
    }

    // Course en ligne : tous les pairs doivent voir le même numéro. S'il diffère, une machine a divergé.
    if single {
        p.text(
            Pos2::new(lx, rect.bottom() - 16.0),
            egui::Align2::LEFT_CENTER,
            format!("RACE HASH {:016x}  ·  identical on every machine that ran this race", sim.state_hash()),
            FontId::monospace(9.5),
            Color32::from_rgb(130, 130, 124),
        );
    }

    // Actions.
    let by = rect.bottom() - 62.0;
    let mut action = ResultsAction::None;
    let mut x = lx;
    if !single {
        let w = if last { 190.0 } else { 170.0 };
        if f1_cut_button(ui, Rect::from_min_size(Pos2::new(x, by), Vec2::new(w, 38.0)), "res_next", if last { "New Grand Prix" } else { "Next round  ▶" }, GOLD, true).clicked() {
            action = ResultsAction::Next;
        }
        x += w + 12.0;
    }
    if !single {
        if f1_cut_button(ui, Rect::from_min_size(Pos2::new(x, by), Vec2::new(130.0, 38.0)), "res_retry", "Retry round", GOLD, false).clicked() {
            action = ResultsAction::Retry;
        }
        x += 130.0 + 12.0;
    }
    if f1_cut_button(ui, Rect::from_min_size(Pos2::new(x, by), Vec2::new(130.0, 38.0)), "res_circ", "Circuits", ACCENT, false).clicked() {
        action = ResultsAction::Circuits;
    }
    if f1_cut_button(ui, Rect::from_min_size(Pos2::new(rect.right() - 28.0 - 110.0, by), Vec2::new(110.0, 38.0)), "res_menu", "Menu", ACCENT, false).clicked() {
        action = ResultsAction::Menu;
    }
    action
}

/// Bandeau de course du joueur : position, tour, chrono. Dessiné dans l'angle haut-gauche.
pub fn draw_player_race_hud(painter: &egui::Painter, origin: Pos2, sim: &Simulation) {
    let Some(me) = sim.player_car.as_ref() else { return };
    let total = sim.cars.iter().filter(|c| c.alive).count() + 1;
    let pos = 1 + sim
        .cars
        .iter()
        .filter(|c| c.alive && c.total_progress > me.total_progress)
        .count();
    let r = Rect::from_min_size(origin, Vec2::new(214.0, 92.0));
    painter.add(egui::Shape::convex_polygon(
        chamfer_poly(r, 14.0),
        Color32::from_rgba_unmultiplied(17, 16, 12, 226),
        Stroke::new(1.2_f32, Color32::from_rgb(66, 66, 64)),
    ));
    painter.rect_filled(Rect::from_min_size(Pos2::new(r.left(), r.top() + 16.0), Vec2::new(3.0, r.height() - 32.0)), 0.0, CRIMSON);
    painter.text(Pos2::new(r.left() + 18.0, r.top() + 38.0), egui::Align2::LEFT_CENTER, format!("P{pos}"), FontId::proportional(36.0), Color32::WHITE);
    painter.text(Pos2::new(r.left() + 18.0, r.top() + 66.0), egui::Align2::LEFT_CENTER, format!("OF {total}  ·  LAP {}", me.laps + 1), FontId::monospace(10.0), Color32::from_rgb(152, 157, 162));
    painter.text(Pos2::new(r.right() - 14.0, r.top() + 24.0), egui::Align2::RIGHT_CENTER, "LAP TIME", FontId::monospace(8.5), Color32::from_rgb(133, 138, 142));
    painter.text(Pos2::new(r.right() - 14.0, r.top() + 44.0), egui::Align2::RIGHT_CENTER, fmt_race_time(me.current_lap_time), FontId::monospace(16.0), Color32::WHITE);
    painter.text(Pos2::new(r.right() - 14.0, r.top() + 66.0), egui::Align2::RIGHT_CENTER, "BEST", FontId::monospace(8.5), Color32::from_rgb(133, 138, 142));
    painter.text(
        Pos2::new(r.right() - 14.0, r.top() + 80.0),
        egui::Align2::RIGHT_CENTER,
        me.best_lap_time.map_or("--:--.--".to_string(), fmt_race_time),
        FontId::monospace(11.5),
        EMERALD,
    );
}


/// Cadre à coins coupés : remplace `egui::Frame` + `corner_radius` pour les panneaux et cartes.
/// Le polygone est réservé avant le contenu puis ajusté à sa taille réelle.
pub fn chamfer_frame<R>(
    ui: &mut egui::Ui,
    fill: Color32,
    stroke: Stroke,
    cut: f32,
    margin: egui::Margin,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    let slot = ui.painter().add(egui::Shape::Noop);
    let inner = egui::Frame::NONE.inner_margin(margin).show(ui, add_contents);
    ui.painter().set(
        slot,
        egui::Shape::convex_polygon(chamfer_poly(inner.response.rect, cut), fill, stroke),
    );
    inner
}


/// Traits de vitesse radiaux en bordure d'écran. `k` ∈ [0, 1] (0 = rien). Purement visuel, sans état :
/// chaque trait est déterminé par son indice et le temps, donc aucun coût mémoire.
pub fn draw_speed_streaks(painter: &egui::Painter, rect: Rect, k: f32, time: f32) {
    if k <= 0.02 {
        return;
    }
    let c = rect.center();
    let reach = (rect.width() * rect.width() + rect.height() * rect.height()).sqrt() * 0.5;
    let n = 34;
    for i in 0..n {
        // Hachage entier simple : angle, phase et vitesse propres à chaque trait.
        let h = (i as u32).wrapping_mul(2654435761).rotate_left(7) ^ 0x9E37_79B9;
        let a = (h & 0xFFFF) as f32 / 65535.0 * std::f32::consts::TAU;
        let speed = 0.9 + ((h >> 16) & 0xFF) as f32 / 255.0 * 0.8;
        let phase = ((time * speed * (0.8 + 1.2 * k)) + (h >> 24) as f32 / 255.0).fract();
        let r0 = reach * (0.52 + 0.46 * phase);
        let len = reach * (0.04 + 0.16 * k) * (0.4 + phase);
        let fade = (phase * (1.0 - phase) * 4.0).clamp(0.0, 1.0);
        let alpha = (fade * k * 90.0) as u8;
        let d = Vec2::new(a.cos(), a.sin());
        painter.line_segment(
            [c + d * r0, c + d * (r0 + len)],
            Stroke::new(1.4_f32, Color32::from_rgba_unmultiplied(217, 223, 229, alpha)),
        );
    }
}


/// Carte « Apex Evolution » : l'optimiseur unique du jeu et la part actuelle de ses quatre opérateurs.
pub fn draw_apex_card(ui: &mut egui::Ui, sim: &Simulation) {
    chamfer_frame(
        ui,
        Color32::from_rgb(24, 23, 19),
        Stroke::new(1.0_f32, Color32::from_rgb(59, 59, 57)),
        12.0,
        egui::Margin::same(10),
        |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new("APEX EVOLUTION").monospace().strong().size(11.0).color(GOLD));
            ui.label(
                egui::RichText::new("One optimiser. The shares below are re-tuned every generation by which operator's children make the elite.")
                    .size(10.0)
                    .color(Color32::from_rgb(134, 139, 144)),
            );
            ui.add_space(4.0);
            let ops = [
                ("LOCAL", "mutate an elite, own step size", ACCENT),
                ("MIRROR", "± search around the elite centre", GOLD),
                ("CROSS", "swap whole neurons between elites", EMERALD),
                ("GENES", "sparse strong mutation of 8 % of weights", Color32::from_rgb(222, 112, 142)),
                ("DRIFT", "extend the elite centre's last move (momentum)", Color32::from_rgb(120, 170, 235)),
            ];
            for (k, (name, hint, col)) in ops.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 18.0), egui::Sense::hover());
                let p = ui.painter();
                p.text(Pos2::new(r.left() + 2.0, r.center().y), egui::Align2::LEFT_CENTER, *name, FontId::monospace(9.5), *col);
                let bar = Rect::from_min_max(Pos2::new(r.left() + 52.0, r.center().y - 3.0), Pos2::new(r.right() - 40.0, r.center().y + 3.0));
                p.add(egui::Shape::convex_polygon(chamfer_poly(bar, 3.0), Color32::from_rgb(33, 32, 28), Stroke::NONE));
                let w = bar.width() * sim.apex_p[k].clamp(0.0, 1.0);
                if w > 2.0 {
                    p.add(egui::Shape::convex_polygon(
                        chamfer_poly(Rect::from_min_size(bar.min, Vec2::new(w, bar.height())), 3.0),
                        *col,
                        Stroke::NONE,
                    ));
                }
                p.text(
                    Pos2::new(r.right() - 2.0, r.center().y),
                    egui::Align2::RIGHT_CENTER,
                    format!("{:.0}%", sim.apex_p[k] * 100.0),
                    FontId::monospace(10.0),
                    Color32::WHITE,
                );
                resp.on_hover_text(*hint);
            }
        },
    );
}


/// Pastille d'état : point coloré, mot d'état et message, dans un cadre biseauté.
pub fn status_pill(ui: &mut egui::Ui, dot: Color32, word: &str, message: &str) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 30.0), egui::Sense::hover());
    let p = ui.painter();
    p.add(egui::Shape::convex_polygon(chamfer_poly(rect, 8.0), Color32::from_rgb(14, 13, 11), Stroke::new(1.0_f32, Color32::from_rgb(52, 50, 46))));
    p.circle_filled(Pos2::new(rect.left() + 16.0, rect.center().y), 5.0, dot);
    p.text(Pos2::new(rect.left() + 30.0, rect.center().y), egui::Align2::LEFT_CENTER, word, FontId::monospace(11.0), dot);
    let mut msg = message.to_string();
    while p.layout_no_wrap(msg.clone(), FontId::monospace(10.5), Color32::WHITE).size().x > w - 130.0 && msg.chars().count() > 8 {
        msg.pop();
    }
    p.text(Pos2::new(rect.left() + 118.0, rect.center().y), egui::Align2::LEFT_CENTER, msg, FontId::monospace(10.5), Color32::from_rgb(176, 178, 176));
}

/// Ligne de la liste des équipes du lobby : rang, nom, étiquette (HOST / YOU).
pub fn roster_row(ui: &mut egui::Ui, rank: usize, name: &str, tag: &str) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), egui::Sense::hover());
    let p = ui.painter();
    p.add(egui::Shape::convex_polygon(
        chamfer_poly(rect, 6.0),
        if rank.is_multiple_of(2) { Color32::from_rgb(22, 21, 19) } else { Color32::from_rgb(18, 17, 15) },
        Stroke::NONE,
    ));
    p.text(Pos2::new(rect.left() + 14.0, rect.center().y), egui::Align2::CENTER_CENTER, format!("{rank}"), FontId::monospace(11.5), if rank == 1 { GOLD } else { Color32::from_rgb(190, 190, 186) });
    p.text(Pos2::new(rect.left() + 32.0, rect.center().y), egui::Align2::LEFT_CENTER, name, FontId::proportional(13.0), Color32::WHITE);
    if !tag.is_empty() {
        p.text(Pos2::new(rect.right() - 10.0, rect.center().y), egui::Align2::RIGHT_CENTER, tag, FontId::monospace(10.0), if tag == "HOST" { GOLD } else { EMERALD });
    }
    ui.add_space(2.0);
}
