//! Ignored original-data all-map VIG polling audit for ticket #81.
//!
//! Run with:
//!   $env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'
//!   cargo test --locked --features real-data --test research_audit vig_polling_audit -- --ignored --nocapture
//!
//! Each of the 58 maps gets a fresh `GameSession` with seed 17 and the default
//! `poll_vigs: true` setting. Because only eriv SETUP runs `InitialSetup` on a
//! normal new game, each fresh session runs that same global setup body once
//! before loading its map, then records and clears setup errors, and then runs
//! a fixed deterministic budget of `TICK_BUDGET` ticks. During the budget,
//! speech is skipped and active menus pick declared choice 0 with a row-0
//! fallback; cutscenes and character controls are never force-completed.
//! Per-map registered VIGs are grouped by primary no-trigger reason category:
//! `FALSE` literal, `MSG-*` message trigger, timer atom, then other condition.
//!
//! Budget rationale: session ticks are 100 ms each. `ONEMIN` needs 600 ticks,
//! and the longest explicit scripted `Wait 12500` needs about 188 ticks
//! (`12500 * 1.5 ms / 100 ms`), so 700 ticks covers both with a 100-tick margin.
//!
//! Failure policy: zero panics, zero load/bootstrap/setup errors, zero
//! untriaged failures, and exact match against the scoped triage baseline in
//! [`TRIAGED_BASELINE`]. Every failure is enumerated with its map, category,
//! details, and reason before assertions run. An unexpected failure or a
//! missing baseline entry fails the test with details.

use std::any::Any;
use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use opensoulbringer::script::parser::{BlockKind, CompareOp, Expr};
use opensoulbringer::session::{
    GameSession, LoadedScript, PendingWaitSnapshot, ScriptErrorRecord, SessionConfig,
};

/// Deterministic ticks per map. See the module comment for the budget rationale.
const TICK_BUDGET: usize = 700;

#[derive(Debug)]
struct FailureRecord {
    map: String,
    category: &'static str,
    signature: String,
    detail: String,
    count: usize,
}

#[derive(Debug)]
struct TriagedBaselineEntry {
    map: &'static str,
    category: &'static str,
    signature: &'static str,
    expected_count: usize,
    reason: &'static str,
}

/// Exact triaged failures for #81. Each entry matches one map, failure
/// category, structured signature, and occurrence count. Any new failure,
/// changed count, or missing entry fails the audit.
const TRIAGED_BASELINE: &[TriagedBaselineEntry] = &[
    TriagedBaselineEntry {
        map: "diamond",
        category: "timeout",
        signature: "timeout: pending_job=Some(\"diamond.s\") pending_block=Some(\"watchtheopening\") pending_wait=Some(Clock { deadline_ms: 70075 })",
        expected_count: 1,
        reason: "triaged script/player-movement dependency: WatchTheOpening waits for CARTINAREA-6-idol_door; cart 6 moves only when the player enters cart6e/cart6w through cart-logic, and the deterministic audit never moves the player",
    },
    TriagedBaselineEntry {
        map: "stemple",
        category: "tick_script_error",
        signature: "tick script error: stemple.s:286 [tele4] Some(\"postmsg\") dialogue error: message queue is full (capacity 16)",
        expected_count: 7,
        reason: "triaged unimplemented message-driven teleport dependency: VIG Tele4 INAREA-P-Tele4 re-fires while the player stays inside Tele4 and posts t_ST_BOTTOM_OUT; the message queue capacity is 16 and t_ messages remain queued because message-driven teleports are not implemented",
    },
    TriagedBaselineEntry {
        map: "stemple",
        category: "timeout",
        signature: "timeout: pending_job=Some(\"stemple.s\") pending_block=Some(\"tele4\") pending_wait=Some(Clock { deadline_ms: 72100 })",
        expected_count: 1,
        reason: "triaged unimplemented message-driven teleport/re-fire dependency: VIG Tele4 loops on Wait while the player stays inside Tele4; the engine does not consume t_ message-driven teleports",
    },
];

