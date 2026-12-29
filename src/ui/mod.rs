pub mod components;
pub mod theme;
mod updates;

use crate::adapters::AgentHomes;
use crate::ir::{AgentKind, SessionInfo, TurnRole, UniversalSession};
use crate::service::{
    check_running_processes, collect_sessions, create_bundle_from_local, export_bundle_to_path,
    import_bundle_into_target, inspect_bundle_path, pull_session_from_git, push_session_to_git,
    read_session_detail, resolve_project_dir, resolve_source_dir, ImportReport, RunningProcesses,
};
use anyhow::Result;
use components::{
    agent_tag, brand_mark, browse_path_row, cyan_cta_button, destination_card, dotted_pipeline_box,
    e2e_lock_badge, floating_toast, flush_session_row, folder_glyph, header_process_pill,
    icon_square_button, panel_card, search_input_bar, secondary_button, section_caps,
    sidebar_filter_bar, underline_tabs, HeaderIcon, PickerMode,
};
use eframe::egui::{
    self, Color32, CursorIcon, FontId, Key, RichText, Rounding, Sense, Stroke, Vec2,
};
use std::path::{Path, PathBuf};
use theme::{
    agent_color, configure_modern_theme, format_bytes_human, format_relative_time, with_alpha,
    ACCENT, BG_BASE, BG_CARD, BG_INPUT, BG_SIDEBAR, BG_SURFACE, BORDER_DIVIDER, BORDER_SUBTLE,
    DANGER, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY, WARNING,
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
            .with_inner_size([1200.0, 770.0])
            .with_min_inner_size([940.0, 620.0])
            .with_title("agentctx — Universal AI Agent Context Bridge")
            .with_icon(eframe::icon_data::from_png_bytes(include_bytes!(
                "../../assets/icon.png"
            ))?),
        ..Default::default()
    };

    eframe::run_native(
        "agentctx",
        options,
        Box::new(|cc| {
            configure_modern_theme(&cc.egui_ctx);
            let mut app = AgentCtxApp::new();
            app.updates.check_in_background(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow::anyhow!("Failed to launch GUI: {e}"))
}

/// Starting folder for the project and bundle paths. Desktop launchers can start the app in `/`
/// (macOS Finder) or in the install folder, neither of which is a usable project directory.
fn initial_work_dir() -> PathBuf {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let exe = std::env::current_exe().ok();
    pick_work_dir(cwd, exe.as_deref().and_then(Path::parent), dirs::home_dir())
}

fn pick_work_dir(cwd: PathBuf, exe_dir: Option<&Path>, home: Option<PathBuf>) -> PathBuf {
    let is_root = cwd.has_root() && cwd.parent().is_none();
    if is_root || exe_dir == Some(cwd.as_path()) {
        home.unwrap_or(cwd)
    } else {
        cwd
    }
}

/// Unencrypted bundles omit Antigravity's original files, which cannot be redacted.
fn native_files_note(agent: AgentKind, encrypted: bool) -> &'static str {
    if agent == AgentKind::Antigravity && !encrypted {
        "  ·  Antigravity originals left out (encrypt to include them)"
    } else {
        ""
    }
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
    show_settings_bar: bool,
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
    toast_headline: String,
    toast_detail: Option<String>,
    last_resume_cmd: Option<String>,
    just_copied: bool,
    id_copied: bool,

    updates: updates::Updates,
}

impl AgentCtxApp {
    fn new() -> Self {
        let homes = AgentHomes::from_system();
        let cwd = initial_work_dir().to_string_lossy().to_string();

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
            show_settings_bar: false,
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
            toast_headline: String::new(),
            toast_detail: None,
            last_resume_cmd: None,
            just_copied: false,
            id_copied: false,
            updates: updates::Updates::default(),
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
                Err(e) => self.show_error("Failed to list sessions", Some(e.to_string())),
            },
            Err(e) => self.show_error("Home directory error", Some(e.to_string())),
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

    fn show_ok(&mut self, headline: impl Into<String>, detail: Option<String>) {
        self.toast_visible = true;
        self.toast_error = false;
        self.toast_headline = headline.into();
        self.toast_detail = detail;
        self.just_copied = false;
    }

    fn show_error(&mut self, headline: impl Into<String>, detail: Option<String>) {
        self.toast_visible = true;
        self.toast_error = true;
        self.toast_headline = headline.into();
        self.toast_detail = detail;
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
        self.last_resume_cmd = None;
        let mut details = Vec::new();
        if let Some(warn) = &report.git_warning {
            details.push(warn.clone());
        }
        if !report.written_configs.is_empty() {
            details.push(format!("Config: {}", report.written_configs.join(", ")));
        }
        for s in &report.sessions {
            if let Some(cmd) = &s.resume_command {
                self.last_resume_cmd = Some(cmd.clone());
            } else if let Some(first_note) = s.notes.first() {
                details.push(first_note.clone());
            }
        }
        let detail_opt = (!details.is_empty()).then(|| details.join("  ·  "));
        self.show_ok("Session migrated successfully", detail_opt);
    }

    fn run_migrate(&mut self) {
        let Some(sel) = self.selected_session().cloned() else {
            self.show_error(
                "No session selected",
                Some("Pick a session from the sidebar first.".into()),
            );
            return;
        };
        let Some(homes) = self.homes.as_ref().ok().cloned() else {
            self.show_error("Agent homes unavailable", None);
            return;
        };
        let proj = match resolve_project_dir(
            Some(PathBuf::from(&self.target_project)),
            &PathBuf::from("."),
        ) {
            Ok(p) => p,
            Err(e) => {
                self.show_error("Invalid destination folder", Some(e.to_string()));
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
            Err(e) => self.show_error("Migration failed", Some(e.to_string())),
        }
    }

    fn run_export(&mut self) {
        let Some(sel) = self.selected_session().cloned() else {
            self.show_error("No session selected", None);
            return;
        };
        let Some(homes) = self.homes.as_ref().ok().cloned() else {
            self.show_error("Agent homes unavailable", None);
            return;
        };
        if self.encrypt_bundle && self.password.trim().is_empty() {
            self.show_error(
                "Password required",
                Some("Enter a passphrase for E2E encryption.".into()),
            );
            return;
        }
        let proj_path = if !sel.cwd.is_empty() {
            PathBuf::from(&sel.cwd)
        } else {
            PathBuf::from(&self.target_project)
        };
        // The project may be gone from this computer; its session can still be exported.
        let proj = resolve_source_dir(Some(proj_path.clone()), &proj_path).unwrap_or(proj_path);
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
                    "E2E encrypted"
                } else {
                    "Unencrypted"
                };
                let native_note = native_files_note(sel.agent, pass.is_some());
                self.last_resume_cmd = None;
                self.show_ok(
                    format!("Bundle exported ({enc_label})"),
                    Some(format!(
                        "{} secret(s) redacted{native_note}  ·  {}",
                        b.manifest.redacted_secrets_count,
                        out.display()
                    )),
                );
            }
            Err(e) => self.show_error("Export failed", Some(e.to_string())),
        }
    }

    fn run_inspect_file(&mut self) {
        let path = PathBuf::from(self.bundle_in_path.trim());
        match inspect_bundle_path(&path, self.active_password()) {
            Ok(rep) => {
                let b = rep.bundle;
                let enc = if rep.encrypted { "E2E" } else { "Plain" };
                let git_str = b
                    .manifest
                    .git
                    .as_ref()
                    .map(|g| {
                        format!(
                            "{}@{}",
                            g.branch.as_deref().unwrap_or("-"),
                            g.commit_sha
                                .as_deref()
                                .map(|s| &s[..s.len().min(7)])
                                .unwrap_or("-")
                        )
                    })
                    .unwrap_or_else(|| "-".into());
                self.last_resume_cmd = None;
                self.show_ok(
                    format!("Valid {enc} bundle from {}", b.manifest.source_agent),
                    Some(format!(
                        "Git: {git_str}  ·  {} rules, {} skills, {} MCPs, {} native file(s)",
                        b.config.rules.len(),
                        b.config.skills.len(),
                        b.config.mcp_servers.len(),
                        b.native_files.len()
                    )),
                );
            }
            Err(e) => self.show_error("Inspect failed", Some(e.to_string())),
        }
    }

    fn run_import_file(&mut self) {
        let Some(homes) = self.homes.as_ref().ok().cloned() else {
            self.show_error("Agent homes unavailable", None);
            return;
        };
        let path = PathBuf::from(self.bundle_in_path.trim());
        let proj = match resolve_project_dir(
            Some(PathBuf::from(&self.target_project)),
            &PathBuf::from("."),
        ) {
            Ok(p) => p,
            Err(e) => {
                self.show_error("Invalid destination folder", Some(e.to_string()));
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
            Err(e) => self.show_error("Import failed", Some(e.to_string())),
        }
    }

    fn run_git_push(&mut self) {
        let Some(sel) = self.selected_session().cloned() else {
            self.show_error("No session selected", None);
            return;
        };
        let Some(homes) = self.homes.as_ref().ok().cloned() else {
            self.show_error("Agent homes unavailable", None);
            return;
        };
        if self.encrypt_bundle && self.password.trim().is_empty() {
            self.show_error(
                "Password required",
                Some("Enter a passphrase for E2E push.".into()),
            );
            return;
        }
        let proj_path = if !sel.cwd.is_empty() {
            PathBuf::from(&sel.cwd)
        } else {
            PathBuf::from(&self.target_project)
        };
        // The project may be gone from this computer; its session can still be exported.
        let proj = resolve_source_dir(Some(proj_path.clone()), &proj_path).unwrap_or(proj_path);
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
                    "E2E encrypted"
                } else {
                    "Unencrypted"
                };
                self.last_resume_cmd = None;
                self.show_ok(
                    format!("Git push complete ({enc_txt})"),
                    Some(format!(
                        "{redacted} secret(s) redacted{}  ·  {}",
                        native_files_note(sel.agent, encrypted),
                        dest.display()
                    )),
                );
            }
            Err(e) => self.show_error("Git push failed", Some(e.to_string())),
        }
    }

    fn run_git_pull(&mut self) {
        let Some(homes) = self.homes.as_ref().ok().cloned() else {
            self.show_error("Agent homes unavailable", None);
            return;
        };
        let proj = match resolve_project_dir(
            Some(PathBuf::from(&self.target_project)),
            &PathBuf::from("."),
        ) {
            Ok(p) => p,
            Err(e) => {
                self.show_error("Invalid destination folder", Some(e.to_string()));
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
            Err(e) => self.show_error("Git pull failed", Some(e.to_string())),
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

        // 1. Top Header Bar
        egui::TopBottomPanel::top("top_header")
            .frame(
                egui::Frame::none()
                    .fill(BG_SIDEBAR)
                    .stroke(Stroke::new(1.0_f32, BORDER_DIVIDER))
                    .inner_margin(egui::Margin::symmetric(18.0, 11.0)),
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
                            ui.label(
                                RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                                    .size(10.8)
                                    .color(TEXT_MUTED),
                            );
                        });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if icon_square_button(ui, HeaderIcon::Settings, self.show_settings_bar)
                            .on_hover_text("Migration options (--compact / --force)")
                            .clicked()
                        {
                            self.show_settings_bar = !self.show_settings_bar;
                        }
                        if icon_square_button(ui, HeaderIcon::Refresh, false)
                            .on_hover_text("Refresh sessions & process status (F5)")
                            .clicked()
                        {
                            self.refresh_sessions();
                        }
                        header_process_pill(ui, "Antigravity", self.procs.antigravity);
                        header_process_pill(ui, "Codex Desktop", self.procs.codex);
                    });
                });

                if self.show_settings_bar {
                    ui.add_space(8.0);
                    egui::Frame::none()
                        .fill(BG_BASE)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .rounding(Rounding::same(7.0))
                        .inner_margin(egui::Margin::symmetric(12.0, 7.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Options:")
                                        .size(11.8)
                                        .strong()
                                        .color(TEXT_SECONDARY),
                                );
                                ui.checkbox(
                                    &mut self.compact,
                                    "Compact long tool outputs (--compact)",
                                );
                                ui.add_space(10.0);
                                ui.checkbox(&mut self.force, "Overwrite existing files (--force)");
                            });
                        });
                }
            });

        self.updates.show_banner(ctx);

        // 2. Left Sidebar (Flush list with 1px horizontal dividers)
        egui::SidePanel::left("sessions_sidebar")
            .default_width(310.0)
            .min_width(275.0)
            .max_width(400.0)
            .frame(
                egui::Frame::none()
                    .fill(BG_SIDEBAR)
                    .stroke(Stroke::new(1.0_f32, BORDER_DIVIDER))
                    .inner_margin(egui::Margin::ZERO),
            )
            .show(ctx, |ui| {
                // Top filter & search block with 14px padding
                egui::Frame::none()
                    .inner_margin(egui::Margin {
                        left: 14.0,
                        right: 14.0,
                        top: 14.0,
                        bottom: 12.0,
                    })
                    .show(ui, |ui| {
                        let filter_items = [
                            (None, "All", self.count_by_agent(None)),
                            (
                                Some(AgentKind::Antigravity),
                                "AGY",
                                self.count_by_agent(Some(AgentKind::Antigravity)),
                            ),
                            (
                                Some(AgentKind::ClaudeCode),
                                "Claude",
                                self.count_by_agent(Some(AgentKind::ClaudeCode)),
                            ),
                            (
                                Some(AgentKind::Codex),
                                "Codex",
                                self.count_by_agent(Some(AgentKind::Codex)),
                            ),
                        ];
                        sidebar_filter_bar(ui, &mut self.filter_agent, &filter_items);
                        ui.add_space(9.0);
                        let focus_now = self.focus_search_next;
                        self.focus_search_next = false;
                        search_input_bar(ui, &mut self.search_query, focus_now);
                    });

                // Hairline separator before session list
                let y = ui.cursor().min.y;
                ui.painter().line_segment(
                    [
                        egui::Pos2::new(ui.min_rect().left(), y),
                        egui::Pos2::new(ui.max_rect().right(), y),
                    ],
                    Stroke::new(1.0_f32, BORDER_DIVIDER),
                );

                let visible = self.filtered_sessions();
                if visible.is_empty() {
                    ui.add_space(28.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("No matching sessions")
                                .size(13.0)
                                .color(TEXT_SECONDARY),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Clear search or press F5 to refresh")
                                .size(11.5)
                                .color(TEXT_MUTED),
                        );
                    });
                } else {
                    let mut clicked_id: Option<String> = None;
                    egui::ScrollArea::vertical()
                        .id_salt("flush_sessions_scroll")
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            for sess in &visible {
                                let selected =
                                    self.selected_id.as_deref() == Some(sess.session_id.as_str());
                                let rel = format_relative_time(sess.updated_at);
                                if flush_session_row(
                                    ui,
                                    sess.agent,
                                    &sess.title,
                                    sess.turn_count,
                                    &rel,
                                    selected,
                                ) {
                                    clicked_id = Some(sess.session_id.clone());
                                }
                            }
                        });

                    if let Some(id) = clicked_id {
                        self.select_session_by_id(id);
                    }
                }
            });

        // 3. Central Workspace Canvas
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(BG_BASE)
                    .inner_margin(egui::Margin::symmetric(20.0, 14.0)),
            )
            .show(ctx, |ui| {
                // Hero Session Header Card
                if let Some(sel) = self.selected_session().cloned() {
                    egui::Frame::none()
                        .fill(BG_CARD)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .rounding(Rounding::same(9.0))
                        .inner_margin(egui::Margin::symmetric(16.0, 11.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 10.0;
                                ui.label(
                                    RichText::new(&sel.title)
                                        .size(16.8)
                                        .strong()
                                        .color(TEXT_PRIMARY),
                                );
                                let short_id: String = sel.session_id.chars().take(8).collect();
                                let id_label = if self.id_copied {
                                    "Copied ID!".to_string()
                                } else {
                                    format!("ID: ses_{short_id}")
                                };
                                let id_btn = ui
                                    .scope(|ui| {
                                        ui.spacing_mut().button_padding = egui::vec2(7.0, 2.0);
                                        ui.add(
                                            egui::Button::new(
                                                RichText::new(id_label)
                                                    .font(FontId::monospace(11.0))
                                                    .color(TEXT_SECONDARY),
                                            )
                                            .fill(BG_SURFACE)
                                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                            .rounding(Rounding::same(5.0)),
                                        )
                                    })
                                    .inner;
                                if id_btn.hovered() {
                                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                }
                                if id_btn.on_hover_text(&sel.session_id).clicked() {
                                    ui.ctx().copy_text(sel.session_id.clone());
                                    self.id_copied = true;
                                }
                            });

                            ui.add_space(6.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                folder_glyph(ui);
                                let path_display = if sel.cwd.is_empty() {
                                    "No workspace bound".to_string()
                                } else {
                                    sel.cwd.clone()
                                };
                                ui.label(
                                    RichText::new(path_display).size(11.8).color(TEXT_SECONDARY),
                                );
                                ui.label(RichText::new("·").color(TEXT_MUTED));
                                ui.label(
                                    RichText::new(format!("{} turns", sel.turn_count))
                                        .size(11.8)
                                        .color(TEXT_SECONDARY),
                                );
                                if let Ok(meta) = std::fs::metadata(&sel.source_path) {
                                    ui.label(RichText::new("·").color(TEXT_MUTED));
                                    ui.label(
                                        RichText::new(format!(
                                            "{} Context",
                                            format_bytes_human(meta.len())
                                        ))
                                        .size(11.8)
                                        .color(TEXT_SECONDARY),
                                    );
                                }
                                ui.label(RichText::new("·").color(TEXT_MUTED));
                                ui.label(
                                    RichText::new(format!(
                                        "Last active {}",
                                        format_relative_time(sel.updated_at)
                                    ))
                                    .size(11.8)
                                    .color(TEXT_SECONDARY),
                                );
                            });
                        });
                } else {
                    panel_card().show(ui, |ui| {
                        ui.label(
                            RichText::new("Select a session from the sidebar to migrate or export")
                                .color(TEXT_SECONDARY),
                        );
                    });
                }

                ui.add_space(12.0);

                // Underline Tabs (matches reference image)
                let tabs = [
                    (WorkspaceTab::Migrate, "Direct Migrate"),
                    (WorkspaceTab::Bundles, "Export / Import"),
                    (WorkspaceTab::GitSync, "Git Sync E2E"),
                    (WorkspaceTab::Preview, "Chat Preview"),
                ];
                underline_tabs(ui, &mut self.tab, &tabs);

                ui.add_space(6.0);

                egui::ScrollArea::vertical()
                    .id_salt("workspace_content_scroll")
                    .show(ui, |ui| {
                        match self.tab {
                            WorkspaceTab::Migrate => self.render_migrate_tab(ui),
                            WorkspaceTab::Bundles => self.render_bundles_tab(ui),
                            WorkspaceTab::GitSync => self.render_git_sync_tab(ui),
                            WorkspaceTab::Preview => self.render_preview_tab(ui),
                        }
                        // Leave breathing space for floating bottom toast
                        if self.toast_visible {
                            ui.add_space(74.0);
                        }
                    });
            });

        // 4. Floating Sonner-style Toast Overlay (centered at bottom)
        if self.toast_visible {
            let (copied, dismissed) = floating_toast(
                ctx,
                self.toast_error,
                &self.toast_headline,
                self.toast_detail.as_deref(),
                self.last_resume_cmd.as_deref(),
                self.just_copied,
            );
            if copied {
                if let Some(cmd) = &self.last_resume_cmd {
                    ctx.copy_text(cmd.clone());
                    self.just_copied = true;
                }
            }
            if dismissed {
                self.toast_visible = false;
            }
        }
    }
}

