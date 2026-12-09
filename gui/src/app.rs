use std::fs;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Align2, Button, Color32, Context, CornerRadius, CursorIcon, FontId, Frame, Id,
    Key, Label, Layout, Margin, Modifiers, Order, RichText, ScrollArea, Sense, Stroke, TextEdit,
    Ui, Vec2,
};
use ferry::{Phase, ProgressEvent, RecvSummary, SendSummary};

use crate::config::{self, Config};
use crate::failure::{Direction, Failure};
use crate::i18n::{fill, Lang, Strings};
use crate::job::{JobEvent, JobHandle, JobOutcome, JobPoll};
use crate::theme::{self, Palette};

const MAX_WIDTH: f32 = 780.0;
const DEFAULT_LISTEN: &str = "0.0.0.0:9000";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Send,
    Receive,
}

struct FileMeta {
    name: String,
    size: u64,
}

#[derive(Default)]
struct SendUi {
    file: Option<PathBuf>,
    meta: Option<FileMeta>,
    missing: bool,
    job: Option<JobHandle>,
    progress: Option<ProgressEvent>,
    summary: Option<SendSummary>,
    failure: Option<Failure>,
}

struct RecvUi {
    job: Option<JobHandle>,
    progress: Option<ProgressEvent>,
    summary: Option<RecvSummary>,
    failure: Option<Failure>,
    listen: String,
    dir: String,
    overwrite: bool,
    bound: Option<std::net::SocketAddr>,
}

enum ToastKind {
    CopiedAddr(String),
    OpenFolderError(String),
    ConfigSaveError(String),
    ConfigLoadError,
}

struct Toast {
    kind: ToastKind,
    until: Instant,
}

impl Toast {
    fn new(kind: ToastKind) -> Self {
        Self {
            kind,
            until: Instant::now() + Duration::from_secs(4),
        }
    }
}

pub struct FerryApp {
    cfg: Config,
    cfg_path: PathBuf,
    tab: Tab,
    send: SendUi,
    recv: RecvUi,
    toast: Option<Toast>,
    scroll_send: bool,
    scroll_recv: bool,
}

impl FerryApp {
    pub fn new(cc: &eframe::CreationContext<'_>, prefill: Option<PathBuf>) -> Self {
        theme::install(&cc.egui_ctx);
        let loaded = config::load();
        let mut app = Self {
            cfg: loaded.config,
            cfg_path: loaded.path,
            tab: Tab::Send,
            send: SendUi::default(),
            recv: RecvUi {
                job: None,
                progress: None,
                summary: None,
                failure: None,
                listen: DEFAULT_LISTEN.to_owned(),
                dir: String::new(),
                overwrite: false,
                bound: None,
            },
            toast: loaded.error.map(|_| Toast::new(ToastKind::ConfigLoadError)),
            scroll_send: false,
            scroll_recv: false,
        };
        app.recv.dir = app.cfg.recv_dir.display().to_string();
        theme::apply(&cc.egui_ctx, app.cfg.theme);
        if let Some(path) = prefill {
            app.set_file(path);
        }
        app
    }

