use crate::adapters::{project_name_from_path, AgentHomes};
use crate::ir::{AgentKind, SessionInfo, TurnRole, UniversalSession};
use crate::service::{
    check_running_processes, collect_sessions, export_bundle_to_path, import_bundle_into_target,
    inspect_bundle_path, pull_session_from_git, push_session_to_git, read_session_detail,
    resolve_project_dir, ImportReport, RunningProcesses,
};
use anyhow::Result;
use eframe::egui::{self, Color32, RichText, Rounding, Vec2};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RightTab {
    Migrate,
    BundleAndSync,
    Preview,
}

pub fn run_gui() -> Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1120.0, 740.0])
            .with_min_inner_size([860.0, 580.0])
            .with_title("agentctx — Universal AI Agent Context Manager"),
        ..Default::default()
    };

    eframe::run_native(
        "agentctx",
        options,
        Box::new(|cc| {
            configure_theme(&cc.egui_ctx);
            Ok(Box::new(AgentCtxApp::new()))
        }),
    )
    .map_err(|e| anyhow::anyhow!("Failed to launch GUI: {e}"))
}

fn configure_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = Color32::from_rgb(18, 20, 26);
    visuals.window_fill = Color32::from_rgb(24, 27, 35);
    visuals.extreme_bg_color = Color32::from_rgb(13, 15, 20);
    visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(28, 32, 42);
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(36, 41, 54);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(48, 56, 74);
    visuals.widgets.active.bg_fill = Color32::from_rgb(66, 133, 244);
    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(66, 133, 244, 90);
    ctx.set_visuals(visuals);
}

struct AgentCtxApp {
    homes: Result<AgentHomes>,
    sessions: Vec<SessionInfo>,
    filter_agent: Option<AgentKind>,
    search_query: String,
    selected_idx: Option<usize>,
    preview_session: Option<UniversalSession>,
    preview_error: Option<String>,

    right_tab: RightTab,
    target_agent: AgentKind,
    target_project: String,
    title_override: String,
    compact: bool,
    force: bool,

    // Export / Import fields
    bundle_out_path: String,
    bundle_in_path: String,
    encrypt_bundle: bool,
    password: String,

    // Git Sync fields
    sync_repo_path: String,
    sync_bundle_name: String,

    // Status
    procs: RunningProcesses,
    status_log: String,
    last_resume_cmd: Option<String>,
    is_error: bool,
}

impl AgentCtxApp {
    fn new() -> Self {
        let homes = AgentHomes::from_system();
        let cwd = std::env::current_dir()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| ".".to_string());

