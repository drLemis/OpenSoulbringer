//! Integration tests for the D3d7Lib-compatible adapter.
//!
//! Tests use a 320x240 headless output so the 640x480 virtual canvas scaling
//! path is exercised while frames stay small.

use opensoulbringer::d3d7::{
    D3DCLEAR_TARGET, D3d7Error, D3d7InitDesc, D3d7OpenDesc, D3d7Renderer, Palette, PrimType,
    TextureDesc, color_from_d3dcolor, d3dcolor_argb, d3dcolor_rgb,
};
use opensoulbringer::renderer::{
    AlphaTest, BlendFactor, BlendState, CompareFunction, DrawState, FilterMode, RenderConfig,
    RgbaFrame,
};

const WIDTH: u32 = 320;
const HEIGHT: u32 = 240;
/// 640x480 canvas units per output pixel at 320x240.
const CANVAS_SCALE: f32 = 2.0;

fn new_adapter() -> D3d7Renderer {
    let mut adapter =
        D3d7Renderer::new(&RenderConfig::headless(WIDTH, HEIGHT)).expect("adapter init");
    adapter
        .open_mode(D3d7OpenDesc::default())
        .expect("open headless mode");
    adapter
}

fn set_black_clear(adapter: &mut D3d7Renderer) {
    adapter
        .set_buffer_clear(D3DCLEAR_TARGET, d3dcolor_argb(255, 0, 0, 0))
        .expect("set clear");
}

fn begin(adapter: &mut D3d7Renderer) {
    adapter.start_scene().expect("start scene");
    adapter.start_frame().expect("start frame");
}

fn finish(adapter: &mut D3d7Renderer) -> RgbaFrame {
    adapter.end_frame().expect("end frame");
    adapter.end_scene().expect("end scene")
}

fn vtx(x: f32, y: f32, z: f32, diffuse: u32, u: f32, v: f32) -> opensoulbringer::d3d7::D3d7Vertex {
    opensoulbringer::d3d7::D3d7Vertex::new(x * CANVAS_SCALE, y * CANVAS_SCALE, z, u, v, diffuse)
}

fn fill_quad(
    adapter: &mut D3d7Renderer,
    bucket: i32,
    material: i32,
    rect: (f32, f32, f32, f32),
    z: f32,
    diffuse: u32,
    uv: (f32, f32, f32, f32),
) -> Result<(), D3d7Error> {
    let (x0, y0, x1, y1) = rect;
    let (u0, v0, u1, v1) = uv;
    {
        let vertices = adapter.add_tri(bucket, material, 2)?;
        vertices[0] = vtx(x0, y0, z, diffuse, u0, v0);
        vertices[1] = vtx(x1, y0, z, diffuse, u1, v0);
        vertices[2] = vtx(x1, y1, z, diffuse, u1, v1);
        vertices[3] = vtx(x0, y0, z, diffuse, u0, v0);
        vertices[4] = vtx(x1, y1, z, diffuse, u1, v1);
        vertices[5] = vtx(x0, y1, z, diffuse, u0, v1);
    }
    adapter.commit_tri(bucket, material, 2)
}

fn install_raw_rgba(
    adapter: &mut D3d7Renderer,
    slot: i32,
    width: u32,
    height: u32,
    pixels: &[u8],
) -> Result<(), D3d7Error> {
    adapter.begin_texture_creation()?;
    adapter.create_texture(slot, &TextureDesc::raw_rgba(width, height))?;
    adapter.end_texture_creation()?;
    adapter.overwrite_texture(slot, 0, pixels)
}

fn quadrant_rgba(width: u32, height: u32) -> Vec<u8> {
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let color = match (x < width / 2, y < height / 2) {
                (true, true) => [255, 0, 0, 255],
                (false, true) => [0, 255, 0, 255],
                (true, false) => [0, 0, 255, 255],
                (false, false) => [255, 255, 0, 255],
            };
            pixels.extend_from_slice(&color);
        }
    }
    pixels
}

fn b16_quadrant_page() -> Vec<u8> {
    let mut bytes = vec![0u8; 256 * 256 * 2];
    for y in 0..256usize {
        for x in 0..256usize {
            let word: u16 = match (x < 128, y < 128) {
                (true, true) => 0xFC00,   // opaque red
                (false, true) => 0x83E0,  // opaque green
                (true, false) => 0x801F,  // opaque blue
                (false, false) => 0x0000, // transparent black
            };
            let offset = (y * 256 + x) * 2;
            bytes[offset..offset + 2].copy_from_slice(&word.to_le_bytes());
        }
    }
    bytes
}

fn assert_pixel(frame: &RgbaFrame, x: u32, y: u32, expected: [u8; 4], label: &str) {
    let actual = frame
        .pixel(x, y)
        .unwrap_or_else(|| panic!("{label}: pixel ({x},{y}) out of bounds"));
    assert_eq!(actual, expected, "{label}: pixel ({x},{y})");
}

fn pixel(frame: &RgbaFrame, x: u32, y: u32) -> [u8; 4] {
    frame
        .pixel(x, y)
        .unwrap_or_else(|| panic!("pixel ({x},{y}) out of bounds"))
}

