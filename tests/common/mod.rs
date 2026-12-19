//! Shared synthetic fixtures and helpers for the integration test suites.
//! Each suite root declares `mod common;` once; case files use `crate::common`.

#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Synthetic data root with a `demo` map, a `thard` level that has an extra
/// unused `ddoor.hed`, and all required support files.
pub struct Fixture {
    pub root: PathBuf,
}

impl Fixture {
    pub fn new() -> Self {
        let unique = COUNTER.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!(
            "opensoulbringer_world_fixture_{}_{}",
            std::process::id(),
            unique
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("data")).expect("create data dir");
        fs::create_dir_all(root.join("levels").join("demo")).expect("create demo level");
        fs::create_dir_all(root.join("levels").join("thard")).expect("create thard level");
        fs::create_dir_all(root.join("levels").join("demo").join("DP1"))
            .expect("create demo texture subdir");
        let fixture = Self { root };
        fixture.write_default_files();
        fixture
    }

    pub fn path(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }

    pub fn write(&self, relative: &str, bytes: &[u8]) {
        let path = self.path(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent");
        }
        fs::write(&path, bytes).expect("write fixture file");
    }

    pub fn write_text(&self, relative: &str, text: &str) {
        self.write(relative, text.as_bytes());
    }

    pub fn overwrite(&self, relative: &str, bytes: &[u8]) {
        self.write(relative, bytes);
    }

    fn write_default_files(&self) {
        self.write_text(
            "data/maps.dat",
            concat!(
                "DM\tdemo\t\tdemo.map\tDM_hut_out\r\n",
                "TD\tthard\t\tthar.map\tTD_TP\r\n",
                "\r\n",
            ),
        );
        self.write_text(
            "data/nwobj.dat",
            concat!(
                "8\r\n",
                "gem g1 demo 2 300 400 0 0 0 100\r\n",
                "sack s1 DEMO 1 500 600 200 1 1 90\r\n",
                "\tcoin c1 5 100\r\n",
                "gem g1 demo 1 700 800 350 0 0 70\r\n",
                "pick p1 other 1 10 10 0 0 0 50\r\n",
                "orphan o1 demo 1 10 10 0 1 0 100\r\n",
                "thing t1 Demo 1 768 512 10 0 0 80\r\n",
            ),
        );
        self.write_demo_level();
        self.write_thard_level();
        self.write_synthetic_b16();
    }

    fn write_demo_level(&self) {
        self.write_text(
            "levels/demo/demo.hed",
            "MAP NAME:demo.map\r\nDIMENSIONS: WIDTH:5 HEIGHT:5\r\nVER:4\r\n",
        );
        self.write("levels/demo/demo.map", &demo_map_bytes());
        self.write("levels/demo/demo.rom", &demo_rom_bytes());
        self.write("levels/demo/hcoll.dat", &demo_hcoll_bytes());
        self.write("levels/demo/invis.dat", &demo_invis_bytes());
        self.write("levels/demo/areas.dat", &demo_areas_bytes());
        self.write("levels/demo/demo.spg", &demo_spg_bytes());
        self.write("levels/demo/demo.spt", &demo_spt_bytes());
        self.write_text(
            "levels/demo/demo.dat",
            concat!(
                "SJLRESOURCEFILEV1.0\r\n",
                "MODELS=2\r\n",
                "MODEL=crate.ob\r\n",
                "MODEL=tree.ob\r\n",
                "O=0,X=300,Y=400,H=120,RX=0.000000,SX=1.000000,SY=1.000000,SZ=1.000000,DF=2,COL=0\r\n",
                "O=1,X=320,Y=420,H=150,RX=1.570630,SX=0.500000,SY=1.000000,SZ=1.000000,DF=2,COL=4\r\n",
                "O=0,X=1000,Y=1000,H=300,RX=0.000000,SX=1.000000,SY=1.000000,SZ=1.000000,DF=0,COL=2\r\n",
            ),
        );
        self.write_text("levels/demo/cam.dat", "1,2,3,4,5,6,pos01\r\nbad line\r\n");
        self.write_text(
            "levels/demo/doors.dat",
            concat!(
                "DOOR d1 2 1 0 0.03 1 0 demo\r\n",
                "9 100 200 300 110 210 310 1.5 3.0\r\n",
                "0 0 0 0 0 0 0 0 0\r\n",
                "0 0 0 0 0 0 0 0 0\r\n",
                "\r\n",
                "DOOR d2 1 1 0 0.5 0 0 demo\r\n",
                "5 700 800 900 710 810 910 0.0 1.0\r\n",
            ),
        );
        self.write_text(
            "levels/demo/spos.dat",
            concat!(
                "100,200,0.5,64,64\r\n",
                "DM_start\r\n",
                "NULL\r\n",
                "150,250,0.25,64,64\r\n",
                "pP_START\r\n",
                "NULL\r\n",
            ),
        );
        self.write_text(
            "levels/demo/tele.dat",
            "300,400,1.25,256,256\r\nDM_hut_out\r\nDM_hut_in\r\n",
        );
    }

