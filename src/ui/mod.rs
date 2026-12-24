pub mod components;
pub mod theme;

use crate::adapters::{project_name_from_path, AgentHomes};
use crate::ir::{AgentKind, SessionInfo, TurnRole, UniversalSession};
use crate::service::{
    check_running_processes, collect_sessions, create_bundle_from_local, export_bundle_to_path,
    import_bundle_into_target, inspect_bundle_path, pull_session_from_git, push_session_to_git,
    read_session_detail, resolve_project_dir, ImportReport, RunningProcesses,
};
use anyhow::Result;
use components::{
    agent_badge, brand_mark, card_frame, ghost_button, path_picker_row, primary_button,
    process_badge, secondary_button, section_label, segmented_control, session_list_card,
    status_pill, target_agent_card, toast_banner, transfer_pipeline_banner, PickerMode,
};
use eframe::egui::{self, Color32, Key, RichText, Rounding, Stroke};
use std::path::PathBuf;
use theme::{
    agent_color, configure_modern_theme, with_alpha, ACCENT, BG_BASE, BG_INPUT, BG_SIDEBAR,
    BG_SURFACE, BORDER_SUBTLE, DANGER, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY, WARNING,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WorkspaceTab {
    Migrate,
    Bundles,
    GitSync,
    Preview,
}

pub fn run_gui() -> Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1180.0, 760.0])
            .with_min_inner_size([900.0, 600.0])
            .with_title("agentctx — Universal AI Agent Context Bridge"),
        ..Default::default()
    };

    eframe::run_native(
        "agentctx",
        options,
        Box::new(|cc| {
            configure_modern_theme(&cc.egui_ctx);
            Ok(Box::new(AgentCtxApp::new()))
        }),
    )
    .map_err(|e| anyhow::anyhow!("Failed to launch GUI: {e}"))
}

struct AgentCtxApp {
    homes: Result<AgentHomes>,
    all_sessions: Vec<SessionInfo>,
    filter_agent: Option<AgentKind>,
    search_query: String,
    focus_search_next: bool,
    selected_id: Option<String>,
    preview_session: Option<UniversalSession>,
    preview_error: Option<String>,

    tab: WorkspaceTab,
    target_agent: AgentKind,
    target_project: String,
    title_override: String,
    compact: bool,
    force: bool,

    // Bundle Export / Import
    bundle_out_path: String,
    bundle_in_path: String,
    encrypt_bundle: bool,
    show_password: bool,
    password: String,

    // Git Sync
    sync_repo_path: String,
    sync_bundle_name: String,

    // Status & Toast
    procs: RunningProcesses,
    toast_visible: bool,
    toast_error: bool,
    toast_message: String,
    last_resume_cmd: Option<String>,
    just_copied: bool,
    id_copied: bool,
}

impl AgentCtxApp {
    fn new() -> Self {
        let homes = AgentHomes::from_system();
        let cwd = std::env::current_dir()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| ".".to_string());