#[test]
fn d3d7_bucket_defaults_and_state_mapping() {
    let mut adapter = new_adapter();
    assert_eq!(adapter.bucket_count(), 5);

    let bucket0 = adapter.bucket_state(0).expect("bucket0").clone();
    assert_eq!(bucket0.src_blend_selector, 4);
    assert_eq!(bucket0.dest_blend_selector, 5);
    assert!(bucket0.alpha_test_enable);
    assert_eq!(bucket0.alpha_ref, 0);
    assert_eq!(bucket0.alpha_func_selector, 4);
    assert!(bucket0.alpha_blend_enable);
    assert!(bucket0.z_write_enable);
    assert_eq!(bucket0.z_func_selector, 3);
    assert_eq!(bucket0.cull_mode_selector, 0);
    assert_eq!(bucket0.fill_mode_selector, 2);
    assert_eq!(bucket0.shade_mode_selector, 1);
    assert_eq!(bucket0.stage_count, 1);
    assert_eq!(bucket0.stages[0].min_filter, 1);
    assert_eq!(bucket0.stages[0].mag_filter, 1);
    assert_eq!(bucket0.stages[0].color_op, 4);
    assert_eq!(bucket0.stages[0].alpha_op, 4);
    assert!(!bucket0.stages[0].address_u_wrap);
    assert!(!bucket0.stages[0].address_v_wrap);
    assert_eq!(adapter.bucket_filter(0).unwrap(), FilterMode::Nearest);
    assert_eq!(
        adapter.bucket_draw_state(0).unwrap(),
        DrawState::new(
            BlendState::new(
                true,
                BlendFactor::SrcAlpha,
                BlendFactor::OneMinusSrcAlpha,
                BlendFactor::SrcAlpha,
                BlendFactor::OneMinusSrcAlpha,
            ),
            CompareFunction::LessEqual,
            true,
            AlphaTest::new(true, CompareFunction::Greater, 0),
        )
    );

    let bucket1 = adapter.bucket_state(1).expect("bucket1").clone();
    assert_eq!(bucket1.src_blend_selector, 1);
    assert_eq!(bucket1.dest_blend_selector, 1);
    assert!(!bucket1.z_write_enable);
    assert_eq!(bucket1.stages[0].min_filter, 2);
    assert_eq!(bucket1.stages[0].mag_filter, 2);
    assert_eq!(adapter.bucket_filter(1).unwrap(), FilterMode::Linear);
    assert_eq!(
        adapter.bucket_draw_state(1).unwrap().blend,
        BlendState::ADDITIVE
    );
    assert!(!adapter.bucket_draw_state(1).unwrap().depth_write);

    let bucket2 = adapter.bucket_state(2).expect("bucket2").clone();
    assert!(bucket2.z_write_enable);
    assert_eq!(bucket2.stages[0].min_filter, 2);
    assert_eq!(
        adapter.bucket_draw_state(2).unwrap().blend.color_src,
        BlendFactor::SrcAlpha
    );

    let bucket3 = adapter.bucket_state(3).expect("bucket3").clone();
    assert!(bucket3.z_write_enable);
    assert_eq!(bucket3.stages[0].min_filter, 1);
    assert_eq!(bucket3.stages[0].mag_filter, 1);
    assert_eq!(adapter.bucket_filter(3).unwrap(), FilterMode::Nearest);

    let bucket4 = adapter.bucket_state(4).expect("bucket4").clone();
    assert!(!bucket4.z_write_enable);
    assert_eq!(bucket4.stages[0].min_filter, 2);

    // State ID 1 seeds: 1 is additive, 0 is straight, 2 is no-op.
    adapter.render_state_set(0, 1, 1).unwrap();
    let state = adapter.bucket_state(0).unwrap();
    assert_eq!(state.src_blend_selector, 1);
    assert_eq!(state.dest_blend_selector, 1);
    assert_eq!(state.stages[0].min_filter, 2);
    assert_eq!(
        adapter.bucket_draw_state(0).unwrap().blend,
        BlendState::ADDITIVE
    );
    adapter.render_state_set(0, 1, 2).unwrap();
    assert_eq!(adapter.bucket_state(0).unwrap().src_blend_selector, 1);
    adapter.render_state_set(0, 1, 0).unwrap();
    let state = adapter.bucket_state(0).unwrap();
    assert_eq!(state.src_blend_selector, 4);
    assert_eq!(state.dest_blend_selector, 5);

    // Explicit render-state setters.
    adapter.render_state_set(0, 4, 1).unwrap();
    adapter.render_state_set(0, 5, 1).unwrap();
    assert_eq!(
        adapter.bucket_draw_state(0).unwrap().blend,
        BlendState::ADDITIVE
    );
    adapter.render_state_set(0, 8, 0).unwrap();
    assert_eq!(
        adapter.bucket_draw_state(0).unwrap().blend,
        BlendState::NONE
    );
    adapter.render_state_set(0, 8, 1).unwrap();
    adapter.render_state_set(0, 6, 0).unwrap();
    assert!(!adapter.bucket_state(0).unwrap().alpha_test_enable);
    adapter.render_state_set(0, 6, 1).unwrap();
    adapter.render_state_set(0, 7, 128).unwrap();
    adapter.render_state_set(0, 0x1A, 1).unwrap();
    assert_eq!(
        adapter.bucket_draw_state(0).unwrap().alpha_test,
        AlphaTest::new(true, CompareFunction::Less, 128)
    );
    adapter.render_state_set(0, 0x0B, 0).unwrap();
    assert!(!adapter.bucket_draw_state(0).unwrap().depth_write);
    adapter.render_state_set(0, 0x0C, 7).unwrap();
    assert_eq!(
        adapter.bucket_draw_state(0).unwrap().depth_compare,
        CompareFunction::Always
    );
    adapter.render_state_set(0, 0x0D, 2).unwrap();
    assert_eq!(adapter.bucket_state(0).unwrap().cull_mode_selector, 2);
    adapter.render_state_set(0, 3, 1).unwrap();
    assert!(adapter.bucket_state(0).unwrap().reuse_buffer);
    adapter.render_state_set(0, 0x0F, 1).unwrap();
    assert!(adapter.bucket_state(0).unwrap().stencil_enable);
    adapter.render_state_set(0, 0x14, 7).unwrap();
    assert_eq!(adapter.bucket_state(0).unwrap().stencil_ref, 7);

    // Stage states through RenderStateSet (>99 routes to stage 0) and SetStage.
    adapter.render_state_set(0, 110, 2).unwrap();
    adapter.render_state_set(0, 111, 1).unwrap();
    assert_eq!(adapter.stage_state(0, 0).unwrap().min_filter, 2);
    assert_eq!(adapter.stage_state(0, 0).unwrap().mag_filter, 1);
    assert_eq!(adapter.bucket_filter(0).unwrap(), FilterMode::Nearest);
    adapter.render_state_set(0, 110, 2).unwrap();
    adapter.render_state_set(0, 111, 2).unwrap();
    assert_eq!(adapter.bucket_filter(0).unwrap(), FilterMode::Linear);
    adapter.render_state_set_stage(0, 1, 101, 4).unwrap();
    assert_eq!(adapter.stage_state(0, 1).unwrap().color_op, 4);
    adapter.render_state_set_stage(0, 1, 115, 3).unwrap();
    assert_eq!(adapter.stage_state(0, 1).unwrap().max_anisotropy, 3);
    adapter.render_state_set_stage(0, 1, 114, 9).unwrap();
    assert!((adapter.stage_state(0, 1).unwrap().lod_bias - 2.0).abs() < 1e-6);
    adapter.render_state_set_stage(0, 7, 121, 0x1234).unwrap();
    assert_eq!(adapter.stage_state(0, 7).unwrap().bump_env_offset, 0x1234);

    // Invalid state IDs and values return errors.
    assert!(matches!(
        adapter.render_state_set(0, 0, 0),
        Err(D3d7Error::InvalidStateId { .. })
    ));
    assert!(matches!(
        adapter.render_state_set(0, 4, 99),
        Err(D3d7Error::InvalidStateValue { .. })
    ));
    assert!(matches!(
        adapter.render_state_set(0, 108, 0),
        Err(D3d7Error::InvalidStageStateId { .. })
    ));
    assert!(matches!(
        adapter.render_state_set(0, 113, 0),
        Err(D3d7Error::InvalidStageStateId { .. })
    ));
    assert!(matches!(
        adapter.render_state_set_stage(0, 8, 110, 2),
        Err(D3d7Error::InvalidStage(_))
    ));
    assert!(matches!(
        adapter.render_state_set_stage(0, 0, 110, 0),
        Err(D3d7Error::InvalidStageStateValue { .. })
    ));
    assert!(matches!(
        adapter.render_state_set(9, 3, 0),
        Err(D3d7Error::InvalidBucket { .. })
    ));
    assert!(adapter.render_state_validate(0, &[0, 1, -1]).is_ok());
    assert!(matches!(
        adapter.render_state_validate(0, &[256]),
        Err(D3d7Error::InvalidMaterial(_))
    ));
}

#[test]
fn d3d7_deferred_add_tri_solid_and_textured_quad() {
    let mut adapter = new_adapter();
    set_black_clear(&mut adapter);
    install_raw_rgba(&mut adapter, 1, 4, 4, &quadrant_rgba(4, 4)).expect("install texture");

    begin(&mut adapter);
    // Textured quad in point-sampled bucket 0, output rect 0..64.
    fill_quad(
        &mut adapter,
        0,
        1,
        (0.0, 0.0, 64.0, 64.0),
        0.5,
        d3dcolor_rgb(255, 255, 255),
        (0.0, 0.0, 1.0, 1.0),
    )
    .expect("textured quad");
    // Solid quad in linear bucket 2, output rect 160..224 x 0..64.
    fill_quad(
        &mut adapter,
        2,
        0,
        (160.0, 0.0, 224.0, 64.0),
        0.5,
        d3dcolor_rgb(10, 200, 30),
        (0.0, 0.0, 1.0, 1.0),
    )
    .expect("solid quad");
    let frame = finish(&mut adapter);

    assert_pixel(&frame, 8, 8, [255, 0, 0, 255], "textured TL");
    assert_pixel(&frame, 56, 8, [0, 255, 0, 255], "textured TR");
    assert_pixel(&frame, 8, 56, [0, 0, 255, 255], "textured BL");
    assert_pixel(&frame, 56, 56, [255, 255, 0, 255], "textured BR");
    assert_pixel(&frame, 176, 16, [10, 200, 30, 255], "solid quad");
    // Outside both quads: initial black clear on the first frame.
    assert_pixel(&frame, 300, 200, [0, 0, 0, 255], "background");
    assert_eq!(adapter.diagnostics().replayed_vertices > 0, true);
}

