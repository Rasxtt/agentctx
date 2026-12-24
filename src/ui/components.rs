use crate::ir::AgentKind;
use crate::ui::theme::{
    agent_color, agent_display_name, agent_pill_colors, agent_short_name, with_alpha, ACCENT,
    ACCENT_CTA, ACCENT_CTA_HOVER, BG_BASE, BG_CARD, BG_INPUT, BG_SELECTED_CARD, BG_SELECTED_ROW,
    BG_SURFACE, BG_SURFACE_HOVER, BORDER_DIVIDER, BORDER_STRONG, BORDER_SUBTLE, DANGER, DOT_GRID,
    SUCCESS, SUCCESS_BG, SUCCESS_BORDER, SUCCESS_TEXT, TEXT_MUTED, TEXT_ON_CYAN, TEXT_PRIMARY,
    TEXT_SECONDARY, WARNING,
};
use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, Pos2, Rect, RichText, Rounding, Sense, Stroke, Vec2,
};

/// Diagonal two-node glowing bridge emblem (top-left of header).
pub fn brand_mark(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
    let p = ui.painter();
    let bl = Pos2::new(rect.left() + 6.0, rect.bottom() - 6.0);
    let tr = Pos2::new(rect.right() - 6.0, rect.top() + 6.0);
    let mid = Pos2::new(rect.center().x, rect.center().y);

    p.circle_filled(bl, 6.5, with_alpha(ACCENT, 30));
    p.circle_filled(tr, 6.5, with_alpha(ACCENT, 30));
    p.line_segment([bl, tr], Stroke::new(2.0_f32, ACCENT));
    p.circle_filled(bl, 3.6, ACCENT);
    p.circle_filled(tr, 3.6, ACCENT);
    p.circle_filled(mid, 1.8, Color32::from_rgb(165, 228, 255));
}

/// Top-right live process status pill (`● Codex Desktop: Ready` / `Open`).
pub fn header_process_pill(ui: &mut egui::Ui, name: &str, running: bool) {
    let (fill, border, dot, text_col, state) = if running {
        (
            with_alpha(WARNING, 22),
            with_alpha(WARNING, 85),
            WARNING,
            Color32::from_rgb(252, 211, 77),
            "Open",
        )
    } else {
        (SUCCESS_BG, SUCCESS_BORDER, SUCCESS, SUCCESS_TEXT, "Ready")
    };

    let label = format!("{name}: {state}");
    let galley = ui
        .painter()
        .layout_no_wrap(label, FontId::proportional(11.6), text_col);
    let pad_x = 10.0_f32;
    let dot_space = 13.0_f32;
    let size = Vec2::new(pad_x + dot_space + galley.size().x + pad_x, 28.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());

    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(6.0), fill);
    p.rect_stroke(rect, Rounding::same(6.0), Stroke::new(1.0_f32, border));
    p.circle_filled(
        Pos2::new(rect.left() + pad_x + 3.2, rect.center().y),
        3.2,
        dot,
    );
    p.galley(
        Pos2::new(
            rect.left() + pad_x + dot_space,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        text_col,
    );
}

#[derive(Debug, Clone, Copy)]
pub enum HeaderIcon {
    Refresh,
    Settings,
}

