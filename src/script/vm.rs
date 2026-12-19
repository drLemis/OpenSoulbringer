//! Script VM execution engine. Phase 2.3 owns this module.

use std::collections::{BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use super::commands;
use super::error::VmError;
use super::host::{ScriptHost, Value};
use super::parser::{
    Argument, Block, BlockKind, Command, CompareOp, Expr, Script, Statement, SwitchExpr,
};

/// Limits for one VM instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VmOptions {
    /// Maximum statements executed before a step-limit error.
    pub max_steps: usize,
    /// Maximum iterations of one `WHILE` loop before the loop stops.
    pub max_loop_iterations: usize,
    /// Maximum nested `RunS` / `TryToRunS` VIG calls. Zero forwards them to the host.
    pub max_call_depth: usize,
}

impl Default for VmOptions {
    fn default() -> Self {
        Self {
            max_steps: 1_000_000,
            max_loop_iterations: 10_000,
            max_call_depth: 16,
        }
    }
}

impl VmOptions {
    /// Options for the all-scripts validation runner.
    ///
    /// Loops execute at most one body iteration, and `RunS` / `TryToRunS` calls
    /// are forwarded to the mock host instead of recursing into other VIG blocks.
    pub fn validation() -> Self {
        Self {
            max_steps: 1_000_000,
            max_loop_iterations: 1,
            max_call_depth: 0,
        }
    }
}

/// Statistics accumulated since the last [`ScriptVM::reset_stats`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VmStats {
    pub commands_executed: usize,
    pub loops_truncated: usize,
    pub max_call_depth_seen: usize,
}

/// Result of resuming a resumable script cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepOutcome {
    /// The block body reached its end.
    Completed,
    /// A host action requested a yield. The cursor can be resumed later.
    Yielded,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
enum CursorFrame {
    Seq {
        statements: Vec<Statement>,
        index: usize,
        call_frame: bool,
    },
    WhileLoop {
        condition: Expr,
        body: Vec<Statement>,
        line: usize,
        iterations: usize,
    },
}

/// Resumable execution cursor for one block body.
///
/// The synchronous `execute_block` / `run_vig` APIs remain unchanged. Session
/// integration uses this cursor to suspend a script when dialogue or a timed
/// wait returns a blocking command outcome.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptCursor {
    frames: Vec<CursorFrame>,
}

impl ScriptCursor {
    /// True when the block body has finished or was aborted.
    pub fn is_finished(&self) -> bool {
        self.frames.is_empty()
    }

    /// Validate persisted cursor structure before restoring it.
    pub fn validate(&self) -> Result<(), String> {
        if self.frames.len() > 1024 {
            return Err("script cursor has too many frames".to_owned());
        }
        for frame in &self.frames {
            if let CursorFrame::Seq {
                statements, index, ..
            } = frame
            {
                if *index > statements.len() {
                    return Err("script cursor index is past the statement list".to_owned());
                }
            }
        }
        Ok(())
    }

    /// Number of active script call frames represented by this cursor.
    pub fn call_depth(&self) -> usize {
        self.frames
            .iter()
            .filter(|frame| {
                matches!(
                    frame,
                    CursorFrame::Seq {
                        call_frame: true,
                        ..
                    }
                )
            })
            .count()
    }
}

enum ResumableCommand {
    Continue,
    Call { body: Vec<Statement> },
}

/// The Phase 2 script VM.
///
/// The VM owns script variables (case-insensitive names, integer values), loaded
/// VIG bodies, execution limits, and statistics. Game-facing effects go through
/// a [`ScriptHost`]. See `docs/SCRIPT_LANG.md` and `ghidra/notes/vm-dispatch.md`
/// for the reverse-engineered dispatch and the unverified semantics still left
/// for Phase 4.
#[derive(Debug, Clone)]
struct Vignette {
    condition: Expr,
    body: Vec<Statement>,
}

#[derive(Debug, Clone)]
pub struct ScriptVM {
    variables: HashMap<String, i64>,
    vignettes: HashMap<String, Vignette>,
    setup: Option<Vec<Statement>>,
    options: VmOptions,
    steps: usize,
    call_depth: usize,
    stats: VmStats,
    executed_commands: BTreeSet<String>,
}

impl Default for ScriptVM {
    fn default() -> Self {
        Self::new()
    }
}

impl ScriptVM {
    pub fn new() -> Self {
        Self::with_options(VmOptions::default())
    }

    pub fn validation() -> Self {
        Self::with_options(VmOptions::validation())
    }

    pub fn with_options(options: VmOptions) -> Self {
        Self {
            variables: HashMap::new(),
            vignettes: HashMap::new(),
            setup: None,
            options,
            steps: 0,
            call_depth: 0,
            stats: VmStats::default(),
            executed_commands: BTreeSet::new(),
        }
    }

    pub fn options(&self) -> VmOptions {
        self.options
    }

    pub fn stats(&self) -> VmStats {
        self.stats
    }

    /// Set active call depth when restoring a suspended script cursor.
    pub fn set_call_depth(&mut self, depth: usize) {
        self.call_depth = depth;
    }

    /// Distinct command names executed since the last reset.
    pub fn executed_commands(&self) -> &BTreeSet<String> {
        &self.executed_commands
    }