    fn write_thard_level(&self) {
        // `ddoor.hed` is the unused VER:3 header without a matching map file.
        self.write_text(
            "levels/thard/ddoor.hed",
            "MAP NAME:ddoor.map\r\nDIMENSIONS: WIDTH:4 HEIGHT:4\r\nVER:3\r\n",
        );
        self.write_text(
            "levels/thard/thar.hed",
            "MAP NAME:thar.map\r\nDIMENSIONS: WIDTH:4 HEIGHT:4\r\nVER:4\r\n",
        );
        let mut map = vec![0u8; 16 * 56];
        for index in 0..16 {
            map[index * 56 + 0x29] = 1;
            map[index * 56 + 0x30..index * 56 + 0x34].copy_from_slice(&(-1i32).to_le_bytes());
        }
        self.write("levels/thard/thar.map", &map);
        self.write("levels/thard/thar.rom", &vec![0u8; 65536]);
        self.write("levels/thard/hcoll.dat", &vec![0u8; 65536]);
        self.write("levels/thard/areas.dat", &[]);
        self.write("levels/thard/thar.spg", &[]);
        self.write("levels/thard/thar.spt", &[]);
        self.write_text(
            "levels/thard/thar.dat",
            "SJLRESOURCEFILEV1.0\r\nMODELS=0\r\n",
        );
    }