    fn strings(&self) -> &'static Strings {
        self.cfg.language.strings()
    }

    fn palette(&self) -> Palette {
        self.cfg.theme.palette()
    }

    fn save_config(&mut self) {
        if let Err(err) = self.cfg.save() {
            self.toast = Some(Toast::new(ToastKind::ConfigSaveError(err.to_string())));
        }
    }

    fn toggle_theme(&mut self, ctx: &Context) {
        self.cfg.theme = self.cfg.theme.toggle();
        theme::apply(ctx, self.cfg.theme);
        self.save_config();
    }

    fn toggle_language(&mut self) {
        self.cfg.language = self.cfg.language.toggle();
        self.save_config();
    }

    fn set_file(&mut self, path: PathBuf) {
        if self.send.job.is_some() {
            return;
        }
        self.send.summary = None;
        self.send.failure = None;
        self.send.progress = None;
        let meta = fs::metadata(&path).ok();
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| path.display().to_string());
        match meta {
            Some(meta) if meta.is_file() => {
                self.send.missing = false;
                self.send.meta = Some(FileMeta {
                    name,
                    size: meta.len(),
                });
                self.send.file = Some(path);
            }
            _ => {
                self.send.missing = true;
                self.send.meta = None;
                self.send.file = Some(path);
            }
        }
    }

    fn choose_file(&mut self) {
        if self.send.job.is_some() {
            return;
        }
        let s = self.strings();
        let mut dialog = rfd::FileDialog::new().set_title(s.dialog_pick_file);
        if let Some(path) = &self.send.file {
            if let Some(parent) = path.parent() {
                dialog = dialog.set_directory(parent);
            }
        }
        if let Some(path) = dialog.pick_file() {
            self.set_file(path);
        }
    }

    fn choose_dir(&mut self) {
        let s = self.strings();
        let mut dialog = rfd::FileDialog::new().set_title(s.dialog_pick_dir);
        let current = PathBuf::from(self.recv.dir.trim());
        if current.is_dir() {
            dialog = dialog.set_directory(current);
        }
        if let Some(path) = dialog.pick_folder() {
            self.recv.dir = path.display().to_string();
            self.cfg.recv_dir = path;
            self.save_config();
        }
    }

    fn start_send(&mut self) {
        if self.send.job.is_some() {
            return;
        }
        let Some(path) = self.send.file.clone() else {
            self.send.failure = Some(Failure::file_missing());
            self.send.summary = None;
            return;
        };
        let ok = fs::metadata(&path)
            .map(|meta| meta.is_file())
            .unwrap_or(false);
        if !ok {
            self.send.missing = true;
            self.send.failure = Some(Failure::file_missing());
            self.send.summary = None;
            return;
        }
        let Some(addr) = normalize_addr(&self.cfg.send_addr, "127.0.0.1", 9000) else {
            self.send.failure = Some(Failure::invalid_addr(None));
            self.send.summary = None;
            return;
        };
        match JobHandle::spawn_send(&path, &addr, self.cfg.streams) {
            Ok(job) => {
                self.send.job = Some(job);
                self.send.progress = None;
                self.send.summary = None;
                self.send.failure = None;
                self.scroll_send = false;
            }
            Err(err) => {
                self.send.failure = Some(Failure::generic(err.to_string()));
                self.send.summary = None;
            }
        }
    }

    fn start_recv(&mut self) {
        if self.recv.job.is_some() {
            return;
        }
        let dir_text = self.recv.dir.trim();
        if dir_text.is_empty() {
            self.recv.failure = Some(Failure::dir_missing());
            self.recv.summary = None;
            return;
        }
        let dir = PathBuf::from(dir_text);
        if let Err(err) = fs::create_dir_all(&dir) {
            let err = anyhow::Error::new(err);
            self.recv.failure = Some(Failure::classify(&err, Direction::Recv));
            self.recv.summary = None;
            return;
        }
        let Some(listen) = normalize_addr(&self.recv.listen, "0.0.0.0", 9000) else {
            self.recv.failure = Some(Failure::invalid_addr(None));
            self.recv.summary = None;
            return;
        };
        match JobHandle::spawn_recv(&dir, &listen, self.recv.overwrite) {
            Ok(job) => {
                self.recv.job = Some(job);
                self.recv.progress = None;
                self.recv.summary = None;
                self.recv.failure = None;
                self.recv.bound = None;
                self.scroll_recv = false;
            }
            Err(err) => {
                self.recv.failure = Some(Failure::generic(err.to_string()));
                self.recv.summary = None;
            }
        }
    }

    fn poll_jobs(&mut self, ctx: &Context) {
        let mut repaint = false;

        if self.send.job.is_some() {
            if let Some(job) = self.send.job.as_ref() {
                match job.poll() {
                    JobPoll::Event(JobEvent::Progress(event)) => {
                        self.send.progress = Some(event);
                        repaint = true;
                    }
                    JobPoll::Event(JobEvent::Finished(result)) => {
                        self.send.job = None;
                        self.send.progress = None;
                        self.scroll_send = true;
                        match result {
                            Ok(JobOutcome::Send(summary)) => {
                                self.send.summary = Some(summary);
                                self.send.failure = None;
                            }
                            Ok(_) => {
                                self.send.failure = Some(Failure::job_disconnected());
                            }
                            Err(err) => {
                                self.send.failure = Some(Failure::classify(&err, Direction::Send));
                            }
                        }
                    }
                    JobPoll::Disconnected => {
                        self.send.job = None;
                        self.send.progress = None;
                        self.send.failure = Some(Failure::job_disconnected());
                        self.scroll_send = true;
                    }
                    JobPoll::Empty => {
                        repaint = true;
                    }
                }
            }
        }

        if self.recv.job.is_some() {
            if let Some(job) = self.recv.job.as_ref() {
                match job.poll() {
                    JobPoll::Event(JobEvent::Progress(event)) => {
                        if let Some(addr) = event.bound_addr {
                            self.recv.bound = Some(addr);
                        }
                        self.recv.progress = Some(event);
                        repaint = true;
                    }
                    JobPoll::Event(JobEvent::Finished(result)) => {
                        self.recv.job = None;
                        self.recv.progress = None;
                        self.recv.bound = None;
                        self.scroll_recv = true;
                        match result {
                            Ok(JobOutcome::Recv(summary)) => {
                                self.recv.summary = Some(summary);
                                self.recv.failure = None;
                            }
                            Ok(_) => {
                                self.recv.failure = Some(Failure::job_disconnected());
                            }
                            Err(err) => {
                                self.recv.failure = Some(Failure::classify(&err, Direction::Recv));
                            }
                        }
                    }
                    JobPoll::Disconnected => {
                        self.recv.job = None;
                        self.recv.progress = None;
                        self.recv.bound = None;
                        self.recv.failure = Some(Failure::job_disconnected());
                        self.scroll_recv = true;
                    }
                    JobPoll::Empty => {
                        repaint = true;
                    }
                }
            }
        }

        if repaint {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }

    fn shortcuts(&mut self, ctx: &Context) {
        let (send_tab, recv_tab, theme_key, lang_key, open_key, start_key) =
            ctx.input_mut(|input| {
                (
                    input.consume_key(Modifiers::CTRL, Key::Num1),
                    input.consume_key(Modifiers::CTRL, Key::Num2),
                    input.consume_key(Modifiers::CTRL, Key::T),
                    input.consume_key(Modifiers::CTRL, Key::L),
                    input.consume_key(Modifiers::CTRL, Key::O),
                    input.consume_key(Modifiers::CTRL, Key::Enter),
                )
            });
        if send_tab {
            self.tab = Tab::Send;
        }
        if recv_tab {
            self.tab = Tab::Receive;
        }
        if theme_key {
            self.toggle_theme(ctx);
        }
        if lang_key {
            self.toggle_language();
        }
        if open_key && self.tab == Tab::Send {
            self.choose_file();
        }
        if start_key {
            match self.tab {
                Tab::Send => self.start_send(),
                Tab::Receive => self.start_recv(),
            }
        }
    }

    fn handle_drops(&mut self, ctx: &Context) {
        if self.send.job.is_some() {
            return;
        }
        let dropped = ctx.input(|input| {
            input
                .raw
                .dropped_files
                .first()
                .map(|file| file.path().to_path_buf())
        });
        if let Some(path) = dropped {
            self.tab = Tab::Send;
            self.set_file(path);
        }
    }

    fn open_folder(&mut self, target: &Path) {
        let folder = target
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        if let Err(_err) = open::that_detached(&folder) {
            self.toast = Some(Toast::new(ToastKind::OpenFolderError(
                folder.display().to_string(),
            )));
        }
    }

    fn top_bar(&mut self, ui: &mut Ui) {
        let p = self.palette();
        let s = self.strings();
        egui::Panel::top("ferry-top")
            .show_separator_line(false)
            .frame(
                Frame::NONE
                    .fill(p.bg)
                    .inner_margin(Margin::symmetric(24, 12)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (logo_rect, _) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
                    ui.painter()
                        .rect_filled(logo_rect, CornerRadius::same(9), p.accent);
                    ui.painter().text(
                        logo_rect.center(),
                        Align2::CENTER_CENTER,
                        "f",
                        FontId::proportional(20.0),
                        p.on_accent,
                    );
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new("ferry").size(22.0).color(p.text));
                        ui.label(RichText::new(s.app_tagline).size(11.0).color(p.muted));
                    });
                    ui.add_space(28.0);
                    let mut tab = match self.tab {
                        Tab::Send => 0,
                        Tab::Receive => 1,
                    };
                    if segmented(ui, &mut tab, &[s.tab_send, s.tab_receive], 82.0, &p) {
                        self.tab = if tab == 0 { Tab::Send } else { Tab::Receive };
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let tooltip = if self.cfg.theme.is_dark() {
                            s.theme_to_light
                        } else {
                            s.theme_to_dark
                        };
                        if theme_button(ui, self.cfg.theme.is_dark(), tooltip, &p) {
                            self.toggle_theme(ui.ctx());
                        }
                        ui.add_space(4.0);
                        let mut lang = match self.cfg.language {
                            Lang::Zh => 0,
                            Lang::En => 1,
                        };
                        let lang_resp = lang_segmented(ui, &mut lang, &p);
                        if lang_resp.changed {
                            self.cfg.language = if lang == 0 { Lang::Zh } else { Lang::En };
                            self.save_config();
                        }
                        lang_resp.response.on_hover_text(s.language_tooltip);
                    });
                });
            });
    }

    fn footer(&mut self, ui: &mut Ui) {
        let p = self.palette();
        let s = self.strings();
        egui::Panel::bottom("ferry-footer")
            .show_separator_line(false)
            .frame(
                Frame::NONE
                    .fill(p.bg)
                    .inner_margin(Margin::symmetric(24, 8)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let path = self.cfg_path.display().to_string();
                    ui.add(
                        Label::new(
                            RichText::new(fill(s.config_footer, &[&path]))
                                .size(11.0)
                                .color(p.muted),
                        )
                        .truncate(),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(s.version_line).size(11.0).color(p.muted));
                    });
                });
            });
    }

    fn central(&mut self, ui: &mut Ui) {
        let p = self.palette();
        egui::CentralPanel::default()
            .frame(
                Frame::NONE
                    .fill(p.bg)
                    .inner_margin(Margin::symmetric(24, 18)),
            )
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        centered_column(ui, MAX_WIDTH, |ui| match self.tab {
                            Tab::Send => self.send_tab(ui),
                            Tab::Receive => self.recv_tab(ui),
                        });
                    });
            });
    }

    fn send_tab(&mut self, ui: &mut Ui) {
        let p = self.palette();
        let s = self.strings();
        ui.label(RichText::new(s.send_title).size(26.0).color(p.text));
        ui.add_space(2.0);
        ui.label(RichText::new(s.send_subtitle).size(14.0).color(p.muted));
        ui.add_space(18.0);

        let running = self.send.job.is_some();
        let mut pick = false;
        let mut start = false;
        let mut cancel = false;
        let mut addr_changed = false;
        let mut streams_changed = false;

        card(&p).show(ui, |ui| {
            if drop_zone(
                ui,
                &p,
                s,
                self.send.file.as_deref(),
                self.send.meta.as_ref(),
                running,
            ) {
                pick = true;
            }
            ui.add_space(18.0);
            ui.add_enabled_ui(!running, |ui| {
                ui.columns(2, |cols| {
                    cols[0].label(RichText::new(s.target_addr).size(12.5).color(p.muted));
                    let resp = cols[0].add(
                        TextEdit::singleline(&mut self.cfg.send_addr)
                            .hint_text(s.target_placeholder)
                            .desired_width(f32::INFINITY)
                            .margin(Margin::symmetric(12, 10)),
                    );
                    addr_changed = resp.changed();
                    cols[0].label(RichText::new(s.target_help).size(11.5).color(p.muted));

                    cols[1].label(RichText::new(s.streams_label).size(12.5).color(p.muted));
                    cols[1].horizontal(|ui| {
                        let resp = ui.add(
                            egui::Slider::new(&mut self.cfg.streams, 1..=32)
                                .show_value(false)
                                .trailing_fill(true),
                        );
                        streams_changed = resp.changed();
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!("{}{}", self.cfg.streams, s.streams_unit))
                                .size(14.0)
                                .color(p.accent_text),
                        );
                    });
                    cols[1].label(RichText::new(s.streams_help).size(11.5).color(p.muted));
                });
            });
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                if running {
                    if danger_button(ui, &p, s.cancel_send) {
                        cancel = true;
                    }
                    if self.send.job.as_ref().is_some_and(|job| job.stopping()) {
                        ui.label(RichText::new(s.cancelling).size(12.5).color(p.muted));
                    }
                } else if primary_button(ui, &p, s.start_send) {
                    start = true;
                }
            });
        });

        if addr_changed || streams_changed {
            self.save_config();
        }
        if pick {
            self.choose_file();
        }
        if cancel {
            if let Some(job) = self.send.job.as_mut() {
                job.cancel();
            }
        }
        if start {
            self.start_send();
        }

        if running || self.send.job.is_some() {
            ui.add_space(16.0);
            progress_card(ui, &p, s, self.send.progress.as_ref(), Direction::Send);
        } else if let Some(summary) = &self.send.summary {
            ui.add_space(16.0);
            send_result_card(ui, &p, s, summary);
        } else if let Some(failure) = &self.send.failure {
            ui.add_space(16.0);
            failure_card(ui, &p, s, failure);
        }
        if self.scroll_send {
            ui.scroll_to_cursor(Some(Align::Max));
            self.scroll_send = false;
        }
    }

    fn recv_tab(&mut self, ui: &mut Ui) {
        let p = self.palette();
        let s = self.strings();
        ui.label(RichText::new(s.recv_title).size(26.0).color(p.text));
        ui.add_space(2.0);
        ui.label(RichText::new(s.recv_subtitle).size(14.0).color(p.muted));
        ui.add_space(18.0);

        let running = self.recv.job.is_some();
        let mut pick_dir = false;
        let mut start = false;
        let mut stop = false;
        let mut listen_changed = false;
        let mut dir_changed = false;

        ui.columns(2, |cols| {
            card(&p).show(&mut cols[0], |ui| {
                ui.add_enabled_ui(!running, |ui| {
                    ui.label(RichText::new(s.listen_label).size(12.5).color(p.muted));
                    let resp = ui.add(
                        TextEdit::singleline(&mut self.recv.listen)
                            .hint_text(s.listen_placeholder)
                            .desired_width(f32::INFINITY)
                            .margin(Margin::symmetric(12, 10)),
                    );
                    listen_changed = resp.changed();
                    ui.label(RichText::new(s.listen_help).size(11.5).color(p.muted));

                    ui.add_space(12.0);
                    ui.label(RichText::new(s.save_to).size(12.5).color(p.muted));
                    ui.horizontal(|ui| {
                        let button_width = 108.0;
                        let field_width = (ui.available_width() - button_width - 8.0).max(70.0);
                        let resp = ui.add(
                            TextEdit::singleline(&mut self.recv.dir)
                                .desired_width(field_width)
                                .margin(Margin::symmetric(12, 10)),
                        );
                        dir_changed = resp.changed();
                        if secondary_button(ui, &p, s.choose_dir) {
                            pick_dir = true;
                        }
                    });

                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        toggle_switch(ui, &mut self.recv.overwrite, &p);
                        ui.label(RichText::new(s.overwrite_label).size(13.5).color(p.text));
                    });
                    ui.label(RichText::new(s.overwrite_help).size(11.5).color(p.muted));
                });

                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    if running {
                        if danger_button(ui, &p, s.stop_recv) {
                            stop = true;
                        }
                        if self.recv.job.as_ref().is_some_and(|job| job.stopping()) {
                            ui.label(RichText::new(s.stopping).size(12.5).color(p.muted));
                        }
                    } else if primary_button(ui, &p, s.start_recv) {
                        start = true;
                    }
                });
            });

            local_address_card(
                &mut cols[1],
                &p,
                s,
                &self.recv.listen,
                self.recv.bound,
                running,
                &mut self.toast,
            );
        });

        if listen_changed {
            self.recv.bound = None;
        }
        if dir_changed {
            let text = self.recv.dir.trim();
            if !text.is_empty() {
                self.cfg.recv_dir = PathBuf::from(text);
                self.save_config();
            }
        }
        if pick_dir {
            self.choose_dir();
        }
        if stop {
            if let Some(job) = self.recv.job.as_mut() {
                job.cancel();
            }
        }
        if start {
            self.start_recv();
        }

        if running || self.recv.job.is_some() {
            ui.add_space(16.0);
            progress_card(ui, &p, s, self.recv.progress.as_ref(), Direction::Recv);
        } else if self.recv.summary.is_some() {
            ui.add_space(16.0);
            let open_target = self.recv.summary.as_ref().and_then(|summary| {
                recv_result_card(ui, &p, s, summary).then(|| summary.target.clone())
            });
            if let Some(target) = open_target {
                self.open_folder(&target);
            }
        } else if let Some(failure) = &self.recv.failure {
            ui.add_space(16.0);
            failure_card(ui, &p, s, failure);
        }
        if self.scroll_recv {
            ui.scroll_to_cursor(Some(Align::Max));
            self.scroll_recv = false;
        }
    }

    fn show_toast(&mut self, ctx: &Context) {
        let Some(toast) = &self.toast else {
            return;
        };
        if Instant::now() >= toast.until {
            self.toast = None;
            return;
        }
        let p = self.palette();
        let s = self.strings();
        let text = match &toast.kind {
            ToastKind::CopiedAddr(addr) => fill(s.copied_addr, &[addr]),
            ToastKind::OpenFolderError(path) => fill(s.err_open_folder, &[path]),
            ToastKind::ConfigSaveError(err) => fill(s.err_config_save, &[err]),
            ToastKind::ConfigLoadError => s.err_config_load.to_owned(),
        };
        ctx.request_repaint_after(Duration::from_millis(200));
        egui::Area::new(Id::unique("ferry-toast"))
            .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -28.0))
            .order(Order::Foreground)
            .show(ctx, |ui| {
                Frame::NONE
                    .fill(p.card)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(10)
                    .inner_margin(Margin::symmetric(16, 10))
                    .show(ui, |ui| {
                        ui.label(RichText::new(text).size(13.0).color(p.text));
                    });
            });
    }

    fn drag_overlay(&mut self, ctx: &Context) {
        if self.send.job.is_some() {
            return;
        }
        let hovering = ctx.input(|input| !input.raw.hovered_files.is_empty());
        if !hovering {
            return;
        }
        let p = self.palette();
        let s = self.strings();
        let screen = ctx.viewport_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            Order::Foreground,
            Id::unique("ferry-drag-overlay"),
        ));
        painter.rect_filled(screen, 0.0, p.overlay);
        let card_rect = egui::Rect::from_center_size(screen.center(), Vec2::new(420.0, 160.0));
        painter.rect_filled(card_rect, CornerRadius::same(12), p.card);
        painter.rect_stroke(
            card_rect,
            CornerRadius::same(12),
            Stroke::new(1.5, p.accent),
            egui::StrokeKind::Inside,
        );
        painter.text(
            card_rect.center() + Vec2::new(0.0, -18.0),
            Align2::CENTER_CENTER,
            s.drag_overlay_title,
            FontId::proportional(22.0),
            p.text,
        );
        painter.text(
            card_rect.center() + Vec2::new(0.0, 22.0),
            Align2::CENTER_CENTER,
            s.drag_overlay_hint,
            FontId::proportional(14.0),
            p.muted,
        );
    }
}