impl AgentCtxApp {
    fn render_destination_cards(&mut self, ui: &mut egui::Ui) {
        section_caps(ui, "Choose Destination");
        ui.add_space(7.0);
        let card_w = ((ui.available_width() - 20.0) / 3.0).max(150.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if destination_card(
                ui,
                AgentKind::Codex,
                self.target_agent == AgentKind::Codex,
                "Local Desktop Workspace",
                card_w,
            ) {
                self.target_agent = AgentKind::Codex;
            }
            if destination_card(
                ui,
                AgentKind::ClaudeCode,
                self.target_agent == AgentKind::ClaudeCode,
                "Claude CLI & Desktop",
                card_w,
            ) {
                self.target_agent = AgentKind::ClaudeCode;
            }
            if destination_card(
                ui,
                AgentKind::Antigravity,
                self.target_agent == AgentKind::Antigravity,
                "Native 1:1 / Auto-Rules",
                card_w,
            ) {
                self.target_agent = AgentKind::Antigravity;
            }
        });
    }

    fn render_process_warning_if_needed(&self, ui: &mut egui::Ui) {
        if self.target_agent == AgentKind::Codex && self.procs.codex {
            egui::Frame::none()
                .fill(with_alpha(WARNING, 18))
                .stroke(Stroke::new(1.0_f32, with_alpha(WARNING, 85)))
                .rounding(Rounding::same(6.0))
                .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(
                            "Codex Desktop is currently running. Close it completely before migrating so state_5.sqlite updates safely.",
                        )
                        .size(11.6)
                        .color(WARNING),
                    );
                });
            ui.add_space(10.0);
        } else if self.target_agent == AgentKind::Antigravity
            && self.procs.antigravity
            && self
                .selected_session()
                .is_some_and(|s| s.agent == AgentKind::Antigravity)
        {
            egui::Frame::none()
                .fill(with_alpha(WARNING, 18))
                .stroke(Stroke::new(1.0_f32, with_alpha(WARNING, 85)))
                .rounding(Rounding::same(6.0))
                .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(
                            "Antigravity is running. Close it before Antigravity → Antigravity native restore (or enable --force in Settings).",
                        )
                        .size(11.6)
                        .color(WARNING),
                    );
                });
            ui.add_space(10.0);
        }
    }

    fn render_e2e_password_card(&mut self, ui: &mut egui::Ui) {
        panel_card().show(ui, |ui| {
            ui.horizontal(|ui| {
                e2e_lock_badge(ui, "E2E Encryption: XChaCha20-Poly1305 + Argon2id");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.checkbox(&mut self.encrypt_bundle, "Encrypt on export / push");
                });
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Passphrase:")
                        .size(12.2)
                        .color(TEXT_SECONDARY),
                );
                let pw_w = (ui.available_width() - 80.0).max(160.0);
                ui.add_sized(
                    Vec2::new(pw_w, 32.0),
                    egui::TextEdit::singleline(&mut self.password)
                        .password(!self.show_password)
                        .hint_text(RichText::new("Enter E2E bundle password").color(TEXT_MUTED))
                        .margin(egui::Margin::symmetric(10.0, 7.0)),
                );
                let lbl = if self.show_password { "Hide" } else { "Show" };
                let toggle = ui.add(
                    egui::Button::new(RichText::new(lbl).size(11.8).color(TEXT_SECONDARY))
                        .fill(BG_SURFACE)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .rounding(Rounding::same(6.0))
                        .min_size(Vec2::new(64.0, 32.0)),
                );
                if toggle.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                if toggle.clicked() {
                    self.show_password = !self.show_password;
                }
            });
        });
    }

    fn render_migrate_tab(&mut self, ui: &mut egui::Ui) {
        panel_card().show(ui, |ui| {
            let src_agent = self
                .selected_session()
                .map(|s| s.agent)
                .unwrap_or(AgentKind::Antigravity);
            dotted_pipeline_box(ui, src_agent, self.target_agent);

            ui.add_space(12.0);
            self.render_destination_cards(ui);

            ui.add_space(11.0);
            browse_path_row(
                ui,
                "Destination Folder",
                &mut self.target_project,
                r"C:\Users\Diego\Projects\my-workspace",
                PickerMode::Folder,
            );

            ui.add_space(10.0);
            ui.label(
                RichText::new("Session Label / Title (Optional)")
                    .size(12.2)
                    .color(TEXT_SECONDARY),
            );
            ui.add_space(4.0);
            ui.add_sized(
                Vec2::new(ui.available_width(), 34.0),
                egui::TextEdit::singleline(&mut self.title_override)
                    .hint_text(
                        RichText::new("Auto: [project] conversation title").color(TEXT_MUTED),
                    )
                    .margin(egui::Margin::symmetric(10.0, 8.0)),
            );

            ui.add_space(12.0);
            self.render_process_warning_if_needed(ui);

            // Bottom Action Row matching reference image
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Stays on this computer")
                        .size(11.6)
                        .color(TEXT_MUTED),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if cyan_cta_button(ui, "Migrate Session Now  →", 196.0).clicked() {
                        self.run_migrate();
                    }
                });
            });
        });
    }

    fn render_bundles_tab(&mut self, ui: &mut egui::Ui) {
        self.render_e2e_password_card(ui);
        ui.add_space(14.0);

        panel_card().show(ui, |ui| {
            section_caps(ui, "Export Selected Session");
            ui.add_space(8.0);
            browse_path_row(
                ui,
                "Output Bundle (.ctx.tar.gz)",
                &mut self.bundle_out_path,
                r"C:\path\to\context.ctx.tar.gz",
                PickerMode::SaveBundle,
            );
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if cyan_cta_button(ui, "Export Bundle  →", 170.0).clicked() {
                        self.run_export();
                    }
                });
            });
        });

        ui.add_space(14.0);

        panel_card().show(ui, |ui| {
            section_caps(ui, "Import From Bundle");
            ui.add_space(8.0);
            browse_path_row(
                ui,
                "Bundle File (.ctx.tar.gz)",
                &mut self.bundle_in_path,
                r"C:\path\to\context.ctx.tar.gz",
                PickerMode::OpenBundle,
            );
            ui.add_space(14.0);
            self.render_destination_cards(ui);
            ui.add_space(12.0);
            browse_path_row(
                ui,
                "Destination Folder",
                &mut self.target_project,
                r"C:\Users\Diego\Projects\my-workspace",
                PickerMode::Folder,
            );
            ui.add_space(12.0);
            self.render_process_warning_if_needed(ui);
            ui.horizontal(|ui| {
                if secondary_button(ui, "Inspect Bundle").clicked() {
                    self.run_inspect_file();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if cyan_cta_button(ui, "Import Bundle  →", 170.0).clicked() {
                        self.run_import_file();
                    }
                });
            });
        });
    }

    fn render_git_sync_tab(&mut self, ui: &mut egui::Ui) {
        self.render_e2e_password_card(ui);
        ui.add_space(14.0);

        panel_card().show(ui, |ui| {
            section_caps(ui, "Git Context Repository");
            ui.add_space(8.0);
            browse_path_row(
                ui,
                "Local Sync Git Repo",
                &mut self.sync_repo_path,
                r"C:\Users\Diego\agentctx-sync",
                PickerMode::Folder,
            );
            ui.add_space(10.0);
            ui.label(
                RichText::new("Bundle Name")
                    .size(12.2)
                    .color(TEXT_SECONDARY),
            );
            ui.add_space(4.0);
            ui.add_sized(
                Vec2::new(280.0, 34.0),
                egui::TextEdit::singleline(&mut self.sync_bundle_name)
                    .hint_text(RichText::new("my-project").color(TEXT_MUTED))
                    .margin(egui::Margin::symmetric(10.0, 8.0)),
            );

            ui.add_space(14.0);
            self.render_destination_cards(ui);
            ui.add_space(12.0);
            browse_path_row(
                ui,
                "Destination Folder (for Pull)",
                &mut self.target_project,
                r"C:\Users\Diego\Projects\my-workspace",
                PickerMode::Folder,
            );
            ui.add_space(12.0);
            self.render_process_warning_if_needed(ui);

            ui.horizontal(|ui| {
                if secondary_button(ui, "Pull & Import").clicked() {
                    self.run_git_pull();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if cyan_cta_button(ui, "Push Session to Git  →", 190.0).clicked() {
                        self.run_git_push();
                    }
                });
            });
        });
    }

    fn render_preview_tab(&mut self, ui: &mut egui::Ui) {
        if let Some(err) = &self.preview_error {
            egui::Frame::none()
                .fill(with_alpha(DANGER, 18))
                .stroke(Stroke::new(1.0_f32, with_alpha(DANGER, 85)))
                .rounding(Rounding::same(8.0))
                .inner_margin(12.0)
                .show(ui, |ui| {
                    ui.label(RichText::new(err).color(DANGER));
                });
            return;
        }
        let Some(sess) = &self.preview_session else {
            ui.label(
                RichText::new("Select a session from the sidebar to preview its messages.")
                    .color(TEXT_SECONDARY),
            );
            return;
        };

        if !sess.artifacts.is_empty() {
            ui.horizontal_wrapped(|ui| {
                section_caps(ui, "Artifacts");
                for art in &sess.artifacts {
                    egui::Frame::none()
                        .fill(BG_SURFACE)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .rounding(Rounding::same(5.0))
                        .inner_margin(egui::Margin::symmetric(7.0, 2.0))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(&art.relative_path)
                                    .font(FontId::monospace(11.0))
                                    .color(ACCENT),
                            );
                        });
                }
            });
            ui.add_space(10.0);
        }

        for turn in &sess.turns {
            let (role_label, role_col, bg) = match turn.role {
                TurnRole::User => ("User", ACCENT, Color32::from_rgb(18, 28, 43)),
                TurnRole::Assistant => ("Assistant", agent_color(sess.source_agent), BG_CARD),
                TurnRole::System => ("System", WARNING, BG_INPUT),
            };

            egui::Frame::none()
                .fill(bg)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .rounding(Rounding::same(8.0))
                .inner_margin(egui::Margin::same(13.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (d, _) = ui.allocate_exact_size(Vec2::splat(7.0), Sense::hover());
                        ui.painter().circle_filled(d.center(), 3.3, role_col);
                        ui.label(
                            RichText::new(role_label)
                                .size(12.0)
                                .strong()
                                .color(role_col),
                        );
                        if turn.role == TurnRole::Assistant {
                            agent_tag(ui, sess.source_agent);
                        }
                        if let Some(ts) = turn.timestamp {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new(ts.format("%H:%M:%S").to_string())
                                            .size(11.0)
                                            .color(TEXT_MUTED),
                                    );
                                },
                            );
                        }
                    });

                    if !turn.text.trim().is_empty() {
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(turn.text.trim())
                                .size(13.0)
                                .color(TEXT_PRIMARY),
                        );
                    }

                    if !turn.tool_summaries.is_empty() {
                        ui.add_space(7.0);
                        egui::Frame::none()
                            .fill(BG_INPUT)
                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                            .rounding(Rounding::same(6.0))
                            .inner_margin(egui::Margin::symmetric(9.0, 6.0))
                            .show(ui, |ui| {
                                for t in &turn.tool_summaries {
                                    ui.label(
                                        RichText::new(format!("› {} — {}", t.tool_name, t.summary))
                                            .font(FontId::monospace(11.2))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_dir_falls_back_to_home_only_for_launcher_dirs() {
        let base = std::env::temp_dir();
        let root = base.ancestors().last().unwrap().to_path_buf();
        let home = base.join("home");
        let install = base.join("install");
        let project = base.join("project");

        let pick = |cwd: &Path| pick_work_dir(cwd.into(), Some(&install), Some(home.clone()));
        assert_eq!(pick(&root), home);
        assert_eq!(pick(&install), home);
        assert_eq!(pick(&project), project);
    }
}
