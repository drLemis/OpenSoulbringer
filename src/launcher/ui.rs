//! Optional `eframe`/`egui` launcher GUI (`--features launcher`).
//!
//! The UI is a thin layer over `opensoulbringer::config` and
//! `opensoulbringer::launcher`. It never loads game assets, writes to the
//! original install, or launches the engine in `--print-command` mode.
//! Screenshots are captured with `egui::Context::request_screenshot` through
//! the glow backend framebuffer and written with the existing `png` crate.

use std::fs;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};

use eframe::egui::{self, Color32, RichText};

use super::args::{LauncherArgs, Tab};
use super::{add_recent_root, select_profile};
use crate::config::{
    CliOverrides, Config, ConfigEnv, DEFAULT_PROFILE, EffectiveSettings, LoadedConfig, OptionMeta,
    ResolveRequest, ResolvedConfigPath, SaveOptions, ValidationReport, option_blocks_parity,
    parity_badge, resolve_config_path, validate_root,
};

#[path = "ui_pages.rs"]
mod pages;

pub(super) const ACCENT: Color32 = Color32::from_rgb(92, 162, 246);
pub(super) const GOOD: Color32 = Color32::from_rgb(98, 202, 138);
pub(super) const WARN: Color32 = Color32::from_rgb(242, 186, 96);
pub(super) const BAD: Color32 = Color32::from_rgb(240, 116, 116);
pub(super) const MUTED: Color32 = Color32::from_rgb(150, 158, 170);

/// Fixed width of the left navigation sidebar. Wide enough that the brand
/// title, config source labels, parity lines, and footer note stay on one line.
const SIDEBAR_WIDTH: f32 = 216.0;

/// Run the launcher GUI. Returns the process exit code.
pub fn run(args: LauncherArgs) -> i32 {
    let env = ConfigEnv::from_process();
    let resolved_path = match resolve_config_path(args.config.as_deref(), args.portable, &env) {
        Ok(path) => path,
        Err(error) => {
            eprintln!("error: {error}");
            return 2;
        }
    };
    if resolved_path.source.is_explicit() && !resolved_path.path.exists() {
        eprintln!(
            "error: config file does not exist: {}",
            resolved_path.path.display()
        );
        return 2;
    }
    if args.screenshot_exit && args.screenshot_dir.is_none() {
        eprintln!("error: --screenshot-exit requires --screenshot-dir <DIR>");
        return 2;
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("OpenSoulbringer Launcher")
            .with_inner_size([1140.0, 820.0])
            .with_min_inner_size([960.0, 700.0]),
        ..Default::default()
    };
    let app_args = args.clone();
    let result = eframe::run_native(
        "OpenSoulbringer Launcher",
        options,
        Box::new(move |cc| {
            let app = LauncherApp::new(cc, app_args.clone(), env.clone(), resolved_path.clone());
            Ok(Box::new(app))
        }),
    );
    match result {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("error: launcher GUI failed: {error}");
            1
        }
    }
}

