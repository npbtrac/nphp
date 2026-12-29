//! Reads code that arrives while the script runs (from `eval`, or an
//! include with a worked-out path) straight into instructions, with no
//! tree of it in between: it is read each time it runs, often once.
//!
//! It gives what [`crate::script_reader`] and [`super::compile_bytecode`]
//! give together, but for the numbers of the temporary values, and knows
//! only what most code is made of. Anything else (a function's
//! declaration, an offset written, a mistake) gives `None`, and those two
//! read the code from its start: so they say what is wrong with it, and
//! what is only here to be fast may be left out.
//!
//! An operation is kept ([`PendingValue`]) until what comes after it is
//! read, which says where its value goes: into a variable, into a
//! temporary value, or nowhere, when a jump looks at it.

use super::JOINED_PART_COUNT;
use super::{
    BlockCompiler, BytecodeProgram, CodeInstruction, CompiledValue, FrameLayout, InstructionPlace,
    LevelJumps, PairOperation, SideRank, ValueOperand, cast_constant, create_pair_place,
    create_place, test_constant, turn_sides,
};
use crate::direct_lexer::{DirectKind, DirectToken, DirectTokens, read_direct_tokens};
use crate::extension_registry::{find_constant, find_function_name};
use crate::scope_names::ScopeNames;
use crate::script_bytecode::{is_joined_count, is_joined_format, takes_placed_count};
use crate::script_program::{
    AssignTarget, CombineOperator, LogicOperator, PlainFinder, ScriptConstant, ScriptFile,
    ScriptFunction, ScriptProgram, UnsetScope,
};
use crate::script_reader::{
    create_extension_constant, find_folder_path, is_php_constant, is_php_function,
};
use crate::source_words::{MarkKind, WordKind, mark, word};
use crate::type_functions::{find_type_cast, find_type_names};
use crate::value_rules::{
    ArithmeticOperator, CastKind, ComparisonOperator, FORMAT_TEXT_FUNCTION, FindKind,
    GREATEST_PAIR_FUNCTION, JOIN_ITEMS_ALIAS_FUNCTION, JOIN_ITEMS_FUNCTION, LEAST_PAIR_FUNCTION,
    OWN_FUNCTION_ITEMS, OffsetReadKind, StepDirection, ValueView, WRITE_HEX_FUNCTION,
    find_named_number, find_number_constant, find_own_number, find_part_number, is_changing_name,
    is_number_function, reads_values_late,
};
use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;

/// How deep code may nest here: the other reader takes more, and says
/// when it is too much.
const MAX_DIRECT_DEPTH: u32 = 200;

/// The program of code that arrives, with its instructions, as
/// [`crate::script_reader::read_included_code`] takes it; `None` when it
/// has anything this reader doesn't know. Code from `eval` starts inside
/// the tags (`starts_in_code`), as if `<?php ` were before it.
pub fn read_direct_program(
    source_bytes: &[u8],
    starts_in_code: bool,
    code_name: &str,
    (code_path, real_path): (&str, &str),
    variable_names: &Rc<ScopeNames>,
    plain_finder: PlainFinder<'_>,
) -> Option<(ScriptProgram, BytecodeProgram)> {
    let shared_count = variable_names.count_names();
    let mut scope_names = ScopeNames::share_names(variable_names);
    let mut named_shared_items = vec![false; shared_count];
    let direct_tokens = read_direct_tokens(
        source_bytes,
        starts_in_code,
        &mut scope_names,
        &mut named_shared_items,
    )?;
    let variable_count = scope_names.count_names() as u32;
    let mut block_compiler = BlockCompiler::create_compiler(variable_count);
    // A variable it shares may hold one.
    block_compiler.has_closures = true;
    // Any function called may change each variable of arriving code.
    block_compiler.changes_outside = true;
    block_compiler.static_start = variable_count;
    block_compiler.outside_end = variable_count;
    let mut unset_scope = find_unset_scope(&direct_tokens)?;
    block_compiler.unset_scope = unset_scope.clone();
    // Most tokens are a mark or a value of an instruction.
    let token_count = direct_tokens.token_items.len();
    let instruction_count = token_count / 3;
    block_compiler.instruction_items.reserve(instruction_count);
    block_compiler.place_items.reserve(instruction_count);
    block_compiler.constant_items.reserve(token_count / 24);
    block_compiler.constant_key_items.reserve(token_count / 24);
    let mut direct_reader = DirectReader {
        source_bytes,
        token_items: &direct_tokens.token_items,
        owned_text_items: &direct_tokens.owned_text_items,
        token_offset: 0,
        nesting_depth: 0,
        block_compiler,
        variable_count,
        real_path,
        function_items: Vec::new(),
        switch_level_items: Vec::new(),
        last_match: (0, 0),
        plain_finder,
    };
    while direct_reader.peek_token().token_kind != DirectKind::FileEnd {
        direct_reader.read_statement()?;
    }
    let DirectReader {
        mut block_compiler,
        function_items,
        ..
    } = direct_reader;
    // The one way this reader knows is `.=`, noted when it is read.
    unset_scope.changes_in_place = block_compiler.unset_scope.changes_in_place;
    let code_block = block_compiler.take_block(0, 0);
    let name_store_slot = Some(block_compiler.allocate_temporary());
    let function_count = function_items.len();
    let reaches_any_variable = direct_tokens.has_include || direct_tokens.finds_by_name;
    let script_program = ScriptProgram {
        file_items: vec![ScriptFile {
            file_name: code_name.to_string(),
            file_path: code_path.to_string(),
            canonical_path: real_path.to_string(),
            is_strict: false,
            statement_list: Vec::new(),
            frame_function: None,
            declared_function_items: Vec::new(),
            file_check: None,
            notice_items: Vec::new(),
        }],
        variable_names: Rc::new(scope_names),
        function_items,
        finds_variables_by_name: true,
        unset_scope,
        uses_eval: true,
        gives_new_elements: false,
        global_slot_items: Vec::new(),
        uses_globals: false,
        keeps_files: false,
        makes_closures: false,
        links_variables: false,
        linked_global_slots: Vec::new(),
        shares_names: false,
        sharing_scopes: Vec::new(),
        links_globals: false,
        links_known_names: false,
        static_count: 0,
        static_start_items: Vec::new(),
        changes_named_items: false,
        is_arriving_code: true,
        shared_slot_items: (!reaches_any_variable).then(|| {
            (0..)
                .zip(&named_shared_items)
                .filter(|(_, is_named)| **is_named)
                .map(|(slot_index, _)| slot_index)
                .collect()
        }),
    };
    let bytecode_program = BytecodeProgram {
        block_items: vec![code_block],
        frame_items: vec![FrameLayout {
            variable_count,
            slot_count: block_compiler.slot_count,
            function_index: None,
            name_store_slot,
            argument_list_slot: None,
        }],
        function_block_items: vec![None; function_count],
        few_block_items: vec![None; function_count],
        skipped_block_items: vec![None; function_count],
        function_start_items: vec![false; function_count],
        text_items: block_compiler.text_items,
        constant_items: block_compiler.constant_items,
        constant_site_count: block_compiler.constant_site_count,
        place_path_items: block_compiler.place_path_items,
        named_call_items: Vec::new(),
        inline_site_items: Vec::new(),
        reaches_globals: script_program.uses_globals,
        outside_slot_items: None,
        may_limit_time: true,
        // Only a compiled program's own script has any.
        #[cfg(not(nphp_runtime))]
        extension_needs: crate::extension_needs::ExtensionNeeds::default(),
    };
    Some((script_program, bytecode_program))
}

/// Which variables the code can take the values of: known before any of it
/// is read. `None` when an `unset` has more than variables in it.
fn find_unset_scope(direct_tokens: &DirectTokens) -> Option<UnsetScope> {
    let mut unset_scope = UnsetScope {
        reaches_any_variable: direct_tokens.has_include,
        ..UnsetScope::default()
    };
    let token_items = &direct_tokens.token_items;
    for &token_index in &direct_tokens.unset_token_items {
        let token_index = token_index as usize;
        let open_token = token_items.get(token_index + 1)?;
        if !open_token.is_mark(mark!("(")) {
            return None;
        }
        for inner_token in &token_items[token_index + 2..open_token.find_close_index()] {
            match inner_token.token_kind {
                DirectKind::VariableSlot => {
                    unset_scope
                        .slot_items
                        .add_slot(inner_token.token_number as usize);
                }
                _ if inner_token.is_mark(mark!(",")) => {}
                _ => return None,
            }
        }
    }
    Some(unset_scope)
}

/// Jumps to aim later, with no memory taken for one.
#[derive(Debug, Default)]
struct JumpList {
    first_jump: Option<usize>,
    other_jumps: Vec<usize>,
}

impl JumpList {
    fn create_single(jump_index: usize) -> JumpList {
        JumpList {
            first_jump: Some(jump_index),
            other_jumps: Vec::new(),
        }
    }

    fn add_jump(&mut self, jump_index: usize) {
        match self.first_jump {
            None => self.first_jump = Some(jump_index),
            Some(_) => self.other_jumps.push(jump_index),
        }
    }

    fn add_list(&mut self, jump_list: JumpList) {
        for jump_index in jump_list {
            self.add_jump(jump_index);
        }
    }

    fn list_jumps(&self) -> impl Iterator<Item = usize> {
        self.first_jump
            .into_iter()
            .chain(self.other_jumps.iter().copied())
    }
}

impl IntoIterator for JumpList {
    type Item = usize;
    type IntoIter = core::iter::Chain<core::option::IntoIter<usize>, alloc::vec::IntoIter<usize>>;

    fn into_iter(self) -> Self::IntoIter {
        self.first_jump.into_iter().chain(self.other_jumps)
    }
}

/// What a value is, before anything uses it.
#[derive(Debug)]
enum PendingKind {
    /// It is there: a variable, not read yet, or a temporary value.
    ReadyValue(CompiledValue),
    /// A value written in the code, or worked out of such values.
    WrittenValue(ValueOperand),
    /// The slot its user asked for, or a temporary value of its own.
    PlacedValue(u32),
    /// What an instruction gives that isn't emitted yet, and has no target.
    LastInstruction(CodeInstruction, InstructionPlace),
    /// An operation that isn't emitted yet.
    PairValue {
        pair_operation: PairOperation,
        left_compiled: CompiledValue,
        right_compiled: CompiledValue,
        line_number: u32,
    },
    /// `&&` or `||`: the jumps taken when the left side decides (it is
    /// `decided_when`), and the right side.
    LogicValue {
        decided_when: bool,
        decided_jumps: JumpList,
        right_value: Box<PendingValue>,
    },
    /// `isset` or `empty`: the jumps taken when its answer, `found_answer`,
    /// is known early.
    CheckValue {
        found_answer: bool,
        found_jumps: JumpList,
    },
}

/// A value that is read, and that nothing has used yet.
#[derive(Debug)]
struct PendingValue {
    pending_kind: PendingKind,
    /// How many `!` are before it.
    negation_count: u32,
    /// Whether it is what a call gives
    /// ([`ScriptExpression::is_call_result`]), before any `!`.
    is_call_result: bool,
    /// Where `@` before all that keeps what it changed.
    silence_slot: Option<u32>,
    /// The last line it reads or works on (0 for a value written in the
    /// code): where a condition that fails is named.
    expression_line: u32,
}

impl PendingValue {
    fn create_pending(pending_kind: PendingKind, expression_line: u32) -> PendingValue {
        PendingValue {
            pending_kind,
            negation_count: 0,
            is_call_result: false,
            silence_slot: None,
            expression_line,
        }
    }

    fn create_variable(variable_slot: u32, line_number: u32) -> PendingValue {
        PendingValue::create_pending(
            PendingKind::ReadyValue(CompiledValue {
                value_operand: ValueOperand::SlotValue(variable_slot),
                read_line: line_number,
            }),
            line_number,
        )
    }

    fn create_called(pending_kind: PendingKind, line_number: u32) -> PendingValue {
        PendingValue {
            is_call_result: true,
            ..PendingValue::create_pending(pending_kind, line_number)
        }
    }

    fn create_written(value_operand: ValueOperand) -> PendingValue {
        PendingValue::create_pending(PendingKind::WrittenValue(value_operand), 0)
    }

    /// It is only looked at as a condition
    /// ([`BlockCompiler::compile_condition`]).
    fn mark_condition(&mut self) {
        if self.is_bare()
            && let PendingKind::LastInstruction(CodeInstruction::ReadOffset { read_kind, .. }, _) =
                &mut self.pending_kind
        {
            *read_kind = OffsetReadKind::ConditionTest;
        }
    }

    /// What PHP takes it for, as a side of an operation.
    fn find_side_rank(&self) -> SideRank {
        if self.find_written().is_some() {
            SideRank::WrittenValue
        } else if self.find_variable().is_some() {
            SideRank::PlainVariable
        } else if self.is_call_result && self.negation_count == 0 {
            SideRank::CallResult
        } else {
            SideRank::WorkedOut
        }
    }

    fn is_bare(&self) -> bool {
        self.negation_count == 0 && self.silence_slot.is_none()
    }

    /// The value, when it is one written in the code.
    fn find_written(&self) -> Option<ValueOperand> {
        match self.pending_kind {
            PendingKind::WrittenValue(value_operand) if self.is_bare() => Some(value_operand),
            _ => None,
        }
    }

    /// The value, when it is a variable and nothing more.
    fn find_variable(&self) -> Option<CompiledValue> {
        match self.pending_kind {
            PendingKind::ReadyValue(compiled_value)
                if self.is_bare() && compiled_value.read_line > 0 =>
            {
                Some(compiled_value)
            }
            _ => None,
        }
    }

    /// Whether it is `true` or `false`, whatever it works on.
    fn gives_boolean(&self) -> bool {
        self.silence_slot.is_none()
            && (self.negation_count > 0
                || matches!(
                    self.pending_kind,
                    PendingKind::PairValue {
                        pair_operation: PairOperation::CompareBoth(_),
                        ..
                    } | PendingKind::LogicValue { .. }
                        | PendingKind::CheckValue { .. }
                ))
    }
}

/// A `case`'s or a `match` arm's place, and the jumps to it.
struct CasePlace {
    body_offset: usize,
    case_jumps: JumpList,
    is_default: bool,
}

struct DirectReader<'code, 'finder> {
    source_bytes: &'code [u8],
    token_items: &'code [DirectToken],
    owned_text_items: &'code [Vec<u8>],
    token_offset: usize,
    nesting_depth: u32,
    block_compiler: BlockCompiler,
    variable_count: u32,
    /// The code's `__FILE__`.
    real_path: &'code str,
    /// The functions the code calls, by the name it first gives each.
    function_items: Vec<ScriptFunction>,
    /// Whether each level of `break` is a `switch`.
    switch_level_items: Vec<bool>,
    /// The token that ends the `match` read last, and its last line.
    last_match: (usize, u32),
    plain_finder: PlainFinder<'finder>,
}

/// How tightly each operator binds, as [`crate::script_reader`] has them.
const OR_LEVEL: u8 = 1;
const AND_LEVEL: u8 = 2;
const EQUALITY_LEVEL: u8 = 6;
const ORDER_LEVEL: u8 = 7;

#[derive(Clone, Copy)]
enum JoiningOperator {
    PairOperator(PairOperation),
    LogicOperator(LogicOperator),
}

/// The operator a mark is between two values, and how tightly it binds.
#[inline]
fn find_joining_operator(mark_kind: MarkKind) -> Option<(JoiningOperator, u8)> {
    use ArithmeticOperator as Arithmetic;
    use ComparisonOperator as Comparison;
    let (pair_operation, operator_level) = match mark_kind {
        mark!("||") => {
            return Some((
                JoiningOperator::LogicOperator(LogicOperator::LogicalOr),
                OR_LEVEL,
            ));
        }
        mark!("&&") => {
            return Some((
                JoiningOperator::LogicOperator(LogicOperator::LogicalAnd),
                AND_LEVEL,
            ));
        }
        mark!("|") => (
            PairOperation::ComputeArithmetic(Arithmetic::BitOrOperator),
            3,
        ),
        mark!("^") => (
            PairOperation::ComputeArithmetic(Arithmetic::BitXorOperator),
            4,
        ),
        mark!("&") => (
            PairOperation::ComputeArithmetic(Arithmetic::BitAndOperator),
            5,
        ),
        mark!("==") => (
            PairOperation::CompareBoth(Comparison::IsEqual),
            EQUALITY_LEVEL,
        ),
        mark!("!=") | mark!("<>") => (
            PairOperation::CompareBoth(Comparison::NotEqual),
            EQUALITY_LEVEL,
        ),
        mark!("===") => (
            PairOperation::CompareBoth(Comparison::IsIdentical),
            EQUALITY_LEVEL,
        ),
        mark!("!==") => (
            PairOperation::CompareBoth(Comparison::NotIdentical),
            EQUALITY_LEVEL,
        ),
        mark!("<=>") => (
            PairOperation::ComputeArithmetic(Arithmetic::OrderOperator),
            EQUALITY_LEVEL,
        ),
        mark!("<") => (PairOperation::CompareBoth(Comparison::IsLess), ORDER_LEVEL),
        mark!("<=") => (
            PairOperation::CompareBoth(Comparison::IsLessOrEqual),
            ORDER_LEVEL,
        ),
        mark!(">") => (
            PairOperation::CompareBoth(Comparison::IsGreater),
            ORDER_LEVEL,
        ),
        mark!(">=") => (
            PairOperation::CompareBoth(Comparison::IsGreaterOrEqual),
            ORDER_LEVEL,
        ),
        mark!(".") => (PairOperation::JoinText, 8),
        mark!("<<") => (
            PairOperation::ComputeArithmetic(Arithmetic::ShiftLeftOperator),
            9,
        ),
        mark!(">>") => (
            PairOperation::ComputeArithmetic(Arithmetic::ShiftRightOperator),
            9,
        ),
        mark!("+") => (
            PairOperation::ComputeArithmetic(Arithmetic::AddOperator),
            10,
        ),
        mark!("-") => (
            PairOperation::ComputeArithmetic(Arithmetic::SubtractOperator),
            10,
        ),
        mark!("*") => (
            PairOperation::ComputeArithmetic(Arithmetic::MultiplyOperator),
            11,
        ),
        mark!("/") => (
            PairOperation::ComputeArithmetic(Arithmetic::DivideOperator),
            11,
        ),
        mark!("%") => (
            PairOperation::ComputeArithmetic(Arithmetic::ModuloOperator),
            11,
        ),
        _ => return None,
    };
    Some((
        JoiningOperator::PairOperator(pair_operation),
        operator_level,
    ))
}

