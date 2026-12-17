//! Per-bucket and per-stage state blocks for the D3d7Lib-compatible adapter.
//!
//! State IDs and bitfield extraction follow the verified `RenderStateSet` and
//! `RenderStateSetStage` switches in `docs/RENDERER_API.md`.

use crate::renderer::{AlphaTest, BlendFactor, BlendState, CompareFunction, DrawState, FilterMode};

use super::error::D3d7Error;

/// Number of texture stages supported per bucket (the DLL state block holds 8).
pub const MAX_STAGES: usize = 8;

/// Decode a D3D7 blend selector (0..=12) from state IDs 4 and 5 into a wgpu-
/// compatible blend factor.
///
/// Selectors 11 and 12 (`BOTHSRCALPHA` and `BOTHINVSRCALPHA`) have no direct
/// wgpu factor; they map to `SrcAlpha` and `OneMinusSrcAlpha` as documented
/// approximations.
pub fn blend_factor(selector: u8) -> BlendFactor {
    match selector {
        0 => BlendFactor::Zero,
        1 => BlendFactor::One,
        2 => BlendFactor::SrcColor,
        3 => BlendFactor::OneMinusSrcColor,
        4 => BlendFactor::SrcAlpha,
        5 => BlendFactor::OneMinusSrcAlpha,
        6 => BlendFactor::DstAlpha,
        7 => BlendFactor::OneMinusDstAlpha,
        8 => BlendFactor::DstColor,
        9 => BlendFactor::OneMinusDstColor,
        10 => BlendFactor::SrcAlphaSaturated,
        11 => BlendFactor::SrcAlpha,
        12 => BlendFactor::OneMinusSrcAlpha,
        _ => BlendFactor::One,
    }
}

/// Decode a D3D7 compare selector (0..=7) from state IDs 0x0c, 0x1a, and
/// 0x13 into a renderer compare function.
pub fn compare_function(selector: u8) -> CompareFunction {
    match selector {
        0 => CompareFunction::Never,
        1 => CompareFunction::Less,
        2 => CompareFunction::Equal,
        3 => CompareFunction::LessEqual,
        4 => CompareFunction::Greater,
        5 => CompareFunction::NotEqual,
        6 => CompareFunction::GreaterEqual,
        _ => CompareFunction::Always,
    }
}

/// Per-stage texture sampler/op state (8 stages, matching the DLL state block).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StageState {
    /// State ID 100: `TSS_COLORARG1` selector (0..=6; default 2 = TEXTURE).
    pub color_arg1: u8,
    /// State ID 101: `TSS_COLOROP` selector (0..=0x17; default 4 = MODULATE).
    pub color_op: u8,
    /// State ID 102: `TSS_COLORARG2` selector (0..=6; default 0 = DIFFUSE).
    pub color_arg2: u8,
    /// State ID 103: `TSS_ALPHAARG1` selector (0..=6; default 2 = TEXTURE).
    pub alpha_arg1: u8,
    /// State ID 104: `TSS_ALPHAOP` selector (0..=0x17; default 4 = MODULATE).
    pub alpha_op: u8,
    /// State ID 105: `TSS_ALPHAARG2` selector (0..=6; default 0 = DIFFUSE).
    pub alpha_arg2: u8,
    /// State ID 106: address U wrap bit (0 = clamp, 1 = wrap).
    pub address_u_wrap: bool,
    /// State ID 107: address V wrap bit (0 = clamp, 1 = wrap).
    pub address_v_wrap: bool,
    /// State ID 109: wrap flags (0..=1).
    pub wrap_enable: bool,
    /// State ID 110: `TSS_MINFILTER` selector (1 POINT, 2 LINEAR, 3/4 approximated).
    pub min_filter: u8,
    /// State ID 111: `TSS_MAGFILTER` selector (1 POINT, 2 LINEAR, 3/4 approximated).
    pub mag_filter: u8,
    /// State ID 112: `TSS_MIPFILTER` selector (0..=2; default 1 NONE).
    pub mip_filter: u8,
    /// State ID 114: `TSS_MIPMAPLODBIAS` as `value - 7.0`.
    pub lod_bias: f32,
    /// State ID 115: `TSS_MAXANISOTROPY` (0..=7).
    pub max_anisotropy: u8,
    /// State IDs 116..=121 bump matrix, luminance scale, and luminance offset.
    pub bump_matrix_00: u32,
    pub bump_matrix_01: u32,
    pub bump_matrix_10: u32,
    pub bump_matrix_11: u32,
    pub bump_env_scale: u32,
    pub bump_env_offset: u32,
}