    fn write_synthetic_b16(&self) {
        // Two 256x256 pages in a container: page 0 solid red, page 1 solid blue.
        let mut bytes = vec![0u8; 129];
        bytes[0] = 0;
        for slot in bytes.iter_mut().take(129).skip(1) {
            *slot = 0xFF;
        }
        bytes[35] = 0;
        bytes[36] = 1;
        // A1R5G5B5: alpha bit 15, r 14..10, g 9..5, b 4..0.
        let red: u16 = 0x8000 | (31 << 10);
        let mut page = Vec::with_capacity(2 * 131072);
        for _ in 0..65536 {
            page.extend_from_slice(&red.to_le_bytes());
        }
        let blue: u16 = 0x8000 | 31;
        for _ in 0..65536 {
            page.extend_from_slice(&blue.to_le_bytes());
        }
        bytes.extend_from_slice(&page);
        self.write("levels/demo/DP1/b16s.b16", &bytes);
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// Cell spec for the synthetic 4x4 demo map.
#[derive(Clone, Copy)]
pub struct CellSpec {
    pub us: [u32; 4],
    pub vs: [u32; 4],
    pub tpage: u8,
    pub reserved: [u8; 3],
    pub height: i32,
    pub lighting: u8,
    pub flags: u8,
    pub has_spt: u8,
    pub padding: u8,
    pub spt_id: u16,
    pub unknown_u16: u16,
    pub object_head: i32,
    pub cell_flags: i32,
}

impl CellSpec {
    fn zero() -> Self {
        Self {
            us: [0, 0x400000, 0x400000, 0],
            vs: [0, 0, 0x400000, 0x400000],
            tpage: 0,
            reserved: [0, 0, 0],
            height: 0,
            lighting: 0,
            flags: 0x01,
            has_spt: 0,
            padding: 0,
            spt_id: 0,
            unknown_u16: 0,
            object_head: -1,
            cell_flags: 0,
        }
    }
}

pub const DEMO_WIDTH: usize = 5;
pub const DEMO_HEIGHT: usize = 5;

pub fn demo_map_bytes() -> Vec<u8> {
    let mut specs = vec![CellSpec::zero(); DEMO_WIDTH * DEMO_HEIGHT];
    let set = |specs: &mut Vec<CellSpec>, x: usize, y: usize, spec: CellSpec| {
        specs[y * DEMO_WIDTH + x] = spec;
    };
    let mut cell = CellSpec::zero();
    cell.height = 0;
    cell.tpage = 0;
    cell.lighting = 8;
    cell.reserved = [1, 2, 3];
    cell.cell_flags = 4;
    set(&mut specs, 0, 0, cell);

    let mut cell = CellSpec::zero();
    cell.height = 100;
    set(&mut specs, 1, 0, cell);

    let mut cell = CellSpec::zero();
    cell.height = 1000;
    cell.flags = 0x02;
    cell.tpage = 1;
    cell.us = [3 * 0x400000, 0x3FFFFF, 0x3FFFFF, 3 * 0x400000];
    cell.vs = [2 * 0x400000, 2 * 0x400000, 3 * 0x400000, 3 * 0x400000];
    set(&mut specs, 2, 0, cell);

    let mut cell = CellSpec::zero();
    cell.height = 1100;
    set(&mut specs, 3, 0, cell);

    let mut cell = CellSpec::zero();
    cell.height = 200;
    set(&mut specs, 0, 1, cell);

    let mut cell = CellSpec::zero();
    cell.height = 300;
    cell.object_head = 1;
    set(&mut specs, 1, 1, cell);

    let mut cell = CellSpec::zero();
    cell.height = 1200;
    cell.has_spt = 0xF7;
    cell.spt_id = 3;
    set(&mut specs, 2, 1, cell);

    let mut cell = CellSpec::zero();
    cell.height = 1300;
    set(&mut specs, 3, 1, cell);

    let mut cell = CellSpec::zero();
    cell.height = 500;
    cell.has_spt = 0xF0;
    cell.spt_id = 0;
    set(&mut specs, 0, 2, cell);

    let mut cell = CellSpec::zero();
    cell.height = 700;
    cell.has_spt = 0xF1;
    cell.spt_id = 1;
    set(&mut specs, 1, 2, cell);

    let mut cell = CellSpec::zero();
    cell.height = 800;
    cell.has_spt = 0xF9;
    cell.spt_id = 2;
    set(&mut specs, 2, 2, cell);

    let mut cell = CellSpec::zero();
    cell.height = 900;
    set(&mut specs, 3, 2, cell);

    for x in 0..4 {
        let mut cell = CellSpec::zero();
        cell.height = 1000;
        if x == 3 {
            cell.object_head = 2;
        }
        set(&mut specs, x, 3, cell);
    }

    let mut out = Vec::with_capacity(DEMO_WIDTH * DEMO_HEIGHT * 56);
    for spec in specs {
        let mut record = [0u8; 56];
        for i in 0..4 {
            record[i * 4..i * 4 + 4].copy_from_slice(&spec.us[i].to_le_bytes());
            record[0x10 + i * 4..0x10 + i * 4 + 4].copy_from_slice(&spec.vs[i].to_le_bytes());
        }
        record[0x20] = spec.tpage;
        record[0x21..0x24].copy_from_slice(&spec.reserved);
        record[0x24..0x28].copy_from_slice(&spec.height.to_le_bytes());
        record[0x28] = spec.lighting;
        record[0x29] = spec.flags;
        record[0x2A] = spec.has_spt;
        record[0x2B] = spec.padding;
        record[0x2C..0x2E].copy_from_slice(&spec.spt_id.to_le_bytes());
        record[0x2E..0x30].copy_from_slice(&spec.unknown_u16.to_le_bytes());
        record[0x30..0x34].copy_from_slice(&spec.object_head.to_le_bytes());
        record[0x34..0x38].copy_from_slice(&spec.cell_flags.to_le_bytes());
        out.extend_from_slice(&record);
    }
    out
}

pub fn demo_rom_bytes() -> Vec<u8> {
    let mut rom = vec![0u8; 65536];
    let rooms = [
        0u8, 0, 1, 1, 0, // row 0
        0, 1, 1, 2, 0, // row 1
        2, 2, 2, 2, 0, // row 2
        0, 0, 1, 1, 0, // row 3
        0, 0, 0, 0, 0, // row 4
    ];
    rom[..25].copy_from_slice(&rooms);
    for byte in rom.iter_mut().skip(25).take(64) {
        *byte = 9;
    }
    rom
}

pub fn demo_hcoll_bytes() -> Vec<u8> {
    let mut hcoll = vec![0u8; 65536];
    // Block cells (1,1)=6, (2,2)=12, (3,3)=18 in a 5-wide grid.
    hcoll[6] = 1;
    hcoll[12] = 1;
    hcoll[18] = 1;
    // Stale nonzero bytes after the grid must be ignored.
    hcoll[100] = 1;
    hcoll[200] = 1;
    hcoll
}

pub fn demo_invis_bytes() -> Vec<u8> {
    let mut bytes = vec![0u8; 25 * 4];
    bytes[0..4].copy_from_slice(&[1, 3, 10, 20]);
    // Inactive cell with stale bytes 1..3; those must be ignored.
    bytes[4..8].copy_from_slice(&[0, 0xCD, 0xEE, 0xFF]);
    // Accept other nonzero active flags such as 0x20. Cell (1,1) has index 6.
    bytes[24..28].copy_from_slice(&[0x20, 7, 40, 50]);
    bytes
}

pub fn demo_areas_bytes() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&area_record("outside", &[(0, 0, 600, 600)]));
    out.extend_from_slice(&area_record(
        "spot",
        &[(300, 400, 400, 500), (1000, 1000, 1200, 1200)],
    ));
    out
}