impl eframe::App for FerryApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.shortcuts(&ctx);
        self.handle_drops(&ctx);
        self.poll_jobs(&ctx);
        self.top_bar(ui);
        self.footer(ui);
        self.central(ui);
        self.show_toast(&ctx);
        self.drag_overlay(&ctx);
    }
}

fn centered_column<R>(ui: &mut Ui, max_width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let available = ui.available_width();
    let width = available.min(max_width);
    let pad = ((available - width) * 0.5).max(0.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(pad);
        ui.allocate_ui_with_layout(Vec2::new(width, 0.0), Layout::top_down(Align::Min), |ui| {
            ui.set_width(width);
            add(ui)
        })
        .inner
    })
    .inner
}

fn card(p: &Palette) -> Frame {
    Frame::NONE
        .fill(p.card)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(10)
        .inner_margin(Margin::same(22))
}

fn drop_zone(
    ui: &mut Ui,
    p: &Palette,
    s: &Strings,
    file: Option<&Path>,
    meta: Option<&FileMeta>,
    running: bool,
) -> bool {
    let zone_top = ui.cursor().min;
    let zone_rect = egui::Rect::from_min_size(zone_top, Vec2::new(ui.available_width(), 129.0));
    let hovered = ui.rect_contains_pointer(zone_rect);
    let zone_fill = if hovered && !running {
        p.accent_soft
    } else {
        p.field
    };
    let stroke = if hovered && !running {
        Stroke::new(1.5, p.accent)
    } else {
        Stroke::new(1.0, p.border)
    };
    let inner = Frame::NONE
        .fill(zone_fill)
        .stroke(stroke)
        .corner_radius(10)
        .inner_margin(Margin::same(18))
        .show(ui, |ui| {
            ui.set_min_height(92.0);
            ui.vertical_centered(|ui| {
                let icon_color = if running { p.muted } else { p.accent };
                ui.label(RichText::new("↑").size(24.0).color(icon_color));
                ui.add_space(2.0);
                if let Some(name) = meta.map(|meta| meta.name.as_str()) {
                    ui.add(Label::new(RichText::new(name).size(17.0).color(p.text)).truncate());
                    ui.label(
                        RichText::new(fill(
                            s.file_size,
                            &[&ferry::stats::human_bytes(meta.map_or(0, |m| m.size))],
                        ))
                        .size(12.0)
                        .color(p.muted),
                    );
                } else if let Some(path) = file {
                    let name = path
                        .file_name()
                        .map(|name| name.to_string_lossy().to_string())
                        .unwrap_or_else(|| path.display().to_string());
                    ui.add(Label::new(RichText::new(name).size(17.0).color(p.text)).truncate());
                    ui.label(RichText::new(s.file_missing_hint).size(12.0).color(p.error));
                } else {
                    ui.label(RichText::new(s.drop_title).size(17.0).color(p.text));
                    let hint = if hovered && !running {
                        s.drop_hint_drag
                    } else {
                        s.drop_hint
                    };
                    ui.label(RichText::new(hint).size(12.5).color(p.muted));
                }
                if file.is_some() && !running {
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(s.drop_replace)
                            .size(11.5)
                            .color(p.accent_text),
                    );
                }
            });
        });
    let response = inner
        .response
        .interact(Sense::click())
        .on_hover_cursor(if running {
            CursorIcon::Default
        } else {
            CursorIcon::PointingHand
        });
    if running {
        false
    } else {
        response.clicked()
    }
}

