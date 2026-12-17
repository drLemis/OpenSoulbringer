//! Render `eriv` terrain with the original oblique camera projection.
//!
//! Usage:
//!   cargo run --example render3d_terrain -- <data-root> <map-id> <output.png>
//!       [--camera default|save|saved <path>|cam <ex> <ey> <ez> <tx> <ty> <tz>]
//!       [--no-shade] [--no-fade] [--no-winding-cull] [--width N --height N]
//!
//! `save` reads `save/save-1/s_main.sav`; `saved <path>` reads an explicit
//! `s_main.sav`; `cam` takes the six eye/target coordinates in world units.

use std::collections::BTreeSet;
use std::path::PathBuf;

use opensoulbringer::render3d::{
    Camera, Projection, ScreenMapping, ShadeOptions, TerrainRenderOptions, cam_dat_camera,
    default_camera, render_terrain, save_camera_from_file, save_camera_from_slot,
};
use opensoulbringer::world::WorldMap;

enum CameraSpec {
    Default,
    Save,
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

fn usage() -> &'static str {
    "usage: render3d_terrain <data-root> <map-id> <output.png> \
     [--camera default|save|saved <path>|camdat <name>|cam <ex ey ez tx ty tz>] \
     [--no-shade] [--no-fade] [--no-winding-cull] [--width N --height N]"
}

fn parse_float(value: &str) -> Result<f32, String> {
    value
        .parse::<f32>()
        .map_err(|_| format!("invalid number '{value}'"))
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut positionals: Vec<String> = Vec::new();
    let mut camera_spec = CameraSpec::Default;
    let mut width = 640u32;
    let mut height = 480u32;
    let mut shade = ShadeOptions::retail();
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
                            return Err(
                                "--camera cam needs 6 numbers: ex ey ez tx ty tz".to_owned()
                            );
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
                    .map_err(|_| format!("invalid --width '{}'", args[index + 1]))?;
                index += 2;
            }
            "--height" if index + 1 < args.len() => {
                height = args[index + 1]
                    .parse()
                    .map_err(|_| format!("invalid --height '{}'", args[index + 1]))?;
                index += 2;
            }
            "--no-shade" => {
                shade = ShadeOptions::disabled();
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
        return Err(usage().to_owned());
    }
    let data_root = PathBuf::from(&positionals[0]);
    let map_id = positionals[1].as_str();
    let output = PathBuf::from(&positionals[2]);

    let world = WorldMap::load_identifier(&data_root, map_id, None)
        .map_err(|err| format!("cannot load map '{map_id}': {err}"))?;
    let camera: Camera = match camera_spec {
        CameraSpec::Default => default_camera(&world),
        CameraSpec::Save => save_camera_from_slot(&data_root, -1)
            .map_err(|err| format!("cannot load save-1 camera: {err}"))?,
        CameraSpec::SavedFile(path) => save_camera_from_file(&path)
            .map_err(|err| format!("cannot load save camera from {}: {err}", path.display()))?,
        CameraSpec::CamDat(name) => cam_dat_camera(world.level_dir(), &name)
            .map_err(|err| format!("cannot read cam.dat: {err}"))?
            .ok_or_else(|| format!("cam.dat has no preset named '{name}'"))?,
        CameraSpec::Cam(eye, target) => Camera::new(eye, target),
    };
    if !camera.is_valid() {
        return Err("camera contains non-finite or invalid values".to_owned());
    }

    let options = TerrainRenderOptions {
        width,
        height,
        shade,
        winding_cull,
        ..TerrainRenderOptions::default()
    };
    let (frame, stats) = render_terrain(&data_root, &world, camera, &options)
        .map_err(|err| format!("terrain render failed: {err}"))?;
    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|err| format!("cannot create {}: {err}", parent.display()))?;
        }
    }
    frame
        .save_png(&output)
        .map_err(|err| format!("cannot write {}: {err}", output.display()))?;

    let pages: BTreeSet<u8> = stats.pages.iter().copied().collect();
    let projection = Projection::new(
        camera,
        ScreenMapping::for_size(frame.width(), frame.height()),
    );
    let target_screen = projection
        .project(camera.target[0], camera.target[1], camera.target[2])
        .map(|point| format!("({:.2}, {:.2}, w={:.1})", point.sx, point.sy, point.w))
        .unwrap_or_else(|| "clipped".to_owned());
    println!(
        "wrote {} ({}x{}, map={}, map_size={}x{}, camera=eye({:.1},{:.1},{:.1}) target({:.1},{:.1},{:.1}) roll={:.3} zoom={:.1}, target_screen={}, cells={}, normal_cells={}, special_quads={}, special_walls={}, spt_types_skipped={}, skipped_flag={}, border_skips={}, triangles={}, culled={}, pages={:?}, shade={}, fade={}, double={})",
        output.display(),
        frame.width(),
        frame.height(),
        map_id,
        world.width(),
        world.height(),
        camera.eye[0],
        camera.eye[1],
        camera.eye[2],
        camera.target[0],
        camera.target[1],
        camera.target[2],
        camera.roll,
        camera.zoom,
        target_screen,
        stats.cells_considered,
        stats.normal_cells,
        stats.special_top_quads,
        stats.special_walls,
        stats.special_types_skipped,
        stats.cells_skipped_flag,
        stats.cells_skipped_border,
        stats.triangles_emitted,
        stats.triangles_culled,
        pages,
        options.shade.enabled,
        options.shade.fade && options.shade.enabled,
        options.shade.double_modulate,
    );
    Ok(())
}