pub fn area_record(name: &str, rects: &[(u16, u16, u16, u16)]) -> Vec<u8> {
    let mut record = vec![0u8; 296];
    for (index, &(x1, y1, x2, y2)) in rects.iter().enumerate().take(32) {
        let offset = index * 8;
        record[offset..offset + 2].copy_from_slice(&x1.to_le_bytes());
        record[offset + 2..offset + 4].copy_from_slice(&y1.to_le_bytes());
        record[offset + 4..offset + 6].copy_from_slice(&x2.to_le_bytes());
        record[offset + 6..offset + 8].copy_from_slice(&y2.to_le_bytes());
    }
    record[0x100..0x104].copy_from_slice(&(rects.len() as u32).to_le_bytes());
    let name_bytes = name.as_bytes();
    record[0x108..0x108 + name_bytes.len()].copy_from_slice(name_bytes);
    // Stale tail after the NUL terminator.
    for byte in record.iter_mut().skip(0x108 + name_bytes.len() + 1).take(4) {
        *byte = 0xCC;
    }
    record
}

pub fn demo_spg_bytes() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&spg_record(
        [0, 0x400000, 0x400000, 0],
        [0, 0, 0x400000, 0x400000],
        0,
    ));
    out.extend_from_slice(&spg_record(
        [0x100000, 0x200000, 0x200000, 0x100000],
        [0x100000, 0x100000, 0x200000, 0x200000],
        5,
    ));
    out
}