    pub fn reset_stats(&mut self) {
        self.steps = 0;
        self.stats = VmStats::default();
    }

    /// Snapshot step and loop counters for interleaved notification jobs.
    pub fn runtime_counters(&self) -> (usize, VmStats) {
        (self.steps, self.stats)
    }

    /// Restore step and loop counters saved by [`Self::runtime_counters`].
    pub fn restore_runtime_counters(&mut self, counters: (usize, VmStats)) {
        self.steps = counters.0;
        self.stats = counters.1;
    }

    /// Clear variables, registered VIG bodies, call depth, and statistics.
    pub fn reset(&mut self) {
        self.variables.clear();
        self.vignettes.clear();
        self.setup = None;
        self.steps = 0;
        self.call_depth = 0;
        self.stats = VmStats::default();
        self.executed_commands.clear();
    }

    /// Get a variable value. Missing variables read as zero.
    pub fn variable(&self, name: &str) -> i64 {
        self.variables
            .get(&name.to_ascii_lowercase())
            .copied()
            .unwrap_or(0)
    }

    /// Set a variable value. The original `CFlags` store uses signed 16-bit values.
    pub fn set_variable(&mut self, name: &str, value: i64) {
        self.variables
            .insert(name.to_ascii_lowercase(), i64::from(value as i16));
    }

    /// Borrow all VM-owned variables. Keys are lowercase.
    pub fn variables(&self) -> &HashMap<String, i64> {
        &self.variables
    }

    /// Remove every VM-owned variable without clearing registered VIG blocks.
    pub fn clear_variables(&mut self) {
        self.variables.clear();
    }

    /// Remove one VM-owned variable by case-insensitive name.
    pub fn remove_variable(&mut self, name: &str) {
        self.variables.remove(&name.to_ascii_lowercase());
    }

    /// Register all `VIG` blocks from a script for `RunS` / `TryToRunS`.
    ///
    /// Duplicate VIG names overwrite earlier registrations (last loaded wins).
    pub fn register_script(&mut self, script: &Script) {
        for block in &script.blocks {
            match &block.kind {
                BlockKind::Setup => {
                    self.setup = Some(block.body.clone());
                }
                BlockKind::Vig {
                    name, condition, ..
                } => {
                    self.vignettes.insert(
                        name.clone(),
                        Vignette {
                            condition: condition.clone(),
                            body: block.body.clone(),
                        },
                    );
                }
            }
        }
    }

    /// Register VIG blocks, then execute every `SETUP` block in source order.
    pub fn execute_script<H: ScriptHost + ?Sized>(
        &mut self,
        script: &Script,
        host: &mut H,
    ) -> Result<(), VmError> {
        self.register_script(script);
        for block in &script.blocks {
            if matches!(block.kind, BlockKind::Setup) {
                self.execute_block(block, host)?;
            }
        }
        Ok(())
    }

    /// Execute one block body without evaluating its VIG condition.
    pub fn execute_block<H: ScriptHost + ?Sized>(
        &mut self,
        block: &Block,
        host: &mut H,
    ) -> Result<(), VmError> {
        self.exec_statements(&block.body, host)
    }

    /// Create a resumable cursor for a block body.
    pub fn start_block(&self, block: &Block) -> ScriptCursor {
        self.start_body(&block.body)
    }

    /// Create a resumable cursor for a raw statement list.
    pub fn start_body(&self, body: &[Statement]) -> ScriptCursor {
        ScriptCursor {
            frames: vec![CursorFrame::Seq {
                statements: body.to_vec(),
                index: 0,
                call_frame: false,
            }],
        }
    }

    /// Release call-depth accounting held by an aborted cursor.
    pub fn abort_cursor(&mut self, cursor: &mut ScriptCursor) {
        for frame in cursor.frames.drain(..) {
            if matches!(
                frame,
                CursorFrame::Seq {
                    call_frame: true,
                    ..
                }
            ) {
                self.call_depth = self.call_depth.saturating_sub(1);
            }
        }
    }