/// The operation of `+=` and the like.
fn find_combine_operator(mark_kind: MarkKind) -> Option<CombineOperator> {
    Some(CombineOperator::ComputeNumber(match mark_kind {
        mark!(".=") => return Some(CombineOperator::JoinText),
        mark!("+=") => ArithmeticOperator::AddOperator,
        mark!("-=") => ArithmeticOperator::SubtractOperator,
        mark!("*=") => ArithmeticOperator::MultiplyOperator,
        mark!("/=") => ArithmeticOperator::DivideOperator,
        mark!("%=") => ArithmeticOperator::ModuloOperator,
        mark!("**=") => ArithmeticOperator::PowerOperator,
        mark!("&=") => ArithmeticOperator::BitAndOperator,
        mark!("|=") => ArithmeticOperator::BitOrOperator,
        mark!("^=") => ArithmeticOperator::BitXorOperator,
        mark!("<<=") => ArithmeticOperator::ShiftLeftOperator,
        mark!(">>=") => ArithmeticOperator::ShiftRightOperator,
        _ => return None,
    }))
}

// The tokens.
impl<'code> DirectReader<'code, '_> {
    #[inline(always)]
    fn peek_token(&self) -> DirectToken {
        // The last token is always FileEnd, and nothing moves past it.
        self.token_items[self.token_offset]
    }

    #[inline(always)]
    fn peek_next_token(&self) -> DirectToken {
        self.token_items[(self.token_offset + 1).min(self.token_items.len() - 1)]
    }

    #[inline(always)]
    fn is_mark_next(&self, mark_kind: MarkKind) -> bool {
        self.peek_token().is_mark(mark_kind)
    }

    /// Moves past the next token, which is not the end.
    #[inline(always)]
    fn skip_token(&mut self) {
        self.token_offset += 1;
    }

    fn expect_mark(&mut self, mark_kind: MarkKind) -> Option<()> {
        if !self.is_mark_next(mark_kind) {
            return None;
        }
        self.skip_token();
        Some(())
    }

    /// The line of the token just read.
    fn find_last_line(&self) -> u32 {
        self.token_items[self.token_offset - 1].line_number
    }

    /// The line of the value just read: of its last token, not counting
    /// the `)` that close it.
    fn find_value_end_line(&self) -> u32 {
        let mut token_index = self.token_offset - 1;
        while self.token_items[token_index].is_mark(mark!(")")) {
            token_index -= 1;
        }
        if self.last_match.0 == token_index && token_index > 0 {
            self.last_match.1
        } else {
            self.token_items[token_index].line_number
        }
    }

    /// Whether the next token only comes after a whole value.
    #[inline]
    fn ends_value_at(&self, token_index: usize) -> bool {
        self.token_items[token_index].ends_value()
    }

    /// The next token as a whole value, when it is one with nothing more to
    /// it: most are, and need none of the steps the others take.
    #[inline]
    fn take_plain_value(&mut self) -> Option<CompiledValue> {
        let value_token = self.peek_token();
        if !self
            .token_items
            .get(self.token_offset + 1)
            .is_some_and(DirectToken::ends_value)
        {
            return None;
        }
        let plain_value = match value_token.token_kind {
            DirectKind::VariableSlot => CompiledValue {
                value_operand: ValueOperand::SlotValue(value_token.token_number as u32),
                read_line: value_token.line_number,
            },
            DirectKind::IntegerLiteral => CompiledValue {
                value_operand: ValueOperand::ConstantValue(value_token.token_number as i64),
                read_line: 0,
            },
            DirectKind::SourceText | DirectKind::OwnedText => CompiledValue {
                value_operand: self.add_text_token(value_token),
                read_line: 0,
            },
            _ => return None,
        };
        self.skip_token();
        Some(plain_value)
    }

    /// [`Self::ends_value_at`], for a value that may be the chosen one of
    /// `?` and `:`.
    fn ends_whole_at(&self, token_index: usize) -> bool {
        self.ends_value_at(token_index) || self.token_items[token_index].is_mark(mark!(":"))
    }

    /// The operand for a string's token.
    fn add_text_token(&mut self, text_token: DirectToken) -> ValueOperand {
        let text_bytes = self.find_token_text(text_token);
        self.block_compiler.add_text(text_bytes)
    }

    /// The bytes of a string's token.
    fn find_token_text(&self, text_token: DirectToken) -> &'code [u8] {
        match text_token.token_kind {
            DirectKind::OwnedText => &self.owned_text_items[text_token.token_number as usize][..],
            _ => &self.source_bytes[text_token.find_range()],
        }
    }

    /// The text of a name's token.
    fn find_name_text(&self, name_token: DirectToken) -> &'code str {
        // Safety: the lexer takes names of ASCII bytes only.
        unsafe { core::str::from_utf8_unchecked(&self.source_bytes[name_token.find_range()]) }
    }

    fn enter_nesting(&mut self) -> Option<()> {
        self.nesting_depth += 1;
        (self.nesting_depth <= MAX_DIRECT_DEPTH).then_some(())
    }
}

// What is done with a value once its user is known.
impl DirectReader<'_, '_> {
    /// Puts a value into `target_slot`.
    fn finish_into(&mut self, mut pending_value: PendingValue, target_slot: u32) -> Option<()> {
        let silence_slot = pending_value.silence_slot.take();
        if pending_value.negation_count > 0 {
            let expression_line = pending_value.expression_line;
            pending_value.negation_count -= 1;
            pending_value.mark_condition();
            let inner_compiled = self.finish_value(pending_value)?;
            let source_operand = inner_compiled.value_operand;
            if let Some(script_constant) = self.block_compiler.find_constant(source_operand) {
                let is_true = test_constant(&script_constant)?;
                let folded_operand = self
                    .block_compiler
                    .add_constant(ScriptConstant::BooleanValue(!is_true));
                self.emit_copy((folded_operand, 0), target_slot);
            } else {
                self.block_compiler.emit_instruction(
                    CodeInstruction::NotValue {
                        target_slot,
                        source_operand,
                    },
                    create_place(expression_line, [inner_compiled.read_line, 0]),
                );
            }
        } else {
            match pending_value.pending_kind {
                PendingKind::ReadyValue(compiled_value) => self.emit_copy(
                    (compiled_value.value_operand, compiled_value.read_line),
                    target_slot,
                ),
                PendingKind::WrittenValue(value_operand) => {
                    self.emit_copy((value_operand, 0), target_slot);
                }
                PendingKind::PlacedValue(placed_slot) => {
                    if placed_slot != target_slot {
                        self.emit_copy((ValueOperand::SlotValue(placed_slot), 0), target_slot);
                    }
                }
                PendingKind::LastInstruction(mut code_instruction, instruction_place) => {
                    code_instruction.set_target(target_slot);
                    self.block_compiler
                        .emit_instruction(code_instruction, instruction_place);
                }
                PendingKind::PairValue {
                    pair_operation,
                    left_compiled,
                    right_compiled,
                    line_number,
                } => self.block_compiler.emit_pair(
                    pair_operation,
                    (left_compiled, right_compiled),
                    line_number,
                    target_slot,
                ),
                PendingKind::LogicValue { .. } | PendingKind::CheckValue { .. } => {
                    let false_jumps = self.finish_branch(pending_value, false)?;
                    self.block_compiler
                        .emit_boolean_value(false_jumps, target_slot);
                }
            }
        }
        if let Some(saved_slot) = silence_slot {
            self.block_compiler.emit_instruction(
                CodeInstruction::SilenceEnd { saved_slot },
                InstructionPlace::default(),
            );
        }
        Some(())
    }

    /// Where a value is, for an instruction that uses it.
    fn finish_value(&mut self, pending_value: PendingValue) -> Option<CompiledValue> {
        if pending_value.is_bare() {
            match pending_value.pending_kind {
                PendingKind::ReadyValue(compiled_value) => return Some(compiled_value),
                PendingKind::WrittenValue(value_operand) => {
                    return Some(CompiledValue {
                        value_operand,
                        read_line: 0,
                    });
                }
                PendingKind::PlacedValue(placed_slot) => {
                    return Some(CompiledValue {
                        value_operand: ValueOperand::SlotValue(placed_slot),
                        read_line: 0,
                    });
                }
                _ => {}
            }
        }
        let target_slot = self.block_compiler.allocate_temporary();
        self.finish_into(pending_value, target_slot)?;
        Some(CompiledValue {
            value_operand: ValueOperand::SlotValue(target_slot),
            read_line: 0,
        })
    }

    /// The jumps taken when a value counts as `jump_when`; what comes next
    /// runs when not.
    fn finish_branch(
        &mut self,
        mut pending_value: PendingValue,
        mut jump_when: bool,
    ) -> Option<JumpList> {
        let expression_line = pending_value.expression_line;
        if pending_value.silence_slot.is_none() {
            jump_when ^= pending_value.negation_count % 2 == 1;
            pending_value.negation_count = 0;
            match pending_value.pending_kind {
                PendingKind::LogicValue {
                    decided_when,
                    mut decided_jumps,
                    right_value,
                } => {
                    let right_jumps = self.finish_branch(*right_value, jump_when)?;
                    if decided_when == jump_when {
                        decided_jumps.add_list(right_jumps);
                        return Some(decided_jumps);
                    }
                    self.land_here(decided_jumps);
                    return Some(right_jumps);
                }
                PendingKind::CheckValue {
                    found_answer,
                    found_jumps,
                } => {
                    if found_answer == jump_when {
                        return Some(found_jumps);
                    }
                    let other_jump = self.block_compiler.emit_jump();
                    self.land_here(found_jumps);
                    return Some(JumpList::create_single(other_jump));
                }
                PendingKind::PairValue {
                    pair_operation: PairOperation::CompareBoth(comparison_operator),
                    left_compiled,
                    right_compiled,
                    line_number,
                } => {
                    return Some(JumpList::create_single(
                        self.block_compiler.emit_compare_jump(
                            (comparison_operator, jump_when),
                            (left_compiled, right_compiled),
                            line_number,
                        ),
                    ));
                }
                // `boolval(...)` as a condition jumps on what is in it,
                // which the other reader does.
                PendingKind::LastInstruction(
                    CodeInstruction::CastValue {
                        cast_kind: CastKind::BooleanValue,
                        ..
                    },
                    _,
                ) => return None,
                _ => {}
            }
        }
        pending_value.mark_condition();
        let compiled_value = self.finish_value(pending_value)?;
        let condition_operand = compiled_value.value_operand;
        if let Some(script_constant) = self.block_compiler.find_constant(condition_operand) {
            let is_true = test_constant(&script_constant)?;
            if is_true != jump_when {
                return Some(JumpList::default());
            }
            return Some(JumpList::create_single(self.block_compiler.emit_jump()));
        }
        Some(JumpList::create_single(
            self.block_compiler.emit_instruction(
                CodeInstruction::JumpIfValue {
                    condition_operand,
                    jump_when,
                    target_index: 0,
                },
                create_place(expression_line, [compiled_value.read_line, 0]),
            ),
        ))
    }

    /// A value nothing uses: what works it out may still warn or fail.
    fn finish_unused(&mut self, pending_value: PendingValue) -> Option<()> {
        self.finish_value(pending_value).map(|_| ())
    }

    fn emit_copy(&mut self, (source_operand, read_line): (ValueOperand, u32), target_slot: u32) {
        self.block_compiler.emit_instruction(
            CodeInstruction::CopyValue {
                target_slot,
                source_operand,
            },
            create_place(0, [read_line, 0]),
        );
    }

    /// Aims jumps at the next instruction.
    fn land_here(&mut self, jump_list: JumpList) {
        for jump_index in jump_list {
            self.block_compiler.patch_jump_here(jump_index);
        }
    }

    /// Jumps with no line get this one.
    fn place_jumps(&mut self, jump_list: &JumpList, line_number: u32) {
        for jump_index in jump_list.list_jumps() {
            let instruction_line =
                &mut self.block_compiler.place_items[jump_index].instruction_line;
            if *instruction_line == 0 {
                *instruction_line = line_number;
            }
        }
    }
}

// The statements.
impl DirectReader<'_, '_> {
    fn read_statement(&mut self) -> Option<()> {
        let first_token = self.peek_token();
        let line_number = first_token.line_number;
        match first_token.token_kind {
            DirectKind::VariableSlot => return self.read_effect_statement(),
            DirectKind::PunctuationMark => {
                if first_token.is_mark(mark!(";")) {
                    self.skip_token();
                    return Some(());
                }
                if !first_token.is_mark(mark!("{")) {
                    return self.read_effect_statement();
                }
                self.skip_token();
                self.enter_nesting()?;
                while !self.is_mark_next(mark!("}")) {
                    self.read_statement()?;
                }
                self.skip_token();
                self.nesting_depth -= 1;
                return Some(());
            }
            DirectKind::InlineText => {
                self.skip_token();
                let text_bytes = &self.source_bytes[first_token.find_range()];
                self.block_compiler.emit_text(text_bytes.to_vec());
                return Some(());
            }
            DirectKind::NameWord => {}
            _ => return self.read_effect_statement(),
        }
        let word_kind = first_token.word_kind;
        // A label, or a name that only starts a value.
        if self.peek_next_token().is_mark(mark!(":")) {
            return None;
        }
        if word_kind == WordKind::OTHER_NAME {
            return self.read_effect_statement();
        }
        if word_kind == word!("if") {
            self.skip_token();
            self.enter_nesting()?;
            self.read_if_branch()?;
            self.nesting_depth -= 1;
            return Some(());
        }
        if word_kind == word!("echo") {
            self.skip_token();
            loop {
                let echo_value = self.read_expression(None)?;
                let line_number = self.find_last_line();
                let compiled_value = self.finish_value(echo_value)?;
                self.block_compiler.emit_instruction(
                    CodeInstruction::EchoValue {
                        echo_operand: compiled_value.value_operand,
                    },
                    create_place(line_number, [compiled_value.read_line, 0]),
                );
                if !self.is_mark_next(mark!(",")) {
                    return self.expect_mark(mark!(";"));
                }
                self.skip_token();
            }
        }
        if word_kind == word!("return") {
            self.skip_token();
            let return_value = if self.is_mark_next(mark!(";")) {
                None
            } else {
                Some(self.read_expression(None)?)
            };
            let line_number = self.find_last_line();
            let compiled_value = match return_value {
                Some(return_value) => self.finish_value(return_value)?,
                None => CompiledValue {
                    value_operand: self.block_compiler.add_constant(ScriptConstant::NullValue),
                    read_line: 0,
                },
            };
            self.block_compiler
                .release_walks(self.switch_level_items.len());
            self.block_compiler.emit_instruction(
                CodeInstruction::ReturnFromFile {
                    return_operand: compiled_value.value_operand,
                },
                create_place(line_number, [compiled_value.read_line, 0]),
            );
            return self.expect_mark(mark!(";"));
        }
        if word_kind == word!("break") || word_kind == word!("continue") {
            self.skip_token();
            return self.read_level_jump(word_kind == word!("continue"));
        }
        if word_kind == word!("unset") {
            self.skip_token();
            return self.read_unset();
        }
        let is_loop = word_kind == word!("for")
            || word_kind == word!("while")
            || word_kind == word!("foreach")
            || word_kind == word!("do")
            || word_kind == word!("switch");
        if is_loop {
            self.skip_token();
            self.enter_nesting()?;
            self.switch_level_items.push(word_kind == word!("switch"));
            if word_kind == word!("for") {
                self.read_for_loop(line_number)?;
            } else if word_kind == word!("while") {
                self.read_while_loop(line_number)?;
            } else if word_kind == word!("foreach") {
                self.read_array_walk()?;
            } else if word_kind == word!("do") {
                self.read_do_loop(line_number)?;
            } else {
                self.read_switch(line_number)?;
            }
            self.switch_level_items.pop();
            self.nesting_depth -= 1;
            return Some(());
        }
        if word_kind == word!("declare") || word_kind == word!("const") {
            return None;
        }
        self.read_effect_statement()
    }

