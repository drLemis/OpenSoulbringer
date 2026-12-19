//! Session-side backend for the in-game debug console (issues #129 and #130).
//!
//! [`GameSession::execute_debug_command`] parses one console command line and
//! runs it against the live session. The app/UI owns console history, input
//! state, and rendering; this module owns command parsing, execution, output
//! lines, and the small set of console effects (`clear`, `pause`, `resume`,
//! `step`). The window applies `Step(n)` because stepping must stay in the
//! normal game loop and render path.
//!
//! Behavior notes:
//! - `heal` clamps HP to `0..=max_hp` with `i64` arithmetic, updates HP
//!   directly, syncs AI/animations and the action sidebar, and pushes a HUD
//!   message for `P`. It does not emit `CombatEvent::DamageApplied` because a
//!   signed positive damage event sets damaged state and hurt animation.
//! - `set <target> hp` uses the normal damage/death pipeline for a lethal
//!   `> 0 -> 0` transition. Setting a dead character above zero HP applies the
//!   same cleanup as respawn: clears target/movement state, combat slots,
//!   controllers, death animation, and player game-over flags.
//! - `item add` is transactional. A failed award restores the item pool and
//!   character inventory so no partial stack or orphan item remains.
//! - `item drop` rejects a partial count from a nested container stack before
//!   it mutates any stack.
//! - `vig list`, `vig run`, and `vig try` use the registered active VIG table
//!   (`self.vigs`), not every parsed script. Duplicate names follow the
//!   registration order (last definition wins).
//! - `flag set`/`flag remove` on `f_ATTUNED_*` refreshes the stored player
//!   spellbook. Removing the flag removes that school and its named spells
//!   from stored state, including spells learned individually while attuned.
//! - `status apply`/`affliction add` record item-effect events only when the
//!   runtime accepts the entry, and push the accepted events to the normal
//!   session pending-event stream.
//!
//! All failures are returned as output lines beginning with `error: ` so the
//! console can render them without special error handling. No command panics
//! on malformed input.

use std::collections::{BTreeMap, BTreeSet};

use crate::ai::WorldPoint;
use crate::dialogue::Profile;
use crate::entity::{Character, CharacterSpawn, DoorState, MAX_CHARACTER_LEVEL, WorldPosition};
use crate::inventory::{
    AfflictionKind, DefRef, Inventory, ItemDatabase, ItemEffectEvent, ItemId, ItemPool,
    ItemUseOutcome, SpellElement, SpellSchool, item_use_spec_for_object_id,
};
use crate::script::parser::{BlockKind, CompareOp, Expr};
use crate::world::WORLD_CELL_SIZE;

use super::presentation::QUEST_ACTIVE;
use super::{
    GameSession, PendingWaitSnapshot, PlayerInteractOutcome, SessionEvent, WORLD_INTERACT_RANGE,
    WorldInteractionOutcome, WorldTarget,
};

/// Default and maximum bound for debug list output.
pub const DEBUG_LIST_LIMIT: usize = 50;
/// Maximum number of ticks accepted by `step`.
pub const DEBUG_MAX_STEP_TICKS: u64 = 100_000;
/// Maximum item unit count accepted by debug item commands.
pub const DEBUG_MAX_ITEM_COUNT: u32 = 1_000;
/// Maximum number of events or errors printed by one debug query.
pub const DEBUG_MAX_EVENT_COUNT: usize = 1_024;
/// Maximum explicit limit accepted by `item find`.
pub const DEBUG_MAX_ITEM_FIND_LIMIT: usize = 200;
/// Maximum lines printed by `flag list`.
pub const DEBUG_MAX_FLAG_LIST: usize = 100;

const USAGE_HELP: &str = "help [command]";
const USAGE_CLEAR: &str = "clear";
const USAGE_HISTORY: &str = "history [count]";
const USAGE_PAUSE: &str = "pause";
const USAGE_RESUME: &str = "resume";
const USAGE_STATUS: &str = "status";
const USAGE_POS: &str = "pos";
const USAGE_STEP: &str = "step [ticks]";
const USAGE_EVENTS: &str = "events [count]";
const USAGE_ERRORS: &str = "errors [count]";
const USAGE_CLEAR_ERRORS: &str = "clear-errors";
const USAGE_ITEM: &str = "item <find|list|add|remove|use|equip|unequip|drop> ...";
const USAGE_ITEM_FIND: &str = "item find <text> [limit]";
const USAGE_ITEM_LIST: &str = "item list [character]";
const USAGE_ITEM_ADD: &str = "item add <object_id> [count] [character]";
const USAGE_ITEM_REMOVE: &str = "item remove <object_id> [count] [character]";
const USAGE_ITEM_USE: &str = "item use <object_id> [character]";
const USAGE_ITEM_EQUIP: &str = "item equip <object_id> [character]";
const USAGE_ITEM_UNEQUIP: &str = "item unequip <object_id> [character]";
const USAGE_ITEM_DROP: &str = "item drop <object_id> [count] [character]";
const USAGE_QUEST: &str = "quest <list|show|add|addscroll|complete|delete> ...";
const USAGE_QUEST_LIST: &str = "quest list";
const USAGE_QUEST_SHOW: &str = "quest show <id>";
const USAGE_QUEST_ADD: &str = "quest add <id> [title] [body]";
const USAGE_QUEST_ADDSCROLL: &str = "quest addscroll <id> [title] [body]";
const USAGE_QUEST_COMPLETE: &str = "quest complete <id>";
const USAGE_QUEST_DELETE: &str = "quest delete <id>";
const USAGE_MAP: &str = "map <list|info|travel|load> ...";
const USAGE_MAP_LIST: &str = "map list [search]";
const USAGE_MAP_INFO: &str = "map info";
const USAGE_MAP_TRAVEL: &str = "map travel <map> [entry]";
const USAGE_MAP_LOAD: &str = "map load <map>";
const USAGE_GOTO: &str = "goto <point_id>";
const USAGE_TP: &str = "tp <x> <y> [z]";
const USAGE_TP_RAW: &str = "tp --raw <x> <y> [z]";
const USAGE_TALK: &str = "talk <character>";
const USAGE_POSTMSG: &str = "postmsg <topic>";
const USAGE_CHOOSE: &str = "choose <row>";
const USAGE_CHOOSE_DECLARED: &str = "choose-declared <index>";
const USAGE_CANCEL_CHOICE: &str = "cancel-choice";
const USAGE_SKIP_SPEECH: &str = "skip-speech";
const USAGE_SKIP_CUTSCENE: &str = "skip-cutscene";
const USAGE_VIG_LIST: &str = "vig list [search]";
const USAGE_VIG_RUN: &str = "vig run <name>";
const USAGE_VIG_TRY: &str = "vig try <name>";
const USAGE_SCRIPT: &str = "script <Command> [args...]";
const USAGE_EXEC: &str = "exec <Command> [args...]";
const USAGE_CHARACTER: &str = "character <list|info|spawn|kill|remove> ...";
const USAGE_CHARACTER_LIST: &str = "character list [search]";
const USAGE_CHARACTER_INFO: &str = "character info [name]";
const USAGE_CHARACTER_SPAWN: &str = "character spawn <name> <profile> [x y]";
const USAGE_CHARACTER_KILL: &str = "character kill <name>";
const USAGE_CHARACTER_REMOVE: &str = "character remove <name>";
const USAGE_SET: &str = "set <target> hp|mana|ep|level|gold <value>";
const USAGE_SET_STAT: &str = "set-stat <target> <combat|strength|speed|magic|health> <value>";
const USAGE_DAMAGE: &str = "damage <target> <amount>";
const USAGE_HEAL: &str = "heal <target> <amount>";
const USAGE_WALK: &str = "walk <pos> [walk|run]";
const USAGE_ATTACK: &str = "attack <start|stop> ...";
const USAGE_ATTACK_START: &str = "attack start <who> <target>";
const USAGE_ATTACK_STOP: &str = "attack stop <who> [target]";
const USAGE_INTERACT: &str = "interact [<target>] [with <item>]";
const USAGE_STATUS_LIST: &str = "status list [character]";
const USAGE_STATUS_APPLY: &str = "status apply <name> [seconds] [strength] [character]";
const USAGE_STATUS_REMOVE: &str = "status remove <name> [character]";
const USAGE_STATUS_CLEAR: &str = "status clear [character]";
const USAGE_AFFLICTION_ADD: &str =
    "affliction add <poison|sickness|mad|drunk> [seconds] [strength] [character]";
const USAGE_MAGIC: &str = "magic <attune|learn|list|cast|seculorum> ...";
const USAGE_MAGIC_ATTUNE: &str = "magic attune <school> [character]";
const USAGE_MAGIC_LEARN: &str = "magic learn <spell_id|actNNN|e_actNNN> [character]";
const USAGE_MAGIC_LIST: &str = "magic list <school> [character]";
const USAGE_MAGIC_CAST: &str = "magic cast <spell_id|actNNN|e_actNNN> [target] [character]";
const USAGE_MAGIC_SECULORUM: &str = "magic seculorum [character]";
const USAGE_FLAG: &str = "flag <list|get|set|remove> ...";
const USAGE_FLAG_LIST: &str = "flag list [prefix]";
const USAGE_FLAG_GET: &str = "flag get <name>";
const USAGE_FLAG_SET: &str = "flag set <name> [value]";
const USAGE_FLAG_REMOVE: &str = "flag remove <name>";

/// Result of executing one debug console command line.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DebugCommandOutput {
    /// Plain output lines for the console transcript.
    pub lines: Vec<String>,
    /// Requested console-side effect (clear, pause, resume, step).
    pub effect: DebugConsoleEffect,
}

impl DebugCommandOutput {
    /// Build output with no console effect.
    pub fn lines<I, S>(lines: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            lines: lines.into_iter().map(Into::into).collect(),
            effect: DebugConsoleEffect::None,
        }
    }

    /// Build output with one line and no console effect.
    pub fn line(text: impl Into<String>) -> Self {
        Self::lines([text])
    }

    /// Build an error line beginning with `error: `.
    pub fn error(message: impl AsRef<str>) -> Self {
        let message = message.as_ref();
        if message.starts_with("error: ") {
            Self::line(message)
        } else {
            Self::line(format!("error: {message}"))
        }
    }

    /// Attach a console-side effect.
    pub fn with_effect(mut self, effect: DebugConsoleEffect) -> Self {
        self.effect = effect;
        self
    }
}

/// Console-side effect requested by a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DebugConsoleEffect {
    /// No console state change.
    #[default]
    None,
    /// Pause (`true`) or resume (`false`) simulation while the console is open.
    SetPause(bool),
    /// Clear the console transcript.
    ClearOutput,
    /// Advance simulation by `n` ticks through the window's normal step path.
    Step(u32),
}

/// Result of [`GameSession::debug_teleport_player`].
#[derive(Debug, Clone, PartialEq)]
pub struct DebugTeleportOutcome {
    /// New player world position.
    pub position: WorldPosition,
    /// Preserved player facing angle.
    pub facing: f32,
    /// True when the destination cell passes actor walkability.
    pub walkable: bool,
}

#[derive(Clone, Copy)]
struct DebugCommandSpec {
    category: &'static str,
    name: &'static str,
    usage: &'static str,
    description: &'static str,
}

struct DebugVigInfo {
    script: String,
    name: String,
    line: usize,
    condition: String,
}

struct DebugVigDefinition {
    script: String,
    line: usize,
}

const DEBUG_COMMANDS: &[DebugCommandSpec] = &[
    DebugCommandSpec {
        category: "core",
        name: "help",
        usage: USAGE_HELP,
        description: "list commands or show help for one command/group",
    },
    DebugCommandSpec {
        category: "core",
        name: "clear",
        usage: USAGE_CLEAR,
        description: "clear the console transcript",
    },
    DebugCommandSpec {
        category: "core",
        name: "history",
        usage: USAGE_HISTORY,
        description: "show recent console input (console UI state)",
    },
    DebugCommandSpec {
        category: "core",
        name: "pause",
        usage: USAGE_PAUSE,
        description: "pause simulation while the console is open",
    },
    DebugCommandSpec {
        category: "core",
        name: "resume",
        usage: USAGE_RESUME,
        description: "resume simulation after a console pause",
    },
    DebugCommandSpec {
        category: "core",
        name: "status",
        usage: USAGE_STATUS,
        description: "show map, player, script, and pending state",
    },
    DebugCommandSpec {
        category: "core",
        name: "pos",
        usage: USAGE_POS,
        description: "show player tile/raw position and walkability",
    },
    DebugCommandSpec {
        category: "core",
        name: "step",
        usage: USAGE_STEP,
        description: "request simulation ticks through the Step effect (default 1, max 100000)",
    },
    DebugCommandSpec {
        category: "core",
        name: "events",
        usage: USAGE_EVENTS,
        description: "show recent session events (default 20)",
    },
    DebugCommandSpec {
        category: "core",
        name: "errors",
        usage: USAGE_ERRORS,
        description: "show recent script errors (default 20)",
    },
    DebugCommandSpec {
        category: "core",
        name: "clear-errors",
        usage: USAGE_CLEAR_ERRORS,
        description: "clear recorded script errors",
    },
    DebugCommandSpec {
        category: "items",
        name: "item",
        usage: USAGE_ITEM,
        description: "item lookup and character inventory operations",
    },
    DebugCommandSpec {
        category: "items",
        name: "item find",
        usage: USAGE_ITEM_FIND,
        description: "search item definitions by object ID or name key",
    },
    DebugCommandSpec {
        category: "items",
        name: "item list",
        usage: USAGE_ITEM_LIST,
        description: "list a character's backpack and equipment items",
    },
    DebugCommandSpec {
        category: "items",
        name: "item add",
        usage: USAGE_ITEM_ADD,
        description: "add item units transactionally to a character backpack (no partial state)",
    },
    DebugCommandSpec {
        category: "items",
        name: "item remove",
        usage: USAGE_ITEM_REMOVE,
        description: "remove item units across backpack and equipment references",
    },
    DebugCommandSpec {
        category: "items",
        name: "item use",
        usage: USAGE_ITEM_USE,
        description: "use a backpack item through the item-use pipeline",
    },
    DebugCommandSpec {
        category: "items",
        name: "item equip",
        usage: USAGE_ITEM_EQUIP,
        description: "equip a backpack item",
    },
    DebugCommandSpec {
        category: "items",
        name: "item unequip",
        usage: USAGE_ITEM_UNEQUIP,
        description: "unequip an equipped item",
    },
    DebugCommandSpec {
        category: "items",
        name: "item drop",
        usage: USAGE_ITEM_DROP,
        description: "drop backpack item units at the character position (partial nested stacks reject safely)",
    },
    DebugCommandSpec {
        category: "quests",
        name: "quest",
        usage: USAGE_QUEST,
        description: "inspect and edit the quest log",
    },
    DebugCommandSpec {
        category: "quests",
        name: "quest list",
        usage: USAGE_QUEST_LIST,
        description: "list quest log entries",
    },
    DebugCommandSpec {
        category: "quests",
        name: "quest show",
        usage: USAGE_QUEST_SHOW,
        description: "show one quest log entry including its body",
    },
    DebugCommandSpec {
        category: "quests",
        name: "quest add",
        usage: USAGE_QUEST_ADD,
        description: "add or update an active quest entry (field_b=0)",
    },
    DebugCommandSpec {
        category: "quests",
        name: "quest addscroll",
        usage: USAGE_QUEST_ADDSCROLL,
        description: "add or update an active scroll quest entry (field_b=1)",
    },
    DebugCommandSpec {
        category: "quests",
        name: "quest complete",
        usage: USAGE_QUEST_COMPLETE,
        description: "mark a quest entry completed in place",
    },
    DebugCommandSpec {
        category: "quests",
        name: "quest delete",
        usage: USAGE_QUEST_DELETE,
        description: "delete a quest entry",
    },
    DebugCommandSpec {
        category: "maps",
        name: "map",
        usage: USAGE_MAP,
        description: "map lookup, info, travel, and loading",
    },
    DebugCommandSpec {
        category: "maps",
        name: "map list",
        usage: USAGE_MAP_LIST,
        description: "list maps.dat entries with optional search",
    },
    DebugCommandSpec {
        category: "maps",
        name: "map info",
        usage: USAGE_MAP_INFO,
        description: "show active map metadata, dimensions, and counts",
    },
    DebugCommandSpec {
        category: "maps",
        name: "map travel",
        usage: USAGE_MAP_TRAVEL,
        description: "travel to a map preserving inventory and state",
    },
    DebugCommandSpec {
        category: "maps",
        name: "map load",
        usage: USAGE_MAP_LOAD,
        description: "fresh-load a map",
    },
    DebugCommandSpec {
        category: "maps",
        name: "goto",
        usage: USAGE_GOTO,
        description: "place the player at a named spos/tele point and clear stale interaction/transition state",
    },
    DebugCommandSpec {
        category: "maps",
        name: "tp",
        usage: USAGE_TP,
        description: "teleport the player to tile coordinates",
    },
    DebugCommandSpec {
        category: "maps",
        name: "tp --raw",
        usage: USAGE_TP_RAW,
        description: "teleport the player using raw world units",
    },
    DebugCommandSpec {
        category: "dialogue",
        name: "talk",
        usage: USAGE_TALK,
        description: "interact with a nearby character (posts i<NAME>)",
    },
    DebugCommandSpec {
        category: "dialogue",
        name: "postmsg",
        usage: USAGE_POSTMSG,
        description: "queue a dialogue message topic",
    },
    DebugCommandSpec {
        category: "dialogue",
        name: "choose",
        usage: USAGE_CHOOSE,
        description: "select a visible choice row (0-based)",
    },
    DebugCommandSpec {
        category: "dialogue",
        name: "choose-declared",
        usage: USAGE_CHOOSE_DECLARED,
        description: "select a choice by declared index byte",
    },
    DebugCommandSpec {
        category: "dialogue",
        name: "cancel-choice",
        usage: USAGE_CANCEL_CHOICE,
        description: "cancel the active choice menu",
    },
    DebugCommandSpec {
        category: "dialogue",
        name: "skip-speech",
        usage: USAGE_SKIP_SPEECH,
        description: "skip the active dialogue speech line",
    },
    DebugCommandSpec {
        category: "dialogue",
        name: "skip-cutscene",
        usage: USAGE_SKIP_CUTSCENE,
        description: "fast-forward the active cutscene/sequence to completion",
    },
    DebugCommandSpec {
        category: "scripts",
        name: "vig",
        usage: "vig <list|run|try> ...",
        description: "list or run registered VIG blocks",
    },
    DebugCommandSpec {
        category: "scripts",
        name: "vig list",
        usage: USAGE_VIG_LIST,
        description: "list loaded VIG blocks with optional search",
    },
    DebugCommandSpec {
        category: "scripts",
        name: "vig run",
        usage: USAGE_VIG_RUN,
        description: "run a VIG body immediately (condition ignored)",
    },
    DebugCommandSpec {
        category: "scripts",
        name: "vig try",
        usage: USAGE_VIG_TRY,
        description: "run a VIG only when its condition is true",
    },
    DebugCommandSpec {
        category: "scripts",
        name: "script",
        usage: USAGE_SCRIPT,
        description: "execute a raw script command through the session host (alias: exec)",
    },
    DebugCommandSpec {
        category: "scripts",
        name: "exec",
        usage: USAGE_EXEC,
        description: "alias for script",
    },
    DebugCommandSpec {
        category: "characters",
        name: "character",
        usage: USAGE_CHARACTER,
        description: "list, inspect, spawn, kill, or remove characters",
    },
    DebugCommandSpec {
        category: "characters",
        name: "character list",
        usage: USAGE_CHARACTER_LIST,
        description: "list active characters with optional search",
    },
    DebugCommandSpec {
        category: "characters",
        name: "character info",
        usage: USAGE_CHARACTER_INFO,
        description: "show character stats, position, statuses, and target",
    },
    DebugCommandSpec {
        category: "characters",
        name: "character spawn",
        usage: USAGE_CHARACTER_SPAWN,
        description: "spawn a character near the player or at tile x y (warns when blocked)",
    },
    DebugCommandSpec {
        category: "characters",
        name: "character kill",
        usage: USAGE_CHARACTER_KILL,
        description: "kill a character (player uses the damage pipeline)",
    },
    DebugCommandSpec {
        category: "characters",
        name: "character remove",
        usage: USAGE_CHARACTER_REMOVE,
        description: "remove a character from the session (player P is protected)",
    },
    DebugCommandSpec {
        category: "characters",
        name: "set",
        usage: USAGE_SET,
        description: "set a character hp, mana, ep, level, or gold",
    },
    DebugCommandSpec {
        category: "characters",
        name: "set-stat",
        usage: USAGE_SET_STAT,
        description: "set one of the five panel stats",
    },
    DebugCommandSpec {
        category: "characters",
        name: "damage",
        usage: USAGE_DAMAGE,
        description: "apply normal damage through the combat pipeline",
    },
    DebugCommandSpec {
        category: "characters",
        name: "heal",
        usage: USAGE_HEAL,
        description: "heal a living character clamped to max HP (direct update, no CombatEvent)",
    },
    DebugCommandSpec {
        category: "characters",
        name: "walk",
        usage: USAGE_WALK,
        description: "command P to walk or run to a named position via MoveC (needs simulation ticks)",
    },
    DebugCommandSpec {
        category: "characters",
        name: "attack",
        usage: USAGE_ATTACK,
        description: "start or stop a looping AttackDemo2 controller",
    },
    DebugCommandSpec {
        category: "characters",
        name: "attack start",
        usage: USAGE_ATTACK_START,
        description: "start a looping AttackDemo2 controller from who against target",
    },
    DebugCommandSpec {
        category: "characters",
        name: "attack stop",
        usage: USAGE_ATTACK_STOP,
        description: "stop who's attack/movement controllers and clear target and velocity",
    },
    DebugCommandSpec {
        category: "characters",
        name: "interact",
        usage: USAGE_INTERACT,
        description: "run normal world interaction on nearest or named target (talk, door, container search, object pickup, cart); with an item unlocks a locked door using a key from inventory; examples: interact dallis, interact <character>, interact <object>, interact dallis with allis_key",
    },
    DebugCommandSpec {
        category: "characters",
        name: "status",
        usage: "status <list|apply|remove|clear> ...",
        description: "inspect or edit active status effects and afflictions",
    },
    DebugCommandSpec {
        category: "characters",
        name: "status list",
        usage: USAGE_STATUS_LIST,
        description: "list active statuses and afflictions",
    },
    DebugCommandSpec {
        category: "characters",
        name: "status apply",
        usage: USAGE_STATUS_APPLY,
        description: "apply a status (default 100 s, strength 1.0)",
    },
    DebugCommandSpec {
        category: "characters",
        name: "status remove",
        usage: USAGE_STATUS_REMOVE,
        description: "remove one active status by name",
    },
    DebugCommandSpec {
        category: "characters",
        name: "status clear",
        usage: USAGE_STATUS_CLEAR,
        description: "clear all statuses and afflictions for a character",
    },
    DebugCommandSpec {
        category: "characters",
        name: "affliction",
        usage: "affliction add <poison|sickness|mad|drunk> [seconds] [strength] [character]",
        description: "apply afflictions",
    },
    DebugCommandSpec {
        category: "characters",
        name: "affliction add",
        usage: USAGE_AFFLICTION_ADD,
        description: "apply a poison, sickness, mad, or drunk affliction",
    },
    DebugCommandSpec {
        category: "magic",
        name: "magic",
        usage: USAGE_MAGIC,
        description: "attune, learn, list, cast spells, and inspect Seculorum",
    },
    DebugCommandSpec {
        category: "magic",
        name: "magic attune",
        usage: USAGE_MAGIC_ATTUNE,
        description: "attune a character to a spell school",
    },
    DebugCommandSpec {
        category: "magic",
        name: "magic learn",
        usage: USAGE_MAGIC_LEARN,
        description: "learn one named spell for an attuned character",
    },
    DebugCommandSpec {
        category: "magic",
        name: "magic list",
        usage: USAGE_MAGIC_LIST,
        description: "list spell panel entries for a school",
    },
    DebugCommandSpec {
        category: "magic",
        name: "magic cast",
        usage: USAGE_MAGIC_CAST,
        description: "cast a named spell (use '-' as target for no target)",
    },
    DebugCommandSpec {
        category: "magic",
        name: "magic seculorum",
        usage: USAGE_MAGIC_SECULORUM,
        description: "show Seculorum biases, sense availability, and resistances",
    },
    DebugCommandSpec {
        category: "flags",
        name: "flag",
        usage: USAGE_FLAG,
        description: "list, get, set, or remove script flags",
    },
    DebugCommandSpec {
        category: "flags",
        name: "flag list",
        usage: USAGE_FLAG_LIST,
        description: "list script flags sorted by name with optional prefix",
    },
    DebugCommandSpec {
        category: "flags",
        name: "flag get",
        usage: USAGE_FLAG_GET,
        description: "show one script flag value",
    },
    DebugCommandSpec {
        category: "flags",
        name: "flag set",
        usage: USAGE_FLAG_SET,
        description: "set a script flag (default value 0; f_ATTUNED_* syncs the player spellbook)",
    },
    DebugCommandSpec {
        category: "flags",
        name: "flag remove",
        usage: USAGE_FLAG_REMOVE,
        description: "remove a script flag (f_ATTUNED_* clears that stored school and its named spells)",
    },
];