pub fn spg_record(us: [u32; 4], vs: [u32; 4], tpage: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(36);
    for value in us {
        out.extend_from_slice(&value.to_le_bytes());
    }
    for value in vs {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out.extend_from_slice(&tpage.to_le_bytes());
    out
}

pub fn demo_spt_bytes() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&spt_record(0, [50, 50, 50, 50], 128, 128));
    out.extend_from_slice(&spt_record(1, [25, 25, 25, 25], 64, 64));
    out.extend_from_slice(&spt_record(9, [-20, -20, -20, -20], 128, 128));
    out.extend_from_slice(&spt_record(7, [15, 15, 15, 15], 48, 32));
    out
}

pub fn spt_record(shape_type: u8, corner_dy: [i16; 4], bound_a: u16, bound_b: u16) -> Vec<u8> {
    let mut record = vec![0u8; 40];
    for (i, value) in (0..8).map(|i| (i + 1) as u16).enumerate() {
        record[i * 2..i * 2 + 2].copy_from_slice(&value.to_le_bytes());
    }
    for (i, value) in corner_dy.iter().enumerate() {
        record[0x10 + i * 2..0x10 + i * 2 + 2].copy_from_slice(&value.to_le_bytes());
    }
    if shape_type >= 5 {
        let value = corner_dy[0] as u16;
        record[0x18..0x1A].copy_from_slice(&value.to_le_bytes());
        record[0x1A..0x1C].copy_from_slice(&value.to_le_bytes());
    }
    if shape_type < 5 {
        record[0x20..0x22].copy_from_slice(&(corner_dy[0] as u16).to_le_bytes());
    }
    record[0x22] = shape_type;
    record[0x24..0x26].copy_from_slice(&bound_a.to_le_bytes());
    record[0x26..0x28].copy_from_slice(&bound_b.to_le_bytes());
    record
}

pub fn read_bytes(root: &Path, relative: &str) -> Vec<u8> {
    fs::read(root.join(relative)).expect("read fixture file")
}

impl Fixture {
    /// Write minimal humanoid `mcap` assets used by render3d follow tests:
    /// `SET.TY8`, synthetic `.cc0`/`.mpb`/`.trk` captures for every logical
    /// clip, and a `vigmcap.dat` capture mapping. The test loader exercises the
    /// same binary parsers and selection path as retail `mcap` data.
    pub fn write_synthetic_mcap(&self) {
        self.write_text("mcap/ctypes.txt", "male\n");
        self.write_text("mcap/MALE/SET.TY8", SYNTHETIC_SET_TY8);
        self.write(
            "mcap/MALE/NORM/startl.cc0",
            &synthetic_cc0(4, 0),
        );
        self.write(
            "mcap/MALE/NORM/walkl.mpb",
            &synthetic_mpb(6, 1),
        );
        self.write(
            "mcap/MALE/NORM/walkl.trk",
            &synthetic_trk(6),
        );
        self.write(
            "mcap/MALE/RUN/walkl.cc0",
            &synthetic_cc0(6, 2),
        );
        self.write(
            "mcap/MALE/COMB1/AHR2.cc0",
            &synthetic_cc0(5, 3),
        );
        self.write(
            "mcap/MALE/NORM/fall1.cc0",
            &synthetic_cc0(5, 4),
        );
        self.write(
            "mcap/SPECIAL/Mgc2.cc0",
            &synthetic_cc0(4, 5),
        );
        self.write_text(
            "data/vigmcap.dat",
            "cM_RING_BELL2\t\tMgc2\ncM_TALK_AGREE1\t\tMgc2\n",
        );
    }

    /// Write the synthetic `SPECIAL/MS2Ka1.cc0` neutral standing capture used
    /// by idle tests. Its pose is upright (vertical neck/head, flat feet).
    pub fn write_synthetic_standing_capture(&self) {
        self.write(
            "mcap/SPECIAL/MS2Ka1.cc0",
            &synthetic_standing_cc0(4),
        );
    }
}