/// Crisp 28x28 dark square icon button with painted vector glyph.
pub fn icon_square_button(ui: &mut egui::Ui, icon: HeaderIcon, active: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    let hovered = resp.hovered();
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let fill = if active {
        BG_SELECTED_CARD
    } else if hovered {
        BG_SURFACE_HOVER
    } else {
        BG_SURFACE
    };
    let border = if active {
        ACCENT
    } else if hovered {
        BORDER_STRONG
    } else {
        BORDER_SUBTLE
    };
    let fg = if active || hovered {
        TEXT_PRIMARY
    } else {
        TEXT_SECONDARY
    };

    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(6.0), fill);
    p.rect_stroke(rect, Rounding::same(6.0), Stroke::new(1.0_f32, border));

    let c = rect.center();
    match icon {
        HeaderIcon::Refresh => {
            let r = 5.5_f32;
            let segments = 14;
            let mut pts = Vec::with_capacity(segments);
            for i in 0..segments {
                let t = -0.3 + (i as f32 / (segments - 1) as f32) * 4.8;
                pts.push(Pos2::new(c.x + r * t.cos(), c.y + r * t.sin()));
            }
            p.add(egui::Shape::line(pts, Stroke::new(1.4_f32, fg)));
            let tip = Pos2::new(c.x + r * (-0.3_f32).cos(), c.y + r * (-0.3_f32).sin());
            p.line_segment(
                [tip, Pos2::new(tip.x - 3.5, tip.y - 1.5)],
                Stroke::new(1.4_f32, fg),
            );
            p.line_segment(
                [tip, Pos2::new(tip.x + 0.5, tip.y - 3.8)],
                Stroke::new(1.4_f32, fg),
            );
        }
        HeaderIcon::Settings => {
            p.circle_stroke(c, 3.2, Stroke::new(1.4_f32, fg));
            for i in 0..6 {
                let a = (i as f32) * std::f32::consts::TAU / 6.0;
                let p0 = Pos2::new(c.x + 4.4 * a.cos(), c.y + 4.4 * a.sin());
                let p1 = Pos2::new(c.x + 6.4 * a.cos(), c.y + 6.4 * a.sin());
                p.line_segment([p0, p1], Stroke::new(1.5_f32, fg));
            }
        }
    }

    resp
}

/// Compact pill tag for agent kinds (`AGY`, `Claude`, `Codex`) without a leading dot.
pub fn agent_tag(ui: &mut egui::Ui, kind: AgentKind) {
    let (bg, border, fg) = agent_pill_colors(kind);
    egui::Frame::none()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .rounding(Rounding::same(5.0))
        .inner_margin(egui::Margin::symmetric(7.0, 2.0))
        .show(ui, |ui| {
            ui.label(
                RichText::new(agent_short_name(kind))
                    .size(11.0)
                    .strong()
                    .color(fg),
            );
        });
}

/// Sidebar segmented filter strip (`All 24 | AGY 10 | Claude 6 | Codex 8`).
pub fn sidebar_filter_bar(
    ui: &mut egui::Ui,
    current: &mut Option<AgentKind>,
    items: &[(Option<AgentKind>, &str, usize)],
) {
    egui::Frame::none()
        .fill(BG_BASE)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .rounding(Rounding::same(7.0))
        .inner_margin(egui::Margin::same(3.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let item_w = ((ui.available_width() - 9.0) / items.len() as f32).max(52.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                for (kind, label, count) in items {
                    let active = *current == *kind;
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(item_w, 25.0), Sense::click());
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    let p = ui.painter();
                    if active {
                        p.rect_filled(rect, Rounding::same(5.0), BG_SURFACE_HOVER);
                        p.rect_stroke(
                            rect,
                            Rounding::same(5.0),
                            Stroke::new(1.0_f32, BORDER_STRONG),
                        );
                    } else if resp.hovered() {
                        p.rect_filled(rect, Rounding::same(5.0), with_alpha(BG_SURFACE_HOVER, 110));
                    }

                    let mut job = egui::text::LayoutJob::default();
                    job.append(
                        label,
                        0.0,
                        egui::TextFormat {
                            font_id: FontId::proportional(11.8),
                            color: if active { TEXT_PRIMARY } else { TEXT_SECONDARY },
                            ..Default::default()
                        },
                    );
                    job.append(
                        &format!(" {count}"),
                        0.0,
                        egui::TextFormat {
                            font_id: FontId::proportional(11.2),
                            color: if active { TEXT_SECONDARY } else { TEXT_MUTED },
                            ..Default::default()
                        },
                    );
                    let galley = ui.fonts(|f| f.layout_job(job));
                    let text_pos = Pos2::new(
                        rect.center().x - galley.size().x * 0.5,
                        rect.center().y - galley.size().y * 0.5,
                    );
                    p.galley(text_pos, galley, TEXT_PRIMARY);

                    if resp.clicked() {
                        *current = *kind;
                    }
                }
            });
        });
}