impl StageState {
    /// Default stage state seed (`0x06313188` plus the filter/wrap fields):
    /// modulate texture by diffuse, linear min/mag, mip filter none, clamp
    /// addressing.
    pub const fn default_stage() -> Self {
        Self {
            color_arg1: 2,
            color_op: 4,
            color_arg2: 0,
            alpha_arg1: 2,
            alpha_op: 4,
            alpha_arg2: 0,
            address_u_wrap: false,
            address_v_wrap: false,
            wrap_enable: false,
            min_filter: 2,
            mag_filter: 2,
            mip_filter: 1,
            lod_bias: 0.0,
            max_anisotropy: 1,
            bump_matrix_00: 0,
            bump_matrix_01: 0,
            bump_matrix_10: 0,
            bump_matrix_11: 0,
            bump_env_scale: 0,
            bump_env_offset: 0,
        }
    }

    /// Map the D3D7 min/mag filter selectors to the renderer's two-mode filter.
    ///
    /// `POINT (1)` selects nearest. `LINEAR (2)`, `ANISOTROPIC (3)`, and other
    /// values use linear sampling. If either min or mag is point, nearest is
    /// selected because the renderer has one filter mode per draw.
    pub fn filter_mode(&self) -> FilterMode {
        if self.min_filter == 1 || self.mag_filter == 1 {
            FilterMode::Nearest
        } else {
            FilterMode::Linear
        }
    }
}

impl Default for StageState {
    fn default() -> Self {
        Self::default_stage()
    }
}

/// Per-bucket state block matching the DLL's 0x950-byte bucket state.
#[derive(Debug, Clone, PartialEq)]
pub struct BucketState {
    /// State ID 3: buffer reuse/immediate-flush flag.
    pub reuse_buffer: bool,
    /// State ID 4: source blend selector (0..=12).
    pub src_blend_selector: u8,
    /// State ID 5: destination blend selector (0..=12).
    pub dest_blend_selector: u8,
    /// State ID 6: alpha test enable.
    pub alpha_test_enable: bool,
    /// State ID 7: alpha reference (0..=255).
    pub alpha_ref: u8,
    /// State ID 8: alpha blend enable.
    pub alpha_blend_enable: bool,
    /// State ID 9: specular enable (stored, no wgpu effect).
    pub specular_enable: bool,
    /// State ID 0x0a: obsolete bit 17 (stored).
    pub state_0a_flag: bool,
    /// State ID 0x0b: depth write enable.
    pub z_write_enable: bool,
    /// State ID 0x0c: depth compare selector (0..=7).
    pub z_func_selector: u8,
    /// State ID 0x0d: cull mode selector (0 NONE, 1 CW, 2 CCW).
    pub cull_mode_selector: u8,
    /// State ID 0x0e: dead bit 27 (stored, no consumer in DLL apply).
    pub dead_bit27: bool,
    /// State ID 0x0f: stencil enable (stored, not applied by wgpu renderer).
    pub stencil_enable: bool,
    /// State ID 0x10: stencil fail selector (stored).
    pub stencil_fail_selector: u8,
    /// State ID 0x11: stencil zfail selector (stored).
    pub stencil_zfail_selector: u8,
    /// State ID 0x12: stencil pass selector (stored).
    pub stencil_pass_selector: u8,
    /// State ID 0x13: stencil func selector (stored).
    pub stencil_func_selector: u8,
    /// State ID 0x14: stencil reference (stored).
    pub stencil_ref: u32,
    /// State ID 0x15: stencil mask (stored).
    pub stencil_mask: u32,
    /// State ID 0x16: stencil write mask (stored).
    pub stencil_write_mask: u32,
    /// State ID 0x17: dead bit 2 (stored).
    pub dead_bit2: bool,
    /// State ID 0x18: fill mode selector (0 POINT, 1 WIREFRAME, 2 SOLID).
    pub fill_mode_selector: u8,
    /// State ID 0x19: texture stage count.
    pub stage_count: u8,
    /// State ID 0x1a: alpha compare selector (0..=7).
    pub alpha_func_selector: u8,
    /// State ID 0x1b: dead bit 20 (stored).
    pub dead_bit20: bool,
    /// State ID 0x1c: shade mode selector (0 FLAT, 1 GOURAUD).
    pub shade_mode_selector: u8,
    /// State ID 0x1d: second shade bit (0 or 1, stored).
    pub state_1d_flag: u8,
    /// Per-stage state for stages 0..7.
    pub stages: [StageState; MAX_STAGES],
}