        let mut app = Self {
            homes,
            all_sessions: Vec::new(),
            filter_agent: None,
            search_query: String::new(),
            focus_search_next: false,
            selected_id: None,
            preview_session: None,
            preview_error: None,
            tab: WorkspaceTab::Migrate,
            target_agent: AgentKind::Codex,
            target_project: cwd.clone(),
            title_override: String::new(),
            compact: true,
            force: false,
            bundle_out_path: PathBuf::from(&cwd)
                .join("context-export.ctx.tar.gz")
                .to_string_lossy()
                .to_string(),
            bundle_in_path: String::new(),
            encrypt_bundle: true,
            show_password: false,
            password: String::new(),
            sync_repo_path: dirs::home_dir()
                .map(|h| h.join("agentctx-sync").to_string_lossy().to_string())
                .unwrap_or_else(|| "agentctx-sync".to_string()),
            sync_bundle_name: "my-project".to_string(),
            procs: check_running_processes(),
            toast_visible: false,
            toast_error: false,
            toast_message: String::new(),
            last_resume_cmd: None,
            just_copied: false,
            id_copied: false,
        };
        app.refresh_sessions();
        app
    }

    fn refresh_sessions(&mut self) {
        self.procs = check_running_processes();
        match &self.homes {
            Ok(homes) => match collect_sessions(homes, None, None) {
                Ok(list) => {
                    self.all_sessions = list;
                    let still_exists = self
                        .selected_id
                        .as_ref()
                        .is_some_and(|id| self.all_sessions.iter().any(|s| &s.session_id == id));
                    if !still_exists {
                        if let Some(first) = self.filtered_sessions().first().cloned() {
                            self.select_session_by_id(first.session_id);
                        } else {
                            self.selected_id = None;
                            self.preview_session = None;
                        }
                    }
                }
                Err(e) => self.show_error(format!("Error al listar sesiones: {e}")),
            },
            Err(e) => self.show_error(format!("No se pudo resolver el directorio home: {e}")),
        }
    }

    fn filtered_sessions(&self) -> Vec<SessionInfo> {
        let q = self.search_query.to_lowercase();
        self.all_sessions
            .iter()
            .filter(|s| self.filter_agent.is_none_or(|f| s.agent == f))
            .filter(|s| {
                q.is_empty()
                    || s.title.to_lowercase().contains(&q)
                    || s.session_id.to_lowercase().contains(&q)
                    || s.cwd.to_lowercase().contains(&q)
            })
            .cloned()
            .collect()
    }

    fn count_by_agent(&self, kind: Option<AgentKind>) -> usize {
        match kind {
            None => self.all_sessions.len(),
            Some(k) => self.all_sessions.iter().filter(|s| s.agent == k).count(),
        }
    }

    fn selected_session(&self) -> Option<&SessionInfo> {
        let id = self.selected_id.as_deref()?;
        self.all_sessions.iter().find(|s| s.session_id == id)
    }

    fn select_session_by_id(&mut self, session_id: String) {
        self.selected_id = Some(session_id.clone());
        self.id_copied = false;
        self.preview_session = None;
        self.preview_error = None;

        if let Some(info) = self
            .all_sessions
            .iter()
            .find(|s| s.session_id == session_id)
            .cloned()
        {
            if !info.cwd.is_empty() && self.target_project.trim().is_empty() {
                self.target_project = info.cwd.clone();
            }
            if let Ok(homes) = &self.homes {
                let proj = PathBuf::from(&self.target_project);
                match read_session_detail(homes, info.agent, &info.session_id, &proj, self.compact)
                {
                    Ok(sess) => self.preview_session = Some(sess),
                    Err(e) => self.preview_error = Some(e.to_string()),
                }
            }
        }
    }

    fn show_ok(&mut self, msg: impl Into<String>) {
        self.toast_visible = true;
        self.toast_error = false;
        self.toast_message = msg.into();
        self.just_copied = false;
    }

    fn show_error(&mut self, msg: impl Into<String>) {
        self.toast_visible = true;
        self.toast_error = true;
        self.toast_message = msg.into();
        self.last_resume_cmd = None;
        self.just_copied = false;
    }

    fn active_password(&self) -> Option<&str> {
        let p = self.password.trim();
        if p.is_empty() {
            None
        } else {
            Some(p)
        }
    }

    fn display_import_report(&mut self, report: &ImportReport) {
        let mut lines = Vec::new();
        if let Some(warn) = &report.git_warning {
            lines.push(format!("Aviso Git: {warn}"));
        }
        if !report.written_configs.is_empty() {
            lines.push(format!(
                "Configuración aplicada: {}",
                report.written_configs.join(", ")
            ));
        }
        self.last_resume_cmd = None;
        for s in &report.sessions {
            lines.push(format!(
                "Sesión `{}` ({}) → {}",
                s.display_title,
                s.agent,
                s.primary_path.display()
            ));
            for note in &s.notes {
                lines.push(format!("  • {note}"));
            }
            if let Some(cmd) = &s.resume_command {
                self.last_resume_cmd = Some(cmd.clone());
            }
        }
        self.show_ok(lines.join("\n"));
    }

    fn run_migrate(&mut self) {
        let Some(sel) = self.selected_session().cloned() else {
            self.show_error("Primero selecciona una sesión en el panel izquierdo.");
            return;
        };
        let Some(homes) = self.homes.as_ref().ok().cloned() else {
            self.show_error("No se pudo acceder a las carpetas locales de agentes.");
            return;
        };
        let proj = match resolve_project_dir(
            Some(PathBuf::from(&self.target_project)),
            &PathBuf::from("."),
        ) {
            Ok(p) => p,
            Err(e) => {
                self.show_error(format!("Ruta de proyecto inválida: {e}"));
                return;
            }
        };
        let title_opt =
            (!self.title_override.trim().is_empty()).then(|| self.title_override.trim());

        match create_bundle_from_local(
            &homes,
            sel.agent,
            Some(&sel.session_id),
            &proj,
            self.compact,
            true,
        )
        .and_then(|mut b| {
            import_bundle_into_target(
                &homes,
                &mut b,
                self.target_agent,
                &proj,
                title_opt,
                self.force,
                true,
            )
        }) {
            Ok(report) => {
                self.display_import_report(&report);
                self.refresh_sessions();
            }
            Err(e) => self.show_error(format!("Error al migrar: {e}")),
        }
    }

    fn run_export(&mut self) {
        let Some(sel) = self.selected_session().cloned() else {
            self.show_error("Primero selecciona una sesión para exportar.");
            return;
        };
        let Some(homes) = self.homes.as_ref().ok().cloned() else {
            self.show_error("No se pudo acceder a las carpetas locales de agentes.");
            return;
        };
        if self.encrypt_bundle && self.password.trim().is_empty() {
            self.show_error("Ingresa una contraseña para cifrar el paquete E2E.");
            return;
        }
        let proj_path = if !sel.cwd.is_empty() {
            PathBuf::from(&sel.cwd)
        } else {
            PathBuf::from(&self.target_project)
        };
        let proj = match resolve_project_dir(Some(proj_path), &PathBuf::from(".")) {
            Ok(p) => p,
            Err(e) => {
                self.show_error(format!("Ruta de proyecto inválida: {e}"));
                return;
            }
        };
        let out = PathBuf::from(self.bundle_out_path.trim());
        let pass = if self.encrypt_bundle {
            self.active_password()
        } else {
            None
        };

        match export_bundle_to_path(
            &homes,
            sel.agent,
            Some(&sel.session_id),
            &proj,
            &out,
            self.compact,
            true,
            pass,
        ) {
            Ok(b) => {
                let enc_label = if pass.is_some() {
                    "Cifrado E2E"
                } else {
                    "Sin cifrar"
                };
                self.last_resume_cmd = None;
                self.show_ok(format!(
                    "Paquete exportado [{enc_label}] • {} secreto(s) redactado(s)\n→ {}",
                    b.manifest.redacted_secrets_count,
                    out.display()
                ));
            }
            Err(e) => self.show_error(format!("Error al exportar: {e}")),
        }
    }

    fn run_inspect_file(&mut self) {
        let path = PathBuf::from(self.bundle_in_path.trim());
        match inspect_bundle_path(&path, self.active_password()) {
            Ok(rep) => {
                let b = rep.bundle;
                let enc = if rep.encrypted { "Sí (E2E)" } else { "No" };
                let git_str = b
                    .manifest
                    .git
                    .as_ref()
                    .map(|g| {
                        format!(
                            "{} @ {}",
                            g.branch.as_deref().unwrap_or("-"),
                            g.commit_sha
                                .as_deref()
                                .map(|s| &s[..s.len().min(8)])
                                .unwrap_or("-")
                        )
                    })
                    .unwrap_or_else(|| "-".into());
                self.last_resume_cmd = None;
                self.show_ok(format!(
                    "Paquete válido • Cifrado: {enc} • Origen: {} ({})\nGit: {git_str} • Reglas: {}, Skills: {}, MCPs: {}, Nativos: {}",
                    b.manifest.source_agent,
                    b.manifest.source_project_path,
                    b.config.rules.len(),
                    b.config.skills.len(),
                    b.config.mcp_servers.len(),
                    b.native_files.len()
                ));
            }
            Err(e) => self.show_error(format!("No se pudo inspeccionar el bundle: {e}")),
        }
    }

    fn run_import_file(&mut self) {
        let Some(homes) = self.homes.as_ref().ok().cloned() else {
            self.show_error("No se pudo acceder a las carpetas locales de agentes.");
            return;
        };
        let path = PathBuf::from(self.bundle_in_path.trim());
        let proj = match resolve_project_dir(
            Some(PathBuf::from(&self.target_project)),
            &PathBuf::from("."),
        ) {
            Ok(p) => p,
            Err(e) => {
                self.show_error(format!("Ruta destino inválida: {e}"));
                return;
            }
        };
        let title_opt =
            (!self.title_override.trim().is_empty()).then(|| self.title_override.trim());

        match inspect_bundle_path(&path, self.active_password()).and_then(|mut rep| {
            import_bundle_into_target(
                &homes,
                &mut rep.bundle,
                self.target_agent,
                &proj,
                title_opt,
                self.force,
                true,
            )
        }) {
            Ok(report) => {
                self.display_import_report(&report);
                self.refresh_sessions();
            }
            Err(e) => self.show_error(format!("Error al importar: {e}")),
        }
    }

    fn run_git_push(&mut self) {
        let Some(sel) = self.selected_session().cloned() else {
            self.show_error("Selecciona una sesión para hacer push.");
            return;
        };
        let Some(homes) = self.homes.as_ref().ok().cloned() else {
            self.show_error("No se pudo acceder a las carpetas locales de agentes.");
            return;
        };
        if self.encrypt_bundle && self.password.trim().is_empty() {
            self.show_error("Ingresa una contraseña para cifrar antes de hacer push.");
            return;
        }
        let proj_path = if !sel.cwd.is_empty() {
            PathBuf::from(&sel.cwd)
        } else {
            PathBuf::from(&self.target_project)
        };
        let proj = match resolve_project_dir(Some(proj_path), &PathBuf::from(".")) {
            Ok(p) => p,
            Err(e) => {
                self.show_error(format!("Ruta inválida: {e}"));
                return;
            }
        };
        let repo = PathBuf::from(self.sync_repo_path.trim());
        let pass = if self.encrypt_bundle {
            self.active_password()
        } else {
            None
        };

        match push_session_to_git(
            &homes,
            sel.agent,
            &repo,
            self.sync_bundle_name.trim(),
            Some(&sel.session_id),
            &proj,
            self.compact,
            pass,
        ) {
            Ok((dest, redacted, encrypted)) => {
                let enc_txt = if encrypted {
                    "Cifrado E2E"
                } else {
                    "Sin cifrar"
                };
                self.last_resume_cmd = None;
                self.show_ok(format!(
                    "Push completado [{enc_txt}] • {redacted} secreto(s) redactado(s)\n→ {}",
                    dest.display()
                ));
            }
            Err(e) => self.show_error(format!("Error en push: {e}")),
        }
    }

    fn run_git_pull(&mut self) {
        let Some(homes) = self.homes.as_ref().ok().cloned() else {
            self.show_error("No se pudo acceder a las carpetas locales de agentes.");
            return;
        };
        let proj = match resolve_project_dir(
            Some(PathBuf::from(&self.target_project)),
            &PathBuf::from("."),
        ) {
            Ok(p) => p,
            Err(e) => {
                self.show_error(format!("Ruta inválida: {e}"));
                return;
            }
        };
        let repo = PathBuf::from(self.sync_repo_path.trim());
        let title_opt =
            (!self.title_override.trim().is_empty()).then(|| self.title_override.trim());

        match pull_session_from_git(
            &homes,
            self.target_agent,
            &repo,
            self.sync_bundle_name.trim(),
            &proj,
            title_opt,
            self.force,
            self.active_password(),
        ) {
            Ok(report) => {
                self.display_import_report(&report);
                self.refresh_sessions();
            }
            Err(e) => self.show_error(format!("Error en pull: {e}")),
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let wants_kb = ctx.wants_keyboard_input();
        let (focus_search, do_refresh, move_delta) = ctx.input(|i| {
            let search = i.modifiers.command && i.key_pressed(Key::K);
            let refresh = (i.modifiers.command && i.key_pressed(Key::R)) || i.key_pressed(Key::F5);
            let delta = if !wants_kb {
                if i.key_pressed(Key::ArrowDown) {
                    1isize
                } else if i.key_pressed(Key::ArrowUp) {
                    -1isize
                } else {
                    0
                }
            } else {
                0
            };
            (search, refresh, delta)
        });

        if focus_search {
            self.focus_search_next = true;
        }
        if do_refresh {
            self.refresh_sessions();
        }
        if move_delta != 0 {
            let visible = self.filtered_sessions();
            if !visible.is_empty() {
                let current_pos = self
                    .selected_id
                    .as_deref()
                    .and_then(|id| visible.iter().position(|s| s.session_id == id))
                    .unwrap_or(0);
                let next_pos = (current_pos as isize + move_delta)
                    .clamp(0, visible.len().saturating_sub(1) as isize)
                    as usize;
                self.select_session_by_id(visible[next_pos].session_id.clone());
            }
        }
    }
}