#[test]
fn d3d7_tri_strip_line_dot_and_line_sentinel() {
    let config = RenderConfig::headless(WIDTH, HEIGHT);
    let mut adapter = D3d7Renderer::new_with_desc(&config, D3d7InitDesc::new(5, 8, 32, 32))
        .expect("adapter with small vertex capacity");
    adapter.open_mode(D3d7OpenDesc::default()).unwrap();
    set_black_clear(&mut adapter);
    begin(&mut adapter);

    // Triangle strip covering output (0,0)-(64,64) upper-left half.
    {
        let strip = adapter.add_tri_strip(0, 0, 1).expect("add strip");
        assert_eq!(strip.len(), 3);
        strip[0] = vtx(0.0, 0.0, 0.5, d3dcolor_rgb(200, 0, 0), 0.0, 0.0);
        strip[1] = vtx(64.0, 0.0, 0.5, d3dcolor_rgb(200, 0, 0), 1.0, 0.0);
        strip[2] = vtx(0.0, 64.0, 0.5, d3dcolor_rgb(200, 0, 0), 0.0, 1.0);
    }
    adapter.commit_tri_strip(0, 0, 1).unwrap();

    // Horizontal line at output y=120, x=20..100.
    {
        let line = adapter.add_line(0, 0, 1).expect("add line");
        line[0] = vtx(20.0, 120.0, 0.0, d3dcolor_rgb(0, 255, 0), 0.0, 0.0);
        line[1] = vtx(100.0, 120.0, 0.0, d3dcolor_rgb(0, 255, 0), 0.0, 0.0);
    }
    adapter.commit_line(0, 0, 1).unwrap();

    // Dots at output (150, 50) and (160, 50).
    {
        let dots = adapter.add_dot(0, 0, 2).expect("add dots");
        assert_eq!(dots.len(), 2);
        dots[0] = vtx(150.0, 50.0, 0.0, d3dcolor_rgb(0, 0, 255), 0.0, 0.0);
        dots[1] = vtx(160.0, 50.0, 0.0, d3dcolor_rgb(0, 0, 255), 0.0, 0.0);
    }
    adapter.commit_dot(0, 0, 2).unwrap();

    let frame = finish(&mut adapter);
    assert_pixel(&frame, 10, 10, [200, 0, 0, 255], "strip interior");
    assert_pixel(&frame, 60, 60, [0, 0, 0, 255], "strip outside");
    assert_pixel(&frame, 50, 120, [0, 255, 0, 255], "line midpoint");
    assert_pixel(&frame, 50, 119, [0, 0, 0, 255], "line row adjacent");
    assert_pixel(&frame, 150, 50, [0, 0, 255, 255], "first dot");
    assert_pixel(&frame, 160, 50, [0, 0, 255, 255], "second dot");
    assert_pixel(&frame, 155, 50, [0, 0, 0, 255], "between dots");

    // Sentinel AddLine(-1) reserves the configured capacity, then CommitLine
    // publishes only the used lines. Capacity 8 stores at most 4 lines.
    set_black_clear(&mut adapter);
    begin(&mut adapter);
    {
        let vertices = adapter.add_line(0, 0, -1).expect("sentinel line add");
        assert_eq!(vertices.len(), 8);
        // Two horizontal green lines.
        vertices[0] = vtx(10.0, 20.0, 0.0, d3dcolor_rgb(0, 255, 0), 0.0, 0.0);
        vertices[1] = vtx(80.0, 20.0, 0.0, d3dcolor_rgb(0, 255, 0), 0.0, 0.0);
        vertices[2] = vtx(10.0, 40.0, 0.0, d3dcolor_rgb(0, 255, 0), 0.0, 0.0);
        vertices[3] = vtx(80.0, 40.0, 0.0, d3dcolor_rgb(0, 255, 0), 0.0, 0.0);
    }
    adapter.commit_line(0, 0, 2).expect("commit sentinel lines");
    // Overflow requests fail cleanly without panics.
    assert!(matches!(
        adapter.add_tri(0, 0, 3),
        Err(D3d7Error::VertexBufferOverflow {
            requested: 9,
            capacity: 8
        })
    ));
    let frame = finish(&mut adapter);
    assert_pixel(&frame, 30, 20, [0, 255, 0, 255], "sentinel line one");
    assert_pixel(&frame, 30, 40, [0, 255, 0, 255], "sentinel line two");
}

#[test]
fn d3d7_indexed_primitive_and_primitive_errors() {
    let mut adapter = new_adapter();
    set_black_clear(&mut adapter);
    begin(&mut adapter);
    {
        let (vertices, indices) = adapter
            .add_indexed_prim(0, 0, PrimType::TriangleList.as_i32(), 3, 3, 0x49)
            .expect("add indexed");
        vertices[0] = vtx(0.0, 0.0, 0.5, d3dcolor_rgb(220, 100, 10), 0.0, 0.0);
        vertices[1] = vtx(80.0, 0.0, 0.5, d3dcolor_rgb(220, 100, 10), 1.0, 0.0);
        vertices[2] = vtx(0.0, 80.0, 0.5, d3dcolor_rgb(220, 100, 10), 0.0, 1.0);
        indices.copy_from_slice(&[0, 1, 2]);
    }
    adapter
        .commit_indexed_prim(0, 0, 3, 3)
        .expect("commit indexed");
    let frame = finish(&mut adapter);
    assert_pixel(&frame, 10, 10, [220, 100, 10, 255], "indexed triangle");

    // Bad index returns an error and clears the pending allocation.
    set_black_clear(&mut adapter);
    begin(&mut adapter);
    {
        let (vertices, indices) = adapter.add_indexed_prim(0, 0, 4, 3, 3, 0x49).unwrap();
        vertices[0] = vtx(0.0, 0.0, 0.0, d3dcolor_rgb(255, 0, 0), 0.0, 0.0);
        vertices[1] = vtx(10.0, 0.0, 0.0, d3dcolor_rgb(255, 0, 0), 0.0, 0.0);
        vertices[2] = vtx(0.0, 10.0, 0.0, d3dcolor_rgb(255, 0, 0), 0.0, 0.0);
        indices.copy_from_slice(&[0, 1, 9]);
    }
    assert!(matches!(
        adapter.commit_indexed_prim(0, 0, 3, 3),
        Err(D3d7Error::IndexOutOfRange { .. })
    ));
    // The adapter remains usable after the rejected commit.
    assert!(matches!(
        adapter.add_prim(0, 0, 99, 3, 0x49),
        Err(D3d7Error::InvalidPrimitive(_))
    ));
    assert!(matches!(
        adapter.add_prim(0, 0, 4, 3, 0x12),
        Err(D3d7Error::InvalidArgument(_))
    ));
    assert!(matches!(
        adapter.commit_prim(0, 0, 3),
        Err(D3d7Error::NoPendingAllocation)
    ));
    fill_quad(
        &mut adapter,
        0,
        0,
        (0.0, 0.0, 20.0, 20.0),
        0.0,
        d3dcolor_rgb(0, 200, 0),
        (0.0, 0.0, 1.0, 1.0),
    )
    .unwrap();
    // Pending Add* while an allocation is open fails cleanly.
    {
        let _pending = adapter.add_dot(0, 0, 1).unwrap();
        assert!(matches!(
            adapter.add_dot(0, 0, 1),
            Err(D3d7Error::PendingAllocation)
        ));
    }
    adapter.commit_dot(0, 0, 1).unwrap();
    let frame = finish(&mut adapter);
    assert_pixel(&frame, 5, 5, [0, 200, 0, 255], "green quad after errors");

    // Commit mismatches and overflows.
    begin(&mut adapter);
    let _ = adapter.add_tri(0, 0, 1).unwrap();
    assert!(matches!(
        adapter.commit_tri(1, 0, 1),
        Err(D3d7Error::CommitMismatch(_))
    ));
    let _ = adapter.add_tri(0, 0, 1).unwrap();
    assert!(matches!(
        adapter.commit_tri(0, 0, 2),
        Err(D3d7Error::CommitOverflow { .. })
    ));
    assert!(matches!(
        adapter.add_tri(-1, 0, 1),
        Err(D3d7Error::InvalidBucket { .. })
    ));
    assert!(matches!(
        adapter.add_tri(0, 300, 1),
        Err(D3d7Error::InvalidMaterial(_))
    ));
    // Close the open scene without drawing invalid geometry.
    let frame = finish(&mut adapter);
    assert_eq!(frame.width(), WIDTH);
}