impl BucketState {
    /// Straight-alpha seed (`FUN_1000cda0`, bitfield `0x4a2c02cc`):
    /// `SRCALPHA / INVSRCALPHA`, alpha test on with ref 0 and GREATER, alpha
    /// blend on, z write on, z func LESSEQUAL, cull none, fill solid, shade
    /// Gouraud, linear min/mag filter, mip filter none, clamp addressing.
    pub fn straight_alpha_seed() -> Self {
        Self {
            reuse_buffer: false,
            src_blend_selector: 4,
            dest_blend_selector: 5,
            alpha_test_enable: true,
            alpha_ref: 0,
            alpha_blend_enable: true,
            specular_enable: false,
            state_0a_flag: false,
            z_write_enable: true,
            z_func_selector: 3,
            cull_mode_selector: 0,
            dead_bit27: false,
            stencil_enable: false,
            stencil_fail_selector: 0,
            stencil_zfail_selector: 0,
            stencil_pass_selector: 0,
            stencil_func_selector: 0,
            stencil_ref: 0,
            stencil_mask: 0xFFFF_FFFF,
            stencil_write_mask: 0xFFFF_FFFF,
            dead_bit2: false,
            fill_mode_selector: 2,
            stage_count: 1,
            alpha_func_selector: 4,
            dead_bit20: false,
            shade_mode_selector: 1,
            state_1d_flag: 1,
            stages: [StageState::default_stage(); MAX_STAGES],
        }
    }

    /// Additive `ONE / ONE` seed (`FUN_1000ce20`, bitfield `0x488c02cc`).
    pub fn additive_seed() -> Self {
        let mut state = Self::straight_alpha_seed();
        state.src_blend_selector = 1;
        state.dest_blend_selector = 1;
        state
    }

    /// Apply seed value from state ID 1:
    /// `0` straight-alpha, `1` additive ONE/ONE, `2` no-op.
    ///
    /// The seed resets bucket render fields and all stage states. It preserves
    /// the reuse-buffer byte (state ID 3) and stage count (state ID 0x19),
    /// matching the helper functions in the DLL.
    pub fn apply_seed(&mut self, value: u32) -> Result<(), D3d7Error> {
        match value {
            0 => {
                let mut seed = Self::straight_alpha_seed();
                seed.reuse_buffer = self.reuse_buffer;
                seed.stage_count = self.stage_count;
                *self = seed;
            }
            1 => {
                let mut seed = Self::additive_seed();
                seed.reuse_buffer = self.reuse_buffer;
                seed.stage_count = self.stage_count;
                *self = seed;
            }
            2 => {}
            _ => {
                return Err(D3d7Error::InvalidStateValue { state_id: 1, value });
            }
        }
        Ok(())
    }