    /// `<expression>;`
    fn read_effect_statement(&mut self) -> Option<()> {
        self.read_effect()?;
        self.expect_mark(mark!(";"))
    }

    /// An expression whose value isn't used.
    fn read_effect(&mut self) -> Option<()> {
        let first_token = self.peek_token();
        let line_number = first_token.line_number;
        match first_token.token_kind {
            DirectKind::VariableSlot => {
                let variable_slot = first_token.token_number as u32;
                match self.peek_next_token().find_mark() {
                    Some(mark!("=")) => {
                        self.token_offset += 2;
                        self.read_assigned(variable_slot, line_number)?;
                        self.block_compiler.mark_slot_set(variable_slot);
                        return self.expect_effect_end();
                    }
                    Some(mark!("++")) if self.ends_value_at(self.token_offset + 2) => {
                        self.token_offset += 2;
                        self.emit_step(variable_slot, StepDirection::StepUp, line_number);
                        self.block_compiler.mark_slot_set(variable_slot);
                        return Some(());
                    }
                    Some(mark!("--")) if self.ends_value_at(self.token_offset + 2) => {
                        self.token_offset += 2;
                        self.emit_step(variable_slot, StepDirection::StepDown, line_number);
                        self.block_compiler.mark_slot_set(variable_slot);
                        return Some(());
                    }
                    Some(mark!("??=")) => {
                        self.token_offset += 2;
                        self.read_filled(variable_slot, line_number)?;
                        return self.expect_effect_end();
                    }
                    Some(mark_kind) => {
                        if let Some(combine_operator) = find_combine_operator(mark_kind) {
                            let operator_line = self.peek_next_token().line_number;
                            self.token_offset += 2;
                            let plain_value = self.take_plain_value();
                            let right_value = match plain_value {
                                Some(_) => None,
                                None => Some(self.read_expression(None)?),
                            };
                            let line_number = self.find_value_end_line().max(operator_line);
                            let right_compiled = match (plain_value, right_value) {
                                (Some(plain_value), _) => plain_value,
                                (None, right_value) => self.finish_value(right_value?)?,
                            };
                            if combine_operator == CombineOperator::JoinText {
                                self.block_compiler.unset_scope.changes_in_place = true;
                            }
                            self.block_compiler.emit_variable_combine(
                                variable_slot,
                                combine_operator,
                                right_compiled,
                                line_number,
                            );
                            self.block_compiler.mark_slot_set(variable_slot);
                            return self.expect_effect_end();
                        }
                    }
                    None => {}
                }
            }
            DirectKind::PunctuationMark => {
                let next_token = self.peek_next_token();
                let step_direction = if first_token.is_mark(mark!("++")) {
                    Some(StepDirection::StepUp)
                } else if first_token.is_mark(mark!("--")) {
                    Some(StepDirection::StepDown)
                } else {
                    None
                };
                if let Some(step_direction) = step_direction {
                    if next_token.token_kind != DirectKind::VariableSlot
                        || !self.ends_value_at(self.token_offset + 2)
                    {
                        return None;
                    }
                    let variable_slot = next_token.token_number as u32;
                    self.token_offset += 2;
                    self.emit_step(variable_slot, step_direction, next_token.line_number);
                    self.block_compiler.mark_slot_set(variable_slot);
                    return Some(());
                }
                // `$$name = <value>`
                if first_token.is_mark(mark!("$")) {
                    if next_token.token_kind != DirectKind::VariableSlot
                        || !self.token_items[self.token_offset + 2].is_mark(mark!("="))
                    {
                        return None;
                    }
                    self.token_offset += 3;
                    let assigned_value = self.read_expression(None)?;
                    let value_compiled = self.finish_value(assigned_value)?;
                    self.block_compiler.emit_named_value(
                        CompiledValue {
                            value_operand: ValueOperand::SlotValue(next_token.token_number as u32),
                            read_line: next_token.line_number,
                        },
                        value_compiled,
                        line_number,
                    );
                    return self.expect_effect_end();
                }
                // What is in the parentheses may be an effect of its own.
                if !first_token.is_mark(mark!("@")) {
                    return None;
                }
            }
            // A `match` alone does what its arms do, and gives nothing.
            DirectKind::NameWord if first_token.word_kind == word!("match") => return None,
            _ => {}
        }
        let unused_value = self.read_expression(None)?;
        if unused_value.find_variable().is_some() {
            return Some(());
        }
        self.finish_unused(unused_value)
    }

    /// Nothing goes on after a value given: `and` would.
    fn expect_effect_end(&mut self) -> Option<()> {
        self.ends_value_at(self.token_offset).then_some(())
    }

    /// After `$name =`: the value, into the variable.
    fn read_assigned(&mut self, variable_slot: u32, variable_line: u32) -> Option<()> {
        if let Some(plain_value) = self.take_plain_value() {
            let read_line = match plain_value.read_line {
                0 => 0,
                _ => variable_line,
            };
            self.emit_copy((plain_value.value_operand, read_line), variable_slot);
            return Some(());
        }
        self.enter_nesting()?;
        let assigned_value = self.read_expression(Some(variable_slot))?;
        self.nesting_depth -= 1;
        if let Some(read_variable) = assigned_value.find_variable() {
            self.emit_copy((read_variable.value_operand, variable_line), variable_slot);
            return Some(());
        }
        self.finish_into(assigned_value, variable_slot)
    }

    /// After `$name ??=`: the value, when the variable has none.
    fn read_filled(&mut self, variable_slot: u32, variable_line: u32) -> Option<()> {
        let mut branch_start = self.block_compiler.enter_branch();
        let present_jump = self.emit_present_jump(variable_slot, true);
        self.read_assigned(variable_slot, variable_line)?;
        self.block_compiler.patch_jump_here(present_jump);
        self.block_compiler.leave_branch(&mut branch_start);
        self.block_compiler.mark_slot_set(variable_slot);
        Some(())
    }

    fn emit_present_jump(&mut self, checked_slot: u32, jump_when: bool) -> usize {
        self.block_compiler.emit_instruction(
            CodeInstruction::JumpIfPresent {
                checked_slot,
                jump_when,
                target_index: 0,
            },
            InstructionPlace::default(),
        )
    }

    fn emit_step(&mut self, variable_slot: u32, step_direction: StepDirection, line_number: u32) {
        self.block_compiler.emit_instruction(
            CodeInstruction::StepSlot {
                variable_slot,
                step_direction,
            },
            create_place(line_number, [line_number, 0]),
        );
    }

    /// `(<condition>)`: the jumps taken when it counts as `jump_when`.
    fn read_condition(&mut self, jump_when: bool) -> Option<JumpList> {
        self.expect_mark(mark!("("))?;
        let condition_value = self.read_expression(None)?;
        self.expect_mark(mark!(")"))?;
        self.finish_branch(condition_value, jump_when)
    }

    /// The statement after `if (...)` or a loop's head, but not the form
    /// with `:`.
    fn read_body(&mut self) -> Option<()> {
        if self.is_mark_next(mark!(":")) {
            return None;
        }
        self.read_statement()
    }

    /// After `if`.
    fn read_if_branch(&mut self) -> Option<()> {
        let mut end_jumps = JumpList::default();
        let mut branch_start = self.block_compiler.enter_branch();
        loop {
            let false_jumps = self.read_condition(false)?;
            self.read_body()?;
            self.block_compiler.leave_branch(&mut branch_start);
            let has_elseif = self.peek_token().word_kind == word!("elseif");
            let has_else = self.peek_token().word_kind == word!("else");
            if !has_elseif && !has_else {
                self.land_here(false_jumps);
                break;
            }
            self.skip_token();
            if has_else && self.is_empty_body() {
                self.read_body()?;
                self.land_here(false_jumps);
                break;
            }
            end_jumps.add_jump(self.block_compiler.emit_jump());
            self.land_here(false_jumps);
            if has_elseif {
                continue;
            }
            if self.peek_token().word_kind == word!("if") {
                self.skip_token();
                continue;
            }
            self.read_body()?;
            self.block_compiler.leave_branch(&mut branch_start);
            break;
        }
        self.land_here(end_jumps);
        Some(())
    }

    /// Whether the body that comes next has nothing in it: `;` or `{}`.
    fn is_empty_body(&self) -> bool {
        let body_token = self.peek_token();
        body_token.is_mark(mark!(";"))
            || body_token.is_mark(mark!("{"))
                && self.token_items[self.token_offset..body_token.find_close_index()]
                    .iter()
                    .all(|direct_token| {
                        matches!(
                            direct_token.find_mark(),
                            Some(mark!(";") | mark!("{") | mark!("}"))
                        )
                    })
    }

    /// After `while`.
    fn read_while_loop(&mut self, line_number: u32) -> Option<()> {
        let condition_offset = self.token_offset;
        if !self.is_mark_next(mark!("(")) {
            return None;
        }
        self.token_offset = self.peek_token().find_close_index() + 1;
        let start_jump = self.block_compiler.emit_jump();
        let body_index = self.block_compiler.find_next_index();
        self.block_compiler.forget_reached(None);
        let mut branch_start = self.block_compiler.enter_branch();
        self.block_compiler.level_items.push(LevelJumps::default());
        self.read_body()?;
        self.block_compiler.leave_branch(&mut branch_start);
        self.block_compiler.patch_jump_here(start_jump);
        let leave_jumps = self.block_compiler.end_loop_body();
        // The condition's instructions come after the body's.
        let end_offset = self.token_offset;
        self.token_offset = condition_offset;
        let back_jumps = self.read_condition(true)?;
        self.token_offset = end_offset;
        self.block_compiler
            .aim_back_jumps(back_jumps, body_index, line_number);
        self.block_compiler.land_jumps(leave_jumps);
        Some(())
    }

    /// After `do`.
    fn read_do_loop(&mut self, line_number: u32) -> Option<()> {
        let body_index = self.block_compiler.find_next_index();
        self.block_compiler.forget_reached(None);
        let mut branch_start = self.block_compiler.enter_branch();
        self.block_compiler.level_items.push(LevelJumps::default());
        self.read_body()?;
        self.block_compiler.leave_branch(&mut branch_start);
        let leave_jumps = self.block_compiler.end_loop_body();
        if self.peek_token().word_kind != word!("while") {
            return None;
        }
        self.skip_token();
        let back_jumps = self.read_condition(true)?;
        self.expect_mark(mark!(";"))?;
        self.block_compiler
            .aim_back_jumps(back_jumps, body_index, line_number);
        self.block_compiler.land_jumps(leave_jumps);
        Some(())
    }

    /// After `for`.
    fn read_for_loop(&mut self, line_number: u32) -> Option<()> {
        if !self.is_mark_next(mark!("(")) {
            return None;
        }
        let close_offset = self.peek_token().find_close_index();
        self.skip_token();
        self.read_effect_list()?;
        self.expect_mark(mark!(";"))?;
        let condition_offset = self.token_offset;
        let condition_end = self.find_part_end(close_offset)?;
        let step_offset = condition_end + 1;
        let start_jump =
            (condition_end > condition_offset).then(|| self.block_compiler.emit_jump());
        let body_index = self.block_compiler.find_next_index();
        let stepped_slot = self
            .find_stepped_slot(step_offset, close_offset)
            .filter(|_| !self.may_change_variables(condition_offset, condition_end));
        self.block_compiler.forget_reached(stepped_slot);
        let mut branch_start = self.block_compiler.enter_branch();
        self.block_compiler.level_items.push(LevelJumps::default());
        self.token_offset = close_offset + 1;
        self.read_body()?;
        let end_offset = self.token_offset;
        let leave_jumps = self.block_compiler.end_loop_body();
        self.token_offset = step_offset;
        self.read_effect_list()?;
        if self.token_offset != close_offset {
            return None;
        }
        self.block_compiler.leave_branch(&mut branch_start);
        let back_jumps = match start_jump {
            Some(start_jump) => {
                self.block_compiler.patch_jump_here(start_jump);
                self.token_offset = condition_offset;
                let condition_value = self.read_expression(None)?;
                // Several conditions are rare: the other reader's.
                if self.token_offset != condition_end {
                    return None;
                }
                self.finish_branch(condition_value, true)?
            }
            None => JumpList::create_single(self.block_compiler.emit_jump()),
        };
        self.token_offset = end_offset;
        self.block_compiler
            .aim_back_jumps(back_jumps, body_index, line_number);
        self.block_compiler.land_jumps(leave_jumps);
        Some(())
    }

    /// After `foreach`: `(<value> as $key => $value)`, or with no key, and
    /// the body. What isn't a variable is the other reader's.
    fn read_array_walk(&mut self) -> Option<()> {
        self.expect_mark(mark!("("))?;
        let line_number = self.peek_token().line_number;
        let walked_value = self.read_expression(None)?;
        if self.peek_token().word_kind != word!("as") {
            return None;
        }
        self.skip_token();
        let mut value_target = self.take_walk_target()?;
        let mut key_target = None;
        if self.is_mark_next(mark!("=>")) {
            self.skip_token();
            key_target = Some(core::mem::replace(
                &mut value_target,
                self.take_walk_target()?,
            ));
        }
        self.expect_mark(mark!(")"))?;
        let walked_compiled = self.finish_value(walked_value)?;
        let array_walk = self.block_compiler.start_walk(
            walked_compiled,
            &value_target,
            key_target.as_ref(),
            line_number,
        );
        self.read_body()?;
        self.block_compiler.finish_walk(array_walk);
        Some(())
    }

    fn take_walk_target(&mut self) -> Option<AssignTarget> {
        let variable_token = self.peek_token();
        if variable_token.token_kind != DirectKind::VariableSlot {
            return None;
        }
        self.skip_token();
        Some(AssignTarget::VariableSlot(
            variable_token.token_number as usize,
        ))
    }

    /// Effects with `,` between them, up to a `;` or `)`; or none.
    fn read_effect_list(&mut self) -> Option<()> {
        if self.is_mark_next(mark!(";")) || self.is_mark_next(mark!(")")) {
            return Some(());
        }
        loop {
            self.read_effect()?;
            if !self.is_mark_next(mark!(",")) {
                return Some(());
            }
            self.skip_token();
        }
    }

    /// Where the `;` of a part of `for (...)` is.
    fn find_part_end(&self, close_offset: usize) -> Option<usize> {
        let mut token_index = self.token_offset;
        while token_index < close_offset {
            match self.token_items[token_index].find_mark() {
                Some(mark!(";")) => return Some(token_index),
                Some(mark!("(") | mark!("[") | mark!("{")) => {
                    token_index = self.token_items[token_index].find_close_index();
                }
                _ => {}
            }
            token_index += 1;
        }
        None
    }

    /// The variable the step of a `for` adds to, when it does only that.
    fn find_stepped_slot(&self, step_offset: usize, close_offset: usize) -> Option<u32> {
        let [first_token, second_token] = self.token_items[step_offset..close_offset] else {
            return None;
        };
        [(first_token, second_token), (second_token, first_token)]
            .into_iter()
            .find(|(variable_token, step_token)| {
                variable_token.token_kind == DirectKind::VariableSlot
                    && matches!(step_token.find_mark(), Some(mark!("++") | mark!("--")))
            })
            .map(|(variable_token, _)| variable_token.token_number as u32)
    }

    /// Whether the tokens have more in them than variables, values and
    /// operators on them.
    fn may_change_variables(&self, start_offset: usize, end_offset: usize) -> bool {
        self.token_items[start_offset..end_offset]
            .iter()
            .any(|direct_token| match direct_token.token_kind {
                DirectKind::NameWord => !matches!(
                    direct_token.word_kind,
                    word_kind if word_kind == word!("true")
                        || word_kind == word!("false")
                        || word_kind == word!("null")
                        || word_kind == word!("isset")
                        || word_kind == word!("empty")
                ),
                DirectKind::PunctuationMark => direct_token.find_mark().is_some_and(|mark_kind| {
                    matches!(
                        mark_kind,
                        mark!("=") | mark!("++") | mark!("--") | mark!("$")
                    ) || find_combine_operator(mark_kind).is_some()
                }),
                _ => false,
            })
    }