fn primary_button(ui: &mut Ui, p: &Palette, text: &str) -> bool {
    ui.add(
        Button::new(RichText::new(text).size(15.0).color(p.on_accent))
            .fill(p.accent)
            .stroke(Stroke::NONE)
            .corner_radius(10)
            .min_size(Vec2::new(148.0, 42.0)),
    )
    .on_hover_cursor(CursorIcon::PointingHand)
    .clicked()
}

fn secondary_button(ui: &mut Ui, p: &Palette, text: &str) -> bool {
    ui.add(
        Button::new(RichText::new(text).size(13.0).color(p.text))
            .fill(p.field)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(9)
            .min_size(Vec2::new(108.0, 38.0)),
    )
    .on_hover_cursor(CursorIcon::PointingHand)
    .clicked()
}

fn danger_button(ui: &mut Ui, p: &Palette, text: &str) -> bool {
    ui.add(
        Button::new(RichText::new(text).size(14.0).color(p.error))
            .fill(p.error_soft)
            .stroke(Stroke::new(1.0, p.error))
            .corner_radius(10)
            .min_size(Vec2::new(108.0, 42.0)),
    )
    .on_hover_cursor(CursorIcon::PointingHand)
    .clicked()
}

struct SegmentResult {
    changed: bool,
    response: egui::Response,
}

