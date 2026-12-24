use crate::ir::AgentKind;
use crate::ui::theme::{
    agent_color, agent_display_name, agent_short_name, with_alpha, ACCENT, ACCENT_FILL,
    ACCENT_FILL_HOVER, BG_INPUT, BG_SELECTED, BG_SURFACE, BG_SURFACE_HOVER, BORDER_STRONG,
    BORDER_SUBTLE, DANGER, SUCCESS, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY, WARNING,
};
use eframe::egui::{
    self, Color32, CursorIcon, Pos2, Rect, RichText, Rounding, Sense, Stroke, Vec2,
};

/// Draws a minimal geometric vector emblem representing two bridged agent contexts.
pub fn brand_mark(ui: &mut egui::Ui) {
    let size = Vec2::splat(24.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();

    painter.rect_filled(rect, Rounding::same(6.0), with_alpha(ACCENT, 24));
    painter.rect_stroke(
        rect,
        Rounding::same(6.0),
        Stroke::new(1.0_f32, with_alpha(ACCENT, 110)),
    );

    let left = Pos2::new(rect.left() + 7.5, rect.center().y);
    let right = Pos2::new(rect.right() - 7.5, rect.center().y);

    painter.line_segment([left, right], Stroke::new(1.8_f32, ACCENT));
    painter.circle_filled(left, 3.2, Color32::from_rgb(56, 189, 248));
    painter.circle_filled(right, 3.2, Color32::from_rgb(52, 211, 153));
}

/// Renders a crisp soft-tinted status pill with a leading dot.
pub fn status_pill(ui: &mut egui::Ui, label: &str, color: Color32) {
    egui::Frame::none()
        .fill(with_alpha(color, 22))
        .stroke(Stroke::new(1.0_f32, with_alpha(color, 72)))
        .rounding(Rounding::same(12.0))
        .inner_margin(egui::Margin::symmetric(8.0, 3.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(6.0), Sense::hover());
                ui.painter().circle_filled(dot_rect.center(), 3.0, color);
                ui.label(RichText::new(label).small().strong().color(color));
            });
        });
}

pub fn agent_badge(ui: &mut egui::Ui, kind: AgentKind) {
    status_pill(ui, agent_short_name(kind), agent_color(kind));
}

pub fn process_badge(ui: &mut egui::Ui, name: &str, running: bool) {
    let (text, color) = if running {
        (format!("{name}: Abierto"), WARNING)
    } else {
        (format!("{name}: Listo"), SUCCESS)
    };
    status_pill(ui, &text, color);
}

pub fn section_label(ui: &mut egui::Ui, text: &str) {
    ui.label(
        RichText::new(text.to_uppercase())
            .size(10.8)
            .strong()
            .color(TEXT_MUTED),
    );
}

pub fn card_frame() -> egui::Frame {
    egui::Frame::none()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .rounding(Rounding::same(10.0))
        .inner_margin(egui::Margin::same(14.0))
}

pub fn primary_button(ui: &mut egui::Ui, label: &str, min_width: f32) -> egui::Response {
    let btn = egui::Button::new(RichText::new(label).strong().color(Color32::WHITE))
        .fill(ACCENT_FILL)
        .stroke(Stroke::new(1.0_f32, with_alpha(ACCENT, 180)))
        .rounding(Rounding::same(7.0))
        .min_size(Vec2::new(min_width, 36.0));

    let resp = ui.add(btn);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        ui.painter().rect_filled(
            resp.rect,
            Rounding::same(7.0),
            with_alpha(ACCENT_FILL_HOVER, 35),
        );
    }
    resp
}

pub fn secondary_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let btn = egui::Button::new(RichText::new(label).color(TEXT_PRIMARY))
        .fill(BG_SURFACE_HOVER)
        .stroke(Stroke::new(1.0_f32, BORDER_STRONG))
        .rounding(Rounding::same(7.0))
        .min_size(Vec2::new(0.0, 32.0));
    let resp = ui.add(btn);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp
}

pub fn ghost_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let btn = egui::Button::new(RichText::new(label).small().color(TEXT_SECONDARY))
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .rounding(Rounding::same(6.0))
        .min_size(Vec2::new(0.0, 26.0));
    let resp = ui.add(btn);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp
}