    /// Resume a resumable block body until it completes, errors, or a host
    /// action requests a yield.
    pub fn resume<H: ScriptHost + ?Sized>(
        &mut self,
        cursor: &mut ScriptCursor,
        host: &mut H,
    ) -> Result<StepOutcome, VmError> {
        loop {
            let Some(top) = cursor.frames.len().checked_sub(1) else {
                return Ok(StepOutcome::Completed);
            };
            let is_while = matches!(cursor.frames[top], CursorFrame::WhileLoop { .. });
            if is_while {
                let (condition, line) = match &cursor.frames[top] {
                    CursorFrame::WhileLoop {
                        condition, line, ..
                    } => (condition.clone(), *line),
                    CursorFrame::Seq { .. } => unreachable!(),
                };
                self.tick_step(line)?;
                let max = self.options.max_loop_iterations;
                let iterations = match &cursor.frames[top] {
                    CursorFrame::WhileLoop { iterations, .. } => *iterations,
                    CursorFrame::Seq { .. } => unreachable!(),
                };
                if iterations >= max {
                    self.stats.loops_truncated += 1;
                    cursor.frames.pop();
                    continue;
                }
                if !self.eval_expr(&condition, host, line)? {
                    cursor.frames.pop();
                    continue;
                }
                let body = match &mut cursor.frames[top] {
                    CursorFrame::WhileLoop {
                        iterations, body, ..
                    } => {
                        *iterations += 1;
                        body.clone()
                    }
                    CursorFrame::Seq { .. } => unreachable!(),
                };
                cursor.frames.push(CursorFrame::Seq {
                    statements: body,
                    index: 0,
                    call_frame: false,
                });
                continue;
            }

            let next = match &mut cursor.frames[top] {
                CursorFrame::Seq {
                    statements, index, ..
                } => {
                    if *index >= statements.len() {
                        None
                    } else {
                        let statement = statements[*index].clone();
                        *index += 1;
                        Some(statement)
                    }
                }
                CursorFrame::WhileLoop { .. } => unreachable!(),
            };
            let Some(statement) = next else {
                let was_call = matches!(
                    &cursor.frames[top],
                    CursorFrame::Seq {
                        call_frame: true,
                        ..
                    }
                );
                cursor.frames.pop();
                if was_call {
                    self.call_depth = self.call_depth.saturating_sub(1);
                }
                continue;
            };

            let line = Self::statement_line(&statement);
            self.tick_step(line)?;
            match statement {
                Statement::Command(command) => {
                    match self.dispatch_command(&command, host).map_err(|mut err| {
                        if err.line == 0 {
                            err.line = command.line;
                        }
                        if err.command.is_none() {
                            err.command = Some(command.name.clone());
                        }
                        err
                    })? {
                        ResumableCommand::Continue => {
                            if host.take_yield_request() {
                                return Ok(StepOutcome::Yielded);
                            }
                        }
                        ResumableCommand::Call { body } => {
                            self.call_depth += 1;
                            self.stats.max_call_depth_seen =
                                self.stats.max_call_depth_seen.max(self.call_depth);
                            cursor.frames.push(CursorFrame::Seq {
                                statements: body,
                                index: 0,
                                call_frame: true,
                            });
                        }
                    }
                }
                Statement::If {
                    condition,
                    then_branch,
                    else_branch,
                    line,
                } => {
                    if self.eval_expr(&condition, host, line)? {
                        cursor.frames.push(CursorFrame::Seq {
                            statements: then_branch,
                            index: 0,
                            call_frame: false,
                        });
                    } else if let Some(else_branch) = else_branch {
                        cursor.frames.push(CursorFrame::Seq {
                            statements: else_branch,
                            index: 0,
                            call_frame: false,
                        });
                    }
                }
                Statement::While {
                    condition,
                    body,
                    line,
                } => {
                    cursor.frames.push(CursorFrame::WhileLoop {
                        condition,
                        body,
                        line,
                        iterations: 0,
                    });
                }
                Statement::Switch {
                    expression,
                    cases,
                    default,
                    line,
                } => {
                    let value = self.eval_switch(&expression, host, line)?;
                    if let Some(case) = cases.into_iter().find(|case| case.label == value) {
                        cursor.frames.push(CursorFrame::Seq {
                            statements: case.body,
                            index: 0,
                            call_frame: false,
                        });
                    } else if let Some(default) = default {
                        cursor.frames.push(CursorFrame::Seq {
                            statements: default.body,
                            index: 0,
                            call_frame: false,
                        });
                    }
                }
            }
        }
    }