#[derive(Clone)]
struct WizardState {
    step: usize,
    path_text: String,
    report: Option<ValidationReport>,
    error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CapturePhase {
    Wait(u32),
    Waiting,
    Done,
}

struct ScreenshotRunner {
    dir: PathBuf,
    tabs: Vec<Tab>,
    index: usize,
    phase: CapturePhase,
    exit_after: bool,
    rx: Option<Receiver<Arc<egui::ColorImage>>>,
    saved: Vec<PathBuf>,
}

struct LauncherApp {
    args: LauncherArgs,
    env: ConfigEnv,
    config_path: ResolvedConfigPath,
    config: Config,
    config_exists: bool,
    load_error: Option<String>,
    read_only: bool,
    warnings: Vec<String>,
    migration_backup_needed: bool,
    found_schema_version: Option<u32>,
    missing_schema_version: bool,
    profile: String,
    effective: EffectiveSettings,
    validation: ValidationReport,
    tab: Tab,
    status_message: String,
    status_is_error: bool,
    root_buffer: String,
    root_error: Option<String>,
    pending_report: Option<ValidationReport>,
    save_dir_buffer: String,
    new_profile_name: String,
    profile_message: String,
    confirm_reset_all: bool,
    clear_recents_on_reset: bool,
    wizard: Option<WizardState>,
    last_title: Option<String>,
    screenshot: Option<ScreenshotRunner>,
    launched_pid: Option<u32>,
}

impl LauncherApp {
    fn new(
        cc: &eframe::CreationContext<'_>,
        args: LauncherArgs,
        env: ConfigEnv,
        config_path: ResolvedConfigPath,
    ) -> Self {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = Color32::from_rgb(25, 28, 35);
        visuals.window_fill = Color32::from_rgb(31, 35, 44);
        visuals.extreme_bg_color = Color32::from_rgb(18, 21, 27);
        visuals.selection.bg_fill = Color32::from_rgb(49, 104, 184);
        cc.egui_ctx.set_visuals(visuals);

        let loaded_result = Config::load_file(&config_path.path);
        let (loaded, read_only, load_error) = match loaded_result {
            Ok(loaded) => (loaded, false, None),
            Err(error) => (LoadedConfig::missing(), true, Some(error.to_string())),
        };
        let config_exists = loaded.exists;
        let config = loaded.config.clone();
        let warnings = loaded.warnings.clone();
        let migration_backup_needed = loaded.needs_rewrite && loaded.exists;
        let found_schema_version = loaded.found_schema_version;
        let missing_schema_version = loaded.missing_schema_version;
        let mut profile = args
            .profile
            .clone()
            .unwrap_or_else(|| config.profile.clone());
        let mut profile_error = None;
        if crate::config::validate_profile_name(&profile).is_err() {
            profile_error = Some(format!("invalid profile '{profile}'; using 'default'"));
            profile = DEFAULT_PROFILE.to_owned();
        }
        if profile != DEFAULT_PROFILE && !config.profiles.contains_key(&profile) {
            profile_error = Some(format!(
                "unknown profile '{profile}'; using '{}'",
                config.profile
            ));
            profile = if config.profile == DEFAULT_PROFILE
                || config.profiles.contains_key(&config.profile)
            {
                config.profile.clone()
            } else {
                DEFAULT_PROFILE.to_owned()
            };
        }
        let effective = config.effective_for_profile(&profile).unwrap_or_else(|_| {
            config
                .effective_for_profile(DEFAULT_PROFILE)
                .unwrap_or_else(|_| {
                    Config::default()
                        .effective_for_profile(DEFAULT_PROFILE)
                        .expect("default config is valid")
                })
        });
        let validation = validate_effective_root(&effective);
        let needs_wizard = !read_only
            && (!config_exists
                || effective.data.root.as_os_str().is_empty()
                || !validation.is_valid());
        let wizard = if needs_wizard {
            let initial_path = if !effective.data.root.as_os_str().is_empty() {
                effective.data.root.to_string_lossy().into_owned()
            } else {
                env.game_dir
                    .as_ref()
                    .map(|path| path.to_string_lossy().into_owned())
                    .unwrap_or_default()
            };
            let report = if initial_path.trim().is_empty() {
                None
            } else {
                Some(validate_root(Path::new(&initial_path)))
            };
            Some(WizardState {
                step: 0,
                path_text: initial_path,
                report,
                error: None,
            })
        } else {
            None
        };
        let initial_tab = args.tab.unwrap_or_default();
        let screenshot = args.screenshot_dir.clone().map(|dir| {
            let tabs = match args.tab {
                Some(tab) => vec![tab],
                None => Tab::ALL.to_vec(),
            };
            ScreenshotRunner {
                dir,
                tabs,
                index: 0,
                phase: CapturePhase::Wait(8),
                exit_after: args.screenshot_exit,
                rx: None,
                saved: Vec::new(),
            }
        });
        let mut status_message = if read_only {
            "Config error: read-only".to_owned()
        } else if let Some(error) = profile_error {
            error
        } else if !warnings.is_empty() {
            warnings.join("; ")
        } else if config_exists {
            "Ready".to_owned()
        } else {
            "New config (defaults)".to_owned()
        };
        let mut status_is_error = read_only
            || status_message.starts_with("unknown profile")
            || status_message.starts_with("invalid profile");
        if !status_is_error && !warnings.is_empty() {
            status_message = "Ready — config update pending".to_owned();
            status_is_error = false;
        }
        let root_buffer = effective.data.root.to_string_lossy().into_owned();
        let save_dir_buffer = effective.save.dir.to_string_lossy().into_owned();
        Self {
            args,
            env,
            config_path,
            config,
            config_exists,
            load_error,
            read_only,
            warnings,
            migration_backup_needed,
            found_schema_version,
            missing_schema_version,
            profile,
            effective,
            validation,
            tab: initial_tab,
            status_message,
            status_is_error,
            root_buffer,
            root_error: None,
            pending_report: None,
            save_dir_buffer,
            new_profile_name: String::new(),
            profile_message: String::new(),
            confirm_reset_all: false,
            clear_recents_on_reset: false,
            wizard,
            last_title: None,
            screenshot,
            launched_pid: None,
        }
    }