#[test]
fn d3d7_order_table_sorted_flush_and_errors() {
    let mut adapter = new_adapter();
    set_black_clear(&mut adapter);

    let add_order_tri = |adapter: &mut D3d7Renderer,
                         bucket: i32,
                         material: i32,
                         order_z: f32,
                         vertex_z: f32,
                         color: u32| {
        let vertices = adapter
            .add_tri_to_order_table(bucket, material, 1, order_z)
            .expect("order add");
        vertices[0] = vtx(0.0, 0.0, vertex_z, color, 0.0, 0.0);
        vertices[1] = vtx(90.0, 0.0, vertex_z, color, 0.0, 0.0);
        vertices[2] = vtx(0.0, 90.0, vertex_z, color, 0.0, 0.0);
        adapter
            .commit_tri_to_order_table(bucket, material, 1)
            .expect("order commit");
    };

    // Far blue triangle committed before near red triangle: sorted flush draws
    // near first; depth test keeps near red on top.
    begin(&mut adapter);
    add_order_tri(&mut adapter, 0, 0, 0.8, 0.8, d3dcolor_rgb(0, 0, 255));
    add_order_tri(&mut adapter, 0, 0, 0.2, 0.2, d3dcolor_rgb(255, 0, 0));
    let frame = finish(&mut adapter);
    assert_pixel(&frame, 10, 10, [255, 0, 0, 255], "nearer triangle wins");
    assert_eq!(adapter.diagnostics().order_entries_flushed, 2);

    // Prove ascending-z draw order itself: disable depth compare/write, so
    // the last entry drawn wins. Ascending order draws far (0.8) last.
    set_black_clear(&mut adapter);
    begin(&mut adapter);
    adapter.render_state_set(0, 0x0C, 7).unwrap(); // Always
    adapter.render_state_set(0, 0x0B, 0).unwrap(); // no depth write
    add_order_tri(&mut adapter, 0, 0, 0.8, 0.0, d3dcolor_rgb(0, 0, 255));
    add_order_tri(&mut adapter, 0, 0, 0.2, 0.0, d3dcolor_rgb(255, 0, 0));
    let frame = finish(&mut adapter);
    assert_pixel(&frame, 10, 10, [0, 0, 255, 255], "ascending z flush order");

    // Invalid order z values and order-table capacity errors.
    begin(&mut adapter);
    assert!(matches!(
        adapter.add_tri_to_order_table(0, 0, 1, -0.1),
        Err(D3d7Error::InvalidOrderZ(_))
    ));
    assert!(matches!(
        adapter.add_tri_to_order_table(0, 0, 1, f32::NAN),
        Err(D3d7Error::InvalidOrderZ(_))
    ));
    assert!(matches!(
        adapter.add_tri_to_order_table(0, 0, 1, 1.5),
        Err(D3d7Error::InvalidOrderZ(_))
    ));
    let frame = finish(&mut adapter);
    assert_eq!(frame.width(), WIDTH);

    let config = RenderConfig::headless(WIDTH, HEIGHT);
    let mut tiny = D3d7Renderer::new_with_desc(&config, D3d7InitDesc::new(5, 30, 16, 1))
        .expect("tiny order table");
    tiny.open_mode(D3d7OpenDesc::default()).unwrap();
    set_black_clear(&mut tiny);
    begin(&mut tiny);
    add_order_tri(&mut tiny, 0, 0, 0.5, 0.5, d3dcolor_rgb(255, 0, 0));
    assert!(matches!(
        add_order_tri_result(&mut tiny),
        Err(D3d7Error::OrderTableOverflow { capacity: 1 })
    ));
    let _ = finish(&mut tiny);
}

fn add_order_tri_result(adapter: &mut D3d7Renderer) -> Result<(), D3d7Error> {
    let vertices = adapter.add_tri_to_order_table(0, 0, 1, 0.5)?;
    vertices[0] = vtx(0.0, 0.0, 0.5, d3dcolor_rgb(0, 0, 255), 0.0, 0.0);
    vertices[1] = vtx(10.0, 0.0, 0.5, d3dcolor_rgb(0, 0, 255), 0.0, 0.0);
    vertices[2] = vtx(0.0, 10.0, 0.5, d3dcolor_rgb(0, 0, 255), 0.0, 0.0);
    adapter.commit_tri_to_order_table(0, 0, 1)
}

