//! Render headless 640 x 480 main-menu, HUD, and dialogue mock frames using
//! original game data.
//!
//! Usage:
//!   cargo run --example text_demo -- [--data <game data dir>] [--out <dir>]
//!
//! `SOULBRINGER_GAME_DIR` may point at the game root (containing `data/`) or
//! directly at the `data/` directory. Output defaults to `captures/text/`.

use std::fs;
use std::path::{Path, PathBuf};

use opensoulbringer::renderer::{RenderConfig, Renderer};
use opensoulbringer::text::{
    DialogueView, HudView, MainMenuState, TextUiAssets, render_dialogue_frame, render_hud_frame,
    render_main_menu_frame,
};

fn find_case_insensitive(dir: &Path, name: &str) -> Option<PathBuf> {
    let direct = dir.join(name);
    if direct.is_file() {
        return Some(direct);
    }
    let target = name.to_ascii_lowercase();
    fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .find_map(|entry| {
            let path = entry.path();
            (path.is_file()
                && path
                    .file_name()
                    .and_then(|file_name| file_name.to_str())
                    .is_some_and(|file_name| file_name.to_ascii_lowercase() == target))
            .then_some(path)
        })
}

fn default_data_dir() -> Option<PathBuf> {
    if let Ok(root) = std::env::var("SOULBRINGER_GAME_DIR") {
        let root = PathBuf::from(root);
        if root.join("magc.fnt").is_file() {
            return Some(root);
        }
        if root.join("data").join("magc.fnt").is_file() {
            return Some(root.join("data"));
        }
        return Some(root);
    }
    for candidate in [
        r"E:\SteamLibrary\steamapps\common\Soulbringer",
        r"C:\Program Files (x86)\Steam\steamapps\common\Soulbringer",
    ] {
        let root = PathBuf::from(candidate);
        if root.join("data").join("magc.fnt").is_file() {
            return Some(root.join("data"));
        }
    }
    None
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mut data_dir: Option<PathBuf> = None;
    let mut out_dir = PathBuf::from("captures/text");
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--data" => {
                data_dir = args.next().map(PathBuf::from);
            }
            "--out" => {
                if let Some(value) = args.next() {
                    out_dir = PathBuf::from(value);
                }
            }
            "-h" | "--help" => {
                println!("usage: text_demo [--data <game data dir>] [--out <dir>]");
                return;
            }
            other => {
                eprintln!("error: unknown argument {other}");
                std::process::exit(2);
            }
        }
    }
    let data_dir = match data_dir.or_else(default_data_dir) {
        Some(dir) => dir,
        None => {
            eprintln!("error: set SOULBRINGER_GAME_DIR or pass --data <data dir>");
            std::process::exit(1);
        }
    };
    if let Err(err) = run(&data_dir, &out_dir) {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}

fn run(data_dir: &Path, out_dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    if !out_dir.exists() {
        fs::create_dir_all(out_dir)?;
    }
    let config = RenderConfig::headless(640, 480);
    let mut renderer = Renderer::new(&config)?;
    let assets = TextUiAssets::load(&mut renderer, data_dir)?;
    println!(
        "loaded {} fonts, {} font pages, {} UI textures, {} localized keys",
        assets.fonts.len(),
        assets.atlas.len(),
        assets.textures.len(),
        assets.localizer.len()
    );

    // Main menu: default New Game selection and Quit confirmation states.
    // The original 640x480 capture shows the same label colours for every
    // row, so the selected index only drives the quit prompt state.
    let state = MainMenuState::with_selected(0);
    let frame = render_main_menu_frame(&mut renderer, &assets, &state)?;
    let path = out_dir.join("main_menu.png");
    frame.save_png(&path)?;
    println!("wrote {}", path.display());

    let mut quit_state = MainMenuState::with_selected(4);
    let _ = quit_state.activate_selected();
    let frame = render_main_menu_frame(&mut renderer, &assets, &quit_state)?;
    let path = out_dir.join("main_menu_quit.png");
    frame.save_png(&path)?;
    println!("wrote {}", path.display());

    // HUD mock.
    let mut hud = HudView::new(1.0, 0.7);
    hud.enemy_health = Some(0.55);
    hud.message = Some(assets.localizer.resolve_owned("e_pan227"));
    let frame = render_hud_frame(&mut renderer, &assets, &hud)?;
    let path = out_dir.join("hud.png");
    frame.save_png(&path)?;
    println!("wrote {}", path.display());

    // Dialogue mock with optional real portrait page (`ports/ASH.bin`).
    let mut dialogue =
        DialogueView::new("ah0001").with_choices(&["e_optlso", "e_optlsn", "e_optqut"]);
    dialogue.hovered_choice = Some(0);
    let portrait = find_case_insensitive(&data_dir.join("ports"), "ash.bin");
    let mut portrait_texture = None;
    if let Some(portrait_path) = portrait {
        match assets.upload_palette_page(&mut renderer, &portrait_path) {
            Ok(texture) => {
                dialogue.portrait_texture = Some(texture);
                portrait_texture = Some(texture);
            }
            Err(err) => println!("portrait skipped: {err}"),
        }
    }
    let frame = render_dialogue_frame(&mut renderer, &assets, &dialogue)?;
    let path = out_dir.join("dialogue.png");
    frame.save_png(&path)?;
    println!("wrote {}", path.display());
    if let Some(texture) = portrait_texture {
        renderer.release_texture(texture)?;
    }

    assets.release(&mut renderer);
    println!(
        "released all GPU textures; remaining {}",
        renderer.texture_count()
    );
    Ok(())
}