    /// After `break` or `continue`.
    fn read_level_jump(&mut self, is_continue: bool) -> Option<()> {
        let mut level_count = 1;
        if self.peek_token().token_kind == DirectKind::IntegerLiteral {
            level_count = self.peek_token().token_number as usize;
            self.skip_token();
        }
        let level_index = self.switch_level_items.len().checked_sub(level_count)?;
        // `continue` of a `switch` has a warning.
        if level_count == 0 || is_continue && self.switch_level_items[level_index] {
            return None;
        }
        self.expect_mark(mark!(";"))?;
        self.block_compiler.release_walks(level_count - 1);
        let jump_index = self.block_compiler.emit_jump();
        let level_jumps = self.block_compiler.find_level(level_count as u32);
        if is_continue {
            level_jumps.continue_jumps.push(jump_index);
        } else {
            level_jumps.leave_jumps.push(jump_index);
        }
        Some(())
    }

    /// After `unset`.
    fn read_unset(&mut self) -> Option<()> {
        self.expect_mark(mark!("("))?;
        loop {
            let variable_token = self.peek_token();
            if variable_token.token_kind != DirectKind::VariableSlot {
                return None;
            }
            self.skip_token();
            self.block_compiler.emit_instruction(
                CodeInstruction::UnsetSlot {
                    variable_slot: variable_token.token_number as u32,
                    keeps_room: false,
                },
                InstructionPlace::default(),
            );
            if self.is_mark_next(mark!(",")) {
                self.skip_token();
                if !self.is_mark_next(mark!(")")) {
                    continue;
                }
            }
            self.expect_mark(mark!(")"))?;
            return self.expect_mark(mark!(";"));
        }
    }

    /// After `switch`: `(<subject>) { ... }`. Every case's value comes
    /// first, then the statements of all of them.
    fn read_switch(&mut self, line_number: u32) -> Option<()> {
        self.expect_mark(mark!("("))?;
        let subject_value = self.read_expression(None)?;
        self.expect_mark(mark!(")"))?;
        let subject_compiled = self.finish_value(subject_value)?;
        if !self.is_mark_next(mark!("{")) {
            return None;
        }
        let close_offset = self.peek_token().find_close_index();
        self.skip_token();
        let mut branch_start = self.block_compiler.enter_branch();
        let mut case_places: Vec<CasePlace> = Vec::with_capacity(8);
        while self.token_offset < close_offset {
            let word_kind = self.peek_token().word_kind;
            self.skip_token();
            let is_default = word_kind == word!("default");
            let case_jumps = if word_kind == word!("case") {
                self.read_case_value(ComparisonOperator::IsEqual, (subject_compiled, line_number))?
            } else if is_default && !case_places.iter().any(|case_place| case_place.is_default) {
                JumpList::default()
            } else {
                return None;
            };
            self.expect_mark(mark!(":"))?;
            case_places.push(CasePlace {
                body_offset: self.token_offset,
                case_jumps,
                is_default,
            });
            self.skip_case_body(close_offset);
        }
        self.block_compiler.leave_branch(&mut branch_start);
        let other_jump = self.block_compiler.emit_jump();
        self.block_compiler.level_items.push(LevelJumps::default());
        let mut default_index = None;
        for case_place in case_places {
            if case_place.is_default {
                default_index = Some(self.block_compiler.find_next_index());
            }
            self.land_here(case_place.case_jumps);
            self.token_offset = case_place.body_offset;
            while self.token_offset < close_offset && !self.is_case_next() {
                self.read_statement()?;
            }
            self.block_compiler.leave_branch(&mut branch_start);
        }
        self.token_offset = close_offset + 1;
        let leave_jumps = self.block_compiler.end_loop_body();
        match default_index {
            Some(default_index) => self.block_compiler.patch_jump(other_jump, default_index),
            None => self.block_compiler.patch_jump_here(other_jump),
        }
        self.block_compiler.land_jumps(leave_jumps);
        Some(())
    }

    fn is_case_next(&self) -> bool {
        let word_kind = self.peek_token().word_kind;
        word_kind == word!("case") || word_kind == word!("default")
    }

    /// Moves to the next `case` or `default` of a `switch`, or its end.
    fn skip_case_body(&mut self, close_offset: usize) {
        while self.token_offset < close_offset && !self.is_case_next() {
            if let Some(mark!("(") | mark!("[") | mark!("{")) = self.peek_token().find_mark() {
                self.token_offset = self.peek_token().find_close_index();
            }
            self.skip_token();
        }
    }

    /// A value a `switch` or a `match` compares with its subject: the
    /// jumps taken when they are equal.
    fn read_case_value(
        &mut self,
        comparison_operator: ComparisonOperator,
        (subject_compiled, subject_line): (CompiledValue, u32),
    ) -> Option<JumpList> {
        let start_offset = self.token_offset;
        let case_value = self.read_expression(None)?;
        let case_line = self.find_value_end_line();
        // PHP names another line for some values it works out before it
        // compiles any of them: the other reader knows which.
        let case_tokens = &self.token_items[start_offset..self.token_offset];
        let is_known = match case_tokens {
            [case_token] => {
                case_value.find_written().is_none() || case_token.token_kind != DirectKind::NameWord
            }
            _ => case_tokens
                .iter()
                .any(|case_token| case_token.token_kind == DirectKind::VariableSlot),
        };
        if !is_known {
            return None;
        }
        if let Some(ScriptConstant::BooleanValue(wanted_value)) = self
            .block_compiler
            .find_constant(subject_compiled.value_operand)
            && (comparison_operator == ComparisonOperator::IsEqual || case_value.gives_boolean())
        {
            let jump_list = self.finish_branch(case_value, wanted_value)?;
            self.place_jumps(&jump_list, subject_line);
            return Some(jump_list);
        }
        let case_compiled = self.finish_value(case_value)?;
        let case_jump = self.block_compiler.emit_case_jump(
            comparison_operator,
            subject_compiled,
            (case_compiled, case_line),
        );
        Some(case_jump.map_or_else(JumpList::default, JumpList::create_single))
    }
}

// The values.
impl DirectReader<'_, '_> {
    /// A whole expression. When it is all that `wanted_slot` gets, what
    /// has several ends writes it there itself.
    fn read_expression(&mut self, wanted_slot: Option<u32>) -> Option<PendingValue> {
        self.enter_nesting()?;
        let mut left_value = self.read_unary(wanted_slot)?;
        if !self.ends_value_at(self.token_offset) {
            left_value = self.continue_binary(left_value, OR_LEVEL)?;
            left_value = self.continue_fallback(left_value, wanted_slot)?;
            if self.is_mark_next(mark!("?")) {
                left_value = self.continue_choice(left_value, wanted_slot)?;
            }
            let word_kind = self.peek_token().word_kind;
            if word_kind == word!("and") || word_kind == word!("or") || word_kind == word!("xor") {
                return None;
            }
        }
        self.nesting_depth -= 1;
        Some(left_value)
    }

    /// A value with operators that bind at least as `min_level`.
    fn read_binary(&mut self, min_level: u8, wanted_slot: Option<u32>) -> Option<PendingValue> {
        let left_value = self.read_unary(wanted_slot)?;
        if self.ends_value_at(self.token_offset) {
            return Some(left_value);
        }
        self.continue_binary(left_value, min_level)
    }

    fn continue_binary(
        &mut self,
        mut left_value: PendingValue,
        min_level: u8,
    ) -> Option<PendingValue> {
        let start_depth = self.nesting_depth;
        // A chain of three `.` or more is joined in fewer steps by the
        // other reader (`compile_join_chain`).
        let mut join_count = 0;
        while let Some((joining_operator, operator_level)) = self
            .peek_token()
            .find_mark()
            .and_then(find_joining_operator)
            && operator_level >= min_level
        {
            let operator_line = self.peek_token().line_number;
            self.skip_token();
            self.enter_nesting()?;
            let left_line = left_value.expression_line;
            match joining_operator {
                JoiningOperator::LogicOperator(logic_operator) => {
                    let decided_when = logic_operator == LogicOperator::LogicalOr;
                    let decided_jumps = self.finish_branch(left_value, decided_when)?;
                    let right_value = self.read_binary(operator_level + 1, None)?;
                    let expression_line = left_line.max(right_value.expression_line);
                    left_value = PendingValue::create_pending(
                        PendingKind::LogicValue {
                            decided_when,
                            decided_jumps,
                            right_value: Box::new(right_value),
                        },
                        expression_line,
                    );
                }
                JoiningOperator::PairOperator(pair_operation) => {
                    if matches!(pair_operation, PairOperation::JoinText) {
                        join_count += 1;
                        if join_count == 2 {
                            return None;
                        }
                    }
                    let left_rank = left_value.find_side_rank();
                    let left_compiled = self.finish_value(left_value)?;
                    if let Some(right_compiled) = self.take_plain_value() {
                        let line_number = self.find_last_line().max(operator_line);
                        let right_rank = if right_compiled.read_line > 0 {
                            SideRank::PlainVariable
                        } else {
                            SideRank::WrittenValue
                        };
                        left_value = self.create_compiled_pair(
                            pair_operation,
                            (left_compiled, left_rank),
                            (right_compiled, right_rank),
                            (line_number, line_number.max(left_line)),
                        )?;
                        break;
                    }
                    let right_value = self.read_binary(operator_level + 1, None)?;
                    let line_number = self.find_value_end_line().max(operator_line);
                    if matches!(operator_level, EQUALITY_LEVEL | ORDER_LEVEL)
                        && let Some((_, next_level)) = self
                            .peek_token()
                            .find_mark()
                            .and_then(find_joining_operator)
                        && next_level == operator_level
                    {
                        return None;
                    }
                    left_value = self.create_pair(
                        pair_operation,
                        (left_compiled, left_rank, left_line),
                        right_value,
                        line_number,
                    )?;
                }
            }
        }
        self.nesting_depth = start_depth;
        Some(left_value)
    }

    /// An operation on two values, worked out now when both are written in
    /// the code.
    fn create_pair(
        &mut self,
        pair_operation: PairOperation,
        (left_compiled, left_rank, left_line): (CompiledValue, SideRank, u32),
        right_value: PendingValue,
        line_number: u32,
    ) -> Option<PendingValue> {
        let right_rank = right_value.find_side_rank();
        let expression_line = line_number.max(left_line).max(right_value.expression_line);
        let right_compiled = self.finish_value(right_value)?;
        self.create_compiled_pair(
            pair_operation,
            (left_compiled, left_rank),
            (right_compiled, right_rank),
            (line_number, expression_line),
        )
    }

    /// [`Self::create_pair`], once both values are where they are read, with
    /// the operation's line and the whole value's.
    fn create_compiled_pair(
        &mut self,
        pair_operation: PairOperation,
        (left_compiled, left_rank): (CompiledValue, SideRank),
        (right_compiled, right_rank): (CompiledValue, SideRank),
        (line_number, expression_line): (u32, u32),
    ) -> Option<PendingValue> {
        if !matches!(left_compiled.value_operand, ValueOperand::SlotValue(_))
            && !matches!(right_compiled.value_operand, ValueOperand::SlotValue(_))
        {
            // One of them may be what `($name = 5)` gives.
            if left_rank != SideRank::WrittenValue || right_rank != SideRank::WrittenValue {
                return None;
            }
            let folded_operand = self.block_compiler.fold_pair(
                pair_operation,
                left_compiled.value_operand,
                right_compiled.value_operand,
            )?;
            let mut folded_value = self.create_constant_value(folded_operand)?;
            folded_value.expression_line = expression_line;
            return Some(folded_value);
        }
        let (left_compiled, right_compiled) = turn_sides(
            pair_operation,
            (left_rank, right_rank),
            (left_compiled, right_compiled),
        );
        Some(PendingValue::create_pending(
            PendingKind::PairValue {
                pair_operation,
                left_compiled,
                right_compiled,
                line_number,
            },
            expression_line,
        ))
    }

    /// A value written in the code; `None` for NAN, which warns when it is
    /// used.
    fn create_constant_value(&self, value_operand: ValueOperand) -> Option<PendingValue> {
        if let ValueOperand::ConstantItem(constant_index) = value_operand
            && let ScriptConstant::FloatNumber(float_value) =
                self.block_compiler.constant_items[constant_index as usize]
            && float_value.is_nan()
        {
            return None;
        }
        Some(PendingValue::create_written(value_operand))
    }

    /// `?? <other>` after a value, if it comes.
    fn continue_fallback(
        &mut self,
        mut checked_value: PendingValue,
        wanted_slot: Option<u32>,
    ) -> Option<PendingValue> {
        if !self.is_mark_next(mark!("??")) {
            return Some(checked_value);
        }
        self.skip_token();
        self.enter_nesting()?;
        let checked_line = checked_value.expression_line;
        if checked_value.is_bare()
            && let PendingKind::LastInstruction(code_instruction, instruction_place) =
                &mut checked_value.pending_kind
        {
            match code_instruction {
                // With no warning for a character that isn't there.
                CodeInstruction::ReadOffset {
                    container_operand,
                    read_kind,
                    ..
                } => {
                    if !self.is_variable_operand(*container_operand) {
                        return None;
                    }
                    *read_kind = OffsetReadKind::FallbackCheck;
                    instruction_place.operand_lines[0] = 0;
                }
                CodeInstruction::ReadByName { is_quiet, .. } => *is_quiet = true,
                _ => {}
            }
        }
        let checked_compiled = self.finish_value(checked_value)?;
        let ValueOperand::SlotValue(checked_slot) = checked_compiled.value_operand else {
            return None;
        };
        let target_slot = self.find_wanted_slot(wanted_slot);
        let present_jump = self.emit_present_jump(checked_slot, true);
        let first_value = self.read_binary(OR_LEVEL, Some(target_slot))?;
        let other_value = self.continue_fallback(first_value, Some(target_slot))?;
        let expression_line = checked_line.max(other_value.expression_line);
        self.finish_into(other_value, target_slot)?;
        let end_jump = (checked_slot != target_slot).then(|| self.block_compiler.emit_jump());
        self.block_compiler.patch_jump_here(present_jump);
        if let Some(end_jump) = end_jump {
            self.emit_copy((ValueOperand::SlotValue(checked_slot), 0), target_slot);
            self.block_compiler.patch_jump_here(end_jump);
        }
        self.nesting_depth -= 1;
        // `$a ?? $b ? $c : $d`: the slot is not for this value.
        if self.is_mark_next(mark!("?")) {
            return None;
        }
        Some(PendingValue::create_pending(
            PendingKind::PlacedValue(target_slot),
            expression_line,
        ))
    }

    fn is_variable_operand(&self, value_operand: ValueOperand) -> bool {
        let variable_count = self.count_variables();
        matches!(value_operand, ValueOperand::SlotValue(slot_index) if slot_index < variable_count)
    }

    fn find_wanted_slot(&mut self, wanted_slot: Option<u32>) -> u32 {
        wanted_slot.unwrap_or_else(|| self.block_compiler.allocate_temporary())
    }

    /// At the `?` of `<condition> ? <chosen> : <other>` or `?:`.
    fn continue_choice(
        &mut self,
        condition_value: PendingValue,
        wanted_slot: Option<u32>,
    ) -> Option<PendingValue> {
        let condition_line = self.find_value_end_line();
        self.skip_token();
        self.enter_nesting()?;
        let mut expression_line = condition_value.expression_line;
        let target_slot = self.find_wanted_slot(wanted_slot);
        let other_jumps = if self.is_mark_next(mark!(":")) {
            let condition_compiled = self.finish_value(condition_value)?;
            let other_jump = self.block_compiler.emit_instruction(
                CodeInstruction::JumpIfValue {
                    condition_operand: condition_compiled.value_operand,
                    jump_when: false,
                    target_index: 0,
                },
                create_place(condition_line, [condition_compiled.read_line, 0]),
            );
            self.emit_copy((condition_compiled.value_operand, 0), target_slot);
            JumpList::create_single(other_jump)
        } else {
            let other_jumps = self.finish_branch(condition_value, false)?;
            self.place_jumps(&other_jumps, condition_line);
            let chosen_value = self.read_expression(Some(target_slot))?;
            expression_line = expression_line.max(chosen_value.expression_line);
            self.finish_into(chosen_value, target_slot)?;
            other_jumps
        };
        self.expect_mark(mark!(":"))?;
        let end_jump = self.block_compiler.emit_jump();
        self.land_here(other_jumps);
        let binary_value = self.read_binary(OR_LEVEL, Some(target_slot))?;
        let other_value = self.continue_fallback(binary_value, Some(target_slot))?;
        expression_line = expression_line.max(other_value.expression_line);
        self.finish_into(other_value, target_slot)?;
        self.block_compiler.patch_jump_here(end_jump);
        self.nesting_depth -= 1;
        if self.is_mark_next(mark!("?")) {
            return None;
        }
        Some(PendingValue::create_pending(
            PendingKind::PlacedValue(target_slot),
            expression_line,
        ))
    }

    /// Whether the next tokens are `(...)` with nothing after them.
    fn is_whole_group(&self) -> bool {
        let open_token = self.peek_token();
        open_token.is_mark(mark!("(")) && self.ends_whole_at(open_token.find_close_index() + 1)
    }