    fn set_ok(&mut self, message: impl Into<String>) {
        self.status_message = message.into();
        self.status_is_error = false;
    }

    fn set_error(&mut self, message: impl Into<String>) {
        self.status_message = message.into();
        self.status_is_error = true;
    }

    fn sync_buffers_from_effective(&mut self) {
        self.root_buffer = self.effective.data.root.to_string_lossy().into_owned();
        self.save_dir_buffer = self.effective.save.dir.to_string_lossy().into_owned();
        self.root_error = None;
        self.pending_report = None;
    }

    fn refresh_effective(&mut self) {
        match self.config.effective_for_profile(&self.profile) {
            Ok(effective) => {
                self.effective = effective;
                self.validation = validate_effective_root(&self.effective);
            }
            Err(error) => {
                self.set_error(error.to_string());
            }
        }
    }

    fn save_config(&mut self, ok_message: impl Into<String>) -> bool {
        if self.read_only {
            self.set_error("config is read-only; changes were not saved");
            return false;
        }
        let result = if self.migration_backup_needed {
            let loaded = LoadedConfig {
                config: self.config.clone(),
                exists: true,
                found_schema_version: self.found_schema_version,
                missing_schema_version: self.missing_schema_version,
                migrated_from: None,
                needs_rewrite: true,
                warnings: Vec::new(),
            };
            loaded.save_migrated(&self.config_path.path)
        } else {
            self.config
                .save_file(&self.config_path.path, &SaveOptions::default())
        };
        match result {
            Ok(_) => {
                self.config_exists = true;
                self.migration_backup_needed = false;
                self.warnings.clear();
                self.set_ok(ok_message);
                true
            }
            Err(error) => {
                self.set_error(format!("Save failed: {error}"));
                false
            }
        }
    }

    fn after_edit(&mut self, before: EffectiveSettings) {
        if self.read_only || self.effective == before {
            return;
        }
        if let Err(error) = self.effective.validate_with_source("edited settings") {
            self.effective = before;
            self.set_error(error.to_string());
            return;
        }
        let edited = self.effective.clone();
        match self
            .config
            .commit_effective_changes(&self.profile, &before, &edited)
        {
            Ok(()) => {
                if self.save_config("Saved") {
                    self.validation = validate_effective_root(&self.effective);
                } else {
                    self.effective = before;
                }
            }
            Err(error) => {
                self.effective = before;
                self.set_error(error.to_string());
            }
        }
    }

    fn select_profile(&mut self, name: &str) {
        if name == self.profile {
            return;
        }
        match select_profile(&mut self.config, name) {
            Ok(()) => {
                self.profile = name.to_owned();
                self.refresh_effective();
                self.sync_buffers_from_effective();
                self.save_config(format!("Profile: {name}"));
            }
            Err(error) => self.set_error(error.to_string()),
        }
    }

    fn apply_root_candidate(&mut self, path: &Path) {
        if self.read_only {
            self.set_error("config is read-only; changes were not saved");
            return;
        }
        let report = validate_root(path);
        if !report.is_valid() {
            let lines = report.blocking_lines();
            self.root_error = Some(if lines.is_empty() {
                format!("Not saved: {}", report.input.display())
            } else {
                format!("Not saved: {}", lines.join("; "))
            });
            self.pending_report = Some(report);
            return;
        }
        let game_root = match report.game_root() {
            Some(root) => root.to_path_buf(),
            None => {
                self.root_error = Some("Not saved: root could not be resolved".to_owned());
                self.pending_report = Some(report);
                return;
            }
        };
        let before = self.effective.clone();
        let mut edited = self.effective.clone();
        edited.data.root = game_root.clone();
        if let Err(error) = self
            .config
            .commit_effective_changes(&self.profile, &before, &edited)
        {
            self.set_error(error.to_string());
            return;
        }
        if let Err(error) = add_recent_root(&mut self.config, &game_root) {
            self.set_error(error.to_string());
            self.config = self.config.clone();
            return;
        }
        self.effective = edited;
        self.validation = report;
        self.pending_report = None;
        self.root_error = None;
        self.root_buffer = game_root.to_string_lossy().into_owned();
        self.save_config("Saved game folder");
    }

