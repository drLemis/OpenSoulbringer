//! Windowed game loop, main menu, in-game view, input, audio, and save-on-exit.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, KeyEvent, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowId};

use crate::config::{CliOverrides, DisplayMode};
use crate::renderer::gpu::{
    backend_kind_from_wgpu, backend_order, block_on, create_device, instance_for_backend,
};
use crate::renderer::{
    Color, MAX_DIMENSION, PresentOptions, Rect, RenderConfig, Renderer, RendererError,
    WindowPresenter,
};
use crate::session::GameSession;
use crate::text::{
    FontRole, MainMenuAction, MainMenuState, TextStyle, TextUiAssets, UI_LAYOUT,
    draw_main_menu_screen, draw_role_text,
};
use crate::world::{
    WorldRenderResources, WorldSnapshot, WorldTilePages, WorldView, draw_world_snapshot_view,
};

use super::cli::PlayArgs;
use super::common::{
    AppContext, AppError, AppResult, AudioRuntime, configure_session_audio, cursor_to_canvas,
    dialogue_view_from_session, draw_session_overlays, frame_limit_interval,
    load_ui_assets_for_language, present_options_from_display,
};
use super::window_state::{
    MonitorRect, WindowPlacement, load_window_placement, save_window_placement, sidecar_allowed,
    window_state_path,
};

const TICK_MS: u64 = 100;
const MOVE_STEP_FIXED: f32 = 96.0;

/// Run `opensoulbringer [play] ...` with a winit window.
pub fn run(args: &PlayArgs) -> AppResult<()> {
    let cli = CliOverrides {
        config: args.config.clone(),
        portable: args.portable,
        profile: args.profile.clone(),
        data_root: args.data_root.clone(),
        backend: args.backend,
        headless: args.headless,
        windowed: args.windowed,
        width: args.width,
        height: args.height,
        save_dir: args.save_dir.clone(),
        language: args.language,
        sets: args.sets.clone(),
        parity: args.parity,
    };
    let ctx = AppContext::from_cli(cli)?;
    let seed = args.seed.unwrap_or(0);
    let mut session = ctx.create_session(seed)?;
    if ctx.resolved.effective.render.output == crate::config::OutputSetting::Headless {
        return run_headless_play(args, &ctx, session);
    }
    configure_session_audio(&mut session, &ctx.resolved, &ctx.data_dir);
    let audio = AudioRuntime::new(&ctx.game_root, &ctx.resolved, seed);
    let window_width = args
        .width
        .unwrap_or(ctx.resolved.effective.display.width)
        .clamp(1, MAX_DIMENSION);
    let window_height = args
        .height
        .unwrap_or(ctx.resolved.effective.display.height)
        .clamp(1, MAX_DIMENSION);
    let render_config = ctx
        .resolved
        .to_render_config()
        .map_err(|error| AppError::config(error.to_string()))?;

    let event_loop_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut builder = EventLoop::builder();
        #[cfg(windows)]
        {
            use winit::platform::windows::EventLoopBuilderExtWindows;
            builder.with_any_thread(true);
        }
        builder.build()
    }));
    let event_loop = match event_loop_result {
        Ok(Ok(event_loop)) => event_loop,
        Ok(Err(error)) => {
            return Err(AppError::runtime(format!(
                "failed to create window event loop: {error}"
            )));
        }
        Err(_) => {
            return Err(AppError::runtime(
                "failed to create window event loop: windowing requires the main thread",
            ));
        }
    };
    event_loop.set_control_flow(ControlFlow::Poll);

    let mut app = GameWindowApp::new(
        args,
        ctx,
        session,
        audio,
        render_config,
        window_width,
        window_height,
    );
    event_loop.run_app(&mut app).map_err(|error| {
        AppError::runtime(format!("window event loop terminated with error: {error}"))
    })?;
    match app.outcome.take() {
        Some(result) => result,
        None => Ok(()),
    }
}

/// Headless normal-play mode (`--headless` or `[render] output = "headless"`).
/// Loads a map/save, advances `--auto-quit-after-ticks` ticks (default 0), and
/// writes save-on-exit without opening a window or GPU device.
fn run_headless_play(args: &PlayArgs, ctx: &AppContext, mut session: GameSession) -> AppResult<()> {
    if let Some(target) = &args.load {
        ctx.load_save_target(&mut session, target)?;
        if let Some(map) = &args.map {
            let loaded = session.map().map(|world| world.entry().level.as_str());
            if loaded != Some(map.as_str()) {
                session.load_map(map).map_err(|error| {
                    AppError::runtime(format!("cannot load map '{map}': {error}"))
                })?;
            }
        }
    } else {
        let map = args.map.as_deref().unwrap_or("eriv");
        session
            .load_map(map)
            .map_err(|error| AppError::runtime(format!("cannot load map '{map}': {error}")))?;
    }
    let ticks = args.auto_quit_after_ticks.unwrap_or(0);
    for _ in 0..ticks {
        session.tick();
    }
    let slot = session
        .game_snapshot()
        .save
        .loaded_slot
        .filter(|slot| (0..=4).contains(slot))
        .unwrap_or(-1);
    let saved = ctx.save_session_slot(&mut session, slot, None)?;
    let map = session
        .map()
        .map(|world| world.entry().level.clone())
        .unwrap_or_else(|| "<none>".to_owned());
    println!(
        "play(headless): map={map} ticks={} slot={slot} saved={}",
        session.tick_count(),
        saved.display()
    );
    Ok(())
}