/// Visual segmented pill bar inside a recessed dark track.
pub fn segmented_control<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    current: &mut T,
    items: &[(T, String)],
) -> bool {
    let mut changed = false;
    egui::Frame::none()
        .fill(BG_INPUT)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::same(3.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                for (val, label) in items {
                    let active = *current == *val;
                    let fill = if active {
                        BG_SURFACE_HOVER
                    } else {
                        Color32::TRANSPARENT
                    };
                    let stroke = if active {
                        Stroke::new(1.0_f32, BORDER_STRONG)
                    } else {
                        Stroke::NONE
                    };
                    let text_color = if active { TEXT_PRIMARY } else { TEXT_SECONDARY };
                    let btn =
                        egui::Button::new(RichText::new(label).small().strong().color(text_color))
                            .fill(fill)
                            .stroke(stroke)
                            .rounding(Rounding::same(6.0))
                            .min_size(Vec2::new(0.0, 26.0));
                    let resp = ui.add(btn);
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    if resp.clicked() && !active {
                        *current = *val;
                        changed = true;
                    }
                }
            });
        });
    changed
}

/// Signature visual route banner showing Source Agent -> Target Agent and mode details.
pub fn transfer_pipeline_banner(ui: &mut egui::Ui, from: AgentKind, to: AgentKind) {
    let mode_label = match (from, to) {
        (AgentKind::Antigravity, AgentKind::Antigravity) => "Nativo 1:1 (DB + Brain + Sidebar)",
        (_, AgentKind::Codex) => "Codex Desktop (SQLite + JSONL)",
        (_, AgentKind::ClaudeCode) => "Claude Code (JSONL + history + --resume)",
        (_, AgentKind::Antigravity) => "Auto-reglas (.agents/rules + últimos turnos)",
    };

    egui::Frame::none()
        .fill(BG_INPUT)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .rounding(Rounding::same(9.0))
        .inner_margin(egui::Margin::symmetric(14.0, 10.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                status_pill(ui, agent_display_name(from), agent_color(from));

                // Painted directional connector
                let (arrow_rect, _) = ui.allocate_exact_size(Vec2::new(42.0, 16.0), Sense::hover());
                let y = arrow_rect.center().y;
                let x0 = arrow_rect.left() + 4.0;
                let x1 = arrow_rect.right() - 6.0;
                let p = ui.painter();
                p.line_segment(
                    [Pos2::new(x0, y), Pos2::new(x1, y)],
                    Stroke::new(1.6_f32, ACCENT),
                );
                p.line_segment(
                    [Pos2::new(x1 - 5.0, y - 4.0), Pos2::new(x1, y)],
                    Stroke::new(1.6_f32, ACCENT),
                );
                p.line_segment(
                    [Pos2::new(x1 - 5.0, y + 4.0), Pos2::new(x1, y)],
                    Stroke::new(1.6_f32, ACCENT),
                );

                status_pill(ui, agent_display_name(to), agent_color(to));

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(mode_label).small().color(TEXT_SECONDARY));
                });
            });
        });
}

/// Selectable visual card for picking a target agent environment.
pub fn target_agent_card(
    ui: &mut egui::Ui,
    kind: AgentKind,
    selected: bool,
    subtitle: &str,
    width: f32,
) -> bool {
    let color = agent_color(kind);
    let fill = if selected { BG_SELECTED } else { BG_INPUT };
    let border = if selected {
        Stroke::new(1.4_f32, color)
    } else {
        Stroke::new(1.0_f32, BORDER_SUBTLE)
    };

    let frame = egui::Frame::none()
        .fill(fill)
        .stroke(border)
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::symmetric(10.0, 9.0));

    let resp = frame
        .show(ui, |ui| {
            ui.set_width((width - 22.0).max(110.0));
            ui.horizontal(|ui| {
                let (dot, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                ui.painter().circle_filled(dot.center(), 4.0, color);
                ui.label(
                    RichText::new(agent_display_name(kind))
                        .strong()
                        .color(if selected {
                            TEXT_PRIMARY
                        } else {
                            TEXT_SECONDARY
                        }),
                );
            });
            ui.add_space(3.0);
            ui.label(RichText::new(subtitle).small().color(TEXT_MUTED));
        })
        .response
        .interact(Sense::click());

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

/// Styled input field with a native OS folder/file picker button via `rfd`.
pub fn path_picker_row(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut String,
    hint: &str,
    mode: PickerMode,
) {
    ui.label(RichText::new(label).small().color(TEXT_SECONDARY));
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        let btn_w = 92.0;
        let input_w = (ui.available_width() - btn_w - 8.0).max(120.0);
        ui.add(
            egui::TextEdit::singleline(value)
                .hint_text(hint)
                .font(egui::TextStyle::Monospace)
                .desired_width(input_w),
        );
        let btn_text = match mode {
            PickerMode::Folder => "Carpeta...",
            PickerMode::OpenBundle => "Abrir...",
            PickerMode::SaveBundle => "Guardar...",
        };
        if ui
            .add(
                egui::Button::new(RichText::new(btn_text).small().color(TEXT_PRIMARY))
                    .fill(BG_SURFACE_HOVER)
                    .stroke(Stroke::new(1.0_f32, BORDER_STRONG))
                    .rounding(Rounding::same(6.0))
                    .min_size(Vec2::new(btn_w, 28.0)),
            )
            .clicked()
        {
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
            if let Some(p) = picked {
                *value = p.to_string_lossy().to_string();
            }
        }
    });
}