        let mut app = Self {
            homes,
            sessions: Vec::new(),
            filter_agent: None,
            search_query: String::new(),
            selected_idx: None,
            preview_session: None,
            preview_error: None,
            right_tab: RightTab::Migrate,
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
            encrypt_bundle: false,
            password: String::new(),
            sync_repo_path: dirs::home_dir()
                .map(|h| h.join("agentctx-sync").to_string_lossy().to_string())
                .unwrap_or_else(|| "agentctx-sync".to_string()),
            sync_bundle_name: "my-project".to_string(),
            procs: check_running_processes(),
            status_log:
                "Listo. Selecciona una sesión en el panel izquierdo para migrar o exportar."
                    .to_string(),
            last_resume_cmd: None,
            is_error: false,
        };
        app.refresh_sessions();
        app
    }

    fn refresh_sessions(&mut self) {
        self.procs = check_running_processes();
        match &self.homes {
            Ok(homes) => match collect_sessions(homes, self.filter_agent, None) {
                Ok(list) => {
                    self.sessions = list;
                    if self.sessions.is_empty() {
                        self.selected_idx = None;
                        self.preview_session = None;
                    } else if self.selected_idx.is_none_or(|i| i >= self.sessions.len()) {
                        self.select_session(0);
                    }
                }
                Err(e) => {
                    self.set_error(format!("Error al listar sesiones: {e}"));
                }
            },
            Err(e) => {
                self.set_error(format!("No se pudo resolver el directorio home: {e}"));
            }
        }
    }

    fn select_session(&mut self, idx: usize) {
        self.selected_idx = Some(idx);
        self.preview_session = None;
        self.preview_error = None;
        if let Some(info) = self.sessions.get(idx).cloned() {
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

    fn selected_session(&self) -> Option<&SessionInfo> {
        self.selected_idx.and_then(|i| self.sessions.get(i))
    }

    fn set_ok(&mut self, msg: impl Into<String>) {
        self.is_error = false;
        self.status_log = msg.into();
    }

    fn set_error(&mut self, msg: impl Into<String>) {
        self.is_error = true;
        self.status_log = msg.into();
    }

    fn active_password(&self) -> Option<&str> {
        let p = self.password.trim();
        if p.is_empty() {
            None
        } else {
            Some(p)
        }
    }

    fn format_import_report(&mut self, report: &ImportReport) {
        let mut lines = Vec::new();
        if let Some(warn) = &report.git_warning {
            lines.push(format!("ADVERTENCIA: {warn}"));
        }
        if !report.written_configs.is_empty() {
            lines.push(format!(
                "Configuración importada: {}",
                report.written_configs.join(", ")
            ));
        }
        self.last_resume_cmd = None;
        for s in &report.sessions {
            lines.push(format!(
                "Sesión `{}` ({}) -> {}",
                s.display_title,
                s.agent,
                s.primary_path.display()
            ));
            for note in &s.notes {
                lines.push(format!("  • {note}"));
            }
            if let Some(cmd) = &s.resume_command {
                self.last_resume_cmd = Some(cmd.clone());
                lines.push(format!("  Comando: {cmd}"));
            }
        }
        self.set_ok(lines.join("\n"));
    }

    fn run_migrate(&mut self) {
        let Some(sel) = self.selected_session().cloned() else {
            self.set_error("Primero selecciona una sesión.");
            return;
        };
        let Some(homes) = self.homes.as_ref().ok().cloned() else {
            self.set_error("No se pudo acceder a las carpetas de agentes.");
            return;
        };
        let proj = match resolve_project_dir(
            Some(PathBuf::from(&self.target_project)),
            &PathBuf::from("."),
        ) {
            Ok(p) => p,
            Err(e) => {
                self.set_error(format!("Ruta de proyecto inválida: {e}"));
                return;
            }
        };
        let title_opt =
            (!self.title_override.trim().is_empty()).then(|| self.title_override.trim());

        match crate::service::create_bundle_from_local(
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
                self.format_import_report(&report);
                self.refresh_sessions();
            }
            Err(e) => self.set_error(format!("Error al migrar: {e}")),
        }
    }

    fn run_export(&mut self) {
        let Some(sel) = self.selected_session().cloned() else {
            self.set_error("Primero selecciona una sesión para exportar.");
            return;
        };
        let Some(homes) = self.homes.as_ref().ok().cloned() else {
            self.set_error("No se pudo acceder a las carpetas de agentes.");
            return;
        };
        if self.encrypt_bundle && self.password.trim().is_empty() {
            self.set_error("Ingresa una contraseña para cifrar el paquete E2E.");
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
                self.set_error(format!("Ruta de proyecto inválida: {e}"));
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
                    "cifrado E2E"
                } else {
                    "sin cifrar"
                };
                self.set_ok(format!(
                    "Exportado ({enc_label}, {} secreto(s) redactado(s)) -> {}",
                    b.manifest.redacted_secrets_count,
                    out.display()
                ));
            }
            Err(e) => self.set_error(format!("Error al exportar: {e}")),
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
                self.set_ok(format!(
                    "Paquete válido | Cifrado: {enc} | Origen: {} ({}) | Git: {git_str} | Reglas: {}, Skills: {}, MCPs: {}, Nativos: {}",
                    b.manifest.source_agent,
                    b.manifest.source_project_path,
                    b.config.rules.len(),
                    b.config.skills.len(),
                    b.config.mcp_servers.len(),
                    b.native_files.len()
                ));
            }
            Err(e) => self.set_error(format!("No se pudo inspeccionar el bundle: {e}")),
        }
    }

    fn run_import_file(&mut self) {
        let Some(homes) = self.homes.as_ref().ok().cloned() else {
            self.set_error("No se pudo acceder a las carpetas de agentes.");
            return;
        };
        let path = PathBuf::from(self.bundle_in_path.trim());
        let proj = match resolve_project_dir(
            Some(PathBuf::from(&self.target_project)),
            &PathBuf::from("."),
        ) {
            Ok(p) => p,
            Err(e) => {
                self.set_error(format!("Ruta destino inválida: {e}"));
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
                self.format_import_report(&report);
                self.refresh_sessions();
            }
            Err(e) => self.set_error(format!("Error al importar: {e}")),
        }
    }

    fn run_git_push(&mut self) {
        let Some(sel) = self.selected_session().cloned() else {
            self.set_error("Selecciona una sesión para hacer push.");
            return;
        };
        let Some(homes) = self.homes.as_ref().ok().cloned() else {
            self.set_error("No se pudo acceder a las carpetas de agentes.");
            return;
        };
        if self.encrypt_bundle && self.password.trim().is_empty() {
            self.set_error("Ingresa una contraseña para cifrar antes de hacer push.");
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
                self.set_error(format!("Ruta inválida: {e}"));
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
                    "cifrado E2E"
                } else {
                    "sin cifrar"
                };
                self.set_ok(format!(
                    "Push completado ({enc_txt}, {redacted} secreto(s) redactado(s)) -> {}",
                    dest.display()
                ));
            }
            Err(e) => self.set_error(format!("Error en push: {e}")),
        }
    }

    fn run_git_pull(&mut self) {
        let Some(homes) = self.homes.as_ref().ok().cloned() else {
            self.set_error("No se pudo acceder a las carpetas de agentes.");
            return;
        };
        let proj = match resolve_project_dir(
            Some(PathBuf::from(&self.target_project)),
            &PathBuf::from("."),
        ) {
            Ok(p) => p,
            Err(e) => {
                self.set_error(format!("Ruta inválida: {e}"));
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
                self.format_import_report(&report);
                self.refresh_sessions();
            }
            Err(e) => self.set_error(format!("Error en pull: {e}")),
        }
    }
}

