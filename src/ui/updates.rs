//! Banner that offers a new version and follows its installation.

use super::components::{cyan_cta_button, secondary_button};
use super::theme::{with_alpha, ACCENT, BORDER_DIVIDER, DANGER, TEXT_PRIMARY, TEXT_SECONDARY};
use crate::update::{self, InstallKind, Installer, Progress, Release, Restart};
use eframe::egui::{self, RichText, Stroke};
use std::sync::mpsc::{channel, Receiver, Sender};

#[derive(Default)]
enum State {
    /// Nothing to show: up to date, still checking, offline or dismissed.
    #[default]
    Hidden,
    Available,
    Working(Progress),
    /// New files are in place but the new version could not be opened.
    Installed,
    Failed(String),
}

enum Event {
    Found(Release),
    Progress(Progress),
    Finished(anyhow::Result<Restart>),
}

#[derive(Default)]
pub struct Updates {
    state: State,
    release: Option<Release>,
    events: Option<Receiver<Event>>,
}

enum Action {
    Install(Installer, InstallKind),
    OpenPage,
    Dismiss,
}

impl Updates {
    /// Failures stay silent: the app works offline and will check again next time.
    pub fn check_in_background(&mut self, ctx: &egui::Context) {
        if update::check_disabled() {
            return;
        }
        self.spawn(ctx, |send| {
            update::remove_old_downloads();
            if let Ok(Some(release)) = update::check() {
                send(Event::Found(release));
            }
        });
    }

    fn spawn(&mut self, ctx: &egui::Context, work: impl FnOnce(&dyn Fn(Event)) + Send + 'static) {
        let (tx, rx): (Sender<Event>, _) = channel();
        self.events = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            work(&|event| {
                let _ = tx.send(event);
                ctx.request_repaint();
            })
        });
    }

    fn receive(&mut self, ctx: &egui::Context) {
        while let Some(event) = self.events.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.state = match event {
                Event::Found(release) => {
                    self.release = Some(release);
                    State::Available
                }
                Event::Progress(p) => State::Working(p),
                // Runs here, between user actions, so closing never interrupts a migration.
                Event::Finished(Ok(plan)) => match update::restart(&plan) {
                    Ok(()) => {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        State::Working(Progress::Installing)
                    }
                    Err(_) if matches!(plan, Restart::Reopen(_)) => State::Installed,
                    Err(e) => State::Failed(format!("{e:#}")),
                },
                Event::Finished(Err(e)) => State::Failed(format!("{e:#}")),
            };
        }
    }

    pub fn show_banner(&mut self, ctx: &egui::Context) {
        self.receive(ctx);
        let Some(release) = &self.release else {
            return;
        };
        if matches!(self.state, State::Hidden) {
            return;
        }

        let kind = update::install_kind();
        let installer = release
            .installer
            .clone()
            .filter(|_| kind != InstallKind::Manual);
        let failed = matches!(self.state, State::Failed(_));
        let color = if failed { DANGER } else { ACCENT };
        let (headline, detail) = match &self.state {
            State::Hidden => return,
            State::Available => (
                format!("AgentCTX {} is available", release.version),
                match installer {
                    Some(_) => format!(
                        "You have {}. The app will close and open again by itself.",
                        update::CURRENT_VERSION
                    ),
                    None => format!("You have {}.", update::CURRENT_VERSION),
                },
            ),
            State::Working(Progress::Downloading(pct)) => (
                format!("Downloading AgentCTX {}", release.version),
                format!("{pct}%"),
            ),
            State::Working(Progress::Installing) => (
                format!("Installing AgentCTX {}", release.version),
                if kind == InstallKind::Deb {
                    "Your system may ask for your password.".into()
                } else {
                    "The app will open again in a moment.".into()
                },
            ),
            State::Installed => (
                format!("AgentCTX {} is installed", release.version),
                "Close the app and open it again to use it.".into(),
            ),
            State::Failed(e) => ("The update could not be installed".into(), e.clone()),
        };

        let mut action = None;
        egui::TopBottomPanel::top("update_banner")
            .frame(
                egui::Frame::none()
                    .fill(with_alpha(color, 28))
                    .stroke(Stroke::new(1.0_f32, BORDER_DIVIDER))
                    .inner_margin(egui::Margin::symmetric(18.0, 8.0)),
            )
            .show(ctx, |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.set_height(35.0);
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if matches!(self.state, State::Available | State::Failed(_)) {
                        let label = if failed { "Try again" } else { "Update now" };
                        if let Some(installer) = installer {
                            if cyan_cta_button(ui, label, 110.0).clicked() {
                                action = Some(Action::Install(installer, kind));
                            }
                            let page = if failed {
                                "Download manually"
                            } else {
                                "What's new"
                            };
                            if secondary_button(ui, page).clicked() {
                                action = Some(Action::OpenPage);
                            }
                        } else if cyan_cta_button(ui, "Open download page", 150.0).clicked() {
                            action = Some(Action::OpenPage);
                        }
                        if secondary_button(ui, "Later").clicked() {
                            action = Some(Action::Dismiss);
                        }
                    } else if matches!(self.state, State::Working(_)) {
                        ui.spinner();
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(headline)
                                .size(13.2)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.add(
                            egui::Label::new(
                                RichText::new(detail).size(12.2).color(TEXT_SECONDARY),
                            )
                            .truncate(),
                        );
                    });
                });
            });

        match action {
            Some(Action::Install(installer, kind)) => {
                self.state = State::Working(Progress::Downloading(0));
                self.spawn(ctx, move |send| {
                    let result = update::install(&installer, kind, |p| send(Event::Progress(p)));
                    send(Event::Finished(result));
                });
            }
            Some(Action::OpenPage) => {
                ctx.open_url(egui::OpenUrl::new_tab(update::RELEASES_PAGE));
            }
            Some(Action::Dismiss) => self.state = State::Hidden,
            None => {}
        }
    }
}