#[test]
fn d3d7_texture_slots_raw_b16_overwrite_destroy() {
    let mut adapter = new_adapter();
    set_black_clear(&mut adapter);

    adapter.begin_texture_creation().unwrap();
    // Slot 0 holds raw 2x2 RGBA.
    adapter
        .create_texture(0, &TextureDesc::raw_rgba(2, 2))
        .unwrap();
    // Slot 5 is a 256x256 A1R5G5B5 .b16 page.
    adapter
        .create_texture(5, &TextureDesc::b16_a1r5g5b5(256, 256))
        .unwrap();
    let stats = adapter.end_texture_creation().unwrap();
    assert_eq!(stats.created_slots, 2);
    assert_eq!(stats.live_slots, 2);
    assert_eq!(stats.failed_slots, 0);
    assert_eq!(stats.slot_status[0], 0);
    assert_eq!(stats.slot_status[5], 0);
    assert_eq!(stats.slot_status[1], 255);
    assert!(adapter.slot_handle(0).unwrap().is_some());
    assert_eq!(adapter.texture_count(), 2);

    // Overwrite slot 0 red, render it, then overwrite green and render again.
    adapter
        .overwrite_texture(0, 0, &[255, 0, 0, 255].repeat(4))
        .unwrap();
    begin(&mut adapter);
    fill_quad(
        &mut adapter,
        0,
        0,
        (0.0, 0.0, 64.0, 64.0),
        0.0,
        d3dcolor_rgb(255, 255, 255),
        (0.0, 0.0, 1.0, 1.0),
    )
    .unwrap();
    let frame = finish(&mut adapter);
    assert_pixel(&frame, 16, 16, [255, 0, 0, 255], "slot 0 red");

    adapter
        .overwrite_texture(0, 0, &[0, 255, 0, 255].repeat(4))
        .unwrap();
    begin(&mut adapter);
    fill_quad(
        &mut adapter,
        0,
        0,
        (0.0, 0.0, 64.0, 64.0),
        0.0,
        d3dcolor_rgb(255, 255, 255),
        (0.0, 0.0, 1.0, 1.0),
    )
    .unwrap();
    let frame = finish(&mut adapter);
    assert_pixel(&frame, 16, 16, [0, 255, 0, 255], "slot 0 overwritten green");
    assert_eq!(adapter.texture_stats().overwrites, 2);

    // Overwrite slot 5 with a b16 page and draw it full-screen.
    adapter
        .overwrite_texture(5, 0, &b16_quadrant_page())
        .unwrap();
    set_black_clear(&mut adapter);
    begin(&mut adapter);
    fill_quad(
        &mut adapter,
        0,
        5,
        (0.0, 0.0, WIDTH as f32, HEIGHT as f32),
        0.0,
        d3dcolor_rgb(255, 255, 255),
        (0.0, 0.0, 1.0, 1.0),
    )
    .unwrap();
    let frame = finish(&mut adapter);
    assert_pixel(&frame, 80, 60, [255, 0, 0, 255], "b16 TL red");
    assert_pixel(&frame, 240, 60, [0, 255, 0, 255], "b16 TR green");
    assert_pixel(&frame, 80, 180, [0, 0, 255, 255], "b16 BL blue");
    // Transparent quadrant is discarded by alpha test and leaves black clear.
    assert_pixel(&frame, 240, 180, [0, 0, 0, 255], "b16 BR transparent");

    // Destroy all slots and verify handles disappear.
    adapter.destroy_all_textures().unwrap();
    assert_eq!(adapter.texture_count(), 0);
    assert_eq!(adapter.texture_stats().live_slots, 0);
    assert!(adapter.slot_handle(0).unwrap().is_none());
    assert!(matches!(
        adapter.overwrite_texture(0, 0, &[0u8; 16]),
        Err(D3d7Error::SlotNotCreated(0))
    ));
}

#[test]
fn d3d7_texture_formats_palette_and_conversion_errors() {
    let mut adapter = new_adapter();
    set_black_clear(&mut adapter);

    // Palette 8-bit source: index 0 red, index 1 green.
    let mut palette = Palette::identity();
    palette.entries[0] = [255, 0, 0, 255];
    palette.entries[1] = [0, 255, 0, 255];
    palette.entries[2] = [0, 0, 0, 0];
    let desc = TextureDesc::new(2, 2, 0x1, 0x4); // palette -> A1R5G5B5
    adapter.begin_texture_creation().unwrap();
    adapter.create_texture(3, &desc).unwrap();
    adapter.end_texture_creation().unwrap();
    adapter
        .overwrite_texture_with_palette(3, 0, &[0, 1, 1, 2], &palette)
        .unwrap();

    begin(&mut adapter);
    fill_quad(
        &mut adapter,
        0,
        3,
        (0.0, 0.0, 64.0, 64.0),
        0.0,
        d3dcolor_rgb(255, 255, 255),
        (0.0, 0.0, 1.0, 1.0),
    )
    .unwrap();
    let frame = finish(&mut adapter);
    assert_pixel(&frame, 8, 8, [255, 0, 0, 255], "palette TL red");
    assert_pixel(&frame, 56, 8, [0, 255, 0, 255], "palette TR green");
    assert_pixel(&frame, 56, 56, [0, 0, 0, 255], "palette BR transparent");
    assert_pixel(&frame, 8, 56, [0, 255, 0, 255], "palette BL green");

    // Missing palette error on 8-bit source overwrite.
    adapter.begin_texture_creation().unwrap();
    adapter
        .create_texture(4, &TextureDesc::palette8(2, 2, None))
        .unwrap();
    adapter.end_texture_creation().unwrap();
    assert!(matches!(
        adapter.overwrite_texture(4, 0, &[0, 0, 0, 0]),
        Err(D3d7Error::MissingPalette)
    ));

    // Unsupported formats, invalid slots, duplicate slots, and creation order.
    assert!(matches!(
        adapter.create_texture(9, &TextureDesc::raw_rgba(2, 2)),
        Err(D3d7Error::TextureCreationState(_))
    ));
    adapter.begin_texture_creation().unwrap();
    assert!(matches!(
        adapter.create_texture(300, &TextureDesc::raw_rgba(2, 2)),
        Err(D3d7Error::InvalidSlot(300))
    ));
    assert!(matches!(
        adapter.create_texture(10, &TextureDesc::new(2, 2, 0x10000, 0x80)),
        Err(D3d7Error::UnsupportedFormat { .. })
    ));
    assert!(matches!(
        adapter.create_texture(10, &TextureDesc::new(2, 2, 0x80, 0x1)),
        Err(D3d7Error::UnsupportedFormat { .. })
    ));
    assert!(matches!(
        adapter.create_texture(3, &TextureDesc::raw_rgba(2, 2)),
        Err(D3d7Error::DuplicateSlot(3))
    ));
    adapter
        .create_texture(11, &TextureDesc::raw_rgba(2, 2))
        .unwrap();
    adapter.end_texture_creation().unwrap();
    assert!(matches!(
        adapter.overwrite_texture(11, 0, &[0u8; 3]),
        Err(D3d7Error::InvalidTextureData(_))
    ));
    // A0R? 16-bit source conversion: R5G6B5 red word 0xF800.
    let config = RenderConfig::headless(WIDTH, HEIGHT);
    let mut conv = D3d7Renderer::new(&config).unwrap();
    conv.open_mode(D3d7OpenDesc::default()).unwrap();
    set_black_clear(&mut conv);
    conv.begin_texture_creation().unwrap();
    // 1x1 source slots with different conversion formats.
    conv.create_texture(1, &TextureDesc::new(1, 1, 0x10, 0x80))
        .unwrap(); // R5G6B5 -> RGBA8
    conv.create_texture(2, &TextureDesc::new(1, 1, 0x2, 0x80))
        .unwrap(); // A4R4G4B4 -> RGBA8
    conv.create_texture(3, &TextureDesc::new(1, 1, 0x8, 0x80))
        .unwrap(); // X1R5G5B5 -> RGBA8
    conv.create_texture(4, &TextureDesc::new(1, 1, 0x20, 0x80))
        .unwrap(); // RGB8 -> RGBA8
    conv.end_texture_creation().unwrap();
    conv.overwrite_texture(1, 0, &0xF800u16.to_le_bytes())
        .unwrap();
    conv.overwrite_texture(2, 0, &0xFF00u16.to_le_bytes())
        .unwrap();
    conv.overwrite_texture(3, 0, &0x7C00u16.to_le_bytes())
        .unwrap();
    conv.overwrite_texture(4, 0, &[10, 20, 30]).unwrap();
    begin(&mut conv);
    for (index, slot) in [1, 2, 3, 4].into_iter().enumerate() {
        let x = 20.0 * index as f32;
        fill_quad(
            &mut conv,
            0,
            slot,
            (x, 0.0, x + 20.0, 20.0),
            0.0,
            d3dcolor_rgb(255, 255, 255),
            (0.0, 0.0, 1.0, 1.0),
        )
        .unwrap();
    }
    let frame = finish(&mut conv);
    assert_pixel(&frame, 5, 5, [255, 0, 0, 255], "R5G6B5 red");
    assert_pixel(&frame, 25, 5, [255, 0, 0, 255], "A4R4G4B4 red");
    assert_pixel(&frame, 45, 5, [255, 0, 0, 255], "X1R5G5B5 red");
    assert_pixel(&frame, 65, 5, [10, 20, 30, 255], "RGB8");
}