impl GameSession {
    /// Parse and execute one console command line.
    ///
    /// Empty or whitespace-only input returns empty lines and no effect.
    /// Every failure is returned as an output line beginning with `error: `.
    pub fn execute_debug_command(&mut self, input: &str) -> DebugCommandOutput {
        let tokens = match tokenize_debug_line(input) {
            Ok(tokens) => tokens,
            Err(message) => return DebugCommandOutput::error(message),
        };
        if tokens.is_empty() {
            return DebugCommandOutput::default();
        }
        match self.dispatch_debug_command(&tokens) {
            Ok(output) => output,
            Err(message) => DebugCommandOutput::error(message),
        }
    }

    /// Teleport player `P` to absolute raw world coordinates.
    ///
    /// `x` and `y` are 24.8 fixed-point world units (`tile * 256`). The
    /// destination cell must be inside the active map. `raw_z` defaults to the
    /// terrain height at the destination; an explicit value is clamped to the
    /// `u16` world height range. Facing is preserved, riding-cart and
    /// interaction state clear, the teleport-rectangle tracker records the
    /// destination rectangle to avoid an immediate bounce, and AI, WSFX,
    /// animation, and world target state are synchronized.
    pub fn debug_teleport_player(
        &mut self,
        x: u16,
        y: u16,
        raw_z: Option<i32>,
    ) -> Result<DebugTeleportOutcome, String> {
        let (default_z, walkable) = {
            let world = self
                .world
                .as_ref()
                .ok_or_else(|| "no map is loaded".to_owned())?;
            let width = world.width();
            let height = world.height();
            let x_raw = i32::from(x);
            let y_raw = i32::from(y);
            if world.cell_at(x_raw, y_raw).is_none() {
                return Err(format!(
                    "destination raw ({x}, {y}) is outside map bounds {width}x{height} tiles"
                ));
            }
            let default_z = world.height_at(x_raw, y_raw).unwrap_or(0);
            let walkable = world.walkable_for_actor_at(x_raw, y_raw);
            (default_z, walkable)
        };
        let z = raw_z.unwrap_or(default_z).clamp(0, i32::from(u16::MAX));
        let facing = self
            .entities
            .find_character_by_name("P")
            .ok_or_else(|| "player character 'P' not found".to_owned())?
            .facing;
        let position = WorldPosition::new(x, y, z);
        {
            let player = self
                .entities
                .character_by_name_mut("P")
                .map_err(|error| error.to_string())?;
            player.position = position;
            player.facing = facing;
        }
        self.finalize_debug_player_placement();
        Ok(DebugTeleportOutcome {
            position,
            facing,
            walkable,
        })
    }

    /// Shared post-placement cleanup for debug teleports and named-point jumps.
    ///
    /// Clears riding-cart, transition input lock, selection/open-container
    /// state; records the destination teleport rectangle to suppress an
    /// immediate bounce; and synchronizes AI, animations, WSFX, and the world
    /// interaction target.
    fn finalize_debug_player_placement(&mut self) {
        self.riding_cart = None;
        self.transition_input_lock_ticks = 0;
        self.clear_world_interaction_state();
        self.suppress_tele_rect_at_player();
        self.sync_ai_from_entities();
        self.sync_world_wsfx();
        let _ = self.refresh_world_target();
    }

    fn dispatch_debug_command(&mut self, tokens: &[String]) -> Result<DebugCommandOutput, String> {
        let command = tokens[0].to_ascii_lowercase();
        let args = &tokens[1..];
        match command.as_str() {
            "help" => self.cmd_help(args),
            "clear" => {
                expect_no_args(args, USAGE_CLEAR)?;
                Ok(DebugCommandOutput::default().with_effect(DebugConsoleEffect::ClearOutput))
            }
            "history" => {
                Err("history is console UI state and is not available from the session".to_owned())
            }
            "pause" => {
                expect_no_args(args, USAGE_PAUSE)?;
                Ok(DebugCommandOutput::line("paused simulation")
                    .with_effect(DebugConsoleEffect::SetPause(true)))
            }
            "resume" => {
                expect_no_args(args, USAGE_RESUME)?;
                Ok(DebugCommandOutput::line("resumed simulation")
                    .with_effect(DebugConsoleEffect::SetPause(false)))
            }
            "status" => {
                if args.is_empty() {
                    self.cmd_session_status()
                } else {
                    match args[0].to_ascii_lowercase().as_str() {
                        "list" | "apply" | "remove" | "clear" => self.cmd_status_effect(args),
                        _ => Err(format!(
                            "unknown command 'status {}' (type 'help')",
                            args[0]
                        )),
                    }
                }
            }
            "pos" => {
                expect_no_args(args, USAGE_POS)?;
                self.cmd_pos()
            }
            "step" => self.cmd_step(args),
            "events" => self.cmd_events(args),
            "errors" => self.cmd_errors(args),
            "clear-errors" => {
                expect_no_args(args, USAGE_CLEAR_ERRORS)?;
                let count = self.script_errors.len();
                self.clear_script_errors();
                Ok(DebugCommandOutput::line(format!(
                    "cleared {count} script error(s)"
                )))
            }
            "item" => self.cmd_item(args),
            "quest" => self.cmd_quest(args),
            "map" => self.cmd_map(args),
            "goto" => self.cmd_goto(args),
            "tp" => self.cmd_tp(args),
            "talk" => self.cmd_talk(args),
            "postmsg" => self.cmd_postmsg(args),
            "choose" => self.cmd_choose_row(args),
            "choose-declared" => self.cmd_choose_declared(args),
            "cancel-choice" => {
                expect_no_args(args, USAGE_CANCEL_CHOICE)?;
                if self.cancel_choice() {
                    Ok(DebugCommandOutput::line("cancelled active choice menu"))
                } else {
                    Ok(DebugCommandOutput::line("no active choice menu"))
                }
            }
            "skip-speech" => {
                expect_no_args(args, USAGE_SKIP_SPEECH)?;
                if self.skip_speech() {
                    Ok(DebugCommandOutput::line("skipped active speech"))
                } else {
                    Ok(DebugCommandOutput::line("no active speech"))
                }
            }
            "skip-cutscene" => {
                expect_no_args(args, USAGE_SKIP_CUTSCENE)?;
                if self.skip_cutscene() {
                    if self.last_skip_cutscene_incomplete() {
                        Ok(DebugCommandOutput::line(
                            "skipped active cutscene (incomplete: see script errors)",
                        ))
                    } else {
                        Ok(DebugCommandOutput::line("skipped active cutscene"))
                    }
                } else {
                    Ok(DebugCommandOutput::line("no active cutscene"))
                }
            }
            "vig" => self.cmd_vig(args),
            "script" => self.cmd_script(args, USAGE_SCRIPT),
            "exec" => self.cmd_script(args, USAGE_EXEC),
            "character" => self.cmd_character(args),
            "set" => self.cmd_set(args),
            "set-stat" => self.cmd_set_stat(args),
            "damage" => self.cmd_damage(args),
            "heal" => self.cmd_heal(args),
            "walk" => self.cmd_walk(args),
            "attack" => self.cmd_attack(args),
            "interact" => self.cmd_interact(args),
            "affliction" => self.cmd_affliction(args),
            "magic" => self.cmd_magic(args),
            "flag" => self.cmd_flag(args),
            _ => Err(format!("unknown command '{}' (type 'help')", tokens[0])),
        }
    }

    // ------------------------------------------------------------------
    // Core helpers and commands
    // ------------------------------------------------------------------

    fn cmd_help(&self, args: &[String]) -> Result<DebugCommandOutput, String> {
        if args.is_empty() {
            let mut lines = Vec::new();
            let mut category = "";
            for spec in DEBUG_COMMANDS {
                if spec.category != category {
                    category = spec.category;
                    lines.push(format!("{category}:"));
                }
                lines.push(format!("  {} - {}", spec.usage, spec.description));
            }
            return Ok(DebugCommandOutput::lines(lines));
        }
        let query = args.join(" ").to_ascii_lowercase();
        let exact = DEBUG_COMMANDS
            .iter()
            .find(|spec| spec.name.eq_ignore_ascii_case(&query));
        if let Some(spec) = exact {
            let prefix = format!("{query} ");
            let subcommands: Vec<&DebugCommandSpec> = DEBUG_COMMANDS
                .iter()
                .filter(|candidate| candidate.name.to_ascii_lowercase().starts_with(&prefix))
                .collect();
            let mut lines = vec![
                format!("usage: {}", spec.usage),
                spec.description.to_owned(),
            ];
            if !subcommands.is_empty() {
                lines.push("subcommands:".to_owned());
                for candidate in subcommands {
                    lines.push(format!("  {} - {}", candidate.usage, candidate.description));
                }
            }
            return Ok(DebugCommandOutput::lines(lines));
        }
        let prefix = format!("{query} ");
        let group: Vec<&DebugCommandSpec> = DEBUG_COMMANDS
            .iter()
            .filter(|spec| spec.name.to_ascii_lowercase().starts_with(&prefix))
            .collect();
        if !group.is_empty() {
            let lines = group
                .iter()
                .map(|spec| format!("{} - {}", spec.usage, spec.description))
                .collect::<Vec<_>>();
            return Ok(DebugCommandOutput::lines(lines));
        }
        Err(format!(
            "unknown command '{}' (type 'help')",
            args.join(" ")
        ))
    }

    fn cmd_session_status(&self) -> Result<DebugCommandOutput, String> {
        let snapshot = self.game_snapshot();
        let mut lines = Vec::new();
        match &snapshot.map {
            Some(map) => lines.push(format!(
                "map: level={} code={} file={} entry={} size={}x{}",
                map.level, map.code, map.map_file, map.entry_point, map.width, map.height
            )),
            None => lines.push("map: (none)".to_owned()),
        }
        lines.push(format!(
            "tick: {} clock_ms={} rng_state={}",
            snapshot.tick,
            self.clock_ms(),
            snapshot.rng_state
        ));
        let current_script = snapshot.scripts.current_script.as_deref().unwrap_or("-");
        lines.push(format!(
            "script: current={} loaded={} parse_issues={} paused={} abort={} messages={}",
            current_script,
            snapshot.scripts.script_count,
            snapshot.scripts.parse_issue_count,
            snapshot.scripts.script_paused,
            snapshot.scripts.script_abort,
            snapshot.scripts.messages_enabled
        ));
        match self.entities.find_character_by_name("P") {
            Some(player) => {
                let pos = player.position;
                let walkable = self.world.as_ref().is_some_and(|world| {
                    world.walkable_for_actor_at(i32::from(pos.x), i32::from(pos.y))
                });
                lines.push(format!(
                    "player: tile={:.2},{:.2} raw={},{},{} facing={} walkable={} hp={}/{} mana={} ep={} level={} gold={}",
                    pos.x_tiles(),
                    pos.y_tiles(),
                    pos.x,
                    pos.y,
                    pos.z,
                    fmt_float(f64::from(player.facing), 2),
                    walkable,
                    player.hp,
                    player.max_hp,
                    player.secondary[0],
                    player.ep,
                    player.level(),
                    player.gold
                ));
            }
            None => lines.push("player: (missing)".to_owned()),
        }
        lines.push(format!(
            "resources: skill_points={} gold={} script_errors={} vig_triggers={}",
            snapshot.skill_points,
            snapshot
                .inventory
                .characters
                .iter()
                .find(|entry| entry.name.eq_ignore_ascii_case("P"))
                .map(|entry| entry.gold)
                .unwrap_or_else(|| self
                    .entities
                    .find_character_by_name("P")
                    .map(|player| player.gold)
                    .unwrap_or(0)),
            self.script_errors.len(),
            self.vig_trigger_counts.values().sum::<u64>()
        ));
        lines.push(format!(
            "pending: job={} block={} wait={} cutscene={} map_hook_runs={}",
            snapshot.scripts.pending_job.as_deref().unwrap_or("-"),
            snapshot.scripts.pending_block.as_deref().unwrap_or("-"),
            format_pending_wait(snapshot.scripts.pending_wait.as_ref()),
            self.cutscene_active(),
            snapshot.presentation.map_hook_runs.len()
        ));
        Ok(DebugCommandOutput::lines(lines))
    }

    fn cmd_pos(&self) -> Result<DebugCommandOutput, String> {
        let world = self
            .world
            .as_ref()
            .ok_or_else(|| "no map is loaded".to_owned())?;
        let player = self
            .entities
            .find_character_by_name("P")
            .ok_or_else(|| "player character 'P' not found".to_owned())?;
        let pos = player.position;
        let walkable = world.walkable_for_actor_at(i32::from(pos.x), i32::from(pos.y));
        let (width, height) = world.dimensions();
        let (cell_x, cell_y) = pos.cell();
        Ok(DebugCommandOutput::lines([
            format!(
                "map: level={} code={} file={}",
                world.entry().level,
                world.entry().code,
                world.entry().map_file
            ),
            format!(
                "tile: x={} y={} cell={},{}",
                fmt_float(f64::from(pos.x_tiles()), 3),
                fmt_float(f64::from(pos.y_tiles()), 3),
                cell_x,
                cell_y
            ),
            format!("raw: x={} y={} z={}", pos.x, pos.y, pos.z),
            format!("facing: {}", fmt_float(f64::from(player.facing), 3)),
            format!("walkable: {walkable}"),
            format!("map_size: {width}x{height}"),
        ]))
    }