struct GameWindowApp {
    args: PlayArgs,
    ctx: AppContext,
    session: GameSession,
    audio: AudioRuntime,
    menu: MainMenuState,
    in_game: bool,
    paused: bool,
    pause_yes: bool,
    status: Option<String>,
    hovered_dialogue_row: Option<usize>,
    number_choices: bool,
    held_keys: HashSet<KeyCode>,
    cursor_canvas: (f32, f32),
    render_config: RenderConfig,
    window_width: u32,
    window_height: u32,
    present_options: PresentOptions,
    persist_window: bool,
    window_state_path: PathBuf,
    window: Option<Arc<Window>>,
    instance: Option<wgpu::Instance>,
    renderer: Option<Renderer>,
    presenter: Option<WindowPresenter>,
    ui: Option<TextUiAssets>,
    world_resources: Option<WorldRenderResources>,
    accumulated: Duration,
    last_update: Instant,
    game_ticks_elapsed: u64,
    saved_on_exit: bool,
    exit_requested: bool,
    outcome: Option<AppResult<()>>,
}

impl GameWindowApp {
    #[allow(clippy::too_many_arguments)]
    fn new(
        args: &PlayArgs,
        ctx: AppContext,
        session: GameSession,
        audio: AudioRuntime,
        render_config: RenderConfig,
        window_width: u32,
        window_height: u32,
    ) -> Self {
        let number_choices = ctx.resolved.effective.qol.number_choices;
        let present_options = present_options_from_display(&ctx.resolved.effective.display);
        let config_path = ctx.resolved.config_path.path.clone();
        let state_path = window_state_path(&config_path);
        let persist_window = ctx.resolved.effective.display.window_persist
            && ctx.resolved.effective.display.mode == DisplayMode::Windowed
            && sidecar_allowed(&config_path, &ctx.game_root);
        Self {
            args: args.clone(),
            ctx,
            session,
            audio,
            menu: MainMenuState::new(),
            in_game: false,
            paused: false,
            pause_yes: false,
            status: None,
            hovered_dialogue_row: None,
            number_choices,
            held_keys: HashSet::new(),
            cursor_canvas: (0.0, 0.0),
            render_config,
            window_width,
            window_height,
            present_options,
            persist_window,
            window_state_path: state_path,
            window: None,
            instance: None,
            renderer: None,
            presenter: None,
            ui: None,
            world_resources: None,
            accumulated: Duration::ZERO,
            last_update: Instant::now(),
            game_ticks_elapsed: 0,
            saved_on_exit: false,
            exit_requested: false,
            outcome: None,
        }
    }

    fn create_windowed_renderer(&mut self, event_loop: &ActiveEventLoop) -> AppResult<()> {
        let monitors: Vec<MonitorRect> = event_loop
            .available_monitors()
            .map(|monitor| {
                let position = monitor.position();
                let size = monitor.size();
                MonitorRect::new(position.x, position.y, size.width, size.height)
            })
            .collect();
        let restore = if self.persist_window {
            load_window_placement(&self.window_state_path, &monitors)
        } else {
            None
        };
        let mut attributes = Window::default_attributes()
            .with_title(format!("OpenSoulbringer {}", crate::VERSION))
            .with_resizable(true);
        match self.ctx.resolved.effective.display.mode {
            DisplayMode::Borderless | DisplayMode::Fullscreen => {
                attributes = attributes.with_fullscreen(Some(Fullscreen::Borderless(None)));
            }
            DisplayMode::Windowed => {
                if let Some(placement) = restore {
                    attributes = attributes
                        .with_inner_size(PhysicalSize::new(placement.width, placement.height))
                        .with_position(PhysicalPosition::new(placement.x, placement.y));
                } else {
                    attributes = attributes.with_inner_size(LogicalSize::new(
                        f64::from(self.window_width),
                        f64::from(self.window_height),
                    ));
                }
            }
        }
        let window = event_loop
            .create_window(attributes)
            .map_err(|error| AppError::runtime(format!("failed to create window: {error}")))?;
        let window = Arc::new(window);
        let initial = window.inner_size();
        let width = initial.width.clamp(1, MAX_DIMENSION);
        let height = initial.height.clamp(1, MAX_DIMENSION);

        let mut failures = Vec::new();
        let mut created = None;
        for &kind in backend_order(self.render_config.backend) {
            let instance = instance_for_backend(kind);
            let surface = match instance.create_surface(window.clone()) {
                Ok(surface) => surface,
                Err(error) => {
                    failures.push(format!("{}: create surface failed: {error}", kind.as_str()));
                    continue;
                }
            };
            let options = wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                force_fallback_adapter: false,
                compatible_surface: Some(&surface),
                apply_limit_buckets: false,
            };
            let adapter = match block_on(instance.request_adapter(&options)) {
                Ok(adapter) => adapter,
                Err(error) => {
                    failures.push(format!("{}: {error}", kind.as_str()));
                    continue;
                }
            };
            let info = adapter.get_info();
            let Some(actual_backend) = backend_kind_from_wgpu(info.backend) else {
                failures.push(format!(
                    "{}: adapter '{}' reported unsupported backend {:?}",
                    kind.as_str(),
                    info.name,
                    info.backend
                ));
                continue;
            };
            let (device, queue) = match create_device(&adapter) {
                Ok(pair) => pair,
                Err(error) => {
                    failures.push(format!(
                        "{}: device request failed for '{}': {error}",
                        kind.as_str(),
                        info.name
                    ));
                    continue;
                }
            };
            let mut render_config = self.render_config.clone();
            render_config.output = crate::renderer::OutputMode::Windowed;
            let renderer = Renderer::from_parts(
                render_config,
                actual_backend,
                info.name,
                adapter,
                device,
                queue,
            );
            created = Some((instance, surface, renderer));
            break;
        }
        let Some((instance, surface, renderer)) = created else {
            return Err(AppError::runtime(format!(
                "no renderer adapter available for {:?}: {}",
                self.render_config.backend,
                failures.join("; ")
            )));
        };
        let mut renderer = renderer;
        let presenter = WindowPresenter::new_with_options(
            surface,
            &renderer,
            width,
            height,
            self.ctx.resolved.effective.display.vsync,
            self.present_options,
        )
        .map_err(|error| AppError::runtime(format!("window presenter failed: {error}")))?;