#[test]
fn d3d7_alpha_test_reference_and_blend_behavior() {
    let mut adapter = new_adapter();
    set_black_clear(&mut adapter);
    install_raw_rgba(&mut adapter, 1, 1, 1, &[255, 0, 0, 100]).unwrap();

    // Alpha test ref 128, GREATER: alpha 100 is discarded; blue clear remains.
    set_black_clear(&mut adapter);
    adapter
        .set_buffer_clear(D3DCLEAR_TARGET, d3dcolor_argb(255, 0, 0, 255))
        .unwrap();
    adapter.render_state_set(0, 7, 128).unwrap();
    begin(&mut adapter);
    fill_quad(
        &mut adapter,
        0,
        1,
        (0.0, 0.0, 64.0, 64.0),
        0.0,
        d3dcolor_rgb(255, 255, 255),
        (0.0, 0.0, 1.0, 1.0),
    )
    .unwrap();
    let frame = finish(&mut adapter);
    assert_pixel(&frame, 16, 16, [0, 0, 255, 255], "alpha test discards");

    // Lower ref to 50: alpha 100 passes and blends red over blue.
    adapter
        .set_buffer_clear(D3DCLEAR_TARGET, d3dcolor_argb(255, 0, 0, 255))
        .unwrap();
    adapter.render_state_set(0, 7, 50).unwrap();
    begin(&mut adapter);
    fill_quad(
        &mut adapter,
        0,
        1,
        (0.0, 0.0, 64.0, 64.0),
        0.0,
        d3dcolor_rgb(255, 255, 255),
        (0.0, 0.0, 1.0, 1.0),
    )
    .unwrap();
    let frame = finish(&mut adapter);
    let blended = pixel(&frame, 16, 16);
    assert!(
        blended[0] > 80 && blended[2] > 100,
        "blended pixel {blended:?}"
    );
}

#[test]
fn d3d7_active_bucket_first_use_order_and_endframe_boundary() {
    let mut adapter = new_adapter();
    set_black_clear(&mut adapter);

    // Frame 1: bucket 2 red first, then bucket 1 additive blue. Active order is
    // [2, 1], so the overlap is red + blue = magenta.
    begin(&mut adapter);
    fill_quad(
        &mut adapter,
        2,
        0,
        (0.0, 0.0, 80.0, 80.0),
        0.0,
        d3dcolor_rgb(255, 0, 0),
        (0.0, 0.0, 1.0, 1.0),
    )
    .unwrap();
    fill_quad(
        &mut adapter,
        1,
        0,
        (20.0, 20.0, 100.0, 100.0),
        0.0,
        d3dcolor_rgb(0, 0, 255),
        (0.0, 0.0, 1.0, 1.0),
    )
    .unwrap();
    adapter.end_frame().unwrap();
    // EndFrame flushed into the open renderer frame but did not capture/present.
    assert!(adapter.last_frame().is_none());
    assert_eq!(adapter.present_count(), 0);
    let frame = adapter.end_scene().unwrap();
    assert_eq!(adapter.present_count(), 1);
    assert_pixel(&frame, 40, 40, [255, 0, 255, 255], "red then additive blue");
    assert_pixel(&frame, 10, 10, [255, 0, 0, 255], "red only");
    assert_pixel(&frame, 80, 80, [0, 0, 255, 255], "blue only");

    // Frame 2: reverse active order. Bucket 1 additive blue first, then bucket
    // 2 straight red overwrites the overlap to red.
    set_black_clear(&mut adapter);
    begin(&mut adapter);
    fill_quad(
        &mut adapter,
        1,
        0,
        (20.0, 20.0, 100.0, 100.0),
        0.0,
        d3dcolor_rgb(0, 0, 255),
        (0.0, 0.0, 1.0, 1.0),
    )
    .unwrap();
    fill_quad(
        &mut adapter,
        2,
        0,
        (0.0, 0.0, 80.0, 80.0),
        0.0,
        d3dcolor_rgb(255, 0, 0),
        (0.0, 0.0, 1.0, 1.0),
    )
    .unwrap();
    let frame = finish(&mut adapter);
    assert_pixel(&frame, 40, 40, [255, 0, 0, 255], "additive blue then red");
    assert_pixel(&frame, 80, 80, [0, 0, 255, 255], "blue outside red");
}

#[test]
fn d3d7_frame_lifecycle_clear_persistence_and_flags() {
    let mut adapter = new_adapter();
    // Lifecycle errors before a scene:
    assert!(matches!(adapter.start_frame(), Err(D3d7Error::NotInScene)));
    assert!(matches!(adapter.end_frame(), Err(D3d7Error::NotInScene)));
    assert!(matches!(adapter.end_scene(), Err(D3d7Error::NotInScene)));
    assert!(matches!(
        adapter.add_tri(0, 0, 1),
        Err(D3d7Error::NotInFrame)
    ));

    // Default clear flags are 0: first frame initializes black.
    assert_eq!(adapter.clear_flags(), 0);
    begin(&mut adapter);
    assert!(matches!(
        adapter.start_scene(),
        Err(D3d7Error::SceneAlreadyOpen)
    ));
    // Cannot call begin again while scene is open; use start_frame guard.
    adapter.end_frame().unwrap();
    assert!(adapter.last_frame().is_none());
    let frame = adapter.end_scene().unwrap();
    assert_eq!(frame.width(), WIDTH);
    assert_eq!(frame.height(), HEIGHT);
    assert_eq!(pixel(&frame, 0, 0), [0, 0, 0, 255]);
    assert_eq!(adapter.present_count(), 1);

    // Draw red in the next frame with no clear. The previous black/red target
    // persists across frames when clear flags stay 0.
    adapter.start_scene().unwrap();
    adapter.start_frame().unwrap();
    assert!(matches!(
        adapter.start_frame(),
        Err(D3d7Error::FrameAlreadyOpen)
    ));
    fill_quad(
        &mut adapter,
        0,
        0,
        (0.0, 0.0, 64.0, 64.0),
        0.0,
        d3dcolor_rgb(255, 0, 0),
        (0.0, 0.0, 1.0, 1.0),
    )
    .unwrap();
    let frame = finish(&mut adapter);
    assert_pixel(&frame, 16, 16, [255, 0, 0, 255], "red draw");
    assert_pixel(&frame, 200, 200, [0, 0, 0, 255], "black already");

    // Next frame draws nothing and skips clear: red persists.
    begin(&mut adapter);
    let frame = finish(&mut adapter);
    assert_pixel(&frame, 16, 16, [255, 0, 0, 255], "no-clear persistence");
    assert_eq!(adapter.diagnostics().frames, 3);
    assert_eq!(adapter.present_count(), 3);

    // set_buffer_clear target flag clears to the stored color.
    adapter
        .set_buffer_clear(D3DCLEAR_TARGET, d3dcolor_argb(255, 0, 0, 255))
        .unwrap();
    assert_eq!(
        adapter.clear_color(),
        color_from_d3dcolor(d3dcolor_argb(255, 0, 0, 255))
    );
    begin(&mut adapter);
    let frame = finish(&mut adapter);
    assert_pixel(&frame, 16, 16, [0, 0, 255, 255], "blue clear");
    assert_pixel(&frame, 200, 200, [0, 0, 255, 255], "blue clear corner");

    // Flags 0 with a stored color skips the clear and preserves blue.
    adapter
        .set_buffer_clear(0, d3dcolor_argb(255, 255, 0, 0))
        .unwrap();
    begin(&mut adapter);
    let frame = finish(&mut adapter);
    assert_pixel(&frame, 16, 16, [0, 0, 255, 255], "stored color ignored");

    // Suppressed internal present plus explicit FlipScene.
    let mut suppressed = D3d7Renderer::new(&RenderConfig::headless(64, 64)).unwrap();
    suppressed
        .open_mode(D3d7OpenDesc {
            suppress_internal_present: true,
            antialias: true,
            windowed: false,
        })
        .unwrap();
    suppressed.start_scene().unwrap();
    suppressed.start_frame().unwrap();
    suppressed.end_frame().unwrap();
    let frame = suppressed.end_scene().unwrap();
    assert_eq!(frame.width(), 64);
    assert_eq!(suppressed.present_count(), 0);
    suppressed.flip_scene(1).unwrap();
    assert_eq!(suppressed.present_count(), 1);
    assert_eq!(suppressed.diagnostics().flips, 1);
    assert_eq!(suppressed.last_flip_mode(), Some(1));

    // Resize between frames and verify canvas scaling to the new target.
    adapter.resize(160, 120).unwrap();
    adapter
        .set_buffer_clear(D3DCLEAR_TARGET, d3dcolor_argb(255, 0, 0, 0))
        .unwrap();
    begin(&mut adapter);
    {
        let vertices = adapter.add_tri(0, 0, 2).unwrap();
        let z = 0.0;
        let c = d3dcolor_rgb(0, 255, 0);
        vertices[0] = opensoulbringer::d3d7::D3d7Vertex::new(0.0, 0.0, z, 0.0, 0.0, c);
        vertices[1] = opensoulbringer::d3d7::D3d7Vertex::new(640.0, 0.0, z, 1.0, 0.0, c);
        vertices[2] = opensoulbringer::d3d7::D3d7Vertex::new(640.0, 480.0, z, 1.0, 1.0, c);
        vertices[3] = opensoulbringer::d3d7::D3d7Vertex::new(0.0, 0.0, z, 0.0, 0.0, c);
        vertices[4] = opensoulbringer::d3d7::D3d7Vertex::new(640.0, 480.0, z, 1.0, 1.0, c);
        vertices[5] = opensoulbringer::d3d7::D3d7Vertex::new(0.0, 480.0, z, 0.0, 1.0, c);
    }
    adapter.commit_tri(0, 0, 2).unwrap();
    let frame = finish(&mut adapter);
    assert_eq!((frame.width(), frame.height()), (160, 120));
    assert_pixel(&frame, 80, 60, [0, 255, 0, 255], "scaled full canvas");
}