    fn cmd_step(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 0, 1, USAGE_STEP)?;
        let ticks = match args.first() {
            Some(token) => parse_u64(token, "ticks")?,
            None => 1,
        };
        if ticks == 0 || ticks > DEBUG_MAX_STEP_TICKS {
            return Err(format!(
                "ticks must be between 1 and {DEBUG_MAX_STEP_TICKS}"
            ));
        }
        if self.world.is_none() {
            return Err("no map loaded".to_owned());
        }
        let ticks = ticks as u32;
        Ok(
            DebugCommandOutput::line(format!("Stepping {ticks} tick(s)."))
                .with_effect(DebugConsoleEffect::Step(ticks)),
        )
    }

    fn cmd_events(&self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 0, 1, USAGE_EVENTS)?;
        let count = match args.first() {
            Some(token) => parse_positive_usize(token, "count", DEBUG_MAX_EVENT_COUNT)?,
            None => 20,
        };
        let total = self.event_log.len();
        if total == 0 {
            return Ok(DebugCommandOutput::line("(no events)"));
        }
        let take = total.min(count);
        let start = total - take;
        let mut lines = vec![format!("events: showing {take} of {total}")];
        for (offset, event) in self.event_log[start..].iter().enumerate() {
            lines.push(format!(
                "#{} {}",
                start + offset,
                format_session_event(event)
            ));
        }
        Ok(DebugCommandOutput::lines(lines))
    }

    fn cmd_errors(&self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 0, 1, USAGE_ERRORS)?;
        let count = match args.first() {
            Some(token) => parse_positive_usize(token, "count", DEBUG_MAX_EVENT_COUNT)?,
            None => 20,
        };
        let total = self.script_errors.len();
        if total == 0 {
            return Ok(DebugCommandOutput::line("(no script errors)"));
        }
        let take = total.min(count);
        let start = total - take;
        let mut lines = vec![format!("errors: showing {take} of {total}")];
        for record in &self.script_errors[start..] {
            lines.push(format!(
                "{}:{} [{}] {}: {}",
                record.script,
                record.line,
                record.block,
                record.command.as_deref().unwrap_or("-"),
                record.message
            ));
        }
        Ok(DebugCommandOutput::lines(lines))
    }

    // ------------------------------------------------------------------
    // Items
    // ------------------------------------------------------------------

    fn cmd_item(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        let Some(subcommand) = args.first() else {
            return Err(format!("usage: {USAGE_ITEM}"));
        };
        let rest = &args[1..];
        match subcommand.to_ascii_lowercase().as_str() {
            "find" => self.cmd_item_find(rest),
            "list" => self.cmd_item_list(rest),
            "add" => self.cmd_item_add(rest),
            "remove" => self.cmd_item_remove(rest),
            "use" => self.cmd_item_use(rest),
            "equip" => self.cmd_item_equip(rest),
            "unequip" => self.cmd_item_unequip(rest),
            "drop" => self.cmd_item_drop(rest),
            _ => Err(format!("unknown command 'item {subcommand}' (type 'help')")),
        }
    }

    fn cmd_item_find(&self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 1, 2, USAGE_ITEM_FIND)?;
        let needle = args[0].to_ascii_lowercase();
        let limit = match args.get(1) {
            Some(token) => parse_positive_usize(token, "limit", DEBUG_MAX_ITEM_FIND_LIMIT)?,
            None => DEBUG_LIST_LIMIT,
        };
        let matches: Vec<_> = self
            .item_db
            .all_defs()
            .filter(|def| {
                def.id.to_ascii_lowercase().contains(&needle)
                    || def
                        .identified_name_key
                        .to_ascii_lowercase()
                        .contains(&needle)
                    || def
                        .unidentified_name_key
                        .to_ascii_lowercase()
                        .contains(&needle)
            })
            .collect();
        if matches.is_empty() {
            return Ok(DebugCommandOutput::line(format!(
                "no items matching '{needle}'"
            )));
        }
        let total = matches.len();
        let shown = total.min(limit);
        let mut lines = vec![format!(
            "items matching '{}': {total} match(es), showing {shown}",
            args[0]
        )];
        for def in &matches[..shown] {
            lines.push(format!(
                "{} bucket={} index={} name_key={} value={} stack={} durability={}",
                def.id,
                def.bucket,
                def.index,
                def.identified_name_key,
                def.value,
                def.max_stack,
                def.durability
            ));
        }
        if total > shown {
            lines.push(format!("... {} more (use a higher limit)", total - shown));
        }
        Ok(DebugCommandOutput::lines(lines))
    }

    fn cmd_item_list(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 0, 1, USAGE_ITEM_LIST)?;
        let character = args.first().map(String::as_str).unwrap_or("P");
        self.require_character_exists(character)?;
        self.ensure_inventory_for_character(character);
        let entry = self
            .inventory
            .find(character)
            .ok_or_else(|| format!("character '{character}' not found"))?;
        let mut item_lines = Vec::new();
        let mut collect = |slug: String, item: ItemId| {
            item_lines.push(format!(
                "{slug}: {}",
                describe_item(&self.items, &self.item_db, item)
            ));
        };
        collect_inventory_items(&entry.backpack, &self.items, "backpack", &mut collect);
        for (slot, item) in entry.equipment.slots.iter().enumerate() {
            if let Some(item) = item {
                collect(format!("equipped[{slot}]"), *item);
            }
        }
        if let Some(item) = entry.equipment.held {
            collect("held".to_owned(), item);
        }
        if let Some(item) = entry.equipment.equipped_mirror {
            collect("equipped_mirror".to_owned(), item);
        }
        if let Some(item) = entry.equipment.left_hand {
            collect("left_hand".to_owned(), item);
        }
        let mut lines = vec![format!(
            "inventory {character}: gold={} entries={}",
            entry.gold,
            item_lines.len()
        )];
        if item_lines.is_empty() {
            lines.push("(no items)".to_owned());
        } else {
            let total = item_lines.len();
            let shown = total.min(DEBUG_LIST_LIMIT);
            lines.extend(item_lines.into_iter().take(shown));
            if total > shown {
                lines.push(format!("... {} more", total - shown));
            }
        }
        Ok(DebugCommandOutput::lines(lines))
    }

    fn cmd_item_add(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 1, 3, USAGE_ITEM_ADD)?;
        let object_token = &args[0];
        let count = match args.get(1) {
            Some(token) => parse_u32(token, "count")?,
            None => 1,
        };
        if count == 0 || count > DEBUG_MAX_ITEM_COUNT {
            return Err(format!(
                "count must be between 1 and {DEBUG_MAX_ITEM_COUNT}"
            ));
        }
        let character = args.get(2).map(String::as_str).unwrap_or("P");
        self.require_character_exists(character)?;
        let def = self
            .item_db
            .find(object_token)
            .ok_or_else(|| format!("item '{object_token}' not found"))?;
        let canonical_id = def.id.clone();
        let is_gold = self.item_db.gold_ref() == Some(def.def_ref());
        // Snapshot whether the character inventory existed before ensuring it,
        // so a failed transaction restores exact prior absence or presence.
        let inventory_backup = self.inventory.find(character).cloned();
        self.ensure_inventory_for_character(character);
        let pool_backup = self.items.clone();
        let pending_backup = self.pending_events.len();
        let count_text = count.to_string();
        let award_result = self.execute_action(
            "AwardOb",
            &[character, &canonical_id, &canonical_id, count_text.as_str()],
        );
        if let Err(error) = award_result {
            self.items = pool_backup;
            match inventory_backup {
                Some(inventory) => {
                    if let Some(entry) = self.inventory.find_mut(character) {
                        *entry = inventory;
                    }
                }
                None => {
                    self.inventory.remove(character);
                }
            }
            self.pending_events.truncate(pending_backup);
            self.sync_inventory_gold_to_entities();
            self.refresh_action_sidebar();
            return Err(format!("could not add item '{canonical_id}': {error}"));
        }
        self.refresh_action_sidebar();
        let (gold, total) = {
            let entry = self
                .inventory
                .find(character)
                .ok_or_else(|| format!("character '{character}' not found"))?;
            let total = if is_gold {
                0
            } else {
                entry
                    .backpack
                    .count_item_recursive(&self.items, &self.item_db, &canonical_id)
                    .unwrap_or(0)
            };
            (entry.gold, total)
        };
        if is_gold {
            Ok(DebugCommandOutput::line(format!(
                "added {count} gold to {character}: gold={gold}"
            )))
        } else {
            Ok(DebugCommandOutput::line(format!(
                "added {count}x {canonical_id} to {character}: count={total}"
            )))
        }
    }

    fn cmd_item_remove(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 1, 3, USAGE_ITEM_REMOVE)?;
        let object_token = &args[0];
        let count = match args.get(1) {
            Some(token) => parse_u32(token, "count")?,
            None => 1,
        };
        if count == 0 || count > DEBUG_MAX_ITEM_COUNT {
            return Err(format!(
                "count must be between 1 and {DEBUG_MAX_ITEM_COUNT}"
            ));
        }
        let character = args.get(2).map(String::as_str).unwrap_or("P");
        self.require_character_exists(character)?;
        let def = self
            .item_db
            .find(object_token)
            .ok_or_else(|| format!("item '{object_token}' not found"))?;
        let canonical_id = def.id.clone();
        let def_ref = def.def_ref();
        self.ensure_inventory_for_character(character);
        let (removed_units, removed_stacks) = {
            let GameSession {
                items, inventory, ..
            } = self;
            let entry = inventory
                .find_mut(character)
                .ok_or_else(|| format!("character '{character}' not found"))?;
            let mut candidates = Vec::new();
            collect_matching_items(&entry.backpack, items, def_ref, &mut candidates);
            let equipment = &entry.equipment;
            for item in equipment
                .slots
                .iter()
                .flatten()
                .chain(equipment.held.iter())
                .chain(equipment.equipped_mirror.iter())
                .chain(equipment.left_hand.iter())
            {
                if !candidates.contains(item)
                    && items
                        .get_active(*item)
                        .map(|instance| instance.def_ref == def_ref)
                        .unwrap_or(false)
                {
                    candidates.push(*item);
                }
            }
            if candidates.is_empty() {
                return Err(format!(
                    "character '{character}' has no item '{canonical_id}'"
                ));
            }
            let mut remaining = u32::from(count.min(u16::MAX as u32));
            let mut removed_units = 0u32;
            let mut removed_stacks = 0u32;
            for item in candidates {
                if remaining == 0 {
                    break;
                }
                let Ok(instance) = items.get_active(item) else {
                    continue;
                };
                let stack_count = u32::from(instance.stack_count.max(1));
                let take = remaining.min(stack_count);
                if take == stack_count {
                    let in_backpack = remove_item_from_inventory(&mut entry.backpack, items, item);
                    let had_ref = equipment_has_reference(&entry.equipment, item);
                    entry.equipment.clear_item_references(item);
                    if in_backpack || had_ref {
                        removed_stacks = removed_stacks.saturating_add(1);
                    }
                    let _ = items.mark_deleted(item);
                } else if let Ok(instance) = items.get_mut(item) {
                    instance.stack_count = (stack_count - take) as u16;
                }
                removed_units = removed_units.saturating_add(take);
                remaining -= take;
            }
            if removed_units == 0 {
                return Err(format!(
                    "character '{character}' has no item '{canonical_id}'"
                ));
            }
            (removed_units, removed_stacks)
        };
        self.refresh_action_sidebar();
        self.sync_inventory_gold_to_entities();
        Ok(DebugCommandOutput::line(format!(
            "removed {removed_units}x {canonical_id} from {character}: cleared_stacks={removed_stacks}"
        )))
    }

    fn cmd_item_use(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 1, 2, USAGE_ITEM_USE)?;
        let object_token = &args[0];
        let character = args.get(1).map(String::as_str).unwrap_or("P");
        self.require_character_exists(character)?;
        let canonical_id = self
            .item_db
            .find(object_token)
            .map(|def| def.id.clone())
            .ok_or_else(|| format!("item '{object_token}' not found"))?;
        self.ensure_inventory_for_character(character);
        let events_before = self.pending_events.len();
        let outcome = self
            .use_item(character, &canonical_id)
            .map_err(|error| format!("could not use item '{canonical_id}': {error}"))?;
        let Some(outcome) = outcome else {
            return Err(format!(
                "item '{canonical_id}' cannot be used or is not in {character}'s backpack"
            ));
        };
        let new_events = self.pending_events.len().saturating_sub(events_before);
        self.refresh_action_sidebar();
        let spec = &outcome.spec;
        let status = spec.status_name.unwrap_or("-");
        Ok(DebugCommandOutput::lines([
            format!(
                "used {canonical_id} on {character}: applied={} action={} consumed={} charge_consumed={}",
                outcome.applied, spec.action_id, outcome.consumed_units, outcome.charge_consumed
            ),
            format!(
                "effects: hp_restore={} mana_restore={} mana_drain={} status={} timed_heal={} timed_mana={} timed_other={} new_events={new_events}",
                spec.hp_restore,
                spec.mana_restore,
                spec.mana_drain,
                status,
                spec.timed_heal_effects,
                spec.timed_mana_effects,
                spec.timed_status_effects
            ),
        ]))
    }

    fn cmd_item_equip(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 1, 2, USAGE_ITEM_EQUIP)?;
        let object_token = &args[0];
        let character = args.get(1).map(String::as_str).unwrap_or("P");
        self.require_character_exists(character)?;
        let def = self
            .item_db
            .find(object_token)
            .ok_or_else(|| format!("item '{object_token}' not found"))?;
        let canonical_id = def.id.clone();
        self.ensure_inventory_for_character(character);
        let item = {
            let entry = self
                .inventory
                .find(character)
                .ok_or_else(|| format!("character '{character}' not found"))?;
            entry
                .backpack
                .find_by_id_recursive(&self.items, &self.item_db, &canonical_id)
                .map_err(|error| error.to_string())?
        };
        let Some(item) = item else {
            return Err(format!(
                "item '{canonical_id}' not found in {character}'s backpack"
            ));
        };
        let outcome = self
            .equip_item(character, item)
            .map_err(|error| error.to_string())?;
        self.refresh_action_sidebar();
        let displaced = outcome
            .displaced
            .map(|id| id.index().to_string())
            .unwrap_or_else(|| "-".to_owned());
        Ok(DebugCommandOutput::line(format!(
            "equipped {canonical_id} on {character}: slot={} item_id={} displaced={displaced}",
            outcome.slot,
            outcome.equipped.index()
        )))
    }

    fn cmd_item_unequip(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 1, 2, USAGE_ITEM_UNEQUIP)?;
        let object_token = &args[0];
        let character = args.get(1).map(String::as_str).unwrap_or("P");
        self.require_character_exists(character)?;
        let def = self
            .item_db
            .find(object_token)
            .ok_or_else(|| format!("item '{object_token}' not found"))?;
        let canonical_id = def.id.clone();
        let def_ref = def.def_ref();
        self.ensure_inventory_for_character(character);
        let item = {
            let entry = self
                .inventory
                .find(character)
                .ok_or_else(|| format!("character '{character}' not found"))?;
            let equipment = &entry.equipment;
            equipment
                .slots
                .iter()
                .flatten()
                .chain(equipment.held.iter())
                .chain(equipment.equipped_mirror.iter())
                .chain(equipment.left_hand.iter())
                .copied()
                .find(|id| {
                    self.items
                        .get_active(*id)
                        .map(|instance| instance.def_ref == def_ref)
                        .unwrap_or(false)
                })
        };
        let Some(item) = item else {
            return Err(format!(
                "item '{canonical_id}' is not equipped on {character}"
            ));
        };
        let outcome = self
            .unequip_item(character, item)
            .map_err(|error| error.to_string())?;
        if !outcome.changed() {
            return Err(format!(
                "item '{canonical_id}' is not equipped on {character}"
            ));
        }
        self.refresh_action_sidebar();
        let slot = outcome
            .slot
            .map(|slot| slot.to_string())
            .unwrap_or_else(|| "-".to_owned());
        Ok(DebugCommandOutput::line(format!(
            "unequipped {canonical_id} from {character}: slot={slot} held={} left_hand={}",
            outcome.held, outcome.left_hand
        )))
    }

    fn cmd_item_drop(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 1, 3, USAGE_ITEM_DROP)?;
        let object_token = &args[0];
        let count = match args.get(1) {
            Some(token) => parse_u32(token, "count")?,
            None => 1,
        };
        if count == 0 || count > DEBUG_MAX_ITEM_COUNT {
            return Err(format!(
                "count must be between 1 and {DEBUG_MAX_ITEM_COUNT}"
            ));
        }
        let character = args.get(2).map(String::as_str).unwrap_or("P");
        self.require_character_exists(character)?;
        let def = self
            .item_db
            .find(object_token)
            .ok_or_else(|| format!("item '{object_token}' not found"))?;
        let canonical_id = def.id.clone();
        let def_ref = def.def_ref();
        self.ensure_inventory_for_character(character);
        let position = self
            .entities
            .find_character_by_name(character)
            .ok_or_else(|| format!("character '{character}' not found"))?
            .position;
        // Plan the whole drop before mutation. Partial counts on nested stacks
        // cannot use the top-level split helper, so reject them before any
        // stack changes; never drop more units than the request.
        let plan: Vec<(ItemId, u16)> = {
            let entry = self
                .inventory
                .find(character)
                .ok_or_else(|| format!("character '{character}' not found"))?;
            let mut candidates = Vec::new();
            collect_matching_items(&entry.backpack, &self.items, def_ref, &mut candidates);
            let mut remaining = count;
            let mut plan = Vec::new();
            for item in candidates {
                if remaining == 0 {
                    break;
                }
                let Ok(instance) = self.items.get_active(item) else {
                    continue;
                };
                let stack_count = u32::from(instance.stack_count.max(1));
                let take = remaining.min(stack_count);
                if take < stack_count && entry.backpack.slot_of(item).is_none() {
                    return Err(format!(
                        "cannot partially drop nested stack of '{canonical_id}': requested {take} of {stack_count} units"
                    ));
                }
                plan.push((item, take as u16));
                remaining -= take;
            }
            plan
        };
        if plan.is_empty() {
            return Err(format!(
                "character '{character}' has no item '{canonical_id}' in backpack"
            ));
        }
        let mut dropped_units = 0u32;
        let mut dropped_stacks = 0u32;
        for (item_id, take) in plan {
            let stack_count = self
                .items
                .get_active(item_id)
                .map(|instance| u32::from(instance.stack_count.max(1)))
                .unwrap_or(1);
            let drop_id = if u32::from(take) < stack_count {
                let entry = self
                    .inventory
                    .find_mut(character)
                    .ok_or_else(|| format!("character '{character}' not found"))?;
                entry
                    .backpack
                    .split_stack(&mut self.items, &self.item_db, item_id, take)
                    .map_err(|error| error.to_string())?
            } else {
                item_id
            };
            let outcome = self.drop_item_id(character, drop_id, position);
            match outcome {
                WorldInteractionOutcome::Dropped { .. } => {
                    dropped_units = dropped_units.saturating_add(u32::from(take));
                    dropped_stacks = dropped_stacks.saturating_add(1);
                }
                other => {
                    if dropped_units == 0 {
                        return Err(format!("could not drop item: {}", outcome_summary(&other)));
                    }
                    break;
                }
            }
        }
        if dropped_units == 0 {
            return Err(format!(
                "character '{character}' has no item '{canonical_id}' in backpack"
            ));
        }
        self.refresh_action_sidebar();
        let _ = self.refresh_world_target();
        Ok(DebugCommandOutput::line(format!(
            "dropped {dropped_units}x {canonical_id} from {character} at tile={:.2},{:.2} raw={},{},{}: stacks={dropped_stacks}",
            position.x_tiles(),
            position.y_tiles(),
            position.x,
            position.y,
            position.z
        )))
    }

    // ------------------------------------------------------------------
    // Quests
    // ------------------------------------------------------------------

    fn cmd_quest(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        let Some(subcommand) = args.first() else {
            return Err(format!("usage: {USAGE_QUEST}"));
        };
        let rest = &args[1..];
        match subcommand.to_ascii_lowercase().as_str() {
            "list" => {
                expect_no_args(rest, USAGE_QUEST_LIST)?;
                self.cmd_quest_list()
            }
            "show" => {
                expect_arg_range(rest, 1, 1, USAGE_QUEST_SHOW)?;
                self.cmd_quest_show(&rest[0])
            }
            "add" => self.cmd_quest_add(rest, false, USAGE_QUEST_ADD),
            "addscroll" => self.cmd_quest_add(rest, true, USAGE_QUEST_ADDSCROLL),
            "complete" => {
                expect_arg_range(rest, 1, 1, USAGE_QUEST_COMPLETE)?;
                if !self.quest_log.complete(&rest[0]) {
                    return Err(format!("quest '{}' not found", rest[0]));
                }
                self.script_hooks.quest_log_entries = self.quest_log.len() as u64;
                Ok(DebugCommandOutput::line(format!(
                    "completed quest '{}'",
                    rest[0]
                )))
            }
            "delete" => {
                expect_arg_range(rest, 1, 1, USAGE_QUEST_DELETE)?;
                if !self.quest_log.delete(&rest[0]) {
                    return Err(format!("quest '{}' not found", rest[0]));
                }
                self.script_hooks.quest_log_entries = self.quest_log.len() as u64;
                Ok(DebugCommandOutput::line(format!(
                    "deleted quest '{}'",
                    rest[0]
                )))
            }
            _ => Err(format!(
                "unknown command 'quest {subcommand}' (type 'help')"
            )),
        }
    }

    fn cmd_quest_list(&self) -> Result<DebugCommandOutput, String> {
        if self.quest_log.is_empty() {
            return Ok(DebugCommandOutput::line("quest log: 0 entries"));
        }
        let entries = self.quest_log.entries();
        let mut lines = vec![format!(
            "quest log: {} entries ({} active, {} completed)",
            entries.len(),
            self.quest_log.active_count(),
            self.quest_log.completed_count()
        )];
        let shown = entries.len().min(DEBUG_LIST_LIMIT);
        for entry in &entries[..shown] {
            lines.push(format!(
                "[{}] state={} field_b={} title=\"{}\" body_len={}",
                entry.id,
                if entry.is_completed() {
                    "completed"
                } else {
                    "active"
                },
                entry.field_b,
                entry.title,
                entry.body.chars().count()
            ));
        }
        if entries.len() > shown {
            lines.push(format!("... {} more", entries.len() - shown));
        }
        Ok(DebugCommandOutput::lines(lines))
    }

    fn cmd_quest_show(&self, id: &str) -> Result<DebugCommandOutput, String> {
        let entry = self
            .quest_log
            .get(id)
            .ok_or_else(|| format!("quest '{id}' not found"))?;
        let state = if entry.is_completed() {
            "completed"
        } else {
            "active"
        };
        Ok(DebugCommandOutput::lines([
            format!("id: {}", entry.id),
            format!(
                "state: {state} (field_a={}, field_b={})",
                entry.field_a, entry.field_b
            ),
            format!("title: {}", entry.title),
            format!("body: {}", entry.body),
        ]))
    }

    fn cmd_quest_add(
        &mut self,
        args: &[String],
        scroll: bool,
        usage: &str,
    ) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 1, 3, usage)?;
        let id = args[0].clone();
        let title = args.get(1).cloned().unwrap_or_default();
        let body = args.get(2).cloned().unwrap_or_default();
        let field_b = u32::from(scroll);
        let entry = super::QuestEntry::new(id.clone(), title, body, QUEST_ACTIVE, field_b);
        let appended = self.quest_log.add(entry);
        self.script_hooks.quest_log_entries = self.quest_log.len() as u64;
        Ok(DebugCommandOutput::line(format!(
            "{} quest '{id}': state=active field_b={field_b} entries={}",
            if appended { "added" } else { "updated" },
            self.quest_log.len()
        )))
    }

    // ------------------------------------------------------------------
    // Maps and teleport
    // ------------------------------------------------------------------

    fn cmd_map(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        let Some(subcommand) = args.first() else {
            return Err(format!("usage: {USAGE_MAP}"));
        };
        let rest = &args[1..];
        match subcommand.to_ascii_lowercase().as_str() {
            "list" => self.cmd_map_list(rest),
            "info" => {
                expect_no_args(rest, USAGE_MAP_INFO)?;
                self.cmd_map_info()
            }
            "travel" => self.cmd_map_travel(rest),
            "load" => self.cmd_map_load(rest),
            _ => Err(format!("unknown command 'map {subcommand}' (type 'help')")),
        }
    }

    fn cmd_map_list(&self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 0, 1, USAGE_MAP_LIST)?;
        let needle = args
            .first()
            .map(|term| term.to_ascii_lowercase())
            .unwrap_or_default();
        let active = self.active_level();
        let matches: Vec<_> = self
            .maps
            .entries()
            .iter()
            .filter(|entry| {
                needle.is_empty()
                    || entry.level.to_ascii_lowercase().contains(&needle)
                    || entry.code.to_ascii_lowercase().contains(&needle)
                    || entry.map_file.to_ascii_lowercase().contains(&needle)
                    || entry.entry_point.to_ascii_lowercase().contains(&needle)
                    || entry
                        .subdir
                        .as_deref()
                        .unwrap_or("")
                        .to_ascii_lowercase()
                        .contains(&needle)
            })
            .collect();
        if matches.is_empty() {
            return Ok(DebugCommandOutput::line(if needle.is_empty() {
                "(no maps)".to_owned()
            } else {
                format!("no maps matching '{}'", args[0])
            }));
        }
        let total = matches.len();
        let shown = total.min(DEBUG_LIST_LIMIT);
        let mut lines = vec![format!("maps: {total} entry(ies), showing {shown}")];
        for entry in &matches[..shown] {
            let marker = if active
                .as_deref()
                .is_some_and(|level| level.eq_ignore_ascii_case(&entry.level))
            {
                " (active)"
            } else {
                ""
            };
            lines.push(format!(
                "{} code={} subdir={} map_file={} entry={}{marker}",
                entry.level,
                entry.code,
                entry.subdir.as_deref().unwrap_or("-"),
                entry.map_file,
                entry.entry_point
            ));
        }
        if total > shown {
            lines.push(format!("... {} more", total - shown));
        }
        Ok(DebugCommandOutput::lines(lines))
    }

    fn cmd_map_info(&self) -> Result<DebugCommandOutput, String> {
        let world = self
            .world
            .as_ref()
            .ok_or_else(|| "no map is loaded".to_owned())?;
        let entry = world.entry();
        let (width, height) = world.dimensions();
        let text = world.text();
        let mut lines = vec![
            format!(
                "map: level={} code={} subdir={} map_file={} entry={}",
                entry.level,
                entry.code,
                entry.subdir.as_deref().unwrap_or("-"),
                entry.map_file,
                entry.entry_point
            ),
            format!(
                "dimensions: {width}x{height} cells={} areas={} placements={}",
                world.cell_count(),
                world.areas().len(),
                world.placements().len()
            ),
            format!(
                "points: spos={} tele={} doors={} carts={}",
                text.spos.len(),
                text.tele.len(),
                text.doors.len(),
                self.presentation.carts.len()
            ),
        ];
        match self.entities.find_character_by_name("P") {
            Some(player) => {
                let pos = player.position;
                let walkable = world.walkable_for_actor_at(i32::from(pos.x), i32::from(pos.y));
                lines.push(format!(
                    "player: tile={:.2},{:.2} raw={},{},{} facing={} walkable={}",
                    pos.x_tiles(),
                    pos.y_tiles(),
                    pos.x,
                    pos.y,
                    pos.z,
                    fmt_float(f64::from(player.facing), 2),
                    walkable
                ));
            }
            None => lines.push("player: (missing)".to_owned()),
        }
        Ok(DebugCommandOutput::lines(lines))
    }

    fn cmd_map_travel(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 1, 2, USAGE_MAP_TRAVEL)?;
        let map_id = &args[0];
        let entry = args.get(1).map(String::as_str);
        let outcome = self
            .travel_to_map(map_id, entry)
            .map_err(|error| error.to_string())?;
        self.refresh_action_sidebar();
        self.sync_world_wsfx();
        let _ = self.refresh_world_target();
        let pos = outcome.player_position;
        Ok(DebugCommandOutput::lines([
            format!(
                "travelled {} -> {} via {}",
                outcome.from_map, outcome.to_map, outcome.entry
            ),
            format!(
                "player: tile={:.2},{:.2} raw={},{},{}",
                pos.x_tiles(),
                pos.y_tiles(),
                pos.x,
                pos.y,
                pos.z
            ),
        ]))
    }

    fn cmd_map_load(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 1, 1, USAGE_MAP_LOAD)?;
        let summary = {
            let world = self.load_map(&args[0]).map_err(|error| error.to_string())?;
            let entry = world.entry();
            let (width, height) = world.dimensions();
            format!(
                "{} code={} map_file={} size={}x{}",
                entry.level, entry.code, entry.map_file, width, height
            )
        };
        self.refresh_action_sidebar();
        self.sync_world_wsfx();
        let _ = self.refresh_world_target();
        let player = self
            .entities
            .find_character_by_name("P")
            .map(|player| {
                let pos = player.position;
                format!(
                    "tile={:.2},{:.2} raw={},{},{}",
                    pos.x_tiles(),
                    pos.y_tiles(),
                    pos.x,
                    pos.y,
                    pos.z
                )
            })
            .unwrap_or_else(|| "(missing)".to_owned());
        Ok(DebugCommandOutput::lines([
            format!("loaded map {summary}"),
            format!("player: {player}"),
        ]))
    }

    fn cmd_goto(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 1, 1, USAGE_GOTO)?;
        let point = &args[0];
        let exists = {
            let world = self
                .world
                .as_ref()
                .ok_or_else(|| "no map is loaded".to_owned())?;
            world
                .text()
                .spos
                .iter()
                .chain(world.text().tele.iter())
                .any(|named| named.id.eq_ignore_ascii_case(point))
        };
        if !exists {
            return Err(format!("named point '{point}' not found"));
        }
        if self.entities.find_character_by_name("P").is_none() {
            return Err("player character 'P' not found".to_owned());
        }
        let placed = self
            .place_player_at_named_point(point)
            .map_err(|error| error.to_string())?;
        if !placed {
            return Err(format!(
                "cannot place player at named point '{point}': destination is not walkable"
            ));
        }
        self.finalize_debug_player_placement();
        let player = self
            .entities
            .find_character_by_name("P")
            .ok_or_else(|| "player character 'P' not found".to_owned())?;
        let pos = player.position;
        Ok(DebugCommandOutput::lines([
            format!("placed P at named point '{point}'"),
            format!(
                "player: tile={:.2},{:.2} raw={},{},{} facing={}",
                pos.x_tiles(),
                pos.y_tiles(),
                pos.x,
                pos.y,
                pos.z,
                fmt_float(f64::from(player.facing), 2)
            ),
        ]))
    }

    fn cmd_tp(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        let raw_mode = args
            .first()
            .is_some_and(|token| token.eq_ignore_ascii_case("--raw"));
        let rest = if raw_mode { &args[1..] } else { args };
        let usage = if raw_mode { USAGE_TP_RAW } else { USAGE_TP };
        expect_arg_range(rest, 2, 3, usage)?;
        let (x, y) = if raw_mode {
            let x = parse_u16(rest[0].as_str(), "raw x")?;
            let y = parse_u16(rest[1].as_str(), "raw y")?;
            (x, y)
        } else {
            let x = parse_tile_coordinate(&rest[0], "x")?;
            let y = parse_tile_coordinate(&rest[1], "y")?;
            (x, y)
        };
        let raw_z = match rest.get(2) {
            Some(token) => {
                let value = parse_i64(token, "z")?;
                Some(value.clamp(0, i64::from(u16::MAX)) as i32)
            }
            None => None,
        };
        let outcome = self.debug_teleport_player(x, y, raw_z)?;
        let pos = outcome.position;
        let mut lines = vec![format!(
            "teleported P to tile={:.2},{:.2} raw={},{},{} facing={} walkable={}",
            pos.x_tiles(),
            pos.y_tiles(),
            pos.x,
            pos.y,
            pos.z,
            fmt_float(f64::from(outcome.facing), 2),
            outcome.walkable
        )];
        if !outcome.walkable {
            lines.push("warning: destination is not walkable".to_owned());
        }
        Ok(DebugCommandOutput::lines(lines))
    }

    fn suppress_tele_rect_at_player(&mut self) {
        let current = {
            let Some(world) = self.world.as_ref() else {
                return;
            };
            let Some(player) = self.entities.find_character_by_name("P") else {
                return;
            };
            let x = i32::from(player.position.x);
            let y = i32::from(player.position.y);
            world
                .text()
                .tele
                .iter()
                .find(|point| {
                    let width = i32::from(point.size_a.max(1));
                    let height = i32::from(point.size_b.max(1));
                    x >= point.x
                        && x < point.x.saturating_add(width)
                        && y >= point.y
                        && y < point.y.saturating_add(height)
                })
                .map(|point| point.id.clone())
        };
        self.last_tele_rect = current;
        self.tele_tracker_initialized = true;
    }

    // ------------------------------------------------------------------
    // Dialogue, VIGs, raw script
    // ------------------------------------------------------------------

    fn cmd_talk(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 1, 1, USAGE_TALK)?;
        let target = &args[0];
        match self.interact_with(target) {
            PlayerInteractOutcome::Interacted {
                target_name, topic, ..
            } => Ok(DebugCommandOutput::lines([
                format!("interacted with {target_name}: posted {topic}"),
                "dialogue starts on the next tick or step".to_owned(),
            ])),
            PlayerInteractOutcome::UnknownTarget { name } => {
                Err(format!("character '{name}' not found"))
            }
            PlayerInteractOutcome::TargetDead { target_name, .. } => {
                Err(format!("character '{target_name}' is dead"))
            }
            PlayerInteractOutcome::TargetOutOfRange {
                target_name, range, ..
            } => Err(format!(
                "character '{target_name}' is out of interaction range ({range})"
            )),
            PlayerInteractOutcome::NoTargetInRange { range } => {
                Err(format!("no character in interaction range ({range})"))
            }
            PlayerInteractOutcome::NoPlayer => Err("player character 'P' not found".to_owned()),
            PlayerInteractOutcome::PlayerDead => Err("player character 'P' is dead".to_owned()),
            PlayerInteractOutcome::Failed { message } => Err(message),
        }
    }

    fn cmd_postmsg(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 1, 1, USAGE_POSTMSG)?;
        let topic = &args[0];
        self.post_message(topic)
            .map_err(|error| error.to_string())?;
        Ok(DebugCommandOutput::line(format!(
            "queued message topic '{topic}'"
        )))
    }

    fn cmd_choose_row(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 1, 1, USAGE_CHOOSE)?;
        let row = parse_usize(args[0].as_str(), "row")?;
        self.choose_row(row).map_err(|error| error.to_string())?;
        Ok(DebugCommandOutput::line(format!(
            "selected choice row {row}"
        )))
    }

    fn cmd_choose_declared(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 1, 1, USAGE_CHOOSE_DECLARED)?;
        let index = parse_u8(args[0].as_str(), "index")?;
        self.choose_declared(index)
            .map_err(|error| error.to_string())?;
        Ok(DebugCommandOutput::line(format!(
            "selected declared choice {index}"
        )))
    }

    fn cmd_vig(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        let Some(subcommand) = args.first() else {
            return Err("usage: vig <list|run|try> ...".to_owned());
        };
        let rest = &args[1..];
        match subcommand.to_ascii_lowercase().as_str() {
            "list" => self.cmd_vig_list(rest),
            "run" => self.cmd_vig_run(rest),
            "try" => self.cmd_vig_try(rest),
            _ => Err(format!("unknown command 'vig {subcommand}' (type 'help')")),
        }
    }

    fn cmd_vig_list(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 0, 1, USAGE_VIG_LIST)?;
        self.sync_script_index_for_active_map();
        let filter = args
            .first()
            .map(|value| value.to_ascii_lowercase())
            .unwrap_or_default();
        let mut entries: Vec<DebugVigInfo> = Vec::new();
        for vig in &self.vigs {
            let condition = format_expr(&vig.condition);
            if !filter.is_empty()
                && !vig.name.to_ascii_lowercase().contains(&filter)
                && !vig.script_file.to_ascii_lowercase().contains(&filter)
                && !condition.to_ascii_lowercase().contains(&filter)
            {
                continue;
            }
            entries.push(DebugVigInfo {
                script: vig.script_file.clone(),
                name: self.vig_display_name(vig),
                line: vig.line,
                condition,
            });
        }
        if entries.is_empty() {
            return Ok(DebugCommandOutput::line(if filter.is_empty() {
                "(no VIGs loaded)".to_owned()
            } else {
                format!("no VIGs matching '{}'", args[0])
            }));
        }
        entries.sort_by(|left, right| {
            left.name
                .to_ascii_lowercase()
                .cmp(&right.name.to_ascii_lowercase())
                .then_with(|| left.script.cmp(&right.script))
                .then_with(|| left.line.cmp(&right.line))
        });
        let total = entries.len();
        let mut lines = vec![format!("VIGs: {total} entry(ies)")];
        for entry in entries.iter().take(DEBUG_LIST_LIMIT) {
            lines.push(format!(
                "{}:{} {} condition={}",
                entry.script, entry.line, entry.name, entry.condition
            ));
        }
        if total > DEBUG_LIST_LIMIT {
            lines.push(format!(
                "... {} more (narrow with a search term)",
                total - DEBUG_LIST_LIMIT
            ));
        }
        // Surface duplicate active definitions instead of hiding them: the
        // registered table keeps the last definition, and the list shows every
        // active definition that participated in that choice.
        let mut definitions: BTreeMap<String, Vec<DebugVigDefinition>> = BTreeMap::new();
        for loaded in self.scripts() {
            let active = self
                .loaded_script_files
                .iter()
                .any(|file| file.eq_ignore_ascii_case(&loaded.file_name));
            if !active {
                continue;
            }
            for block in &loaded.script.blocks {
                if let BlockKind::Vig { name, .. } = &block.kind {
                    let key = name.to_ascii_lowercase();
                    definitions
                        .entry(key)
                        .or_default()
                        .push(DebugVigDefinition {
                            script: loaded.file_name.clone(),
                            line: block.line,
                        });
                }
            }
        }
        for (name, mut active_definitions) in definitions {
            if active_definitions.len() <= 1 {
                continue;
            }
            active_definitions.sort_by(|left, right| {
                left.script
                    .cmp(&right.script)
                    .then_with(|| left.line.cmp(&right.line))
            });
            let positions = active_definitions
                .iter()
                .map(|definition| format!("{}:{}", definition.script, definition.line))
                .collect::<Vec<_>>()
                .join(", ");
            let registered = self
                .vigs
                .iter()
                .find(|vig| vig.name.eq_ignore_ascii_case(&name))
                .map(|vig| format!("{}:{}", vig.script_file, vig.line))
                .unwrap_or_else(|| "-".to_owned());
            lines.push(format!(
                "warning: duplicate VIG '{name}' has {} active definitions ({positions}); registered={registered}",
                active_definitions.len()
            ));
        }
        Ok(DebugCommandOutput::lines(lines))
    }

    fn vig_display_name(&self, vig: &super::state::VigBlock) -> String {
        self.scripts()
            .iter()
            .find(|loaded| loaded.file_name.eq_ignore_ascii_case(&vig.script_file))
            .and_then(|loaded| {
                loaded.script.blocks.iter().find_map(|block| {
                    if block.line != vig.line {
                        return None;
                    }
                    if let BlockKind::Vig {
                        name, source_name, ..
                    } = &block.kind
                        && name.eq_ignore_ascii_case(&vig.name)
                    {
                        return Some(if source_name.is_empty() {
                            name.clone()
                        } else {
                            source_name.clone()
                        });
                    }
                    None
                })
            })
            .unwrap_or_else(|| vig.name.clone())
    }

    fn cmd_vig_run(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 1, 1, USAGE_VIG_RUN)?;
        let name = &args[0];
        let ran = self
            .run_vig_now(name)
            .map_err(|error| format!("failed to run VIG '{name}': {error}"))?;
        if !ran {
            return Err(format!("unknown VIG '{name}'"));
        }
        let mut lines = vec![format!("ran VIG '{name}'")];
        if let Some(pending) = self.pending_state_line() {
            lines.push(pending);
        }
        Ok(DebugCommandOutput::lines(lines))
    }

    fn cmd_vig_try(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 1, 1, USAGE_VIG_TRY)?;
        let name = &args[0];
        let ran = self
            .try_run_vig_now(name)
            .map_err(|error| format!("failed to try VIG '{name}': {error}"))?;
        if ran {
            let mut lines = vec![format!("ran VIG '{name}' (condition true)")];
            if let Some(pending) = self.pending_state_line() {
                lines.push(pending);
            }
            return Ok(DebugCommandOutput::lines(lines));
        }
        if !self.vig_is_registered(name) {
            return Err(format!("unknown VIG '{name}'"));
        }
        Ok(DebugCommandOutput::line(format!(
            "VIG '{name}' condition is false"
        )))
    }

    fn vig_is_registered(&self, name: &str) -> bool {
        self.vigs
            .iter()
            .any(|vig| vig.name.eq_ignore_ascii_case(name))
    }

    fn pending_state_line(&self) -> Option<String> {
        if self.pending_job.is_none() && self.pending_wait.is_none() {
            return None;
        }
        let job = self
            .pending_job
            .as_ref()
            .map(|job| format!("{}:{}", job.script_file, job.block))
            .unwrap_or_else(|| "-".to_owned());
        let wait = match &self.pending_wait {
            Some(super::state::PendingWait::Speech) => "speech".to_owned(),
            Some(super::state::PendingWait::Choice) => "choice".to_owned(),
            Some(super::state::PendingWait::Character { char_id, .. }) => {
                format!("character:{char_id}")
            }
            Some(super::state::PendingWait::Ticks { remaining }) => {
                format!("ticks:{remaining}")
            }
            Some(super::state::PendingWait::Clock { deadline_ms }) => {
                format!("clock:{deadline_ms}")
            }
            Some(super::state::PendingWait::Fade) => "fade".to_owned(),
            Some(super::state::PendingWait::Camera) => "camera".to_owned(),
            Some(super::state::PendingWait::DoorStill { door }) => format!("door:{door}"),
            None => "-".to_owned(),
        };
        Some(format!("pending: job={job} wait={wait}"))
    }

    fn cmd_script(&mut self, args: &[String], usage: &str) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 1, usize::MAX, usage)?;
        let command = args[0].as_str();
        let command_args: Vec<&str> = args[1..].iter().map(String::as_str).collect();
        self.execute_action(command, &command_args)
            .map_err(|error| error.to_string())?;
        // Raw actions can change entity/inventory/flag state. Refresh derived
        // view state even when the console keeps the simulation paused.
        self.sync_ai_from_entities();
        self.refresh_action_sidebar();
        self.sync_world_wsfx();
        let _ = self.refresh_world_target();
        let mut lines = vec!["ok".to_owned()];
        if let Some(pending) = self.pending_state_line() {
            lines.push(pending);
        }
        Ok(DebugCommandOutput::lines(lines))
    }

    // ------------------------------------------------------------------
    // Characters, stats, combat, statuses, afflictions
    // ------------------------------------------------------------------

    fn cmd_character(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        let Some(subcommand) = args.first() else {
            return Err(format!("usage: {USAGE_CHARACTER}"));
        };
        let rest = &args[1..];
        match subcommand.to_ascii_lowercase().as_str() {
            "list" => self.cmd_character_list(rest),
            "info" => self.cmd_character_info(rest),
            "spawn" => self.cmd_character_spawn(rest),
            "kill" => self.cmd_character_kill(rest),
            "remove" => self.cmd_character_remove(rest),
            _ => Err(format!(
                "unknown command 'character {subcommand}' (type 'help')"
            )),
        }
    }

    fn cmd_character_list(&self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 0, 1, USAGE_CHARACTER_LIST)?;
        let needle = args
            .first()
            .map(|term| term.to_ascii_lowercase())
            .unwrap_or_default();
        let matches: Vec<&Character> = self
            .entities
            .characters()
            .filter(|character| {
                needle.is_empty()
                    || character.script_id.to_ascii_lowercase().contains(&needle)
                    || character.profile.to_ascii_lowercase().contains(&needle)
                    || character
                        .id
                        .to_string()
                        .to_ascii_lowercase()
                        .contains(&needle)
            })
            .collect();
        if matches.is_empty() {
            return Ok(DebugCommandOutput::line(if needle.is_empty() {
                "(no characters)".to_owned()
            } else {
                format!("no characters matching '{}'", args[0])
            }));
        }
        let total = matches.len();
        let shown = total.min(DEBUG_LIST_LIMIT);
        let mut lines = vec![format!("characters: {total} entry(ies), showing {shown}")];
        for character in &matches[..shown] {
            let pos = character.position;
            lines.push(format!(
                "{} id={} profile={} hp={}/{} alive={} tile={:.2},{:.2} raw={},{},{}",
                character.script_id,
                character.id,
                character.profile,
                character.hp,
                character.max_hp,
                character.is_alive(),
                pos.x_tiles(),
                pos.y_tiles(),
                pos.x,
                pos.y,
                pos.z
            ));
        }
        if total > shown {
            lines.push(format!("... {} more", total - shown));
        }
        Ok(DebugCommandOutput::lines(lines))
    }

    fn cmd_character_info(&self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 0, 1, USAGE_CHARACTER_INFO)?;
        let name = args.first().map(String::as_str).unwrap_or("P");
        let character = self
            .entities
            .find_character_by_name(name)
            .ok_or_else(|| format!("character '{name}' not found"))?;
        let stats = character.panel_stats();
        let pos = character.position;
        let walkable = self
            .world
            .as_ref()
            .is_some_and(|world| world.walkable_for_actor_at(i32::from(pos.x), i32::from(pos.y)));
        let mut lines = vec![
            format!(
                "name: {} id={} profile={} alive={}",
                character.script_id,
                character.id,
                character.profile,
                character.is_alive()
            ),
            format!(
                "vitals: hp={}/{} mana={} ep={} level={} gold={}",
                character.hp,
                character.max_hp,
                character.secondary[0],
                character.ep,
                character.level(),
                character.gold
            ),
            format!(
                "stats: combat={} strength={} speed={} magic={} health={}",
                stats[0], stats[1], stats[2], stats[3], stats[4]
            ),
            format!(
                "position: tile={:.2},{:.2} raw={},{},{} facing={} walkable={}",
                pos.x_tiles(),
                pos.y_tiles(),
                pos.x,
                pos.y,
                pos.z,
                fmt_float(f64::from(character.facing), 2),
                walkable
            ),
        ];
        let statuses: Vec<String> = self
            .item_effects
            .statuses()
            .iter()
            .filter(|status| status.owner.eq_ignore_ascii_case(&character.script_id))
            .map(|status| {
                format!(
                    "{} (strength={}, remaining_ms={})",
                    status.name,
                    fmt_float(f64::from(status.strength), 2),
                    status.remaining_ms
                )
            })
            .collect();
        lines.push(format!(
            "statuses: {}",
            if statuses.is_empty() {
                "(none)".to_owned()
            } else {
                statuses.join(", ")
            }
        ));
        let afflictions: Vec<String> = self
            .item_effects
            .afflictions()
            .iter()
            .filter(|affliction| affliction.owner.eq_ignore_ascii_case(&character.script_id))
            .map(|affliction| {
                format!(
                    "{} (strength={}, remaining_ms={})",
                    affliction.kind.as_str(),
                    fmt_float(f64::from(affliction.strength), 2),
                    affliction.remaining_ms
                )
            })
            .collect();
        lines.push(format!(
            "afflictions: {}",
            if afflictions.is_empty() {
                "(none)".to_owned()
            } else {
                afflictions.join(", ")
            }
        ));
        let target = character
            .ai
            .target
            .map(|target_id| {
                self.entities
                    .find_character(target_id)
                    .map(|target| target.script_id.clone())
                    .unwrap_or_else(|| target_id.to_string())
            })
            .unwrap_or_else(|| "(none)".to_owned());
        lines.push(format!("target: {target}"));
        Ok(DebugCommandOutput::lines(lines))
    }

    fn cmd_character_spawn(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 2, 4, USAGE_CHARACTER_SPAWN)?;
        if args.len() == 3 {
            return Err(format!("usage: {USAGE_CHARACTER_SPAWN}"));
        }
        let name = &args[0];
        let profile = &args[1];
        if name.trim().is_empty() {
            return Err("character name must not be empty".to_owned());
        }
        if !valid_character_name(name) {
            return Err(format!(
                "invalid character name '{name}' (allowed: ASCII letters, digits, '_', '-', '.')"
            ));
        }
        if profile.trim().is_empty() {
            return Err("character profile must not be empty".to_owned());
        }
        if self.entities.find_character_by_name(name).is_some() {
            return Err(format!("character '{name}' already exists"));
        }
        let mut warnings = Vec::new();
        let (world_position, facing) = if args.len() == 4 {
            let x = parse_tile_coordinate(&args[2], "x")?;
            let y = parse_tile_coordinate(&args[3], "y")?;
            let (z, walkable) = {
                let world = self
                    .world
                    .as_ref()
                    .ok_or_else(|| "no map is loaded".to_owned())?;
                let x_raw = i32::from(x);
                let y_raw = i32::from(y);
                if world.cell_at(x_raw, y_raw).is_none() {
                    return Err(format!(
                        "destination tile ({}, {}) is outside map bounds {}x{} tiles",
                        args[2],
                        args[3],
                        world.width(),
                        world.height()
                    ));
                }
                (
                    world.height_at(x_raw, y_raw).unwrap_or(0),
                    world.walkable_for_actor_at(x_raw, y_raw),
                )
            };
            if !walkable {
                warnings.push("warning: destination is not walkable".to_owned());
            }
            let facing = self
                .entities
                .find_character_by_name("P")
                .map(|player| player.facing)
                .unwrap_or(0.0);
            (WorldPosition::new(x, y, z), facing)
        } else {
            let world = self
                .world
                .as_ref()
                .ok_or_else(|| "no map is loaded".to_owned())?;
            let (player_pos, player_facing) = self
                .entities
                .find_character_by_name("P")
                .map(|player| (player.position, player.facing))
                .unwrap_or((WorldPosition::default(), 0.0));
            let facing = if player_facing.is_finite() {
                player_facing
            } else {
                0.0
            };
            let candidates = spawn_candidate_positions(player_pos, facing);
            let chosen = candidates.into_iter().find(|&(candidate_x, candidate_y)| {
                (0..=i32::from(u16::MAX)).contains(&candidate_x)
                    && (0..=i32::from(u16::MAX)).contains(&candidate_y)
                    && world.cell_at(candidate_x, candidate_y).is_some()
                    && world.walkable_for_actor_at(candidate_x, candidate_y)
            });
            let (raw_x, raw_y) = match chosen {
                Some(position) => position,
                None => {
                    warnings.push(
                        "warning: no walkable adjacent tile; spawned at player position".to_owned(),
                    );
                    (i32::from(player_pos.x), i32::from(player_pos.y))
                }
            };
            let x = raw_x.clamp(0, i32::from(u16::MAX)) as u16;
            let y = raw_y.clamp(0, i32::from(u16::MAX)) as u16;
            let z = world
                .height_at(i32::from(x), i32::from(y))
                .unwrap_or(player_pos.z);
            (WorldPosition::new(x, y, z), facing)
        };
        let mut spawn = CharacterSpawn::new(name, profile);
        spawn.position = world_position;
        spawn.facing = facing;
        let id = self
            .entities
            .spawn_character(spawn)
            .map_err(|error| error.to_string())?;
        if let Err(error) = self
            .dialogue
            .profiles_mut()
            .register_character(name, profile)
        {
            let _ = self.entities.despawn_character(id);
            return Err(format!(
                "could not register dialogue profile for '{name}': {error}"
            ));
        }
        if self.dialogue.profiles().profile(profile).is_none() {
            self.dialogue.profiles_mut().register_profile(Profile::new(
                profile.clone(),
                "",
                Option::<String>::None,
                Option::<String>::None,
            ));
        }
        self.ensure_inventory_for_character(name);
        self.sync_ai_from_entities();
        self.sync_world_wsfx();
        let _ = self.refresh_world_target();
        let mut lines = vec![format!(
            "spawned {name} id={id} profile={profile} tile={:.2},{:.2} raw={},{},{} facing={}",
            world_position.x_tiles(),
            world_position.y_tiles(),
            world_position.x,
            world_position.y,
            world_position.z,
            fmt_float(f64::from(facing), 2)
        )];
        lines.extend(warnings);
        Ok(DebugCommandOutput::lines(lines))
    }

    fn cmd_character_kill(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 1, 1, USAGE_CHARACTER_KILL)?;
        let name = &args[0];
        let character = self
            .entities
            .find_character_by_name(name)
            .ok_or_else(|| format!("character '{name}' not found"))?;
        if character.script_id.eq_ignore_ascii_case("P") {
            if character.is_dead() {
                return Err("character 'P' is already dead".to_owned());
            }
            let id = character.id;
            let hp = i32::from(character.hp.max(1));
            let outcome = self
                .apply_session_normal_damage(id, hp)
                .map_err(|error| format!("could not kill 'P': {error}"))?;
            return Ok(DebugCommandOutput::line(format!(
                "killed P: hp {} -> {} died={}",
                outcome.hp_before, outcome.hp_after, outcome.died
            )));
        }
        let canonical = character.script_id.clone();
        self.execute_action("KillC", &[canonical.as_str()])
            .map_err(|error| format!("could not kill character '{canonical}': {error}"))?;
        Ok(DebugCommandOutput::line(format!(
            "killed character '{canonical}'"
        )))
    }

    fn cmd_character_remove(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 1, 1, USAGE_CHARACTER_REMOVE)?;
        let name = &args[0];
        let canonical = self
            .entities
            .find_character_by_name(name)
            .ok_or_else(|| format!("character '{name}' not found"))?
            .script_id
            .clone();
        if canonical.eq_ignore_ascii_case("P") {
            return Err("cannot remove player character 'P'".to_owned());
        }
        self.execute_action("RemoveC", &[canonical.as_str()])
            .map_err(|error| format!("could not remove character '{canonical}': {error}"))?;
        Ok(DebugCommandOutput::line(format!(
            "removed character '{canonical}'"
        )))
    }

    fn cmd_set(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 3, 3, USAGE_SET)?;
        let target = &args[0];
        let field = args[1].to_ascii_lowercase();
        let value_token = args[2].as_str();
        self.require_character_exists(target)?;
        let canonical = self
            .entities
            .find_character_by_name(target)
            .map(|character| character.script_id.clone())
            .ok_or_else(|| format!("character '{target}' not found"))?;
        match field.as_str() {
            "hp" => {
                let requested = parse_i64(value_token, "hp")?;
                let (old, old_alive, max_hp, id) = {
                    let character = self
                        .entities
                        .find_character_by_name(&canonical)
                        .ok_or_else(|| format!("character '{target}' not found"))?;
                    (
                        character.hp,
                        character.is_alive(),
                        character.max_hp.max(0),
                        character.id,
                    )
                };
                let next = requested.clamp(0, i64::from(max_hp)) as i16;
                let was_dead = !old_alive || old <= 0;
                let mut respawned = false;
                let mut final_hp = next;
                if next <= 0 {
                    if old > 0 && old_alive {
                        // Use the shared death pipeline for normal death,
                        // guarded/skipped rejection, and player respawn-on-zero
                        // so combat events, HUD, AI death, and game-over state
                        // stay coherent.
                        let outcome = self
                            .apply_session_normal_damage(id, i32::from(old))
                            .map_err(|error| {
                                format!("could not set {canonical} hp to 0: {error}")
                            })?;
                        if !outcome.applied {
                            let reason = outcome
                                .skip_reason
                                .map(|reason| format!("{reason:?}"))
                                .unwrap_or_else(|| "not applied".to_owned());
                            return Err(format!(
                                "could not set {canonical} hp to 0: damage skipped ({reason})"
                            ));
                        }
                        final_hp = self
                            .entities
                            .find_character(id)
                            .map(|character| character.hp)
                            .unwrap_or(outcome.hp_after);
                        respawned = outcome.respawned;
                        if respawned {
                            self.cleanup_debug_revive(id, &canonical, final_hp);
                        } else {
                            self.refresh_action_sidebar();
                        }
                    } else {
                        let character = self
                            .entities
                            .character_by_name_mut(&canonical)
                            .map_err(|error| error.to_string())?;
                        character.set_hp(0);
                        self.sync_ai_from_entities();
                        let actor_id = self.ai_actor_for_character.get(&id).copied();
                        if let Some(actor_id) = actor_id {
                            let _ = self.ai.notify_death(actor_id, 0);
                        }
                        self.sync_player_death_state();
                        self.refresh_action_sidebar();
                    }
                } else if was_dead {
                    {
                        let character = self
                            .entities
                            .character_by_name_mut(&canonical)
                            .map_err(|error| error.to_string())?;
                        character.set_hp(next);
                    }
                    self.cleanup_debug_revive(id, &canonical, next);
                } else {
                    let character = self
                        .entities
                        .character_by_name_mut(&canonical)
                        .map_err(|error| error.to_string())?;
                    character.set_hp(next);
                    self.sync_ai_from_entities();
                    self.sync_player_death_state();
                    self.refresh_action_sidebar();
                }
                let mut suffix = String::new();
                if requested != i64::from(next) {
                    suffix.push_str(&format!(" (clamped from {requested})"));
                }
                if respawned {
                    suffix.push_str(" (respawned)");
                }
                Ok(DebugCommandOutput::line(format!(
                    "{canonical} hp: {old} -> {final_hp}{suffix}"
                )))
            }
            "mana" => {
                let requested = parse_i64(value_token, "mana")?;
                let next = requested.clamp(i64::from(i16::MIN), i64::from(i16::MAX)) as i16;
                let old = {
                    let character = self
                        .entities
                        .character_by_name_mut(&canonical)
                        .map_err(|error| error.to_string())?;
                    let old = character.secondary[0];
                    character.secondary[0] = next;
                    old
                };
                self.refresh_action_sidebar();
                let suffix = if requested != i64::from(next) {
                    format!(" (clamped from {requested})")
                } else {
                    String::new()
                };
                Ok(DebugCommandOutput::line(format!(
                    "{canonical} mana: {old} -> {next}{suffix}"
                )))
            }
            "ep" => {
                let requested = parse_i64(value_token, "ep")?;
                if !(0..=i64::from(u32::MAX)).contains(&requested) {
                    return Err(format!("ep must be between 0 and {}", u32::MAX));
                }
                let next = requested as u32;
                let old = {
                    let character = self
                        .entities
                        .character_by_name_mut(&canonical)
                        .map_err(|error| error.to_string())?;
                    let old = character.ep;
                    character.ep = next;
                    old
                };
                self.sync_ai_from_entities();
                self.refresh_action_sidebar();
                Ok(DebugCommandOutput::line(format!(
                    "{canonical} ep: {old} -> {next}"
                )))
            }
            "level" => {
                let requested = parse_i64(value_token, "level")?;
                if !(0..=i64::from(MAX_CHARACTER_LEVEL)).contains(&requested) {
                    return Err(format!("level must be between 0 and {MAX_CHARACTER_LEVEL}"));
                }
                let next = requested as u8;
                let old = {
                    let character = self
                        .entities
                        .character_by_name_mut(&canonical)
                        .map_err(|error| error.to_string())?;
                    let old = character.level();
                    character.set_level(next);
                    old
                };
                self.sync_ai_from_entities();
                self.refresh_action_sidebar();
                Ok(DebugCommandOutput::line(format!(
                    "{canonical} level: {old} -> {next}"
                )))
            }
            "gold" => {
                let requested = parse_i64(value_token, "gold")?;
                if !(0..=i64::from(u32::MAX)).contains(&requested) {
                    return Err(format!("gold must be between 0 and {}", u32::MAX));
                }
                let next = requested as u32;
                let old = {
                    let character = self
                        .entities
                        .character_by_name_mut(&canonical)
                        .map_err(|error| error.to_string())?;
                    let old = character.gold;
                    character.gold = next;
                    old
                };
                self.ensure_inventory_for_character(&canonical);
                if let Some(inventory) = self.inventory.find_mut(&canonical) {
                    inventory.gold = next;
                }
                self.sync_inventory_gold_to_entities();
                Ok(DebugCommandOutput::line(format!(
                    "{canonical} gold: {old} -> {next}"
                )))
            }
            _ => Err(format!("usage: {USAGE_SET}")),
        }
    }

    /// Coherent revive/respawn cleanup used by debug HP setting.
    ///
    /// Clears character target/movement state and damaged bit, combat attack
    /// slots and target selection, AI controllers, target, velocity, damaged
    /// flag and hurt/death animation request, death animation state, and player
    /// game-over flags. The requested alive HP value is preserved.
    fn cleanup_debug_revive(&mut self, id: crate::entity::CharacterId, canonical: &str, hp: i16) {
        {
            if let Ok(character) = self.entities.character_mut(id) {
                character.set_hp(hp);
                character.unknown_a8 &= !1;
                character.ai.target = None;
                character.ai.movement_target = None;
            }
        }
        self.combat.clear_actor(id.0);
        self.combat_target_state.clear();
        if let Some(actor_id) = self.ai_actor_for_character.get(&id).copied() {
            let _ = self.ai.clear_controllers(actor_id);
            let _ = self.ai.set_target(actor_id, None);
            if let Some(actor) = self.ai.actor_mut(actor_id) {
                actor.velocity = WorldPoint::ZERO;
                actor.target = None;
                actor.alive = true;
                actor.damaged = false;
                actor.animation.hurt_requested = false;
                actor.animation.hurt_code = 0;
            }
        }
        self.animations.clear_death(id);
        if canonical.eq_ignore_ascii_case("P") {
            self.clear_game_over_state();
            self.player_death_acknowledged = false;
            self.player_death_pending = false;
        }
        self.sync_ai_from_entities();
        self.sync_player_death_state();
        self.refresh_action_sidebar();
    }

    fn cmd_set_stat(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 3, 3, USAGE_SET_STAT)?;
        let target = &args[0];
        self.require_character_exists(target)?;
        let stat_index = match args[1].to_ascii_lowercase().as_str() {
            "combat" => 0usize,
            "strength" => 1,
            "speed" => 2,
            "magic" => 3,
            "health" => 4,
            _ => return Err(format!("usage: {USAGE_SET_STAT}")),
        };
        let requested = parse_i64(args[2].as_str(), "stat value")?;
        let next = requested.clamp(0, i64::from(u16::MAX)) as u16;
        let canonical = self
            .entities
            .find_character_by_name(target)
            .map(|character| character.script_id.clone())
            .ok_or_else(|| format!("character '{target}' not found"))?;
        let old = {
            let character = self
                .entities
                .character_by_name_mut(&canonical)
                .map_err(|error| error.to_string())?;
            let mut stats = character.panel_stats();
            let old = stats[stat_index];
            stats[stat_index] = next;
            character.set_panel_stats(stats);
            old
        };
        self.sync_ai_from_entities();
        self.refresh_action_sidebar();
        let suffix = if requested != i64::from(next) {
            format!(" (clamped from {requested})")
        } else {
            String::new()
        };
        Ok(DebugCommandOutput::line(format!(
            "{canonical} stat {}: {old} -> {next}{suffix}",
            args[1].to_ascii_lowercase()
        )))
    }

    fn cmd_damage(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 2, 2, USAGE_DAMAGE)?;
        let target = &args[0];
        let amount = parse_i64(args[1].as_str(), "amount")?;
        if !(1..=i64::from(i32::MAX)).contains(&amount) {
            return Err("damage amount must be a positive integer".to_owned());
        }
        let character = self
            .entities
            .find_character_by_name(target)
            .ok_or_else(|| format!("character '{target}' not found"))?;
        let id = character.id;
        let canonical = character.script_id.clone();
        let outcome = self
            .apply_session_normal_damage(id, amount as i32)
            .map_err(|error| format!("damage failed: {error}"))?;
        let alive = self
            .entities
            .find_character(id)
            .is_some_and(Character::is_alive);
        let suffix = outcome
            .skip_reason
            .map(|reason| format!(" skipped={reason:?}"))
            .unwrap_or_default();
        Ok(DebugCommandOutput::line(format!(
            "damaged {canonical}: hp {} -> {} died={} alive={} applied={}{suffix}",
            outcome.hp_before, outcome.hp_after, outcome.died, alive, outcome.applied
        )))
    }

    fn cmd_heal(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 2, 2, USAGE_HEAL)?;
        let target = &args[0];
        let amount = parse_i64(args[1].as_str(), "amount")?;
        if amount <= 0 {
            return Err("heal amount must be a positive integer".to_owned());
        }
        let character = self
            .entities
            .find_character_by_name(target)
            .ok_or_else(|| format!("character '{target}' not found"))?;
        if !character.is_alive() {
            return Err(format!("character '{target}' is dead"));
        }
        let canonical = character.script_id.clone();
        let old = character.hp;
        let max_hp = i32::from(character.max_hp.max(0));
        // i64 math prevents overflow for extreme positive amounts. The direct
        // update avoids a misleading CombatEvent::DamageApplied (positive
        // signed delta sets the damaged bit and hurt animation in combat).
        let new = i64::from(old)
            .saturating_add(amount)
            .min(i64::from(max_hp))
            .clamp(0, i64::from(i16::MAX)) as i16;
        {
            let character = self
                .entities
                .character_by_name_mut(&canonical)
                .map_err(|error| error.to_string())?;
            character.set_hp(new);
        }
        self.sync_ai_from_entities();
        self.refresh_action_sidebar();
        let healed = i32::from(new) - i32::from(old);
        if canonical.eq_ignore_ascii_case("P") && healed > 0 {
            self.push_hud_message(format!("Healed {healed} HP ({new} HP)"), 30);
        }
        let signed = if healed >= 0 {
            format!("+{healed}")
        } else {
            healed.to_string()
        };
        Ok(DebugCommandOutput::line(format!(
            "healed {canonical}: hp {old} -> {new} ({signed})"
        )))
    }

    fn cmd_walk(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 1, 2, USAGE_WALK)?;
        let position = &args[0];
        if position.trim().is_empty() {
            return Err(format!("usage: {USAGE_WALK}"));
        }
        let mode = match args.get(1) {
            Some(token) if token.eq_ignore_ascii_case("walk") => "walk",
            Some(token) if token.eq_ignore_ascii_case("run") => "run",
            Some(_) => return Err(format!("usage: {USAGE_WALK}")),
            None => "walk",
        };
        let point_name = {
            let world = self
                .world
                .as_ref()
                .ok_or_else(|| "no map loaded".to_owned())?;
            super::host::world_named_position(world, position)
                .map(|point| point.name)
                .ok_or_else(|| format!("named position '{position}' not found"))?
        };
        let player = self
            .entities
            .find_character_by_name("P")
            .ok_or_else(|| "player character 'P' not found".to_owned())?;
        if !player.is_alive() {
            return Err("player character 'P' is dead".to_owned());
        }
        if player.ai.locked {
            return Err("player character 'P' is locked".to_owned());
        }
        if player.ai.frozen {
            return Err("player character 'P' is frozen".to_owned());
        }
        self.execute_action("MoveC", &["P", point_name.as_str(), mode])
            .map_err(|error| format!("could not walk to '{point_name}': {error}"))?;
        self.refresh_action_sidebar();
        self.sync_world_wsfx();
        let _ = self.refresh_world_target();
        let verb = if mode == "run" { "running" } else { "walking" };
        Ok(DebugCommandOutput::lines([
            format!("P {verb} to {point_name}"),
            "simulation paused: use resume, step, or close the console to advance movement"
                .to_owned(),
        ]))
    }

    fn cmd_attack(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        let Some(subcommand) = args.first() else {
            return Err(format!("usage: {USAGE_ATTACK}"));
        };
        let rest = &args[1..];
        match subcommand.to_ascii_lowercase().as_str() {
            "start" => self.cmd_attack_start(rest),
            "stop" => self.cmd_attack_stop(rest),
            _ => Err(format!(
                "unknown command 'attack {subcommand}' (type 'help')"
            )),
        }
    }

    fn cmd_attack_start(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 2, 2, USAGE_ATTACK_START)?;
        let who_token = args[0].trim();
        let target_token = args[1].trim();
        if who_token.is_empty() || target_token.is_empty() {
            return Err(format!("usage: {USAGE_ATTACK_START}"));
        }
        let (who, who_alive, who_locked, who_frozen) = {
            let character = self
                .entities
                .find_character_by_name(who_token)
                .ok_or_else(|| format!("character '{who_token}' not found"))?;
            (
                character.script_id.clone(),
                character.is_alive(),
                character.ai.locked,
                character.ai.frozen,
            )
        };
        let (target, target_alive) = {
            let character = self
                .entities
                .find_character_by_name(target_token)
                .ok_or_else(|| format!("character '{target_token}' not found"))?;
            (character.script_id.clone(), character.is_alive())
        };
        if who.eq_ignore_ascii_case(&target) {
            return Err("cannot attack self".to_owned());
        }
        if !who_alive {
            return Err(format!("character '{who}' is dead"));
        }
        if !target_alive {
            return Err(format!("character '{target}' is dead"));
        }
        if who_locked {
            return Err(format!("actor '{who}' is locked"));
        }
        if who_frozen {
            return Err(format!("actor '{who}' is frozen"));
        }
        let existing_actor_guards = self
            .ai
            .find_actor_by_name(&who)
            .and_then(|actor_id| self.ai.actor(actor_id))
            .map(|actor| (actor.locked, actor.frozen, actor.busy_guard));
        if let Some((locked, frozen, busy)) = existing_actor_guards {
            if locked {
                return Err(format!("actor '{who}' is locked"));
            }
            if frozen {
                return Err(format!("actor '{who}' is frozen"));
            }
            if busy {
                return Err(format!("actor '{who}' is busy"));
            }
        }
        self.sync_ai_from_entities();
        let who_actor_id = self
            .ai
            .find_actor_by_name(&who)
            .ok_or_else(|| format!("actor '{who}' is not available"))?;
        if self.ai.find_actor_by_name(&target).is_none() {
            return Err(format!("actor '{target}' is not available"));
        }
        if let Some(actor) = self.ai.actor(who_actor_id) {
            if actor.locked {
                return Err(format!("actor '{who}' is locked"));
            }
            if actor.frozen {
                return Err(format!("actor '{who}' is frozen"));
            }
            if actor.busy_guard {
                return Err(format!("actor '{who}' is busy"));
            }
            if matches!(
                actor.active_controller().map(|controller| &controller.kind),
                Some(crate::ai::ControllerKind::Attack(_))
            ) {
                return Err(format!("character '{who}' is already attacking"));
            }
        }
        self.execute_action("AttackDemo2", &[who.as_str(), target.as_str()])
            .map_err(|error| format!("could not start attack: {error}"))?;
        let installed = self
            .ai
            .find_actor_by_name(&who)
            .and_then(|actor_id| self.ai.actor(actor_id))
            .is_some_and(|actor| {
                matches!(
                    actor.active_controller().map(|controller| &controller.kind),
                    Some(crate::ai::ControllerKind::Attack(_))
                )
            });
        if !installed {
            return Err(format!("attack controller was not installed for '{who}'"));
        }
        self.refresh_action_sidebar();
        self.sync_world_wsfx();
        let _ = self.refresh_world_target();
        Ok(DebugCommandOutput::lines([
            format!("{who} attacking {target} (controller=Attack, target={target})"),
            "simulation paused: use resume, step, or close the console to advance attacks"
                .to_owned(),
        ]))
    }

    fn cmd_attack_stop(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 1, 2, USAGE_ATTACK_STOP)?;
        let who_token = args[0].trim();
        if who_token.is_empty() || args.get(1).is_some_and(|target| target.trim().is_empty()) {
            return Err(format!("usage: {USAGE_ATTACK_STOP}"));
        }
        let requested_token = args.get(1).map(|target| target.trim().to_owned());
        let (who_id, who) = {
            let character = self
                .entities
                .find_character_by_name(who_token)
                .ok_or_else(|| format!("character '{who_token}' not found"))?;
            (character.id, character.script_id.clone())
        };
        let current_target = self
            .entities
            .find_character(who_id)
            .and_then(|character| character.ai.target)
            .and_then(|target_id| self.entities.find_character(target_id))
            .map(|target| target.script_id.clone())
            .or_else(|| {
                self.ai
                    .find_actor_by_name(&who)
                    .and_then(|actor_id| self.ai.actor(actor_id))
                    .and_then(|actor| actor.target)
                    .and_then(|target_actor| self.ai.actor(target_actor))
                    .map(|actor| actor.script_name.clone())
            });
        if let Some(requested_token) = requested_token {
            let requested = self
                .entities
                .find_character_by_name(&requested_token)
                .map(|character| character.script_id.clone())
                .or_else(|| {
                    self.ai
                        .find_actor_by_name(&requested_token)
                        .and_then(|actor_id| self.ai.actor(actor_id))
                        .map(|actor| actor.script_name.clone())
                })
                .ok_or_else(|| format!("target '{requested_token}' not found"))?;
            let has_attack_controller = self
                .ai
                .find_actor_by_name(&who)
                .and_then(|actor_id| self.ai.actor(actor_id))
                .and_then(|actor| actor.active_controller())
                .is_some_and(|controller| {
                    matches!(controller.kind, crate::ai::ControllerKind::Attack(_))
                });
            if !has_attack_controller {
                return Err(format!("character '{who}' is not attacking '{requested}'"));
            }
            let Some(active_target) = current_target.as_deref() else {
                return Err(format!("character '{who}' is not attacking '{requested}'"));
            };
            if !active_target.eq_ignore_ascii_case(&requested) {
                return Err(format!(
                    "character '{who}' is attacking '{active_target}', not '{requested}'"
                ));
            }
        }
        let reported_target = current_target.unwrap_or_else(|| "none".to_owned());
        self.sync_ai_from_entities();
        if self.ai.find_actor_by_name(&who).is_none() {
            return Err(format!("actor '{who}' is not available"));
        }
        self.execute_action("StopC", &[who.as_str()])
            .map_err(|error| format!("could not stop '{who}': {error}"))?;
        if let Ok(character) = self.entities.character_by_name_mut(&who) {
            character.ai.target = None;
            character.ai.movement_target = None;
            character.ai.behavior = crate::entity::AiBehaviorMode::Idle;
        }
        if let Some(actor_id) = self.ai.find_actor_by_name(&who) {
            let _ = self.ai.clear_controllers(actor_id);
            let _ = self.ai.set_target(actor_id, None);
            if let Some(actor) = self.ai.actor_mut(actor_id) {
                actor.velocity = WorldPoint::ZERO;
                actor.target = None;
            }
        }
        self.combat.clear_actor(who_id.0);
        self.pending_action_hits.remove(&who_id);
        self.sync_ai_from_entities();
        self.refresh_action_sidebar();
        self.sync_world_wsfx();
        let _ = self.refresh_world_target();
        Ok(DebugCommandOutput::line(format!(
            "stopped {who} attack (target {reported_target})"
        )))
    }

    fn cmd_interact(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        let (target_name, item_name): (Option<&str>, Option<&str>) = match args {
            [] => (None, None),
            [target] => {
                if target.trim().is_empty() || target.eq_ignore_ascii_case("with") {
                    return Err(format!("usage: {USAGE_INTERACT}"));
                }
                (Some(target.as_str()), None)
            }
            [target, with, item] if with.eq_ignore_ascii_case("with") => {
                if target.trim().is_empty() || item.trim().is_empty() {
                    return Err(format!("usage: {USAGE_INTERACT}"));
                }
                (Some(target.as_str()), Some(item.as_str()))
            }
            _ => return Err(format!("usage: {USAGE_INTERACT}")),
        };
        if let Some(item) = item_name {
            let target_name = target_name.expect("item form requires a target");
            let target = self.resolve_debug_interaction_target(target_name)?;
            let message = self.debug_use_item_on_target(&target, item)?;
            self.refresh_after_debug_interaction();
            return Ok(DebugCommandOutput::line(format!("interact: {message}")));
        }
        let outcome = if let Some(target_name) = target_name {
            let target = self.resolve_debug_interaction_target(target_name)?;
            self.world_target = Some(target.clone());
            self.interact_with_world_target(&target)
        } else {
            self.interact_nearest_world()
        };
        self.refresh_after_debug_interaction();
        Self::debug_interaction_output(outcome)
    }

    fn refresh_after_debug_interaction(&mut self) {
        self.sync_ai_from_entities();
        self.refresh_action_sidebar();
        self.sync_world_wsfx();
        let _ = self.refresh_world_target();
    }

    fn debug_interaction_output(
        outcome: WorldInteractionOutcome,
    ) -> Result<DebugCommandOutput, String> {
        match outcome {
            WorldInteractionOutcome::NoTarget { range } => {
                Err(format!("nothing in interaction range ({range})"))
            }
            WorldInteractionOutcome::NoPlayer => Err("player character 'P' not found".to_owned()),
            WorldInteractionOutcome::PlayerDead => Err("player character 'P' is dead".to_owned()),
            WorldInteractionOutcome::OutOfRange { name, .. } => {
                Err(format!("target '{name}' is out of interaction range"))
            }
            WorldInteractionOutcome::InventoryFull { item_type } => {
                Err(format!("cannot pick up {item_type}: backpack is full"))
            }
            WorldInteractionOutcome::Failed { message } => Err(message),
            outcome @ WorldInteractionOutcome::DoorLocked { .. } => Err(outcome.message()),
            outcome @ WorldInteractionOutcome::Talked { .. } => {
                let message = outcome.message();
                Ok(DebugCommandOutput::lines([
                    format!("interact: {message}"),
                    "dialogue starts on the next tick or step".to_owned(),
                ]))
            }
            other => Ok(DebugCommandOutput::line(format!(
                "interact: {}",
                other.message()
            ))),
        }
    }

    fn resolve_debug_interaction_target(&self, target_name: &str) -> Result<WorldTarget, String> {
        let target_name = target_name.trim();
        if target_name.is_empty() {
            return Err("target name must not be empty".to_owned());
        }
        let level = self
            .active_level()
            .ok_or_else(|| "no map loaded".to_owned())?;
        let player_position = self
            .entities
            .find_character_by_name("P")
            .map(|player| player.position)
            .unwrap_or_default();
        let distance_to = |position: WorldPosition| -> f32 {
            let dx = f64::from(player_position.x) - f64::from(position.x);
            let dy = f64::from(player_position.y) - f64::from(position.y);
            (dx * dx + dy * dy).sqrt() as f32
        };
        let mut exact: Vec<WorldTarget> = Vec::new();
        let mut aliases: Vec<WorldTarget> = Vec::new();
        for character in self.entities.characters() {
            if !character.script_id.eq_ignore_ascii_case(target_name) {
                continue;
            }
            if character.script_id.eq_ignore_ascii_case("P") {
                return Err("cannot interact with player character 'P'".to_owned());
            }
            if !character.is_alive() {
                return Err(format!("character '{}' is dead", character.script_id));
            }
            exact.push(WorldTarget::Character {
                id: character.id,
                name: character.script_id.clone(),
                position: character.position,
                distance: distance_to(character.position),
            });
        }
        for door in self.entities.doors() {
            if !door.map.eq_ignore_ascii_case(&level)
                || door.is_not_a_door()
                || !door.name.eq_ignore_ascii_case(target_name)
            {
                continue;
            }
            let Some(ground) = door.nearest_ground_position(
                f32::from(player_position.x),
                f32::from(player_position.y),
            ) else {
                continue;
            };
            let position = WorldPosition::new(
                ground[0].round().clamp(0.0, f32::from(u16::MAX)) as u16,
                ground[1].round().clamp(0.0, f32::from(u16::MAX)) as u16,
                ground[2].round().clamp(i32::MIN as f32, i32::MAX as f32) as i32,
            );
            exact.push(WorldTarget::Door {
                id: door.id,
                name: door.name.clone(),
                position,
                distance: distance_to(position),
                state: door.state,
            });
        }
        for object in self.entities.objects() {
            if !object.map.eq_ignore_ascii_case(&level) {
                continue;
            }
            let position = WorldPosition::new(object.x, object.y, i32::from(object.z));
            let is_container = object.child_slot_count > 0
                || !object.child_ids().is_empty()
                || self
                    .item_db
                    .find(&object.item_type)
                    .is_some_and(|def| def.is_container());
            let display_name = self
                .item_db
                .find(&object.item_type)
                .map(|def| def.id.clone())
                .unwrap_or_else(|| object.item_type.clone());
            let placement_name = object
                .placement
                .and_then(|key| self.entities.placements().get(key))
                .map(|placement| placement.name.clone());
            let make_target = || WorldTarget::Object {
                id: object.id,
                name: object.name.clone(),
                item_type: object.item_type.clone(),
                display_name: display_name.clone(),
                position,
                distance: distance_to(position),
                is_container,
                item_count: object.child_ids().len(),
            };
            if object.name.eq_ignore_ascii_case(target_name)
                || placement_name
                    .as_deref()
                    .is_some_and(|name| name.eq_ignore_ascii_case(target_name))
            {
                exact.push(make_target());
            }
            if object.item_type.eq_ignore_ascii_case(target_name)
                || display_name.eq_ignore_ascii_case(target_name)
            {
                aliases.push(make_target());
            }
        }
        let mut referenced = BTreeSet::new();
        collect_debug_referenced_item_ids(self, &mut referenced);
        for (item_id, instance) in self.items.iter_active() {
            if referenced.contains(&item_id) || !instance.tag.eq_ignore_ascii_case(&level) {
                continue;
            }
            let position = WorldPosition::new(
                instance.world_x,
                instance.world_y,
                i32::from(instance.world_z),
            );
            let (object_id, display_name) = self
                .item_db
                .get(instance.def_ref)
                .map(|def| (def.id.clone(), def.id.clone()))
                .unwrap_or_else(|| (instance.name.clone(), instance.name.clone()));
            let is_container = instance.capacity > 0 || !instance.children.is_empty();
            let make_target = || WorldTarget::WorldItem {
                id: item_id,
                object_id: object_id.clone(),
                name: instance.name.clone(),
                display_name: display_name.clone(),
                position,
                distance: distance_to(position),
                is_container,
                item_count: instance
                    .children
                    .slots()
                    .iter()
                    .filter(|slot| slot.is_some())
                    .count(),
            };
            if instance.name.eq_ignore_ascii_case(target_name) {
                exact.push(make_target());
            }
            if object_id.eq_ignore_ascii_case(target_name)
                || display_name.eq_ignore_ascii_case(target_name)
            {
                aliases.push(make_target());
            }
        }
        for (cart_id, cart) in &self.presentation.carts {
            let Some((x, y)) = cart.position else {
                continue;
            };
            let name = super::traversal::cart_name(*cart_id);
            let numeric_match = target_name
                .parse::<i32>()
                .is_ok_and(|numeric| numeric == *cart_id);
            if !name.eq_ignore_ascii_case(target_name) && !numeric_match {
                continue;
            }
            let z = self
                .world
                .as_ref()
                .and_then(|world| world.height_at(x, y))
                .unwrap_or(0);
            let position = WorldPosition::new(
                x.clamp(0, i32::from(u16::MAX)) as u16,
                y.clamp(0, i32::from(u16::MAX)) as u16,
                z,
            );
            exact.push(WorldTarget::Cart {
                id: *cart_id,
                name,
                position,
                distance: distance_to(position),
            });
        }
        let chosen = if exact.len() == 1 {
            exact.pop()
        } else if exact.len() > 1 {
            return Err(format!(
                "ambiguous target '{target_name}': {} matching targets",
                exact.len()
            ));
        } else if aliases.len() == 1 {
            aliases.pop()
        } else if aliases.len() > 1 {
            return Err(format!(
                "ambiguous target '{target_name}': {} matching targets",
                aliases.len()
            ));
        } else {
            None
        };
        chosen.ok_or_else(|| format!("target '{target_name}' not found on the active map"))
    }

    fn debug_target_in_range(&self, target: &WorldTarget) -> bool {
        let Some(player) = self.entities.find_character_by_name("P") else {
            return false;
        };
        if !player.is_alive() {
            return false;
        }
        let position = target.position();
        let dx = i64::from(player.position.x) - i64::from(position.x);
        let dy = i64::from(player.position.y) - i64::from(position.y);
        let dist_sq = dx * dx + dy * dy;
        let max_sq = f64::from(WORLD_INTERACT_RANGE) * f64::from(WORLD_INTERACT_RANGE);
        (dist_sq as f64) <= max_sq
    }

    fn debug_use_item_on_target(
        &mut self,
        target: &WorldTarget,
        item_token: &str,
    ) -> Result<String, String> {
        let item_token = item_token.trim();
        if item_token.is_empty() {
            return Err(format!("usage: {USAGE_INTERACT}"));
        }
        let Some(player) = self.entities.find_character_by_name("P") else {
            return Err("player character 'P' not found".to_owned());
        };
        if !player.is_alive() {
            return Err("player character 'P' is dead".to_owned());
        }
        let canonical_item = self
            .item_db
            .find(item_token)
            .map(|def| def.id.clone())
            .ok_or_else(|| format!("item '{item_token}' not found"))?;
        if !self.player_has_key(&canonical_item) {
            return Err(format!(
                "item '{canonical_item}' is not in player P inventory"
            ));
        }
        if !self.debug_target_in_range(target) {
            return Err(format!(
                "target '{}' is out of interaction range",
                target.display_name()
            ));
        }
        match target {
            WorldTarget::Door { id, .. } => {
                let door = self
                    .entities
                    .door(*id)
                    .map_err(|error| error.to_string())?
                    .clone();
                if door.state != DoorState::Locked {
                    return Err(format!("door '{}' is not locked", door.name));
                }
                if !door
                    .keys
                    .iter()
                    .any(|key| key.eq_ignore_ascii_case(&canonical_item))
                {
                    return Err(format!(
                        "key '{canonical_item}' does not unlock door '{}'",
                        door.name
                    ));
                }
                self.debug_record_key_door_item_use(&canonical_item);
                let outcome = self
                    .unlock_door_with_key(*id, &canonical_item)
                    .map_err(|error| error.to_string())?;
                Ok(WorldInteractionOutcome::DoorUnlocked {
                    name: outcome.name,
                    state: outcome.state,
                    key: canonical_item,
                }
                .message())
            }
            other => Err(format!(
                "cannot use item '{canonical_item}' on target '{}': unsupported target type",
                other.display_name()
            )),
        }
    }

    /// Emit the normal key-door item-use event and log entry for a key item
    /// that has a `KeyDoorHook` item-use spec. The targeted door unlock still
    /// uses `unlock_door_with_key` so the named door opens exactly once.
    fn debug_record_key_door_item_use(&mut self, canonical_item: &str) {
        let Some(spec) = item_use_spec_for_object_id(canonical_item) else {
            return;
        };
        if spec.key_door.is_none() {
            return;
        }
        let events = self.item_effects_mut().apply_item_use("P", &spec);
        for event in events {
            self.pending_events.push(SessionEvent::ItemEffect(event));
        }
        if self.item_use_log.len() >= 64 {
            let drain = self.item_use_log.len() - 63;
            self.item_use_log.drain(0..drain);
        }
        self.item_use_log.push(ItemUseOutcome {
            spec,
            applied: true,
            consumed_units: 0,
            charge_consumed: false,
        });
    }

    fn cmd_status_effect(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        let Some(subcommand) = args.first() else {
            return Err("usage: status <list|apply|remove|clear> ...".to_owned());
        };
        let rest = &args[1..];
        match subcommand.to_ascii_lowercase().as_str() {
            "list" => self.cmd_status_list(rest),
            "apply" => self.cmd_status_apply(rest),
            "remove" => self.cmd_status_remove(rest),
            "clear" => self.cmd_status_clear(rest),
            _ => Err(format!(
                "unknown command 'status {subcommand}' (type 'help')"
            )),
        }
    }

    fn cmd_status_list(&self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 0, 1, USAGE_STATUS_LIST)?;
        let character = args.first().map(String::as_str).unwrap_or("P");
        self.require_character_exists(character)?;
        let statuses: Vec<_> = self
            .item_effects
            .statuses()
            .iter()
            .filter(|status| status.owner.eq_ignore_ascii_case(character))
            .collect();
        let afflictions: Vec<_> = self
            .item_effects
            .afflictions()
            .iter()
            .filter(|affliction| affliction.owner.eq_ignore_ascii_case(character))
            .collect();
        let mut lines = vec![format!(
            "statuses for {character}: {} status effect(s), {} affliction(s)",
            statuses.len(),
            afflictions.len()
        )];
        for status in &statuses {
            lines.push(format!(
                "status {} strength={} remaining_ms={} duration_ms={}",
                status.name,
                fmt_float(f64::from(status.strength), 2),
                status.remaining_ms,
                status.duration_ms
            ));
        }
        for affliction in &afflictions {
            lines.push(format!(
                "affliction {} strength={} remaining_ms={} duration_ms={}",
                affliction.kind.as_str(),
                fmt_float(f64::from(affliction.strength), 2),
                affliction.remaining_ms,
                affliction.duration_ms
            ));
        }
        if statuses.is_empty() && afflictions.is_empty() {
            lines.push("(no active statuses)".to_owned());
        }
        Ok(DebugCommandOutput::lines(lines))
    }

    fn cmd_status_apply(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 1, 4, USAGE_STATUS_APPLY)?;
        let name = &args[0];
        if name.trim().is_empty() {
            return Err("status name must not be empty".to_owned());
        }
        let seconds = match args.get(1) {
            Some(token) => parse_positive_seconds(token)?,
            None => 100.0,
        };
        let strength = match args.get(2) {
            Some(token) => parse_positive_strength(token)?,
            None => 1.0,
        };
        let character = args.get(3).map(String::as_str).unwrap_or("P");
        self.require_character_exists(character)?;
        let duration_ms = seconds_to_ms(seconds);
        let event =
            self.item_effects_mut()
                .try_apply_status(character, name, strength, duration_ms);
        let Some(event) = event else {
            return Err(format!(
                "could not apply status '{name}' (status capacity reached)"
            ));
        };
        self.pending_events.push(SessionEvent::ItemEffect(event));
        self.refresh_action_sidebar();
        Ok(DebugCommandOutput::line(format!(
            "applied status '{name}' to {character}: strength={} duration_ms={duration_ms}",
            fmt_float(f64::from(strength), 2)
        )))
    }

    fn cmd_status_remove(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 1, 2, USAGE_STATUS_REMOVE)?;
        let name = &args[0];
        let character = args.get(1).map(String::as_str).unwrap_or("P");
        self.require_character_exists(character)?;
        let existing = self
            .item_effects
            .statuses()
            .iter()
            .find(|status| {
                status.owner.eq_ignore_ascii_case(character)
                    && status.name.eq_ignore_ascii_case(name)
            })
            .cloned();
        let Some(existing) = existing else {
            return Err(format!("status '{name}' is not active on {character}"));
        };
        if !self.item_effects_mut().remove_status(character, name) {
            return Err(format!("status '{name}' is not active on {character}"));
        }
        self.pending_events
            .push(SessionEvent::ItemEffect(ItemEffectEvent::StatusExpired {
                owner: existing.owner,
                name: existing.name,
            }));
        self.refresh_action_sidebar();
        Ok(DebugCommandOutput::line(format!(
            "removed status '{name}' from {character}"
        )))
    }

    fn cmd_status_clear(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 0, 1, USAGE_STATUS_CLEAR)?;
        let character = args.first().map(String::as_str).unwrap_or("P");
        self.require_character_exists(character)?;
        let status_owners: Vec<(String, String)> = self
            .item_effects
            .statuses()
            .iter()
            .filter(|status| status.owner.eq_ignore_ascii_case(character))
            .map(|status| (status.owner.clone(), status.name.clone()))
            .collect();
        let affliction_owners: Vec<(String, AfflictionKind)> = self
            .item_effects
            .afflictions()
            .iter()
            .filter(|affliction| affliction.owner.eq_ignore_ascii_case(character))
            .map(|affliction| (affliction.owner.clone(), affliction.kind))
            .collect();
        let (statuses, afflictions) = {
            let runtime = self.item_effects_mut();
            (
                runtime.clear_statuses(character),
                runtime.clear_afflictions(character),
            )
        };
        for (owner, name) in status_owners.into_iter().take(statuses) {
            self.pending_events
                .push(SessionEvent::ItemEffect(ItemEffectEvent::StatusExpired {
                    owner,
                    name,
                }));
        }
        for (owner, kind) in affliction_owners.into_iter().take(afflictions) {
            self.pending_events.push(SessionEvent::ItemEffect(
                ItemEffectEvent::AfflictionRemoved { owner, kind },
            ));
        }
        self.refresh_action_sidebar();
        Ok(DebugCommandOutput::line(format!(
            "cleared {statuses} status(s) and {afflictions} affliction(s) from {character}"
        )))
    }

    fn cmd_affliction(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        let Some(subcommand) = args.first() else {
            return Err(format!("usage: {USAGE_AFFLICTION_ADD}"));
        };
        if !subcommand.eq_ignore_ascii_case("add") {
            return Err(format!(
                "unknown command 'affliction {subcommand}' (type 'help')"
            ));
        }
        let rest = &args[1..];
        expect_arg_range(rest, 1, 4, USAGE_AFFLICTION_ADD)?;
        let kind = match rest[0].to_ascii_lowercase().as_str() {
            "poison" => AfflictionKind::Poison,
            "sickness" => AfflictionKind::Sickness,
            "mad" => AfflictionKind::Mad,
            "drunk" => AfflictionKind::Drunk,
            _ => return Err(format!("usage: {USAGE_AFFLICTION_ADD}")),
        };
        let seconds = match rest.get(1) {
            Some(token) => parse_positive_seconds(token)?,
            None => 100.0,
        };
        let strength = match rest.get(2) {
            Some(token) => parse_positive_strength(token)?,
            None => 1.0,
        };
        let character = rest.get(3).map(String::as_str).unwrap_or("P");
        self.require_character_exists(character)?;
        let duration_ms = seconds_to_ms(seconds);
        let event =
            self.item_effects_mut()
                .apply_affliction(character, kind, strength, duration_ms);
        let Some(event) = event else {
            return Err(format!(
                "could not apply affliction '{}' (affliction capacity reached)",
                kind.as_str()
            ));
        };
        self.pending_events.push(SessionEvent::ItemEffect(event));
        self.refresh_action_sidebar();
        Ok(DebugCommandOutput::line(format!(
            "applied affliction '{}' to {character}: strength={} duration_ms={duration_ms}",
            kind.as_str(),
            fmt_float(f64::from(strength), 2)
        )))
    }

    // ------------------------------------------------------------------
    // Magic
    // ------------------------------------------------------------------

    fn cmd_magic(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        let Some(subcommand) = args.first() else {
            return Err(format!("usage: {USAGE_MAGIC}"));
        };
        let rest = &args[1..];
        match subcommand.to_ascii_lowercase().as_str() {
            "attune" => self.cmd_magic_attune(rest),
            "learn" => self.cmd_magic_learn(rest),
            "list" => self.cmd_magic_list(rest),
            "cast" => self.cmd_magic_cast(rest),
            "seculorum" => self.cmd_magic_seculorum(rest),
            _ => Err(format!(
                "unknown command 'magic {subcommand}' (type 'help')"
            )),
        }
    }

    fn cmd_magic_attune(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 1, 2, USAGE_MAGIC_ATTUNE)?;
        let school = parse_school(&args[0])?;
        let character = args.get(1).map(String::as_str).unwrap_or("P");
        self.require_character_exists(character)?;
        if !self.attune_school(character, school) {
            return Err(format!("character '{character}' not found"));
        }
        self.refresh_action_sidebar();
        let learned = self.actions.spells_for_school(school).len();
        Ok(DebugCommandOutput::line(format!(
            "attuned {character} to {}: learned {learned} spell(s)",
            school.label()
        )))
    }

    fn cmd_magic_learn(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 1, 2, USAGE_MAGIC_LEARN)?;
        let spell_token = &args[0];
        let action_id = self
            .resolve_spell_id(spell_token)
            .ok_or_else(|| format!("unknown spell '{spell_token}'"))?;
        let character = args.get(1).map(String::as_str).unwrap_or("P");
        self.require_character_exists(character)?;
        if let Err(error) = self.learn_spell(character, action_id) {
            return Err(format!(
                "failed to learn spell '{spell_token}' for {character}: {error}"
            ));
        }
        self.refresh_action_sidebar();
        let (label, key) = self
            .actions
            .spell_by_id(action_id)
            .map(|record| (record.label.clone(), record.spell_name_key()))
            .unwrap_or_else(|| (action_id.to_string(), String::new()));
        Ok(DebugCommandOutput::line(format!(
            "learned {label} ({key}, id={action_id}) for {character}"
        )))
    }

    fn cmd_magic_list(&self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 1, 2, USAGE_MAGIC_LIST)?;
        let school = parse_school(&args[0])?;
        let character = args.get(1).map(String::as_str).unwrap_or("P");
        self.require_character_exists(character)?;
        let entries = self.spell_panel_entries(character, school);
        if entries.is_empty() {
            return Ok(DebugCommandOutput::line(format!(
                "no spells for school {} on {character}",
                school.label()
            )));
        }
        let total = entries.len();
        let shown = total.min(DEBUG_LIST_LIMIT);
        let mut lines = vec![format!(
            "spells for {character} in {}: {total} entries, showing {shown}",
            school.label()
        )];
        for entry in &entries[..shown] {
            let element = entry.element.map(SpellElement::label).unwrap_or("-");
            lines.push(format!(
                "action_id={} name_key={} cost={} requirement={} learned={} enabled={} target={} element={element}",
                entry.action_id,
                entry.name_key,
                entry.mana_cost,
                entry.magic_requirement,
                entry.learned,
                entry.enabled,
                entry.target
            ));
        }
        if total > shown {
            lines.push(format!("... {} more", total - shown));
        }
        Ok(DebugCommandOutput::lines(lines))
    }

    fn cmd_magic_cast(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 1, 3, USAGE_MAGIC_CAST)?;
        let spell_token = &args[0];
        let action_id = self
            .resolve_spell_id(spell_token)
            .ok_or_else(|| format!("unknown spell '{spell_token}'"))?;
        let (target, character): (Option<&str>, &str) = match args.len() {
            1 => (None, "P"),
            2 => {
                if args[1] == "-" {
                    (None, "P")
                } else {
                    (Some(args[1].as_str()), "P")
                }
            }
            _ => {
                let target = if args[1] == "-" {
                    None
                } else {
                    Some(args[1].as_str())
                };
                (target, args[2].as_str())
            }
        };
        self.require_character_exists(character)?;
        let outcome = self
            .cast_spell(character, action_id, target)
            .map_err(|error| error.to_string())?;
        self.refresh_action_sidebar();
        let target_text = outcome.target.as_deref().unwrap_or("-");
        Ok(DebugCommandOutput::lines([
            format!(
                "cast {} ({}, id={}) by {character}: mana {} -> {} (cost {}), target={}",
                outcome.spell,
                outcome.name_key,
                outcome.action_id,
                outcome.mana_before,
                outcome.mana_after,
                outcome.mana_cost,
                target_text
            ),
            format!("effect: {}", outcome.effect),
        ]))
    }

    fn cmd_magic_seculorum(&self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 0, 1, USAGE_MAGIC_SECULORUM)?;
        let character = args.first().map(String::as_str).unwrap_or("P");
        let entity = self
            .entities
            .find_character_by_name(character)
            .ok_or_else(|| format!("character '{character}' not found"))?;
        let seculorum = self.seculorum(character);
        let sense = if self.sense_seculorum(character).is_some() {
            "available"
        } else {
            "unavailable"
        };
        let floats = &entity.profile_floats;
        let resistance = |index: usize| floats.get(index).copied().unwrap_or(0.0);
        Ok(DebugCommandOutput::lines([
            format!("character: {}", entity.script_id),
            format!(
                "seculorum: fire={} earth={} air={} water={} spirit={} total={} balanced={}",
                seculorum.fire,
                seculorum.earth,
                seculorum.air,
                seculorum.water,
                seculorum.spirit,
                seculorum.total(),
                seculorum.is_balanced()
            ),
            format!("sense_seculorum: {sense}"),
            format!(
                "resistances: fire={} spirit={} air={} earth={} water={}",
                fmt_float(f64::from(resistance(20)), 3),
                fmt_float(f64::from(resistance(21)), 3),
                fmt_float(f64::from(resistance(22)), 3),
                fmt_float(f64::from(resistance(23)), 3),
                fmt_float(f64::from(resistance(24)), 3)
            ),
        ]))
    }

    fn resolve_spell_id(&self, token: &str) -> Option<i32> {
        if let Ok(id) = token.parse::<i32>() {
            return self.actions.spell_by_id(id).map(|record| record.id);
        }
        let lower = token.to_ascii_lowercase();
        let trimmed = lower.strip_prefix("e_").unwrap_or(lower.as_str());
        self.actions.named_spells().into_iter().find_map(|record| {
            let label = record.label.to_ascii_lowercase();
            let key = record.spell_name_key().to_ascii_lowercase();
            let label_trimmed = label.strip_prefix("e_").unwrap_or(label.as_str());
            (label == trimmed
                || label_trimmed == trimmed
                || key == lower
                || key == format!("e_{trimmed}"))
            .then_some(record.id)
        })
    }

    // ------------------------------------------------------------------
    // Flags
    // ------------------------------------------------------------------

    fn cmd_flag(&mut self, args: &[String]) -> Result<DebugCommandOutput, String> {
        let Some(subcommand) = args.first() else {
            return Err(format!("usage: {USAGE_FLAG}"));
        };
        let rest = &args[1..];
        match subcommand.to_ascii_lowercase().as_str() {
            "list" => self.cmd_flag_list(rest),
            "get" => {
                expect_arg_range(rest, 1, 1, USAGE_FLAG_GET)?;
                let name = &rest[0];
                Ok(match self.flag(name) {
                    Some(value) => DebugCommandOutput::line(format!("{name} = {value}")),
                    None => DebugCommandOutput::line(format!("{name} = <not set>")),
                })
            }
            "set" => {
                expect_arg_range(rest, 1, 2, USAGE_FLAG_SET)?;
                let name = &rest[0];
                let value = match rest.get(1) {
                    Some(token) => {
                        let parsed = parse_i64(token, "flag value")?;
                        if parsed < i64::from(i16::MIN) || parsed > i64::from(i16::MAX) {
                            return Err(format!(
                                "flag value must be between {} and {}",
                                i16::MIN,
                                i16::MAX
                            ));
                        }
                        parsed as i16
                    }
                    None => 0,
                };
                let old = self.flag(name);
                self.set_flag(name, value);
                if name.to_ascii_lowercase().starts_with("f_attuned_") {
                    self.sync_attuned_schools_from_flags("P");
                    self.refresh_action_sidebar();
                }
                let old_text = old
                    .map(|old| old.to_string())
                    .unwrap_or_else(|| "<not set>".to_owned());
                Ok(DebugCommandOutput::line(format!(
                    "{name}: {old_text} -> {value}"
                )))
            }
            "remove" => {
                expect_arg_range(rest, 1, 1, USAGE_FLAG_REMOVE)?;
                let name = &rest[0];
                let old = self.flag(name);
                let Some(old) = old else {
                    return Ok(DebugCommandOutput::line(format!(
                        "flag '{name}' was not set"
                    )));
                };
                self.remove_flag(name);
                if name.to_ascii_lowercase().starts_with("f_attuned_") {
                    if let Some(school) = attuned_school_for_flag(name) {
                        self.revoke_attuned_school_from_spellbook(school);
                    }
                    self.sync_attuned_schools_from_flags("P");
                    self.refresh_action_sidebar();
                }
                Ok(DebugCommandOutput::line(format!(
                    "removed flag '{name}' (was {old})"
                )))
            }
            _ => Err(format!("unknown command 'flag {subcommand}' (type 'help')")),
        }
    }

    /// Remove one attuned school and its named spells from the stored player
    /// spellbook after an `f_ATTUNED_*` flag is removed.
    fn revoke_attuned_school_from_spellbook(&mut self, school: SpellSchool) {
        let spell_ids: Vec<i32> = self
            .actions
            .spells_for_school(school)
            .into_iter()
            .map(|record| record.id)
            .collect();
        let key = "p";
        let mut remove_entry = false;
        if let Some(book) = self.magic_books.get_mut(key) {
            book.attuned_schools.remove(&school);
            for id in spell_ids {
                book.learned_spells.remove(&id);
            }
            remove_entry = book.is_empty();
        }
        if remove_entry {
            self.magic_books.remove(key);
        }
        self.synced_attuned_flags = None;
    }

    fn cmd_flag_list(&self, args: &[String]) -> Result<DebugCommandOutput, String> {
        expect_arg_range(args, 0, 1, USAGE_FLAG_LIST)?;
        let prefix = args
            .first()
            .map(|value| value.to_ascii_lowercase())
            .unwrap_or_default();
        let flags: Vec<(String, i16)> = self
            .flags()
            .into_iter()
            .filter(|(name, _)| prefix.is_empty() || name.to_ascii_lowercase().starts_with(&prefix))
            .collect();
        if flags.is_empty() {
            return Ok(DebugCommandOutput::line(if prefix.is_empty() {
                "(no flags)".to_owned()
            } else {
                format!("no flags matching prefix '{}'", args[0])
            }));
        }
        let total = flags.len();
        let shown = total.min(DEBUG_MAX_FLAG_LIST);
        let mut lines = vec![format!("flags: {total} match(es), showing {shown}")];
        for (name, value) in flags.into_iter().take(shown) {
            lines.push(format!("{name}={value}"));
        }
        if total > shown {
            lines.push(format!("... {} more", total - shown));
        }
        Ok(DebugCommandOutput::lines(lines))
    }

    fn require_character_exists(&self, name: &str) -> Result<(), String> {
        if self.entities.find_character_by_name(name).is_some() {
            Ok(())
        } else {
            Err(format!("character '{name}' not found"))
        }
    }
}