#[derive(Debug, Clone, Copy, Default)]
struct VigCategories {
    false_literal: usize,
    message_trigger: usize,
    timer_trigger: usize,
    condition_other: usize,
}

impl VigCategories {
    fn add(&mut self, category: &str) {
        match category {
            "false" => self.false_literal += 1,
            "message" => self.message_trigger += 1,
            "timer" => self.timer_trigger += 1,
            _ => self.condition_other += 1,
        }
    }
}

#[derive(Debug, Clone)]
struct RegisteredVig {
    category: &'static str,
    condition: String,
}

#[derive(Debug, Default)]
struct RegisteredVigSummary {
    count: usize,
    definitions: usize,
    categories: VigCategories,
    by_name: BTreeMap<String, RegisteredVig>,
}

#[derive(Debug, Clone)]
struct SkippedVigSample {
    map: String,
    category: &'static str,
    condition: String,
}

#[derive(Debug)]
struct TimeoutInfo {
    tick_count: u64,
    ticks_run: usize,
    pending_job: Option<String>,
    pending_block: Option<String>,
    pending_wait: Option<PendingWaitSnapshot>,
}

#[derive(Debug, Default)]
struct MapAudit {
    map: String,
    load_error: Option<String>,
    bootstrap_errors: Vec<String>,
    setup_errors: Vec<ScriptErrorRecord>,
    tick_errors: Vec<ScriptErrorRecord>,
    panic: Option<String>,
    timeout: Option<TimeoutInfo>,
    registered_vigs: usize,
    vig_definitions: usize,
    vig_categories: VigCategories,
    registered_vig_info: BTreeMap<String, RegisteredVig>,
    triggered_vigs: BTreeMap<String, u64>,
    loaded_script_count: usize,
    map_script_loaded: bool,
    expected_ticks_run: usize,
    coverage_errors: Vec<String>,
    ticks_run: usize,
    speech_skips: usize,
    menus_seen: usize,
    choice_fallbacks: usize,
    choice_errors: Vec<String>,
}

impl MapAudit {
    fn status(&self) -> &'static str {
        if self.panic.is_some() {
            "PANIC"
        } else if self.load_error.is_some() {
            "LOAD_ERROR"
        } else if !self.bootstrap_errors.is_empty()
            || !self.setup_errors.is_empty()
            || !self.tick_errors.is_empty()
        {
            "SCRIPT_ERROR"
        } else if !self.coverage_errors.is_empty() {
            "COVERAGE_ERROR"
        } else if self.timeout.is_some() {
            "TIMEOUT"
        } else if !self.choice_errors.is_empty() {
            "CHOICE_ERROR"
        } else {
            "OK"
        }
    }

    fn has_failure(&self) -> bool {
        self.panic.is_some()
            || self.load_error.is_some()
            || !self.bootstrap_errors.is_empty()
            || !self.setup_errors.is_empty()
            || !self.tick_errors.is_empty()
            || !self.coverage_errors.is_empty()
            || self.timeout.is_some()
            || !self.choice_errors.is_empty()
    }
}

fn game_root() -> PathBuf {
    std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            panic!("set SOULBRINGER_GAME_DIR to the original game root before running this test")
        })
}

fn panic_payload_to_string(payload: Box<dyn Any + Send>) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_owned()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "<non-string panic payload>".to_owned()
    }
}

fn collect_expr_atoms(expr: &Expr, atoms: &mut Vec<String>) {
    match expr {
        Expr::Or(left, right) | Expr::And(left, right) => {
            collect_expr_atoms(left, atoms);
            collect_expr_atoms(right, atoms);
        }
        Expr::Not(inner) => collect_expr_atoms(inner, atoms),
        Expr::Compare { left, .. } => atoms.push(left.clone()),
        Expr::Atom(atom) => atoms.push(atom.clone()),
    }
}

fn format_expr(expr: &Expr) -> String {
    match expr {
        Expr::Or(left, right) => format!("({} || {})", format_expr(left), format_expr(right)),
        Expr::And(left, right) => format!("({} && {})", format_expr(left), format_expr(right)),
        Expr::Not(inner) => format!("!{}", format_expr(inner)),
        Expr::Compare { left, op, right } => {
            let op = match op {
                CompareOp::Eq => "=",
                CompareOp::Lt => "<",
                CompareOp::Gt => ">",
            };
            format!("{left} {op} {right}")
        }
        Expr::Atom(atom) => atom.clone(),
    }
}