fn segmented(ui: &mut Ui, selected: &mut usize, labels: &[&str], width: f32, p: &Palette) -> bool {
    let mut changed = false;
    Frame::NONE
        .fill(p.field)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(10)
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (index, label) in labels.iter().enumerate() {
                    let active = index == *selected;
                    let button = Button::new(RichText::new(*label).size(13.5).color(if active {
                        p.on_accent
                    } else {
                        p.muted
                    }))
                    .fill(if active {
                        p.accent
                    } else {
                        Color32::TRANSPARENT
                    })
                    .stroke(Stroke::NONE)
                    .corner_radius(7)
                    .min_size(Vec2::new(width, 30.0));
                    if ui
                        .add(button)
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                        && !active
                    {
                        *selected = index;
                        changed = true;
                    }
                }
            });
        });
    changed
}

fn lang_segmented(ui: &mut Ui, selected: &mut usize, p: &Palette) -> SegmentResult {
    let mut changed = false;
    let response = Frame::NONE
        .fill(p.field)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(9)
        .inner_margin(Margin::same(2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 1.0;
                for (index, label) in ["中", "EN"].iter().enumerate() {
                    let active = index == *selected;
                    let button = Button::new(RichText::new(*label).size(12.0).color(if active {
                        p.on_accent
                    } else {
                        p.muted
                    }))
                    .fill(if active {
                        p.accent
                    } else {
                        Color32::TRANSPARENT
                    })
                    .stroke(Stroke::NONE)
                    .corner_radius(7)
                    .min_size(Vec2::new(40.0, 28.0));
                    if ui
                        .add(button)
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                        && !active
                    {
                        *selected = index;
                        changed = true;
                    }
                }
            });
        })
        .response;
    SegmentResult { changed, response }
}

