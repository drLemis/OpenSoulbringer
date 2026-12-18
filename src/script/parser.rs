//! `.s` script tokenizer, parser, and syntax tree. Phase 2.1 owns this module.
//!
//! # Public API
//!
//! - [`parse_script`] parses script text and returns a [`Script`] or a list of
//!   [`ParseError`] values.
//! - [`parse_script_named`] does the same and attaches a file name to each
//!   diagnostic.
//! - [`parse_script_file`] reads a file as UTF-8 bytes, rejects invalid UTF-8,
//!   and calls [`parse_script_named`].
//!
//! # Syntax tree
//!
//! A [`Script`] contains top-level [`Block`] values. Each block is `SETUP` or
//! `VIG`, has a source line number, and has a body of [`Statement`] values.
//! [`Statement`] is a [`Command`], `IF`, `WHILE`, or `SWITCH`. `IF` and `WHILE`
//! store parsed [`Expr`] conditions. `SWITCH` stores a [`SwitchExpr`] and its
//! [`SwitchCase`] and [`SwitchDefault`] bodies.
//!
//! [`Command`] stores a canonical ASCII-lowercase `name`, the source spelling
//! in `source_name`, and a source line number. [`Argument`] is a decimal
//! integer, a double-quoted string, or a word. The parser does not resolve
//! command names or argument semantics. Unknown command names are valid syntax.
//!
//! # Line and token rules
//!
//! The parser takes `&str`. It accepts LF and CRLF line endings. Each code line
//! holds one statement. The parser ignores blank lines, whole-line `//`
//! comments, legacy `<< ... >>` lines, and whole-line `REM` lines. Keywords
//! and command names match ASCII case-insensitively. Arguments keep their
//! source case. Quoted strings stay on one line and have no escape sequences.
//! Expression lines split `(`, `)`, `!`, `&&`, `||`, `=`, `<`, and `>` as
//! operators. Hyphens, dots, and symbol forms such as `Gold+`, `Gold-`, and
//! `voc!_bar` stay in one word.
//!
//! The parser records multiple syntax errors when it can continue. It never
//! panics on malformed input.

use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// A parsed script file.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Script {
    /// Top-level `SETUP` and `VIG` blocks in source order.
    pub blocks: Vec<Block>,
}

/// A top-level `SETUP` or `VIG` block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Block {
    /// The block header kind and header data.
    pub kind: BlockKind,
    /// 1-based source line number of the block header.
    pub line: usize,
    /// Statements inside the block, in source order.
    pub body: Vec<Statement>,
}

/// The header of a top-level block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlockKind {
    /// `SETUP` block.
    Setup,
    /// `VIG <name> <condition>` block.
    Vig {
        /// Case-folded ASCII-lowercase vignette name for lookup.
        name: String,
        /// Vignette name with its source spelling.
        source_name: String,
        /// Boolean condition from the rest of the header line.
        condition: Expr,
    },
}

/// One statement inside a block body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Statement {
    /// Simple command line: a command name and zero or more arguments.
    Command(Command),
    /// Structured `IF` / optional `ELSE` / `ENDIF` statement.
    If {
        /// Condition expression from the `IF` line.
        condition: Expr,
        /// Statements before `ELSE` or `ENDIF`.
        then_branch: Vec<Statement>,
        /// Statements after `ELSE`, if an `ELSE` line exists.
        else_branch: Option<Vec<Statement>>,
        /// 1-based source line number of the `IF` line.
        line: usize,
    },
    /// Structured `WHILE` / `ENDWHILE` statement.
    While {
        /// Condition expression from the `WHILE` line.
        condition: Expr,
        /// Loop body statements.
        body: Vec<Statement>,
        /// 1-based source line number of the `WHILE` line.
        line: usize,
    },
    /// Structured `SWITCH` / `CASE` / `DEFAULT` / `ENDSWITCH` statement.
    Switch {
        /// Switch value expression from the `SWITCH` line.
        expression: SwitchExpr,
        /// `CASE` clauses in source order.
        cases: Vec<SwitchCase>,
        /// Optional `DEFAULT` clause.
        default: Option<SwitchDefault>,
        /// 1-based source line number of the `SWITCH` line.
        line: usize,
    },
}

/// A simple command statement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Command {
    /// Canonical ASCII-lowercase command name.
    pub name: String,
    /// Command name with the original source spelling.
    pub source_name: String,
    /// Arguments in source order.
    pub args: Vec<Argument>,
    /// 1-based source line number.
    pub line: usize,
}

/// One command argument.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Argument {
    /// A decimal integer with an optional leading minus sign.
    Int(i64),
    /// The content of a double-quoted string, without the quote characters.
    String(String),
    /// An unquoted word with the original source spelling.
    Word(String),
}

/// A `CASE` clause inside a `SWITCH` statement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwitchCase {
    /// Non-negative decimal case label.
    pub label: i64,
    /// 1-based source line number of the `CASE` line.
    pub line: usize,
    /// Statements in this case body.
    pub body: Vec<Statement>,
}

/// A `DEFAULT` clause inside a `SWITCH` statement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwitchDefault {
    /// 1-based source line number of the `DEFAULT` line.
    pub line: usize,
    /// Statements in the default body.
    pub body: Vec<Statement>,
}

/// The expression after `SWITCH`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SwitchExpr {
    /// `RAND-<n>`: random value with `n` choices.
    Rand(i64),
    /// `Choice`: the last dialogue choice value.
    Choice,
    /// `FLAG-<var>`: the value of a variable or flag.
    Flag(String),
    /// A single word that is not one of the known forms.
    ///
    /// The parser keeps this form so that the VM can resolve it later.
    Atom(String),
}

/// A boolean condition expression.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Expr {
    /// Logical OR (`||`).
    Or(Box<Expr>, Box<Expr>),
    /// Logical AND (`&&`).
    And(Box<Expr>, Box<Expr>),
    /// Logical NOT (`!`).
    Not(Box<Expr>),
    /// Comparison between a variable or word name and an integer.
    Compare {
        /// Left side variable or word name.
        left: String,
        /// Comparison operator.
        op: CompareOp,
        /// Right side integer value.
        right: i64,
    },
    /// A word atom: variable, predicate, state word, timer, or `FALSE`.
    ///
    /// The full source word is kept. For example, `INAREA-P-behind-bar` stays
    /// one atom so that the VM can apply the predicate argument rules.
    Atom(String),
}

/// Comparison operator in a condition expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CompareOp {
    /// `=`
    Eq,
    /// `<`
    Lt,
    /// `>`
    Gt,
}

/// One syntax error with source location information.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    /// Source file name or path, if the caller supplied one.
    pub file: Option<String>,
    /// 1-based source line number.
    pub line: usize,
    /// 1-based character column in the source line.
    pub column: usize,
    /// Clear description of the syntax problem.
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.file {
            Some(file) if !file.is_empty() => {
                write!(f, "{file}:{}:{}: {}", self.line, self.column, self.message)
            }
            _ => write!(
                f,
                "line {}, column {}: {}",
                self.line, self.column, self.message
            ),
        }
    }
}

impl std::error::Error for ParseError {}

fn make_error(
    file: Option<&str>,
    line: usize,
    column: usize,
    message: impl Into<String>,
) -> ParseError {
    ParseError {
        file: file.map(str::to_owned),
        line,
        column,
        message: message.into(),
    }
}

/// Parse script text without a file name for diagnostics.
pub fn parse_script(source: &str) -> Result<Script, Vec<ParseError>> {
    parse_inner(None, source)
}

/// Parse script text and add `file` to every diagnostic.
pub fn parse_script_named(file: &str, source: &str) -> Result<Script, Vec<ParseError>> {
    parse_inner(Some(file), source)
}

/// Read a script file as UTF-8 text and parse it.
///
/// This function rejects invalid UTF-8 and reports the file path, line 1, and
/// column 1 as a [`ParseError`].
pub fn parse_script_file(path: &Path) -> Result<Script, Vec<ParseError>> {
    let label = path.display().to_string();
    let bytes = std::fs::read(path).map_err(|err| {
        vec![make_error(
            Some(&label),
            1,
            1,
            format!("cannot read script file: {err}"),
        )]
    })?;
    let text = String::from_utf8(bytes).map_err(|_| {
        vec![make_error(
            Some(&label),
            1,
            1,
            "script file is not valid UTF-8 text",
        )]
    })?;
    parse_script_named(&label, &text)
}

