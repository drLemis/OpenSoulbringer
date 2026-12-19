//! Page rendering and first-run wizard for the optional launcher GUI.

use std::path::{Path, PathBuf};

use eframe::egui::{self, RichText};

use super::{
    ACCENT, BAD, GOOD, LauncherApp, MUTED, WARN, card, draw_bool_option, draw_enum_option,
    draw_parity_badge, draw_validation_report, option_badge_pair, page_heading,
    validate_effective_root,
};
use crate::config::{
    BackendSetting, DEFAULT_PROFILE, DisplayMode, InventorySort, LanguageSetting, MAX_DIMENSION,
    MAX_RECENT_ROOTS, OutputSetting, SubtitleContrast, option_meta, read_flags_reference,
    read_soul_opt_reference, validate_root,
};
use crate::launcher::args::Tab;
use crate::launcher::{
    create_profile, delete_profile, duplicate_profile, profile_names, remove_recent_root,
    reset_config, validate_recent_root,
};

const UI_TEXT_SCALE_MIN: f32 = 1.0;
const UI_TEXT_SCALE_MAX: f32 = 2.0;
const UI_TEXT_SCALE_PRESETS: [f32; 4] = [1.0, 1.25, 1.5, 2.0];

/// Clamp a UI text scale to the accepted `1.0..=2.0` range.
/// Non-finite values fall back to the default `1.0`.
fn clamp_ui_text_scale(scale: f32) -> f32 {
    if !scale.is_finite() {
        return UI_TEXT_SCALE_MIN;
    }
    scale.clamp(UI_TEXT_SCALE_MIN, UI_TEXT_SCALE_MAX)
}

enum WizardAction {
    None,
    Finish,
    Cancel,
}

impl LauncherApp {
    pub(super) fn ui_nav(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.label(
            RichText::new("OpenSoulbringer")
                .heading()
                .size(21.0)
                .color(ACCENT),
        );
        ui.label(
            RichText::new(format!("Launcher {}", crate::VERSION))
                .small()
                .color(MUTED),
        );
        ui.add_space(10.0);
        ui.separator();
        ui.add_space(6.0);

        let old_tab = self.tab;
        for tab in Tab::ALL {
            ui.selectable_value(&mut self.tab, tab, tab.title());
        }
        if self.tab != old_tab {
            self.confirm_reset_all = false;
        }

        ui.add_space(10.0);
        ui.separator();
        ui.add_space(6.0);
        ui.label(RichText::new("Config").small().color(MUTED));
        ui.label(
            RichText::new(self.config_path.source.as_str())
                .strong()
                .small(),
        );
        let parity = self.effective.parity_affecting();
        if parity.is_empty() {
            ui.label(RichText::new("Parity: clean").small().color(GOOD));
        } else {
            ui.label(
                RichText::new(format!("Parity: {} active", parity.len()))
                    .small()
                    .color(WARN),
            );
        }
        ui.label(
            RichText::new(format!("Schema v{}", self.config.schema_version))
                .small()
                .color(MUTED),
        );
        if self.read_only {
            ui.label(RichText::new("Read-only config").small().color(BAD));
        }
        ui.add_space(8.0);
        ui.label(
            RichText::new("Original files are read-only.")
                .small()
                .color(MUTED),
        );
    }