fn theme_button(ui: &mut Ui, dark: bool, tooltip: &str, p: &Palette) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
    let hovered = response.hovered();
    let bg = if hovered {
        p.accent_soft
    } else {
        Color32::TRANSPARENT
    };
    let fg = if hovered { p.accent_text } else { p.muted };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(9), bg);
    let center = rect.center();
    if dark {
        painter.circle_filled(center, 5.0, fg);
        for step in 0..8 {
            let angle = step as f32 * std::f32::consts::TAU / 8.0;
            let direction = Vec2::new(angle.cos(), angle.sin());
            painter.line_segment(
                [center + direction * 8.0, center + direction * 11.5],
                Stroke::new(1.6, fg),
            );
        }
    } else {
        painter.circle_filled(center, 6.2, fg);
        painter.circle_filled(
            center + Vec2::new(2.8, -1.6),
            5.2,
            if hovered { p.accent_soft } else { p.bg },
        );
    }
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tooltip)
        .clicked()
}

fn toggle_switch(ui: &mut Ui, value: &mut bool, p: &Palette) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(42.0, 24.0), Sense::click());
    if response.clicked() {
        *value = !*value;
    }
    let on = *value;
    let track = if on {
        p.accent
    } else if response.hovered() {
        p.border
    } else {
        p.track
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(12), track);
    let knob_x = if on {
        rect.right() - 12.0
    } else {
        rect.left() + 12.0
    };
    painter.circle_filled(
        egui::pos2(knob_x, rect.center().y),
        8.5,
        if on { p.on_accent } else { p.muted },
    );
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn progress_card(
    ui: &mut Ui,
    p: &Palette,
    s: &Strings,
    event: Option<&ProgressEvent>,
    direction: Direction,
) {
    let phase = event.map(|event| event.phase).unwrap_or(match direction {
        Direction::Send => Phase::Hashing,
        Direction::Recv => Phase::Listening,
    });
    let total = event.map_or(0, |event| event.total);
    let done = event.map_or(0, |event| event.done);
    let elapsed = event.map_or(Duration::ZERO, |event| event.elapsed);
    let fraction = if total == 0 {
        0.0
    } else {
        (done as f32 / total as f32).clamp(0.0, 1.0)
    };

    card(p).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(15.0).color(p.accent));
            ui.label(
                RichText::new(phase_label(s, phase, direction))
                    .size(15.0)
                    .color(p.text),
            );
            if let Some(name) = event.and_then(|event| event.file_name.as_deref()) {
                ui.label(RichText::new(name).size(12.5).color(p.muted));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if total > 0 {
                    ui.label(
                        RichText::new(format!("{:.1}%", fraction * 100.0))
                            .size(14.0)
                            .color(p.accent_text),
                    );
                }
            });
        });
        if total > 0 {
            ui.add_space(12.0);
            progress_bar(ui, fraction, p);
            ui.add_space(8.0);
            let done_text = ferry::stats::human_bytes(done);
            let total_text = ferry::stats::human_bytes(total);
            let speed = ferry::stats::throughput(done, elapsed);
            let line = if done == 0 || elapsed.is_zero() {
                fill(s.progress_line_short, &[&done_text, &total_text])
            } else {
                let eta = remaining(done, total, elapsed);
                let remaining_text = fill(s.remaining, &[&eta]);
                fill(
                    s.progress_line,
                    &[&done_text, &total_text, &speed, &remaining_text],
                )
            };
            ui.label(RichText::new(line).size(12.0).color(p.muted));
        } else if direction == Direction::Recv {
            ui.add_space(8.0);
            ui.label(RichText::new(s.waiting_sender).size(12.5).color(p.muted));
        }
    });
}

fn phase_label(s: &Strings, phase: Phase, direction: Direction) -> &'static str {
    match phase {
        Phase::Hashing => s.phase_hashing,
        Phase::Connecting => s.phase_connecting,
        Phase::Listening => s.phase_listening,
        Phase::Transferring => s.phase_transferring,
        Phase::Verifying => s.phase_verifying,
        Phase::Finalizing => match direction {
            Direction::Send => s.phase_finalizing_send,
            Direction::Recv => s.phase_finalizing_recv,
        },
    }
}