    /// Apply one non-stage render state ID (3..=0x1d). State ID 1 is handled
    /// by [`BucketState::apply_seed`].
    pub fn set_state(&mut self, state_id: u32, value: u32) -> Result<(), D3d7Error> {
        let bad_value = || D3d7Error::InvalidStateValue { state_id, value };
        match state_id {
            3 => {
                if value > 1 {
                    return Err(bad_value());
                }
                self.reuse_buffer = value != 0;
            }
            4 => {
                if value > 12 {
                    return Err(bad_value());
                }
                self.src_blend_selector = value as u8;
            }
            5 => {
                if value > 12 {
                    return Err(bad_value());
                }
                self.dest_blend_selector = value as u8;
            }
            6 => self.alpha_test_enable = parse_bool(value).ok_or_else(bad_value)?,
            7 => {
                if value > 0xFF {
                    return Err(bad_value());
                }
                self.alpha_ref = value as u8;
            }
            8 => self.alpha_blend_enable = parse_bool(value).ok_or_else(bad_value)?,
            9 => self.specular_enable = parse_bool(value).ok_or_else(bad_value)?,
            0x0A => self.state_0a_flag = parse_bool(value).ok_or_else(bad_value)?,
            0x0B => self.z_write_enable = parse_bool(value).ok_or_else(bad_value)?,
            0x0C => {
                if value > 7 {
                    return Err(bad_value());
                }
                self.z_func_selector = value as u8;
            }
            0x0D => {
                if value > 2 {
                    return Err(bad_value());
                }
                self.cull_mode_selector = value as u8;
            }
            0x0E => self.dead_bit27 = parse_bool(value).ok_or_else(bad_value)?,
            0x0F => self.stencil_enable = parse_bool(value).ok_or_else(bad_value)?,
            0x10 => {
                if value > 7 {
                    return Err(bad_value());
                }
                self.stencil_fail_selector = value as u8;
            }
            0x11 => {
                if value > 7 {
                    return Err(bad_value());
                }
                self.stencil_zfail_selector = value as u8;
            }
            0x12 => {
                if value > 7 {
                    return Err(bad_value());
                }
                self.stencil_pass_selector = value as u8;
            }
            0x13 => {
                if value > 7 {
                    return Err(bad_value());
                }
                self.stencil_func_selector = value as u8;
            }
            0x14 => self.stencil_ref = value,
            0x15 => self.stencil_mask = value,
            0x16 => self.stencil_write_mask = value,
            0x17 => self.dead_bit2 = parse_bool(value).ok_or_else(bad_value)?,
            0x18 => {
                if value > 2 {
                    return Err(bad_value());
                }
                self.fill_mode_selector = value as u8;
            }
            0x19 => self.stage_count = value as u8,
            0x1A => {
                if value > 7 {
                    return Err(bad_value());
                }
                self.alpha_func_selector = value as u8;
            }
            0x1B => self.dead_bit20 = parse_bool(value).ok_or_else(bad_value)?,
            0x1C => {
                if value > 1 {
                    return Err(bad_value());
                }
                self.shade_mode_selector = value as u8;
            }
            0x1D => {
                if value > 1 {
                    return Err(bad_value());
                }
                self.state_1d_flag = value as u8;
            }
            _ => return Err(D3d7Error::InvalidStateId { state_id }),
        }
        Ok(())
    }