    /// A value with what comes before it (`!`, `-`, a cast) and after it.
    fn read_unary(&mut self, wanted_slot: Option<u32>) -> Option<PendingValue> {
        let first_token = self.peek_token();
        let line_number = first_token.line_number;
        let is_plain = !self
            .peek_next_token()
            .find_mark()
            .is_some_and(MarkKind::continues_value);
        let plain_value = match first_token.token_kind {
            DirectKind::VariableSlot if is_plain => {
                PendingValue::create_variable(first_token.token_number as u32, line_number)
            }
            DirectKind::VariableSlot => return self.read_power(wanted_slot),
            DirectKind::IntegerLiteral if is_plain => PendingValue::create_written(
                ValueOperand::ConstantValue(first_token.token_number as i64),
            ),
            DirectKind::SourceText | DirectKind::OwnedText if is_plain => {
                let value_operand = self.add_text_token(first_token);
                PendingValue::create_written(value_operand)
            }
            DirectKind::CastMark => return self.read_cast(first_token),
            DirectKind::PunctuationMark => {
                return match first_token.find_mark() {
                    Some(mark!("!")) => {
                        self.skip_token();
                        self.enter_nesting()?;
                        let mut negated_value = self.read_unary(None)?;
                        self.nesting_depth -= 1;
                        if negated_value.silence_slot.is_some() {
                            let expression_line = negated_value.expression_line;
                            let silenced_compiled = self.finish_value(negated_value)?;
                            negated_value = PendingValue::create_pending(
                                PendingKind::ReadyValue(silenced_compiled),
                                expression_line,
                            );
                        }
                        negated_value.negation_count += 1;
                        Some(negated_value)
                    }
                    Some(mark!("@")) => self.read_silenced(),
                    Some(mark!("-")) => {
                        self.read_signed(ArithmeticOperator::MultiplyOperator, -1, line_number)
                    }
                    Some(mark!("+")) => {
                        self.read_signed(ArithmeticOperator::MultiplyOperator, 1, line_number)
                    }
                    Some(mark!("~")) => {
                        self.read_signed(ArithmeticOperator::BitNotOperator, 0, line_number)
                    }
                    _ => self.read_power(wanted_slot),
                };
            }
            _ => return self.read_power(wanted_slot),
        };
        self.skip_token();
        Some(plain_value)
    }

    /// `@<value>`.
    fn read_silenced(&mut self) -> Option<PendingValue> {
        self.skip_token();
        // `@(...)` may have several ends.
        if self.is_mark_next(mark!("(")) {
            return None;
        }
        self.enter_nesting()?;
        let saved_slot = self.block_compiler.allocate_temporary();
        self.block_compiler.emit_instruction(
            CodeInstruction::SilenceStart { saved_slot },
            InstructionPlace::default(),
        );
        let mut silenced_value = self.read_unary(None)?;
        self.nesting_depth -= 1;
        if silenced_value.silence_slot.is_some()
            || matches!(silenced_value.pending_kind, PendingKind::PlacedValue(_))
        {
            return None;
        }
        silenced_value.silence_slot = Some(saved_slot);
        Some(silenced_value)
    }

    /// `-<value>` and the like: an operation with a whole number.
    fn read_signed(
        &mut self,
        arithmetic_operator: ArithmeticOperator,
        right_number: i64,
        sign_line: u32,
    ) -> Option<PendingValue> {
        self.skip_token();
        self.enter_nesting()?;
        let signed_value = self.read_unary(None)?;
        self.nesting_depth -= 1;
        let line_number = self.find_value_end_line().max(sign_line);
        let signed_rank = signed_value.find_side_rank();
        let signed_line = signed_value.expression_line;
        let signed_compiled = self.finish_value(signed_value)?;
        self.create_pair(
            PairOperation::ComputeArithmetic(arithmetic_operator),
            (signed_compiled, signed_rank, signed_line),
            PendingValue::create_written(ValueOperand::ConstantValue(right_number)),
            line_number,
        )
    }

    fn read_cast(&mut self, cast_token: DirectToken) -> Option<PendingValue> {
        self.skip_token();
        self.enter_nesting()?;
        let inner_value = self.read_unary(None)?;
        self.nesting_depth -= 1;
        let line_number = self.find_value_end_line().max(cast_token.line_number);
        let cast_kind = match cast_token.token_number {
            0 => CastKind::IntegerNumber,
            1 => CastKind::FloatNumber,
            _ => CastKind::TextBytes,
        };
        let inner_compiled = self.finish_value(inner_value)?;
        self.create_cast(cast_kind, inner_compiled, line_number)
    }

    /// `(int)` and the other casts of a value that is read.
    fn create_cast(
        &mut self,
        cast_kind: CastKind,
        inner_compiled: CompiledValue,
        line_number: u32,
    ) -> Option<PendingValue> {
        if let Some(script_constant) = self
            .block_compiler
            .find_constant(inner_compiled.value_operand)
        {
            let source_operand = self
                .block_compiler
                .add_constant(cast_constant(cast_kind, &script_constant)?);
            return Some(PendingValue::create_pending(
                PendingKind::LastInstruction(
                    CodeInstruction::CopyValue {
                        target_slot: 0,
                        source_operand,
                    },
                    InstructionPlace::default(),
                ),
                line_number,
            ));
        }
        Some(PendingValue::create_pending(
            PendingKind::LastInstruction(
                CodeInstruction::CastValue {
                    cast_kind,
                    target_slot: 0,
                    source_operand: inner_compiled.value_operand,
                },
                create_place(line_number, [inner_compiled.read_line, 0]),
            ),
            line_number,
        ))
    }

    /// A value, and `** <value>` after it.
    fn read_power(&mut self, wanted_slot: Option<u32>) -> Option<PendingValue> {
        let base_value = self.read_postfix(wanted_slot)?;
        if !self.is_mark_next(mark!("**")) {
            return Some(base_value);
        }
        let power_line = self.peek_token().line_number;
        self.skip_token();
        self.enter_nesting()?;
        let base_rank = base_value.find_side_rank();
        let base_line = base_value.expression_line;
        let base_compiled = self.finish_value(base_value)?;
        let exponent_value = self.read_unary(None)?;
        self.nesting_depth -= 1;
        let line_number = self.find_value_end_line().max(power_line);
        self.create_pair(
            PairOperation::ComputeArithmetic(ArithmeticOperator::PowerOperator),
            (base_compiled, base_rank, base_line),
            exponent_value,
            line_number,
        )
    }

    /// A value, with the offsets, the call, the `++` or the value given
    /// after it.
    fn read_postfix(&mut self, wanted_slot: Option<u32>) -> Option<PendingValue> {
        let first_token = self.peek_token();
        if first_token.token_kind != DirectKind::VariableSlot {
            let primary_value = self.read_primary(wanted_slot)?;
            // What may come after a value that is no variable is rare.
            return match self.peek_token().find_mark() {
                Some(mark_kind) if mark_kind != mark!("**") && mark_kind.continues_value() => None,
                _ => Some(primary_value),
            };
        }
        self.skip_token();
        let variable_slot = first_token.token_number as u32;
        let line_number = first_token.line_number;
        let variable_value = PendingValue::create_variable(variable_slot, line_number);
        match self.peek_token().find_mark() {
            Some(mark!("[")) => {
                let read_value = self.read_offset_list(variable_value)?;
                match self.peek_token().find_mark() {
                    Some(mark_kind) if mark_kind != mark!("**") && mark_kind.continues_value() => {
                        None
                    }
                    _ => Some(read_value),
                }
            }
            // Which function it calls, and what that takes by reference, is
            // known only then.
            Some(mark!("(")) => None,
            Some(step_mark @ (mark!("++") | mark!("--"))) => {
                self.skip_token();
                Some(PendingValue::create_pending(
                    PendingKind::LastInstruction(
                        CodeInstruction::StepInto {
                            target_slot: 0,
                            variable_slot,
                            step_direction: if step_mark == mark!("++") {
                                StepDirection::StepUp
                            } else {
                                StepDirection::StepDown
                            },
                        },
                        create_place(line_number, [line_number, 0]),
                    ),
                    line_number,
                ))
            }
            Some(mark!("=")) => {
                self.skip_token();
                self.enter_nesting()?;
                let assigned_value = self.read_expression(None)?;
                self.nesting_depth -= 1;
                let expression_line = assigned_value.expression_line;
                let assigned_compiled = self.finish_value(assigned_value)?;
                // The value given is a copy: the variable may change.
                let result_compiled = if assigned_compiled.read_line > 0 {
                    self.block_compiler
                        .copy_read_value(assigned_compiled, line_number)
                } else {
                    assigned_compiled
                };
                self.emit_copy((result_compiled.value_operand, 0), variable_slot);
                Some(PendingValue::create_pending(
                    PendingKind::ReadyValue(result_compiled),
                    expression_line,
                ))
            }
            Some(mark_kind)
                if mark_kind == mark!("??=") || find_combine_operator(mark_kind).is_some() =>
            {
                None
            }
            _ => Some(variable_value),
        }
    }

    /// `[<key>]` after a value, as many as there are.
    fn read_offset_list(&mut self, mut container_value: PendingValue) -> Option<PendingValue> {
        while self.is_mark_next(mark!("[")) {
            self.skip_token();
            let container_compiled = self.finish_value(container_value)?;
            let key_value = self.read_expression(None)?;
            let line_number = self.find_value_end_line();
            self.expect_mark(mark!("]"))?;
            // Two keys or more are a path, which the other reader makes.
            if self.is_mark_next(mark!("[")) {
                return None;
            }
            let key_compiled = self.finish_value(key_value)?;
            container_value = PendingValue::create_pending(
                PendingKind::LastInstruction(
                    CodeInstruction::ReadOffset {
                        target_slot: 0,
                        container_operand: container_compiled.value_operand,
                        key_operand: key_compiled.value_operand,
                        read_kind: OffsetReadKind::PlainRead,
                        is_compared: false,
                    },
                    create_pair_place(line_number, container_compiled, key_compiled),
                ),
                line_number,
            );
        }
        Some(container_value)
    }

    fn count_variables(&self) -> u32 {
        self.variable_count
    }

    /// A value that starts with a name, a string's start, a `(`...
    fn read_primary(&mut self, wanted_slot: Option<u32>) -> Option<PendingValue> {
        let first_token = self.peek_token();
        let line_number = first_token.line_number;
        match first_token.token_kind {
            DirectKind::IntegerLiteral => {
                self.skip_token();
                Some(PendingValue::create_written(ValueOperand::ConstantValue(
                    first_token.token_number as i64,
                )))
            }
            DirectKind::FloatLiteral => {
                self.skip_token();
                let float_value = f64::from_bits(first_token.token_number);
                Some(PendingValue::create_written(
                    self.block_compiler
                        .add_constant(ScriptConstant::FloatNumber(float_value)),
                ))
            }
            DirectKind::SourceText | DirectKind::OwnedText => {
                self.skip_token();
                let value_operand = self.add_text_token(first_token);
                Some(PendingValue::create_written(value_operand))
            }
            DirectKind::TemplateStart => self.read_template(),
            DirectKind::PunctuationMark => match first_token.find_mark() {
                Some(mark!("(")) => {
                    let inner_slot = wanted_slot.filter(|_| self.is_whole_group());
                    self.skip_token();
                    let inner_value = self.read_expression(inner_slot)?;
                    self.expect_mark(mark!(")"))?;
                    Some(inner_value)
                }
                Some(step_mark @ (mark!("++") | mark!("--"))) => {
                    self.skip_token();
                    let variable_token = self.peek_token();
                    if variable_token.token_kind != DirectKind::VariableSlot
                        || self.peek_next_token().is_mark(mark!("["))
                    {
                        return None;
                    }
                    self.skip_token();
                    let variable_slot = variable_token.token_number as u32;
                    let step_direction = if step_mark == mark!("++") {
                        StepDirection::StepUp
                    } else {
                        StepDirection::StepDown
                    };
                    self.emit_step(variable_slot, step_direction, variable_token.line_number);
                    Some(PendingValue::create_pending(
                        PendingKind::LastInstruction(
                            CodeInstruction::CopyValue {
                                target_slot: 0,
                                source_operand: ValueOperand::SlotValue(variable_slot),
                            },
                            InstructionPlace::default(),
                        ),
                        variable_token.line_number,
                    ))
                }
                // `$$name`
                Some(mark!("$")) => {
                    self.skip_token();
                    let name_token = self.peek_token();
                    if name_token.token_kind != DirectKind::VariableSlot {
                        return None;
                    }
                    self.skip_token();
                    Some(PendingValue::create_pending(
                        PendingKind::LastInstruction(
                            CodeInstruction::ReadByName {
                                target_slot: 0,
                                name_operand: ValueOperand::SlotValue(
                                    name_token.token_number as u32,
                                ),
                                frame_index: 0,
                                is_quiet: false,
                                is_taken: false,
                            },
                            create_place(line_number, [name_token.line_number, 0]),
                        ),
                        line_number,
                    ))
                }
                _ => None,
            },
            DirectKind::NameWord => self.read_named_value(first_token, wanted_slot),
            _ => None,
        }
    }

    /// A value that starts with a name: a call, a constant, `include`...
    fn read_named_value(
        &mut self,
        name_token: DirectToken,
        wanted_slot: Option<u32>,
    ) -> Option<PendingValue> {
        let word_kind = name_token.word_kind;
        let line_number = name_token.line_number;
        self.skip_token();
        let is_call = self.is_mark_next(mark!("("));
        if word_kind == WordKind::OTHER_NAME {
            return if is_call {
                self.read_function_call(name_token)
            } else {
                self.read_constant_name(name_token)
            };
        }
        if is_call {
            if word_kind.is_own_call() {
                return self.read_own_call(name_token);
            }
            if word_kind == word!("isset") {
                return self.read_isset();
            }
            if word_kind == word!("empty") {
                return self.read_empty();
            }
            if word_kind == word!("rand") {
                return self.read_rand_call(line_number);
            }
            if word_kind == word!("match") {
                return self.read_match(wanted_slot);
            }
        }
        // What it includes may give any variable here a reference, which the
        // other reader's steps look for.
        if [
            word!("include"),
            word!("require_once"),
            word!("require"),
            word!("include_once"),
        ]
        .contains(&word_kind)
        {
            return None;
        }
        if is_call {
            return None;
        }
        let script_constant = if word_kind == word!("true") {
            ScriptConstant::BooleanValue(true)
        } else if word_kind == word!("false") {
            ScriptConstant::BooleanValue(false)
        } else if word_kind == word!("null") {
            ScriptConstant::NullValue
        } else if word_kind == word!("__line__") {
            ScriptConstant::IntegerNumber(i64::from(line_number))
        } else if word_kind == word!("__file__") || word_kind == word!("__dir__") {
            let place_text = if word_kind == word!("__file__") {
                self.real_path
            } else {
                find_folder_path(self.real_path)
            };
            // Read where it runs: a text written in the code, as PHP has it.
            ScriptConstant::TextBytes(place_text.as_bytes().to_vec())
        } else {
            return None;
        };
        Some(PendingValue::create_written(
            self.block_compiler.add_constant(script_constant),
        ))
    }

    /// A constant: one of PHP's that nphp knows, or one the script makes.
    fn read_constant_name(&mut self, name_token: DirectToken) -> Option<PendingValue> {
        let constant_name = self.find_name_text(name_token).as_bytes();
        let known_constant =
            if let Some(level_value) = crate::php_messages::find_level_constant(constant_name) {
                Some(ScriptConstant::IntegerNumber(level_value))
            } else {
                match find_number_constant(constant_name) {
                    Some(ValueView::IntegerNumber(integer_value)) => {
                        Some(ScriptConstant::IntegerNumber(integer_value))
                    }
                    Some(ValueView::FloatNumber(float_value)) => {
                        Some(ScriptConstant::FloatNumber(float_value))
                    }
                    Some(ValueView::TextBytes(text_bytes)) => {
                        Some(ScriptConstant::TextBytes(text_bytes.to_vec()))
                    }
                    _ => None,
                }
            };
        if let Some(known_constant) = known_constant {
            let value_operand = self.block_compiler.add_constant(known_constant);
            return self.create_constant_value(value_operand);
        }
        if let Some(constant_item) = find_constant(constant_name) {
            let value_operand = self
                .block_compiler
                .add_constant(create_extension_constant(constant_item.constant_value));
            return self.create_constant_value(value_operand);
        }
        if is_php_constant(constant_name) {
            return None;
        }
        let name_operand = self.block_compiler.add_text(constant_name);
        let cache_index = self.block_compiler.constant_site_count;
        self.block_compiler.constant_site_count += 1;
        let line_number = name_token.line_number;
        Some(PendingValue::create_pending(
            PendingKind::LastInstruction(
                CodeInstruction::ReadConstant {
                    target_slot: 0,
                    name_operand,
                    cache_index,
                },
                create_place(line_number, [0, 0]),
            ),
            line_number,
        ))
    }

    /// How many values the call whose `(` comes next gives.
    fn count_arguments(&self) -> u32 {
        let open_token = self.peek_token();
        let close_index = open_token.find_close_index();
        if close_index == self.token_offset + 1 {
            return 0;
        }
        let is_comma_last = self.token_items[close_index - 1].is_mark(mark!(","));
        open_token.count_commas() + 1 - u32::from(is_comma_last)
    }