fn parse_inner(file: Option<&str>, source: &str) -> Result<Script, Vec<ParseError>> {
    let lines = collect_code_lines(source);
    let total_lines = source.lines().count().max(1);
    let mut parser = Parser {
        file,
        lines,
        pos: 0,
        total_lines,
        errors: Vec::new(),
        saw_setup: false,
    };
    let script = parser.parse_file();
    if parser.errors.is_empty() {
        Ok(script)
    } else {
        Err(parser.errors)
    }
}

#[derive(Clone, Copy)]
struct CodeLine<'a> {
    number: usize,
    text: &'a str,
    base_col: usize,
}

fn collect_code_lines(source: &str) -> Vec<CodeLine<'_>> {
    let mut lines = Vec::new();
    for (index, raw_line) in source.lines().enumerate() {
        let raw_line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let mut start = 0;
        for (offset, ch) in raw_line.char_indices() {
            if ch == ' ' || ch == '\t' {
                start = offset + ch.len_utf8();
            } else {
                break;
            }
        }
        let leading_chars = raw_line[..start].chars().count();
        let text = raw_line[start..].trim_end_matches([' ', '\t']);
        if text.is_empty() {
            continue;
        }
        if text.starts_with("//") || text.starts_with("<<") {
            continue;
        }
        let first = text.split_whitespace().next().unwrap_or("");
        if first.eq_ignore_ascii_case("rem") {
            continue;
        }
        lines.push(CodeLine {
            number: index + 1,
            text,
            base_col: leading_chars + 1,
        });
    }
    lines
}

#[derive(Debug, Clone)]
struct RawToken {
    kind: RawTokenKind,
    column: usize,
}

#[derive(Debug, Clone)]
enum RawTokenKind {
    Word(String),
    Quoted(String),
}

#[derive(Debug, Clone)]
struct ExprToken {
    kind: ExprTokenKind,
    column: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ExprTokenKind {
    And,
    Or,
    Not,
    LParen,
    RParen,
    Eq,
    Lt,
    Gt,
    Word(String),
}

impl ExprTokenKind {
    fn describe(&self) -> String {
        match self {
            ExprTokenKind::And => "&&".to_owned(),
            ExprTokenKind::Or => "||".to_owned(),
            ExprTokenKind::Not => "!".to_owned(),
            ExprTokenKind::LParen => "(".to_owned(),
            ExprTokenKind::RParen => ")".to_owned(),
            ExprTokenKind::Eq => "=".to_owned(),
            ExprTokenKind::Lt => "<".to_owned(),
            ExprTokenKind::Gt => ">".to_owned(),
            ExprTokenKind::Word(word) => format!("'{word}'"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IntParse {
    Value(i64),
    Overflow,
    NotInteger,
}

fn parse_decimal_integer(text: &str) -> IntParse {
    let bytes = text.as_bytes();
    if bytes.is_empty() {
        return IntParse::NotInteger;
    }
    let digits = if bytes[0] == b'-' { 1 } else { 0 };
    if digits == bytes.len() {
        return IntParse::NotInteger;
    }
    if !bytes[digits..].iter().all(u8::is_ascii_digit) {
        return IntParse::NotInteger;
    }
    match text.parse::<i64>() {
        Ok(value) => IntParse::Value(value),
        Err(_) => IntParse::Overflow,
    }
}

fn ascii_strip_prefix<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let prefix_bytes = prefix.as_bytes();
    if text.len() < prefix_bytes.len() {
        return None;
    }
    if !text.as_bytes()[..prefix_bytes.len()].eq_ignore_ascii_case(prefix_bytes) {
        return None;
    }
    Some(&text[prefix_bytes.len()..])
}

fn is_ascii_space(ch: char) -> bool {
    ch == ' ' || ch == '\t'
}

fn is_expr_operator_char(ch: char) -> bool {
    matches!(ch, '(' | ')' | '!' | '=' | '<' | '>' | '&' | '|')
}

/// Split the first whitespace-delimited word from `text`.
///
/// `text` has no leading whitespace. Returns `(head, rest, rest_offset_chars)`.
/// `rest` has leading whitespace removed. `rest_offset_chars` is the zero-based
/// character offset of `rest` in `text`.
fn split_first_word(text: &str) -> (&str, &str, usize) {
    let head_end = text
        .char_indices()
        .find(|(_, ch)| is_ascii_space(*ch) || ch.is_whitespace())
        .map(|(index, _)| index)
        .unwrap_or(text.len());
    let head = &text[..head_end];
    let after_head = &text[head_end..];
    let rest = after_head.trim_start_matches(is_ascii_space);
    let offset_bytes = text.len() - rest.len();
    let offset_chars = text[..offset_bytes].chars().count();
    (head, rest, offset_chars)
}

fn tokenize_statement(text: &str, base_col: usize) -> (Vec<RawToken>, Vec<(usize, String)>) {
    let chars: Vec<char> = text.chars().collect();
    let mut tokens = Vec::new();
    let mut errors = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        if is_ascii_space(chars[index]) {
            index += 1;
            continue;
        }
        let token_start = index;
        let column = base_col + token_start;
        if chars[index] == '"' {
            index += 1;
            let mut content = String::new();
            let mut closed = false;
            while index < chars.len() {
                let ch = chars[index];
                if ch == '"' {
                    closed = true;
                    index += 1;
                    break;
                }
                content.push(ch);
                index += 1;
            }
            if !closed {
                errors.push((column, "unterminated string literal".to_owned()));
            } else if index < chars.len() && !is_ascii_space(chars[index]) {
                errors.push((
                    base_col + index,
                    "expected whitespace after quoted string".to_owned(),
                ));
            }
            tokens.push(RawToken {
                kind: RawTokenKind::Quoted(content),
                column,
            });
        } else {
            let mut word = String::new();
            let mut reported_quote = false;
            while index < chars.len() && !is_ascii_space(chars[index]) {
                let ch = chars[index];
                if ch == '"' {
                    if !reported_quote {
                        errors.push((
                            base_col + index,
                            "unexpected '\"' inside unquoted token".to_owned(),
                        ));
                        reported_quote = true;
                    }
                } else {
                    word.push(ch);
                }
                index += 1;
            }
            tokens.push(RawToken {
                kind: RawTokenKind::Word(word),
                column,
            });
        }
    }
    (tokens, errors)
}

fn tokenize_expression(
    text: &str,
    base_col: usize,
    line: usize,
    file: Option<&str>,
) -> (Vec<ExprToken>, Vec<ParseError>) {
    let chars: Vec<char> = text.chars().collect();
    let mut tokens = Vec::new();
    let mut errors = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        if ch.is_whitespace() {
            index += 1;
            continue;
        }
        let column = base_col + index;
        match ch {
            '&' => {
                if index + 1 < chars.len() && chars[index + 1] == '&' {
                    tokens.push(ExprToken {
                        kind: ExprTokenKind::And,
                        column,
                    });
                    index += 2;
                } else {
                    errors.push(make_error(
                        file,
                        line,
                        column,
                        "unexpected '&'; use '&&' for logical AND",
                    ));
                    index += 1;
                }
                continue;
            }
            '|' => {
                if index + 1 < chars.len() && chars[index + 1] == '|' {
                    tokens.push(ExprToken {
                        kind: ExprTokenKind::Or,
                        column,
                    });
                    index += 2;
                } else {
                    errors.push(make_error(
                        file,
                        line,
                        column,
                        "unexpected '|'; use '||' for logical OR",
                    ));
                    index += 1;
                }
                continue;
            }
            '!' => {
                tokens.push(ExprToken {
                    kind: ExprTokenKind::Not,
                    column,
                });
                index += 1;
                continue;
            }
            '(' => {
                tokens.push(ExprToken {
                    kind: ExprTokenKind::LParen,
                    column,
                });
                index += 1;
                continue;
            }
            ')' => {
                tokens.push(ExprToken {
                    kind: ExprTokenKind::RParen,
                    column,
                });
                index += 1;
                continue;
            }
            '=' => {
                tokens.push(ExprToken {
                    kind: ExprTokenKind::Eq,
                    column,
                });
                index += 1;
                continue;
            }
            '<' => {
                tokens.push(ExprToken {
                    kind: ExprTokenKind::Lt,
                    column,
                });
                index += 1;
                continue;
            }
            '>' => {
                tokens.push(ExprToken {
                    kind: ExprTokenKind::Gt,
                    column,
                });
                index += 1;
                continue;
            }
            _ => {}
        }

        let mut word = String::new();
        while index < chars.len() {
            let current = chars[index];
            if current.is_whitespace() || is_expr_operator_char(current) {
                if current == '!'
                    && !word.is_empty()
                    && index + 1 < chars.len()
                    && !chars[index + 1].is_whitespace()
                    && !is_expr_operator_char(chars[index + 1])
                {
                    word.push('!');
                    index += 1;
                    continue;
                }
                break;
            }
            word.push(current);
            index += 1;
        }
        if !word.is_empty() {
            tokens.push(ExprToken {
                kind: ExprTokenKind::Word(word),
                column,
            });
        } else {
            // Defensive guard: consume one character so the loop must progress.
            index += 1;
        }
    }
    (tokens, errors)
}

fn parse_expression_text(
    text: &str,
    line: usize,
    base_col: usize,
    file: Option<&str>,
) -> (Expr, Vec<ParseError>) {
    let (tokens, mut lex_errors) = tokenize_expression(text, base_col, line, file);
    if tokens.is_empty() {
        lex_errors.push(make_error(
            file,
            line,
            base_col,
            "condition requires an expression",
        ));
        return (Expr::Atom(String::new()), lex_errors);
    }
    let eof_col = base_col + text.chars().count();
    let mut parser = ExprParser {
        file,
        line,
        eof_col,
        tokens: &tokens,
        pos: 0,
        errors: Vec::new(),
    };
    let expr = parser.parse_or();
    if let Some(token) = parser.peek().cloned() {
        parser.error(
            token.column,
            format!("unexpected token {} in condition", token.kind.describe()),
        );
    }
    lex_errors.extend(parser.errors);
    (expr, lex_errors)
}

struct ExprParser<'a> {
    file: Option<&'a str>,
    line: usize,
    eof_col: usize,
    tokens: &'a [ExprToken],
    pos: usize,
    errors: Vec<ParseError>,
}

impl<'a> ExprParser<'a> {
    fn peek(&self) -> Option<&ExprToken> {
        self.tokens.get(self.pos)
    }