    /// Apply one stage state ID (100..=121) to a specific stage.
    pub fn set_stage_state(
        &mut self,
        stage: i32,
        state_id: u32,
        value: u32,
    ) -> Result<(), D3d7Error> {
        if !(0..MAX_STAGES as i32).contains(&stage) {
            return Err(D3d7Error::InvalidStage(stage));
        }
        let bad_value = || D3d7Error::InvalidStageStateValue { state_id, value };
        let stage_state = &mut self.stages[stage as usize];
        match state_id {
            100 => {
                if value > 6 {
                    return Err(bad_value());
                }
                stage_state.color_arg1 = value as u8;
            }
            101 => {
                if value > 0x17 {
                    return Err(bad_value());
                }
                stage_state.color_op = value as u8;
            }
            102 => {
                if value > 6 {
                    return Err(bad_value());
                }
                stage_state.color_arg2 = value as u8;
            }
            103 => {
                if value > 6 {
                    return Err(bad_value());
                }
                stage_state.alpha_arg1 = value as u8;
            }
            104 => {
                if value > 0x17 {
                    return Err(bad_value());
                }
                stage_state.alpha_op = value as u8;
            }
            105 => {
                if value > 6 {
                    return Err(bad_value());
                }
                stage_state.alpha_arg2 = value as u8;
            }
            106 => {
                if value > 1 {
                    return Err(bad_value());
                }
                stage_state.address_u_wrap = value != 0;
            }
            107 => {
                if value > 1 {
                    return Err(bad_value());
                }
                stage_state.address_v_wrap = value != 0;
            }
            109 => {
                if value > 1 {
                    return Err(bad_value());
                }
                stage_state.wrap_enable = value != 0;
            }
            110 => {
                if !(1..=4).contains(&value) {
                    return Err(bad_value());
                }
                stage_state.min_filter = value as u8;
            }
            111 => {
                if !(1..=4).contains(&value) {
                    return Err(bad_value());
                }
                stage_state.mag_filter = value as u8;
            }
            112 => {
                if value > 2 {
                    return Err(bad_value());
                }
                stage_state.mip_filter = value as u8;
            }
            114 => {
                if value > 15 {
                    return Err(bad_value());
                }
                stage_state.lod_bias = value as f32 - 7.0;
            }
            115 => {
                if value > 7 {
                    return Err(bad_value());
                }
                stage_state.max_anisotropy = value as u8;
            }
            116 => stage_state.bump_matrix_00 = value,
            117 => stage_state.bump_matrix_01 = value,
            118 => stage_state.bump_matrix_10 = value,
            119 => stage_state.bump_matrix_11 = value,
            120 => stage_state.bump_env_scale = value,
            121 => stage_state.bump_env_offset = value,
            _ => return Err(D3d7Error::InvalidStageStateId { state_id }),
        }
        Ok(())
    }

    /// Blending state derived from the bucket's blend selectors and enable bit.
    pub fn blend_state(&self) -> BlendState {
        if !self.alpha_blend_enable {
            return BlendState::NONE;
        }
        let src = blend_factor(self.src_blend_selector);
        let dst = blend_factor(self.dest_blend_selector);
        BlendState::new(true, src, dst, src, dst)
    }

    /// Depth compare function derived from the Z func selector.
    pub fn depth_compare(&self) -> CompareFunction {
        compare_function(self.z_func_selector)
    }

    /// Alpha-test state derived from enable, reference, and func selector.
    pub fn alpha_test(&self) -> AlphaTest {
        AlphaTest::new(
            self.alpha_test_enable,
            compare_function(self.alpha_func_selector),
            self.alpha_ref,
        )
    }

    /// Effective draw state for the wgpu renderer.
    pub fn draw_state(&self) -> DrawState {
        DrawState::new(
            self.blend_state(),
            self.depth_compare(),
            self.z_write_enable,
            self.alpha_test(),
        )
    }

    /// Stage-0 sampler filter mode.
    pub fn filter_mode(&self) -> FilterMode {
        self.stages[0].filter_mode()
    }
}

fn parse_bool(value: u32) -> Option<bool> {
    match value {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// Apply the game setup from `FUN_00597110` to every bucket ID:
/// buckets 0 and 3 use point sampling; buckets 1 and 4 disable z write;
/// bucket 1 uses the additive ONE/ONE seed.
pub fn apply_game_bucket_defaults(bucket: usize, state: &mut BucketState) {
    if bucket == 1 {
        let _ = state.apply_seed(1);
    } else {
        let _ = state.apply_seed(0);
    }
    // All buckets set stage count 1 and clamp addressing.
    state.stage_count = 1;
    for stage in &mut state.stages {
        stage.address_u_wrap = false;
        stage.address_v_wrap = false;
        stage.color_op = 4;
        stage.alpha_op = 4;
    }
    if bucket == 0 || bucket == 3 {
        state.stages[0].min_filter = 1;
        state.stages[0].mag_filter = 1;
        state.alpha_ref = 0;
    }
    if bucket == 1 || bucket == 4 {
        state.z_write_enable = false;
    }
}