    /// At the `(` of a call of a function the code doesn't declare: it is
    /// found by its name when the call runs.
    fn read_function_call(&mut self, name_token: DirectToken) -> Option<PendingValue> {
        let function_name = self.find_name_text(name_token);
        let is_known = self.function_items.iter().any(|script_function| {
            script_function
                .function_name
                .eq_ignore_ascii_case(function_name)
        });
        // An extension's is found by its name too, and is no function a
        // declaration could make.
        if !is_known && find_function_name(function_name).is_none() {
            // One that isn't declared yet, or that takes or gives a
            // reference, is the other reader's.
            if is_php_function(function_name) || !(self.plain_finder)(function_name) {
                return None;
            }
            self.function_items.push(ScriptFunction {
                function_name: function_name.to_string(),
                first_name: None,
                function_body: None,
                is_called: true,
                is_spread_called: false,
                call_index: self.function_items.len(),
                is_contested: true,
                is_unnamed: false,
            });
        }
        let name_operand = self.block_compiler.add_text(function_name.as_bytes());
        self.read_found_call(
            PendingValue::create_written(name_operand),
            name_token.line_number,
        )
    }

    /// At the `(` of a call of the function a value names.
    fn read_found_call(
        &mut self,
        name_value: PendingValue,
        line_number: u32,
    ) -> Option<PendingValue> {
        let callee_slot = self.block_compiler.allocate_temporary();
        let mut name_compiled = self.finish_value(name_value)?;
        let argument_count = self.count_arguments();
        if argument_count != 0 {
            name_compiled = self.block_compiler.keep_called_value(name_compiled);
        }
        self.emit_found_name(
            (callee_slot, FindKind::VariableCall),
            name_compiled,
            line_number,
        );
        self.skip_token();
        self.read_call_values(callee_slot, argument_count, false, line_number)
    }

    fn emit_found_name(
        &mut self,
        (callee_slot, find_kind): (u32, FindKind),
        name_compiled: CompiledValue,
        line_number: u32,
    ) {
        self.block_compiler.emit_instruction(
            CodeInstruction::FindFunction {
                target_slot: callee_slot,
                name_operand: name_compiled.value_operand,
                find_kind,
            },
            create_place(line_number, [name_compiled.read_line, 0]),
        );
    }

    /// The values of a call, up to its `)`, each into its slot.
    fn read_call_values(
        &mut self,
        callee_slot: u32,
        argument_count: u32,
        reads_late: bool,
        line_number: u32,
    ) -> Option<PendingValue> {
        // A first value that is read after the second one.
        let mut late_value: Option<CompiledValue> = None;
        let argument_slot = self.block_compiler.slot_count;
        self.block_compiler.slot_count += argument_count;
        for argument_index in 0..argument_count {
            // An argument given by its name.
            if self.peek_token().token_kind == DirectKind::NameWord
                && self.peek_next_token().is_mark(mark!(":"))
            {
                return None;
            }
            let target_slot = argument_slot + argument_index;
            let mut emit_late = |direct_reader: &mut Self| {
                if let Some(first_value) = late_value.take() {
                    direct_reader.emit_copy(
                        (first_value.value_operand, first_value.read_line),
                        argument_slot,
                    );
                }
            };
            if let Some(plain_value) = self.take_plain_value() {
                emit_late(self);
                if reads_late && argument_index == 0 && plain_value.read_line > 0 {
                    late_value = Some(plain_value);
                } else {
                    self.emit_copy(
                        (plain_value.value_operand, plain_value.read_line),
                        target_slot,
                    );
                }
            } else {
                let argument_value = self.read_expression(Some(target_slot))?;
                if let Some(first_value) = argument_value.find_variable()
                    && reads_late
                    && argument_index == 0
                {
                    late_value = Some(first_value);
                } else {
                    if argument_value.find_written().is_some()
                        || argument_value.find_variable().is_some()
                    {
                        emit_late(self);
                    }
                    self.finish_into(argument_value, target_slot)?;
                    emit_late(self);
                }
            }
            if self.is_mark_next(mark!(",")) {
                self.skip_token();
            }
        }
        self.expect_mark(mark!(")"))?;
        Some(PendingValue::create_called(
            PendingKind::LastInstruction(
                CodeInstruction::CallFound {
                    target_slot: 0,
                    callee_slot,
                    argument_slot,
                    argument_count,
                },
                create_place(line_number, [0, 0]),
            ),
            line_number,
        ))
    }

    /// After a value of a call: whether the values after it are only
    /// variables and written values, which can't change it.
    fn are_rest_simple(&self) -> bool {
        let mut rest_tokens = self.token_items[self.token_offset..].iter().copied();
        let mut next_token = rest_tokens.next();
        while next_token.is_some_and(|comma_token| comma_token.is_mark(mark!(","))) {
            let mut value_token = rest_tokens.next();
            if value_token.is_some_and(|sign_token| {
                sign_token.is_mark(mark!("-")) || sign_token.is_mark(mark!("+"))
            }) {
                value_token = rest_tokens.next().filter(|number_token| {
                    matches!(
                        number_token.token_kind,
                        DirectKind::IntegerLiteral | DirectKind::FloatLiteral
                    )
                });
            }
            let Some(value_token) = value_token else {
                return false;
            };
            match value_token.token_kind {
                DirectKind::VariableSlot
                | DirectKind::IntegerLiteral
                | DirectKind::FloatLiteral
                | DirectKind::SourceText
                | DirectKind::OwnedText => {}
                DirectKind::NameWord
                    if ["true", "false", "null"].iter().any(|constant_name| {
                        constant_name.eq_ignore_ascii_case(self.find_name_text(value_token))
                    }) => {}
                // The comma after the last value.
                DirectKind::PunctuationMark => return value_token.is_mark(mark!(")")),
                _ => return false,
            }
            next_token = rest_tokens.next();
        }
        next_token.is_some_and(|close_token| close_token.is_mark(mark!(")")))
    }

    /// [`BlockCompiler::join_written_list`] for the values of a call, up to
    /// its `)`. `None`, with nothing read, for any others.
    fn read_written_list(
        &mut self,
        line_number: u32,
    ) -> Option<(CodeInstruction, InstructionPlace)> {
        let rest_tokens = &self.token_items[self.token_offset..];
        let (glue_token, list_offset) = match rest_tokens {
            [glue_token, comma_token, ..]
                if matches!(
                    glue_token.token_kind,
                    DirectKind::SourceText | DirectKind::OwnedText
                ) && comma_token.is_mark(mark!(",")) =>
            {
                (Some(*glue_token), 2)
            }
            _ => (None, 0),
        };
        let [open_token, value_tokens @ ..] = rest_tokens.get(list_offset..)? else {
            return None;
        };
        if !open_token.is_mark(mark!("[")) {
            return None;
        }
        // Each value, and the mark after it.
        let mut value_count = 0;
        loop {
            let [value_token, mark_token] = *value_tokens.get(value_count * 2..)?.first_chunk()?;
            let is_joined = match value_token.token_kind {
                DirectKind::VariableSlot => self
                    .block_compiler
                    .is_joined_variable(value_token.token_number as u32),
                DirectKind::IntegerLiteral | DirectKind::SourceText | DirectKind::OwnedText => true,
                _ => false,
            };
            value_count += 1;
            if !is_joined || value_count > JOINED_PART_COUNT {
                return None;
            }
            if mark_token.is_mark(mark!("]")) {
                break;
            }
            if !mark_token.is_mark(mark!(",")) {
                return None;
            }
        }
        if !value_tokens.get(value_count * 2)?.is_mark(mark!(")")) {
            return None;
        }
        let glue_bytes = glue_token.map_or(Vec::new(), |glue_token| {
            self.find_token_text(glue_token).to_vec()
        });
        if !is_joined_count(value_count, &glue_bytes) {
            return None;
        }
        self.token_offset += list_offset + 1;
        let mut value_items = Vec::with_capacity(value_count);
        for _ in 0..value_count {
            let plain_value = self.take_plain_value()?;
            value_items.push(match plain_value.value_operand {
                ValueOperand::ConstantValue(integer_value) => ValueOperand::ConstantItem(
                    self.block_compiler
                        .find_constant_index(ScriptConstant::IntegerNumber(integer_value)),
                ),
                value_operand => value_operand,
            });
            self.skip_token();
        }
        self.expect_mark(mark!(")"))?;
        Some(
            self.block_compiler
                .create_joined_list(&glue_bytes, &value_items, line_number),
        )
    }

    /// The values of a call of a function on arrays, up to its `)`, looked
    /// at where they are when it runs ([`CodeInstruction::CallArray`]).
    fn read_array_call(
        &mut self,
        function_number: i64,
        argument_count: u32,
        line_number: u32,
    ) -> Option<PendingValue> {
        if matches!(
            find_part_number(function_number),
            JOIN_ITEMS_FUNCTION | JOIN_ITEMS_ALIAS_FUNCTION
        ) && let Some((join_instruction, join_place)) = self.read_written_list(line_number)
        {
            return Some(PendingValue::create_called(
                PendingKind::LastInstruction(join_instruction, join_place),
                line_number,
            ));
        }
        let mut call_operands = self.block_compiler.start_call_operands();
        let mut reads_late = reads_values_late(function_number);
        for argument_index in 0..argument_count {
            // An argument given by its name.
            if self.peek_token().token_kind == DirectKind::NameWord
                && self.peek_next_token().is_mark(mark!(":"))
            {
                return None;
            }
            let argument_value = self.read_expression(None)?;
            let argument_compiled = self.finish_value(argument_value)?;
            // What comes after a variable may change it.
            let stays_variable = reads_late || self.are_rest_simple();
            if argument_index == 0
                && function_number == FORMAT_TEXT_FUNCTION
                && let Some(ScriptConstant::TextBytes(format_bytes)) = self
                    .block_compiler
                    .find_constant(argument_compiled.value_operand)
            {
                reads_late =
                    is_joined_format(function_number, &format_bytes, argument_count as usize);
            }
            self.block_compiler.add_call_operand(
                &mut call_operands,
                argument_compiled,
                stays_variable,
                line_number,
            );
            if self.is_mark_next(mark!(",")) {
                self.skip_token();
            }
        }
        self.expect_mark(mark!(")"))?;
        let (call_instruction, call_place) = self.block_compiler.create_placed_call(
            &mut call_operands,
            function_number,
            line_number,
        );
        Some(PendingValue::create_called(
            PendingKind::LastInstruction(call_instruction, call_place),
            line_number,
        ))
    }

    /// At the `(` of a call of one of nphp's own functions.
    fn read_own_call(&mut self, name_token: DirectToken) -> Option<PendingValue> {
        let line_number = name_token.line_number;
        let word_kind = name_token.word_kind;
        let argument_count = self.count_arguments();
        if word_kind == word!("mt_rand") && self.is_written_range() {
            return self.read_rand_call(line_number);
        }
        self.skip_token();
        if word_kind == word!("function_exists") || word_kind == word!("is_callable") {
            if argument_count != 1 {
                return None;
            }
            let checked_value = self.read_expression(None)?;
            let checked_compiled = self.finish_value(checked_value)?;
            self.expect_mark(mark!(")"))?;
            return Some(PendingValue::create_called(
                PendingKind::LastInstruction(
                    CodeInstruction::CheckFunction {
                        target_slot: 0,
                        checked_operand: checked_compiled.value_operand,
                        find_kind: if word_kind == word!("function_exists") {
                            FindKind::ExistsCheck
                        } else {
                            FindKind::CallableCheck
                        },
                    },
                    create_place(line_number, [checked_compiled.read_line, 0]),
                ),
                line_number,
            ));
        }
        if word_kind == word!("func_num_args") || word_kind == word!("func_get_arg") {
            return None;
        }
        // What works on the scope's variables, or on an array's own
        // pointer: the other reader's.
        if word_kind == word!("compact")
            || word_kind == word!("extract")
            || word_kind == word!("get_defined_vars")
            || word_kind == word!("current")
            || word_kind == word!("pos")
            || word_kind == word!("key")
            || word_kind == word!("next")
            || word_kind == word!("prev")
            || word_kind == word!("reset")
            || word_kind == word!("end")
            || is_changing_name(word_kind.find_text())
            || word_kind == word!("settype")
            || (word_kind == word!("sscanf") && argument_count > 2)
            || (word_kind == word!("similar_text") && argument_count > 2)
            || ((word_kind == word!("str_replace") || word_kind == word!("str_ireplace"))
                && argument_count > 3)
        {
            return None;
        }
        let is_size_name = word_kind == word!("sizeof");
        if argument_count == 1 && (is_size_name || word_kind == word!("count")) {
            let counted_value = self.read_expression(None)?;
            let counted_compiled = self.finish_value(counted_value)?;
            self.expect_mark(mark!(")"))?;
            return Some(PendingValue::create_pending(
                PendingKind::LastInstruction(
                    CodeInstruction::CountItems {
                        target_slot: 0,
                        source_operand: counted_compiled.value_operand,
                        is_size_name,
                        is_moved: counted_compiled.is_moved(),
                    },
                    create_place(line_number, [counted_compiled.read_line, 0]),
                ),
                line_number,
            ));
        }
        if argument_count == 1
            && let Some(cast_kind) = find_word_number(word_kind).and_then(find_type_cast)
        {
            let cast_source = self.read_expression(None)?;
            let source_compiled = self.finish_value(cast_source)?;
            if self.is_mark_next(mark!(",")) {
                self.skip_token();
            }
            self.expect_mark(mark!(")"))?;
            let mut cast_value = self.create_cast(cast_kind, source_compiled, line_number)?;
            cast_value.is_call_result = cast_kind.is_call();
            return Some(cast_value);
        }
        if argument_count == 1
            && let Some(type_names) = find_word_number(word_kind).and_then(find_type_names)
        {
            let named_value = self.read_expression(None)?;
            let named_compiled = self.finish_value(named_value)?;
            if self.is_mark_next(mark!(",")) {
                self.skip_token();
            }
            self.expect_mark(mark!(")"))?;
            let name_read =
                self.block_compiler
                    .emit_type_name(type_names, named_compiled, line_number);
            return Some(PendingValue::create_pending(
                PendingKind::LastInstruction(
                    name_read.create_instruction(0),
                    create_place(line_number, [0, 0]),
                ),
                line_number,
            ));
        }
        if let Some(function_number) = find_word_number(word_kind)
            && takes_placed_count(function_number, argument_count)
        {
            return self.read_array_call(
                find_named_number(function_number, argument_count),
                argument_count,
                line_number,
            );
        }
        let callee_slot = self.block_compiler.allocate_temporary();
        if word_kind == word!("call_user_func") {
            if argument_count == 0 {
                return None;
            }
            let name_value = self.read_expression(None)?;
            // One of nphp's own functions by its name is the other's, and so
            // is one that may take a reference.
            let written_value = self
                .block_compiler
                .find_constant(name_value.find_written()?);
            let Some(ScriptConstant::TextBytes(name_bytes)) = written_value else {
                return None;
            };
            if is_own_name(&name_bytes)
                || !core::str::from_utf8(&name_bytes).is_ok_and(|name| (self.plain_finder)(name))
            {
                return None;
            }
            let mut name_compiled = self.finish_value(name_value)?;
            if argument_count != 1 {
                name_compiled = self.block_compiler.keep_called_value(name_compiled);
            }
            self.emit_found_name(
                (callee_slot, FindKind::UserCall),
                name_compiled,
                line_number,
            );
            if self.is_mark_next(mark!(",")) {
                self.skip_token();
            }
            return self.read_call_values(callee_slot, argument_count - 1, false, line_number);
        }
        let own_number = find_named_number(find_word_number(word_kind)?, argument_count);
        // A function on numbers is written right before the call, after its
        // values: one step can then do all of it.
        let is_late = is_number_function(own_number, argument_count);
        if !is_late {
            self.emit_copy((ValueOperand::ConstantValue(own_number), 0), callee_slot);
        }
        // PHP looks a name written there up with no call.
        let is_written_check = word_kind == word!("defined")
            && argument_count == 1
            && matches!(
                self.peek_token().token_kind,
                DirectKind::SourceText | DirectKind::OwnedText | DirectKind::IntegerLiteral
            )
            && self.peek_next_token().is_mark(mark!(")"));
        let mut call_value = self.read_call_values(
            callee_slot,
            argument_count,
            reads_values_late(own_number),
            line_number,
        )?;
        // Nor does it call these.
        call_value.is_call_result = !is_written_check
            && !matches!(
                own_number,
                LEAST_PAIR_FUNCTION | GREATEST_PAIR_FUNCTION | WRITE_HEX_FUNCTION
            );
        if is_late {
            self.emit_copy((ValueOperand::ConstantValue(own_number), 0), callee_slot);
        }
        Some(call_value)
    }