/// Primary reason category for a VIG condition that did not trigger.
///
/// Categories use precedence `FALSE` literal, message trigger (`MSG-*`),
/// timer trigger (`ONESEC`/`ONEMIN`/...), then any other flag/predicate
/// condition. Registered VIGs are grouped by this primary category.
fn condition_category(condition: &Expr) -> &'static str {
    if let Expr::Atom(atom) = condition {
        if atom.eq_ignore_ascii_case("false") {
            return "false";
        }
    }
    let mut atoms = Vec::new();
    collect_expr_atoms(condition, &mut atoms);
    if atoms
        .iter()
        .any(|atom| atom.to_ascii_lowercase().starts_with("msg-"))
    {
        return "message";
    }
    if atoms.iter().any(|atom| {
        matches!(
            atom.to_ascii_lowercase().as_str(),
            "tenthsec" | "halfsec" | "onesec" | "fivesec" | "tensec" | "onemin"
        )
    }) {
        return "timer";
    }
    "other"
}

fn registered_vig_categories(session: &GameSession) -> RegisteredVigSummary {
    let snapshot = session.game_snapshot();
    let loaded_files: BTreeSet<String> = snapshot
        .scripts
        .loaded_script_files
        .iter()
        .map(|file| file.to_ascii_lowercase())
        .collect();
    let active_level = snapshot
        .map
        .as_ref()
        .map(|map| map.level.to_ascii_lowercase())
        .unwrap_or_default();
    let mut ordered: Vec<&LoadedScript> = session
        .scripts()
        .iter()
        .filter(|loaded| loaded_files.contains(&loaded.file_name.to_ascii_lowercase()))
        .collect();
    ordered.sort_by_key(|loaded| {
        let stem = Path::new(&loaded.file_name)
            .file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !active_level.is_empty() && stem == active_level {
            1u8
        } else {
            0u8
        }
    });

    let mut by_name: BTreeMap<String, RegisteredVig> = BTreeMap::new();
    let mut definitions = 0usize;
    for loaded in ordered {
        for block in &loaded.script.blocks {
            if let BlockKind::Vig {
                name, condition, ..
            } = &block.kind
            {
                definitions += 1;
                by_name.insert(
                    name.to_ascii_lowercase(),
                    RegisteredVig {
                        category: condition_category(condition),
                        condition: format_expr(condition),
                    },
                );
            }
        }
    }

    let mut categories = VigCategories::default();
    for vig in by_name.values() {
        categories.add(vig.category);
    }
    RegisteredVigSummary {
        count: by_name.len(),
        definitions,
        categories,
        by_name,
    }
}