// ----------------------------------------------------------------------
// Parsing and formatting helpers
// ----------------------------------------------------------------------

fn tokenize_debug_line(input: &str) -> Result<Vec<String>, String> {
    let mut tokens = Vec::new();
    let mut chars = input.chars().peekable();
    loop {
        while chars.peek().is_some_and(|ch| ch.is_whitespace()) {
            chars.next();
        }
        if chars.peek().is_none() {
            break;
        }
        let mut token = String::new();
        let mut started = false;
        let mut in_quotes = false;
        while let Some(&ch) = chars.peek() {
            if !in_quotes && ch.is_whitespace() {
                break;
            }
            chars.next();
            match ch {
                '"' => {
                    in_quotes = !in_quotes;
                    started = true;
                }
                '\\' if in_quotes => match chars.next() {
                    Some('"') => {
                        token.push('"');
                        started = true;
                    }
                    Some('\\') => {
                        token.push('\\');
                        started = true;
                    }
                    Some(other) => {
                        token.push('\\');
                        token.push(other);
                        started = true;
                    }
                    None => {
                        return Err("unterminated escape in quoted argument".to_owned());
                    }
                },
                other => {
                    token.push(other);
                    started = true;
                }
            }
        }
        if in_quotes {
            return Err("unterminated quoted argument".to_owned());
        }
        if started {
            tokens.push(token);
        }
    }
    Ok(tokens)
}