fn progress_bar(ui: &mut Ui, fraction: f32, p: &Palette) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 10.0), Sense::hover());
    let radius = CornerRadius::same(5);
    ui.painter().rect_filled(rect, radius, p.track);
    let filled = (rect.width() * fraction.clamp(0.0, 1.0)).clamp(0.0, rect.width());
    if filled > 0.0 {
        let fill_rect = egui::Rect::from_min_size(rect.min, Vec2::new(filled, rect.height()));
        ui.painter().rect_filled(fill_rect, radius, p.accent);
    }
}

fn remaining(done: u64, total: u64, elapsed: Duration) -> String {
    if done == 0 || total == 0 || done >= total {
        return "--".to_owned();
    }
    let seconds = elapsed.as_secs_f64() * (total - done) as f64 / done as f64;
    format_duration(seconds)
}

fn format_duration(seconds: f64) -> String {
    if !seconds.is_finite() || seconds < 0.0 {
        return "--".to_owned();
    }
    if seconds < 60.0 {
        format!("{seconds:.0}s")
    } else if seconds < 3600.0 {
        let minutes = (seconds / 60.0).floor() as u64;
        let secs = (seconds % 60.0).floor() as u64;
        format!("{minutes}m {secs:02}s")
    } else {
        let hours = (seconds / 3600.0).floor() as u64;
        let minutes = ((seconds % 3600.0) / 60.0).floor() as u64;
        format!("{hours}h {minutes:02}m")
    }
}

fn send_result_card(ui: &mut Ui, p: &Palette, s: &Strings, summary: &SendSummary) {
    Frame::NONE
        .fill(p.success_soft)
        .stroke(Stroke::new(1.0, p.success))
        .corner_radius(10)
        .inner_margin(Margin::same(22))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                success_badge(ui, p);
                ui.label(RichText::new(s.send_done_title).size(18.0).color(p.success));
            });
            ui.add_space(6.0);
            ui.label(RichText::new(&summary.file_name).size(15.0).color(p.text));
            ui.add_space(12.0);
            stats_grid(
                ui,
                p,
                &[
                    (s.bytes_label, ferry::stats::human_bytes(summary.bytes)),
                    (s.elapsed, format!("{:.2} s", summary.elapsed.as_secs_f64())),
                    (
                        s.total_elapsed,
                        format!("{:.2} s", summary.total_elapsed.as_secs_f64()),
                    ),
                    (
                        s.avg_speed,
                        ferry::stats::throughput(summary.bytes, summary.elapsed),
                    ),
                ],
            );
            ui.add_space(12.0);
            sha_block(ui, p, s, &summary.sha256);
            ui.add_space(12.0);
            if summary.receiver_verified {
                verified_badge(ui, s.sha_verified_receiver, p.success, p.success_soft);
            } else {
                verified_badge(ui, s.sha_unconfirmed, p.warning, p.success_soft);
                ui.add_space(4.0);
                ui.label(
                    RichText::new(s.sha_unconfirmed_help)
                        .size(11.5)
                        .color(p.muted),
                );
            }
        });
}

fn recv_result_card(ui: &mut Ui, p: &Palette, s: &Strings, summary: &RecvSummary) -> bool {
    let mut open = false;
    Frame::NONE
        .fill(p.success_soft)
        .stroke(Stroke::new(1.0, p.success))
        .corner_radius(10)
        .inner_margin(Margin::same(22))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                success_badge(ui, p);
                ui.label(RichText::new(s.recv_done_title).size(18.0).color(p.success));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if secondary_button(ui, p, s.open_folder) {
                        open = true;
                    }
                });
            });
            ui.add_space(6.0);
            ui.label(RichText::new(&summary.file_name).size(15.0).color(p.text));
            ui.add_space(12.0);
            stats_grid(
                ui,
                p,
                &[
                    (s.path_label, summary.target.display().to_string()),
                    (s.bytes_label, ferry::stats::human_bytes(summary.bytes)),
                    (
                        s.total_elapsed,
                        format!("{:.2} s", summary.total_elapsed.as_secs_f64()),
                    ),
                    (
                        s.avg_speed,
                        ferry::stats::throughput(summary.bytes, summary.elapsed),
                    ),
                ],
            );
            ui.add_space(12.0);
            sha_block(ui, p, s, &summary.sha256);
            ui.add_space(12.0);
            verified_badge(ui, s.sha_verified, p.success, p.success_soft);
        });
    open
}

fn success_badge(ui: &mut Ui, p: &Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 11.0, p.success);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        "✓",
        FontId::proportional(13.0),
        p.on_accent,
    );
}

fn verified_badge(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) {
    Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(1.0, fg))
        .corner_radius(7)
        .inner_margin(Margin::symmetric(10, 5))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(12.0).color(fg));
        });
}

fn sha_block(ui: &mut Ui, p: &Palette, s: &Strings, sha: &[u8; 32]) {
    ui.label(RichText::new(s.sha_label).size(11.0).color(p.muted));
    ui.add(
        Label::new(
            RichText::new(ferry::stats::hex32(sha))
                .monospace()
                .size(12.0)
                .color(p.text),
        )
        .selectable(true),
    );
}

fn stats_grid(ui: &mut Ui, p: &Palette, rows: &[(&str, String)]) {
    egui::Grid::new("ferry-stats")
        .num_columns(2)
        .spacing([22.0, 6.0])
        .show(ui, |ui| {
            for (label, value) in rows {
                ui.label(RichText::new(*label).size(11.5).color(p.muted));
                ui.add(
                    Label::new(RichText::new(value).size(12.5).color(p.text))
                        .selectable(true)
                        .truncate(),
                );
                ui.end_row();
            }
        });
}