const SYNTHETIC_SET_TY8: &str = "\
name=test
limbs=14
limb=head
type=1
point=0
point=3
point=2
limb=ruarm
type=1
point=5
point=7
point=21
limb=rlarm
type=1
point=7
point=9
point=23
limb=uarm
type=1
point=6
point=8
point=22
limb=larm
type=1
point=8
point=10
point=24
limb=ruleg
type=1
point=12
point=15
point=25
limb=rlleg
type=1
point=15
point=17
point=27
limb=uleg
type=1
point=13
point=16
point=26
limb=lleg
type=1
point=16
point=18
point=28
limb=rfoot
type=1
point=17
point=19
point=11
limb=foot
type=1
point=18
point=20
point=14
limb=body
type=1
point=3
point=4
point=1
limb=sword1
type=1
point=29
point=30
point=31
limb=sword2
type=1
point=32
point=33
point=34
";

fn synthetic_point(index: usize, frame: u32, variant: u32) -> [f32; 3] {
    let f = frame as f32;
    let v = variant as f32;
    let i = index as f32;
    let mut y = 300.0 - i * 7.0 + v * 3.0;
    if variant == 4 {
        y -= f * 24.0;
    }
    [
        i * 3.0 + v * 11.0 + f * (0.75 + (index % 4) as f32 * 0.25),
        y,
        ((index % 7) as f32 - 3.0) * 12.0
            + f * ((((index * 5) % 11) as f32) - 5.0) * 1.5,
    ]
}

fn synthetic_cc0(frame_count: u32, variant: u32) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&frame_count.to_le_bytes());
    let intervals = frame_count.saturating_sub(1);
    for record in 0..36usize {
        out.extend_from_slice(&intervals.to_le_bytes());
        for _ in 0..intervals {
            out.extend_from_slice(&1u16.to_le_bytes());
        }
        for frame in 0..frame_count {
            let point = if record == 0 {
                [frame as f32 * 3.0, variant as f32, 0.0]
            } else {
                synthetic_point(record - 1, frame, variant)
            };
            for value in point {
                out.extend_from_slice(&value.to_le_bytes());
            }
        }
    }
    out
}

fn synthetic_standing_cc0(frame_count: u32) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&frame_count.to_le_bytes());
    let intervals = frame_count.saturating_sub(1);
    for record in 0..36usize {
        out.extend_from_slice(&intervals.to_le_bytes());
        for _ in 0..intervals {
            out.extend_from_slice(&1u16.to_le_bytes());
        }
        for frame in 0..frame_count {
            let point = if record == 0 {
                [0.0, 0.0, 0.0]
            } else {
                synthetic_standing_point(record - 1, frame)
            };
            for value in point {
                out.extend_from_slice(&value.to_le_bytes());
            }
        }
    }
    out
}

fn synthetic_standing_point(index: usize, frame: u32) -> [f32; 3] {
    // Capture-local `(forward, up, right)`: upright torso and head, flat feet,
    // arms hanging at the sides. Adjacent frames vary slightly for clip tests.
    let side = if index % 2 == 0 { 1.0 } else { -1.0 };
    let bob = if frame % 2 == 0 { 0.0 } else { 0.5 };
    match index {
        0 => [0.0, 280.0 + bob, 0.0],
        3 => [0.0, 240.0 + bob, 0.0],
        4 => [0.0, 140.0 + bob, 0.0],
        5 => [0.0, 225.0 + bob, 28.0],
        6 => [0.0, 225.0 + bob, -28.0],
        7 => [0.0, 180.0 + bob, 34.0],
        8 => [0.0, 180.0 + bob, -34.0],
        9 => [2.0, 140.0 + bob, 42.0],
        10 => [2.0, 140.0 + bob, -42.0],
        12 | 13 => [0.0, 140.0 + bob, side * 20.0],
        15 | 16 => [0.0, 80.0 + bob, side * 20.0],
        17 | 18 => [-4.0, 10.0, side * 20.0],
        19 | 20 => [20.0, 2.0, side * 22.0],
        other => [0.0, 180.0 + bob, (other % 7) as f32 - 3.0],
    }
}