impl eframe::App for AgentCtxApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::TopBottomPanel::top("header").show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("agentctx")
                        .size(20.0)
                        .strong()
                        .color(Color32::from_rgb(130, 180, 255)),
                );
                ui.label(
                    RichText::new("Universal Context & Session Bridge")
                        .size(13.0)
                        .color(Color32::from_gray(160)),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Actualizar lista").clicked() {
                        self.refresh_sessions();
                    }
                    ui.separator();
                    render_proc_badge(ui, "Codex Desktop", self.procs.codex);
                    render_proc_badge(ui, "Antigravity", self.procs.antigravity);
                });
            });
            ui.add_space(6.0);
        });

        egui::TopBottomPanel::bottom("status_bar")
            .resizable(true)
            .min_height(88.0)
            .show(ctx, |ui| {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let color = if self.is_error {
                        Color32::from_rgb(245, 110, 110)
                    } else {
                        Color32::from_rgb(120, 220, 150)
                    };
                    ui.label(
                        RichText::new(if self.is_error { "Error" } else { "Estado" })
                            .strong()
                            .color(color),
                    );
                    if let Some(cmd) = self.last_resume_cmd.clone() {
                        if ui.button(format!("Copiar: {cmd}")).clicked() {
                            ui.ctx().copy_text(cmd);
                        }
                    }
                });
                egui::ScrollArea::vertical()
                    .max_height(80.0)
                    .show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut self.status_log.as_str())
                                .desired_width(f32::INFINITY)
                                .font(egui::TextStyle::Monospace),
                        );
                    });
            });

        egui::SidePanel::left("sessions_panel")
            .default_width(350.0)
            .min_width(270.0)
            .show(ctx, |ui| {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    for (label, kind) in [
                        ("Todos", None),
                        ("AGY", Some(AgentKind::Antigravity)),
                        ("Claude", Some(AgentKind::ClaudeCode)),
                        ("Codex", Some(AgentKind::Codex)),
                    ] {
                        if ui
                            .selectable_label(self.filter_agent == kind, label)
                            .clicked()
                        {
                            self.filter_agent = kind;
                            self.refresh_sessions();
                        }
                    }
                });

                ui.add_space(4.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.search_query)
                        .hint_text("Buscar por título, ID o proyecto...")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(6.0);

                let q = self.search_query.to_lowercase();
                let mut clicked_idx: Option<usize> = None;

                egui::ScrollArea::vertical().show(ui, |ui| {
                    for (idx, sess) in self.sessions.iter().enumerate() {
                        if !q.is_empty()
                            && !sess.title.to_lowercase().contains(&q)
                            && !sess.session_id.to_lowercase().contains(&q)
                            && !sess.cwd.to_lowercase().contains(&q)
                        {
                            continue;
                        }

                        let selected = self.selected_idx == Some(idx);
                        let bg = if selected {
                            Color32::from_rgb(40, 56, 86)
                        } else {
                            Color32::from_rgb(26, 30, 39)
                        };

                        let frame = egui::Frame::none()
                            .fill(bg)
                            .rounding(Rounding::same(6.0))
                            .inner_margin(egui::Margin::symmetric(8.0, 6.0));

                        let resp = frame
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    let (tag, tag_color) = match sess.agent {
                                        AgentKind::Antigravity => {
                                            ("AGY", Color32::from_rgb(90, 175, 255))
                                        }
                                        AgentKind::ClaudeCode => {
                                            ("CLAUDE", Color32::from_rgb(235, 155, 95))
                                        }
                                        AgentKind::Codex => {
                                            ("CODEX", Color32::from_rgb(125, 215, 150))
                                        }
                                    };
                                    ui.label(RichText::new(tag).small().strong().color(tag_color));
                                    ui.label(
                                        RichText::new(format!("{} turnos", sess.turn_count))
                                            .small()
                                            .color(Color32::from_gray(150)),
                                    );
                                    if let Some(dt) = sess.updated_at {
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(
                                                        dt.format("%Y-%m-%d %H:%M").to_string(),
                                                    )
                                                    .small()
                                                    .color(Color32::from_gray(130)),
                                                );
                                            },
                                        );
                                    }
                                });
                                ui.label(RichText::new(&sess.title).strong());
                                let proj = project_name_from_path(&sess.cwd)
                                    .unwrap_or_else(|| "-".to_string());
                                let short_id: String = sess.session_id.chars().take(8).collect();
                                ui.label(
                                    RichText::new(format!("{proj}  •  {short_id}"))
                                        .small()
                                        .color(Color32::from_gray(145)),
                                );
                            })
                            .response
                            .interact(egui::Sense::click());

                        if resp.clicked() {
                            clicked_idx = Some(idx);
                        }
                        ui.add_space(4.0);
                    }
                });

                if let Some(idx) = clicked_idx {
                    self.select_session(idx);
                }
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            if let Some(sel) = self.selected_session().cloned() {
                egui::Frame::none()
                    .fill(Color32::from_rgb(26, 30, 40))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(10.0)
                    .show(ui, |ui| {
                        ui.label(RichText::new(&sel.title).size(16.0).strong());
                        ui.label(
                            RichText::new(format!(
                                "Origen: {}   |   ID: {}   |   Turnos: {}",
                                sel.agent, sel.session_id, sel.turn_count
                            ))
                            .small()
                            .color(Color32::from_gray(170)),
                        );
                        if !sel.cwd.is_empty() {
                            ui.label(
                                RichText::new(format!("Carpeta origen: {}", sel.cwd))
                                    .small()
                                    .color(Color32::from_gray(150)),
                            );
                        }
                    });
                ui.add_space(8.0);
            } else {
                ui.label(
                    RichText::new("No hay sesión seleccionada.")
                        .size(15.0)
                        .color(Color32::from_gray(160)),
                );
                ui.add_space(8.0);
            }

            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.right_tab, RightTab::Migrate, "Migrar directo");
                ui.selectable_value(
                    &mut self.right_tab,
                    RightTab::BundleAndSync,
                    "Exportar / Importar / Git E2E",
                );
                ui.selectable_value(
                    &mut self.right_tab,
                    RightTab::Preview,
                    "Vista previa del chat",
                );
            });
            ui.separator();

            egui::ScrollArea::vertical().show(ui, |ui| match self.right_tab {
                RightTab::Migrate => self.render_migrate_tab(ui),
                RightTab::BundleAndSync => self.render_bundle_sync_tab(ui),
                RightTab::Preview => self.render_preview_tab(ui),
            });
        });
    }
}