/// Recessed search bar with painted magnifying glass icon and inline `Ctrl+K` keycap.
pub fn search_input_bar(ui: &mut egui::Ui, query: &mut String, request_focus: bool) {
    egui::Frame::none()
        .fill(BG_INPUT)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .rounding(Rounding::same(7.0))
        .inner_margin(egui::Margin::symmetric(9.0, 5.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 7.0;
                // Magnifying glass vector icon
                let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                let p = ui.painter();
                let lens = Pos2::new(icon_rect.left() + 5.5, icon_rect.top() + 5.5);
                p.circle_stroke(lens, 4.2, Stroke::new(1.3_f32, TEXT_MUTED));
                p.line_segment(
                    [
                        Pos2::new(lens.x + 3.0, lens.y + 3.0),
                        Pos2::new(icon_rect.right() - 1.5, icon_rect.bottom() - 1.5),
                    ],
                    Stroke::new(1.4_f32, TEXT_MUTED),
                );

                let right_badge_w = if query.is_empty() { 48.0 } else { 24.0 };
                let edit_w = (ui.available_width() - right_badge_w - 6.0).max(80.0);
                let resp = ui.add(
                    egui::TextEdit::singleline(query)
                        .frame(false)
                        .hint_text(RichText::new("Search sessions...").color(TEXT_MUTED))
                        .desired_width(edit_w),
                );
                if request_focus {
                    resp.request_focus();
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if query.is_empty() {
                        egui::Frame::none()
                            .fill(BG_SURFACE)
                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                            .rounding(Rounding::same(4.0))
                            .inner_margin(egui::Margin::symmetric(5.0, 1.5))
                            .show(ui, |ui| {
                                ui.label(RichText::new("Ctrl+K").size(10.5).color(TEXT_MUTED));
                            });
                    } else if ui
                        .add(
                            egui::Button::new(RichText::new("✕").size(10.5).color(TEXT_MUTED))
                                .frame(false),
                        )
                        .clicked()
                    {
                        query.clear();
                    }
                });
            });
        });
}

/// Edge-to-edge flush session list item with 1px horizontal divider and 3px left bar on selection.
#[allow(clippy::too_many_arguments)]
pub fn flush_session_row(
    ui: &mut egui::Ui,
    agent: AgentKind,
    title: &str,
    turns: usize,
    rel_time: &str,
    selected: bool,
) -> bool {
    let accent = agent_color(agent);
    let bg = if selected {
        BG_SELECTED_ROW
    } else {
        Color32::TRANSPARENT
    };

    let bg_shape_idx = ui.painter().add(egui::Shape::Noop);
    let inner = egui::Frame::none()
        .fill(bg)
        .inner_margin(egui::Margin {
            left: 16.0,
            right: 14.0,
            top: 11.0,
            bottom: 11.0,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            agent_tag(ui, agent);
            ui.add_space(5.0);
            ui.add(
                egui::Label::new(RichText::new(title).size(13.5).strong().color(if selected {
                    TEXT_PRIMARY
                } else {
                    Color32::from_rgb(220, 228, 240)
                }))
                .truncate(),
            );
            ui.add_space(2.0);
            let meta = if selected {
                format!("{turns} turns  ·  Updated {rel_time}")
            } else {
                format!("{turns} turns  ·  {rel_time}")
            };
            ui.add(egui::Label::new(RichText::new(meta).size(11.5).color(TEXT_MUTED)).truncate());
        });

    let rect = inner.response.rect;
    let resp = inner.response.interact(Sense::click());
    let p = ui.painter();

    if selected {
        let bar = Rect::from_min_max(
            Pos2::new(rect.left(), rect.top()),
            Pos2::new(rect.left() + 3.0, rect.bottom()),
        );
        p.rect_filled(bar, Rounding::ZERO, accent);
    } else if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        p.set(
            bg_shape_idx,
            egui::Shape::rect_filled(rect, Rounding::ZERO, with_alpha(BG_SURFACE_HOVER, 115)),
        );
    }

    // Crisp 1px bottom hairline divider
    p.line_segment(
        [
            Pos2::new(rect.left(), rect.bottom()),
            Pos2::new(rect.right(), rect.bottom()),
        ],
        Stroke::new(1.0_f32, BORDER_DIVIDER),
    );

    resp.clicked()
}