    fn dispatch_command<H: ScriptHost + ?Sized>(
        &mut self,
        command: &Command,
        host: &mut H,
    ) -> Result<ResumableCommand, VmError> {
        self.stats.commands_executed += 1;
        let args = values(&command.args);
        let line = command.line;
        let name = command.name.as_str();
        self.executed_commands.insert(name.to_owned());

        match name {
            "set" => {
                expect_argc(command, 2)?;
                let target = expect_word(command, &args, 0)?;
                let value = expect_int(command, &args, 1)?;
                self.set_variable(&target, value);
                Ok(ResumableCommand::Continue)
            }
            "add" => {
                if args.is_empty() || args.len() > 2 {
                    return Err(arg_count_error(command, "1 or 2", args.len()));
                }
                let target = expect_word(command, &args, 0)?;
                let value = if args.len() == 2 {
                    expect_int(command, &args, 1)?
                } else {
                    0
                };
                let key = target.to_ascii_lowercase();
                if !self.variables.contains_key(&key) {
                    self.set_variable(&target, value);
                }
                Ok(ResumableCommand::Continue)
            }
            "addto" => {
                expect_argc(command, 2)?;
                let target = expect_word(command, &args, 0)?;
                let delta = expect_int(command, &args, 1)?;
                let current = self.variable(&target);
                self.set_variable(&target, current + delta);
                Ok(ResumableCommand::Continue)
            }
            "remove" => {
                expect_argc(command, 1)?;
                let target = expect_word(command, &args, 0)?;
                self.variables.remove(&target.to_ascii_lowercase());
                Ok(ResumableCommand::Continue)
            }
            "removemany" => {
                expect_argc(command, 1)?;
                let prefix = expect_word(command, &args, 0)?.to_ascii_lowercase();
                self.variables.retain(|name, _| !name.starts_with(&prefix));
                Ok(ResumableCommand::Continue)
            }
            "clearflags" => {
                expect_argc(command, 0)?;
                self.variables.clear();
                Ok(ResumableCommand::Continue)
            }
            "runs" | "trytoruns" => {
                expect_argc(command, 1)?;
                let target = expect_word(command, &args, 0)?;
                let target_key = target.to_ascii_lowercase();
                if self.options.max_call_depth == 0 || !self.vignettes.contains_key(&target_key) {
                    host.sync_variables(&self.variables);
                    host.action(name, &args)?;
                    return Ok(ResumableCommand::Continue);
                }
                let vignette = self
                    .vignettes
                    .get(&target_key)
                    .cloned()
                    .expect("presence checked above");
                if name == "trytoruns" && !self.eval_expr(&vignette.condition, host, line)? {
                    return Ok(ResumableCommand::Continue);
                }
                if self.call_depth >= self.options.max_call_depth {
                    return Err(VmError::new(
                        line,
                        Some(name),
                        format!(
                            "script call depth limit {} reached",
                            self.options.max_call_depth
                        ),
                    ));
                }
                Ok(ResumableCommand::Call {
                    body: vignette.body,
                })
            }
            "runsetup" => {
                expect_argc(command, 0)?;
                if self.options.max_call_depth == 0 || self.setup.is_none() {
                    host.sync_variables(&self.variables);
                    host.action(name, &args)?;
                    return Ok(ResumableCommand::Continue);
                }
                if self.call_depth >= self.options.max_call_depth {
                    return Err(VmError::new(
                        line,
                        Some(name),
                        format!(
                            "script call depth limit {} reached",
                            self.options.max_call_depth
                        ),
                    ));
                }
                let body = self.setup.clone().expect("presence checked above");
                Ok(ResumableCommand::Call { body })
            }
            "rem" => Ok(ResumableCommand::Continue),
            _ if commands::is_builtin_command(name) || commands::is_action_command(name) => {
                host.sync_variables(&self.variables);
                host.action(name, &args).map_err(|mut err| {
                    if err.line == 0 {
                        err.line = line;
                    }
                    if err.command.is_none() {
                        err.command = Some(name.to_owned());
                    }
                    err
                })?;
                Ok(ResumableCommand::Continue)
            }
            _ => Err(VmError::new(
                line,
                Some(name),
                "unknown command (not in the Phase 2.2 dispatch map)",
            )),
        }
    }

    /// Execute a registered VIG body by case-insensitive name.
    ///
    /// Returns `Ok(false)` when the name is not registered.
    pub fn run_vig<H: ScriptHost + ?Sized>(
        &mut self,
        name: &str,
        host: &mut H,
    ) -> Result<bool, VmError> {
        let key = name.to_ascii_lowercase();
        let Some(vignette) = self.vignettes.get(&key).cloned() else {
            return Ok(false);
        };
        let body = vignette.body;
        if self.call_depth >= self.options.max_call_depth && self.options.max_call_depth != 0 {
            return Err(VmError::at_line(
                0,
                format!(
                    "script call depth limit {} reached",
                    self.options.max_call_depth
                ),
            ));
        }
        self.call_depth += 1;
        self.stats.max_call_depth_seen = self.stats.max_call_depth_seen.max(self.call_depth);
        let result = self.exec_statements(&body, host);
        self.call_depth -= 1;
        result?;
        Ok(true)
    }

    /// Evaluate a condition expression, including host predicates.
    pub fn evaluate<H: ScriptHost + ?Sized>(
        &mut self,
        expr: &Expr,
        host: &mut H,
    ) -> Result<bool, VmError> {
        self.eval_expr(expr, host, 0)
    }