fn run_map_audit(root: &Path, map: &str, audit: &mut MapAudit) {
    let mut session = match GameSession::new(SessionConfig::new(root).with_seed(17)) {
        Ok(session) => session,
        Err(error) => {
            audit.load_error = Some(format!("session creation failed: {error}"));
            return;
        }
    };

    // Global helper SETUP errors happen during session creation, before the
    // map load. Keep recorded copies in audit.setup_errors before clearing the
    // session log so later phases cannot mask them.
    audit
        .setup_errors
        .extend(session.script_errors().iter().cloned());
    session.clear_script_errors();

    // Only eriv SETUP runs InitialSetup during normal play, and the fresh
    // per-map session has not loaded eriv. Run the same InitialSetup body once
    // so character definitions and global typed state exist before this map's
    // SETUP executes.
    match session.run_vig_now("InitialSetup") {
        Ok(true) => {}
        Ok(false) => audit
            .bootstrap_errors
            .push("InitialSetup VIG is not registered".to_owned()),
        Err(error) => audit
            .bootstrap_errors
            .push(format!("InitialSetup failed: {error}")),
    }
    for error in session.script_errors() {
        audit.bootstrap_errors.push(format!(
            "{}:{} [{}] {:?} {}",
            error.script, error.line, error.block, error.command, error.message
        ));
    }
    // Verify InitialSetup completed before ticks start. Its recorded error
    // copies remain in audit.bootstrap_errors and audit.setup_errors.
    let bootstrap_snapshot = session.game_snapshot();
    if bootstrap_snapshot.scripts.pending_job.is_some()
        || bootstrap_snapshot.scripts.pending_wait.is_some()
    {
        audit.bootstrap_errors.push(format!(
            "InitialSetup did not complete before ticks: pending_job={:?} pending_wait={:?}",
            bootstrap_snapshot.scripts.pending_job, bootstrap_snapshot.scripts.pending_wait
        ));
    }
    session.clear_script_errors();

    if let Err(error) = session.load_map(map) {
        audit.load_error = Some(error.to_string());
        audit
            .setup_errors
            .extend(session.script_errors().iter().cloned());
        return;
    }

    // Level SETUP and map-entry hook errors. Record them separately, then
    // clear so tick-time polling errors are isolated below.
    audit
        .setup_errors
        .extend(session.script_errors().iter().cloned());
    session.clear_script_errors();

    let loaded_snapshot = session.game_snapshot();
    let loaded_files = &loaded_snapshot.scripts.loaded_script_files;
    audit.loaded_script_count = loaded_files.len();
    audit.map_script_loaded = loaded_files.iter().any(|file| {
        Path::new(file)
            .file_stem()
            .and_then(|value| value.to_str())
            .is_some_and(|stem| stem.eq_ignore_ascii_case(map))
    });
    if audit.loaded_script_count == 0 {
        audit
            .coverage_errors
            .push("loaded script count is 0".to_owned());
    }
    if !audit.map_script_loaded {
        audit
            .coverage_errors
            .push(format!("map script for {map} is not loaded"));
    }

    let registered = registered_vig_categories(&session);
    audit.registered_vigs = registered.count;
    audit.vig_definitions = registered.definitions;
    audit.vig_categories = registered.categories;
    audit.registered_vig_info = registered.by_name;
    if audit.registered_vigs == 0 {
        audit
            .coverage_errors
            .push("registered VIG count is 0".to_owned());
    }
    if audit.vig_definitions == 0 {
        audit
            .coverage_errors
            .push("VIG definition count is 0".to_owned());
    }
    audit.expected_ticks_run = TICK_BUDGET;

    for _ in 0..TICK_BUDGET {
        if session.dialogue().is_speaking() && session.skip_speech() {
            audit.speech_skips += 1;
        }
        if session.dialogue().menu_active() {
            audit.menus_seen += 1;
            if let Err(declare_error) = session.choose_declared(0) {
                audit.choice_fallbacks += 1;
                if let Err(row_error) = session.choose_row(0) {
                    if audit.choice_errors.len() < 8 {
                        audit.choice_errors.push(format!(
                            "tick {}: choose_declared(0) failed: {declare_error}; choose_row(0) failed: {row_error}",
                            session.tick_count() + 1
                        ));
                    }
                }
            }
        }
        session.tick();
        audit.ticks_run += 1;
    }

    let snapshot = session.game_snapshot();
    audit.tick_errors = snapshot.scripts.errors.clone();
    audit.triggered_vigs = session.vig_trigger_counts().clone();
    let pending_job = snapshot.scripts.pending_job.clone();
    let pending_block = snapshot.scripts.pending_block.clone();
    let pending_wait = snapshot.scripts.pending_wait.clone();
    if pending_job.is_some() || pending_block.is_some() || pending_wait.is_some() {
        audit.timeout = Some(TimeoutInfo {
            tick_count: snapshot.tick,
            ticks_run: audit.ticks_run,
            pending_job,
            pending_block,
            pending_wait,
        });
    }
}