    fn advance(&mut self) {
        if self.pos < self.tokens.len() {
            self.pos += 1;
        }
    }

    fn error(&mut self, column: usize, message: impl Into<String>) {
        self.errors
            .push(make_error(self.file, self.line, column, message));
    }

    fn parse_or(&mut self) -> Expr {
        let mut left = self.parse_and();
        while matches!(
            self.peek().map(|token| &token.kind),
            Some(ExprTokenKind::Or)
        ) {
            self.advance();
            let right = self.parse_and();
            left = Expr::Or(Box::new(left), Box::new(right));
        }
        left
    }

    fn parse_and(&mut self) -> Expr {
        let mut left = self.parse_not();
        while matches!(
            self.peek().map(|token| &token.kind),
            Some(ExprTokenKind::And)
        ) {
            self.advance();
            let right = self.parse_not();
            left = Expr::And(Box::new(left), Box::new(right));
        }
        left
    }

    fn parse_not(&mut self) -> Expr {
        if matches!(
            self.peek().map(|token| &token.kind),
            Some(ExprTokenKind::Not)
        ) {
            self.advance();
            let inner = self.parse_not();
            return Expr::Not(Box::new(inner));
        }
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> Expr {
        let Some(token) = self.peek().cloned() else {
            self.error(self.eof_col, "expected condition expression");
            return Expr::Atom(String::new());
        };
        match token.kind {
            ExprTokenKind::LParen => {
                self.advance();
                let inner = self.parse_or();
                if matches!(
                    self.peek().map(|token| &token.kind),
                    Some(ExprTokenKind::RParen)
                ) {
                    self.advance();
                } else {
                    let column = self
                        .peek()
                        .map(|token| token.column)
                        .unwrap_or(self.eof_col);
                    self.error(column, "expected ')' to close '('");
                }
                inner
            }
            ExprTokenKind::Word(word) => {
                self.advance();
                let op = match self.peek().map(|token| &token.kind) {
                    Some(ExprTokenKind::Eq) => Some(CompareOp::Eq),
                    Some(ExprTokenKind::Lt) => Some(CompareOp::Lt),
                    Some(ExprTokenKind::Gt) => Some(CompareOp::Gt),
                    _ => None,
                };
                if let Some(op) = op {
                    self.advance();
                    let right = self.parse_comparison_value();
                    Expr::Compare {
                        left: word,
                        op,
                        right,
                    }
                } else {
                    Expr::Atom(word)
                }
            }
            _ => {
                let column = token.column;
                self.error(
                    column,
                    format!("expected condition atom, found {}", token.kind.describe()),
                );
                if !matches!(token.kind, ExprTokenKind::RParen) {
                    self.advance();
                }
                Expr::Atom(String::new())
            }
        }
    }

    fn parse_comparison_value(&mut self) -> i64 {
        let Some(token) = self.peek().cloned() else {
            self.error(self.eof_col, "expected integer after comparison operator");
            return 0;
        };
        match token.kind {
            ExprTokenKind::Word(word) => {
                self.advance();
                match parse_decimal_integer(&word) {
                    IntParse::Value(value) => value,
                    IntParse::Overflow => {
                        self.error(
                            token.column,
                            format!("integer literal '{word}' is out of range"),
                        );
                        0
                    }
                    IntParse::NotInteger => {
                        self.error(
                            token.column,
                            format!("expected integer after comparison operator, found '{word}'"),
                        );
                        0
                    }
                }
            }
            ExprTokenKind::RParen => {
                self.error(token.column, "expected integer after comparison operator");
                0
            }
            _ => {
                self.error(
                    token.column,
                    format!(
                        "expected integer after comparison operator, found {}",
                        token.kind.describe()
                    ),
                );
                self.advance();
                0
            }
        }
    }
}

struct Parser<'a> {
    file: Option<&'a str>,
    lines: Vec<CodeLine<'a>>,
    pos: usize,
    total_lines: usize,
    errors: Vec<ParseError>,
    saw_setup: bool,
}

impl<'a> Parser<'a> {
    fn push_error(&mut self, line: usize, column: usize, message: impl Into<String>) {
        self.errors
            .push(make_error(self.file, line, column, message));
    }

    fn current_location(&self) -> (usize, usize) {
        match self.lines.get(self.pos) {
            Some(line) => (line.number, line.base_col),
            None => (self.total_lines, 1),
        }
    }

    fn eof_column(&self, line: CodeLine<'_>) -> usize {
        line.base_col + line.text.chars().count()
    }

    fn parse_file(&mut self) -> Script {
        let mut blocks = Vec::new();
        while self.pos < self.lines.len() {
            let line = self.lines[self.pos];
            let (head, rest, rest_offset) = split_first_word(line.text);
            let keyword = head.to_ascii_lowercase();
            match keyword.as_str() {
                "setup" => {
                    if self.saw_setup {
                        self.push_error(
                            line.number,
                            line.base_col,
                            "duplicate SETUP block in one script",
                        );
                    } else {
                        self.saw_setup = true;
                    }
                    if !rest.is_empty() {
                        self.push_error(
                            line.number,
                            line.base_col + rest_offset,
                            "SETUP takes no arguments",
                        );
                    }
                    self.pos += 1;
                    let body = self.parse_body();
                    self.expect_closing_keyword("end", "SETUP", line.number);
                    blocks.push(Block {
                        kind: BlockKind::Setup,
                        line: line.number,
                        body,
                    });
                }
                "vig" => {
                    blocks.push(self.parse_vig_block(line, rest, rest_offset));
                }
                _ => {
                    let message = if is_boundary_keyword(&keyword) {
                        format!("unexpected '{head}' at top level; expected SETUP or VIG")
                    } else {
                        format!("statement '{head}' is outside any SETUP or VIG block")
                    };
                    self.push_error(line.number, line.base_col, message);
                    self.pos += 1;
                }
            }
        }
        Script { blocks }
    }