fn expect_arg_range(args: &[String], min: usize, max: usize, usage: &str) -> Result<(), String> {
    if args.len() < min || args.len() > max {
        Err(format!("usage: {usage}"))
    } else {
        Ok(())
    }
}

fn expect_no_args(args: &[String], usage: &str) -> Result<(), String> {
    if args.is_empty() {
        Ok(())
    } else {
        Err(format!("usage: {usage}"))
    }
}

fn parse_i64(token: &str, name: &str) -> Result<i64, String> {
    token
        .parse::<i64>()
        .map_err(|_| format!("invalid {name} '{token}'"))
}

fn parse_u64(token: &str, name: &str) -> Result<u64, String> {
    token
        .parse::<u64>()
        .map_err(|_| format!("invalid {name} '{token}'"))
}

fn parse_u32(token: &str, name: &str) -> Result<u32, String> {
    token
        .parse::<u32>()
        .map_err(|_| format!("invalid {name} '{token}'"))
}

fn parse_usize(token: &str, name: &str) -> Result<usize, String> {
    token
        .parse::<usize>()
        .map_err(|_| format!("invalid {name} '{token}'"))
}

fn parse_u16(token: &str, name: &str) -> Result<u16, String> {
    let value = parse_i64(token, name)?;
    if !(0..=i64::from(u16::MAX)).contains(&value) {
        return Err(format!("{name} must be between 0 and {}", u16::MAX));
    }
    Ok(value as u16)
}