fn synthetic_mpb(frame_count: u32, variant: u32) -> Vec<u8> {
    let mut out = Vec::new();
    for frame in 0..frame_count {
        out.extend_from_slice(&35.0f32.to_le_bytes());
        for index in 0..35usize {
            for value in synthetic_point(index, frame, variant) {
                out.extend_from_slice(&value.to_le_bytes());
            }
        }
    }
    out
}

fn synthetic_trk(frame_count: u32) -> Vec<u8> {
    let mut out = Vec::new();
    for frame in 0..frame_count {
        for value in [1.0f32, frame as f32 * 2.0, 0.0, 0.0] {
            out.extend_from_slice(&value.to_le_bytes());
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Shared terrain, session, rendering, and CLI helpers
// ---------------------------------------------------------------------------

pub fn write_synthetic_palette(fixture: &Fixture) {
    let mut palette = vec![0u8; 768];
    // Palette index 1 red, index 2 blue (6-bit components scaled by 4).
    palette[3..6].copy_from_slice(&[63, 0, 0]);
    palette[6..9].copy_from_slice(&[0, 0, 63]);
    fixture.write("data/RPG.PAL", &palette);
}

pub fn write_synthetic_pages(fixture: &Fixture) {
    fixture.write("data/tpage0.bin", &vec![1u8; 65_536]);
    fixture.write("data/tpage1.bin", &vec![2u8; 65_536]);
    // The demo map's shape-7 special cell references `.spg[1]` (tpage 5).
    fixture.write("data/tpage5.bin", &vec![2u8; 65_536]);
}

/// Write the synthetic palette and texture pages required by `demo` terrain.
pub fn write_synthetic_terrain_assets(fixture: &Fixture) {
    write_synthetic_palette(fixture);
    write_synthetic_pages(fixture);
}

/// Replay fixture with demo terrain assets, the message/timer test script, and
/// a minimal English dictionary.
pub fn replay_fixture() -> Fixture {
    let fixture = terrain_fixture();
    fixture.write_text(
        "data/script/demo.s",
        r#"
SETUP
    AddCharacter P P
    Set gg_setup 1
    Set gg_count 5
END

VIG MessagePing MSG-iPing && !gg_pinged
    Add gg_pinged
    AddTo gg_count 3
END

VIG TimedPulse ONESEC && !gg_timed
    Add gg_timed
    AddTo gg_count 2
END
"#,
    );
    fixture.write_text("data/lang.dat", "english e\r\n");
    fixture.write(
        "data/lang/english/E_Stage1.uni",
        &utf16le_bom("e_as0001 - Ash Vo: \"Hello\"\r\ne_tx0001 \"Yes\"\r\ne_tx0003 \"Leave\"\r\n"),
    );
    fixture
}

/// Fixture with config plus terrain assets.
pub fn terrain_fixture() -> Fixture {
    let fixture = Fixture::new();
    fixture.write_text("config.toml", "schema_version = 1\n");
    write_synthetic_terrain_assets(&fixture);
    fixture
}

pub fn session_with_demo(root: &Path) -> opensoulbringer::session::GameSession {
    let mut session =
        opensoulbringer::session::GameSession::new(opensoulbringer::session::SessionConfig::new(root))
            .expect("session");
    session.load_map("demo").expect("load demo map");
    session
}

pub fn make_session(fixture: &Fixture, seed: u64) -> opensoulbringer::session::GameSession {
    opensoulbringer::session::GameSession::new(
        opensoulbringer::session::SessionConfig::new(&fixture.root).with_seed(seed),
    )
    .expect("session")
}

pub fn spawn_character(
    session: &mut opensoulbringer::session::GameSession,
    name: &str,
    x: u16,
    y: u16,
) {
    let mut spawn = opensoulbringer::entity::CharacterSpawn::new(name, name.to_ascii_lowercase());
    spawn.position = opensoulbringer::entity::WorldPosition::new(x, y, 0);
    spawn.hp = 100;
    spawn.max_hp = 100;
    session
        .entities_mut()
        .spawn_character(spawn)
        .expect("spawn character");
}

pub fn follow_view(
    fixture: &Fixture,
    renderer: &mut opensoulbringer::renderer::Renderer,
    session: &opensoulbringer::session::GameSession,
) -> opensoulbringer::app::terrain::TerrainView {
    let world = session.map().expect("world");
    opensoulbringer::app::terrain::TerrainView::prepare_following(
        renderer, &fixture.root, world, session,
    )
    .expect("prepare follow view")
}

pub fn render_scene(
    renderer: &mut opensoulbringer::renderer::Renderer,
    view: &mut opensoulbringer::app::terrain::TerrainView,
    session: &opensoulbringer::session::GameSession,
) -> Vec<u8> {
    renderer.begin_frame().expect("begin frame");
    renderer.clear(opensoulbringer::renderer::Color::BLACK)
        .expect("clear frame");
    view.draw_scene(renderer, session, None).expect("draw scene");
    let frame = renderer.end_frame().expect("end frame");
    let quantized = opensoulbringer::render3d::quantize_rgb565_buffer(frame.pixels());
    opensoulbringer::renderer::RgbaFrame::new(frame.width(), frame.height(), quantized)
        .expect("quantized frame")
        .pixels()
        .to_vec()
}

pub fn utf16le_bom(text: &str) -> Vec<u8> {
    let mut bytes = vec![0xFF, 0xFE];
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}

pub fn write_inputs(fixture: &Fixture, name: &str, text: &str) -> PathBuf {
    fixture.write_text(name, text);
    fixture.path(name)
}

pub fn binary() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_opensoulbringer"));
    command.env_remove("SOULBRINGER_GAME_DIR");
    command.env_remove("OPENSOULBRINGER_CONFIG");
    command.env_remove("OPENSOULBRINGER_ENGINE");
    command.env_remove("OPENSOULBRINGER_AUDIO");
    command
}

pub fn run_replay(fixture: &Fixture, extra: &[&str]) -> Output {
    let mut command = binary();
    command
        .arg("replay")
        .arg("--config")
        .arg(fixture.path("config.toml"))
        .arg("--data-root")
        .arg(&fixture.root);
    for arg in extra {
        command.arg(arg);
    }
    command.output().expect("run opensoulbringer replay")
}

pub fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

pub fn png_dimensions(path: &Path) -> (u32, u32) {
    let bytes = fs::read(path).expect("read png");
    assert!(bytes.len() >= 24, "short png");
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
    (width, height)
}

pub fn build_test_font() -> Vec<u8> {
    use opensoulbringer::text::{FNT_RECORD_MARKER, FNT_RECORD_TAIL};
    let glyphs: [(u16, i32, i32, i32, i32, i32, i16); 3] = [
        (b' ' as u16, 0, 0, 0, 4, 0, 0),
        (b'?' as u16, 0x4E, 1, 0, 3, 3, 0),
        (b'A' as u16, 0x4E, 1, 0, 3, 3, 0),
    ];
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&(glyphs.len() as u16).to_le_bytes());
    for (code, material, u, v, width, height, y_offset) in glyphs {
        bytes.extend_from_slice(&code.to_le_bytes());
        bytes.extend_from_slice(&FNT_RECORD_MARKER.to_le_bytes());
        bytes.extend_from_slice(&material.to_le_bytes());
        bytes.extend_from_slice(&u.to_le_bytes());
        bytes.extend_from_slice(&v.to_le_bytes());
        bytes.extend_from_slice(&width.to_le_bytes());
        bytes.extend_from_slice(&height.to_le_bytes());
        bytes.extend_from_slice(&0i32.to_le_bytes());
        bytes.extend_from_slice(&y_offset.to_le_bytes());
        bytes.extend_from_slice(&FNT_RECORD_TAIL.to_le_bytes());
    }
    bytes
}