    fn finish_wizard(&mut self) {
        let Some(wizard) = self.wizard.clone() else {
            return;
        };
        let report = validate_root(Path::new(&wizard.path_text));
        if !report.is_valid() {
            self.wizard = Some(WizardState {
                step: 2,
                path_text: wizard.path_text,
                report: Some(report),
                error: Some("Required checks fail; fix the folder first.".to_owned()),
            });
            return;
        }
        let Some(game_root) = report.game_root().map(Path::to_path_buf) else {
            return;
        };
        let before = self.effective.clone();
        let mut edited = self.effective.clone();
        edited.profile = DEFAULT_PROFILE.to_owned();
        edited.data.root = game_root.clone();
        self.config.profile = DEFAULT_PROFILE.to_owned();
        self.profile = DEFAULT_PROFILE.to_owned();
        if let Err(error) = self
            .config
            .commit_effective_changes(DEFAULT_PROFILE, &before, &edited)
        {
            self.set_error(error.to_string());
            return;
        }
        self.config.data.root = game_root.clone();
        if let Err(error) = add_recent_root(&mut self.config, &game_root) {
            self.set_error(error.to_string());
            return;
        }
        self.effective = edited;
        self.validation = report;
        self.wizard = None;
        self.tab = Tab::Play;
        self.sync_buffers_from_effective();
        self.save_config("Setup complete");
    }

    fn spawn_engine(&mut self) {
        if self.read_only || !self.validation.is_valid() {
            return;
        }
        if !self.save_config("Saved") {
            return;
        }
        let cli = CliOverrides {
            config: Some(self.config_path.path.clone()),
            profile: Some(self.profile.clone()),
            data_root: self.validation.game_root().map(Path::to_path_buf),
            ..CliOverrides::default()
        };
        let request = ResolveRequest {
            cli,
            env: self.env.clone(),
        };
        match super::prepare_launch(&request, self.args.engine.as_deref(), true) {
            Ok(plan) => match plan.spawn() {
                Ok(child) => {
                    let pid = child.id();
                    self.launched_pid = Some(pid);
                    self.set_ok(format!("Launched engine (PID {pid})"));
                }
                Err(error) => self.set_error(error.to_string()),
            },
            Err(error) => self.set_error(error.to_string()),
        }
    }

    fn preview_command(&self) -> Option<String> {
        if !self.validation.is_valid() {
            return None;
        }
        let game_root = self.validation.game_root()?.to_path_buf();
        let program = super::resolve_engine_program(self.args.engine.as_deref(), &self.env).ok()?;
        let command = super::build_engine_command(
            &program,
            &self.config_path.path,
            &game_root,
            &self.profile,
        );
        Some(command.display_line())
    }