impl AgentCtxApp {
    fn render_target_fields(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("Entorno destino:");
            ui.selectable_value(&mut self.target_agent, AgentKind::Codex, "Codex Desktop");
            ui.selectable_value(&mut self.target_agent, AgentKind::ClaudeCode, "Claude Code");
            ui.selectable_value(
                &mut self.target_agent,
                AgentKind::Antigravity,
                "Antigravity",
            );
        });
        ui.add_space(4.0);

        ui.horizontal(|ui| {
            ui.label("Proyecto destino:");
            ui.add(
                egui::TextEdit::singleline(&mut self.target_project)
                    .desired_width(ui.available_width() - 10.0),
            );
        });
        ui.add_space(4.0);

        ui.horizontal(|ui| {
            ui.label("Título opcional:");
            ui.add(
                egui::TextEdit::singleline(&mut self.title_override)
                    .hint_text("Automático: [proyecto] nombre de conversación")
                    .desired_width(ui.available_width() - 10.0),
            );
        });
        ui.add_space(4.0);

        ui.horizontal(|ui| {
            ui.checkbox(&mut self.compact, "Compactar salidas largas (--compact)");
            ui.checkbox(&mut self.force, "Sobrescribir si existe (--force)");
        });
    }

    fn render_migrate_tab(&mut self, ui: &mut egui::Ui) {
        self.render_target_fields(ui);
        ui.add_space(10.0);

        if self.target_agent == AgentKind::Codex && self.procs.codex {
            ui.label(
                RichText::new(
                    "Aviso: Codex Desktop está abierto. Ciérralo antes de migrar hacia Codex.",
                )
                .color(Color32::from_rgb(245, 190, 90)),
            );
        }
        if self.target_agent == AgentKind::Antigravity && self.procs.antigravity {
            ui.label(
                RichText::new(
                    "Nota: Antigravity está abierto. Si migras Antigravity -> Antigravity nativo, ciérralo primero (o usa --force bajo tu riesgo).",
                )
                .color(Color32::from_rgb(245, 190, 90)),
            );
        }

        ui.add_space(8.0);
        let btn = egui::Button::new(RichText::new("Migrar Sesión Ahora").size(15.0).strong())
            .min_size(Vec2::new(220.0, 36.0));
        if ui.add(btn).clicked() {
            self.run_migrate();
        }
    }

    fn render_bundle_sync_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading("Seguridad E2E (XChaCha20-Poly1305 + Argon2id)");
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.encrypt_bundle, "Cifrar al exportar / hacer push");
            ui.label("Contraseña:");
            ui.add(
                egui::TextEdit::singleline(&mut self.password)
                    .password(true)
                    .hint_text("Opcional salvo paquetes cifrados")
                    .desired_width(240.0),
            );
        });
        ui.separator();

        ui.heading("1. Exportar sesión seleccionada a archivo");
        ui.horizontal(|ui| {
            ui.label("Archivo salida:");
            ui.add(
                egui::TextEdit::singleline(&mut self.bundle_out_path)
                    .desired_width(ui.available_width() - 10.0),
            );
        });
        ui.checkbox(&mut self.compact, "Compactar salidas (--compact)");
        if ui.button("Exportar .ctx.tar.gz").clicked() {
            self.run_export();
        }

        ui.add_space(8.0);
        ui.separator();
        ui.heading("2. Importar desde archivo");
        ui.horizontal(|ui| {
            ui.label("Archivo entrada:");
            ui.add(
                egui::TextEdit::singleline(&mut self.bundle_in_path)
                    .hint_text(r"C:\ruta\mi-contexto.ctx.tar.gz")
                    .desired_width(ui.available_width() - 10.0),
            );
        });
        self.render_target_fields(ui);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.button("Inspeccionar paquete").clicked() {
                self.run_inspect_file();
            }
            if ui.button("Importar paquete").clicked() {
                self.run_import_file();
            }
        });

        ui.add_space(8.0);
        ui.separator();
        ui.heading("3. Sincronización Git (Push / Pull)");
        ui.horizontal(|ui| {
            ui.label("Repo Git local:");
            ui.add(
                egui::TextEdit::singleline(&mut self.sync_repo_path)
                    .desired_width(ui.available_width() - 10.0),
            );
        });
        ui.horizontal(|ui| {
            ui.label("Nombre bundle:");
            ui.text_edit_singleline(&mut self.sync_bundle_name);
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.button("Push sesión a Git").clicked() {
                self.run_git_push();
            }
            if ui.button("Pull e importar desde Git").clicked() {
                self.run_git_pull();
            }
        });
    }

    fn render_preview_tab(&mut self, ui: &mut egui::Ui) {
        if let Some(err) = &self.preview_error {
            ui.label(RichText::new(err).color(Color32::from_rgb(245, 110, 110)));
            return;
        }
        let Some(sess) = &self.preview_session else {
            ui.label("Selecciona una sesión en la izquierda para ver su historial.");
            return;
        };

        if !sess.artifacts.is_empty() {
            ui.label(
                RichText::new(format!("Artefactos incluidos: {}", sess.artifacts.len()))
                    .small()
                    .color(Color32::from_rgb(130, 195, 255)),
            );
            ui.add_space(4.0);
        }

        for turn in &sess.turns {
            let (role_label, bg, title_color) = match turn.role {
                TurnRole::User => (
                    "Usuario",
                    Color32::from_rgb(33, 44, 62),
                    Color32::from_rgb(135, 190, 255),
                ),
                TurnRole::Assistant => (
                    "Asistente",
                    Color32::from_rgb(28, 34, 42),
                    Color32::from_rgb(145, 225, 170),
                ),
                TurnRole::System => (
                    "Sistema",
                    Color32::from_rgb(38, 34, 30),
                    Color32::from_rgb(225, 185, 120),
                ),
            };
            egui::Frame::none()
                .fill(bg)
                .rounding(Rounding::same(6.0))
                .inner_margin(8.0)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(role_label).strong().color(title_color));
                    if !turn.text.trim().is_empty() {
                        ui.label(turn.text.trim());
                    }
                    if !turn.tool_summaries.is_empty() {
                        ui.add_space(4.0);
                        for t in &turn.tool_summaries {
                            ui.label(
                                RichText::new(format!("• {}: {}", t.tool_name, t.summary))
                                    .small()
                                    .color(Color32::from_gray(165)),
                            );
                        }
                    }
                });
            ui.add_space(6.0);
        }
    }
}

fn render_proc_badge(ui: &mut egui::Ui, name: &str, running: bool) {
    let (label, color) = if running {
        (format!("{name}: Abierto"), Color32::from_rgb(245, 185, 85))
    } else {
        (format!("{name}: Cerrado"), Color32::from_rgb(120, 210, 145))
    };
    ui.label(RichText::new(label).small().color(color));
}