fn parse_u8(token: &str, name: &str) -> Result<u8, String> {
    let value = parse_i64(token, name)?;
    if !(0..=i64::from(u8::MAX)).contains(&value) {
        return Err(format!("{name} must be between 0 and {}", u8::MAX));
    }
    Ok(value as u8)
}

fn parse_positive_usize(token: &str, name: &str, max: usize) -> Result<usize, String> {
    let value = parse_usize(token, name)?;
    if value == 0 || value > max {
        return Err(format!("{name} must be between 1 and {max}"));
    }
    Ok(value)
}

fn parse_tile_coordinate(token: &str, name: &str) -> Result<u16, String> {
    let value: f64 = token
        .parse()
        .map_err(|_| format!("invalid tile {name} '{token}'"))?;
    if !value.is_finite() || value < 0.0 {
        return Err(format!("invalid tile {name} '{token}'"));
    }
    let raw = (value * f64::from(WORLD_CELL_SIZE)).round();
    if !(0.0..=f64::from(u16::MAX)).contains(&raw) {
        return Err(format!("tile {name} '{token}' is outside world bounds"));
    }
    Ok(raw as u16)
}

fn parse_positive_seconds(token: &str) -> Result<f64, String> {
    let value: f64 = token
        .parse()
        .map_err(|_| format!("invalid seconds '{token}'"))?;
    if !value.is_finite() || value <= 0.0 || value > 1_000_000.0 {
        return Err(format!(
            "seconds must be a positive finite number (max 1000000), got '{token}'"
        ));
    }
    Ok(value)
}