/// Clean underline tab strip with 2px electric sky-blue active underline (matches mockup).
pub fn underline_tabs<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    current: &mut T,
    items: &[(T, &str)],
) {
    let start_pos = ui.cursor().min;
    let full_w = ui.available_width();

    let mut active_span: Option<(f32, f32, f32)> = None;
    let mut max_bottom = start_pos.y + 18.0;

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 22.0;
        for (val, label) in items {
            let active = *current == *val;
            let text = RichText::new(*label).size(13.5).strong().color(if active {
                TEXT_PRIMARY
            } else {
                TEXT_SECONDARY
            });
            let resp = ui.add(egui::Label::new(text).sense(Sense::click()));
            max_bottom = max_bottom.max(resp.rect.bottom());
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if resp.clicked() {
                *current = *val;
            }
            if active {
                active_span = Some((
                    resp.rect.left() - 2.0,
                    resp.rect.right() + 2.0,
                    resp.rect.bottom(),
                ));
            }
        }
    });

    let line_y = max_bottom + 8.0;
    ui.painter().line_segment(
        [
            Pos2::new(start_pos.x, line_y),
            Pos2::new(start_pos.x + full_w, line_y),
        ],
        Stroke::new(1.0_f32, BORDER_DIVIDER),
    );
    if let Some((x0, x1, _)) = active_span {
        ui.painter().line_segment(
            [Pos2::new(x0, line_y), Pos2::new(x1, line_y)],
            Stroke::new(2.2_f32, ACCENT),
        );
    }
    ui.add_space(12.0);
}