    /// Whether `(<minimum>, <maximum>)` comes next, two whole numbers in
    /// their order (see `find_written_range`).
    fn is_written_range(&self) -> bool {
        let [minimum_token, comma_token, maximum_token, close_token] = match self
            .token_items
            .get(self.token_offset + 1..self.token_offset + 5)
        {
            Some(&[first_token, second_token, third_token, fourth_token]) => {
                [first_token, second_token, third_token, fourth_token]
            }
            _ => return false,
        };
        minimum_token.token_kind == DirectKind::IntegerLiteral
            && comma_token.is_mark(mark!(","))
            && maximum_token.token_kind == DirectKind::IntegerLiteral
            && close_token.is_mark(mark!(")"))
            && minimum_token.token_number <= maximum_token.token_number
    }

    /// At the `(` of `rand(<minimum>, <maximum>)`.
    fn read_rand_call(&mut self, line_number: u32) -> Option<PendingValue> {
        if self.count_arguments() != 2 {
            return None;
        }
        let close_index = self.peek_token().find_close_index();
        self.skip_token();
        let minimum_value = self.read_expression(None)?;
        let mut minimum_compiled = self.finish_value(minimum_value)?;
        self.expect_mark(mark!(","))?;
        // A variable is read when it is passed: the other value may
        // change it.
        let is_later_plain = self.token_offset + 1 == close_index
            && self.peek_token().token_kind != DirectKind::NameWord;
        if minimum_compiled.read_line > 0 && !is_later_plain {
            let later_token = self.peek_token();
            if later_token.is_mark(mark!("(")) || self.token_offset + 1 == close_index {
                return None;
            }
            minimum_compiled = self
                .block_compiler
                .copy_read_value(minimum_compiled, minimum_compiled.read_line);
        }
        let maximum_value = self.read_expression(None)?;
        let maximum_compiled = self.finish_value(maximum_value)?;
        self.expect_mark(mark!(")"))?;
        Some(PendingValue::create_called(
            PendingKind::LastInstruction(
                CodeInstruction::RandomInto {
                    target_slot: 0,
                    minimum_operand: minimum_compiled.value_operand,
                    maximum_operand: maximum_compiled.value_operand,
                },
                create_place(
                    line_number,
                    [minimum_compiled.read_line, maximum_compiled.read_line],
                ),
            ),
            line_number,
        ))
    }

    /// What `isset` or `empty` looks at: `$name` or `$name[<key>]`. Gives
    /// its slot, whether it is a variable, and its line.
    fn read_checked_slot(&mut self) -> Option<(u32, bool, u32)> {
        let variable_token = self.peek_token();
        if variable_token.token_kind != DirectKind::VariableSlot {
            return None;
        }
        self.skip_token();
        let variable_slot = variable_token.token_number as u32;
        if !self.is_mark_next(mark!("[")) {
            return Some((variable_slot, true, variable_token.line_number));
        }
        self.skip_token();
        let key_value = self.read_expression(None)?;
        let line_number = self.find_value_end_line();
        self.expect_mark(mark!("]"))?;
        let key_compiled = self.finish_value(key_value)?;
        let checked_slot = self.block_compiler.allocate_temporary();
        self.block_compiler.emit_offset_read(
            CompiledValue {
                value_operand: ValueOperand::SlotValue(variable_slot),
                read_line: 0,
            },
            &[Some(key_compiled)],
            (OffsetReadKind::PresentTest, line_number),
            checked_slot,
        );
        Some((checked_slot, false, line_number))
    }

    /// At the `(` of `isset(...)`.
    fn read_isset(&mut self) -> Option<PendingValue> {
        self.skip_token();
        let mut missing_jumps = JumpList::default();
        let mut expression_line = 0;
        loop {
            let (checked_slot, _, line_number) = self.read_checked_slot()?;
            expression_line = expression_line.max(line_number);
            missing_jumps.add_jump(self.emit_present_jump(checked_slot, false));
            if self.is_mark_next(mark!(",")) {
                self.skip_token();
                if !self.is_mark_next(mark!(")")) {
                    continue;
                }
            }
            self.expect_mark(mark!(")"))?;
            return Some(PendingValue::create_pending(
                PendingKind::CheckValue {
                    found_answer: false,
                    found_jumps: missing_jumps,
                },
                expression_line,
            ));
        }
    }

    /// At the `(` of `empty(...)`.
    fn read_empty(&mut self) -> Option<PendingValue> {
        self.skip_token();
        let (checked_slot, is_variable, line_number) = self.read_checked_slot()?;
        self.expect_mark(mark!(")"))?;
        let mut empty_jumps = JumpList::default();
        if is_variable && !self.block_compiler.surely_set_slots.contains(&checked_slot) {
            empty_jumps.add_jump(self.emit_present_jump(checked_slot, false));
        }
        empty_jumps.add_jump(self.block_compiler.emit_instruction(
            CodeInstruction::JumpIfValue {
                condition_operand: ValueOperand::SlotValue(checked_slot),
                jump_when: false,
                target_index: 0,
            },
            create_place(line_number, [0, 0]),
        ));
        Some(PendingValue::create_pending(
            PendingKind::CheckValue {
                found_answer: true,
                found_jumps: empty_jumps,
            },
            line_number,
        ))
    }

    /// A string with variables in it, as
    /// [`BlockCompiler::compile_join_parts`] joins its parts.
    fn read_template(&mut self) -> Option<PendingValue> {
        let mut text_line = self.peek_token().line_number;
        self.skip_token();
        let mut joined_slot = None;
        let mut waiting_items = [CompiledValue {
            value_operand: ValueOperand::ConstantValue(0),
            read_line: 0,
        }; JOINED_PART_COUNT];
        let mut waiting_count = 0;
        let mut waiting_line: Option<u32> = None;
        loop {
            let part_token = self.peek_token();
            self.skip_token();
            let part_line = part_token.line_number;
            let variable_token = match part_token.token_kind {
                DirectKind::TemplateEnd => break,
                DirectKind::SourceText | DirectKind::OwnedText => None,
                DirectKind::VariableSlot => Some(part_token),
                // `{$name}`; what else it may have in it is rare.
                _ if part_token.is_mark(mark!("{")) => {
                    let variable_token = self.peek_token();
                    self.skip_token();
                    if variable_token.token_kind != DirectKind::VariableSlot {
                        return None;
                    }
                    self.expect_mark(mark!("}"))?;
                    Some(variable_token)
                }
                _ => return None,
            };
            if variable_token.is_some() {
                text_line = self.find_last_line().max(part_line);
            }
            let must_join = variable_token.is_some()
                && waiting_line.is_some_and(|line_number| line_number != text_line);
            if must_join || waiting_count == JOINED_PART_COUNT {
                let next_slot =
                    joined_slot.unwrap_or_else(|| self.block_compiler.allocate_temporary());
                self.block_compiler.emit_joined_parts(
                    joined_slot,
                    &waiting_items[..waiting_count],
                    waiting_line,
                    next_slot,
                );
                joined_slot = Some(next_slot);
                waiting_count = 0;
                waiting_line = None;
            }
            waiting_items[waiting_count] = match variable_token {
                Some(variable_token) => {
                    waiting_line = Some(text_line);
                    CompiledValue {
                        value_operand: ValueOperand::SlotValue(variable_token.token_number as u32),
                        read_line: variable_token.line_number,
                    }
                }
                None => CompiledValue {
                    value_operand: self.add_text_token(part_token),
                    read_line: 0,
                },
            };
            waiting_count += 1;
        }
        let (join_instruction, join_place) = self.block_compiler.create_joined_parts(
            joined_slot,
            &waiting_items[..waiting_count],
            waiting_line,
            false,
        );
        Some(PendingValue::create_pending(
            PendingKind::LastInstruction(join_instruction, join_place),
            text_line,
        ))
    }

    /// At the `(` of `match (<subject>) { ... }`: the arms' values are
    /// compared first, then comes what each arm gives.
    fn read_match(&mut self, wanted_slot: Option<u32>) -> Option<PendingValue> {
        self.enter_nesting()?;
        self.skip_token();
        let subject_value = self.read_expression(None)?;
        self.expect_mark(mark!(")"))?;
        let subject_line = self.find_value_end_line();
        let mut subject_compiled = self.finish_value(subject_value)?;
        let open_token = self.peek_token();
        if !open_token.is_mark(mark!("{")) {
            return None;
        }
        let close_offset = open_token.find_close_index();
        let target_slot =
            self.find_wanted_slot(wanted_slot.filter(|_| self.ends_whole_at(close_offset + 1)));
        self.skip_token();
        let (is_read_once, has_conditions) = self.find_match_reads(close_offset);
        if is_read_once
            && has_conditions
            && subject_compiled.read_line > 0
            && let ValueOperand::SlotValue(subject_slot) = subject_compiled.value_operand
            && !self.block_compiler.surely_set_slots.contains(&subject_slot)
        {
            subject_compiled = self
                .block_compiler
                .copy_read_value(subject_compiled, subject_compiled.read_line);
        }
        let mut branch_start = self.block_compiler.enter_branch();
        let mut arm_places: Vec<CasePlace> = Vec::with_capacity(8);
        let mut stop_line = subject_line;
        while self.token_offset < close_offset {
            let is_default = self.peek_token().word_kind == word!("default");
            let mut case_jumps = JumpList::default();
            if is_default {
                if arm_places.iter().any(|arm_place| arm_place.is_default) {
                    return None;
                }
                self.skip_token();
                if self.is_mark_next(mark!(",")) {
                    self.skip_token();
                }
            } else {
                loop {
                    case_jumps.add_list(self.read_case_value(
                        ComparisonOperator::IsIdentical,
                        (subject_compiled, subject_line),
                    )?);
                    if !is_read_once {
                        stop_line = self.find_value_end_line();
                    }
                    if !self.is_mark_next(mark!(",")) {
                        break;
                    }
                    self.skip_token();
                    if self.is_mark_next(mark!("=>")) {
                        break;
                    }
                }
            }
            self.expect_mark(mark!("=>"))?;
            arm_places.push(CasePlace {
                body_offset: self.token_offset,
                case_jumps,
                is_default,
            });
            self.skip_arm_value(close_offset);
        }
        self.block_compiler.leave_branch(&mut branch_start);
        match arm_places.iter_mut().find(|arm_place| arm_place.is_default) {
            Some(default_place) => {
                let default_jump = self.block_compiler.emit_jump();
                default_place.case_jumps.add_jump(default_jump);
            }
            None => {
                self.block_compiler.emit_instruction(
                    CodeInstruction::StopUnmatched {
                        subject_operand: subject_compiled.value_operand,
                    },
                    create_place(stop_line, [0, 0]),
                );
            }
        }
        let mut end_jumps = JumpList::default();
        let mut end_line = subject_line;
        let arm_count = arm_places.len();
        // With one arm, a jump on what it compares needs no value of it:
        // the other reader's, as it is rare.
        if arm_count < 2 {
            return None;
        }
        for (arm_index, arm_place) in arm_places.into_iter().enumerate() {
            self.land_here(arm_place.case_jumps);
            self.token_offset = arm_place.body_offset;
            let arm_value = self.read_expression(Some(target_slot))?;
            end_line = self.find_value_end_line();
            if self.token_offset != close_offset && !self.is_mark_next(mark!(",")) {
                return None;
            }
            self.finish_into(arm_value, target_slot)?;
            self.block_compiler.leave_branch(&mut branch_start);
            if arm_index + 1 < arm_count {
                end_jumps.add_jump(self.block_compiler.emit_jump());
            }
        }
        self.land_here(end_jumps);
        self.token_offset = close_offset + 1;
        self.last_match = (close_offset, end_line);
        self.nesting_depth -= 1;
        Some(PendingValue::create_pending(
            PendingKind::PlacedValue(target_slot),
            subject_line,
        ))
    }

    /// Moves past an arm's value, and the `,` after it.
    fn skip_arm_value(&mut self, close_offset: usize) {
        while self.token_offset < close_offset {
            let direct_token = self.peek_token();
            if let Some(mark!("(") | mark!("[") | mark!("{")) = direct_token.find_mark() {
                self.token_offset = direct_token.find_close_index();
            }
            self.skip_token();
            if direct_token.is_mark(mark!(",")) {
                return;
            }
        }
    }

    /// Whether PHP reads the subject of a `match` once (it does with only
    /// whole numbers and strings to look for, and more than one), and
    /// whether there is any value to look for.
    fn find_match_reads(&self, close_offset: usize) -> (bool, bool) {
        let mut condition_count = 0;
        let mut is_all_written = true;
        let mut token_index = self.token_offset;
        while token_index < close_offset {
            // The arm's values, up to `=>`.
            while token_index < close_offset {
                let direct_token = self.token_items[token_index];
                match direct_token.token_kind {
                    DirectKind::IntegerLiteral | DirectKind::SourceText | DirectKind::OwnedText => {
                        condition_count += 1
                    }
                    _ if direct_token.is_mark(mark!("=>")) => break,
                    _ if direct_token.is_mark(mark!(","))
                        || direct_token.word_kind == word!("default") => {}
                    _ => {
                        is_all_written = false;
                        condition_count += 1;
                    }
                }
                token_index += 1;
            }
            // What it gives.
            while token_index < close_offset {
                let direct_token = self.token_items[token_index];
                if let Some(mark!("(") | mark!("[") | mark!("{")) = direct_token.find_mark() {
                    token_index = direct_token.find_close_index();
                }
                token_index += 1;
                if direct_token.is_mark(mark!(",")) {
                    break;
                }
            }
        }
        (condition_count != 1 && is_all_written, condition_count > 0)
    }
}

/// The number of one of nphp's own functions, by its word.
fn find_word_number(word_kind: WordKind) -> Option<i64> {
    find_own_number(word_kind.find_text())
}

/// Whether one of nphp's own functions has this name, in any case.
fn is_own_name(name_bytes: &[u8]) -> bool {
    OWN_FUNCTION_ITEMS
        .iter()
        .any(|(own_name, _)| own_name.as_bytes().eq_ignore_ascii_case(name_bytes))
}

