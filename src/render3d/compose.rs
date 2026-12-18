//! Full-frame composition: terrain, `.ob` objects, character sprites, snow
//! overlay, HUD, cursor, and the RGB565 output-surface emulation.

use std::path::{Path, PathBuf};

use crate::renderer::{
    Color, Rect, RenderConfig, Renderer, RgbaFrame, UI_CANVAS_HEIGHT, UI_CANVAS_WIDTH,
};
use crate::world::WorldMap;

use super::Render3dError;
use super::camera::Camera;
use super::hud::{HudAssets, HudState, draw_hud};
use super::objects::{ObjectRenderOptions, ObjectRenderStats, build_objects, draw_object_mesh};
use super::pages::{TextureCache, quantize_rgb565_buffer};
use super::sprites::{CharacterAnimationPose, SpriteCache, compose_character_sprites_animated};
use super::terrain::{
    ShadeOptions, TerrainRenderOptions, TerrainRenderStats, build_terrain, draw_terrain_mesh,
};

/// Character world-space placement configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct CharacterPose {
    /// Directory containing the profile's `.ty7` parts and parameter files.
    pub profile_dir: PathBuf,
    /// Level code subdirectory holding `b16s.b16` (for `eriv`: `"ER1"`).
    pub pages_code: String,
    /// Actor facing rotation in radians.
    pub rotation: f32,
    /// Legacy view elevation input retained for compatibility; world-space
    /// frame selection derives elevation from each part bone and the camera.
    pub elevation: f32,
    /// World-space character feet position `(X, Y, Zheight)`.
    pub position: [f32; 3],
}

/// Deterministic snow overlay options.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnowOptions {
    pub enabled: bool,
    pub seed: u64,
    pub tick: u64,
    pub count: usize,
}

impl Default for SnowOptions {
    fn default() -> Self {
        Self {
            enabled: true,
            seed: 0,
            tick: 100,
            count: 110,
        }
    }
}

/// One deterministic snow particle rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SnowParticle {
    pub x: u32,
    pub y: u32,
    pub size: u32,
    pub brightness: u8,
}

/// Generate deterministic snow specks inside `[0,width) x [0,height)`.
pub fn snow_particles(
    width: u32,
    height: u32,
    seed: u64,
    tick: u64,
    count: usize,
) -> Vec<SnowParticle> {
    let mut state = seed
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add(tick.wrapping_mul(0xBF58_476D_1CE4_E5B9))
        ^ 0xD1B5_4A32_D192_ED03;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let r = next();
        let x = (r % width.max(1) as u64) as u32;
        let y = ((r >> 20) % height.max(1) as u64) as u32;
        // Most specks are single pixels; roughly one in eight is 2x2.
        let size = if ((r >> 40) & 7) == 0 { 2 } else { 1 };
        let brightness = 150 + ((r >> 48) % 90) as u8;
        out.push(SnowParticle {
            x,
            y,
            size,
            brightness,
        });
    }
    out
}

/// Shared alpha for the deterministic snow overlay in the app scene and the
/// full-frame composer.
pub const SNOW_PARTICLE_ALPHA: u8 = 225;

/// Draw the deterministic snow overlay in 640x480 virtual canvas units.
///
/// The particles are authored on the full canvas and drawn through the UI draw
/// path, so they cover the full output at any resolution and scale
/// proportionally with the output frame, including non-4:3 sizes. Returns the
/// number of particles drawn.
pub fn draw_snow_overlay(
    renderer: &mut Renderer,
    snow: &SnowOptions,
) -> Result<usize, crate::renderer::RendererError> {
    if !snow.enabled || snow.count == 0 {
        return Ok(0);
    }
    let particles = snow_particles(
        UI_CANVAS_WIDTH,
        UI_CANVAS_HEIGHT,
        snow.seed,
        snow.tick,
        snow.count,
    );
    let count = particles.len();
    for particle in particles {
        let color = Color::rgba(
            particle.brightness,
            particle.brightness,
            particle.brightness,
            SNOW_PARTICLE_ALPHA,
        );
        renderer.draw_ui_rect(
            Rect::new(
                particle.x as f32,
                particle.y as f32,
                particle.size as f32,
                particle.size as f32,
            ),
            color,
        )?;
    }
    Ok(count)
}

/// Full-frame options.
pub struct FullFrameOptions {
    pub width: u32,
    pub height: u32,
    pub shade: ShadeOptions,
    pub draw_objects: bool,
    pub character: Option<CharacterPose>,
    pub hud: Option<HudState>,
    pub snow: SnowOptions,
    pub rgb565_output: bool,
    pub model_paths: std::collections::BTreeMap<String, PathBuf>,
}

impl Default for FullFrameOptions {
    fn default() -> Self {
        Self {
            width: 640,
            height: 480,
            shade: ShadeOptions::retail(),
            draw_objects: true,
            character: None,
            hud: Some(HudState::reference_arrival()),
            snow: SnowOptions::default(),
            rgb565_output: true,
            model_paths: std::collections::BTreeMap::new(),
        }
    }
}