#[derive(Debug, Clone, Copy)]
pub enum PickerMode {
    Folder,
    OpenBundle,
    SaveBundle,
}

/// Custom-painted session list item with left accent indicator strip on selection.
#[allow(clippy::too_many_arguments)]
pub fn session_list_card(
    ui: &mut egui::Ui,
    agent: AgentKind,
    title: &str,
    project: &str,
    short_id: &str,
    turn_count: usize,
    date_str: &str,
    selected: bool,
) -> bool {
    let accent = agent_color(agent);
    let fill = if selected { BG_SELECTED } else { BG_SURFACE };
    let border = if selected {
        Stroke::new(1.0_f32, with_alpha(accent, 140))
    } else {
        Stroke::new(1.0_f32, BORDER_SUBTLE)
    };

    let frame = egui::Frame::none()
        .fill(fill)
        .stroke(border)
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin {
            left: 12.0,
            right: 10.0,
            top: 8.0,
            bottom: 8.0,
        });

    let inner = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            agent_badge(ui, agent);
            ui.label(
                RichText::new(format!("{turn_count} turnos"))
                    .small()
                    .color(TEXT_MUTED),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(date_str).small().color(TEXT_MUTED));
            });
        });
        ui.add_space(4.0);
        ui.add(
            egui::Label::new(RichText::new(title).strong().color(if selected {
                TEXT_PRIMARY
            } else {
                Color32::from_rgb(226, 232, 240)
            }))
            .truncate(),
        );
        ui.add_space(2.0);
        ui.add(
            egui::Label::new(
                RichText::new(format!("{project}  •  {short_id}"))
                    .small()
                    .color(TEXT_MUTED),
            )
            .truncate(),
        );
    });

    let resp = inner.response.interact(Sense::click());
    if selected {
        let strip = Rect::from_min_max(
            Pos2::new(resp.rect.left() + 1.0, resp.rect.top() + 6.0),
            Pos2::new(resp.rect.left() + 4.0, resp.rect.bottom() - 6.0),
        );
        ui.painter().rect_filled(strip, Rounding::same(2.0), accent);
    } else if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        ui.painter().rect_stroke(
            resp.rect,
            Rounding::same(8.0),
            Stroke::new(1.0_f32, BORDER_STRONG),
        );
    }

    resp.clicked()
}

/// Sonner-inspired status toast banner with left color bar, copy-command button, and dismiss action.
pub fn toast_banner(
    ui: &mut egui::Ui,
    is_error: bool,
    message: &str,
    resume_cmd: Option<&str>,
    just_copied: bool,
) -> (
    bool, /* copy clicked */
    bool, /* dismiss clicked */
) {
    let accent = if is_error { DANGER } else { SUCCESS };
    let mut copy_clicked = false;
    let mut dismiss_clicked = false;

    let frame = egui::Frame::none()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, with_alpha(accent, 110)))
        .rounding(Rounding::same(9.0))
        .inner_margin(egui::Margin {
            left: 14.0,
            right: 12.0,
            top: 9.0,
            bottom: 9.0,
        });

    let inner = frame.show(ui, |ui| {
        ui.horizontal(|ui| {
            let title = if is_error { "Error" } else { "Completado" };
            status_pill(ui, title, accent);

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ghost_button(ui, "✕").clicked() {
                    dismiss_clicked = true;
                }
                if let Some(cmd) = resume_cmd {
                    let label = if just_copied {
                        "¡Copiado!".to_string()
                    } else {
                        format!("Copiar: {cmd}")
                    };
                    if secondary_button(ui, &label).clicked() {
                        copy_clicked = true;
                    }
                }
            });
        });
        ui.add_space(4.0);
        egui::ScrollArea::vertical()
            .id_salt("toast_msg_scroll")
            .max_height(64.0)
            .show(ui, |ui| {
                ui.label(
                    RichText::new(message)
                        .font(egui::TextStyle::Monospace.resolve(ui.style()))
                        .color(TEXT_SECONDARY),
                );
            });
    });

    let strip = Rect::from_min_max(
        Pos2::new(
            inner.response.rect.left() + 1.0,
            inner.response.rect.top() + 6.0,
        ),
        Pos2::new(
            inner.response.rect.left() + 4.5,
            inner.response.rect.bottom() - 6.0,
        ),
    );
    ui.painter().rect_filled(strip, Rounding::same(2.0), accent);

    (copy_clicked, dismiss_clicked)
}
