//! Render one full `render3d` frame: terrain, `.ob` objects, character
//! sprites, snow overlay, HUD, and cursor.
//!
//! Usage:
//!   cargo run --example render3d_scene -- <data-root> <map-id> <output.png>
//!       [--camera default|save|capture|saved <path>|camdat <name>|cam <ex ey ez tx ty tz>]
//!       [--no-objects] [--no-hud] [--no-snow] [--no-character]
//!       [--character-profile <dir>] [--character-code <code>]
//!       [--character-anchor <x> <y>] [--character-height <px>]
//!       [--character-rotation <rad>] [--character-elevation <rad>]
//!       [--no-rgb565] [--no-shade] [--no-fade] [--no-winding-cull]
//!       [--width N --height N]

use std::path::PathBuf;

use opensoulbringer::render3d::{
    Camera, CharacterPose, FullFrameOptions, HudState, Projection, SnowOptions, cam_dat_camera,
    capture_camera, default_camera, render_full_frame, save_camera_from_file,
    save_camera_from_slot,
};
use opensoulbringer::world::WorldMap;

enum CameraSpec {
    Default,
    Save,
    Capture,
    SavedFile(PathBuf),
    CamDat(String),
    Cam([f32; 3], [f32; 3]),
}

fn main() {
    if let Err(message) = run() {
        eprintln!("error: {message}");
        std::process::exit(1);
    }
}