/// Signature dot-matrix visual pipeline container (`[● Antigravity ▲] ── [Mode] ──► [● Codex Desktop]`).
pub fn dotted_pipeline_box(ui: &mut egui::Ui, from: AgentKind, to: AgentKind) {
    let mode_label = match (from, to) {
        (AgentKind::Antigravity, AgentKind::Antigravity) => "Native DB + Brain Sync",
        (_, AgentKind::Codex) => "SQLite + Sidebar Sync",
        (_, AgentKind::ClaudeCode) => "JSONL + History Sync",
        (_, AgentKind::Antigravity) => "Auto-Rules + Recent Turns",
    };

    let height = 92.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let p = ui.painter();

    // Recessed container + subtle dot grid
    p.rect_filled(rect, Rounding::same(8.0), BG_BASE);
    p.rect_stroke(
        rect,
        Rounding::same(8.0),
        Stroke::new(1.0_f32, BORDER_SUBTLE),
    );

    let step = 16.0_f32;
    let mut y = rect.top() + 10.0;
    while y < rect.bottom() - 6.0 {
        let mut x = rect.left() + 12.0;
        while x < rect.right() - 6.0 {
            p.circle_filled(Pos2::new(x, y), 0.9, DOT_GRID);
            x += step;
        }
        y += step;
    }

    // Layout geometry centered inside the dot-grid canvas
    let cy = rect.center().y;
    let cx = rect.center().x;
    let node_h = 40.0;
    let src_w = 148.0;
    let dst_w = 154.0;
    let mid_w = 144.0;
    let gap = 42.0;

    let total_w = src_w + gap + mid_w + gap + dst_w;
    let scale = ((rect.width() - 32.0) / total_w).min(1.0);
    let s_src_w = src_w * scale;
    let s_dst_w = dst_w * scale;
    let s_mid_w = mid_w * scale;
    let s_gap = gap * scale;

    let start_x = cx - (s_src_w + s_gap + s_mid_w + s_gap + s_dst_w) * 0.5;
    let src_rect = Rect::from_min_size(
        Pos2::new(start_x, cy - node_h * 0.5),
        Vec2::new(s_src_w, node_h),
    );
    let mid_rect = Rect::from_min_size(
        Pos2::new(src_rect.right() + s_gap, cy - 13.0),
        Vec2::new(s_mid_w, 26.0),
    );
    let dst_rect = Rect::from_min_size(
        Pos2::new(mid_rect.right() + s_gap, cy - node_h * 0.5),
        Vec2::new(s_dst_w, node_h),
    );

    let from_col = agent_color(from);
    let to_col = agent_color(to);

    // Connector line + arrowhead
    p.line_segment(
        [
            Pos2::new(src_rect.right(), cy),
            Pos2::new(mid_rect.left(), cy),
        ],
        Stroke::new(1.5_f32, ACCENT),
    );
    p.line_segment(
        [
            Pos2::new(mid_rect.right(), cy),
            Pos2::new(dst_rect.left() - 2.0, cy),
        ],
        Stroke::new(1.5_f32, ACCENT),
    );
    let tip = Pos2::new(dst_rect.left() - 2.0, cy);
    p.line_segment(
        [Pos2::new(tip.x - 6.0, cy - 4.5), tip],
        Stroke::new(1.6_f32, ACCENT),
    );
    p.line_segment(
        [Pos2::new(tip.x - 6.0, cy + 4.5), tip],
        Stroke::new(1.6_f32, ACCENT),
    );

    // Soft Layered Glow around Source Node
    p.rect_filled(
        src_rect.expand(5.5),
        Rounding::same(13.0),
        with_alpha(from_col, 13),
    );
    p.rect_filled(
        src_rect.expand(2.5),
        Rounding::same(10.5),
        with_alpha(from_col, 24),
    );
    p.rect_filled(src_rect, Rounding::same(8.0), Color32::from_rgb(19, 28, 43));
    p.rect_stroke(
        src_rect,
        Rounding::same(8.0),
        Stroke::new(1.4_f32, from_col),
    );
    p.circle_filled(Pos2::new(src_rect.left() + 18.0, cy), 4.0, from_col);
    p.text(
        Pos2::new(src_rect.left() + 30.0, cy),
        Align2::LEFT_CENTER,
        agent_display_name(from),
        FontId::proportional(13.5),
        TEXT_PRIMARY,
    );
    if from == AgentKind::Antigravity {
        let gx = src_rect.right() - 18.0;
        p.line_segment(
            [Pos2::new(gx - 5.0, cy + 5.5), Pos2::new(gx, cy - 5.5)],
            Stroke::new(2.0_f32, Color32::from_rgb(138, 198, 255)),
        );
        p.line_segment(
            [Pos2::new(gx, cy - 5.5), Pos2::new(gx + 5.0, cy + 5.5)],
            Stroke::new(2.0_f32, ACCENT),
        );
        p.line_segment(
            [Pos2::new(gx - 3.2, cy + 2.2), Pos2::new(gx + 3.2, cy + 2.2)],
            Stroke::new(1.4_f32, with_alpha(ACCENT, 190)),
        );
    }

    // Center Mode Pill
    p.rect_filled(mid_rect, Rounding::same(13.0), BG_SURFACE);
    p.rect_stroke(
        mid_rect,
        Rounding::same(13.0),
        Stroke::new(1.0_f32, BORDER_STRONG),
    );
    p.text(
        mid_rect.center(),
        Align2::CENTER_CENTER,
        mode_label,
        FontId::proportional(11.0),
        TEXT_SECONDARY,
    );

    // Target Node
    p.rect_filled(dst_rect, Rounding::same(8.0), Color32::from_rgb(18, 25, 37));
    p.rect_stroke(
        dst_rect,
        Rounding::same(8.0),
        Stroke::new(1.1_f32, BORDER_STRONG),
    );
    p.circle_filled(Pos2::new(dst_rect.left() + 18.0, cy), 4.0, to_col);
    p.text(
        Pos2::new(dst_rect.left() + 30.0, cy),
        Align2::LEFT_CENTER,
        agent_display_name(to),
        FontId::proportional(13.5),
        TEXT_PRIMARY,
    );
}