    fn parse_vig_block(&mut self, line: CodeLine<'_>, rest: &str, rest_offset: usize) -> Block {
        self.pos += 1;
        let name_column = line.base_col + rest_offset;
        let (name, condition_text, condition_offset) = split_first_word(rest);
        if name.is_empty() {
            self.push_error(
                line.number,
                name_column,
                "VIG requires a vignette name and a condition",
            );
        } else if name.starts_with('"') {
            self.push_error(
                line.number,
                name_column,
                "VIG name must be an unquoted word",
            );
        }
        let condition_column = line.base_col + rest_offset + condition_offset;
        let condition = if condition_text.is_empty() {
            self.push_error(
                line.number,
                if name.is_empty() {
                    name_column
                } else {
                    self.eof_column(line)
                },
                "VIG requires a condition expression after the vignette name",
            );
            Expr::Atom(String::new())
        } else {
            self.parse_condition(condition_text, line.number, condition_column)
        };
        let body = self.parse_body();
        self.expect_closing_keyword("end", "VIG", line.number);
        Block {
            kind: BlockKind::Vig {
                name: name.to_ascii_lowercase(),
                source_name: name.to_owned(),
                condition,
            },
            line: line.number,
            body,
        }
    }

    fn parse_body(&mut self) -> Vec<Statement> {
        let mut body = Vec::new();
        while self.pos < self.lines.len() {
            let line = self.lines[self.pos];
            let (head, _, _) = split_first_word(line.text);
            let keyword = head.to_ascii_lowercase();
            if is_boundary_keyword(&keyword) {
                break;
            }
            body.push(self.parse_one_statement());
        }
        body
    }

    fn parse_one_statement(&mut self) -> Statement {
        let line = self.lines[self.pos];
        let (head, _, _) = split_first_word(line.text);
        match head.to_ascii_lowercase().as_str() {
            "if" => self.parse_if(),
            "while" => self.parse_while(),
            "switch" => self.parse_switch(),
            _ => self.parse_simple_statement(),
        }
    }

    fn parse_simple_statement(&mut self) -> Statement {
        let line = self.lines[self.pos];
        self.pos += 1;
        let (tokens, token_errors) = tokenize_statement(line.text, line.base_col);
        for (column, message) in token_errors {
            self.push_error(line.number, column, message);
        }
        let (source_name, args) = match tokens.split_first() {
            Some((first, rest)) => {
                let source_name = match &first.kind {
                    RawTokenKind::Word(word) => word.clone(),
                    RawTokenKind::Quoted(_) => {
                        self.push_error(
                            line.number,
                            first.column,
                            "command name cannot be a quoted string",
                        );
                        String::new()
                    }
                };
                let mut args = Vec::with_capacity(rest.len());
                for token in rest {
                    match &token.kind {
                        RawTokenKind::Quoted(text) => {
                            args.push(Argument::String(text.clone()));
                        }
                        RawTokenKind::Word(word) => match parse_decimal_integer(word) {
                            IntParse::Value(value) => args.push(Argument::Int(value)),
                            IntParse::Overflow => {
                                self.push_error(
                                    line.number,
                                    token.column,
                                    format!("integer literal '{word}' is out of range"),
                                );
                                args.push(Argument::Word(word.clone()));
                            }
                            IntParse::NotInteger => {
                                args.push(Argument::Word(word.clone()));
                            }
                        },
                    }
                }
                (source_name, args)
            }
            None => {
                self.push_error(line.number, line.base_col, "expected a command name");
                (String::new(), Vec::new())
            }
        };
        Statement::Command(Command {
            name: source_name.to_ascii_lowercase(),
            source_name,
            args,
            line: line.number,
        })
    }

    fn parse_if(&mut self) -> Statement {
        let line = self.lines[self.pos];
        self.pos += 1;
        let (_, rest, rest_offset) = split_first_word(line.text);
        let rest_column = line.base_col + rest_offset;
        let condition = if rest.is_empty() {
            self.push_error(
                line.number,
                self.eof_column(line),
                "IF requires a condition expression",
            );
            Expr::Atom(String::new())
        } else {
            self.parse_condition(rest, line.number, rest_column)
        };
        let then_branch = self.parse_body();
        let mut else_branch = None;
        if self.pos < self.lines.len() {
            let current = self.lines[self.pos];
            let (head, current_rest, current_rest_offset) = split_first_word(current.text);
            if head.eq_ignore_ascii_case("else") {
                if !current_rest.is_empty() {
                    self.push_error(
                        current.number,
                        current.base_col + current_rest_offset,
                        "ELSE takes no arguments",
                    );
                }
                self.pos += 1;
                else_branch = Some(self.parse_body());
            }
        }
        self.expect_closing_keyword("endif", "IF", line.number);
        Statement::If {
            condition,
            then_branch,
            else_branch,
            line: line.number,
        }
    }

    fn parse_while(&mut self) -> Statement {
        let line = self.lines[self.pos];
        self.pos += 1;
        let (_, rest, rest_offset) = split_first_word(line.text);
        let rest_column = line.base_col + rest_offset;
        let condition = if rest.is_empty() {
            self.push_error(
                line.number,
                self.eof_column(line),
                "WHILE requires a condition expression",
            );
            Expr::Atom(String::new())
        } else {
            self.parse_condition(rest, line.number, rest_column)
        };
        let body = self.parse_body();
        self.expect_closing_keyword("endwhile", "WHILE", line.number);
        Statement::While {
            condition,
            body,
            line: line.number,
        }
    }

    fn parse_switch(&mut self) -> Statement {
        let line = self.lines[self.pos];
        self.pos += 1;
        let (_, rest, rest_offset) = split_first_word(line.text);
        let rest_column = line.base_col + rest_offset;
        let expression = if rest.is_empty() {
            self.push_error(
                line.number,
                self.eof_column(line),
                "SWITCH requires a switch expression",
            );
            SwitchExpr::Atom(String::new())
        } else {
            self.parse_switch_expression(rest, line.number, rest_column)
        };

        let mut cases = Vec::new();
        let mut default = None;
        loop {
            if self.pos >= self.lines.len() {
                let (line_no, column) = self.current_location();
                self.push_error(
                    line_no,
                    column,
                    format!(
                        "expected ENDSWITCH to close SWITCH block opened at line {}",
                        line.number
                    ),
                );
                break;
            }
            let current = self.lines[self.pos];
            let (head, current_rest, current_rest_offset) = split_first_word(current.text);
            let keyword = head.to_ascii_lowercase();
            match keyword.as_str() {
                "case" => {
                    if default.is_some() {
                        self.push_error(
                            current.number,
                            current.base_col,
                            "CASE is not allowed after DEFAULT in the same SWITCH",
                        );
                    }
                    self.pos += 1;
                    let label = self.parse_case_label(current, current_rest, current_rest_offset);
                    let body = self.parse_body();
                    cases.push(SwitchCase {
                        label,
                        line: current.number,
                        body,
                    });
                }
                "default" => {
                    if !current_rest.is_empty() {
                        self.push_error(
                            current.number,
                            current.base_col + current_rest_offset,
                            "DEFAULT takes no arguments",
                        );
                    }
                    let duplicate = default.is_some();
                    if duplicate {
                        self.push_error(
                            current.number,
                            current.base_col,
                            "duplicate DEFAULT in the same SWITCH",
                        );
                    }
                    self.pos += 1;
                    let body = self.parse_body();
                    if !duplicate {
                        default = Some(SwitchDefault {
                            line: current.number,
                            body,
                        });
                    }
                }
                "endswitch" => {
                    if !current_rest.is_empty() {
                        self.push_error(
                            current.number,
                            current.base_col + current_rest_offset,
                            "ENDSWITCH takes no arguments",
                        );
                    }
                    self.pos += 1;
                    break;
                }
                _ if is_boundary_keyword(&keyword) => {
                    self.push_error(
                        current.number,
                        current.base_col,
                        format!(
                            "expected ENDSWITCH to close SWITCH block opened at line {} before '{head}'",
                            line.number
                        ),
                    );
                    break;
                }
                _ => {
                    self.push_error(
                        current.number,
                        current.base_col,
                        format!("SWITCH body requires CASE, DEFAULT, or ENDSWITCH before '{head}'"),
                    );
                    let _ = self.parse_one_statement();
                }
            }
        }
        Statement::Switch {
            expression,
            cases,
            default,
            line: line.number,
        }
    }