#[cfg(test)]
mod direct_reader_tests {
    use super::super::compile_bytecode;
    use super::read_direct_program;
    use crate::scope_names::ScopeNames;
    use crate::script_program::ScriptProgram;
    use crate::script_reader::read_included_code;
    use alloc::rc::Rc;
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};

    /// A program's instructions as text, with its temporary values
    /// numbered in the order they come.
    fn describe_bytecode(bytecode_program: &super::BytecodeProgram) -> String {
        let code_block = &bytecode_program.block_items[0];
        let variable_count = bytecode_program.frame_items[0].variable_count;
        let mut slot_map: BTreeMap<u32, usize> = BTreeMap::new();
        let mut block_text = String::new();
        for (code_instruction, instruction_place) in code_block
            .instruction_items
            .iter()
            .zip(&code_block.place_items)
        {
            let instruction_text = format!("{code_instruction:?}")
                .replace("argument_slot: ", "SlotValue(")
                .replace("PartOperand(", "SlotValue(")
                .replace("_slot: ", "SlotValue(");
            let has_no_values = instruction_text.contains("argument_count: 0");
            let mut text_parts = instruction_text.split("SlotValue(");
            block_text += text_parts.next().expect("the first part");
            for text_part in text_parts {
                let digits_length = text_part
                    .find(|text_character: char| !text_character.is_ascii_digit())
                    .unwrap_or(text_part.len());
                let slot_index: u32 = text_part[..digits_length].parse().expect("a slot");
                let after_text = &text_part[digits_length..];
                if has_no_values && after_text.starts_with(", argument_count") {
                    block_text += " no values";
                } else if slot_index < variable_count || slot_index >= 1 << 31 {
                    block_text += &format!(" slot {slot_index}");
                } else {
                    let next_number = slot_map.len();
                    let slot_number = slot_map.entry(slot_index).or_insert(next_number);
                    block_text += &format!(" temporary {slot_number}");
                }
                block_text += after_text;
            }
            block_text += &format!(
                " at {} {:?}\n",
                instruction_place.instruction_line, instruction_place.operand_lines
            );
        }
        block_text
    }

    /// Whether other code declared a function, which gives and takes values:
    /// some names, for both answers.
    fn is_plain_name(function_name: &str) -> bool {
        !function_name.len().is_multiple_of(5)
    }

    /// Reads the code both ways, which must give the same; gives whether
    /// the direct one knows it.
    fn check_code(source_bytes: &[u8], code_name: &str) -> bool {
        let mut outer_names = ScopeNames::default();
        for variable_name in ["given", "left", "a", "unused", "text"] {
            outer_names.add_name(variable_name);
        }
        let outer_names = Rc::new(outer_names);
        let code_places = (code_name, "/real/folder/code.php");
        let Some((mut direct_program, direct_bytecode)) = read_direct_program(
            source_bytes,
            false,
            code_name,
            code_places,
            &outer_names,
            &mut is_plain_name,
        ) else {
            return false;
        };
        // Code that starts with `<?php ` reads the same from inside the
        // tags, as `eval` reads its code (improvement 15.1, #202).
        if let Some(code_bytes) = source_bytes.strip_prefix(b"<?php ") {
            let (inside_program, inside_bytecode) = read_direct_program(
                code_bytes,
                true,
                code_name,
                code_places,
                &outer_names,
                &mut is_plain_name,
            )
            .unwrap_or_else(|| panic!("{code_name}: not read from inside the tags"));
            assert_eq!(inside_program, direct_program, "{code_name}");
            assert_eq!(
                describe_bytecode(&inside_bytecode),
                describe_bytecode(&direct_bytecode),
                "{code_name}"
            );
        }
        let mut whole_program: ScriptProgram = read_included_code(
            source_bytes,
            code_name,
            code_places,
            (&outer_names, false),
            &mut is_plain_name,
        )
        .unwrap_or_else(|script_error| panic!("{code_name}: {script_error}"));
        let whole_bytecode = compile_bytecode(&mut whole_program);
        // Their order says nothing: no instruction has their numbers.
        for script_program in [&mut direct_program, &mut whole_program] {
            script_program
                .function_items
                .sort_by(|left_function, right_function| {
                    left_function
                        .function_name
                        .cmp(&right_function.function_name)
                });
        }
        assert_eq!(direct_program, whole_program, "{code_name}");
        assert_eq!(
            describe_bytecode(&direct_bytecode),
            describe_bytecode(&whole_bytecode),
            "{code_name}"
        );
        let (direct_frame, whole_frame) = (
            direct_bytecode.frame_items[0],
            whole_bytecode.frame_items[0],
        );
        assert!(
            direct_frame.slot_count <= whole_frame.slot_count,
            "{code_name}"
        );
        assert_eq!(direct_frame.variable_count, whole_frame.variable_count);
        assert_eq!(
            direct_frame.name_store_slot,
            Some(direct_frame.slot_count - 1)
        );
        assert_eq!(
            format!("{:?}", direct_bytecode.constant_items),
            format!("{:?}", whole_bytecode.constant_items),
            "{code_name}"
        );
        assert_eq!(direct_bytecode.text_items, whole_bytecode.text_items);
        assert_eq!(
            direct_bytecode.place_path_items,
            whole_bytecode.place_path_items
        );
        assert_eq!(
            direct_bytecode.constant_site_count,
            whole_bytecode.constant_site_count
        );
        assert_eq!(
            direct_bytecode.function_start_items,
            whole_bytecode.function_start_items
        );
        assert_eq!(
            direct_bytecode.function_block_items,
            whole_bytecode.function_block_items
        );
        assert_eq!(
            direct_bytecode.may_limit_time,
            whole_bytecode.may_limit_time
        );
        true
    }

    fn list_php_files(folder_path: &Path, file_items: &mut Vec<PathBuf>) {
        let Ok(folder_entries) = std::fs::read_dir(folder_path) else {
            return;
        };
        for folder_entry in folder_entries.flatten() {
            let entry_path = folder_entry.path();
            if entry_path.is_dir() {
                list_php_files(&entry_path, file_items);
            } else if entry_path.extension().is_some_and(|file_extension| {
                ["php", "phpt", "inc"]
                    .iter()
                    .any(|known_extension| file_extension == *known_extension)
            }) {
                file_items.push(entry_path);
            }
        }
    }

    /// Every PHP file of the repository, and of `NPHP_DIRECT_FOLDER`.
    #[test]
    fn reads_files_as_the_other_reader() {
        let crate_folder = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut file_items = Vec::new();
        for folder_name in ["tests", "../../comparison"] {
            list_php_files(&crate_folder.join(folder_name), &mut file_items);
        }
        if let Ok(other_folder) = std::env::var("NPHP_DIRECT_FOLDER") {
            list_php_files(Path::new(&other_folder), &mut file_items);
        }
        let mut direct_count = 0;
        for file_path in &file_items {
            let source_bytes = std::fs::read(file_path).expect("a file to read");
            direct_count +=
                usize::from(check_code(&source_bytes, &file_path.display().to_string()));
        }
        println!("{direct_count} of {} files", file_items.len());
        assert!(direct_count > 0);
    }

    /// Words and marks of code, put together at random.
    struct CodeWriter {
        random_state: u64,
        code_text: String,
        loop_kinds: Vec<bool>,
    }

    impl CodeWriter {
        fn pick_number(&mut self, number_count: u64) -> u64 {
            self.random_state ^= self.random_state << 13;
            self.random_state ^= self.random_state >> 7;
            self.random_state ^= self.random_state << 17;
            (self.random_state >> 16) % number_count
        }

        fn pick_text<'text>(&mut self, text_items: &[&'text str]) -> &'text str {
            text_items[self.pick_number(text_items.len() as u64) as usize]
        }

        /// Adds words, with an end of a line before some.
        fn add_words(&mut self, word_text: &str) {
            let blank_number = self.pick_number(12);
            self.code_text += match blank_number {
                0 => "\n",
                1 => " /* a\n comment */ ",
                2 => " // one\n",
                _ => " ",
            };
            self.code_text += word_text;
        }

        fn add_list(&mut self, most_count: u64, mut add_item: impl FnMut(&mut CodeWriter)) {
            for item_index in 0..1 + self.pick_number(most_count) {
                if item_index > 0 {
                    self.add_words(",");
                }
                add_item(self);
            }
        }

        fn add_variable(&mut self) {
            let variable_text = self.pick_text(&["$a", "$b", "$text", "$given", "$new_one"]);
            self.add_words(variable_text);
        }

        fn add_literal(&mut self) {
            let literal_text = self.pick_text(&[
                "0",
                "1",
                "7",
                "0xFF",
                "2.5",
                "1.0",
                "''",
                "'x'",
                "'it\\'s'",
                "\"two\\n\"",
                "\"b\"",
                "'12ab'",
                "true",
                "FALSE",
                "null",
                "PHP_EOL",
                "E_ALL",
                "MINE",
                "PHP_INT_MAX",
                "__LINE__",
                "__FILE__",
                "__DIR__",
                "017",
                "1e3",
                "NAN",
                "INF",
                "'two\nlines'",
            ]);
            self.add_words(literal_text);
        }

        fn add_value(&mut self, value_depth: u32) {
            let choice_count = if value_depth == 0 { 8 } else { 34 };
            match self.pick_number(choice_count) {
                0..=4 => self.add_variable(),
                5..=7 => self.add_literal(),
                8..=13 => {
                    self.add_value(value_depth - 1);
                    let operator_text = self.pick_text(&[
                        "+", "-", "*", "/", "%", "**", ".", "&", "|", "^", "<<", ">>", "<=>", "<",
                        ">", "<=", ">=", "==", "!=", "<>", "===", "!==",
                    ]);
                    self.add_words(operator_text);
                    self.add_value(value_depth - 1);
                }
                14..=16 => {
                    self.add_value(value_depth - 1);
                    let operator_text = self.pick_text(&["&&", "||", "&&", "||", "and", "xor"]);
                    self.add_words(operator_text);
                    self.add_value(value_depth - 1);
                }
                17 | 18 => {
                    self.add_words("(");
                    self.add_value(value_depth - 1);
                    self.add_words(")");
                }
                19 | 20 => {
                    let sign_text = self.pick_text(&[
                        "!", "!", "-", "+", "~", "@", "(int)", "(string)", "(float)", "(bool)",
                        "print", "include",
                    ]);
                    self.add_words(sign_text);
                    self.add_value(value_depth - 1);
                }
                21 => {
                    self.add_value(value_depth - 1);
                    self.add_words("?");
                    if self.pick_number(3) > 0 {
                        self.add_value(value_depth - 1);
                    }
                    self.add_words(":");
                    self.add_value(value_depth - 1);
                }
                22 | 23 => {
                    if self.pick_number(3) == 0 {
                        self.add_words("$$b");
                    } else {
                        self.add_place();
                    }
                    self.add_words("??");
                    self.add_value(value_depth - 1);
                }
                24 | 25 => {
                    let call_text = self.pick_text(&[
                        "find_it(",
                        "other(",
                        "$a(",
                        "call_user_func(",
                        "strlen(",
                        "define(",
                        "ini_get(",
                        "is_callable(",
                        "rand(1,",
                        "rand($a,",
                        "func_num_args(",
                        "exit(",
                    ]);
                    self.add_words(call_text);
                    if self.pick_number(5) > 0 {
                        self.add_list(3, |code_writer| code_writer.add_value(value_depth - 1));
                    }
                    if self.pick_number(8) == 0 {
                        self.add_words(",");
                    }
                    self.add_words(")");
                }
                26 => {
                    let check_text = self.pick_text(&["isset(", "empty("]);
                    self.add_words(check_text);
                    let most_count = if check_text == "isset(" { 3 } else { 1 };
                    self.add_list(most_count, CodeWriter::add_place);
                    self.add_words(")");
                }
                27 => self.add_place(),
                28 => {
                    let step_text =
                        self.pick_text(&["$a++", "$b--", "++$a", "--$b", "$$a", "$a[0]--"]);
                    self.add_words(step_text);
                }
                29 => {
                    let template_text = self.pick_text(&[
                        "\"a $a b\"",
                        "\"$a\"",
                        "\"{$a}$b\"",
                        "\"$a[0]\"",
                        "\"$a\n$b x\\t\"",
                        "\"{$a}\n{$b}c{$a}d{$b}e{$a}f{$b}g{$text}\"",
                        "\"{$a[0]}\"",
                        "\"a\\x41 $a\"",
                        "\"\\$a {\"",
                        "\"$ x {a}\"",
                    ]);
                    self.add_words(template_text);
                }
                30 | 31 => {
                    self.add_variable();
                    let assign_text = self.pick_text(&["=", "=", "+=", "??="]);
                    self.add_words(assign_text);
                    self.add_value(value_depth - 1);
                }
                _ => self.add_match(value_depth - 1),
            }
        }

        /// A variable, or an offset of one.
        fn add_place(&mut self) {
            self.add_variable();
            for _ in 0..self.pick_number(7) / 4 {
                self.add_words("[");
                let key_depth = u32::from(self.pick_first());
                self.add_value(key_depth);
                self.add_words("]");
            }
        }

        fn pick_first(&mut self) -> bool {
            self.pick_number(2) == 0
        }

        fn add_match(&mut self, value_depth: u32) {
            self.add_words("match (");
            if self.pick_number(4) == 0 {
                self.add_words("true");
            } else {
                self.add_value(value_depth);
            }
            self.add_words(") {");
            for _ in 0..self.pick_number(4) {
                let is_written = self.pick_first();
                self.add_list(2, |code_writer| match is_written {
                    true => code_writer.add_literal(),
                    false => code_writer.add_value(value_depth),
                });
                self.add_words("=>");
                self.add_value(value_depth);
                self.add_words(",");
            }
            if self.pick_number(4) > 0 {
                self.add_words("default =>");
                self.add_value(value_depth);
            }
            self.add_words("}");
        }

        fn add_effect(&mut self) {
            match self.pick_number(12) {
                0..=4 => {
                    self.add_variable();
                    let assign_text = self.pick_text(&["=", "=", "=", "+=", ".=", "??=", "**="]);
                    self.add_words(assign_text);
                    self.add_value(3);
                }
                5..=7 => {
                    let step_text =
                        self.pick_text(&["$a++", "--$b", "$i++", "$$a = 5", "$$a = $b"]);
                    self.add_words(step_text);
                }
                _ => self.add_value(3),
            }
        }

        fn add_body(&mut self, statement_depth: u32, loop_kind: Option<bool>) {
            self.loop_kinds.extend(loop_kind);
            if self.pick_number(4) == 0 {
                self.add_statement(statement_depth);
            } else {
                self.add_words("{");
                for _ in 0..self.pick_number(4) {
                    self.add_statement(statement_depth);
                }
                self.add_words("}");
            }
            if loop_kind.is_some() {
                self.loop_kinds.pop();
            }
        }

        /// What ends a statement: mostly `;`.
        fn add_end(&mut self) {
            if self.pick_number(8) > 0 {
                self.add_words(";");
                return;
            }
            let end_text = self.pick_text(&[
                " ?>\n<b>text</b>\n<?php ",
                "?> one <?php\n",
                "?>\r\n\r\n<?php\r\n",
                "; # words ?><?= $a ?>\n\n<?php\n",
                " // words ?>\n<?= 1, 'two' ?>,<?php\t",
                " ?>\n<?php\n",
            ]);
            self.code_text.push_str(end_text);
        }

        fn add_statement(&mut self, statement_depth: u32) {
            let choice_count = if statement_depth == 0 { 14 } else { 24 };
            match self.pick_number(choice_count) {
                0..=7 => {
                    self.add_effect();
                    self.add_end();
                }
                8 | 9 => {
                    self.add_words("echo");
                    self.add_list(2, |code_writer| code_writer.add_value(2));
                    self.add_end();
                }
                10 => {
                    self.add_words("return");
                    if self.pick_first() {
                        self.add_value(2);
                    }
                    self.add_end();
                }
                11 => {
                    let unset_text = self.pick_text(&["unset($a);", "unset($b, $text,);", ";"]);
                    self.add_words(unset_text);
                }
                12 | 13 if !self.loop_kinds.is_empty() => {
                    let jump_text =
                        self.pick_text(&["break;", "continue;", "break 2;", "continue 2;"]);
                    self.add_words(jump_text);
                }
                12 | 13 => self.add_words("find_it($a);"),
                14..=16 => {
                    self.add_words("if (");
                    self.add_value(3);
                    self.add_words(")");
                    self.add_body(statement_depth - 1, None);
                    while self.pick_number(3) == 0 {
                        let word_text = self.pick_text(&["elseif (", "else if ("]);
                        self.add_words(word_text);
                        self.add_value(2);
                        self.add_words(")");
                        self.add_body(statement_depth - 1, None);
                    }
                    if self.pick_first() {
                        self.add_words("else");
                        self.add_body(statement_depth - 1, None);
                    }
                }
                17 | 18 => {
                    self.add_words("while (");
                    self.add_value(2);
                    self.add_words(")");
                    self.add_body(statement_depth - 1, Some(false));
                }
                19 => {
                    self.add_words("do");
                    self.add_body(statement_depth - 1, Some(false));
                    self.add_words("while (");
                    self.add_value(2);
                    self.add_words(");");
                }
                20 | 21 => {
                    self.add_words("for (");
                    for end_text in [";", ";", ")"] {
                        if self.pick_number(5) > 0 {
                            match end_text {
                                ";" if self.pick_first() => self.add_words("$i < 5"),
                                ")" if self.pick_first() => self.add_words("$i++"),
                                _ => self.add_list(1, CodeWriter::add_effect),
                            }
                        }
                        self.add_words(end_text);
                    }
                    self.add_body(statement_depth - 1, Some(false));
                }
                _ => {
                    self.add_words("switch (");
                    self.add_value(1);
                    self.add_words(") {");
                    self.loop_kinds.push(true);
                    for _ in 0..self.pick_number(4) {
                        if self.pick_number(4) == 0 {
                            self.add_words("default");
                        } else {
                            self.add_words("case");
                            self.add_value(1);
                        }
                        self.add_words(":");
                        for _ in 0..self.pick_number(3) {
                            self.add_statement(statement_depth - 1);
                        }
                    }
                    self.loop_kinds.pop();
                    self.add_words("}");
                }
            }
        }
    }

    /// Code put together at random, and the same with a part of it taken
    /// out or written twice: what the other reader refuses is never
    /// accepted, and what both take gives the same.
    #[test]
    fn reads_random_code_as_the_other_reader() {
        let count_cases = std::env::var("NPHP_RANDOM_CASES").map_or(4_000, |case_count| {
            case_count.parse::<u64>().expect("a number of cases")
        });
        let first_seed = std::env::var("NPHP_RANDOM_SEED")
            .map_or(1, |seed_text| seed_text.parse::<u64>().expect("a seed"));
        let mut direct_count = 0;
        for case_number in 0..count_cases {
            let mut code_writer = CodeWriter {
                random_state: (first_seed * 1_000_003 + case_number)
                    .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                    | 1,
                code_text: "<?php".to_string(),
                loop_kinds: Vec::new(),
            };
            for _ in 0..1 + code_writer.pick_number(3) {
                code_writer.add_statement(2);
            }
            let code_text = code_writer.code_text.clone();
            let is_direct = check_code(code_text.as_bytes(), &code_text);
            direct_count += usize::from(is_direct);
            for _ in 0..3 {
                let text_length = code_text.len() as u64 - 6;
                let part_start = 6 + code_writer.pick_number(text_length) as usize;
                let part_end =
                    (part_start + 1 + code_writer.pick_number(6) as usize).min(code_text.len());
                let mut broken_text = code_text.clone();
                if code_writer.pick_first() {
                    broken_text.replace_range(part_start..part_end, "");
                } else {
                    broken_text.insert_str(part_end, &code_text[part_start..part_end]);
                }
                check_code(broken_text.as_bytes(), &broken_text);
            }
        }
        println!("{direct_count} of {count_cases} programs");
        assert!(direct_count as u64 > count_cases / 10);
    }
}