    fn drive_screenshot(&mut self, ctx: &egui::Context) {
        if self.screenshot.is_none() {
            return;
        }
        let mut next_tab: Option<Tab> = None;
        let mut close = false;
        let mut status_err: Option<String> = None;
        {
            let Some(runner) = self.screenshot.as_mut() else {
                return;
            };
            if runner.phase == CapturePhase::Done {
                return;
            }
            ctx.request_repaint();
            match runner.phase {
                CapturePhase::Wait(frames) => {
                    if frames > 0 {
                        runner.phase = CapturePhase::Wait(frames - 1);
                    } else {
                        let (tx, rx) = mpsc::channel();
                        runner.rx = Some(rx);
                        ctx.request_screenshot(move |image| {
                            let _ = tx.send(image);
                        });
                        runner.phase = CapturePhase::Waiting;
                    }
                }
                CapturePhase::Waiting => {
                    let received = runner.rx.as_ref().and_then(|rx| rx.try_recv().ok());
                    if let Some(image) = received {
                        let tab = runner.tabs[runner.index];
                        let index = runner.index;
                        match save_tab_png(&runner.dir, index, tab, &image) {
                            Ok(path) => {
                                eprintln!("launcher: captured {}", path.display());
                                runner.saved.push(path);
                            }
                            Err(error) => status_err = Some(format!("Screenshot failed: {error}")),
                        }
                        runner.rx = None;
                        if index + 1 < runner.tabs.len() {
                            runner.index = index + 1;
                            next_tab = Some(runner.tabs[runner.index]);
                            runner.phase = CapturePhase::Wait(8);
                        } else {
                            runner.phase = CapturePhase::Done;
                            if runner.exit_after {
                                close = true;
                            }
                        }
                    }
                }
                CapturePhase::Done => {}
            }
        }
        if let Some(tab) = next_tab {
            self.tab = tab;
        }
        if let Some(message) = status_err {
            self.set_error(message);
        }
        if close {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let tab_title = if self.wizard.is_some() {
            "Setup"
        } else if let Some(runner) = &self.screenshot {
            if runner.phase != CapturePhase::Done {
                runner.tabs[runner.index].title()
            } else {
                self.tab.title()
            }
        } else {
            self.tab.title()
        };
        let title = format!("OpenSoulbringer Launcher — {tab_title}");
        if self.last_title.as_deref() != Some(title.as_str()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = Some(title);
        }
    }
}

fn validate_effective_root(effective: &EffectiveSettings) -> ValidationReport {
    if effective.data.root.as_os_str().is_empty() {
        ValidationReport {
            input: PathBuf::new(),
            resolved: None,
            flavor: crate::config::InstallFlavor::Unknown,
            flavor_evidence: Vec::new(),
            required: Vec::new(),
            optional: Vec::new(),
            blocking: true,
            error: Some("no game folder configured".to_owned()),
        }
    } else {
        validate_root(&effective.data.root)
    }
}

fn save_tab_png(
    dir: &Path,
    index: usize,
    tab: Tab,
    image: &egui::ColorImage,
) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|error| format!("cannot create {}: {error}", dir.display()))?;
    let path = dir.join(format!("{:02}-{}.png", index + 1, tab.slug()));
    let [width, height] = image.resolution();
    let file = fs::File::create(&path)
        .map_err(|error| format!("cannot create {}: {error}", path.display()))?;
    let writer = BufWriter::new(file);
    let mut encoder = png::Encoder::new(writer, width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut png_writer = encoder
        .write_header()
        .map_err(|error| format!("cannot write PNG header for {}: {error}", path.display()))?;
    png_writer
        .write_image_data(image.as_raw())
        .map_err(|error| format!("cannot write PNG data for {}: {error}", path.display()))?;
    Ok(path)
}

impl eframe::App for LauncherApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let before = self.effective.clone();
        self.update_title(ui.ctx());
        if let Some(error) = self.load_error.clone() {
            egui::CentralPanel::default().show(ui, |ui| {
                self.ui_fatal(ui, &error);
            });
        } else if self.wizard.is_some() {
            egui::CentralPanel::default().show(ui, |ui| {
                self.ui_wizard(ui);
            });
        } else {
            egui::Panel::left("launcher-nav")
                .resizable(false)
                .default_size(SIDEBAR_WIDTH)
                .min_size(SIDEBAR_WIDTH)
                .max_size(SIDEBAR_WIDTH)
                .show(ui, |ui| {
                    self.ui_nav(ui);
                });
            egui::CentralPanel::default().show(ui, |ui| {
                self.ui_status_bar(ui);
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.ui_page(ui);
                    });
            });
        }
        self.after_edit(before);
        self.drive_screenshot(ui.ctx());
    }
}

fn draw_parity_badge(ui: &mut egui::Ui, badge: &str, active: bool) {
    if badge.is_empty() {
        return;
    }
    let color = if active {
        WARN
    } else if badge.starts_with("No parity") {
        MUTED
    } else {
        MUTED
    };
    let text = RichText::new(badge).small().color(color);
    let text = if active { text.strong() } else { text };
    ui.label(text);
}

fn option_badge_pair(effective: &EffectiveSettings, key: &str) -> (String, bool) {
    (
        parity_badge(effective, key),
        option_blocks_parity(effective, key),
    )
}