    fn parse_case_label(&mut self, line: CodeLine<'_>, rest: &str, rest_offset: usize) -> i64 {
        let label_column = line.base_col + rest_offset;
        let (label_text, extra, extra_offset) = split_first_word(rest);
        if label_text.is_empty() {
            self.push_error(
                line.number,
                self.eof_column(line),
                "CASE requires a non-negative integer label",
            );
            return 0;
        }
        let label = match parse_decimal_integer(label_text) {
            IntParse::Value(value) if value >= 0 => value,
            IntParse::Value(_) => {
                self.push_error(
                    line.number,
                    label_column,
                    format!("CASE label must be a non-negative integer, found '{label_text}'"),
                );
                0
            }
            IntParse::Overflow => {
                self.push_error(
                    line.number,
                    label_column,
                    format!("CASE label '{label_text}' is out of range"),
                );
                0
            }
            IntParse::NotInteger => {
                self.push_error(
                    line.number,
                    label_column,
                    format!("CASE label must be a non-negative integer, found '{label_text}'"),
                );
                0
            }
        };
        if !extra.is_empty() {
            self.push_error(
                line.number,
                line.base_col + rest_offset + extra_offset,
                "CASE takes exactly one label",
            );
        }
        label
    }

    fn parse_switch_expression(&mut self, rest: &str, line: usize, base_col: usize) -> SwitchExpr {
        let (token, extra, extra_offset) = split_first_word(rest);
        if !extra.is_empty() {
            self.push_error(
                line,
                base_col + extra_offset,
                "SWITCH takes a single expression",
            );
        }
        if token.starts_with('"') {
            self.push_error(
                line,
                base_col,
                "SWITCH expression cannot be a quoted string",
            );
            return SwitchExpr::Atom(token.to_owned());
        }
        if token.eq_ignore_ascii_case("choice") {
            return SwitchExpr::Choice;
        }
        if let Some(count) = ascii_strip_prefix(token, "rand-") {
            match parse_decimal_integer(count) {
                IntParse::Value(value) if value >= 0 => return SwitchExpr::Rand(value),
                IntParse::Value(_) => {
                    self.push_error(
                        line,
                        base_col,
                        format!("RAND switch count must be non-negative, found '{count}'"),
                    );
                    return SwitchExpr::Atom(token.to_owned());
                }
                IntParse::Overflow => {
                    self.push_error(
                        line,
                        base_col,
                        format!("RAND switch count '{count}' is out of range"),
                    );
                    return SwitchExpr::Atom(token.to_owned());
                }
                IntParse::NotInteger => {
                    self.push_error(
                        line,
                        base_col,
                        "RAND switch expression requires an integer count",
                    );
                    return SwitchExpr::Atom(token.to_owned());
                }
            }
        }
        if let Some(flag) = ascii_strip_prefix(token, "flag-") {
            if flag.is_empty() {
                self.push_error(
                    line,
                    base_col,
                    "FLAG switch expression requires a variable name",
                );
                return SwitchExpr::Atom(token.to_owned());
            }
            return SwitchExpr::Flag(flag.to_owned());
        }
        SwitchExpr::Atom(token.to_owned())
    }

    fn parse_condition(&mut self, text: &str, line: usize, base_col: usize) -> Expr {
        let (expr, errors) = parse_expression_text(text, line, base_col, self.file);
        self.errors.extend(errors);
        expr
    }