fn parse_positive_strength(token: &str) -> Result<f32, String> {
    let value: f64 = token
        .parse()
        .map_err(|_| format!("invalid strength '{token}'"))?;
    if !value.is_finite() || value <= 0.0 || value > f64::from(f32::MAX) {
        return Err(format!(
            "strength must be a positive finite number, got '{token}'"
        ));
    }
    Ok(value as f32)
}

fn seconds_to_ms(seconds: f64) -> u64 {
    let millis = (seconds * 1000.0).round();
    if !millis.is_finite() || millis <= 1.0 {
        1
    } else if millis >= u64::MAX as f64 {
        u64::MAX
    } else {
        millis as u64
    }
}

fn attuned_school_for_flag(flag_name: &str) -> Option<SpellSchool> {
    SpellSchool::ALL.into_iter().find(|school| {
        school.attuned_flag().eq_ignore_ascii_case(flag_name)
            || (matches!(school, SpellSchool::Fears)
                && flag_name.eq_ignore_ascii_case("f_ATTUNED_FEARS"))
    })
}

fn valid_character_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
}

fn spawn_candidate_positions(origin: WorldPosition, facing: f32) -> Vec<(i32, i32)> {
    let step = WORLD_CELL_SIZE as f32;
    let mut candidates = Vec::new();
    let forward_x = (facing.cos() * step).round() as i32;
    let forward_y = (facing.sin() * step).round() as i32;
    candidates.push((
        i32::from(origin.x).saturating_add(forward_x),
        i32::from(origin.y).saturating_add(forward_y),
    ));
    let directions = [
        (1, 0),
        (1, 1),
        (0, 1),
        (-1, 1),
        (-1, 0),
        (-1, -1),
        (0, -1),
        (1, -1),
    ];
    let tau = std::f32::consts::TAU;
    let mut ordered: Vec<(f32, i32, i32)> = directions
        .into_iter()
        .map(|(dx, dy)| {
            let angle = (dy as f32).atan2(dx as f32);
            let mut diff = (angle - facing) % tau;
            if diff > tau / 2.0 {
                diff -= tau;
            } else if diff < -tau / 2.0 {
                diff += tau;
            }
            (diff.abs(), dx, dy)
        })
        .collect();
    ordered.sort_by(|left, right| {
        left.0
            .total_cmp(&right.0)
            .then_with(|| (left.1, left.2).cmp(&(right.1, right.2)))
    });
    for (_, dx, dy) in ordered {
        candidates.push((
            i32::from(origin.x).saturating_add(dx * WORLD_CELL_SIZE),
            i32::from(origin.y).saturating_add(dy * WORLD_CELL_SIZE),
        ));
    }
    candidates
}