/// Counters for one full-frame render.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FullFrameStats {
    pub terrain: TerrainRenderStats,
    pub objects: ObjectRenderStats,
    pub sprites_drawn: usize,
    pub snow_particles: usize,
    pub hud_drawn: bool,
    pub rgb565_output: bool,
}

/// Render one complete 640x480 reference-style frame.
pub fn render_full_frame(
    data_root: &Path,
    world: &WorldMap,
    camera: Camera,
    options: &FullFrameOptions,
) -> Result<(RgbaFrame, FullFrameStats), Render3dError> {
    if options.width == 0 || options.height == 0 {
        return Err(Render3dError::InvalidData {
            path: PathBuf::new(),
            message: format!("invalid output size {}x{}", options.width, options.height),
        });
    }
    if !camera.is_valid() {
        return Err(Render3dError::InvalidData {
            path: PathBuf::new(),
            message: "camera contains non-finite or invalid values".to_owned(),
        });
    }
    let terrain_options = TerrainRenderOptions {
        width: options.width,
        height: options.height,
        shade: options.shade,
        rgb565_output: false,
        ..TerrainRenderOptions::default()
    };
    let terrain_mesh = build_terrain(
        world,
        camera,
        (options.width, options.height),
        &terrain_options,
    );
    let object_options = ObjectRenderOptions {
        width: options.width,
        height: options.height,
        shade: options.shade,
        model_paths: options.model_paths.clone(),
        ..ObjectRenderOptions::default()
    };
    let object_mesh = if options.draw_objects {
        build_objects(world, camera, &object_options)?
    } else {
        super::objects::ObjectMesh::default()
    };
    let config = RenderConfig::headless(options.width, options.height);
    let mut renderer = Renderer::new(&config)?;
    let mut cache = TextureCache::for_level(data_root, world.level_dir(), false)?;
    renderer.begin_frame()?;
    renderer.clear(Color::BLACK)?;
    draw_terrain_mesh(&mut renderer, data_root, &terrain_mesh, &mut cache)?;
    if options.draw_objects {
        draw_object_mesh(&mut renderer, data_root, &object_mesh, &mut cache)?;
    }

    let mut stats = FullFrameStats {
        terrain: terrain_mesh.stats,
        objects: object_mesh.stats,
        ..FullFrameStats::default()
    };

    // World-space character parts (depth-tested and depth-writing in the world
    // pass before snow and HUD).
    if let Some(pose) = &options.character {
        if let Ok(profile) = super::sprites::CharacterProfile::load(&pose.profile_dir) {
            let mut animation = CharacterAnimationPose::idle(pose.rotation, pose.elevation);
            let shade = if options.shade.enabled {
                let cx = (pose.position[0] / 256.0).floor();
                let cy = (pose.position[1] / 256.0).floor();
                let raw = if cx >= 0.0 && cy >= 0.0 {
                    world.cell(cx as u32, cy as u32).map_or(0, |cell| {
                        super::terrain::signed_faded_shade(
                            cell.lighting,
                            super::terrain::fade_distance(
                                camera,
                                pose.position[0],
                                pose.position[1],
                            ),
                            options.shade.fade,
                        )
                    })
                } else {
                    0
                };
                raw.clamp(-128, 127)
            } else {
                0
            };
            animation.shade = shade;
            let quads = compose_character_sprites_animated(
                &profile,
                &animation,
                pose.position,
                camera,
                (options.width, options.height),
            );
            if !quads.is_empty() {
                if let Ok(pages) = super::sprites::CharacterPages::load_from_level(
                    world.level_dir(),
                    &pose.pages_code,
                ) {
                    let mut sprite_cache = SpriteCache::from_pages(pages);
                    stats.sprites_drawn = sprite_cache.draw_quads(&mut renderer, &quads)?;
                    sprite_cache.release(&mut renderer);
                }
            }
        }
    }

    // Deterministic snow overlay scaled with the virtual canvas.
    stats.snow_particles = draw_snow_overlay(&mut renderer, &options.snow)?;

    // HUD and cursor.
    if let Some(hud_state) = &options.hud {
        let assets = HudAssets::load(&mut renderer, data_root)?;
        draw_hud(&mut renderer, &assets, hud_state)?;
        stats.hud_drawn = true;
        assets.release(&mut renderer);
    }

    let frame = renderer.end_frame()?;
    cache.release(&mut renderer);
    if options.rgb565_output {
        let pixels = quantize_rgb565_buffer(frame.pixels());
        let frame = RgbaFrame::new(frame.width(), frame.height(), pixels)?;
        stats.rgb565_output = true;
        Ok((frame, stats))
    } else {
        Ok((frame, stats))
    }
}