/// Destination card matching the 3-column mockup tiles.
pub fn destination_card(
    ui: &mut egui::Ui,
    kind: AgentKind,
    selected: bool,
    subtitle: &str,
    width: f32,
) -> bool {
    let color = agent_color(kind);
    let fill = if selected { BG_SELECTED_CARD } else { BG_CARD };
    let stroke = if selected {
        Stroke::new(1.3_f32, ACCENT)
    } else {
        Stroke::new(1.0_f32, BORDER_SUBTLE)
    };

    let inner = egui::Frame::none()
        .fill(fill)
        .stroke(stroke)
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::symmetric(13.0, 10.0))
        .show(ui, |ui| {
            ui.set_width((width - 28.0).max(115.0));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 7.0;
                    let (dot, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                    ui.painter().circle_filled(dot.center(), 4.0, color);
                    ui.label(
                        RichText::new(agent_display_name(kind))
                            .size(13.2)
                            .strong()
                            .color(if selected {
                                TEXT_PRIMARY
                            } else {
                                Color32::from_rgb(218, 226, 238)
                            }),
                    );
                });
                ui.label(RichText::new(subtitle).size(11.3).color(TEXT_MUTED));
            });
        });

    let resp = inner.response.interact(Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        if !selected {
            ui.painter().rect_stroke(
                resp.rect,
                Rounding::same(8.0),
                Stroke::new(1.0_f32, BORDER_STRONG),
            );
        }
    }
    resp.clicked()
}

pub fn section_caps(ui: &mut egui::Ui, text: &str) {
    ui.label(
        RichText::new(text.to_uppercase())
            .size(10.8)
            .strong()
            .color(TEXT_MUTED),
    );
}

pub fn panel_card() -> egui::Frame {
    egui::Frame::none()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .rounding(Rounding::same(10.0))
        .inner_margin(egui::Margin::same(15.0))
}

#[derive(Debug, Clone, Copy)]
pub enum PickerMode {
    Folder,
    OpenBundle,
    SaveBundle,
}

/// Full-width dark path field with `[ Browse... ]` native dialog trigger.
pub fn browse_path_row(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut String,
    hint: &str,
    mode: PickerMode,
) {
    ui.label(RichText::new(label).size(12.2).color(TEXT_SECONDARY));
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let btn_w = 96.0;
        let input_w = (ui.available_width() - btn_w - 8.0).max(140.0);
        ui.add_sized(
            Vec2::new(input_w, 34.0),
            egui::TextEdit::singleline(value)
                .hint_text(RichText::new(hint).color(TEXT_MUTED))
                .font(egui::TextStyle::Monospace)
                .margin(egui::Margin::symmetric(10.0, 8.0)),
        );
        let btn_label = match mode {
            PickerMode::Folder => "[ Browse... ]",
            PickerMode::OpenBundle => "[ Open... ]",
            PickerMode::SaveBundle => "[ Save... ]",
        };
        let btn = ui.add(
            egui::Button::new(RichText::new(btn_label).size(12.2).color(TEXT_PRIMARY))
                .fill(BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, BORDER_STRONG))
                .rounding(Rounding::same(6.0))
                .min_size(Vec2::new(btn_w, 34.0)),
        );
        if btn.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if btn.clicked() {
            let picked = match mode {
                PickerMode::Folder => rfd::FileDialog::new().pick_folder(),
                PickerMode::OpenBundle => rfd::FileDialog::new()
                    .add_filter("agentctx bundle", &["gz", "ctx"])
                    .pick_file(),
                PickerMode::SaveBundle => rfd::FileDialog::new()
                    .set_file_name("context.ctx.tar.gz")
                    .add_filter("agentctx bundle", &["gz"])
                    .save_file(),
            };
            if let Some(path) = picked {
                *value = path.to_string_lossy().to_string();
            }
        }
    });
}