#[test]
fn d3d7_determinism_same_stream_identical_frames() {
    fn setup_and_render(config: &RenderConfig) -> RgbaFrame {
        let mut adapter = D3d7Renderer::new(config).unwrap();
        adapter.open_mode(D3d7OpenDesc::default()).unwrap();
        adapter
            .set_buffer_clear(D3DCLEAR_TARGET, d3dcolor_argb(255, 16, 20, 24))
            .unwrap();
        install_raw_rgba(&mut adapter, 1, 4, 4, &quadrant_rgba(4, 4)).unwrap();
        adapter.start_scene().unwrap();
        adapter.start_frame().unwrap();
        // Textured quad.
        fill_quad(
            &mut adapter,
            0,
            1,
            (10.0, 10.0, 74.0, 74.0),
            0.4,
            d3dcolor_rgb(255, 255, 255),
            (0.0, 0.0, 1.0, 1.0),
        )
        .unwrap();
        // Order-table triangle.
        {
            let vertices = adapter.add_tri_to_order_table(0, 0, 1, 0.6).unwrap();
            vertices[0] = vtx(100.0, 20.0, 0.6, d3dcolor_rgb(220, 40, 40), 0.0, 0.0);
            vertices[1] = vtx(170.0, 20.0, 0.6, d3dcolor_rgb(220, 40, 40), 0.0, 0.0);
            vertices[2] = vtx(100.0, 90.0, 0.6, d3dcolor_rgb(220, 40, 40), 0.0, 0.0);
        }
        adapter.commit_tri_to_order_table(0, 0, 1).unwrap();
        // Line and dot.
        {
            let line = adapter.add_line(1, 0, 1).unwrap();
            line[0] = vtx(20.0, 150.0, 0.0, d3dcolor_rgb(0, 200, 255), 0.0, 0.0);
            line[1] = vtx(220.0, 150.0, 0.0, d3dcolor_rgb(0, 200, 255), 0.0, 0.0);
        }
        adapter.commit_line(1, 0, 1).unwrap();
        {
            let dots = adapter.add_dot(2, 0, 1).unwrap();
            dots[0] = vtx(200.0, 200.0, 0.0, d3dcolor_rgb(255, 255, 255), 0.0, 0.0);
        }
        adapter.commit_dot(2, 0, 1).unwrap();
        adapter.end_frame().unwrap();
        adapter.end_scene().unwrap()
    }

    let config = RenderConfig::headless(WIDTH, HEIGHT);
    let frame_a = setup_and_render(&config);
    let frame_b = setup_and_render(&config);
    assert_eq!(frame_a.pixels(), frame_b.pixels());
    assert_eq!(frame_a, frame_b);
}

#[test]
fn d3d7_generic_direct_primitives_and_order_variants() {
    let mut adapter = new_adapter();
    set_black_clear(&mut adapter);
    begin(&mut adapter);

    // AddPrim/CommitPrim triangle fan.
    {
        let fan = adapter.add_prim(2, 0, 6, 4, 0x49).expect("add fan");
        let color = d3dcolor_rgb(200, 0, 0);
        fan[0] = vtx(0.0, 0.0, 0.0, color, 0.0, 0.0);
        fan[1] = vtx(40.0, 0.0, 0.0, color, 0.0, 0.0);
        fan[2] = vtx(40.0, 40.0, 0.0, color, 0.0, 0.0);
        fan[3] = vtx(0.0, 40.0, 0.0, color, 0.0, 0.0);
    }
    adapter.commit_prim(2, 0, 4).unwrap();

    // DirectCommitPrim triangle list.
    let green = d3dcolor_rgb(0, 200, 0);
    adapter
        .direct_commit_prim(
            0,
            0,
            PrimType::TriangleList.as_i32(),
            &[
                vtx(60.0, 0.0, 0.0, green, 0.0, 0.0),
                vtx(100.0, 0.0, 0.0, green, 0.0, 0.0),
                vtx(60.0, 40.0, 0.0, green, 0.0, 0.0),
            ],
        )
        .unwrap();

    // DirectIndexedCommitPrim triangle list.
    let blue = d3dcolor_rgb(0, 0, 200);
    adapter
        .direct_indexed_commit_prim(
            0,
            0,
            PrimType::TriangleList.as_i32(),
            &[
                vtx(120.0, 0.0, 0.0, blue, 0.0, 0.0),
                vtx(160.0, 0.0, 0.0, blue, 0.0, 0.0),
                vtx(120.0, 40.0, 0.0, blue, 0.0, 0.0),
            ],
            &[0, 1, 2],
        )
        .unwrap();

    // Order-table line, dot, and strip variants.
    {
        let line = adapter.add_line_to_order_table(0, 0, 1, 0.3).unwrap();
        line[0] = vtx(20.0, 80.0, 0.3, d3dcolor_rgb(0, 255, 255), 0.0, 0.0);
        line[1] = vtx(80.0, 80.0, 0.3, d3dcolor_rgb(0, 255, 255), 0.0, 0.0);
    }
    adapter.commit_line_to_order_table(0, 0, 1).unwrap();
    {
        let dots = adapter.add_dot_to_order_table(0, 0, 1, 0.4).unwrap();
        dots[0] = vtx(150.0, 100.0, 0.4, d3dcolor_rgb(255, 255, 0), 0.0, 0.0);
    }
    adapter.commit_dot_to_order_table(0, 0, 1).unwrap();
    {
        let strip = adapter.add_tri_strip_to_order_table(0, 0, 1, 0.5).unwrap();
        let color = d3dcolor_rgb(200, 0, 200);
        strip[0] = vtx(200.0, 0.0, 0.5, color, 0.0, 0.0);
        strip[1] = vtx(260.0, 0.0, 0.5, color, 1.0, 0.0);
        strip[2] = vtx(200.0, 60.0, 0.5, color, 0.0, 1.0);
    }
    adapter.commit_tri_strip_to_order_table(0, 0, 1).unwrap();

    let frame = finish(&mut adapter);
    assert_pixel(&frame, 10, 10, [200, 0, 0, 255], "AddPrim fan");
    assert_pixel(&frame, 65, 10, [0, 200, 0, 255], "DirectCommitPrim");
    assert_pixel(&frame, 125, 10, [0, 0, 200, 255], "DirectIndexedCommitPrim");
    assert_pixel(&frame, 40, 80, [0, 255, 255, 255], "order line");
    assert_pixel(&frame, 150, 100, [255, 255, 0, 255], "order dot");
    assert_pixel(&frame, 205, 10, [200, 0, 200, 255], "order strip");
}

