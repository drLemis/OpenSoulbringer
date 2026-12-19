//! Render headless 640 x 480 PNG previews of the Phase 6 P6.1 UI screens
//! (load/save, options, inventory, journal, pause, credits, message popup)
//! using original game fonts/data.
//!
//! Usage:
//!   cargo run --example ui_screens_demo -- [--data <game root or data dir>] [--out <dir>]
//!
//! `SOULBRINGER_GAME_DIR` may point at the game root or the `data/` folder.
//! Output defaults to `captures/ui/` (gitignored). The original installation is
//! only read, never written.

use std::fs;
use std::path::{Path, PathBuf};

use opensoulbringer::app::common::AppContext;
use opensoulbringer::app::inventory_view::InventoryViewOptions;
use opensoulbringer::app::screens::{
    CreditsState, InventoryState, JournalState, MessageState, OptionsState, PauseState,
    SaveSlotInfo, SlotListPurpose, SlotListState, SlotStatus, credits_screen_view,
    inventory_entry_count, inventory_view_from_session, journal_view_from_session, list_save_slots,
    message_popup_view, options_screen_view, pause_screen_view, slot_list_screen_view,
};
use opensoulbringer::config::{CliOverrides, QolSection};
use opensoulbringer::renderer::{Color, Rect, RenderConfig, Renderer, RgbaFrame};
use opensoulbringer::session::GameSession;
use opensoulbringer::text::{
    TextUiAssets, draw_credits_screen, draw_inventory_screen, draw_journal_screen,
    draw_message_popup, draw_options_screen, draw_pause_screen, draw_screen_background,
    draw_slot_list_screen,
};

fn default_data_root() -> Option<PathBuf> {
    if let Ok(root) = std::env::var("SOULBRINGER_GAME_DIR") {
        let root = PathBuf::from(root);
        if root.join("magc.fnt").is_file() || root.join("data").join("magc.fnt").is_file() {
            return Some(root);
        }
    }
    for candidate in [
        r"E:\SteamLibrary\steamapps\common\Soulbringer",
        r"C:\Program Files (x86)\Steam\steamapps\common\Soulbringer",
    ] {
        let root = PathBuf::from(candidate);
        if root.join("data").join("magc.fnt").is_file() {
            return Some(root);
        }
    }
    None
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mut data_root: Option<PathBuf> = None;
    let mut out_dir = PathBuf::from("captures/ui");
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--data" => data_root = args.next().map(PathBuf::from),
            "--out" => {
                if let Some(value) = args.next() {
                    out_dir = PathBuf::from(value);
                }
            }
            "-h" | "--help" => {
                println!("usage: ui_screens_demo [--data <game root or data dir>] [--out <dir>]");
                return;
            }
            other => {
                eprintln!("error: unknown argument {other}");
                std::process::exit(2);
            }
        }
    }
    let data_root = match data_root.or_else(default_data_root) {
        Some(dir) => dir,
        None => {
            eprintln!("error: set SOULBRINGER_GAME_DIR or pass --data <game root or data dir>");
            std::process::exit(1);
        }
    };
    if let Err(error) = run(&data_root, &out_dir) {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}

fn sample_slots(include_quicksave: bool) -> Vec<SaveSlotInfo> {
    let mut slots = vec![
        SaveSlotInfo {
            slot: 0,
            quicksave: false,
            name: "eriv slot 1".to_owned(),
            timestamp: 1_732_000_000,
            area: "eriv".to_owned(),
            map: "east.map".to_owned(),
            status: SlotStatus::Valid,
            occupied: true,
        },
        SaveSlotInfo {
            slot: 1,
            quicksave: false,
            name: "(empty)".to_owned(),
            timestamp: 0,
            area: String::new(),
            map: String::new(),
            status: SlotStatus::Empty,
            occupied: false,
        },
        SaveSlotInfo {
            slot: 2,
            quicksave: false,
            name: "Broken save".to_owned(),
            timestamp: 1_732_000_100,
            area: String::new(),
            map: String::new(),
            status: SlotStatus::Corrupt(
                "s_main.sav: bad marker at offset 0x0: expected HEADER, found junk".to_owned(),
            ),
            occupied: true,
        },
        SaveSlotInfo {
            slot: 3,
            quicksave: false,
            name: "(empty)".to_owned(),
            timestamp: 0,
            area: String::new(),
            map: String::new(),
            status: SlotStatus::Empty,
            occupied: false,
        },
        SaveSlotInfo {
            slot: 4,
            quicksave: false,
            name: "(empty)".to_owned(),
            timestamp: 0,
            area: String::new(),
            map: String::new(),
            status: SlotStatus::Empty,
            occupied: false,
        },
    ];
    if include_quicksave {
        slots.push(SaveSlotInfo {
            slot: opensoulbringer::save::QUICKSAVE_SLOT,
            quicksave: true,
            name: "Quicksave".to_owned(),
            timestamp: 1_732_000_200,
            area: "eriv".to_owned(),
            map: "east.map".to_owned(),
            status: SlotStatus::Valid,
            occupied: true,
        });
    }
    slots
}