    fn expect_closing_keyword(&mut self, expected: &str, block_name: &str, open_line: usize) {
        if self.pos >= self.lines.len() {
            let (line_no, column) = self.current_location();
            self.push_error(
                line_no,
                column,
                format!(
                    "expected {} to close {} block opened at line {open_line}",
                    expected.to_ascii_uppercase(),
                    block_name
                ),
            );
            return;
        }
        let line = self.lines[self.pos];
        let (head, rest, rest_offset) = split_first_word(line.text);
        if head.eq_ignore_ascii_case(expected) {
            if !rest.is_empty() {
                self.push_error(
                    line.number,
                    line.base_col + rest_offset,
                    format!("{} takes no arguments", expected.to_ascii_uppercase()),
                );
            }
            self.pos += 1;
        } else {
            self.push_error(
                line.number,
                line.base_col,
                format!(
                    "expected {} to close {} block opened at line {open_line}, found '{head}'",
                    expected.to_ascii_uppercase(),
                    block_name
                ),
            );
        }
    }
}

fn is_boundary_keyword(keyword: &str) -> bool {
    matches!(
        keyword,
        "setup" | "vig" | "end" | "else" | "endif" | "endwhile" | "case" | "default" | "endswitch"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn parse_ok(source: &str) -> Script {
        match parse_script(source) {
            Ok(script) => script,
            Err(errors) => panic!("unexpected parse errors: {errors:#?}"),
        }
    }

    fn parse_err(source: &str) -> Vec<ParseError> {
        match parse_script(source) {
            Ok(script) => panic!("expected parse errors, got {script:#?}"),
            Err(errors) => errors,
        }
    }

    fn command_statement(statement: &Statement) -> &Command {
        match statement {
            Statement::Command(command) => command,
            other => panic!("expected Command statement, got {other:#?}"),
        }
    }

    #[test]
    fn parses_empty_script() {
        assert_eq!(parse_ok(""), Script::default());
        assert_eq!(parse_ok("   \r\n\t\r\n"), Script::default());
    }

    #[test]
    fn parses_setup_and_vig_blocks_with_line_numbers() {
        let source = "\
SETUP
\tAdd gt_FLAG
END
VIG TempSetup FALSE
\tWait 100
END
";
        let script = parse_ok(source);
        assert_eq!(script.blocks.len(), 2);
        let setup = &script.blocks[0];
        assert_eq!(setup.line, 1);
        assert_eq!(setup.kind, BlockKind::Setup);
        assert_eq!(setup.body.len(), 1);
        let add = command_statement(&setup.body[0]);
        assert_eq!(add.name, "add");
        assert_eq!(add.source_name, "Add");
        assert_eq!(add.line, 2);
        assert_eq!(add.args, vec![Argument::Word("gt_FLAG".to_owned())]);

        let vig = &script.blocks[1];
        assert_eq!(vig.line, 4);
        match &vig.kind {
            BlockKind::Vig {
                name,
                source_name,
                condition,
            } => {
                assert_eq!(name, "tempsetup");
                assert_eq!(source_name, "TempSetup");
                assert_eq!(condition, &Expr::Atom("FALSE".to_owned()));
            }
            other => panic!("expected VIG block, got {other:#?}"),
        }
        assert_eq!(vig.body.len(), 1);
    }

    #[test]
    fn parses_if_else_endif_and_nesting() {
        let source = "\
VIG Test FALSE
\tIF !gt_A
\t\tAdd gt_B
\tELSE
\t\tIF gt_C
\t\t\tRemove gt_D
\t\tENDIF
\tENDIF
END
";
        let script = parse_ok(source);
        let body = &script.blocks[0].body;
        assert_eq!(body.len(), 1);
        match &body[0] {
            Statement::If {
                condition,
                then_branch,
                else_branch,
                line,
            } => {
                assert_eq!(*line, 2);
                assert_eq!(
                    condition,
                    &Expr::Not(Box::new(Expr::Atom("gt_A".to_owned())))
                );
                assert_eq!(then_branch.len(), 1);
                assert_eq!(command_statement(&then_branch[0]).name, "add");
                let else_branch = else_branch.as_ref().expect("else branch");
                assert_eq!(else_branch.len(), 1);
                match &else_branch[0] {
                    Statement::If {
                        line,
                        then_branch,
                        else_branch,
                        ..
                    } => {
                        assert_eq!(*line, 5);
                        assert_eq!(then_branch.len(), 1);
                        assert!(else_branch.is_none());
                    }
                    other => panic!("expected nested IF, got {other:#?}"),
                }
            }
            other => panic!("expected IF, got {other:#?}"),
        }
    }

    #[test]
    fn parses_while_endwhile_and_lowercase_keywords() {
        let source = "\
setup
\twhile !MenuExit
\t\twait 10
\tendwhile
end
";
        let script = parse_ok(source);
        assert_eq!(script.blocks.len(), 1);
        let body = &script.blocks[0].body;
        assert_eq!(body.len(), 1);
        match &body[0] {
            Statement::While {
                condition,
                body,
                line,
            } => {
                assert_eq!(*line, 2);
                assert_eq!(
                    condition,
                    &Expr::Not(Box::new(Expr::Atom("MenuExit".to_owned())))
                );
                assert_eq!(body.len(), 1);
                assert_eq!(command_statement(&body[0]).name, "wait");
            }
            other => panic!("expected WHILE, got {other:#?}"),
        }
    }

    #[test]
    fn parses_switch_cases_default_and_empty_bodies() {
        let source = "\
VIG Test FALSE
\tSWITCH RAND-3
\tCASE 0
\t\tAdd a
\tCASE 1
\tCASE 2
\t\tRemove b
\tDEFAULT
\t\tSet x 1
\tENDSWITCH
END
";
        let script = parse_ok(source);
        match &script.blocks[0].body[0] {
            Statement::Switch {
                expression,
                cases,
                default,
                line,
            } => {
                assert_eq!(*line, 2);
                assert_eq!(expression, &SwitchExpr::Rand(3));
                assert_eq!(cases.len(), 3);
                assert_eq!(cases[0].label, 0);
                assert_eq!(cases[0].line, 3);
                assert_eq!(cases[0].body.len(), 1);
                assert_eq!(cases[1].label, 1);
                assert!(cases[1].body.is_empty());
                assert_eq!(cases[2].label, 2);
                assert_eq!(cases[2].body.len(), 1);
                let default = default.as_ref().expect("default clause");
                assert_eq!(default.line, 8);
                assert_eq!(default.body.len(), 1);
            }
            other => panic!("expected SWITCH, got {other:#?}"),
        }
    }

    #[test]
    fn parses_all_switch_expression_forms_case_insensitively() {
        let source = "\
VIG Test FALSE
SWITCH choice
ENDSWITCH
END
VIG Test2 FALSE
SWITCH CHOICE
ENDSWITCH
END
VIG Test3 FALSE
SWITCH RAND-6
ENDSWITCH
END
VIG Test4 FALSE
SWITCH rand-6
ENDSWITCH
END
VIG Test5 FALSE
SWITCH FLAG-gt_ALVARIS_TRAP_TIMER
ENDSWITCH
END
VIG Test6 FALSE
SWITCH flag-gt_ALVARIS_TRAP_TIMER
ENDSWITCH
END
VIG Test7 FALSE
SWITCH SomeOtherForm
ENDSWITCH
END
";
        let script = parse_ok(source);
        let exprs: Vec<SwitchExpr> = script
            .blocks
            .iter()
            .map(|block| match &block.body[0] {
                Statement::Switch { expression, .. } => expression.clone(),
                other => panic!("expected SWITCH, got {other:#?}"),
            })
            .collect();
        assert_eq!(
            exprs,
            vec![
                SwitchExpr::Choice,
                SwitchExpr::Choice,
                SwitchExpr::Rand(6),
                SwitchExpr::Rand(6),
                SwitchExpr::Flag("gt_ALVARIS_TRAP_TIMER".to_owned()),
                SwitchExpr::Flag("gt_ALVARIS_TRAP_TIMER".to_owned()),
                SwitchExpr::Atom("SomeOtherForm".to_owned()),
            ]
        );
    }

    #[test]
    fn parses_command_arguments_and_symbol_identifiers() {
        let source = "\
VIG Test FALSE
\tPlaceC p CHAR pPOS mcap
\tSet xp_BONUS -100
\tAddTo gg_BELL_RINGS -1
\tMessage \"Let's go to work... #1\" 10
\tAwardOb P bloodmaster \"Pigeon Wings #1.wav\"
\tGold+ P 1500
\tGold- P 1
\tAddDoorKey voc!_bar IG_78#.WAV
\tSetMsg \"\" 0
END
";
        let script = parse_ok(source);
        let body = &script.blocks[0].body;
        let set = command_statement(&body[1]);
        assert_eq!(
            set.args,
            vec![Argument::Word("xp_BONUS".to_owned()), Argument::Int(-100)]
        );
        let add_to = command_statement(&body[2]);
        assert_eq!(
            add_to.args,
            vec![
                Argument::Word("gg_BELL_RINGS".to_owned()),
                Argument::Int(-1)
            ]
        );
        let message = command_statement(&body[3]);
        assert_eq!(
            message.args,
            vec![
                Argument::String("Let's go to work... #1".to_owned()),
                Argument::Int(10)
            ]
        );
        let award = command_statement(&body[4]);
        assert_eq!(
            award.args,
            vec![
                Argument::Word("P".to_owned()),
                Argument::Word("bloodmaster".to_owned()),
                Argument::String("Pigeon Wings #1.wav".to_owned())
            ]
        );
        let gold_plus = command_statement(&body[5]);
        assert_eq!(gold_plus.name, "gold+");
        assert_eq!(gold_plus.source_name, "Gold+");
        let gold_minus = command_statement(&body[6]);
        assert_eq!(gold_minus.name, "gold-");
        assert_eq!(gold_minus.source_name, "Gold-");
        let door_key = command_statement(&body[7]);
        assert_eq!(
            door_key.args,
            vec![
                Argument::Word("voc!_bar".to_owned()),
                Argument::Word("IG_78#.WAV".to_owned())
            ]
        );
        let empty_string = command_statement(&body[8]);
        assert_eq!(
            empty_string.args,
            vec![Argument::String(String::new()), Argument::Int(0)]
        );
    }

    #[test]
    fn command_and_keyword_matching_is_case_insensitive() {
        let source = "\
vig MyVig false
\tiF !gt_A
\t\tPlAcEc P pPOS
\t\tCAMCUT cam3
\tElse
\t\tRunS Foo
\tEndIf
end
";
        let script = parse_ok(source);
        match &script.blocks[0].kind {
            BlockKind::Vig {
                name,
                source_name,
                condition,
            } => {
                assert_eq!(name, "myvig");
                assert_eq!(source_name, "MyVig");
                assert_eq!(condition, &Expr::Atom("false".to_owned()));
            }
            other => panic!("expected VIG, got {other:#?}"),
        }
        match &script.blocks[0].body[0] {
            Statement::If {
                then_branch,
                else_branch,
                ..
            } => {
                assert_eq!(command_statement(&then_branch[0]).name, "placec");
                assert_eq!(command_statement(&then_branch[1]).name, "camcut");
                let else_branch = else_branch.as_ref().unwrap();
                assert_eq!(command_statement(&else_branch[0]).name, "runs");
            }
            other => panic!("expected IF, got {other:#?}"),
        }
    }

    #[test]
    fn ignores_comments_blank_lines_and_legacy_directives() {
        let source = "\
// leading comment
//// banner
\t
SETUP
\t// commented command
\t<< PlaySFXPerson ?bloodkin?scream?.wav CAP_BK_1 >>
\tREM *** legacy directive ***
\trem lower case directive
\tWait 100
\tRemove gt_X
END
";
        let script = parse_ok(source);
        assert_eq!(script.blocks.len(), 1);
        assert_eq!(script.blocks[0].line, 4);
        let body = &script.blocks[0].body;
        assert_eq!(body.len(), 2);
        assert_eq!(command_statement(&body[0]).name, "wait");
        assert_eq!(command_statement(&body[0]).line, 9);
        assert_eq!(command_statement(&body[1]).name, "remove");
        assert_eq!(command_statement(&body[1]).line, 10);
    }

    #[test]
    fn handles_lf_and_crlf_line_endings() {
        let lf = "SETUP\n\tWait 100\nEND\n";
        let crlf = "SETUP\r\n\tWait 100\r\nEND\r\n";
        assert_eq!(parse_ok(lf), parse_ok(crlf));

        let errors = parse_err("IF\n");
        assert_eq!(errors[0].line, 1);
        let errors_crlf = parse_err("IF\r\n");
        assert_eq!(errors_crlf[0].line, 1);
    }

    #[test]
    fn parses_condition_expression_precedence_and_operators() {
        let source = "\
VIG Test FALSE
IF a || b && c
ENDIF
IF (a || b) && !c
ENDIF
IF !gt_X=1 && gg_P1<4 && hp_Y>10
ENDIF
IF !(TENSEC || (FIVESEC && gt_CHOPPY_WIND)) && gd_WEATHER_TYPE
ENDIF
IF INAREA-P-behind-bar && MSG-iDISARM && ISDEAD-RR_GARD_G_1
ENDIF
END
";
        let script = parse_ok(source);
        let conditions: Vec<&Expr> = script.blocks[0]
            .body
            .iter()
            .map(|statement| match statement {
                Statement::If { condition, .. } => condition,
                other => panic!("expected IF, got {other:#?}"),
            })
            .collect();
        assert_eq!(conditions.len(), 5);

        assert_eq!(
            conditions[0],
            &Expr::Or(
                Box::new(Expr::Atom("a".to_owned())),
                Box::new(Expr::And(
                    Box::new(Expr::Atom("b".to_owned())),
                    Box::new(Expr::Atom("c".to_owned()))
                ))
            )
        );
        assert_eq!(
            conditions[1],
            &Expr::And(
                Box::new(Expr::Or(
                    Box::new(Expr::Atom("a".to_owned())),
                    Box::new(Expr::Atom("b".to_owned()))
                )),
                Box::new(Expr::Not(Box::new(Expr::Atom("c".to_owned()))))
            )
        );
        assert_eq!(
            conditions[2],
            &Expr::And(
                Box::new(Expr::And(
                    Box::new(Expr::Not(Box::new(Expr::Compare {
                        left: "gt_X".to_owned(),
                        op: CompareOp::Eq,
                        right: 1,
                    }))),
                    Box::new(Expr::Compare {
                        left: "gg_P1".to_owned(),
                        op: CompareOp::Lt,
                        right: 4,
                    })
                )),
                Box::new(Expr::Compare {
                    left: "hp_Y".to_owned(),
                    op: CompareOp::Gt,
                    right: 10,
                })
            )
        );
        match conditions[3] {
            Expr::And(left, _) => match left.as_ref() {
                Expr::Not(inner) => match inner.as_ref() {
                    Expr::Or(_, right) => match right.as_ref() {
                        Expr::And(_, _) => {}
                        other => panic!("unexpected inner shape: {other:#?}"),
                    },
                    other => panic!("unexpected inner shape: {other:#?}"),
                },
                other => panic!("unexpected inner shape: {other:#?}"),
            },
            other => panic!("unexpected shape: {other:#?}"),
        }
        assert_eq!(
            conditions[4],
            &Expr::And(
                Box::new(Expr::And(
                    Box::new(Expr::Atom("INAREA-P-behind-bar".to_owned())),
                    Box::new(Expr::Atom("MSG-iDISARM".to_owned()))
                )),
                Box::new(Expr::Atom("ISDEAD-RR_GARD_G_1".to_owned()))
            )
        );
    }

    #[test]
    fn parses_vig_condition_after_vignette_name_and_timers() {
        let source =
            "VIG WeatherControl (TENSEC || (FIVESEC && gt_CHOPPY_WIND)) && gd_WEATHER_TYPE\nEND\n";
        let script = parse_ok(source);
        match &script.blocks[0].kind {
            BlockKind::Vig {
                name, condition, ..
            } => {
                assert_eq!(name, "weathercontrol");
                match condition {
                    Expr::And(_, right) => {
                        assert_eq!(right.as_ref(), &Expr::Atom("gd_WEATHER_TYPE".to_owned()));
                    }
                    other => panic!("expected AND condition, got {other:#?}"),
                }
            }
            other => panic!("expected VIG, got {other:#?}"),
        }
    }

    #[test]
    fn parses_negative_comparison_value_and_embedded_bang_atom() {
        let source = "\
VIG Test FALSE
IF delta>-5 && voc!_bar
ENDIF
END
";
        let script = parse_ok(source);
        match &script.blocks[0].body[0] {
            Statement::If { condition, .. } => {
                assert_eq!(
                    condition,
                    &Expr::And(
                        Box::new(Expr::Compare {
                            left: "delta".to_owned(),
                            op: CompareOp::Gt,
                            right: -5,
                        }),
                        Box::new(Expr::Atom("voc!_bar".to_owned()))
                    )
                );
            }
            other => panic!("expected IF, got {other:#?}"),
        }
    }

    #[test]
    fn parses_deeply_nested_blocks() {
        let source = "\
VIG Nested FALSE
IF a
WHILE b
SWITCH Choice
CASE 0
IF c
Add x
ENDIF
ENDSWITCH
ENDWHILE
ENDIF
END
";
        let script = parse_ok(source);
        let body = &script.blocks[0].body;
        assert_eq!(body.len(), 1);
        match &body[0] {
            Statement::If { then_branch, .. } => {
                assert_eq!(then_branch.len(), 1);
                match &then_branch[0] {
                    Statement::While {
                        body: while_body, ..
                    } => {
                        assert_eq!(while_body.len(), 1);
                        match &while_body[0] {
                            Statement::Switch { cases, .. } => {
                                assert_eq!(cases.len(), 1);
                                assert_eq!(cases[0].body.len(), 1);
                                assert!(matches!(cases[0].body[0], Statement::If { .. }));
                            }
                            other => panic!("expected SWITCH, got {other:#?}"),
                        }
                    }
                    other => panic!("expected WHILE, got {other:#?}"),
                }
            }
            other => panic!("expected IF, got {other:#?}"),
        }
    }

    #[test]
    fn unknown_commands_are_valid_syntax() {
        let script = parse_ok("SETUP\n\tTotallyUnknownCommand a 1 \"x\"\nEND\n");
        let command = command_statement(&script.blocks[0].body[0]);
        assert_eq!(command.name, "totallyunknowncommand");
        assert_eq!(command.source_name, "TotallyUnknownCommand");
        assert_eq!(command.line, 2);
    }

    #[test]
    fn reports_multiple_errors_with_locations() {
        let source = "\
SETUP
\tIF
\t\tMessage \"unterminated
\tENDIF
\tFOO x
END
VIG
END
";
        let errors = parse_script_named("test.s", source).unwrap_err();
        assert!(errors.len() >= 3, "errors: {errors:#?}");
        assert!(
            errors
                .iter()
                .all(|error| error.file.as_deref() == Some("test.s"))
        );
        assert!(
            errors
                .iter()
                .any(|error| error.line == 2 && error.message.contains("condition"))
        );
        assert!(
            errors
                .iter()
                .any(|error| error.line == 3 && error.message.contains("unterminated"))
        );
        assert!(errors.iter().any(|error| error.line == 7));
        for error in &errors {
            let rendered = error.to_string();
            assert!(rendered.starts_with("test.s:"), "rendered: {rendered}");
        }
    }

    #[test]
    fn reports_syntax_errors_for_malformed_blocks() {
        let cases = [
            ("SETUP\n\tWait 1\n", "expected END"),
            ("VIG Test FALSE\nIF a\nEND\n", "expected ENDIF"),
            ("VIG Test FALSE\nWHILE a\nEND\n", "expected ENDWHILE"),
            (
                "VIG Test FALSE\nSWITCH Choice\nCASE 0\nAdd x\nEND\n",
                "expected ENDSWITCH",
            ),
            ("VIG Test FALSE\nELSE\nEND\n", "unexpected 'ELSE'"),
            ("VIG Test FALSE\nCASE 0\nEND\n", "unexpected 'CASE'"),
            ("IF a\nENDIF\n", "outside any SETUP or VIG block"),
            (
                "VIG Test FALSE\nIF\nENDIF\nEND\n",
                "IF requires a condition",
            ),
            (
                "VIG Test FALSE\nWHILE\nENDWHILE\nEND\n",
                "WHILE requires a condition",
            ),
            (
                "VIG Test FALSE\nSWITCH\nENDSWITCH\nEND\n",
                "SWITCH requires a switch expression",
            ),
            (
                "VIG Test FALSE\nSWITCH Choice\nCASE -1\nENDSWITCH\nEND\n",
                "non-negative",
            ),
            (
                "VIG Test FALSE\nSWITCH Choice\nCASE x\nENDSWITCH\nEND\n",
                "non-negative integer",
            ),
            (
                "VIG Test FALSE\nSWITCH Rand-x\nENDSWITCH\nEND\n",
                "integer count",
            ),
            (
                "VIG Test FALSE\nSWITCH FLAG-\nENDSWITCH\nEND\n",
                "variable name",
            ),
            ("SETUP extra\nEND\n", "SETUP takes no arguments"),
            ("SETUP\nEND extra\n", "END takes no arguments"),
            (
                "VIG Test FALSE\nIF a\nELSE extra\nENDIF\nEND\n",
                "ELSE takes no arguments",
            ),
            (
                "VIG Test FALSE\nSWITCH Choice\nCASE 0 extra\nENDSWITCH\nEND\n",
                "exactly one label",
            ),
            (
                "VIG T FALSE\nSWITCH Choice\nDEFAULT\nCASE 0\nENDSWITCH\nEND\n",
                "not allowed after DEFAULT",
            ),
        ];
        for (source, expected_fragment) in cases {
            let errors = parse_err(source);
            assert!(
                errors
                    .iter()
                    .any(|error| error.message.contains(expected_fragment)),
                "source:\n{source}\nerrors: {errors:#?}"
            );
        }

        let duplicate_setup = parse_err("SETUP\nEND\nSETUP\nEND\n");
        assert!(
            duplicate_setup
                .iter()
                .any(|error| error.message.contains("duplicate SETUP"))
        );

        let duplicate_default =
            parse_err("VIG T FALSE\nSWITCH Choice\nDEFAULT\nDEFAULT\nENDSWITCH\nEND\n");
        assert!(
            duplicate_default
                .iter()
                .any(|error| error.message.contains("duplicate DEFAULT"))
        );
    }

    #[test]
    fn reports_malformed_condition_tokens_and_expressions() {
        let cases = [
            ("VIG T FALSE\nIF a & b\nENDIF\nEND\n", "use '&&'"),
            ("VIG T FALSE\nIF a | b\nENDIF\nEND\n", "use '||'"),
            ("VIG T FALSE\nIF (a && b\nENDIF\nEND\n", "expected ')'"),
            ("VIG T FALSE\nIF a &&\nENDIF\nEND\n", "expected condition"),
            ("VIG T FALSE\nIF a=foo\nENDIF\nEND\n", "expected integer"),
            (
                "VIG T FALSE\nIF a&&)\nENDIF\nEND\n",
                "expected condition atom",
            ),
            ("VIG T FALSE\nIF a b\nENDIF\nEND\n", "unexpected token"),
            (
                "VIG T FALSE\nIF a=999999999999999999999999999\nENDIF\nEND\n",
                "out of range",
            ),
            (
                "VIG T FALSE\nIF a\nENDIF\nEND extra\n",
                "END takes no arguments",
            ),
        ];
        for (source, expected_fragment) in cases {
            let errors = parse_err(source);
            assert!(
                errors
                    .iter()
                    .any(|error| error.message.contains(expected_fragment)),
                "source:\n{source}\nerrors: {errors:#?}"
            );
        }
    }

    #[test]
    fn reports_string_errors_and_overflow() {
        let unterminated = parse_err("SETUP\n\tMessage \"abc\nEND\n");
        assert!(
            unterminated
                .iter()
                .any(|error| error.message.contains("unterminated string")),
            "errors: {unterminated:#?}"
        );

        let trailing = parse_err("SETUP\n\tMessage \"a\"b\nEND\n");
        assert!(
            trailing.iter().any(|error| error
                .message
                .contains("expected whitespace after quoted string")),
            "errors: {trailing:#?}"
        );

        let embedded = parse_err("SETUP\n\tAwardOb P x \"ok\" fo\"o\nEND\n");
        assert!(
            embedded
                .iter()
                .any(|error| error.message.contains("inside unquoted token")),
            "errors: {embedded:#?}"
        );

        let quoted_command = parse_err("SETUP\n\t\"Wait\" 1\nEND\n");
        assert!(
            quoted_command
                .iter()
                .any(|error| error.message.contains("cannot be a quoted string")),
            "errors: {quoted_command:#?}"
        );

        let overflow = parse_err("SETUP\n\tWait 999999999999999999999999999\nEND\n");
        assert!(
            overflow
                .iter()
                .any(|error| error.message.contains("out of range")),
            "errors: {overflow:#?}"
        );

        let switch_quoted = parse_err("VIG T FALSE\nSWITCH \"Choice\"\nENDSWITCH\nEND\n");
        assert!(
            switch_quoted
                .iter()
                .any(|error| error.message.contains("quoted string")),
            "errors: {switch_quoted:#?}"
        );

        let switch_extra = parse_err("VIG T FALSE\nSWITCH Choice extra\nENDSWITCH\nEND\n");
        assert!(
            switch_extra
                .iter()
                .any(|error| error.message.contains("single expression")),
            "errors: {switch_extra:#?}"
        );
    }

    #[test]
    fn reports_multiple_condition_errors_without_panicking() {
        let sources = [
            "VIG T FALSE\nIF ( )\nENDIF\nEND\n",
            "VIG T FALSE\nIF !\nENDIF\nEND\n",
            "VIG T FALSE\nIF && ||\nENDIF\nEND\n",
            "VIG T FALSE\nIF ((((a\nENDIF\nEND\n",
            "VIG T FALSE\nIF a=\"x\"\nENDIF\nEND\n",
            "VIG T FALSE\nSWITCH Choice\nAdd x\nENDSWITCH\nEND\n",
            "VIG T FALSE\nENDIF ENDIF ENDIF\nEND\n",
            "VIG T FALSE\nIF a\nWHILE b\nENDIF\nENDWHILE\nEND\n",
        ];
        for source in sources {
            let errors = parse_err(source);
            assert!(!errors.is_empty(), "expected errors for source:\n{source}");
        }
    }

    #[test]
    fn parse_script_file_rejects_invalid_utf8_and_reads_valid_text() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let mut valid_path = PathBuf::from(std::env::temp_dir());
        valid_path.push(format!("opensoulbringer-parser-valid-{unique}.s"));
        let mut invalid_path = PathBuf::from(std::env::temp_dir());
        invalid_path.push(format!("opensoulbringer-parser-invalid-{unique}.s"));

        fs::write(&valid_path, b"SETUP\r\n\tWait 5\r\nEND\r\n").unwrap();
        let script = parse_script_file(&valid_path).unwrap();
        assert_eq!(script.blocks.len(), 1);
        assert_eq!(command_statement(&script.blocks[0].body[0]).line, 2);

        fs::write(&invalid_path, [0x53, 0x45, 0xff, 0xfe]).unwrap();
        let errors = parse_script_file(&invalid_path).unwrap_err();
        assert_eq!(errors.len(), 1);
        assert!(errors[0].message.contains("UTF-8"));
        assert_eq!(errors[0].line, 1);
        assert_eq!(errors[0].column, 1);

        let _ = fs::remove_file(valid_path);
        let _ = fs::remove_file(invalid_path);
    }

    #[test]
    fn error_display_formats_with_and_without_file() {
        let with_file = ParseError {
            file: Some("demo.s".to_owned()),
            line: 12,
            column: 3,
            message: "bad syntax".to_owned(),
        };
        assert_eq!(with_file.to_string(), "demo.s:12:3: bad syntax");

        let without_file = ParseError {
            file: None,
            line: 12,
            column: 3,
            message: "bad syntax".to_owned(),
        };
        assert_eq!(without_file.to_string(), "line 12, column 3: bad syntax");
    }

    #[test]
    #[ignore = "requires SOULBRINGER_GAME_DIR and the original game script files"]
    fn parse_all_original_scripts() {
        let game_dir = std::env::var("SOULBRINGER_GAME_DIR").unwrap_or_else(|_| {
            panic!("set SOULBRINGER_GAME_DIR to the Soulbringer installation directory")
        });
        let script_dir = PathBuf::from(game_dir).join("data").join("script");
        let mut paths: Vec<PathBuf> = fs::read_dir(&script_dir)
            .unwrap_or_else(|err| panic!("cannot read {}: {err}", script_dir.display()))
            .map(|entry| entry.unwrap().path())
            .filter(|path| {
                path.extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("s"))
            })
            .collect();
        paths.sort();
        assert!(
            !paths.is_empty(),
            "no .s files found in {}",
            script_dir.display()
        );

        let mut all_errors = Vec::new();
        for path in &paths {
            let label = path.display().to_string();
            let bytes = fs::read(path).unwrap_or_else(|err| panic!("cannot read {label}: {err}"));
            let source = match String::from_utf8(bytes) {
                Ok(source) => source,
                Err(_) => {
                    all_errors.push(format!("{label}:1:1: file is not valid UTF-8 text"));
                    continue;
                }
            };
            if let Err(errors) = parse_script_named(&label, &source) {
                for error in errors {
                    all_errors.push(error.to_string());
                }
            }
        }
        assert!(
            all_errors.is_empty(),
            "{} script parse errors in {} files:\n{}",
            all_errors.len(),
            paths.len(),
            all_errors.join("\n")
        );
        assert_eq!(paths.len(), 69, "expected 69 original script files");
    }
}