        match load_ui_assets_for_language(
            &mut renderer,
            &self.ctx.data_dir,
            self.ctx.resolved.effective.language.current,
        ) {
            Ok(assets) => self.ui = Some(assets),
            Err(reason) => {
                eprintln!("warning: UI assets unavailable, drawing placeholder UI: {reason}");
                self.ui = None;
            }
        }

        self.window = Some(window);
        self.instance = Some(instance);
        self.renderer = Some(renderer);
        self.presenter = Some(presenter);
        Ok(())
    }

    fn refresh_world_resources(&mut self) {
        if let (Some(renderer), Some(mut resources)) =
            (self.renderer.as_mut(), self.world_resources.take())
        {
            resources.release(renderer);
        }
        let Some(world) = self.session.map() else {
            return;
        };
        let pages = match WorldTilePages::load_for_world(world) {
            Ok(pages) => pages,
            Err(error) => {
                eprintln!("warning: cannot load level b16 pages, using color-coded tiles: {error}");
                WorldTilePages::empty(world.level_dir())
            }
        };
        if pages.page_count() == 0 {
            return;
        }
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        match WorldRenderResources::upload(renderer, &pages) {
            Ok(resources) => self.world_resources = Some(resources),
            Err(error) => {
                self.status = Some(format!("warning: world texture upload failed: {error}"));
            }
        }
    }

    fn start_new_game(&mut self, map: &str) {
        match self.session.load_map(map) {
            Ok(_) => {
                self.refresh_world_resources();
                self.enter_game();
            }
            Err(error) => {
                self.in_game = false;
                self.status = Some(format!("New Game failed for map '{map}': {error}"));
            }
        }
    }

    fn load_game_target(&mut self, target: &str) {
        match self.ctx.load_save_target(&mut self.session, target) {
            Ok(description) => {
                self.refresh_world_resources();
                self.status = None;
                self.enter_game();
                println!("window: loaded save {description}");
            }
            Err(error) => {
                self.in_game = false;
                self.status = Some(format!("Load Game failed: {error}"));
            }
        }
    }

    fn enter_game(&mut self) {
        self.in_game = true;
        self.paused = false;
        self.pause_yes = false;
        self.hovered_dialogue_row = None;
        self.held_keys.clear();
        self.accumulated = Duration::ZERO;
        self.last_update = Instant::now();
        self.game_ticks_elapsed = 0;
        self.saved_on_exit = false;
        if self
            .status
            .as_deref()
            .is_some_and(|line| line.starts_with("warning:"))
        {
            eprintln!("{}", self.status.as_deref().unwrap_or(""));
            self.status = None;
        } else {
            self.status = None;
        }
    }

    fn handle_menu_action(&mut self, action: Option<MainMenuAction>, event_loop: &ActiveEventLoop) {
        let Some(action) = action else {
            return;
        };
        match action {
            MainMenuAction::NewGame => {
                let map = self.args.map.clone().unwrap_or_else(|| "eriv".to_owned());
                self.start_new_game(&map);
            }
            MainMenuAction::LoadGame => {
                let target = match &self.args.load {
                    Some(target) => Some(target.clone()),
                    None => self.ctx.default_load_target(),
                };
                match target {
                    Some(target) => self.load_game_target(&target),
                    None => {
                        self.status = Some(
                            "Load Game: no save found under data\\save (use --load <slot-or-dir>)"
                                .to_owned(),
                        );
                    }
                }
            }
            MainMenuAction::Options => {
                self.status = Some(
                    "Options: edit config.toml through opensoulbringer-launcher; QoL defaults stay off."
                        .to_owned(),
                );
            }
            MainMenuAction::Credits => {
                self.status = Some(format!(
                    "OpenSoulbringer {} — clean-room Soulbringer engine reimplementation",
                    crate::VERSION
                ));
            }
            MainMenuAction::Quit => self.request_quit(event_loop),
        }
    }

    fn request_quit(&mut self, event_loop: &ActiveEventLoop) {
        if self.exit_requested {
            return;
        }
        self.exit_requested = true;
        if self.in_game && !self.saved_on_exit {
            let slot = self
                .session
                .game_snapshot()
                .save
                .loaded_slot
                .filter(|slot| (0..=4).contains(slot))
                .unwrap_or(-1);
            match self.ctx.save_session_slot(&mut self.session, slot, None) {
                Ok(dir) => {
                    self.saved_on_exit = true;
                    println!("window: saved on exit to {} (slot {slot})", dir.display());
                }
                Err(error) => {
                    eprintln!("error: save on exit failed: {error}");
                    self.outcome = Some(Err(error));
                    event_loop.exit();
                    return;
                }
            }
        }
        event_loop.exit();
    }

    fn handle_key(&mut self, event: &KeyEvent, event_loop: &ActiveEventLoop) {
        let PhysicalKey::Code(code) = event.physical_key else {
            return;
        };
        if event.state == ElementState::Released {
            self.held_keys.remove(&code);
            return;
        }
        // Pressed.
        if self.in_game && !self.paused {
            if is_movement_key(code) {
                self.held_keys.insert(code);
            }
        }
        if event.repeat {
            return;
        }
        if !self.in_game {
            match code {
                KeyCode::ArrowUp | KeyCode::KeyW => {
                    self.menu.key_up();
                }
                KeyCode::ArrowDown | KeyCode::KeyS => {
                    self.menu.key_down();
                }
                KeyCode::ArrowLeft | KeyCode::ArrowRight | KeyCode::KeyA | KeyCode::KeyD => {
                    self.menu.key_left_right();
                }
                KeyCode::Enter | KeyCode::NumpadEnter => {
                    let action = self.menu.key_enter();
                    self.handle_menu_action(action, event_loop);
                }
                KeyCode::Escape | KeyCode::Backspace => {
                    if self.menu.cancel_quit() {
                        self.status = None;
                    } else {
                        self.status = None;
                    }
                }
                _ => {}
            }
            return;
        }
        if self.paused {
            match code {
                KeyCode::Escape | KeyCode::KeyN => {
                    self.paused = false;
                    self.pause_yes = false;
                }
                KeyCode::ArrowLeft
                | KeyCode::ArrowRight
                | KeyCode::ArrowUp
                | KeyCode::ArrowDown
                | KeyCode::Tab => {
                    self.pause_yes = !self.pause_yes;
                }
                KeyCode::KeyY => {
                    self.request_quit(event_loop);
                }
                KeyCode::Enter | KeyCode::NumpadEnter => {
                    if self.pause_yes {
                        self.request_quit(event_loop);
                    } else {
                        self.paused = false;
                    }
                }
                _ => {}
            }
            return;
        }
        match code {
            KeyCode::Escape => {
                self.paused = true;
                self.pause_yes = false;
                self.held_keys.clear();
            }
            KeyCode::Space => {
                let _ = self.session.skip_speech();
            }
            KeyCode::Digit1
            | KeyCode::Digit2
            | KeyCode::Digit3
            | KeyCode::Digit4
            | KeyCode::Digit5
            | KeyCode::Digit6
            | KeyCode::Digit7
            | KeyCode::Digit8
            | KeyCode::Digit9
            | KeyCode::Numpad1
            | KeyCode::Numpad2
            | KeyCode::Numpad3
            | KeyCode::Numpad4
            | KeyCode::Numpad5
            | KeyCode::Numpad6
            | KeyCode::Numpad7
            | KeyCode::Numpad8
            | KeyCode::Numpad9 => {
                let row = digit_row(code);
                if self.session.dialogue().menu_active() {
                    if let Err(error) = self.session.choose_row(row) {
                        self.status = Some(format!("choice row {} failed: {error}", row + 1));
                    } else {
                        self.hovered_dialogue_row = None;
                    }
                }
            }
            _ => {}
        }
    }

    fn handle_mouse_click(&mut self, event_loop: &ActiveEventLoop) {
        let (cx, cy) = self.cursor_canvas;
        if !self.in_game {
            let action = self.menu.pointer_click(cx, cy);
            self.handle_menu_action(action, event_loop);
            return;
        }
        if self.paused {
            let yes = Rect::new(240.0, 210.0, 160.0, 36.0);
            let no = Rect::new(240.0, 258.0, 160.0, 36.0);
            if yes.contains(cx, cy) {
                self.request_quit(event_loop);
            } else if no.contains(cx, cy) {
                self.paused = false;
                self.pause_yes = false;
            }
            return;
        }
        if self.session.dialogue().menu_active() {
            let count = self.session.dialogue().choice_count();
            let hit =
                (0..count).find(|&index| UI_LAYOUT.dialogue.choice_row(index).contains(cx, cy));
            if let Some(row) = hit {
                if let Err(error) = self.session.choose_row(row) {
                    self.status = Some(format!("choice row {} failed: {error}", row + 1));
                } else {
                    self.hovered_dialogue_row = None;
                }
            }
        }
    }

    fn update_cursor_hover(&mut self) {
        let (cx, cy) = self.cursor_canvas;
        if !self.in_game {
            self.menu.pointer_move(cx, cy);
            return;
        }
        if self.session.dialogue().menu_active() {
            let count = self.session.dialogue().choice_count();
            self.hovered_dialogue_row =
                (0..count).find(|&index| UI_LAYOUT.dialogue.choice_row(index).contains(cx, cy));
        } else {
            self.hovered_dialogue_row = None;
        }
    }

    fn step_game_tick(&mut self) {
        if !self.in_game || self.paused {
            return;
        }
        let mut dx = 0.0f32;
        let mut dy = 0.0f32;
        if self.held_keys.contains(&KeyCode::ArrowLeft) || self.held_keys.contains(&KeyCode::KeyA) {
            dx -= 1.0;
        }
        if self.held_keys.contains(&KeyCode::ArrowRight) || self.held_keys.contains(&KeyCode::KeyD)
        {
            dx += 1.0;
        }
        if self.held_keys.contains(&KeyCode::ArrowUp) || self.held_keys.contains(&KeyCode::KeyW) {
            dy -= 1.0;
        }
        if self.held_keys.contains(&KeyCode::ArrowDown) || self.held_keys.contains(&KeyCode::KeyS) {
            dy += 1.0;
        }
        if dx != 0.0 || dy != 0.0 {
            let (step_x, step_y) = if dx != 0.0 && dy != 0.0 {
                let diagonal = MOVE_STEP_FIXED * std::f32::consts::FRAC_1_SQRT_2;
                (dx * diagonal, dy * diagonal)
            } else {
                (dx * MOVE_STEP_FIXED, dy * MOVE_STEP_FIXED)
            };
            self.session
                .move_player(step_x.round() as i32, step_y.round() as i32);
        }
        self.audio.advance_tick(&mut self.session);
        self.session.tick();
        self.game_ticks_elapsed = self.game_ticks_elapsed.saturating_add(1);
        if !self.session.dialogue().menu_active() {
            self.hovered_dialogue_row = None;
        }
    }

    fn render_frame(&mut self, event_loop: &ActiveEventLoop) {
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        if let Err(error) = renderer.begin_frame() {
            self.fail(error, event_loop);
            return;
        }
        let clear = if self.in_game {
            Color::rgb(12, 14, 20)
        } else {
            Color::rgb(8, 8, 12)
        };
        if let Err(error) = renderer.clear(clear) {
            self.fail(error, event_loop);
            return;
        }
        let draw_result = if !self.in_game {
            draw_menu_frame(
                renderer,
                self.ui.as_ref(),
                &self.menu,
                self.status.as_deref(),
            )
        } else {
            draw_game_frame(
                renderer,
                self.ui.as_ref(),
                &self.session,
                self.world_resources.as_ref(),
                self.paused,
                self.pause_yes,
                self.hovered_dialogue_row,
                self.number_choices,
                self.status.as_deref(),
            )
        };
        if let Err(message) = draw_result {
            self.fail_message(message, event_loop);
            return;
        }
        if let Err(error) = renderer.end_frame() {
            self.fail(error, event_loop);
            return;
        }
        if let Some(presenter) = self.presenter.as_mut() {
            if let Err(error) = presenter.present(renderer) {
                self.fail(error, event_loop);
            }
        }
    }

    fn fail(&mut self, error: RendererError, event_loop: &ActiveEventLoop) {
        self.fail_message(format!("renderer error: {error}"), event_loop);
    }

    fn fail_message(&mut self, message: String, event_loop: &ActiveEventLoop) {
        eprintln!("error: {message}");
        self.outcome = Some(Err(AppError::runtime(message)));
        self.exit_requested = true;
        event_loop.exit();
    }
}