fn audit_map(root: &Path, map: &str) -> MapAudit {
    let mut audit = MapAudit {
        map: map.to_owned(),
        ..MapAudit::default()
    };
    let mut audit = match catch_unwind(AssertUnwindSafe(|| {
        run_map_audit(root, map, &mut audit);
    })) {
        Ok(()) => audit,
        Err(payload) => {
            audit.panic = Some(panic_payload_to_string(payload));
            audit
        }
    };
    if audit.panic.is_none() && audit.ticks_run != audit.expected_ticks_run {
        audit.coverage_errors.push(format!(
            "ticks_run={} expected_ticks_run={}",
            audit.ticks_run, audit.expected_ticks_run
        ));
    }
    audit
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_all_maps_vig_polling_audit() {
    let root = game_root();
    let maps: Vec<String> = {
        let session =
            GameSession::new(SessionConfig::new(&root).with_seed(17)).expect("audit session");
        let maps: Vec<String> = session
            .maps()
            .entries()
            .iter()
            .map(|entry| entry.level.clone())
            .collect();
        assert_eq!(maps.len(), 58, "expected 58 rows in data/maps.dat");
        maps
    };

    let mut audits = Vec::with_capacity(maps.len());
    for map in &maps {
        let audit = audit_map(&root, map);
        print_map_line(&audit);
        audits.push(audit);
    }

    let mut failures = Vec::new();
    let mut panics = 0usize;
    let mut load_errors = 0usize;
    let mut bootstrap_error_count = 0usize;
    let mut setup_error_count = 0usize;
    let mut tick_error_count = 0usize;
    let mut timeouts = 0usize;
    let mut choice_error_count = 0usize;
    let mut coverage_error_count = 0usize;
    let mut total_registered = 0usize;
    let mut total_definitions = 0usize;
    let mut total_categories = VigCategories::default();
    let mut registered_category_by_name: BTreeMap<String, &'static str> = BTreeMap::new();
    let mut triggered_names: BTreeSet<String> = BTreeSet::new();
    let mut skipped_category_by_name: BTreeMap<String, &'static str> = BTreeMap::new();
    let mut skipped_samples: BTreeMap<String, SkippedVigSample> = BTreeMap::new();
    let mut total_triggered_occurrences: u64 = 0;
    let mut maps_with_triggered = 0usize;

    for audit in &audits {
        total_registered += audit.registered_vigs;
        total_definitions += audit.vig_definitions;
        total_categories.false_literal += audit.vig_categories.false_literal;
        total_categories.message_trigger += audit.vig_categories.message_trigger;
        total_categories.timer_trigger += audit.vig_categories.timer_trigger;
        total_categories.condition_other += audit.vig_categories.condition_other;

        for (name, info) in &audit.registered_vig_info {
            registered_category_by_name
                .entry(name.clone())
                .or_insert(info.category);
            if !audit.triggered_vigs.contains_key(name) {
                skipped_category_by_name
                    .entry(name.clone())
                    .or_insert(info.category);
                skipped_samples
                    .entry(name.clone())
                    .or_insert_with(|| SkippedVigSample {
                        map: audit.map.clone(),
                        category: info.category,
                        condition: info.condition.clone(),
                    });
            }
        }
        for (name, count) in &audit.triggered_vigs {
            triggered_names.insert(name.clone());
            total_triggered_occurrences = total_triggered_occurrences.saturating_add(*count);
        }
        if !audit.triggered_vigs.is_empty() {
            maps_with_triggered += 1;
        }

        if let Some(payload) = &audit.panic {
            panics += 1;
            let detail = format!("panic: {payload}");
            failures.push(FailureRecord {
                map: audit.map.clone(),
                category: "panic",
                signature: detail.clone(),
                detail,
                count: 1,
            });
        }
        if let Some(error) = &audit.load_error {
            load_errors += 1;
            let detail = format!("load error: {error}");
            failures.push(FailureRecord {
                map: audit.map.clone(),
                category: "load_error",
                signature: detail.clone(),
                detail,
                count: 1,
            });
        }
        for error in &audit.bootstrap_errors {
            bootstrap_error_count += 1;
            let detail = format!("bootstrap error: {error}");
            failures.push(FailureRecord {
                map: audit.map.clone(),
                category: "bootstrap_error",
                signature: detail.clone(),
                detail,
                count: 1,
            });
        }
        for (details, count) in aggregate_errors(&audit.setup_errors) {
            setup_error_count += count;
            let occurrences = if count > 1 {
                format!(" (x{count})")
            } else {
                String::new()
            };
            failures.push(FailureRecord {
                map: audit.map.clone(),
                category: "setup_script_error",
                signature: format!("setup script error: {details}"),
                detail: format!("setup script error{occurrences}: {details}"),
                count,
            });
        }
        for (details, count) in aggregate_errors(&audit.tick_errors) {
            tick_error_count += count;
            let occurrences = if count > 1 {
                format!(" (x{count})")
            } else {
                String::new()
            };
            failures.push(FailureRecord {
                map: audit.map.clone(),
                category: "tick_script_error",
                signature: format!("tick script error: {details}"),
                detail: format!("tick script error{occurrences}: {details}"),
                count,
            });
        }
        if let Some(timeout) = &audit.timeout {
            timeouts += 1;
            failures.push(FailureRecord {
                map: audit.map.clone(),
                category: "timeout",
                signature: format!(
                    "timeout: pending_job={:?} pending_block={:?} pending_wait={:?}",
                    timeout.pending_job, timeout.pending_block, timeout.pending_wait
                ),
                detail: format!(
                    "timeout after {}/{} ticks (tick={}): pending_job={:?} pending_block={:?} pending_wait={:?}",
                    timeout.ticks_run,
                    TICK_BUDGET,
                    timeout.tick_count,
                    timeout.pending_job,
                    timeout.pending_block,
                    timeout.pending_wait
                ),
                count: 1,
            });
        }
        for error in &audit.choice_errors {
            choice_error_count += 1;
            let detail = format!("choice input error: {error}");
            failures.push(FailureRecord {
                map: audit.map.clone(),
                category: "choice_error",
                signature: detail.clone(),
                detail,
                count: 1,
            });
        }
        for error in &audit.coverage_errors {
            coverage_error_count += 1;
            let detail = format!("coverage error: {error}");
            failures.push(FailureRecord {
                map: audit.map.clone(),
                category: "coverage_error",
                signature: detail.clone(),
                detail,
                count: 1,
            });
        }
    }

    let mut skipped_categories = VigCategories::default();
    for category in skipped_category_by_name.values() {
        skipped_categories.add(category);
    }
    let never_triggered_names: BTreeSet<String> = registered_category_by_name
        .keys()
        .filter(|name| !triggered_names.contains(name.as_str()))
        .cloned()
        .collect();
    let mut never_triggered_categories = VigCategories::default();
    for name in &never_triggered_names {
        if let Some(category) = registered_category_by_name.get(name) {
            never_triggered_categories.add(category);
        }
    }
    let skipped_also_triggered = skipped_category_by_name
        .keys()
        .filter(|name| triggered_names.contains(name.as_str()))
        .count();

    let mut baseline_matched = vec![false; TRIAGED_BASELINE.len()];
    let mut triaged: Vec<(&FailureRecord, &TriagedBaselineEntry)> = Vec::new();
    let mut untriaged: Vec<(&FailureRecord, Option<String>)> = Vec::new();
    for record in &failures {
        let matching = TRIAGED_BASELINE.iter().enumerate().find(|(_, entry)| {
            entry.map == record.map.as_str()
                && entry.category == record.category
                && entry.signature == record.signature.as_str()
        });
        let mut triaged_entry = None;
        let mut note = None;
        if let Some((index, entry)) = matching {
            if record.count == entry.expected_count && !baseline_matched[index] {
                baseline_matched[index] = true;
                triaged_entry = Some(entry);
            } else if record.count != entry.expected_count {
                note = Some(format!(
                    "triaged baseline expected count {} but found {}",
                    entry.expected_count, record.count
                ));
            } else {
                note = Some("duplicate match for a triaged baseline entry".to_owned());
            }
        }
        if let Some(entry) = triaged_entry {
            triaged.push((record, entry));
        } else {
            untriaged.push((record, note));
        }
    }
    let missing_baseline: Vec<&TriagedBaselineEntry> = TRIAGED_BASELINE
        .iter()
        .enumerate()
        .filter(|(index, _)| !baseline_matched[*index])
        .map(|(_, entry)| entry)
        .collect();

    let ok_maps = audits.iter().filter(|audit| !audit.has_failure()).count();
    let failed_maps = audits.iter().filter(|audit| audit.has_failure()).count();
    let untriaged_maps: BTreeSet<&str> = untriaged
        .iter()
        .map(|(record, _)| record.map.as_str())
        .collect();
    let triaged_maps: BTreeSet<&str> = triaged
        .iter()
        .map(|(record, _)| record.map.as_str())
        .filter(|map| !untriaged_maps.contains(map))
        .collect();
    let triaged_occurrences: usize = triaged.iter().map(|(record, _)| record.count).sum();
    let untriaged_occurrences: usize = untriaged.iter().map(|(record, _)| record.count).sum();

    eprintln!("ENUMERATED FAILURES ({}):", failures.len());
    for (record, entry) in &triaged {
        eprintln!(
            "  TRIAGED FAILURE {}: {} [count={} expected={}; reason: {}]",
            record.map, record.detail, record.count, entry.expected_count, entry.reason
        );
    }
    for (record, note) in &untriaged {
        if let Some(note) = note {
            eprintln!(
                "  UNTRIAGED FAILURE {}: {} [{note}]",
                record.map, record.detail
            );
        } else {
            eprintln!("  UNTRIAGED FAILURE {}: {}", record.map, record.detail);
        }
    }
    if !missing_baseline.is_empty() {
        eprintln!(
            "MISSING TRIAGED BASELINE FAILURES ({}):",
            missing_baseline.len()
        );
        for entry in &missing_baseline {
            eprintln!(
                "  MISSING TRIAGED FAILURE {}: category={} signature={} expected_count={} reason={}",
                entry.map, entry.category, entry.signature, entry.expected_count, entry.reason
            );
        }
    }
    eprintln!(
        "VIG TRIGGER COVERAGE SUMMARY: registered_distinct_names={} triggered_distinct_names={} skipped_distinct_names={} skipped_also_triggered_names={skipped_also_triggered} never_triggered_distinct_names={} total_triggered_occurrences={total_triggered_occurrences} maps_with_triggered={maps_with_triggered} skipped_category_totals(FALSE={},msg={},timer={},other={}) never_triggered_category_totals(FALSE={},msg={},timer={},other={})",
        registered_category_by_name.len(),
        triggered_names.len(),
        skipped_category_by_name.len(),
        never_triggered_names.len(),
        skipped_categories.false_literal,
        skipped_categories.message_trigger,
        skipped_categories.timer_trigger,
        skipped_categories.condition_other,
        never_triggered_categories.false_literal,
        never_triggered_categories.message_trigger,
        never_triggered_categories.timer_trigger,
        never_triggered_categories.condition_other,
    );
    const MAX_SKIPPED_VIG_SAMPLES: usize = 20;
    let sample_count = skipped_samples.len().min(MAX_SKIPPED_VIG_SAMPLES);
    eprintln!(
        "SKIPPED VIG SAMPLE ({sample_count} of {} distinct skipped names; first map where skipped):",
        skipped_samples.len()
    );
    for (name, sample) in skipped_samples.iter().take(MAX_SKIPPED_VIG_SAMPLES) {
        eprintln!(
            "  SKIPPED VIG {name}: map={} category={} condition={}",
            sample.map, sample.category, sample.condition
        );
    }
    eprintln!(
        "ALL-MAP VIG POLLING SUMMARY: maps={} ok_maps={ok_maps} triaged_maps={} untriaged_maps={} failed_maps={failed_maps} panics={panics} load_errors={load_errors} bootstrap_errors={bootstrap_error_count} setup_errors={setup_error_count} tick_errors={tick_error_count} coverage_errors={coverage_error_count} timeouts={timeouts} choice_errors={choice_error_count} triaged_failure_records={} triaged_occurrences={triaged_occurrences} untriaged_failure_records={} untriaged_occurrences={untriaged_occurrences} baseline_entries={} baseline_unmatched={} tick_budget={TICK_BUDGET} registered_vigs_total={total_registered} vig_definitions_total={total_definitions} vig_category_totals(FALSE={},msg={},timer={},other={})",
        audits.len(),
        triaged_maps.len(),
        untriaged_maps.len(),
        triaged.len(),
        untriaged.len(),
        TRIAGED_BASELINE.len(),
        missing_baseline.len(),
        total_categories.false_literal,
        total_categories.message_trigger,
        total_categories.timer_trigger,
        total_categories.condition_other,
    );

    let untriaged_details: Vec<String> = untriaged
        .iter()
        .map(|(record, note)| match note {
            Some(note) => format!("{}: {} [{note}]", record.map, record.detail),
            None => format!("{}: {}", record.map, record.detail),
        })
        .collect();
    let missing_details: Vec<String> = missing_baseline
        .iter()
        .map(|entry| {
            format!(
                "{}: category={} signature={}",
                entry.map, entry.category, entry.signature
            )
        })
        .collect();

    assert_eq!(audits.len(), 58);
    assert_eq!(
        (
            panics,
            load_errors,
            bootstrap_error_count,
            setup_error_count,
            coverage_error_count
        ),
        (0, 0, 0, 0, 0),
        "all-map VIG polling audit recorded panic/load/bootstrap/setup/coverage failures: panics={panics} load_errors={load_errors} bootstrap_errors={bootstrap_error_count} setup_errors={setup_error_count} coverage_errors={coverage_error_count}"
    );
    assert!(
        untriaged_details.is_empty() && missing_details.is_empty(),
        "all-map VIG polling audit triage mismatch: untriaged={untriaged_details:#?} missing_baseline={missing_details:#?}"
    );
    assert!(
        total_triggered_occurrences > 0,
        "all-map VIG polling audit observed zero triggered VIG executions"
    );
    assert!(
        maps_with_triggered > 0,
        "all-map VIG polling audit observed zero maps with triggered VIGs"
    );
}

fn aggregate_errors(errors: &[ScriptErrorRecord]) -> BTreeMap<String, usize> {
    let mut aggregated = BTreeMap::new();
    for error in errors {
        let details = format!(
            "{}:{} [{}] {:?} {}",
            error.script, error.line, error.block, error.command, error.message
        );
        *aggregated.entry(details).or_insert(0) += 1;
    }
    aggregated
}

fn print_map_line(audit: &MapAudit) {
    let triggered_distinct = audit.triggered_vigs.len();
    let triggered_occurrences: u64 = audit.triggered_vigs.values().sum();
    let skipped_distinct = audit
        .registered_vig_info
        .keys()
        .filter(|name| !audit.triggered_vigs.contains_key(name.as_str()))
        .count();
    eprintln!(
        "MAP {}: status={} ticks={}/{} expected_ticks={} registered_vigs={} vig_defs={} vig_categories(FALSE={},msg={},timer={},other={}) triggered_vigs={triggered_distinct} triggered_occurrences={triggered_occurrences} skipped_vigs={skipped_distinct} loaded_scripts={} map_script_loaded={} bootstrap_errors={} setup_errors={} tick_errors={} coverage_errors={} timeout={} panic={} speech_skips={} menus={} choice_fallbacks={} choice_errors={}",
        audit.map,
        audit.status(),
        audit.ticks_run,
        TICK_BUDGET,
        audit.expected_ticks_run,
        audit.registered_vigs,
        audit.vig_definitions,
        audit.vig_categories.false_literal,
        audit.vig_categories.message_trigger,
        audit.vig_categories.timer_trigger,
        audit.vig_categories.condition_other,
        audit.loaded_script_count,
        audit.map_script_loaded,
        audit.bootstrap_errors.len(),
        audit.setup_errors.len(),
        audit.tick_errors.len(),
        audit.coverage_errors.len(),
        audit.timeout.is_some(),
        audit.panic.is_some(),
        audit.speech_skips,
        audit.menus_seen,
        audit.choice_fallbacks,
        audit.choice_errors.len(),
    );
}