fn parse_school(token: &str) -> Result<SpellSchool, String> {
    SpellSchool::from_label(token).ok_or_else(|| {
        let labels: Vec<&str> = SpellSchool::ALL
            .iter()
            .map(|school| school.label())
            .collect();
        format!(
            "unknown spell school '{token}' (expected one of: {})",
            labels.join(", ")
        )
    })
}

fn fmt_float(value: f64, decimals: usize) -> String {
    if value.is_finite() {
        format!("{value:.decimals$}")
    } else {
        format!("{value}")
    }
}

fn format_pending_wait(wait: Option<&PendingWaitSnapshot>) -> String {
    match wait {
        None => "-".to_owned(),
        Some(PendingWaitSnapshot::Speech) => "speech".to_owned(),
        Some(PendingWaitSnapshot::Choice) => "choice".to_owned(),
        Some(PendingWaitSnapshot::Character {
            char_id,
            timeout_ticks,
        }) => match timeout_ticks {
            Some(ticks) => format!("character:{char_id} ({ticks})"),
            None => format!("character:{char_id}"),
        },
        Some(PendingWaitSnapshot::Ticks { remaining }) => format!("ticks:{remaining}"),
        Some(PendingWaitSnapshot::Clock { deadline_ms }) => format!("clock:{deadline_ms}"),
        Some(PendingWaitSnapshot::Fade) => "fade".to_owned(),
        Some(PendingWaitSnapshot::Camera) => "camera".to_owned(),
        Some(PendingWaitSnapshot::DoorStill { door }) => format!("door:{door}"),
    }
}

fn format_session_event(event: &SessionEvent) -> String {
    match event {
        SessionEvent::Entity(message) => format!("entity {message:?}"),
        SessionEvent::Message { text, duration } => match duration {
            Some(duration) => format!("message \"{text}\" duration={duration}"),
            None => format!("message \"{text}\""),
        },
        SessionEvent::ScriptCommand { command, args } => {
            format!("script-command {command} [{}]", args.join(" "))
        }
        SessionEvent::DialogueWarning(message) => format!("dialogue-warning {message}"),
        SessionEvent::DoorTransition { name, state, .. } => {
            format!("door {name} -> {state:?}")
        }
        SessionEvent::InventoryCommand { command, summary } => {
            format!("inventory {command} {summary}")
        }
        SessionEvent::Combat(event) => format!("combat {event:?}"),
        SessionEvent::ItemEffect(event) => format!("item-effect {event:?}"),
        SessionEvent::Warning(message) => format!("warning {message}"),
    }
}

fn format_expr(expr: &Expr) -> String {
    match expr {
        Expr::Or(left, right) => format!("({} || {})", format_expr(left), format_expr(right)),
        Expr::And(left, right) => format!("({} && {})", format_expr(left), format_expr(right)),
        Expr::Not(inner) => format!("!{}", format_expr(inner)),
        Expr::Compare { left, op, right } => {
            let operator = match op {
                CompareOp::Eq => "=",
                CompareOp::Lt => "<",
                CompareOp::Gt => ">",
            };
            format!("{left} {operator} {right}")
        }
        Expr::Atom(word) => word.clone(),
    }
}

fn outcome_summary(outcome: &WorldInteractionOutcome) -> String {
    match outcome {
        WorldInteractionOutcome::Failed { message } => message.clone(),
        other => format!("{other:?}"),
    }
}

fn describe_item(pool: &ItemPool, db: &ItemDatabase, item: ItemId) -> String {
    match pool.get_active(item) {
        Ok(instance) => {
            let object_id = db
                .get(instance.def_ref)
                .map(|def| def.id.as_str())
                .unwrap_or("?");
            format!(
                "item_id={} object_id={} name={} count={} charges={} durability={}",
                item.index(),
                object_id,
                instance.name,
                instance.stack_count,
                instance.charges,
                instance.durability
            )
        }
        Err(_) => format!("item_id={} (inactive)", item.index()),
    }
}

fn collect_inventory_items<F>(inventory: &Inventory, pool: &ItemPool, prefix: &str, emit: &mut F)
where
    F: FnMut(String, ItemId),
{
    for (slot, item) in inventory.slots().iter().enumerate() {
        let Some(item) = item else {
            continue;
        };
        let slug = format!("{prefix}[{slot}]");
        emit(slug.clone(), *item);
        if let Ok(instance) = pool.get_active(*item) {
            if instance.children.capacity() > 0 || !instance.children.is_empty() {
                collect_inventory_items(
                    &instance.children,
                    pool,
                    &format!("{slug}.children"),
                    emit,
                );
            }
        }
    }
}

fn collect_matching_items(
    inventory: &Inventory,
    pool: &ItemPool,
    def_ref: DefRef,
    out: &mut Vec<ItemId>,
) {
    for item in inventory.slots().iter().flatten() {
        let Ok(instance) = pool.get_active(*item) else {
            continue;
        };
        if instance.def_ref == def_ref {
            out.push(*item);
        }
        if instance.children.capacity() > 0 || !instance.children.is_empty() {
            collect_matching_items(&instance.children, pool, def_ref, out);
        }
    }
}

fn remove_item_from_inventory(
    inventory: &mut Inventory,
    pool: &mut ItemPool,
    target: ItemId,
) -> bool {
    if let Some(slot) = inventory.slot_of(target) {
        let _ = inventory.remove_at(pool, slot);
        return true;
    }
    let slot_count = inventory.slots().len();
    for slot in 0..slot_count {
        let Some(container_id) = inventory.slot(slot).ok().flatten() else {
            continue;
        };
        let has_children = pool
            .get_active(container_id)
            .map(|instance| instance.children.capacity() > 0 || !instance.children.is_empty())
            .unwrap_or(false);
        if !has_children {
            continue;
        }
        let mut children = match pool.get_mut(container_id) {
            Ok(instance) => std::mem::replace(&mut instance.children, Inventory::new(0)),
            Err(_) => continue,
        };
        let found = remove_item_from_inventory(&mut children, pool, target);
        if let Ok(instance) = pool.get_mut(container_id) {
            instance.children = children;
        }
        if found {
            return true;
        }
    }
    false
}

fn collect_debug_referenced_item_ids(session: &GameSession, out: &mut BTreeSet<ItemId>) {
    for entry in &session.inventory.characters {
        collect_debug_inventory_refs(&entry.inventory.backpack, &session.items, out);
        let equipment = &entry.inventory.equipment;
        for id in equipment
            .held
            .into_iter()
            .chain(equipment.equipped_mirror)
            .chain(equipment.left_hand)
            .chain(equipment.slots.iter().flatten().copied())
        {
            out.insert(id);
        }
    }
    for (_, instance) in session.items.iter_active() {
        collect_debug_inventory_refs(&instance.children, &session.items, out);
    }
}

fn collect_debug_inventory_refs(
    inventory: &Inventory,
    pool: &ItemPool,
    out: &mut BTreeSet<ItemId>,
) {
    for id in inventory.slots().iter().flatten().copied() {
        if out.insert(id) {
            if let Ok(instance) = pool.get_active(id) {
                collect_debug_inventory_refs(&instance.children, pool, out);
            }
        }
    }
}

fn equipment_has_reference(equipment: &crate::inventory::Equipment, item: ItemId) -> bool {
    equipment.held == Some(item)
        || equipment.equipped_mirror == Some(item)
        || equipment.left_hand == Some(item)
        || equipment.slots.iter().any(|slot| *slot == Some(item))
}
