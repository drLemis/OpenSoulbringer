//! Game session state (Phase 4.1).
//!
//! `GameSession` owns the loaded `maps.dat` table, the parsed `nwobj.dat`, the
//! active [`WorldMap`], a deterministic tick counter, and a deterministic
//! random number generator. Rendering consumes [`WorldSnapshot`] values; the
//! renderer never reads map files.

use std::fmt;
use std::path::{Path, PathBuf};

use crate::data::nwobj::{NwObjFile, parse_file as parse_nwobj_file};
use crate::world::{MapsTable, WorldError, WorldMap, WorldSnapshot};

/// Configuration for [`GameSession::new`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionConfig {
    /// Root folder that contains `data/` and `levels/`.
    pub data_root: PathBuf,
    /// Deterministic simulation/RNG seed.
    pub seed: u64,
}

impl SessionConfig {
    /// Config with seed `0`.
    pub fn new(data_root: impl Into<PathBuf>) -> Self {
        Self {
            data_root: data_root.into(),
            seed: 0,
        }
    }

    /// Return a copy with a different seed.
    pub fn with_seed(mut self, seed: u64) -> Self {
        self.seed = seed;
        self
    }
}

/// Errors returned by [`GameSession`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionError {
    /// Reading a session-level file failed.
    Io { path: PathBuf, message: String },
    /// `data/maps.dat` is missing or invalid.
    MapsTable(WorldError),
    /// `data/nwobj.dat` is missing or invalid.
    NwObj { path: PathBuf, message: String },
    /// Loading the requested map failed (unknown map, missing/bad map file,
    /// malformed record, invalid reference, and similar errors).
    Map(WorldError),
    /// No map has been loaded yet.
    NoMapLoaded,
}

impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, message } => write!(f, "{}: {message}", path.display()),
            Self::MapsTable(err) => write!(f, "maps table error: {err}"),
            Self::NwObj { path, message } => {
                write!(f, "{}: nwobj error: {message}", path.display())
            }
            Self::Map(err) => write!(f, "map load error: {err}"),
            Self::NoMapLoaded => write!(f, "no map is loaded"),
        }
    }
}

impl std::error::Error for SessionError {}

impl From<WorldError> for SessionError {
    fn from(err: WorldError) -> Self {
        Self::Map(err)
    }
}

/// Small deterministic splitmix64 generator owned by the session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeterministicRng {
    state: u64,
}

impl DeterministicRng {
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// Current internal state.
    pub fn state(&self) -> u64 {
        self.state
    }

    /// Next deterministic `u64`.
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

/// Owned game session state.
#[derive(Debug)]
pub struct GameSession {
    config: SessionConfig,
    maps: MapsTable,
    nwobj: NwObjFile,
    world: Option<WorldMap>,
    tick: u64,
    rng: DeterministicRng,
    last_random: u64,
}

impl GameSession {
    /// Create a session and load `data/maps.dat` and `data/nwobj.dat` from the
    /// configured data root.
    pub fn new(config: SessionConfig) -> Result<Self, SessionError> {
        let maps = MapsTable::load(&config.data_root).map_err(SessionError::MapsTable)?;
        let nwobj_path = config.data_root.join("data").join("nwobj.dat");
        let nwobj = parse_nwobj_file(&nwobj_path).map_err(|err| SessionError::NwObj {
            path: nwobj_path.clone(),
            message: err.message,
        })?;
        let rng = DeterministicRng::new(config.seed);
        Ok(Self {
            config,
            maps,
            nwobj,
            world: None,
            tick: 0,
            rng,
            last_random: 0,
        })
    }

    pub fn config(&self) -> &SessionConfig {
        &self.config
    }

    pub fn data_root(&self) -> &Path {
        &self.config.data_root
    }

    pub fn seed(&self) -> u64 {
        self.config.seed
    }

    /// Parsed `maps.dat` table.
    pub fn maps(&self) -> &MapsTable {
        &self.maps
    }

    /// Parsed `nwobj.dat` file.
    pub fn nwobj(&self) -> &NwObjFile {
        &self.nwobj
    }

    /// Active world, if a map is loaded.
    pub fn world(&self) -> Option<&WorldMap> {
        self.world.as_ref()
    }

    /// Alias for [`GameSession::world`].
    pub fn map(&self) -> Option<&WorldMap> {
        self.world.as_ref()
    }

    /// Load and activate a map by identifier. The active world is replaced only
    /// when loading succeeds.
    pub fn load_map(&mut self, identifier: &str) -> Result<&WorldMap, SessionError> {
        let world = WorldMap::load(
            &self.config.data_root,
            &self.maps,
            identifier,
            Some(&self.nwobj),
        )
        .map_err(SessionError::Map)?;
        self.world = Some(world);
        Ok(self.world.as_ref().expect("world was just assigned"))
    }

    /// Stable snapshot of the active map, or [`SessionError::NoMapLoaded`].
    pub fn map_snapshot(&self) -> Result<WorldSnapshot, SessionError> {
        self.world
            .as_ref()
            .map(WorldMap::snapshot)
            .ok_or(SessionError::NoMapLoaded)
    }

    /// Alias for [`GameSession::map_snapshot`].
    pub fn snapshot(&self) -> Result<WorldSnapshot, SessionError> {
        self.map_snapshot()
    }

    /// Number of completed ticks.
    pub fn tick_count(&self) -> u64 {
        self.tick
    }

    /// Current deterministic RNG state.
    pub fn rng_state(&self) -> u64 {
        self.rng.state()
    }

    /// Last value returned by the session RNG during a tick.
    pub fn last_random(&self) -> u64 {
        self.last_random
    }

    /// Advance the session by one deterministic tick stub.
    ///
    /// Phase 4.1 advances the tick counter and draws one deterministic random
    /// value. Entity, combat, and script updates arrive in later phases.
    pub fn tick(&mut self) -> u64 {
        self.tick = self.tick.wrapping_add(1);
        self.last_random = self.rng.next_u64();
        self.tick
    }

    /// Advance the session by `count` ticks.
    pub fn advance_ticks(&mut self, count: u64) -> u64 {
        for _ in 0..count {
            self.tick();
        }
        self.tick
    }

    /// Draw the next deterministic random value directly.
    pub fn next_random_u64(&mut self) -> u64 {
        self.rng.next_u64()
    }
}