impl ApplicationHandler for GameWindowApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.renderer.is_some() || self.outcome.is_some() {
            return;
        }
        if let Err(error) = self.create_windowed_renderer(event_loop) {
            eprintln!("error: {error}");
            self.outcome = Some(Err(error));
            event_loop.exit();
            return;
        }
        if let Some(window) = self.window.as_ref() {
            window.request_redraw();
        }
        if let Some(map) = self.args.map.clone() {
            self.start_new_game(&map);
            if self.args.auto_quit_after_ticks.is_some() && !self.in_game {
                if let Some(status) = self.status.clone() {
                    eprintln!("error: {status}");
                    self.outcome = Some(Err(AppError::runtime(status)));
                    event_loop.exit();
                    return;
                }
            }
        } else if let Some(target) = self.args.load.clone() {
            self.load_game_target(&target);
            if self.args.auto_quit_after_ticks.is_some() && !self.in_game {
                if let Some(status) = self.status.clone() {
                    eprintln!("error: {status}");
                    self.outcome = Some(Err(AppError::runtime(status)));
                    event_loop.exit();
                    return;
                }
            }
        } else if self.args.auto_quit_after_ticks.is_some() {
            self.start_new_game("eriv");
            if !self.in_game {
                if let Some(status) = self.status.clone() {
                    eprintln!("error: {status}");
                    self.outcome = Some(Err(AppError::runtime(status)));
                    event_loop.exit();
                    return;
                }
            }
        }
        self.last_update = Instant::now();
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        let Some(window) = self.window.as_ref() else {
            return;
        };
        if window.id() != window_id {
            return;
        }
        match event {
            WindowEvent::CloseRequested => {
                self.request_quit(event_loop);
            }
            WindowEvent::Resized(size) => {
                if size.width == 0 || size.height == 0 {
                    return;
                }
                let width = size.width.clamp(1, MAX_DIMENSION);
                let height = size.height.clamp(1, MAX_DIMENSION);
                let Some(renderer) = self.renderer.as_ref() else {
                    return;
                };
                // The offscreen frame stays at the configured render size; QoL
                // present options and resizes affect only the surface blit.
                if let Some(presenter) = self.presenter.as_mut() {
                    presenter.resize(renderer, width, height);
                }
                if let Some(window) = self.window.as_ref() {
                    window.request_redraw();
                }
            }
            WindowEvent::Focused(focused) => {
                self.audio.set_window_focus(focused);
                if self.audio.focus_mute_enabled() {
                    let wanted = self.audio.engine.volumes();
                    if self.session.audio().volumes() != wanted {
                        self.session.audio_mut().set_volumes(wanted);
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let window_size = self
                    .window
                    .as_ref()
                    .map(|window| {
                        let size = window.inner_size();
                        (size.width.max(1), size.height.max(1))
                    })
                    .unwrap_or((640, 480));
                let source_size = self
                    .renderer
                    .as_ref()
                    .map(Renderer::output_size)
                    .unwrap_or((640, 480));
                let position: PhysicalPosition<f64> = position;
                self.cursor_canvas = cursor_to_canvas(
                    (position.x, position.y),
                    source_size,
                    window_size,
                    self.present_options,
                );
                self.update_cursor_hover();
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                self.handle_mouse_click(event_loop);
            }
            WindowEvent::KeyboardInput { event, .. } => {
                self.handle_key(&event, event_loop);
                if let Some(window) = self.window.as_ref() {
                    window.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                self.render_frame(event_loop);
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.exit_requested || self.renderer.is_none() {
            return;
        }
        let now = Instant::now();
        let dt = now
            .duration_since(self.last_update)
            .min(Duration::from_millis(250));
        self.last_update = now;
        if self.in_game && !self.paused {
            self.accumulated += dt;
            let tick_dt = Duration::from_millis(TICK_MS);
            let mut steps = 0u32;
            while self.accumulated >= tick_dt && steps < 10 {
                self.accumulated -= tick_dt;
                self.step_game_tick();
                steps += 1;
            }
            if steps >= 10 {
                self.accumulated = Duration::ZERO;
            }
        } else {
            self.accumulated = Duration::ZERO;
        }
        if self.in_game
            && self
                .args
                .auto_quit_after_ticks
                .is_some_and(|max| self.game_ticks_elapsed >= max)
        {
            self.request_quit(event_loop);
            return;
        }
        if let Some(window) = self.window.as_ref() {
            window.request_redraw();
        }
        let frame_limit = self.ctx.resolved.effective.display.frame_limit;
        if let Some(frame_time) = frame_limit_interval(frame_limit) {
            event_loop.set_control_flow(ControlFlow::WaitUntil(now + frame_time));
        } else {
            event_loop.set_control_flow(ControlFlow::Poll);
        }
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        if self.persist_window {
            if let Some(window) = self.window.as_ref() {
                let size = window.inner_size();
                if let Ok(position) = window.outer_position() {
                    let placement = WindowPlacement {
                        x: position.x,
                        y: position.y,
                        width: size.width.clamp(1, MAX_DIMENSION),
                        height: size.height.clamp(1, MAX_DIMENSION),
                    };
                    if placement.has_valid_size() {
                        if let Err(error) =
                            save_window_placement(&self.window_state_path, placement)
                        {
                            eprintln!(
                                "warning: cannot save window placement {}: {error}",
                                self.window_state_path.display()
                            );
                        }
                    }
                }
            }
        }
        if let Some(renderer) = self.renderer.as_mut() {
            if let Some(assets) = self.ui.take() {
                assets.release(renderer);
            }
            if let Some(mut resources) = self.world_resources.take() {
                resources.release(renderer);
            }
        }
    }
}

fn is_movement_key(code: KeyCode) -> bool {
    matches!(
        code,
        KeyCode::ArrowLeft
            | KeyCode::ArrowRight
            | KeyCode::ArrowUp
            | KeyCode::ArrowDown
            | KeyCode::KeyW
            | KeyCode::KeyA
            | KeyCode::KeyS
            | KeyCode::KeyD
    )
}

fn digit_row(code: KeyCode) -> usize {
    match code {
        KeyCode::Digit1 | KeyCode::Numpad1 => 0,
        KeyCode::Digit2 | KeyCode::Numpad2 => 1,
        KeyCode::Digit3 | KeyCode::Numpad3 => 2,
        KeyCode::Digit4 | KeyCode::Numpad4 => 3,
        KeyCode::Digit5 | KeyCode::Numpad5 => 4,
        KeyCode::Digit6 | KeyCode::Numpad6 => 5,
        KeyCode::Digit7 | KeyCode::Numpad7 => 6,
        KeyCode::Digit8 | KeyCode::Numpad8 => 7,
        KeyCode::Digit9 | KeyCode::Numpad9 => 8,
        _ => 0,
    }
}

fn draw_box(renderer: &mut Renderer, rect: Rect, fill: Color, border: Color) -> Result<(), String> {
    if rect.is_empty() {
        return Ok(());
    }
    renderer
        .draw_ui_rect(rect, border)
        .map_err(|e| e.to_string())?;
    if rect.width > 2.0 && rect.height > 2.0 {
        renderer
            .draw_ui_rect(
                Rect::new(
                    rect.x + 1.0,
                    rect.y + 1.0,
                    rect.width - 2.0,
                    rect.height - 2.0,
                ),
                fill,
            )
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn draw_status_line(
    renderer: &mut Renderer,
    ui: Option<&TextUiAssets>,
    status: Option<&str>,
) -> Result<(), String> {
    let Some(text) = status else {
        return Ok(());
    };
    let rect = Rect::new(40.0, 430.0, 560.0, 36.0);
    draw_box(
        renderer,
        rect,
        Color::rgba(16, 14, 20, 230),
        Color::rgb(168, 138, 72),
    )?;
    if let Some(assets) = ui {
        let inner = Rect::new(
            rect.x + 6.0,
            rect.y + 4.0,
            rect.width - 12.0,
            rect.height - 8.0,
        );
        let _ = draw_role_text(
            renderer,
            assets,
            FontRole::Interface,
            640,
            text,
            inner,
            &TextStyle::centered().with_color(Color::WHITE),
        )
        .map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn draw_menu_frame(
    renderer: &mut Renderer,
    ui: Option<&TextUiAssets>,
    menu: &MainMenuState,
    status: Option<&str>,
) -> Result<(), String> {
    match ui {
        Some(assets) => {
            draw_main_menu_screen(renderer, assets, menu).map_err(|error| error.to_string())?;
        }
        None => {
            renderer
                .draw_ui_rect(Rect::new(0.0, 0.0, 640.0, 480.0), Color::rgb(18, 16, 24))
                .map_err(|error| error.to_string())?;
            for (index, item) in UI_LAYOUT.main_menu.items().iter().enumerate() {
                let selected = menu.selected_index() == Some(index);
                let hovered = menu.hovered_index() == Some(index);
                let fill = if selected {
                    Color::rgb(86, 70, 28)
                } else if hovered {
                    Color::rgb(52, 44, 30)
                } else {
                    Color::rgb(32, 28, 40)
                };
                draw_box(renderer, item.rect, fill, Color::rgb(168, 138, 72))?;
            }
            if menu.quit_confirm_open() {
                renderer
                    .draw_ui_rect(Rect::new(0.0, 0.0, 640.0, 480.0), Color::rgba(0, 0, 0, 140))
                    .map_err(|error| error.to_string())?;
                draw_box(
                    renderer,
                    Rect::new(200.0, 146.0, 240.0, 150.0),
                    Color::rgba(14, 12, 18, 240),
                    Color::rgb(168, 138, 72),
                )?;
                for (rect, selected) in [
                    (
                        UI_LAYOUT.main_menu.quit_yes,
                        menu.quit_confirm_yes_selected(),
                    ),
                    (
                        UI_LAYOUT.main_menu.quit_no,
                        !menu.quit_confirm_yes_selected(),
                    ),
                ] {
                    draw_box(
                        renderer,
                        rect,
                        if selected {
                            Color::rgb(86, 70, 28)
                        } else {
                            Color::rgb(24, 22, 30)
                        },
                        if selected {
                            Color::rgb(255, 238, 176)
                        } else {
                            Color::rgb(168, 138, 72)
                        },
                    )?;
                }
            }
        }
    }
    draw_status_line(renderer, ui, status)
}

fn compute_camera_view(
    snapshot: &WorldSnapshot,
    frame_width: f32,
    frame_height: f32,
    focus: Option<(f32, f32)>,
) -> WorldView {
    let map_w = snapshot.width.max(1) as f32;
    let map_h = snapshot.height.max(1) as f32;
    let fit_scale = (frame_width / map_w).min(frame_height / map_h);
    let scale = fit_scale.max(16.0);
    let total_w = map_w * scale;
    let total_h = map_h * scale;
    let (fx, fy) = focus.unwrap_or((0.0, 0.0));
    let mut origin_x = frame_width * 0.5 - (fx / 256.0) * scale;
    let mut origin_y = frame_height * 0.5 - (fy / 256.0) * scale;
    if total_w <= frame_width {
        origin_x = (frame_width - total_w) * 0.5;
    } else {
        origin_x = origin_x.clamp(frame_width - total_w, 0.0);
    }
    if total_h <= frame_height {
        origin_y = (frame_height - total_h) * 0.5;
    } else {
        origin_y = origin_y.clamp(frame_height - total_h, 0.0);
    }
    WorldView {
        origin_x,
        origin_y,
        scale,
    }
}

fn draw_fallback_dialogue(
    renderer: &mut Renderer,
    session: &GameSession,
    hovered_row: Option<usize>,
) -> Result<(), String> {
    if dialogue_view_from_session(session, hovered_row, false).is_none() {
        return Ok(());
    }
    renderer
        .draw_ui_rect(Rect::new(0.0, 0.0, 640.0, 480.0), Color::rgba(0, 0, 0, 140))
        .map_err(|error| error.to_string())?;
    let count = session.dialogue().choice_count();
    for index in 0..count {
        let row = UI_LAYOUT.dialogue.choice_row(index);
        let hovered = hovered_row == Some(index);
        draw_box(
            renderer,
            row,
            if hovered {
                Color::rgba(64, 50, 22, 235)
            } else {
                Color::rgba(0, 0, 0, 235)
            },
            if hovered {
                Color::rgb(255, 238, 176)
            } else {
                Color::rgb(168, 138, 72)
            },
        )?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_game_frame(
    renderer: &mut Renderer,
    ui: Option<&TextUiAssets>,
    session: &GameSession,
    world_resources: Option<&WorldRenderResources>,
    paused: bool,
    pause_yes: bool,
    hovered_dialogue_row: Option<usize>,
    number_choices: bool,
    status: Option<&str>,
) -> Result<(), String> {
    let snapshot = session
        .map_snapshot()
        .map_err(|error| format!("cannot snapshot active map: {error}"))?;
    let (frame_width, frame_height) = renderer.output_size();
    let player = session.entities().find_character_by_name("P");
    let focus = player.map(|character| {
        (
            f32::from(character.position.x),
            f32::from(character.position.y),
        )
    });
    let view = compute_camera_view(&snapshot, frame_width as f32, frame_height as f32, focus);
    draw_world_snapshot_view(renderer, &snapshot, world_resources, view)
        .map_err(|error| error.to_string())?;
    if let Some((fx, fy)) = focus {
        let (sx, sy) = view.world_to_frame(fx, fy);
        renderer
            .draw_screen_rect(
                Rect::new(sx - 4.0, sy - 4.0, 8.0, 8.0),
                Color::rgba(255, 238, 176, 255),
            )
            .map_err(|error| error.to_string())?;
        renderer
            .draw_screen_rect(
                Rect::new(sx - 1.5, sy - 1.5, 3.0, 3.0),
                Color::rgb(30, 60, 200),
            )
            .map_err(|error| error.to_string())?;
    }
    if ui.is_some() {
        draw_session_overlays(renderer, session, ui, hovered_dialogue_row, number_choices)?;
    } else {
        draw_fallback_dialogue(renderer, session, hovered_dialogue_row)?;
    }
    draw_status_line(renderer, ui, status)?;
    if paused {
        renderer
            .draw_ui_rect(Rect::new(0.0, 0.0, 640.0, 480.0), Color::rgba(0, 0, 0, 150))
            .map_err(|error| error.to_string())?;
        draw_box(
            renderer,
            Rect::new(190.0, 140.0, 260.0, 190.0),
            Color::rgba(14, 12, 18, 240),
            Color::rgb(168, 138, 72),
        )?;
        draw_box(
            renderer,
            Rect::new(240.0, 210.0, 160.0, 36.0),
            if pause_yes {
                Color::rgba(86, 70, 28, 240)
            } else {
                Color::rgba(24, 22, 30, 240)
            },
            if pause_yes {
                Color::rgb(255, 238, 176)
            } else {
                Color::rgb(168, 138, 72)
            },
        )?;
        draw_box(
            renderer,
            Rect::new(240.0, 258.0, 160.0, 36.0),
            if !pause_yes {
                Color::rgba(86, 70, 28, 240)
            } else {
                Color::rgba(24, 22, 30, 240)
            },
            if !pause_yes {
                Color::rgb(255, 238, 176)
            } else {
                Color::rgb(168, 138, 72)
            },
        )?;
        if let Some(assets) = ui {
            let _ = draw_role_text(
                renderer,
                assets,
                FontRole::MainMenu,
                640,
                "PAUSED",
                Rect::new(190.0, 155.0, 260.0, 30.0),
                &TextStyle::centered().with_color(Color::rgb(255, 238, 176)),
            )
            .map_err(|error| error.to_string())?;
            let _ = draw_role_text(
                renderer,
                assets,
                FontRole::Interface,
                640,
                "Save and quit?",
                Rect::new(190.0, 185.0, 260.0, 20.0),
                &TextStyle::centered().with_color(Color::WHITE),
            )
            .map_err(|error| error.to_string())?;
            let _ = draw_role_text(
                renderer,
                assets,
                FontRole::Interface,
                640,
                "Yes",
                Rect::new(240.0, 218.0, 160.0, 22.0),
                &TextStyle::centered().with_color(Color::WHITE),
            )
            .map_err(|error| error.to_string())?;
            let _ = draw_role_text(
                renderer,
                assets,
                FontRole::Interface,
                640,
                "No",
                Rect::new(240.0, 266.0, 160.0, 22.0),
                &TextStyle::centered().with_color(Color::WHITE),
            )
            .map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

/// Public helper for tests/manual diagnostics: return the default save target
/// path for a configured save directory and slot.
pub fn default_save_dir_for_tests(ctx: &AppContext, slot: i32) -> PathBuf {
    ctx.slot_paths(slot).slot_dir
}