fn parse_float(value: &str) -> Result<f32, String> {
    value
        .parse::<f32>()
        .map_err(|_| format!("invalid number '{value}'"))
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut positionals: Vec<String> = Vec::new();
    let mut camera_spec = CameraSpec::Capture;
    let mut width = 640u32;
    let mut height = 480u32;
    let mut draw_objects = true;
    let mut hud = Some(HudState::reference_arrival());
    let mut snow = SnowOptions::default();
    let mut character = true;
    let mut character_profile: Option<PathBuf> = None;
    let mut character_code = "ER1".to_owned();
    let mut character_anchor = [267.0f32, 293.0];
    let mut character_height = 64.0f32;
    let mut character_rotation = std::f32::consts::PI;
    let mut character_elevation = 1.9635f32;
    let mut rgb565 = true;
    let mut shade = opensoulbringer::render3d::ShadeOptions::retail();
    let mut winding_cull = true;
    let mut index = 0usize;
    while index < args.len() {
        match args[index].as_str() {
            "--camera" if index + 1 < args.len() => {
                let mode = args[index + 1].as_str();
                index += 2;
                match mode {
                    "default" => camera_spec = CameraSpec::Default,
                    "save" => camera_spec = CameraSpec::Save,
                    "capture" => camera_spec = CameraSpec::Capture,
                    "saved" => {
                        let path = args
                            .get(index)
                            .ok_or_else(|| "missing path after --camera saved".to_owned())?;
                        camera_spec = CameraSpec::SavedFile(PathBuf::from(path));
                        index += 1;
                    }
                    "camdat" => {
                        let name = args
                            .get(index)
                            .ok_or_else(|| "missing name after --camera camdat".to_owned())?;
                        camera_spec = CameraSpec::CamDat(name.clone());
                        index += 1;
                    }
                    "cam" => {
                        if index + 6 > args.len() {
                            return Err("--camera cam needs 6 numbers".to_owned());
                        }
                        let mut values = [0.0f32; 6];
                        for (slot, value) in values.iter_mut().zip(&args[index..index + 6]) {
                            *slot = parse_float(value)?;
                        }
                        camera_spec = CameraSpec::Cam(
                            [values[0], values[1], values[2]],
                            [values[3], values[4], values[5]],
                        );
                        index += 6;
                    }
                    other => return Err(format!("unknown camera mode '{other}'")),
                }
            }
            "--width" if index + 1 < args.len() => {
                width = args[index + 1]
                    .parse()
                    .map_err(|_| "invalid --width".to_owned())?;
                index += 2;
            }
            "--height" if index + 1 < args.len() => {
                height = args[index + 1]
                    .parse()
                    .map_err(|_| "invalid --height".to_owned())?;
                index += 2;
            }
            "--no-objects" => {
                draw_objects = false;
                index += 1;
            }
            "--no-hud" => {
                hud = None;
                index += 1;
            }
            "--no-snow" => {
                snow.enabled = false;
                index += 1;
            }
            "--no-character" => {
                character = false;
                index += 1;
            }
            "--character-profile" if index + 1 < args.len() => {
                character_profile = Some(PathBuf::from(&args[index + 1]));
                index += 2;
            }
            "--character-code" if index + 1 < args.len() => {
                character_code = args[index + 1].clone();
                index += 2;
            }
            "--character-anchor" if index + 2 < args.len() => {
                character_anchor = [
                    parse_float(&args[index + 1])?,
                    parse_float(&args[index + 2])?,
                ];
                index += 3;
            }
            "--character-height" if index + 1 < args.len() => {
                character_height = parse_float(&args[index + 1])?;
                index += 2;
            }
            "--character-rotation" if index + 1 < args.len() => {
                character_rotation = parse_float(&args[index + 1])?;
                index += 2;
            }
            "--character-elevation" if index + 1 < args.len() => {
                character_elevation = parse_float(&args[index + 1])?;
                index += 2;
            }
            "--no-rgb565" => {
                rgb565 = false;
                index += 1;
            }
            "--no-shade" => {
                shade = opensoulbringer::render3d::ShadeOptions::disabled();
                index += 1;
            }
            "--no-fade" => {
                shade.fade = false;
                shade.enabled = true;
                index += 1;
            }
            "--no-winding-cull" => {
                winding_cull = false;
                index += 1;
            }
            value if value.starts_with("--") => {
                return Err(format!("unknown option '{value}'"));
            }
            value => {
                positionals.push(value.to_owned());
                index += 1;
            }
        }
    }
    if positionals.len() != 3 {
        return Err("usage: render3d_scene <data-root> <map-id> <output.png>".to_owned());
    }
    let data_root = PathBuf::from(&positionals[0]);
    let map_id = &positionals[1];
    let output = PathBuf::from(&positionals[2]);
    let world = WorldMap::load_identifier(&data_root, map_id, None)
        .map_err(|err| format!("cannot load map '{map_id}': {err}"))?;
    let camera: Camera = match camera_spec {
        CameraSpec::Default => default_camera(&world),
        CameraSpec::Save => save_camera_from_slot(&data_root, -1)
            .map_err(|err| format!("cannot load save-1 camera: {err}"))?,
        CameraSpec::Capture => capture_camera(),
        CameraSpec::SavedFile(path) => {
            save_camera_from_file(&path).map_err(|err| format!("cannot load save camera: {err}"))?
        }
        CameraSpec::CamDat(name) => cam_dat_camera(world.level_dir(), &name)
            .map_err(|err| format!("cannot read cam.dat: {err}"))?
            .ok_or_else(|| format!("cam.dat has no preset '{name}'"))?,
        CameraSpec::Cam(eye, target) => Camera::new(eye, target),
    };
    let _ = character_height;
    let character_pose = if character {
        let profile_dir = character_profile.unwrap_or_else(|| {
            let brigand = world.level_dir().join(&character_code).join("Brigand1");
            if brigand.is_dir() {
                brigand
            } else {
                world.level_dir().join(&character_code).join("Hammer")
            }
        });
        let rotated_camera = camera.rotated();
        let projection = Projection::for_output(rotated_camera, width, height);
        let ground_z = world
            .height_at(
                camera.target[0].round() as i32,
                camera.target[1].round() as i32,
            )
            .map(|height| height as f32)
            .unwrap_or(camera.target[2]);
        let anchor_x = character_anchor[0] * width as f32 / 640.0;
        let anchor_y = character_anchor[1] * height as f32 / 480.0;
        let position = projection
            .invert_on_height_plane(anchor_x, anchor_y, ground_z)
            .unwrap_or(camera.target);
        Some(CharacterPose {
            profile_dir,
            pages_code: character_code.clone(),
            rotation: character_rotation,
            elevation: character_elevation,
            position,
        })
    } else {
        None
    };
    let options = FullFrameOptions {
        width,
        height,
        shade,
        draw_objects,
        character: character_pose,
        hud,
        snow,
        rgb565_output: rgb565,
        ..FullFrameOptions::default()
    };
    let _ = winding_cull;
    let (frame, stats) = render_full_frame(&data_root, &world, camera, &options)
        .map_err(|err| format!("full render failed: {err}"))?;
    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
    }
    frame
        .save_png(&output)
        .map_err(|err| format!("cannot write {}: {err}", output.display()))?;
    println!(
        "wrote {} ({}x{}, terrain tris={}, object tris={}, sprite quads={}, snow={}, hud={}, rgb565={})",
        output.display(),
        frame.width(),
        frame.height(),
        stats.terrain.triangles_emitted,
        stats.objects.triangles_emitted,
        stats.sprites_drawn,
        stats.snow_particles,
        stats.hud_drawn,
        stats.rgb565_output
    );
    Ok(())
}