    fn exec_statements<H: ScriptHost + ?Sized>(
        &mut self,
        statements: &[Statement],
        host: &mut H,
    ) -> Result<(), VmError> {
        for statement in statements {
            self.tick_step(Self::statement_line(statement))?;
            match statement {
                Statement::Command(command) => self.exec_command(command, host)?,
                Statement::If {
                    condition,
                    then_branch,
                    else_branch,
                    line,
                } => {
                    if self.eval_expr(condition, host, *line)? {
                        self.exec_statements(then_branch, host)?;
                    } else if let Some(else_branch) = else_branch {
                        self.exec_statements(else_branch, host)?;
                    }
                }
                Statement::While {
                    condition,
                    body,
                    line,
                } => {
                    let mut iterations = 0usize;
                    loop {
                        self.tick_step(*line)?;
                        if iterations >= self.options.max_loop_iterations {
                            self.stats.loops_truncated += 1;
                            break;
                        }
                        if !self.eval_expr(condition, host, *line)? {
                            break;
                        }
                        self.exec_statements(body, host)?;
                        iterations += 1;
                    }
                }
                Statement::Switch {
                    expression,
                    cases,
                    default,
                    line,
                } => {
                    let value = self.eval_switch(expression, host, *line)?;
                    if let Some(case) = cases.iter().find(|case| case.label == value) {
                        self.exec_statements(&case.body, host)?;
                    } else if let Some(default) = default {
                        self.exec_statements(&default.body, host)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn statement_line(statement: &Statement) -> usize {
        match statement {
            Statement::Command(command) => command.line,
            Statement::If { line, .. }
            | Statement::While { line, .. }
            | Statement::Switch { line, .. } => *line,
        }
    }

    fn tick_step(&mut self, line: usize) -> Result<(), VmError> {
        self.steps += 1;
        if self.steps > self.options.max_steps {
            return Err(VmError::at_line(
                line,
                format!("script step limit {} exceeded", self.options.max_steps),
            ));
        }
        Ok(())
    }

    fn exec_command<H: ScriptHost + ?Sized>(
        &mut self,
        command: &Command,
        host: &mut H,
    ) -> Result<(), VmError> {
        self.stats.commands_executed += 1;
        let args = values(&command.args);
        let line = command.line;
        let name = command.name.as_str();
        self.executed_commands.insert(name.to_owned());

        match name {
            "set" => {
                expect_argc(command, 2)?;
                let target = expect_word(command, &args, 0)?;
                let value = expect_int(command, &args, 1)?;
                self.set_variable(&target, value);
                Ok(())
            }
            "add" => {
                if args.is_empty() || args.len() > 2 {
                    return Err(arg_count_error(command, "1 or 2", args.len()));
                }
                let target = expect_word(command, &args, 0)?;
                let value = if args.len() == 2 {
                    expect_int(command, &args, 1)?
                } else {
                    0
                };
                let key = target.to_ascii_lowercase();
                // Original CFlags::Add inserts only when absent and keeps an existing value.
                if !self.variables.contains_key(&key) {
                    self.set_variable(&target, value);
                }
                Ok(())
            }
            "addto" => {
                expect_argc(command, 2)?;
                let target = expect_word(command, &args, 0)?;
                let delta = expect_int(command, &args, 1)?;
                let current = self.variable(&target);
                self.set_variable(&target, current + delta);
                Ok(())
            }
            "remove" => {
                expect_argc(command, 1)?;
                let target = expect_word(command, &args, 0)?;
                self.variables.remove(&target.to_ascii_lowercase());
                Ok(())
            }
            "removemany" => {
                // Original handler takes one word and calls helper 0x5f8014.
                // The exact matching rule is unverified; Phase 2 removes flags
                // whose names start with the argument, case-insensitively.
                expect_argc(command, 1)?;
                let prefix = expect_word(command, &args, 0)?.to_ascii_lowercase();
                self.variables.retain(|name, _| !name.starts_with(&prefix));
                Ok(())
            }
            "clearflags" => {
                expect_argc(command, 0)?;
                self.variables.clear();
                Ok(())
            }
            "runs" | "trytoruns" => {
                expect_argc(command, 1)?;
                let target = expect_word(command, &args, 0)?;
                let target_key = target.to_ascii_lowercase();

                if self.options.max_call_depth == 0 || !self.vignettes.contains_key(&target_key) {
                    host.sync_variables(&self.variables);
                    host.action(name, &args)?;
                    return Ok(());
                }

                let Some(vignette) = self.vignettes.get(&target_key).cloned() else {
                    unreachable!("presence checked above");
                };
                if name == "trytoruns" && !self.eval_expr(&vignette.condition, host, line)? {
                    return Ok(());
                }
                if self.call_depth >= self.options.max_call_depth {
                    return Err(VmError::new(
                        line,
                        Some(name),
                        format!(
                            "script call depth limit {} reached",
                            self.options.max_call_depth
                        ),
                    ));
                }
                self.call_depth += 1;
                self.stats.max_call_depth_seen =
                    self.stats.max_call_depth_seen.max(self.call_depth);
                let result = self.exec_statements(&vignette.body, host);
                self.call_depth -= 1;
                result
            }
            "runsetup" => {
                expect_argc(command, 0)?;
                if self.options.max_call_depth == 0 || self.setup.is_none() {
                    host.sync_variables(&self.variables);
                    host.action(name, &args)?;
                    return Ok(());
                }
                if self.call_depth >= self.options.max_call_depth {
                    return Err(VmError::new(
                        line,
                        Some(name),
                        format!(
                            "script call depth limit {} reached",
                            self.options.max_call_depth
                        ),
                    ));
                }
                let Some(setup) = self.setup.clone() else {
                    unreachable!("presence checked above");
                };
                self.call_depth += 1;
                self.stats.max_call_depth_seen =
                    self.stats.max_call_depth_seen.max(self.call_depth);
                let result = self.exec_statements(&setup, host);
                self.call_depth -= 1;
                result
            }
            "rem" => Ok(()),
            _ if commands::is_builtin_command(name) || commands::is_action_command(name) => {
                host.sync_variables(&self.variables);
                host.action(name, &args).map_err(|mut err| {
                    if err.line == 0 {
                        err.line = line;
                    }
                    if err.command.is_none() {
                        err.command = Some(name.to_owned());
                    }
                    err
                })
            }
            _ => Err(VmError::new(
                line,
                Some(name),
                "unknown command (not in the Phase 2.2 dispatch map)",
            )),
        }
    }

    fn eval_switch<H: ScriptHost + ?Sized>(
        &mut self,
        expression: &SwitchExpr,
        host: &mut H,
        line: usize,
    ) -> Result<i64, VmError> {
        match expression {
            SwitchExpr::Rand(upper) => {
                if *upper <= 0 {
                    return Err(VmError::at_line(
                        line,
                        format!("RAND bound must be positive, got {upper}"),
                    ));
                }
                let value = host.random_below(*upper).map_err(|mut err| {
                    if err.line == 0 {
                        err.line = line;
                    }
                    err
                })?;
                if !(0..*upper).contains(&value) {
                    return Err(VmError::at_line(
                        line,
                        format!("host random value {value} is outside 0..{upper}"),
                    ));
                }
                Ok(value)
            }
            SwitchExpr::Choice => Ok(host.last_choice()),
            SwitchExpr::Flag(name) | SwitchExpr::Atom(name) => Ok(self.lookup_variable(name, host)),
        }
    }

    fn eval_expr<H: ScriptHost + ?Sized>(
        &mut self,
        expr: &Expr,
        host: &mut H,
        line: usize,
    ) -> Result<bool, VmError> {
        match expr {
            Expr::Or(left, right) => {
                if self.eval_expr(left, host, line)? {
                    Ok(true)
                } else {
                    self.eval_expr(right, host, line)
                }
            }
            Expr::And(left, right) => {
                if self.eval_expr(left, host, line)? {
                    self.eval_expr(right, host, line)
                } else {
                    Ok(false)
                }
            }
            Expr::Not(inner) => Ok(!self.eval_expr(inner, host, line)?),
            Expr::Compare { left, op, right } => {
                let value = self.lookup_variable(left, host);
                Ok(match op {
                    CompareOp::Eq => value == *right,
                    CompareOp::Lt => value < *right,
                    CompareOp::Gt => value > *right,
                })
            }
            Expr::Atom(atom) => {
                if atom.eq_ignore_ascii_case("false") {
                    Ok(false)
                } else if atom.eq_ignore_ascii_case("true") {
                    Ok(true)
                } else if self.variables.contains_key(&atom.to_ascii_lowercase())
                    || host.variable(atom).is_some()
                {
                    // Bare flag/variable atoms test entry presence in the original VM.
                    Ok(true)
                } else {
                    host.predicate_with_variables(atom, &self.variables)
                        .map_err(|mut err| {
                            if err.line == 0 {
                                err.line = line;
                            }
                            err
                        })
                }
            }
        }
    }

    fn lookup_variable<H: ScriptHost + ?Sized>(&self, name: &str, host: &H) -> i64 {
        let key = name.to_ascii_lowercase();
        self.variables
            .get(&key)
            .copied()
            .or_else(|| host.variable(name))
            .unwrap_or(0)
    }
}

fn values(args: &[Argument]) -> Vec<Value> {
    args.iter()
        .map(|arg| match arg {
            Argument::Int(value) => Value::Int(*value),
            Argument::String(value) => Value::Text(value.clone()),
            Argument::Word(value) => Value::Word(value.clone()),
        })
        .collect()
}

fn arg_count_error(command: &Command, expected: &str, actual: usize) -> VmError {
    VmError::new(
        command.line,
        Some(&command.name),
        format!("expected {expected} arguments, got {actual}"),
    )
}

fn expect_argc(command: &Command, expected: usize) -> Result<(), VmError> {
    let actual = command.args.len();
    if actual != expected {
        return Err(arg_count_error(command, &expected.to_string(), actual));
    }
    Ok(())
}

fn expect_word(command: &Command, args: &[Value], index: usize) -> Result<String, VmError> {
    let value = args
        .get(index)
        .ok_or_else(|| arg_count_error(command, &format!("more than {index}"), args.len()))?;
    match value {
        Value::Word(word) => Ok(word.clone()),
        _ => Err(VmError::new(
            command.line,
            Some(&command.name),
            format!("argument {} must be an unquoted word", index + 1),
        )),
    }
}

fn expect_int(command: &Command, args: &[Value], index: usize) -> Result<i64, VmError> {
    let value = args
        .get(index)
        .ok_or_else(|| arg_count_error(command, &format!("more than {index}"), args.len()))?;
    match value {
        Value::Int(int) => Ok(*int),
        _ => Err(VmError::new(
            command.line,
            Some(&command.name),
            format!("argument {} must be an integer", index + 1),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::host::MockHost;
    use crate::script::parser::parse_script;

    fn script(source: &str) -> Script {
        parse_script(source).expect("test script must parse")
    }

    #[test]
    fn state_commands_update_variables() {
        let mut vm = ScriptVM::new();
        let mut host = MockHost::new();
        let script = script(
            "SETUP\nSet gt_count 5\nAddTo gt_count 7\nAdd gt_flag\nAdd gg_existing 42\nAdd gg_existing 7\nSet gg_zero 0\nRemove gt_count\nRemoveMany gg_z\nEND\n",
        );
        vm.execute_script(&script, &mut host).unwrap();

        assert!(!vm.variables().contains_key("gt_count"));
        assert_eq!(vm.variable("gt_count"), 0);
        assert_eq!(vm.variables().get("gt_flag"), Some(&0));
        assert_eq!(vm.variable("gg_existing"), 42);
        assert!(!vm.variables().contains_key("gg_zero"));
        assert!(host.calls().is_empty());
    }

    #[test]
    fn bare_variable_conditions_test_entry_presence() {
        let mut vm = ScriptVM::new();
        let mut host = MockHost::new();
        let script = script(
            "SETUP\nAdd gt_present\nSet gg_zero 0\nSet gg_present 1\nSet gg_exists 1\nSet gg_absent 1\nIF gt_present\nAddTo gg_exists 1\nENDIF\nIF gg_zero\nAddTo gg_exists 1\nENDIF\nRemove gt_present\nIF !gt_present\nAddTo gg_present 1\nENDIF\nIF !gg_missing\nAdd gd_missing_absent\nENDIF\nEND\n",
        );
        vm.execute_script(&script, &mut host).unwrap();

        assert!(!vm.variables().contains_key("gt_present"));
        assert!(!vm.variables().contains_key("gg_missing"));
        assert_eq!(vm.variable("gg_exists"), 3);
        assert_eq!(vm.variable("gg_present"), 2);
    }

    #[test]
    fn try_to_runs_checks_vig_condition() {
        let mut vm = ScriptVM::new();
        let mut host = MockHost::new();
        let script = script(
            "SETUP\nSet gg_gate 1\nTryToRunS Gated\nTryToRunS AlwaysFalse\nEND\nVIG Gated gg_gate=1\nSet gg_body 7\nEND\nVIG AlwaysFalse FALSE\nSet gg_body 9\nEND\n",
        );
        vm.execute_script(&script, &mut host).unwrap();

        assert_eq!(vm.variable("gg_body"), 7);
        assert!(host.calls().is_empty());
    }

    #[test]
    fn runsetup_executes_the_registered_setup_body() {
        let mut vm = ScriptVM::new();
        let mut host = MockHost::new();
        let script = script(
            "SETUP\nSet gg_setup_runs 1\nEND\nVIG Caller FALSE\nSet gg_setup_runs 0\nRunSetup\nEND\n",
        );
        vm.execute_script(&script, &mut host).unwrap();
        vm.reset_stats();
        assert_eq!(vm.variable("gg_setup_runs"), 1);

        assert!(vm.run_vig("Caller", &mut host).unwrap());
        assert_eq!(vm.variable("gg_setup_runs"), 1);
        assert!(host.calls().is_empty());
    }

    #[test]
    fn clear_flags_clears_vm_variables() {
        let mut vm = ScriptVM::new();
        let mut host = MockHost::new();
        vm.execute_script(
            &script("SETUP\nSet gt_a 1\nSet gg_b 2\nClearFlags\nEND\n"),
            &mut host,
        )
        .unwrap();

        assert!(vm.variables().is_empty());
    }

    #[test]
    fn if_else_and_predicates_are_evaluated() {
        let mut vm = ScriptVM::new();
        let mut host = MockHost::new();
        host.set_predicate("ISDEAD-bob", true);
        let script = script(
            "SETUP\nSet gg_result 0\nIF ISDEAD-bob && !FALSE\nSet gg_result 1\nELSE\nSet gg_result 2\nENDIF\nEND\n",
        );
        vm.execute_script(&script, &mut host).unwrap();

        assert_eq!(vm.variable("gg_result"), 1);
        assert_eq!(host.predicate_calls(), ["ISDEAD-bob"]);
    }

    #[test]
    fn comparisons_and_host_variables_work() {
        let mut vm = ScriptVM::new();
        let mut host = MockHost::new();
        host.set_variable("gg_host", 9);
        let script = script(
            "SETUP\nSet gt_local 3\nIF gg_host>8 && gt_local<4 && gt_local=3\nSet gg_ok 1\nENDIF\nEND\n",
        );
        vm.execute_script(&script, &mut host).unwrap();

        assert_eq!(vm.variable("gg_ok"), 1);
    }

    #[test]
    fn while_loop_respects_iteration_limit() {
        let mut vm = ScriptVM::with_options(VmOptions {
            max_loop_iterations: 3,
            ..VmOptions::default()
        });
        let mut host = MockHost::new();
        let script = script("SETUP\nSet gg_n 0\nWHILE gg_n<10\nAddTo gg_n 1\nENDWHILE\nEND\n");
        vm.execute_script(&script, &mut host).unwrap();

        assert_eq!(vm.variable("gg_n"), 3);
        assert_eq!(vm.stats().loops_truncated, 1);

        let mut validation = ScriptVM::validation();
        validation
            .execute_script(&script, &mut MockHost::new())
            .unwrap();
        assert_eq!(validation.variable("gg_n"), 1);
        assert_eq!(validation.stats().loops_truncated, 1);
    }

    #[test]
    fn switch_handles_rand_flag_choice_and_default() {
        let mut vm = ScriptVM::new();
        let mut host = MockHost::new();
        host.push_random(1);
        host.set_last_choice(2);
        let source = "SETUP\nSet gg_r 0\nSWITCH RAND-2\nCASE 0\nSet gg_r 10\nCASE 1\nSet gg_r 11\nDEFAULT\nSet gg_r 12\nENDSWITCH\nSet gg_c 0\nSWITCH Choice\nCASE 2\nSet gg_c 22\nENDSWITCH\nSet gg_f 0\nSWITCH FLAG-gg_missing\nCASE 0\nSet gg_f 30\nENDSWITCH\nEND\n";
        vm.execute_script(&script(source), &mut host).unwrap();

        assert_eq!(vm.variable("gg_r"), 11);
        assert_eq!(vm.variable("gg_c"), 22);
        assert_eq!(vm.variable("gg_f"), 30);
    }

    #[test]
    fn host_random_out_of_range_is_an_error() {
        let mut vm = ScriptVM::new();
        let mut host = MockHost::new();
        host.push_random(2);
        let err = vm
            .execute_script(
                &script("SETUP\nSWITCH RAND-2\nCASE 0\nSet gg_x 1\nENDSWITCH\nEND\n"),
                &mut host,
            )
            .unwrap_err();
        assert!(err.message.contains("outside"));
    }

    #[test]
    fn action_commands_are_forwarded_and_recorded() {
        let mut vm = ScriptVM::new();
        let mut host = MockHost::new();
        let script =
            script("SETUP\nAwardOb P sword \"Sword\"\nWait 1500\nLoadScript setup.s\nEND\n");
        vm.execute_script(&script, &mut host).unwrap();

        assert_eq!(host.calls().len(), 3);
        assert_eq!(host.calls()[0].command, "awardob");
        assert_eq!(
            host.calls()[0].args,
            vec![
                Value::Word("P".to_owned()),
                Value::Word("sword".to_owned()),
                Value::Text("Sword".to_owned()),
            ]
        );
        assert_eq!(host.calls()[1].command, "wait");
        assert_eq!(host.calls()[1].args, vec![Value::Int(1500)]);
        assert_eq!(host.calls()[2].command, "loadscript");
        assert_eq!(
            host.calls()[2].args,
            vec![Value::Word("setup.s".to_owned())]
        );
    }

    #[test]
    fn runs_executes_same_script_vig_or_forwards_to_host() {
        let mut vm = ScriptVM::new();
        let mut host = MockHost::new();
        let script = script(
            "SETUP\nRunS Helper\nTryToRunS Missing\nEND\nVIG Helper FALSE\nMessage \"hi\"\nEND\n",
        );
        vm.execute_script(&script, &mut host).unwrap();

        assert_eq!(host.calls().len(), 2);
        assert_eq!(host.calls()[0].command, "message");
        assert_eq!(host.calls()[1].command, "trytoruns");
        assert_eq!(
            host.calls()[1].args,
            vec![Value::Word("Missing".to_owned())]
        );
    }

    #[test]
    fn validation_mode_forwards_runs_to_host() {
        let mut vm = ScriptVM::validation();
        let mut host = MockHost::new();
        let script = script("SETUP\nRunS Helper\nEND\nVIG Helper FALSE\nSet gg_x 1\nEND\n");
        vm.execute_script(&script, &mut host).unwrap();

        assert_eq!(vm.variable("gg_x"), 0);
        assert_eq!(host.calls().len(), 1);
        assert_eq!(host.calls()[0].command, "runs");
    }

    #[test]
    fn unknown_command_is_an_error_with_line_and_name() {
        let mut vm = ScriptVM::new();
        let mut host = MockHost::new();
        let script = script("SETUP\nSet gg_x 1\nNotARealCommand 1\nEND\n");
        let err = vm.execute_script(&script, &mut host).unwrap_err();
        assert_eq!(err.line, 3);
        assert_eq!(err.command.as_deref(), Some("notarealcommand"));
        assert!(err.message.contains("unknown command"));
    }

    #[test]
    fn builtins_pause_and_abort_route_to_host() {
        let mut vm = ScriptVM::new();
        let mut host = MockHost::new();
        vm.execute_script(
            &script("SETUP\npause\nunpause\nabort\ncancelabort\nEND\n"),
            &mut host,
        )
        .unwrap();
        let names: Vec<_> = host
            .calls()
            .iter()
            .map(|call| call.command.as_str())
            .collect();
        assert_eq!(names, ["pause", "unpause", "abort", "cancelabort"]);
    }

    #[test]
    fn host_errors_propagate_with_line_context() {
        struct FailingHost;
        impl ScriptHost for FailingHost {
            fn predicate(&mut self, _atom: &str) -> Result<bool, VmError> {
                Ok(false)
            }
            fn action(&mut self, command: &str, _args: &[Value]) -> Result<(), VmError> {
                Err(VmError::at_line(0, format!("host rejected {command}")))
            }
        }

        let mut vm = ScriptVM::new();
        let mut host = FailingHost;
        let err = vm
            .execute_script(&script("SETUP\nWait 10\nEND\n"), &mut host)
            .unwrap_err();
        assert_eq!(err.line, 2);
        assert_eq!(err.command.as_deref(), Some("wait"));
        assert!(err.message.contains("host rejected"));
    }

    #[test]
    fn step_limit_prevents_infinite_loops() {
        let mut vm = ScriptVM::with_options(VmOptions {
            max_steps: 20,
            max_loop_iterations: 100,
            max_call_depth: 16,
        });
        let mut host = MockHost::new();
        let err = vm
            .execute_script(
                &script("SETUP\nWHILE !MenuExit\nWait 1\nENDWHILE\nEND\n"),
                &mut host,
            )
            .unwrap_err();
        assert!(err.message.contains("step limit"));
    }
}