    pub(super) fn ui_status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!("Profile: {}", self.profile))
                    .strong()
                    .color(ACCENT),
            );
            ui.separator();
            let status_color = if self.status_is_error { BAD } else { GOOD };
            ui.label(RichText::new(&self.status_message).color(status_color));
            if let Some(resolved) = &self.validation.resolved {
                ui.separator();
                ui.label(
                    RichText::new(format!("Install: {}", self.validation.flavor.label()))
                        .color(ACCENT),
                );
                ui.label(
                    RichText::new(resolved.game_root.display().to_string())
                        .small()
                        .color(MUTED),
                );
            }
            let parity = self.effective.parity_affecting();
            ui.separator();
            if parity.is_empty() {
                ui.label(RichText::new("Parity gate: clear").color(GOOD));
            } else {
                ui.label(
                    RichText::new(format!("Parity gate: {} option(s) block", parity.len()))
                        .color(WARN),
                );
            }
        });
    }

    pub(super) fn ui_fatal(&mut self, ui: &mut egui::Ui, error: &str) {
        ui.add_space(20.0);
        ui.label(
            RichText::new("Cannot open config file")
                .heading()
                .size(24.0)
                .color(BAD),
        );
        ui.add_space(8.0);
        ui.label(error);
        ui.add_space(6.0);
        ui.label(RichText::new("Config path:").color(MUTED));
        ui.monospace(self.config_path.path.display().to_string());
        ui.add_space(8.0);
        ui.label(
            "The launcher did not modify or overwrite the config file. Update it with a newer OpenSoulbringer build or fix the TOML by hand.",
        );
        ui.add_space(12.0);
        if ui.button("Quit").clicked() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    pub(super) fn ui_wizard(&mut self, ui: &mut egui::Ui) {
        let Some(wizard) = self.wizard.as_mut() else {
            return;
        };
        ui.label(
            RichText::new("First-run setup")
                .heading()
                .size(26.0)
                .color(ACCENT),
        );
        ui.label(
            RichText::new("OpenSoulbringer reads the original Soulbringer data folder without changing any file.")
                .color(MUTED),
        );
        ui.add_space(8.0);
        let steps = [
            "1. Welcome",
            "2. Select folder",
            "3. Validation",
            "4. Finish",
        ];
        ui.horizontal(|ui| {
            for (index, label) in steps.iter().enumerate() {
                let color = if index == wizard.step { ACCENT } else { MUTED };
                let text = RichText::new(*label).color(color);
                ui.label(if index == wizard.step {
                    text.strong()
                } else {
                    text
                });
                if index + 1 < steps.len() {
                    ui.label(RichText::new("›").color(MUTED));
                }
            }
        });
        ui.separator();
        ui.add_space(8.0);

        let mut action = WizardAction::None;
        match wizard.step {
            0 => {
                card(ui, "Welcome", |ui| {
                    ui.label("OpenSoulbringer is a clean-room reimplementation of the Soulbringer (2000) engine.");
                    ui.label("The launcher stores its own settings in a user config file. It never edits, moves, or deletes files inside the original game folder.");
                    ui.add_space(6.0);
                    ui.label(RichText::new("What you need").strong());
                    ui.label("• The original Soulbringer game folder (the folder that contains data\\ and levels\\), or its data folder.");
                    ui.label(RichText::new("Settings live in the config file shown on the left; original flags.dat, soul.opt, lang.dat, and saves stay untouched.").color(MUTED));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("Next").clicked() {
                            wizard.step = 1;
                        }
                    });
                });
            }
            1 => {
                card(ui, "Select game folder", |ui| {
                    ui.label("Choose the original Soulbringer game folder or its data folder.");
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut wizard.path_text)
                                .desired_width(560.0)
                                .hint_text(r"Example: C:\Games\Soulbringer"),
                        );
                        if ui.button("Browse…").clicked() {
                            let start = if wizard.path_text.trim().is_empty() {
                                None
                            } else {
                                Some(PathBuf::from(wizard.path_text.trim()))
                            };
                            if let Some(path) = pick_folder(start.as_deref()) {
                                wizard.path_text = path.to_string_lossy().into_owned();
                                wizard.report = Some(validate_root(Path::new(&wizard.path_text)));
                                wizard.error = None;
                            }
                        }
                    });
                    if let Some(error) = &wizard.error {
                        ui.label(RichText::new(error).color(BAD));
                    }
                    ui.add_space(6.0);
                    if !self.config.data.recent.is_empty() {
                        ui.label(RichText::new("Recent folders").strong());
                        let mut use_path: Option<PathBuf> = None;
                        for root in &self.config.data.recent {
                            ui.horizontal(|ui| {
                                if ui.small_button("Use").clicked() {
                                    use_path = Some(root.clone());
                                }
                                ui.monospace(root.display().to_string());
                            });
                        }
                        if let Some(path) = use_path {
                            wizard.path_text = path.to_string_lossy().into_owned();
                            wizard.report = Some(validate_root(&path));
                            wizard.error = None;
                        }
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("Back").clicked() {
                            wizard.step = 0;
                        }
                        if ui.button("Validate").clicked() {
                            if wizard.path_text.trim().is_empty() {
                                wizard.error = Some("Enter or choose a folder first.".to_owned());
                            } else {
                                wizard.report = Some(validate_root(Path::new(&wizard.path_text)));
                                wizard.error = None;
                                wizard.step = 2;
                            }
                        }
                        if ui.button("Cancel").clicked() {
                            action = WizardAction::Cancel;
                        }
                    });
                });
            }
            2 => {
                let valid = wizard
                    .report
                    .as_ref()
                    .is_some_and(|report| report.is_valid());
                let report = wizard.report.clone();
                card(ui, "Validation", |ui| {
                    if let Some(report) = &report {
                        draw_validation_report(ui, report, true);
                    } else {
                        ui.label("No validation report yet.");
                    }
                    if let Some(error) = &wizard.error {
                        ui.label(RichText::new(error).color(BAD));
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("Back").clicked() {
                            wizard.step = 1;
                        }
                        if ui.button("Rescan").clicked() {
                            if !wizard.path_text.trim().is_empty() {
                                wizard.report = Some(validate_root(Path::new(&wizard.path_text)));
                            }
                        }
                        if ui.add_enabled(valid, egui::Button::new("Next")).clicked() {
                            wizard.step = 3;
                        }
                        if ui.button("Cancel").clicked() {
                            action = WizardAction::Cancel;
                        }
                    });
                });
            }
            _ => {
                let report = wizard.report.clone();
                card(ui, "Finish", |ui| {
                    if let Some(report) = &report {
                        if let Some(root) = &report.resolved {
                            ui.label("Ready to save:");
                            ui.label(RichText::new("Game root").color(MUTED));
                            ui.monospace(root.game_root.display().to_string());
                            ui.label(RichText::new("Install flavor").color(MUTED));
                            ui.label(format!("{} (informational only)", report.flavor.label()));
                            if !report.flavor_evidence.is_empty() {
                                for evidence in &report.flavor_evidence {
                                    ui.label(
                                        RichText::new(format!("• {evidence}")).small().color(MUTED),
                                    );
                                }
                            }
                        }
                    }
                    ui.add_space(6.0);
                    ui.label("Finish saves the game root, adds it to recent folders, selects the default profile, and opens Play.");
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("Back").clicked() {
                            wizard.step = 2;
                        }
                        if ui
                            .add(egui::Button::new(RichText::new("Finish").strong()).fill(ACCENT))
                            .clicked()
                        {
                            action = WizardAction::Finish;
                        }
                        if ui.button("Cancel").clicked() {
                            action = WizardAction::Cancel;
                        }
                    });
                });
            }
        }
        match action {
            WizardAction::None => {}
            WizardAction::Finish => self.finish_wizard(),
            WizardAction::Cancel => {
                self.wizard = None;
                self.tab = Tab::Data;
            }
        }
    }

    pub(super) fn ui_page(&mut self, ui: &mut egui::Ui) {
        match self.tab {
            Tab::Play => self.ui_play(ui),
            Tab::Data => self.ui_data_files(ui),
            Tab::Graphics => self.ui_graphics(ui),
            Tab::Audio => self.ui_audio(ui),
            Tab::Qol => self.ui_qol(ui),
            Tab::Advanced => self.ui_advanced(ui),
            Tab::About => self.ui_about(ui),
        }
    }

    fn ui_play(&mut self, ui: &mut egui::Ui) {
        page_heading(
            ui,
            "Play",
            "Launch the engine with the shared config file and the selected game folder.",
        );
        let profiles = profile_names(&self.config);
        card(ui, "Active profile", |ui| {
            ui.horizontal(|ui| {
                ui.label("Profile");
                let mut selected = self.profile.clone();
                egui::ComboBox::from_id_salt("play-profile")
                    .selected_text(&selected)
                    .show_ui(ui, |ui| {
                        for name in &profiles {
                            ui.selectable_value(&mut selected, name.clone(), name);
                        }
                    });
                if selected != self.profile {
                    self.select_profile(&selected);
                }
                let parity = self.effective.parity_affecting();
                if parity.is_empty() {
                    ui.label(RichText::new("Parity-safe").small().color(GOOD));
                } else {
                    ui.label(
                        RichText::new(format!("{} parity option(s) active", parity.len()))
                            .small()
                            .color(WARN),
                    );
                }
            });
            ui.label(
                RichText::new("Profiles are partial overrides stored in the base config; unset fields inherit the base settings.")
                    .small()
                    .color(MUTED),
            );
        });

        card(ui, "Game data", |ui| {
            if self.validation.is_valid() {
                if let Some(resolved) = &self.validation.resolved {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Ready").strong().color(GOOD));
                        ui.separator();
                        ui.label(RichText::new(self.validation.flavor.label()).color(ACCENT));
                        ui.label(
                            RichText::new(resolved.game_root.display().to_string()).monospace(),
                        );
                    });
                    let ok_count = self
                        .validation
                        .required
                        .iter()
                        .filter(|check| check.state == crate::config::CheckState::Ok)
                        .count();
                    ui.label(format!(
                        "Required checks: {ok_count}/{} passed",
                        self.validation.required.len()
                    ));
                    if !self.validation.flavor_evidence.is_empty() {
                        for evidence in &self.validation.flavor_evidence {
                            ui.label(RichText::new(format!("• {evidence}")).small().color(MUTED));
                        }
                    }
                }
            } else {
                ui.label(RichText::new("Not ready").strong().color(BAD));
                for line in self.validation.blocking_lines().into_iter().take(4) {
                    ui.label(RichText::new(format!("• {line}")).small().color(BAD));
                }
                if ui.button("Open Data Files").clicked() {
                    self.tab = Tab::Data;
                }
            }
        });

        card(ui, "Launch", |ui| {
            let can_launch = !self.read_only && self.validation.is_valid();
            ui.horizontal(|ui| {
                let launch_button = egui::Button::new(RichText::new("Launch").strong().size(16.0))
                    .fill(ACCENT)
                    .min_size(egui::vec2(140.0, 36.0));
                if ui.add_enabled(can_launch, launch_button).clicked() {
                    self.spawn_engine();
                }
                if ui.button("Quit").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
                if let Some(pid) = self.launched_pid {
                    ui.label(RichText::new(format!("Game running (PID {pid})")).color(GOOD));
                }
            });
            if !can_launch && !self.read_only {
                ui.label(
                    RichText::new("Launch is disabled until the required data checks pass.")
                        .small()
                        .color(WARN),
                );
            }
            if let Some(command) = self.preview_command() {
                ui.add_space(4.0);
                ui.label(RichText::new("Command preview").color(MUTED));
                ui.monospace(command);
                ui.label(
                    RichText::new(
                        "Spawned with std::process::Command and an argument array (no shell).",
                    )
                    .small()
                    .color(MUTED),
                );
            }
        });

        card(ui, "Diagnostics", |ui| {
            egui::Grid::new("play-diagnostics")
                .num_columns(2)
                .spacing([12.0, 4.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("Config path").color(MUTED));
                    ui.monospace(self.config_path.path.display().to_string());
                    ui.end_row();
                    ui.label(RichText::new("Config source").color(MUTED));
                    ui.label(self.config_path.source.as_str());
                    ui.end_row();
                    ui.label(RichText::new("Config file").color(MUTED));
                    ui.label(if self.config_exists {
                        "present"
                    } else {
                        "using defaults (not written yet)"
                    });
                    ui.end_row();
                    ui.label(RichText::new("Schema").color(MUTED));
                    ui.label(format!(
                        "version {} (supported {})",
                        self.config.schema_version,
                        crate::config::CURRENT_SCHEMA_VERSION
                    ));
                    ui.end_row();
                    ui.label(RichText::new("Launch metadata").color(MUTED));
                    ui.monospace(
                        crate::config::launch_metadata_path(&self.config_path.path)
                            .display()
                            .to_string(),
                    );
                    ui.end_row();
                    ui.label(RichText::new("Engine").color(MUTED));
                    ui.monospace(
                        crate::launcher::resolve_engine_program(
                            self.args.engine.as_deref(),
                            &self.env,
                        )
                        .map(|path| path.display().to_string())
                        .unwrap_or_else(|error| error.to_string()),
                    );
                    ui.end_row();
                });
            let parity = self.effective.parity_affecting();
            if parity.is_empty() {
                ui.label(
                    RichText::new("Parity-affecting options: none (clean snapshot)")
                        .small()
                        .color(GOOD),
                );
            } else {
                ui.label(
                    RichText::new("Parity-affecting options active:")
                        .small()
                        .color(WARN),
                );
                for entry in parity {
                    ui.label(RichText::new(format!("• {entry}")).small().color(WARN));
                }
            }
            for warning in &self.warnings {
                ui.label(
                    RichText::new(format!("Warning: {warning}"))
                        .small()
                        .color(WARN),
                );
            }
        });
    }

    fn ui_data_files(&mut self, ui: &mut egui::Ui) {
        page_heading(
            ui,
            "Data Files",
            "Select the original game folder or its data folder. Validation is read-only.",
        );
        card(ui, "Game folder", |ui| {
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.root_buffer)
                        .desired_width(610.0)
                        .hint_text(r"C:\Games\Soulbringer"),
                );
                if ui.button("Browse…").clicked() {
                    let start = if self.root_buffer.trim().is_empty() {
                        None
                    } else {
                        Some(PathBuf::from(self.root_buffer.trim()))
                    };
                    if let Some(path) = pick_folder(start.as_deref()) {
                        self.root_buffer = path.to_string_lossy().into_owned();
                        let path = path.clone();
                        self.apply_root_candidate(&path);
                    }
                }
                if ui
                    .add_enabled(!self.read_only, egui::Button::new("Apply"))
                    .clicked()
                {
                    let text = self.root_buffer.trim().to_owned();
                    if text.is_empty() {
                        self.root_error = Some("Enter a game folder or data folder.".to_owned());
                    } else {
                        let path = PathBuf::from(text);
                        self.apply_root_candidate(&path);
                    }
                }
                if ui.button("Rescan").clicked() {
                    self.validation = validate_effective_root(&self.effective);
                    self.set_ok("Rescanned game folder");
                }
            });
            if let Some(error) = &self.root_error {
                ui.label(RichText::new(error).color(BAD));
            }
            ui.label(
                RichText::new("Both the game root (contains data\\ and levels\\) and its data folder are accepted; the normalized game root is stored.")
                    .small()
                    .color(MUTED),
            );
        });

        let recents = self.config.data.recent.clone();
        card(ui, "Recent folders", |ui| {
            if recents.is_empty() {
                ui.label(RichText::new("No recent folders yet.").color(MUTED));
            } else {
                let mut use_path: Option<PathBuf> = None;
                let mut remove_path: Option<PathBuf> = None;
                for root in &recents {
                    let report = validate_recent_root(root);
                    ui.horizontal_wrapped(|ui| {
                        let (state_label, color) = if report.is_valid() {
                            ("valid", GOOD)
                        } else {
                            ("missing / invalid", BAD)
                        };
                        ui.label(RichText::new(state_label).small().color(color));
                        if ui.small_button("Use").clicked() {
                            use_path = Some(root.clone());
                        }
                        if ui.small_button("Remove").clicked() {
                            remove_path = Some(root.clone());
                        }
                        ui.monospace(root.display().to_string());
                    });
                }
                if let Some(path) = use_path {
                    self.root_buffer = path.to_string_lossy().into_owned();
                    self.apply_root_candidate(&path);
                }
                if let Some(path) = remove_path {
                    remove_recent_root(&mut self.config, &path);
                    self.save_config("Removed recent folder");
                }
            }
            ui.label(
                RichText::new(format!("Maximum {MAX_RECENT_ROOTS} entries; only roots that pass required checks are added."))
                    .small()
                    .color(MUTED),
            );
        });

        if let Some(candidate) = self.pending_report.clone() {
            card(ui, "Candidate validation (not saved)", |ui| {
                ui.label(
                    RichText::new(format!("Input: {}", candidate.input.display())).color(WARN),
                );
                draw_validation_report(ui, &candidate, true);
            });
        }

        card(ui, "Validation report", |ui| {
            draw_validation_report(ui, &self.validation, true);
        });
    }

    fn ui_graphics(&mut self, ui: &mut egui::Ui) {
        page_heading(
            ui,
            "Graphics",
            "Renderer, output resolution, and window presentation options.",
        );
        card(ui, "Renderer", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Backend").strong());
                let meta = option_meta("render.backend").expect("registered option");
                egui::ComboBox::from_id_salt("render-backend")
                    .selected_text(self.effective.render.backend.as_str())
                    .show_ui(ui, |ui| {
                        for backend in [
                            BackendSetting::Auto,
                            BackendSetting::D3D12,
                            BackendSetting::Vulkan,
                            BackendSetting::Metal,
                        ] {
                            ui.selectable_value(
                                &mut self.effective.render.backend,
                                backend,
                                backend.as_str(),
                            );
                        }
                    });
                let (badge, active) = option_badge_pair(&self.effective, meta.key);
                draw_parity_badge(ui, &badge, active);
                ui.label(RichText::new(meta.help).small().color(MUTED));
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Output mode").strong());
                let meta = option_meta("render.output").expect("registered option");
                egui::ComboBox::from_id_salt("render-output")
                    .selected_text(self.effective.render.output.as_str())
                    .show_ui(ui, |ui| {
                        for output in [OutputSetting::Headless, OutputSetting::Windowed] {
                            ui.selectable_value(
                                &mut self.effective.render.output,
                                output,
                                output.as_str(),
                            );
                        }
                    });
                let (badge, active) = option_badge_pair(&self.effective, meta.key);
                draw_parity_badge(ui, &badge, active);
                ui.label(RichText::new(meta.help).small().color(MUTED));
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Output resolution");
                ui.add(
                    egui::DragValue::new(&mut self.effective.render.width)
                        .range(1..=MAX_DIMENSION)
                        .speed(1),
                );
                ui.label("×");
                ui.add(
                    egui::DragValue::new(&mut self.effective.render.height)
                        .range(1..=MAX_DIMENSION)
                        .speed(1),
                );
                ui.label(
                    RichText::new(format!("pixels (max {MAX_DIMENSION})"))
                        .small()
                        .color(MUTED),
                );
                let (badge, active) = option_badge_pair(&self.effective, "render.width");
                draw_parity_badge(ui, &badge, active);
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Presets").color(MUTED));
                for (label, width, height) in [
                    ("640×480", 640u32, 480u32),
                    ("800×600", 800, 600),
                    ("1024×768", 1024, 768),
                    ("1280×960", 1280, 960),
                    ("1600×1200", 1600, 1200),
                ] {
                    let selected = self.effective.render.width == width
                        && self.effective.render.height == height;
                    if ui.selectable_label(selected, label).clicked() {
                        self.effective.render.width = width;
                        self.effective.render.height = height;
                    }
                }
            });
            ui.label(
                RichText::new("The 640x480 virtual UI canvas stays fixed; parity captures default to the 640x480 output.")
                    .small()
                    .color(MUTED),
            );
        });

        card(ui, "Window and presentation", |ui| {
            let meta = option_meta("display.mode").expect("registered option");
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(meta.label).strong());
                egui::ComboBox::from_id_salt("display-mode")
                    .selected_text(self.effective.display.mode.as_str())
                    .show_ui(ui, |ui| {
                        for mode in [
                            DisplayMode::Windowed,
                            DisplayMode::Borderless,
                            DisplayMode::Fullscreen,
                        ] {
                            ui.selectable_value(
                                &mut self.effective.display.mode,
                                mode,
                                mode.as_str(),
                            );
                        }
                    });
                let (badge, active) = option_badge_pair(&self.effective, meta.key);
                draw_parity_badge(ui, &badge, active);
            });
            ui.label(RichText::new(meta.help).small().color(MUTED));
            ui.horizontal_wrapped(|ui| {
                ui.label("Window size");
                ui.add(
                    egui::DragValue::new(&mut self.effective.display.width)
                        .range(1..=MAX_DIMENSION)
                        .speed(1),
                );
                ui.label("×");
                ui.add(
                    egui::DragValue::new(&mut self.effective.display.height)
                        .range(1..=MAX_DIMENSION)
                        .speed(1),
                );
                ui.label(RichText::new("client pixels").small().color(MUTED));
            });
            let (badge, active) = option_badge_pair(&self.effective, "display.keep_aspect");
            draw_bool_option(
                ui,
                option_meta("display.keep_aspect").expect("registered option"),
                &mut self.effective.display.keep_aspect,
                &badge,
                active,
            );
            let (badge, active) = option_badge_pair(&self.effective, "display.integer_scale");
            draw_bool_option(
                ui,
                option_meta("display.integer_scale").expect("registered option"),
                &mut self.effective.display.integer_scale,
                &badge,
                active,
            );
            let (badge, active) = option_badge_pair(&self.effective, "display.sharp_bilinear");
            draw_bool_option(
                ui,
                option_meta("display.sharp_bilinear").expect("registered option"),
                &mut self.effective.display.sharp_bilinear,
                &badge,
                active,
            );
            let (badge, active) = option_badge_pair(&self.effective, "display.vsync");
            draw_bool_option(
                ui,
                option_meta("display.vsync").expect("registered option"),
                &mut self.effective.display.vsync,
                &badge,
                active,
            );
            let meta = option_meta("display.frame_limit").expect("registered option");
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(meta.label).strong());
                ui.add(
                    egui::DragValue::new(&mut self.effective.display.frame_limit)
                        .range(0..=1000)
                        .suffix(" fps")
                        .speed(1),
                );
                let (badge, active) = option_badge_pair(&self.effective, meta.key);
                draw_parity_badge(ui, &badge, active);
            });
            ui.label(
                RichText::new(format!(
                    "{} (default 0 = original uncapped pacing)",
                    meta.help
                ))
                .small()
                .color(MUTED),
            );
            let (badge, active) = option_badge_pair(&self.effective, "display.window_persist");
            draw_bool_option(
                ui,
                option_meta("display.window_persist").expect("registered option"),
                &mut self.effective.display.window_persist,
                &badge,
                active,
            );
            ui.horizontal(|ui| {
                if ui.button("Reset Graphics to defaults").clicked() {
                    self.effective.render = crate::config::RenderSection::default();
                    self.effective.display = crate::config::DisplaySection::default();
                }
            });
        });
    }

    fn ui_audio(&mut self, ui: &mut egui::Ui) {
        page_heading(
            ui,
            "Audio",
            "Volume sliders are stored as 0.0-1.0 and shown as 0-100%. Original files are never modified.",
        );
        card(ui, "Mixer", |ui| {
            for (label, field) in [("Master", 0usize), ("Music", 1), ("SFX", 2), ("Voice", 3)] {
                let value = match field {
                    0 => &mut self.effective.audio.master,
                    1 => &mut self.effective.audio.music,
                    2 => &mut self.effective.audio.sfx,
                    _ => &mut self.effective.audio.voice,
                };
                let percent = (*value * 100.0).round() as i32;
                ui.add(egui::Slider::new(value, 0.0..=1.0).text(format!("{label} ({percent}%)")));
            }
            let (badge, active) = option_badge_pair(&self.effective, "audio.mute_on_focus_loss");
            draw_bool_option(
                ui,
                option_meta("audio.mute_on_focus_loss").expect("registered option"),
                &mut self.effective.audio.mute_on_focus_loss,
                &badge,
                active,
            );
            ui.label(
                RichText::new("Defaults match the shipped soul.opt reference sliders: Music 75%, SFX 100%, Voice 75%, Master 100%.")
                    .small()
                    .color(MUTED),
            );
        });

        card(ui, "Original settings (read-only)", |ui| {
            let root = self.validation.game_root().map(Path::to_path_buf);
            let Some(root) = root else {
                ui.label(
                    RichText::new(
                        "Set a valid game folder on Data Files to inspect flags.dat and soul.opt.",
                    )
                    .color(MUTED),
                );
                return;
            };
            match read_flags_reference(&root) {
                Some(flags) => {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("flags.dat gates").strong());
                        ui.label(format!("SFX={}", flags.sfx));
                        ui.label(format!("MUSIC={}", flags.music));
                        ui.label(format!("FRONTEND={}", flags.frontend));
                    });
                    ui.label(
                        RichText::new("The engine keeps reading these gates from flags.dat; the launcher never writes it.")
                            .small()
                            .color(MUTED),
                    );
                }
                None => {
                    ui.label(
                        RichText::new("flags.dat not found or unreadable (optional).").color(MUTED),
                    );
                }
            }
            ui.add_space(4.0);
            match read_soul_opt_reference(&root) {
                Some(reference) => {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("soul.opt reference").strong());
                        ui.label(format!("music={:.0}", reference.music_percent));
                        ui.label(format!("sfx={:.0}", reference.sfx_percent));
                        ui.label(format!("voice={:.0}", reference.voice_percent));
                        if ui.button("Import from soul.opt").clicked() {
                            self.effective.audio.music = reference.music_gain();
                            self.effective.audio.sfx = reference.sfx_gain();
                            self.effective.audio.voice = reference.voice_gain();
                        }
                    });
                    ui.label(
                        RichText::new("Import is explicit and only updates the user config; data\\soul.opt is never modified.")
                            .small()
                            .color(MUTED),
                    );
                }
                None => {
                    ui.label(
                        RichText::new(
                            "data\\soul.opt not found or has no reference volumes (optional).",
                        )
                        .color(MUTED),
                    );
                }
            }
        });

        card(ui, "Parity", |ui| {
            ui.label("Audio options do not affect rendered frame parity.");
        });
    }

    fn ui_qol(&mut self, ui: &mut egui::Ui) {
        page_heading(
            ui,
            "QoL",
            "Every option defaults to original behavior. Parity-affecting options block parity captures when changed.",
        );
        card(ui, "Presentation (also editable on Graphics)", |ui| {
            let (badge, active) = option_badge_pair(&self.effective, "display.keep_aspect");
            draw_bool_option(
                ui,
                option_meta("display.keep_aspect").expect("registered option"),
                &mut self.effective.display.keep_aspect,
                &badge,
                active,
            );
            let (badge, active) = option_badge_pair(&self.effective, "display.integer_scale");
            draw_bool_option(
                ui,
                option_meta("display.integer_scale").expect("registered option"),
                &mut self.effective.display.integer_scale,
                &badge,
                active,
            );
            let (badge, active) = option_badge_pair(&self.effective, "display.sharp_bilinear");
            draw_bool_option(
                ui,
                option_meta("display.sharp_bilinear").expect("registered option"),
                &mut self.effective.display.sharp_bilinear,
                &badge,
                active,
            );
            let (badge, active) = option_badge_pair(&self.effective, "display.window_persist");
            draw_bool_option(
                ui,
                option_meta("display.window_persist").expect("registered option"),
                &mut self.effective.display.window_persist,
                &badge,
                active,
            );
        });

        card(ui, "Input and camera", |ui| {
            let (badge, active) = option_badge_pair(&self.effective, "qol.key_rebinding");
            draw_bool_option(
                ui,
                option_meta("qol.key_rebinding").expect("registered option"),
                &mut self.effective.qol.key_rebinding,
                &badge,
                active,
            );
            let meta = option_meta("qol.mouse_sensitivity").expect("registered option");
            let (badge, active) = option_badge_pair(&self.effective, meta.key);
            let sensitivity_text = format!("{:.2}×", self.effective.qol.mouse_sensitivity);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(meta.label).strong());
                ui.add(
                    egui::Slider::new(&mut self.effective.qol.mouse_sensitivity, 0.1..=10.0)
                        .text(sensitivity_text),
                );
                draw_parity_badge(ui, &badge, active);
            });
            ui.label(RichText::new(meta.help).small().color(MUTED));
            ui.add_space(4.0);
            let (badge, active) = option_badge_pair(&self.effective, "qol.invert_x");
            draw_bool_option(
                ui,
                option_meta("qol.invert_x").expect("registered option"),
                &mut self.effective.qol.invert_x,
                &badge,
                active,
            );
            let (badge, active) = option_badge_pair(&self.effective, "qol.invert_y");
            draw_bool_option(
                ui,
                option_meta("qol.invert_y").expect("registered option"),
                &mut self.effective.qol.invert_y,
                &badge,
                active,
            );
            let (badge, active) = option_badge_pair(&self.effective, "qol.pointer_capture");
            draw_bool_option(
                ui,
                option_meta("qol.pointer_capture").expect("registered option"),
                &mut self.effective.qol.pointer_capture,
                &badge,
                active,
            );
        });

        card(ui, "Dialogue and UI", |ui| {
            let (badge, active) = option_badge_pair(&self.effective, "qol.dialogue_log");
            draw_bool_option(
                ui,
                option_meta("qol.dialogue_log").expect("registered option"),
                &mut self.effective.qol.dialogue_log,
                &badge,
                active,
            );
            let (badge, active) = option_badge_pair(&self.effective, "qol.number_choices");
            draw_bool_option(
                ui,
                option_meta("qol.number_choices").expect("registered option"),
                &mut self.effective.qol.number_choices,
                &badge,
                active,
            );
            let meta = option_meta("qol.ui_text_scale").expect("registered option");
            let (badge, active) = option_badge_pair(&self.effective, meta.key);
            self.effective.qol.ui_text_scale =
                clamp_ui_text_scale(self.effective.qol.ui_text_scale);
            let scale_text = format!("{:.2}×", self.effective.qol.ui_text_scale);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(meta.label).strong());
                ui.add(
                    egui::Slider::new(
                        &mut self.effective.qol.ui_text_scale,
                        UI_TEXT_SCALE_MIN..=UI_TEXT_SCALE_MAX,
                    )
                    .step_by(0.05)
                    .text(scale_text),
                );
                draw_parity_badge(ui, &badge, active);
            });
            self.effective.qol.ui_text_scale =
                clamp_ui_text_scale(self.effective.qol.ui_text_scale);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Presets").color(MUTED));
                for preset in UI_TEXT_SCALE_PRESETS {
                    let selected = (self.effective.qol.ui_text_scale - preset).abs() < 0.005;
                    if ui
                        .selectable_label(selected, format!("{preset:.2}×"))
                        .clicked()
                    {
                        self.effective.qol.ui_text_scale = preset;
                    }
                }
            });
            ui.label(RichText::new(meta.help).small().color(MUTED));
            ui.add_space(4.0);
            let (badge, active) = option_badge_pair(&self.effective, "qol.ui_text_contrast");
            draw_bool_option(
                ui,
                option_meta("qol.ui_text_contrast").expect("registered option"),
                &mut self.effective.qol.ui_text_contrast,
                &badge,
                active,
            );
            let (badge, active) = option_badge_pair(&self.effective, "qol.subtitle_contrast");
            draw_enum_option(
                ui,
                "qol-subtitle-contrast",
                option_meta("qol.subtitle_contrast").expect("registered option"),
                &mut self.effective.qol.subtitle_contrast,
                &SubtitleContrast::ALL,
                |value| value.as_str(),
                &badge,
                active,
            );
            let (badge, active) = option_badge_pair(&self.effective, "qol.inventory_sort");
            draw_enum_option(
                ui,
                "qol-inventory-sort",
                option_meta("qol.inventory_sort").expect("registered option"),
                &mut self.effective.qol.inventory_sort,
                &InventorySort::ALL,
                |value| value.as_str(),
                &badge,
                active,
            );
            let (badge, active) = option_badge_pair(&self.effective, "qol.inventory_filter");
            draw_bool_option(
                ui,
                option_meta("qol.inventory_filter").expect("registered option"),
                &mut self.effective.qol.inventory_filter,
                &badge,
                active,
            );
            let (badge, active) = option_badge_pair(&self.effective, "qol.item_tooltips");
            draw_bool_option(
                ui,
                option_meta("qol.item_tooltips").expect("registered option"),
                &mut self.effective.qol.item_tooltips,
                &badge,
                active,
            );
            ui.horizontal(|ui| {
                if ui.button("Reset QoL to defaults").clicked() {
                    self.effective.qol = crate::config::QolSection::default();
                    self.effective.display.keep_aspect = false;
                    self.effective.display.integer_scale = false;
                    self.effective.display.sharp_bilinear = false;
                    self.effective.display.vsync = true;
                    self.effective.display.frame_limit = 0;
                    self.effective.display.window_persist = false;
                }
            });
        });
    }

    fn ui_advanced(&mut self, ui: &mut egui::Ui) {
        page_heading(
            ui,
            "Advanced",
            "Config location, profiles, save directory, language, and resets.",
        );
        card(ui, "Config file", |ui| {
            egui::Grid::new("advanced-config")
                .num_columns(2)
                .spacing([12.0, 4.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("Path").color(MUTED));
                    ui.monospace(self.config_path.path.display().to_string());
                    ui.end_row();
                    ui.label(RichText::new("Mode").color(MUTED));
                    ui.label(self.config_path.source.as_str());
                    ui.end_row();
                    ui.label(RichText::new("Schema version").color(MUTED));
                    ui.label(self.config.schema_version.to_string());
                    ui.end_row();
                    ui.label(RichText::new("Launch metadata").color(MUTED));
                    ui.monospace(
                        crate::config::launch_metadata_path(&self.config_path.path)
                            .display()
                            .to_string(),
                    );
                    ui.end_row();
                });
            ui.horizontal(|ui| {
                if ui.button("Open config folder").clicked() {
                    open_folder(&self.config_path.path);
                }
                ui.label(
                    RichText::new(
                        "Writes are atomic; the previous valid file is kept as config.toml.bak.",
                    )
                    .small()
                    .color(MUTED),
                );
            });
            if self.migration_backup_needed {
                ui.label(
                    RichText::new("This config needs a schema update; the next save keeps config.toml.v1.bak.")
                        .small()
                        .color(WARN),
                );
            }
        });

        let profiles = profile_names(&self.config);
        card(ui, "Profiles", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Active profile");
                let mut selected = self.profile.clone();
                egui::ComboBox::from_id_salt("advanced-profile")
                    .selected_text(&selected)
                    .show_ui(ui, |ui| {
                        for name in &profiles {
                            ui.selectable_value(&mut selected, name.clone(), name);
                        }
                    });
                if selected != self.profile {
                    self.select_profile(&selected);
                }
                ui.label(
                    RichText::new(format!("Available: {}", profiles.join(", ")))
                        .small()
                        .color(MUTED),
                );
            });
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.new_profile_name)
                        .desired_width(180.0)
                        .hint_text("new-profile-name"),
                );
                if ui.button("Create").clicked() {
                    let name = self.new_profile_name.trim().to_owned();
                    match create_profile(&mut self.config, &name) {
                        Ok(()) => {
                            self.new_profile_name.clear();
                            self.profile_message = format!("Created profile '{name}'");
                            self.save_config(format!("Created profile '{name}'"));
                        }
                        Err(error) => self.set_error(error.to_string()),
                    }
                }
                if ui.button("Duplicate active").clicked() {
                    let name = self.new_profile_name.trim().to_owned();
                    match duplicate_profile(&mut self.config, &self.profile.clone(), &name) {
                        Ok(()) => {
                            self.new_profile_name.clear();
                            self.profile_message =
                                format!("Duplicated '{}' as '{name}'", self.profile);
                            self.save_config(format!("Created profile '{name}'"));
                        }
                        Err(error) => self.set_error(error.to_string()),
                    }
                }
                let can_delete = self.profile != DEFAULT_PROFILE;
                if ui
                    .add_enabled(can_delete, egui::Button::new("Delete active"))
                    .clicked()
                {
                    let name = self.profile.clone();
                    match delete_profile(&mut self.config, &name) {
                        Ok(()) => {
                            self.profile = DEFAULT_PROFILE.to_owned();
                            self.refresh_effective();
                            self.sync_buffers_from_effective();
                            self.profile_message =
                                format!("Deleted profile '{name}'; switched to default");
                            self.save_config(format!("Deleted profile '{name}'"));
                        }
                        Err(error) => self.set_error(error.to_string()),
                    }
                }
            });
            if !self.profile_message.is_empty() {
                ui.label(RichText::new(&self.profile_message).small().color(MUTED));
            }
        });

        card(ui, "Saves and language", |ui| {
            ui.horizontal(|ui| {
                ui.label("Save directory");
                ui.add(
                    egui::TextEdit::singleline(&mut self.save_dir_buffer)
                        .desired_width(420.0)
                        .hint_text(r"empty = original <game>\data\save"),
                );
                if ui.button("Browse…").clicked() {
                    let start = if self.save_dir_buffer.trim().is_empty() {
                        self.validation.game_root().map(Path::to_path_buf)
                    } else {
                        Some(PathBuf::from(self.save_dir_buffer.trim()))
                    };
                    if let Some(path) = pick_folder(start.as_deref()) {
                        self.save_dir_buffer = path.to_string_lossy().into_owned();
                    }
                }
                if ui.button("Apply").clicked() {
                    self.effective.save.dir = PathBuf::from(self.save_dir_buffer.trim());
                }
                if ui.button("Clear").clicked() {
                    self.save_dir_buffer.clear();
                    self.effective.save.dir = PathBuf::new();
                }
            });
            ui.label(
                RichText::new("Empty keeps the original <game>\\data\\save.dat and data\\save\\save<slot> layout. Moving or copying existing saves is never automatic.")
                    .small()
                    .color(MUTED),
            );
            ui.add_space(4.0);
            for key in ["save.atomic", "save.backups", "save.quicksave"] {
                let (badge, active) = option_badge_pair(&self.effective, key);
                let meta = option_meta(key).expect("registered option");
                match key {
                    "save.atomic" => {
                        draw_bool_option(ui, meta, &mut self.effective.save.atomic, &badge, active)
                    }
                    "save.backups" => {
                        draw_bool_option(ui, meta, &mut self.effective.save.backups, &badge, active)
                    }
                    _ => draw_bool_option(
                        ui,
                        meta,
                        &mut self.effective.save.quicksave,
                        &badge,
                        active,
                    ),
                }
            }
            ui.add_space(4.0);
            let meta = option_meta("language.current").expect("registered option");
            let (badge, active) = option_badge_pair(&self.effective, meta.key);
            draw_enum_option(
                ui,
                "language-current",
                meta,
                &mut self.effective.language.current,
                &LanguageSetting::ALL,
                |value| value.as_str(),
                &badge,
                active,
            );
        });

        card(ui, "Reset", |ui| {
            ui.checkbox(
                &mut self.clear_recents_on_reset,
                "Also clear recent folders",
            );
            if !self.confirm_reset_all {
                if ui.button("Reset all settings…").clicked() {
                    self.confirm_reset_all = true;
                }
            } else {
                ui.label(
                    RichText::new("Restore schema defaults? Profiles are removed; recent folders are kept unless checked above.")
                        .color(WARN),
                );
                ui.horizontal(|ui| {
                    if ui
                        .add(egui::Button::new(RichText::new("Confirm reset").color(BAD)))
                        .clicked()
                    {
                        let clear = self.clear_recents_on_reset;
                        reset_config(&mut self.config, clear);
                        self.profile = DEFAULT_PROFILE.to_owned();
                        self.refresh_effective();
                        self.sync_buffers_from_effective();
                        self.confirm_reset_all = false;
                        self.profile_message.clear();
                        self.new_profile_name.clear();
                        self.save_config("Reset to defaults");
                        if self.effective.data.root.as_os_str().is_empty() {
                            self.tab = Tab::Data;
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        self.confirm_reset_all = false;
                    }
                });
            }
        });

        card(ui, "Environment and CLI hints", |ui| {
            for line in [
                "SOULBRINGER_GAME_DIR          game root override (env tier)",
                "OPENSOULBRINGER_CONFIG        explicit config file (env tier)",
                "OPENSOULBRINGER_ENGINE        engine executable override",
                "--config <PATH>               use this config file (must exist)",
                "--portable                    use <exe_dir>\\config.toml",
                "--profile <NAME>              select active profile",
                "--data-root <DIR>             override [data] root (headless)",
                "--print-command               print engine command JSON",
                "--validate-root <DIR>         validate a root and exit 0/1",
            ] {
                ui.label(RichText::new(line).monospace().small());
            }
        });
    }

    fn ui_about(&mut self, ui: &mut egui::Ui) {
        page_heading(
            ui,
            "About",
            "OpenSoulbringer launcher and shared settings layer.",
        );
        card(ui, "OpenSoulbringer", |ui| {
            ui.label(format!("Engine version: {}", crate::VERSION));
            ui.label(format!(
                "Config schema version: {} (supported {})",
                self.config.schema_version,
                crate::config::CURRENT_SCHEMA_VERSION
            ));
            ui.label("GUI stack: eframe/egui 0.38 (glow backend) + rfd native folder picker, behind the optional `launcher` Cargo feature.");
            ui.label("Headless modes (`--print-command`, `--validate-root`) build without GUI dependencies.");
        });
        card(ui, "Data policy", |ui| {
            ui.label("The original Soulbringer installation is read-only. The launcher writes only its user config file, backup, and launch metadata JSON beside the config.");
            ui.label("It never edits flags.dat, data\\soul.opt, data\\lang.dat, save files, or anything under the game root.");
            ui.label("Settings live in a versioned TOML file; unknown keys and sections are preserved for newer builds.");
        });
        card(ui, "Parity policy", |ui| {
            ui.label("Every QoL and presentation option defaults to original behavior. Option metadata determines whether a non-default value blocks parity captures.");
            ui.label("The settings snapshot records the effective values, config hash, and active parity-affecting keys.");
            let parity = self.effective.parity_affecting();
            if parity.is_empty() {
                ui.label(
                    RichText::new("Current config: parity-safe (no blocking options).").color(GOOD),
                );
            } else {
                ui.label(RichText::new("Current config blocks parity captures:").color(WARN));
                for entry in parity {
                    ui.label(RichText::new(format!("• {entry}")).small().color(WARN));
                }
            }
        });
        card(ui, "Screenshots and automation", |ui| {
            for line in [
                "cargo run --bin opensoulbringer-launcher --features launcher",
                "cargo run --bin opensoulbringer-launcher --features launcher -- --tab qol",
                "cargo run --bin opensoulbringer-launcher --features launcher -- --screenshot-dir captures\\launcher --screenshot-exit",
                "cargo run --bin opensoulbringer-launcher -- --print-command --config <config.toml>",
                "cargo run --bin opensoulbringer-launcher -- --validate-root <game-dir>",
            ] {
                ui.label(RichText::new(line).monospace().small());
            }
            ui.label(
                RichText::new("The window title includes the current tab; `--tab` selects a page and `--screenshot-dir` captures each selected page to PNG and exits with `--screenshot-exit`.")
                    .small()
                    .color(MUTED),
            );
        });
        card(ui, "Project", |ui| {
            ui.label("Clean-room Rust reimplementation of Soulbringer (2000).");
            ui.label("Repository: github.com/drLemis/OpenSoulbringer");
            ui.label("Original game data is not included; supply your own legal installation.");
        });
    }
}