#[test]
fn d3d7_stubs_metadata_and_helpers() {
    let mut adapter = new_adapter();

    for (result, export) in [
        (adapter.dump_scene(), "DumpScene"),
        (adapter.render_logo(), "RenderLogo"),
        (adapter.buffer_lock(), "BufferLock"),
        (adapter.buffer_unlock(), "BufferUnLock"),
        (adapter.get_status_data(), "GetStatusData"),
        (adapter.set_render_target(), "SetRenderTarget"),
    ] {
        match result {
            Err(D3d7Error::StubAssert { export: actual, .. }) => assert_eq!(actual, export),
            other => panic!("expected stub error for {export}, got {other:?}"),
        }
    }

    let ramp = adapter.stealth_extension(1).expect("gamma ramp").clone();
    assert_eq!(Some(&ramp), adapter.gamma_ramp());
    assert_eq!(ramp.red[255], 65535);
    assert!(adapter.stealth_extension(2).is_none());
    assert!(adapter.stealth_extension(4).is_none());
    assert_eq!(adapter.stealth_draw_flags(), [true, true]);
    assert!(adapter.stealth_extension(3).is_none());

    let description = adapter.get_dll_description();
    assert!(description.contains("Direct3D 7 Render Dll"));
    assert!(description.contains("Apr 13 2000"));
    let devices = adapter.detect();
    assert_eq!(devices.len(), 1);
    assert!(!devices[0].adapter_name.is_empty());
    adapter.select_device(0).unwrap();
    assert_eq!(adapter.selected_device(), Some(0));
    assert!(adapter.select_device(-1).is_err());

    // Fog, transforms, lights, and legacy no-ops.
    adapter.set_up_fog(1, 1.0, 100.0, 0xFF0000).unwrap();
    adapter.set_fog(1).unwrap();
    assert_eq!(adapter.fog_config(), Some((1, 1.0, 100.0, 0xFF0000)));
    assert!(adapter.fog_enabled());
    let identity: [f32; 16] = std::array::from_fn(|index| if index % 5 == 0 { 1.0 } else { 0.0 });
    adapter.set_local_to_world_transform(&identity).unwrap();
    adapter.set_world_to_view_transform(&identity).unwrap();
    adapter.set_view_to_screen_transform(&identity).unwrap();
    assert_eq!(adapter.transforms()[0], identity);
    adapter.create_light_slot().unwrap();
    adapter.add_light(0, 0, &[0u8; 4]).unwrap();
    adapter.set_light_state(0, 0, 1).unwrap();
    adapter.set_light_position(0, 0, &[0.0, 0.0, 0.0]).unwrap();
    adapter.set_light_direction(0, 0, &[0.0, 1.0, 0.0]).unwrap();
    adapter
        .set_light_colour(0, 0, &[1.0, 1.0, 1.0, 1.0])
        .unwrap();
    adapter.set_current_lights(0).unwrap();
    adapter.destroy_light(0, 0, 0).unwrap();
    adapter.destroy_light_slot(0).unwrap();
    assert_eq!(adapter.light_slot_count(), 1);
    assert_eq!(adapter.current_light_slot(), 0);
    adapter.set_global_palette(0, 256, None).unwrap();
    adapter.set_material().unwrap();

    // Buffer pool helpers.
    let handle = adapter.get_vertex_buffer(4, 0).unwrap();
    adapter.lock_vertex_buffer(handle).unwrap();
    assert_eq!(adapter.vertex_buffer_slice(handle).unwrap().len(), 4);
    adapter.unlock_vertex_buffer(handle).unwrap();
    adapter.return_vertex_buffer(handle).unwrap();
    assert!(adapter.return_vertex_buffer(handle).is_err());
    let handle = adapter.get_vertex_buffer(2, 0).unwrap();
    assert_eq!(adapter.vertex_buffer_slice(handle).unwrap().len(), 4);
    let index_handle = adapter.get_index_buffer(3).unwrap();
    assert_eq!(adapter.index_buffer_slice(index_handle).unwrap().len(), 3);
    adapter.return_index_buffer(index_handle).unwrap();

    // RenderTest draws a diagnostic fan during an open frame.
    adapter.start_scene().unwrap();
    adapter.start_frame().unwrap();
    adapter.render_test().unwrap();
    let frame = adapter.end_scene().unwrap();
    assert!(
        frame
            .pixels()
            .chunks_exact(4)
            .any(|pixel| pixel != [0, 0, 0, 255])
    );

    // ViewTexture draws a live slot and reports missing slots as errors.
    let mut view = new_adapter();
    set_black_clear(&mut view);
    install_raw_rgba(&mut view, 0, 2, 2, &[0, 255, 0, 255].repeat(4)).unwrap();
    view.start_scene().unwrap();
    view.start_frame().unwrap();
    assert!(matches!(
        view.view_texture(2, 0.0, 0.0, 64.0, 64.0, 0.0),
        Err(D3d7Error::MissingTexture(_))
    ));
    view.view_texture(1, 0.0, 0.0, 128.0, 128.0, 0.0).unwrap();
    let frame = view.end_scene().unwrap();
    assert_pixel(&frame, 16, 16, [0, 255, 0, 255], "ViewTexture slot 0");

    // OpenMode/CloseMode and window/task metadata helpers.
    assert!(adapter.window_handle().is_none());
    adapter.os_set_window_handle(0x1234).unwrap();
    assert_eq!(adapter.window_handle(), Some(0x1234));
    adapter.os_task_switch(1).unwrap();
    assert_eq!(adapter.task_switch_active(), Some(true));
    adapter.close_mode().unwrap();
    assert_eq!(adapter.texture_count(), 0);
    assert!(adapter.close_mode().is_ok());

    // Invalid initialise descriptors.
    let config = RenderConfig::headless(32, 32);
    let mut bad = D3d7Renderer::new(&config).unwrap();
    assert!(matches!(
        bad.initialise(D3d7InitDesc::new(0, 10, 10, 10)),
        Err(D3d7Error::InvalidInit(_))
    ));
    assert!(matches!(
        bad.initialise(D3d7InitDesc::new(5, 10, 0, 10)),
        Err(D3d7Error::InvalidInit(_))
    ));
    bad.initialise(D3d7InitDesc::new(2, 0, 10, 10)).unwrap();
    assert_eq!(bad.bucket_count(), 2);
}