impl eframe::App for AgentCtxApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_shortcuts(ctx);

        // Top Bar (Linear / Zed minimal chrome)
        egui::TopBottomPanel::top("top_header")
            .frame(
                egui::Frame::none()
                    .fill(BG_SIDEBAR)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(16.0, 10.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    brand_mark(ui);
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("agentctx")
                            .size(16.5)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    egui::Frame::none()
                        .fill(BG_SURFACE)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .rounding(Rounding::same(5.0))
                        .inner_margin(egui::Margin::symmetric(6.0, 2.0))
                        .show(ui, |ui| {
                            ui.label(RichText::new("v0.1").small().color(TEXT_MUTED));
                        });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ghost_button(ui, "Actualizar  (F5)").clicked() {
                            self.refresh_sessions();
                        }
                        ui.add_space(6.0);
                        process_badge(ui, "Codex Desktop", self.procs.codex);
                        process_badge(ui, "Antigravity", self.procs.antigravity);
                    });
                });
            });

        // Bottom Sonner-style Toast (only visible when there is feedback)
        if self.toast_visible {
            egui::TopBottomPanel::bottom("toast_panel")
                .frame(
                    egui::Frame::none()
                        .fill(BG_BASE)
                        .inner_margin(egui::Margin::symmetric(16.0, 10.0)),
                )
                .show(ctx, |ui| {
                    let (copied, dismissed) = toast_banner(
                        ui,
                        self.toast_error,
                        &self.toast_message,
                        self.last_resume_cmd.as_deref(),
                        self.just_copied,
                    );
                    if copied {
                        if let Some(cmd) = &self.last_resume_cmd {
                            ui.ctx().copy_text(cmd.clone());
                            self.just_copied = true;
                        }
                    }
                    if dismissed {
                        self.toast_visible = false;
                    }
                });
        }

        // Left Session Explorer Rail
        egui::SidePanel::left("sessions_rail")
            .default_width(348.0)
            .min_width(290.0)
            .max_width(440.0)
            .frame(
                egui::Frame::none()
                    .fill(BG_SIDEBAR)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(egui::Margin::same(12.0)),
            )
            .show(ctx, |ui| {
                section_label(ui, "Sesiones locales");
                ui.add_space(6.0);

                let filter_items = vec![
                    (None, format!("Todos {}", self.count_by_agent(None))),
                    (
                        Some(AgentKind::Antigravity),
                        format!("AGY {}", self.count_by_agent(Some(AgentKind::Antigravity))),
                    ),
                    (
                        Some(AgentKind::ClaudeCode),
                        format!(
                            "Claude {}",
                            self.count_by_agent(Some(AgentKind::ClaudeCode))
                        ),
                    ),
                    (
                        Some(AgentKind::Codex),
                        format!("Codex {}", self.count_by_agent(Some(AgentKind::Codex))),
                    ),
                ];
                segmented_control(ui, &mut self.filter_agent, &filter_items);

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let clear_w = if self.search_query.is_empty() {
                        0.0
                    } else {
                        28.0
                    };
                    let search_resp = ui.add(
                        egui::TextEdit::singleline(&mut self.search_query)
                            .hint_text("Buscar sesiones...  (Ctrl+K)")
                            .desired_width((ui.available_width() - clear_w).max(100.0)),
                    );
                    if self.focus_search_next {
                        search_resp.request_focus();
                        self.focus_search_next = false;
                    }
                    if !self.search_query.is_empty() && ghost_button(ui, "✕").clicked() {
                        self.search_query.clear();
                    }
                });

                ui.add_space(10.0);

                let visible = self.filtered_sessions();
                if visible.is_empty() {
                    ui.add_space(24.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("Sin sesiones que coincidan")
                                .color(TEXT_SECONDARY)
                                .strong(),
                        );
                        ui.label(
                            RichText::new("Cambia el filtro o pulsa Actualizar (F5).")
                                .small()
                                .color(TEXT_MUTED),
                        );
                    });
                } else {
                    let mut clicked_id: Option<String> = None;
                    egui::ScrollArea::vertical()
                        .id_salt("session_rail_scroll")
                        .show(ui, |ui| {
                            for sess in &visible {
                                let selected =
                                    self.selected_id.as_deref() == Some(sess.session_id.as_str());
                                let proj = project_name_from_path(&sess.cwd)
                                    .unwrap_or_else(|| "Sin proyecto".to_string());
                                let short_id: String = sess.session_id.chars().take(8).collect();
                                let date_str = sess
                                    .updated_at
                                    .map(|d| d.format("%d %b %H:%M").to_string())
                                    .unwrap_or_else(|| "-".into());

                                if session_list_card(
                                    ui,
                                    sess.agent,
                                    &sess.title,
                                    &proj,
                                    &short_id,
                                    sess.turn_count,
                                    &date_str,
                                    selected,
                                ) {
                                    clicked_id = Some(sess.session_id.clone());
                                }
                                ui.add_space(6.0);
                            }
                        });

                    if let Some(id) = clicked_id {
                        self.select_session_by_id(id);
                    }
                }
            });

        // Main Workspace Canvas
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(BG_BASE)
                    .inner_margin(egui::Margin::symmetric(22.0, 16.0)),
            )
            .show(ctx, |ui| {
                // Hero Context Header for Selected Session
                if let Some(sel) = self.selected_session().cloned() {
                    card_frame().show(ui, |ui| {
                        ui.horizontal(|ui| {
                            agent_badge(ui, sel.agent);
                            ui.label(
                                RichText::new(&sel.title)
                                    .size(16.5)
                                    .strong()
                                    .color(TEXT_PRIMARY),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let copy_lbl = if self.id_copied {
                                        "ID copiado"
                                    } else {
                                        "Copiar ID"
                                    };
                                    if ghost_button(ui, copy_lbl).clicked() {
                                        ui.ctx().copy_text(sel.session_id.clone());
                                        self.id_copied = true;
                                    }
                                },
                            );
                        });
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(format!("ID: {}", sel.session_id))
                                    .font(egui::TextStyle::Monospace.resolve(ui.style()))
                                    .size(11.5)
                                    .color(TEXT_MUTED),
                            );
                            ui.label(RichText::new("•").color(TEXT_MUTED));
                            ui.label(
                                RichText::new(format!("{} turnos", sel.turn_count))
                                    .small()
                                    .color(TEXT_SECONDARY),
                            );
                            if !sel.cwd.is_empty() {
                                ui.label(RichText::new("•").color(TEXT_MUTED));
                                ui.label(RichText::new(&sel.cwd).small().color(TEXT_SECONDARY));
                            }
                        });
                    });
                } else {
                    card_frame().show(ui, |ui| {
                        ui.label(
                            RichText::new(
                                "Selecciona una sesión en la barra izquierda para empezar",
                            )
                            .color(TEXT_SECONDARY),
                        );
                    });
                }

                ui.add_space(14.0);

                // Clean Segmented Navigation Tabs
                let tabs = vec![
                    (WorkspaceTab::Migrate, "Migrar directo".to_string()),
                    (WorkspaceTab::Bundles, "Exportar / Importar".to_string()),
                    (WorkspaceTab::GitSync, "Git Sync E2E".to_string()),
                    (WorkspaceTab::Preview, "Vista previa".to_string()),
                ];
                segmented_control(ui, &mut self.tab, &tabs);

                ui.add_space(14.0);

                egui::ScrollArea::vertical()
                    .id_salt("workspace_main_scroll")
                    .show(ui, |ui| match self.tab {
                        WorkspaceTab::Migrate => self.render_migrate_tab(ui),
                        WorkspaceTab::Bundles => self.render_bundles_tab(ui),
                        WorkspaceTab::GitSync => self.render_git_sync_tab(ui),
                        WorkspaceTab::Preview => self.render_preview_tab(ui),
                    });
            });
    }
}