/// High-contrast electric sky-blue CTA button with dark navy text (matches `Migrate Session Now →`).
pub fn cyan_cta_button(ui: &mut egui::Ui, label: &str, min_width: f32) -> egui::Response {
    let btn = egui::Button::new(RichText::new(label).size(13.2).strong().color(TEXT_ON_CYAN))
        .fill(ACCENT_CTA)
        .stroke(Stroke::new(1.0_f32, ACCENT_CTA_HOVER))
        .rounding(Rounding::same(7.0))
        .min_size(Vec2::new(min_width, 35.0));

    let resp = ui.add(btn);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        ui.painter().rect_filled(
            resp.rect,
            Rounding::same(7.0),
            with_alpha(Color32::WHITE, 22),
        );
    }
    resp
}

pub fn secondary_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let btn = egui::Button::new(RichText::new(label).size(12.5).color(TEXT_PRIMARY))
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER_STRONG))
        .rounding(Rounding::same(7.0))
        .min_size(Vec2::new(0.0, 35.0));
    let resp = ui.add(btn);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp
}

/// Subtle dark padlock badge (`E2E Encryption: XChaCha20-Poly1305`) at bottom-left of card.
pub fn e2e_lock_badge(ui: &mut egui::Ui, text: &str) {
    egui::Frame::none()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .rounding(Rounding::same(6.0))
        .inner_margin(egui::Margin::symmetric(10.0, 6.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 7.0;
                let (r, _) = ui.allocate_exact_size(Vec2::new(12.0, 14.0), Sense::hover());
                let p = ui.painter();
                // Padlock body + shackle
                let body = Rect::from_min_max(
                    Pos2::new(r.left() + 1.0, r.top() + 6.0),
                    Pos2::new(r.right() - 1.0, r.bottom() - 1.0),
                );
                p.rect_stroke(body, Rounding::same(2.0), Stroke::new(1.2_f32, TEXT_MUTED));
                let shackle = Rect::from_min_max(
                    Pos2::new(r.left() + 3.0, r.top() + 1.5),
                    Pos2::new(r.right() - 3.0, r.top() + 6.5),
                );
                p.rect_stroke(
                    shackle,
                    Rounding::same(3.0),
                    Stroke::new(1.2_f32, TEXT_MUTED),
                );
                ui.label(RichText::new(text).size(11.6).color(TEXT_SECONDARY));
            });
        });
}

/// Small folder glyph painted inline for the hero metadata row.
pub fn folder_glyph(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(14.0, 12.0), Sense::hover());
    let p = ui.painter();
    let body = Rect::from_min_max(
        Pos2::new(r.left() + 0.5, r.top() + 3.0),
        Pos2::new(r.right() - 0.5, r.bottom() - 0.5),
    );
    p.rect_stroke(body, Rounding::same(2.0), Stroke::new(1.2_f32, TEXT_MUTED));
    p.line_segment(
        [
            Pos2::new(r.left() + 1.0, r.top() + 3.0),
            Pos2::new(r.left() + 6.0, r.top() + 1.0),
        ],
        Stroke::new(1.2_f32, TEXT_MUTED),
    );
}