fn pick_folder(start: Option<&Path>) -> Option<PathBuf> {
    let mut dialog = rfd::FileDialog::new().set_title("Select folder");
    if let Some(dir) = start.filter(|path| path.is_dir()) {
        dialog = dialog.set_directory(dir);
    }
    dialog.pick_folder()
}

fn open_folder(path: &Path) {
    let dir = if path.is_dir() {
        path.to_path_buf()
    } else {
        path.parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."))
    };
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("explorer").arg(&dir).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(&dir).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(&dir).spawn();
}

#[cfg(test)]
mod tests {
    use super::{UI_TEXT_SCALE_MAX, UI_TEXT_SCALE_MIN, UI_TEXT_SCALE_PRESETS, clamp_ui_text_scale};

    #[test]
    fn ui_text_scale_clamps_to_accepted_range() {
        assert_eq!(clamp_ui_text_scale(1.0), 1.0);
        assert_eq!(clamp_ui_text_scale(1.5), 1.5);
        assert_eq!(clamp_ui_text_scale(2.0), 2.0);
        assert_eq!(clamp_ui_text_scale(0.5), 1.0);
        assert_eq!(clamp_ui_text_scale(3.0), 2.0);
        assert_eq!(clamp_ui_text_scale(f32::NAN), 1.0);
        assert_eq!(clamp_ui_text_scale(f32::INFINITY), 1.0);
        assert_eq!(clamp_ui_text_scale(f32::NEG_INFINITY), 1.0);
    }

    #[test]
    fn ui_text_scale_presets_are_in_range_and_include_default() {
        assert_eq!(UI_TEXT_SCALE_MIN, 1.0);
        assert_eq!(UI_TEXT_SCALE_MAX, 2.0);
        assert_eq!(UI_TEXT_SCALE_PRESETS, [1.0, 1.25, 1.5, 2.0]);
        for preset in UI_TEXT_SCALE_PRESETS {
            assert_eq!(clamp_ui_text_scale(preset), preset);
        }
    }
}