impl AgentCtxApp {
    fn render_target_cards(&mut self, ui: &mut egui::Ui) {
        section_label(ui, "Entorno destino");
        ui.add_space(6.0);
        let card_w = ((ui.available_width() - 16.0) / 3.0).max(145.0);
        ui.horizontal(|ui| {
            if target_agent_card(
                ui,
                AgentKind::Codex,
                self.target_agent == AgentKind::Codex,
                "Barra lateral + SQLite + JSONL",
                card_w,
            ) {
                self.target_agent = AgentKind::Codex;
            }
            if target_agent_card(
                ui,
                AgentKind::ClaudeCode,
                self.target_agent == AgentKind::ClaudeCode,
                "JSONL + history + --resume",
                card_w,
            ) {
                self.target_agent = AgentKind::ClaudeCode;
            }
            if target_agent_card(
                ui,
                AgentKind::Antigravity,
                self.target_agent == AgentKind::Antigravity,
                "Auto-reglas / Nativo 1:1 PC",
                card_w,
            ) {
                self.target_agent = AgentKind::Antigravity;
            }
        });
    }

    fn render_destination_options(&mut self, ui: &mut egui::Ui) {
        path_picker_row(
            ui,
            "Carpeta del proyecto destino",
            &mut self.target_project,
            r"C:\ruta\a\tu\proyecto",
            PickerMode::Folder,
        );
        ui.add_space(8.0);
        ui.label(
            RichText::new("Título personalizado (opcional)")
                .small()
                .color(TEXT_SECONDARY),
        );
        ui.add_space(2.0);
        ui.add(
            egui::TextEdit::singleline(&mut self.title_override)
                .hint_text("Por defecto: [proyecto] nombre de la conversación")
                .desired_width(ui.available_width()),
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.compact, "Compactar salidas largas (--compact)");
            ui.add_space(12.0);
            ui.checkbox(&mut self.force, "Sobrescribir si existe (--force)");
        });
    }

    fn render_target_process_warning(&self, ui: &mut egui::Ui) {
        if self.target_agent == AgentKind::Codex && self.procs.codex {
            egui::Frame::none()
                .fill(with_alpha(WARNING, 18))
                .stroke(Stroke::new(1.0_f32, with_alpha(WARNING, 90)))
                .rounding(Rounding::same(7.0))
                .inner_margin(egui::Margin::symmetric(10.0, 7.0))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(
                            "Codex Desktop está abierto. Ciérralo por completo antes de importar para evitar bloqueos en state_5.sqlite.",
                        )
                        .small()
                        .color(WARNING),
                    );
                });
            ui.add_space(8.0);
        }
        if self.target_agent == AgentKind::Antigravity && self.procs.antigravity {
            egui::Frame::none()
                .fill(with_alpha(WARNING, 18))
                .stroke(Stroke::new(1.0_f32, with_alpha(WARNING, 90)))
                .rounding(Rounding::same(7.0))
                .inner_margin(egui::Margin::symmetric(10.0, 7.0))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(
                            "Antigravity está abierto. Para restauración nativa Antigravity → Antigravity ciérralo primero; para Claude/Codex → Antigravity no hace falta cerrarlo.",
                        )
                        .small()
                        .color(WARNING),
                    );
                });
            ui.add_space(8.0);
        }
    }

    fn render_e2e_security_card(&mut self, ui: &mut egui::Ui) {
        card_frame().show(ui, |ui| {
            ui.horizontal(|ui| {
                section_label(ui, "Seguridad E2E");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    status_pill(ui, "XChaCha20-Poly1305 + Argon2id", ACCENT);
                });
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.encrypt_bundle, "Cifrar al exportar / hacer push");
                ui.add_space(12.0);
                ui.label(RichText::new("Contraseña:").small().color(TEXT_SECONDARY));
                let pw_w = (ui.available_width() - 92.0).max(150.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.password)
                        .password(!self.show_password)
                        .hint_text("Clave E2E del paquete")
                        .desired_width(pw_w),
                );
                let toggle_lbl = if self.show_password {
                    "Ocultar"
                } else {
                    "Mostrar"
                };
                if ghost_button(ui, toggle_lbl).clicked() {
                    self.show_password = !self.show_password;
                }
            });
        });
    }

    fn render_migrate_tab(&mut self, ui: &mut egui::Ui) {
        if let Some(sel) = self.selected_session() {
            transfer_pipeline_banner(ui, sel.agent, self.target_agent);
            ui.add_space(12.0);
        }

        card_frame().show(ui, |ui| {
            self.render_target_cards(ui);
            ui.add_space(14.0);
            self.render_destination_options(ui);
            ui.add_space(12.0);
            self.render_target_process_warning(ui);

            ui.horizontal(|ui| {
                if primary_button(ui, "Migrar sesión ahora", 210.0).clicked() {
                    self.run_migrate();
                }
            });
        });
    }

    fn render_bundles_tab(&mut self, ui: &mut egui::Ui) {
        self.render_e2e_security_card(ui);
        ui.add_space(12.0);

        card_frame().show(ui, |ui| {
            section_label(ui, "Exportar sesión seleccionada a archivo");
            ui.add_space(8.0);
            path_picker_row(
                ui,
                "Archivo de salida (.ctx.tar.gz)",
                &mut self.bundle_out_path,
                r"C:\ruta\context.ctx.tar.gz",
                PickerMode::SaveBundle,
            );
            ui.add_space(8.0);
            ui.checkbox(&mut self.compact, "Compactar salidas largas (--compact)");
            ui.add_space(10.0);
            if primary_button(ui, "Exportar paquete", 190.0).clicked() {
                self.run_export();
            }
        });

        ui.add_space(12.0);

        card_frame().show(ui, |ui| {
            section_label(ui, "Importar desde paquete (.ctx.tar.gz)");
            ui.add_space(8.0);
            path_picker_row(
                ui,
                "Archivo de paquete a importar",
                &mut self.bundle_in_path,
                r"C:\ruta\mi-contexto.ctx.tar.gz",
                PickerMode::OpenBundle,
            );
            ui.add_space(12.0);
            self.render_target_cards(ui);
            ui.add_space(12.0);
            self.render_destination_options(ui);
            ui.add_space(10.0);
            self.render_target_process_warning(ui);
            ui.horizontal(|ui| {
                if primary_button(ui, "Importar paquete", 180.0).clicked() {
                    self.run_import_file();
                }
                if secondary_button(ui, "Inspeccionar sin importar").clicked() {
                    self.run_inspect_file();
                }
            });
        });
    }

    fn render_git_sync_tab(&mut self, ui: &mut egui::Ui) {
        self.render_e2e_security_card(ui);
        ui.add_space(12.0);

        card_frame().show(ui, |ui| {
            section_label(ui, "Repositorio Git de sincronización");
            ui.add_space(8.0);
            path_picker_row(
                ui,
                "Carpeta del repo Git local",
                &mut self.sync_repo_path,
                r"C:\Users\TuUsuario\agentctx-sync",
                PickerMode::Folder,
            );
            ui.add_space(8.0);
            ui.label(
                RichText::new("Nombre del bundle en Git")
                    .small()
                    .color(TEXT_SECONDARY),
            );
            ui.add_space(2.0);
            ui.add(
                egui::TextEdit::singleline(&mut self.sync_bundle_name)
                    .hint_text("mi-proyecto")
                    .desired_width(280.0),
            );
            ui.add_space(12.0);
            self.render_target_cards(ui);
            ui.add_space(10.0);
            self.render_destination_options(ui);
            ui.add_space(10.0);
            self.render_target_process_warning(ui);
            ui.horizontal(|ui| {
                if primary_button(ui, "Push sesión a Git", 175.0).clicked() {
                    self.run_git_push();
                }
                if secondary_button(ui, "Pull e importar desde Git").clicked() {
                    self.run_git_pull();
                }
            });
        });
    }

    fn render_preview_tab(&mut self, ui: &mut egui::Ui) {
        if let Some(err) = &self.preview_error {
            egui::Frame::none()
                .fill(with_alpha(DANGER, 18))
                .stroke(Stroke::new(1.0_f32, with_alpha(DANGER, 90)))
                .rounding(Rounding::same(8.0))
                .inner_margin(12.0)
                .show(ui, |ui| {
                    ui.label(RichText::new(err).color(DANGER));
                });
            return;
        }
        let Some(sess) = &self.preview_session else {
            ui.label(
                RichText::new("Selecciona una sesión en la barra izquierda para leer sus turnos.")
                    .color(TEXT_SECONDARY),
            );
            return;
        };

        if !sess.artifacts.is_empty() {
            ui.horizontal_wrapped(|ui| {
                section_label(ui, "Artefactos");
                for art in &sess.artifacts {
                    status_pill(ui, &art.relative_path, ACCENT);
                }
            });
            ui.add_space(10.0);
        }

        for turn in &sess.turns {
            let (role_label, role_color, bg) = match turn.role {
                TurnRole::User => ("Usuario", ACCENT, Color32::from_rgb(20, 29, 44)),
                TurnRole::Assistant => ("Asistente", agent_color(sess.source_agent), BG_SURFACE),
                TurnRole::System => ("Sistema", WARNING, BG_INPUT),
            };

            egui::Frame::none()
                .fill(bg)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .rounding(Rounding::same(9.0))
                .inner_margin(egui::Margin::same(12.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        status_pill(ui, role_label, role_color);
                        if let Some(ts) = turn.timestamp {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new(ts.format("%H:%M:%S").to_string())
                                            .small()
                                            .color(TEXT_MUTED),
                                    );
                                },
                            );
                        }
                    });
                    if !turn.text.trim().is_empty() {
                        ui.add_space(6.0);
                        ui.label(RichText::new(turn.text.trim()).color(TEXT_PRIMARY));
                    }
                    if !turn.tool_summaries.is_empty() {
                        ui.add_space(6.0);
                        egui::Frame::none()
                            .fill(BG_INPUT)
                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                            .rounding(Rounding::same(6.0))
                            .inner_margin(egui::Margin::symmetric(8.0, 6.0))
                            .show(ui, |ui| {
                                for t in &turn.tool_summaries {
                                    ui.label(
                                        RichText::new(format!("› {} — {}", t.tool_name, t.summary))
                                            .font(egui::TextStyle::Monospace.resolve(ui.style()))
                                            .size(11.5)
                                            .color(TEXT_SECONDARY),
                                    );
                                }
                            });
                    }
                });
            ui.add_space(8.0);
        }
    }
}