/// Floating bottom-center Sonner-style toast overlay (matches mockup's bottom toast).
pub fn floating_toast(
    ctx: &egui::Context,
    is_error: bool,
    headline: &str,
    detail: Option<&str>,
    resume_cmd: Option<&str>,
    just_copied: bool,
) -> (bool /* copy */, bool /* dismiss */) {
    let accent = if is_error { DANGER } else { SUCCESS };
    let mut copy_clicked = false;
    let mut dismiss_clicked = false;

    egui::Area::new(egui::Id::new("agentctx_floating_toast"))
        .anchor(Align2::CENTER_BOTTOM, Vec2::new(110.0, -16.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            let frame = egui::Frame::none()
                .fill(Color32::from_rgb(20, 27, 38))
                .stroke(Stroke::new(1.0_f32, BORDER_STRONG))
                .rounding(Rounding::same(9.0))
                .shadow(egui::epaint::Shadow {
                    offset: Vec2::new(0.0, 10.0),
                    blur: 24.0,
                    spread: 0.0,
                    color: Color32::from_black_alpha(160),
                })
                .inner_margin(egui::Margin {
                    left: 16.0,
                    right: 12.0,
                    top: 10.0,
                    bottom: 10.0,
                });

            let inner = frame.show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    // Circular check or X icon
                    let (ir, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                    let p = ui.painter();
                    p.circle_filled(ir.center(), 8.5, accent);
                    if is_error {
                        p.line_segment(
                            [
                                Pos2::new(ir.center().x - 3.0, ir.center().y - 3.0),
                                Pos2::new(ir.center().x + 3.0, ir.center().y + 3.0),
                            ],
                            Stroke::new(1.8_f32, TEXT_ON_CYAN),
                        );
                        p.line_segment(
                            [
                                Pos2::new(ir.center().x + 3.0, ir.center().y - 3.0),
                                Pos2::new(ir.center().x - 3.0, ir.center().y + 3.0),
                            ],
                            Stroke::new(1.8_f32, TEXT_ON_CYAN),
                        );
                    } else {
                        p.line_segment(
                            [
                                Pos2::new(ir.center().x - 3.8, ir.center().y + 0.3),
                                Pos2::new(ir.center().x - 1.0, ir.center().y + 3.2),
                            ],
                            Stroke::new(1.8_f32, TEXT_ON_CYAN),
                        );
                        p.line_segment(
                            [
                                Pos2::new(ir.center().x - 1.0, ir.center().y + 3.2),
                                Pos2::new(ir.center().x + 4.2, ir.center().y - 3.0),
                            ],
                            Stroke::new(1.8_f32, TEXT_ON_CYAN),
                        );
                    }

                    ui.label(
                        RichText::new(headline)
                            .size(13.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );

                    if let Some(cmd) = resume_cmd {
                        let lbl = if just_copied {
                            "Copied!".to_string()
                        } else {
                            format!("Copy: {cmd}")
                        };
                        let btn = ui.add(
                            egui::Button::new(
                                RichText::new(lbl)
                                    .font(FontId::monospace(11.6))
                                    .color(TEXT_PRIMARY),
                            )
                            .fill(BG_INPUT)
                            .stroke(Stroke::new(1.0_f32, BORDER_STRONG))
                            .rounding(Rounding::same(6.0))
                            .min_size(Vec2::new(0.0, 26.0)),
                        );
                        if btn.hovered() {
                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                        }
                        if btn.clicked() {
                            copy_clicked = true;
                        }
                    }

                    let close_btn = ui.add(
                        egui::Button::new(RichText::new("✕").size(11.0).color(TEXT_MUTED))
                            .frame(false),
                    );
                    if close_btn.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    if close_btn.clicked() {
                        dismiss_clicked = true;
                    }
                });

                if let Some(sub) = detail {
                    if !sub.trim().is_empty() {
                        ui.add_space(4.0);
                        ui.label(RichText::new(sub).size(11.5).color(if is_error {
                            DANGER
                        } else {
                            TEXT_SECONDARY
                        }));
                    }
                }
            });

            let strip = Rect::from_min_max(
                Pos2::new(
                    inner.response.rect.left() + 1.0,
                    inner.response.rect.top() + 5.0,
                ),
                Pos2::new(
                    inner.response.rect.left() + 4.5,
                    inner.response.rect.bottom() - 5.0,
                ),
            );
            ui.painter().rect_filled(strip, Rounding::same(2.0), accent);
        });

    (copy_clicked, dismiss_clicked)
}