fn failure_card(ui: &mut Ui, p: &Palette, s: &Strings, failure: &Failure) {
    let view = failure.view(s);
    let color = if view.cancelled { p.warning } else { p.error };
    let background = if view.cancelled {
        p.field
    } else {
        p.error_soft
    };
    Frame::NONE
        .fill(background)
        .stroke(Stroke::new(1.0, color))
        .corner_radius(10)
        .inner_margin(Margin::same(22))
        .show(ui, |ui| {
            ui.label(RichText::new(view.title).size(17.0).color(color));
            ui.add_space(4.0);
            ui.label(RichText::new(view.message).size(13.5).color(p.text));
            if let Some(detail) = view.detail {
                ui.add_space(8.0);
                ui.label(RichText::new(detail).size(11.0).color(p.muted));
            }
        });
}

fn local_address_card(
    ui: &mut Ui,
    p: &Palette,
    s: &Strings,
    listen: &str,
    bound: Option<std::net::SocketAddr>,
    running: bool,
    toast: &mut Option<Toast>,
) {
    let (addresses, auto_port) = local_addresses(listen, bound);
    card(p).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(s.local_addrs_title).size(14.0).color(p.text));
            if running {
                if let Some(addr) = bound {
                    pill(
                        ui,
                        &fill(s.listening_at, &[&addr.to_string()]),
                        p.accent_text,
                        p.accent_soft,
                    );
                }
            }
        });
        ui.label(RichText::new(s.local_addrs_help).size(11.5).color(p.muted));
        if auto_port {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                pill(ui, s.auto_port, p.muted, p.field);
                ui.label(RichText::new(s.port_hint).size(11.5).color(p.muted));
            });
        }
        if !addresses.is_empty() {
            ui.add_space(10.0);
            for addr in &addresses {
                Frame::NONE
                    .fill(p.field)
                    .corner_radius(8)
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(addr).monospace().size(12.5).color(p.text));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if small_button(ui, p, s.copy) {
                                    toast.replace(Toast::new(ToastKind::CopiedAddr(addr.clone())));
                                    ui.ctx().copy_text(addr.clone());
                                }
                            });
                        });
                    });
                ui.add_space(6.0);
            }
        }
    });
}

fn local_addresses(listen: &str, bound: Option<std::net::SocketAddr>) -> (Vec<String>, bool) {
    let Some(normalized) = normalize_addr(listen, "0.0.0.0", 9000) else {
        return (Vec::new(), false);
    };
    let Some((host, port)) = split_host_port(&normalized) else {
        return (Vec::new(), false);
    };
    let port = bound
        .map(|addr| addr.port())
        .or(port.filter(|port| *port != 0));
    let Some(port) = port else {
        return (Vec::new(), true);
    };
    let host_ip = host.parse::<IpAddr>().ok();
    let wildcard = host_ip.is_some_and(|ip| ip.is_unspecified());
    let mut addresses = Vec::new();
    if wildcard {
        if let Ok(interfaces) = if_addrs::get_if_addrs() {
            for interface in interfaces {
                if interface.is_loopback() {
                    continue;
                }
                if let IpAddr::V4(ip) = interface.ip() {
                    addresses.push(format!("{ip}:{port}"));
                }
            }
        }
        addresses.sort();
        addresses.dedup();
        if addresses.len() > 5 {
            addresses.truncate(5);
        }
        addresses.push(format!("127.0.0.1:{port}"));
    } else if let Some(ip) = host_ip {
        if ip.is_loopback() {
            addresses.push(format!("127.0.0.1:{port}"));
        } else {
            addresses.push(format!("{host}:{port}"));
        }
    } else {
        addresses.push(format!("{host}:{port}"));
    }
    (addresses, false)
}

fn pill(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) {
    Frame::NONE
        .fill(bg)
        .corner_radius(7)
        .inner_margin(Margin::symmetric(9, 4))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.5).color(fg));
        });
}

fn small_button(ui: &mut Ui, p: &Palette, text: &str) -> bool {
    ui.add(
        Button::new(RichText::new(text).size(11.5).color(p.text))
            .fill(p.card)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(7)
            .min_size(Vec2::new(52.0, 26.0)),
    )
    .on_hover_cursor(CursorIcon::PointingHand)
    .clicked()
}

fn normalize_addr(input: &str, default_host: &str, default_port: u16) -> Option<String> {
    let text = input.trim();
    if text.is_empty() {
        return None;
    }
    if let Some(port) = text.strip_prefix(':') {
        let port = parse_port(port)?;
        return Some(format!("{default_host}:{port}"));
    }
    if text.chars().all(|ch| ch.is_ascii_digit()) {
        let port = parse_port(text)?;
        return Some(format!("{default_host}:{port}"));
    }
    if let Some((host, port)) = split_host_port(text) {
        let port = port.unwrap_or(default_port);
        let host = if host.is_empty() {
            default_host.to_owned()
        } else {
            host.to_owned()
        };
        return Some(format!("{host}:{port}"));
    }
    None
}

fn split_host_port(text: &str) -> Option<(&str, Option<u16>)> {
    if let Some(rest) = text.strip_prefix('[') {
        let end = rest.find(']')?;
        let host = &text[..end + 2];
        let after = &rest[end + 1..];
        if after.is_empty() {
            return Some((host, None));
        }
        let port = parse_port(after.strip_prefix(':')?)?;
        return Some((host, Some(port)));
    }
    match text.rsplit_once(':') {
        Some((host, port)) => {
            if port.contains(':') {
                return None;
            }
            let port = parse_port(port)?;
            Some((host, Some(port)))
        }
        None => Some((text, None)),
    }
}

fn parse_port(text: &str) -> Option<u16> {
    text.parse::<u16>().ok()
}