fn draw_bool_option(
    ui: &mut egui::Ui,
    meta: &OptionMeta,
    value: &mut bool,
    badge: &str,
    active: bool,
) {
    ui.horizontal_wrapped(|ui| {
        let response = ui.checkbox(value, RichText::new(meta.label).strong());
        let response = response.on_hover_text(format!(
            "{}\nDefault: {}\nHook: {}",
            meta.help, meta.default_value, meta.implementation_hook
        ));
        let _ = response;
        draw_parity_badge(ui, badge, active);
    });
    ui.label(RichText::new(meta.help).small().color(MUTED));
    ui.add_space(4.0);
}

fn draw_enum_option<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    id: &str,
    meta: &OptionMeta,
    value: &mut T,
    options: &[T],
    label: impl Fn(T) -> &'static str,
    badge: &str,
    active: bool,
) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(meta.label).strong())
            .on_hover_text(format!(
                "{}\nDefault: {}\nHook: {}",
                meta.help, meta.default_value, meta.implementation_hook
            ));
        egui::ComboBox::from_id_salt(id)
            .selected_text(label(*value))
            .show_ui(ui, |ui| {
                for option in options {
                    ui.selectable_value(value, *option, label(*option));
                }
            });
        draw_parity_badge(ui, badge, active);
    });
    ui.label(RichText::new(meta.help).small().color(MUTED));
    ui.add_space(4.0);
}

fn card(ui: &mut egui::Ui, title: &str, add_contents: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(6.0);
    let frame = egui::Frame::group(ui.style())
        .inner_margin(egui::Margin::same(12))
        .corner_radius(6);
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(title).heading().size(17.0));
        ui.add_space(2.0);
        add_contents(ui);
    });
    ui.add_space(6.0);
}

fn page_heading(ui: &mut egui::Ui, title: &str, subtitle: &str) {
    ui.label(RichText::new(title).heading().size(24.0));
    ui.label(RichText::new(subtitle).color(MUTED));
    ui.add_space(4.0);
}

fn status_color(report_state: crate::config::CheckState) -> Color32 {
    use crate::config::CheckState;
    match report_state {
        CheckState::Ok => GOOD,
        CheckState::Missing => BAD,
        CheckState::Invalid => BAD,
    }
}

fn draw_validation_report(ui: &mut egui::Ui, report: &ValidationReport, optional: bool) {
    if let Some(error) = &report.error {
        ui.label(RichText::new(error).color(BAD));
    }
    if let Some(resolved) = &report.resolved {
        egui::Grid::new(("validation-paths", report.input.clone()))
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                ui.label(RichText::new("Game root").color(MUTED));
                ui.monospace(resolved.game_root.display().to_string());
                ui.end_row();
                ui.label(RichText::new("Data folder").color(MUTED));
                ui.monospace(resolved.data_dir.display().to_string());
                ui.end_row();
            });
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Install flavor:").color(MUTED));
        ui.label(RichText::new(report.flavor.label()).strong().color(ACCENT));
        for evidence in &report.flavor_evidence {
            ui.label(RichText::new(format!("• {evidence}")).small().color(MUTED));
        }
    });
    let (label, color) = if report.is_valid() {
        ("Validation: PASS", GOOD)
    } else {
        ("Validation: BLOCKED", BAD)
    };
    ui.label(RichText::new(label).strong().color(color));
    ui.add_space(4.0);
    let check_rows = |ui: &mut egui::Ui, title: &str, checks: &[crate::config::Check]| {
        if checks.is_empty() {
            return;
        }
        ui.label(RichText::new(title).strong());
        egui::Grid::new(("checks", title, checks.len()))
            .num_columns(3)
            .spacing([12.0, 3.0])
            .striped(true)
            .show(ui, |ui| {
                for check in checks {
                    ui.monospace(&check.name);
                    ui.label(
                        RichText::new(check.state.as_str())
                            .strong()
                            .color(status_color(check.state)),
                    )
                    .on_hover_text(check.path.display().to_string());
                    ui.label(&check.message);
                    ui.end_row();
                }
            });
    };
    check_rows(ui, "Required checks", &report.required);
    if optional {
        ui.add_space(4.0);
        check_rows(ui, "Optional files", &report.optional);
    }
}