fn render_frame(
    renderer: &mut Renderer,
    draw: impl FnOnce(&mut Renderer) -> Result<(), opensoulbringer::text::TextError>,
) -> Result<RgbaFrame, Box<dyn std::error::Error>> {
    renderer.begin_frame()?;
    renderer.clear(Color::rgb(12, 14, 20))?;
    draw(renderer)?;
    Ok(renderer.end_frame()?)
}

fn run(data_root: &Path, out_dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir_all(out_dir)?;
    let ctx = AppContext::from_cli(CliOverrides {
        data_root: Some(data_root.to_path_buf()),
        ..CliOverrides::default()
    })?;
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480))?;
    let assets = TextUiAssets::load(&mut renderer, &ctx.data_dir)?;
    println!(
        "loaded {} fonts, {} font pages, {} UI textures, {} localized keys from {}",
        assets.fonts.len(),
        assets.atlas.len(),
        assets.textures.len(),
        assets.localizer.len(),
        ctx.data_dir.display()
    );

    // Try to load original save-1 (auto slot -1) or menu slot 1 read-only for
    // realistic inventory/journal content. Any failure falls back to a fresh
    // eriv session plus sample data.
    let mut session: GameSession = ctx.create_session(0)?;
    let mut loaded_original = false;
    if session.load_slot(-1).is_ok() || session.load_slot(1).is_ok() {
        loaded_original = true;
    } else if session.load_map("eriv").is_err() {
        session.load_map("demo")?;
    }
    let long_quest_body = concat!(
        "The Ferryman, Allis Ham, asks for help driving the brigand away from the road. ",
        "Trace the cart tracks north past the old milestone, question the woodcutter at the ",
        "fork, and return with word of the camp before nightfall. This long sample entry ",
        "wraps across many lines so the journal detail pane scrollbar and left/right body ",
        "scrolling can be previewed in the demo capture.\n\n",
        "Follow the east bank of the stream until the standing stones, then climb the ridge ",
        "and watch the smoke from the treeline. Mark the camp on the map, avoid the patrols, ",
        "and report back to the ferry landing with the details of what was found there. ",
        "The remaining lines exist so a single entry fills more than one screen of text ",
        "inside the original qst tile field."
    );
    let long_completed_body = concat!(
        "Completed sample quest: the missing ledger was recovered from the cellar beneath ",
        "the mill. The miller confirmed the pages were intact and paid the promised reward, ",
        "so this entry stays in the journal with its title struck through. ",
        "Extra text keeps the completed body long as well, so switching to the completed ",
        "entry still exercises body wrapping and scroll clamping in the detail pane. ",
        "The quest is marked complete with QLRemove and remains visible in the list."
    );
    let has_active_sample = session
        .quest_log()
        .entries()
        .iter()
        .any(|entry| entry.id == "ql_sample_active");
    let has_completed_sample = session
        .quest_log()
        .entries()
        .iter()
        .any(|entry| entry.id == "ql_sample_completed");
    if !has_active_sample {
        let _ = session.execute_action(
            "QLAdd",
            &["ql_sample_active", "Drive Off Brigand", long_quest_body],
        );
    }
    if !has_completed_sample {
        let _ = session.execute_action(
            "QLAdd",
            &[
                "ql_sample_completed",
                "Recover The Miller's Ledger",
                long_completed_body,
            ],
        );
        let _ = session.execute_action("QLRemove", &["ql_sample_completed"]);
    }
    println!(
        "session: {}{} characters, quest entries {}",
        if loaded_original {
            "loaded original save; "
        } else {
            "fresh session; "
        },
        session.game_snapshot().inventory.characters.len(),
        session.quest_log().len()
    );

    // Load Game screen: use the real save listing when it has valid rows,
    // otherwise show clearly labelled sample rows.
    let real_load_slots = list_save_slots(&ctx, SlotListPurpose::LoadGame);
    let load_slots = if real_load_slots.iter().any(SaveSlotInfo::is_valid) {
        real_load_slots
    } else {
        sample_slots(true)
    };
    let mut load_state = SlotListState::for_load(load_slots);
    if let Some(index) = load_state
        .slots
        .iter()
        .position(|slot| !slot.is_valid() && !matches!(slot.status, SlotStatus::Empty))
    {
        load_state.select_index(index);
    }
    let load_view = slot_list_screen_view(&load_state, SlotListPurpose::LoadGame);
    let frame = render_frame(&mut renderer, |r| {
        draw_slot_list_screen(r, &assets, &load_view)
    })?;
    save(&frame, out_dir, "load_game.png")?;

    // Save Game screen with overwrite confirmation on the occupied slot.
    let mut save_state = SlotListState::for_save(sample_slots(false));
    save_state.select_index(0);
    save_state.overwrite = Some(opensoulbringer::app::screens::OverwriteState {
        slot: 0,
        yes_selected: true,
    });
    let save_view = slot_list_screen_view(&save_state, SlotListPurpose::SaveGame);
    let frame = render_frame(&mut renderer, |r| {
        draw_slot_list_screen(r, &assets, &save_view)
    })?;
    save(&frame, out_dir, "save_game_overwrite.png")?;

    // Options summary from the resolved settings.
    let options = OptionsState::from_settings(&ctx.resolved.effective);
    let options_view = options_screen_view(&options);
    let frame = render_frame(&mut renderer, |r| {
        draw_options_screen(r, &assets, &options_view)
    })?;
    save(&frame, out_dir, "options.png")?;

    // Inventory overlay over a dark backdrop.
    let qol = QolSection::default();
    let inventory_options = InventoryViewOptions::from_qol(&qol);
    let state0 = InventoryState::new(None, 0);
    let row_count = inventory_entry_count(&session, &state0, &inventory_options);
    let inventory_state = InventoryState::new(None, row_count);
    let inventory_view =
        inventory_view_from_session(&session, &inventory_state, &inventory_options, false);
    let frame = render_frame(&mut renderer, |r| {
        r.draw_ui_rect(Rect::new(0.0, 0.0, 640.0, 480.0), Color::rgb(30, 34, 40))
            .map_err(|error| opensoulbringer::text::TextError::Renderer(error.to_string()))?;
        draw_inventory_screen(r, &assets, &inventory_view)
    })?;
    save(&frame, out_dir, "inventory.png")?;

    // Journal overlay over a dark backdrop.
    let journal_state = JournalState::new(session.quest_log().len());
    let journal_view = journal_view_from_session(&session, &journal_state);
    let frame = render_frame(&mut renderer, |r| {
        r.draw_ui_rect(Rect::new(0.0, 0.0, 640.0, 480.0), Color::rgb(30, 34, 40))
            .map_err(|error| opensoulbringer::text::TextError::Renderer(error.to_string()))?;
        draw_journal_screen(r, &assets, &journal_view)
    })?;
    save(&frame, out_dir, "journal.png")?;

    // Pause menu and quit confirmation.
    let pause_state = PauseState::new();
    let pause_view = pause_screen_view(&pause_state);
    let frame = render_frame(&mut renderer, |r| {
        draw_pause_screen(r, &assets, &pause_view)
    })?;
    save(&frame, out_dir, "pause.png")?;
    let mut confirm_state = PauseState::new();
    confirm_state.start_quit_confirm();
    let confirm_view = pause_screen_view(&confirm_state);
    let frame = render_frame(&mut renderer, |r| {
        draw_pause_screen(r, &assets, &confirm_view)
    })?;
    save(&frame, out_dir, "pause_quit_confirm.png")?;

    // Credits/About.
    let credits_view = credits_screen_view(&CreditsState::from_context(
        &ctx.resolved.effective,
        &ctx.game_root,
    ));
    let frame = render_frame(&mut renderer, |r| {
        draw_credits_screen(r, &assets, &credits_view)
    })?;
    save(&frame, out_dir, "credits.png")?;

    // Error popup over the load screen.
    let message_view = message_popup_view(&MessageState::new(
        "Error loading game!",
        "Slot 3: s_main.sav: bad marker at offset 0x0: expected HEADER, found junk",
    ));
    let frame = render_frame(&mut renderer, |r| {
        draw_screen_background(r)?;
        draw_message_popup(r, &assets, &message_view)
    })?;
    save(&frame, out_dir, "message_error.png")?;

    assets.release(&mut renderer);
    println!(
        "released all GPU textures; remaining {}",
        renderer.texture_count()
    );
    Ok(())
}

fn save(frame: &RgbaFrame, out_dir: &Path, name: &str) -> Result<(), Box<dyn std::error::Error>> {
    let path = out_dir.join(name);
    frame.save_png(&path)?;
    println!("wrote {}", path.display());
    Ok(())
}
