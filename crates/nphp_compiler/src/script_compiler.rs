//! Compiling a syntax tree to bytecode.
//!
//! The compiler walks the tree once and emits instructions as it goes.
//! Expressions compile to an [`Operand`] that holds their value; jumps
//! whose targets aren't known yet are patched when the target is reached.
//!
//! Anything this compiler doesn't handle yet stops with
//! [`CompileError::Unsupported`], so `nphp run` can say "not supported
//! yet" instead of running it wrongly.

mod class_compiler;
mod closure_compiler;
mod exception_compiler;
mod goto_compiler;
mod type_compiler;

use std::cell::RefCell;
use std::collections::HashMap;

use nphp_syntax::syntax_tree::IncludeKind as SyntaxIncludeKind;
use nphp_syntax::syntax_tree::{
    ArgItemList, ArgNode, ArrayItem, AttributeNode, BinaryOp, ByteString, CastKind, ExprKind,
    ExprNode, FunctionDecl, IdentNode, IncDecOp, MagicConst, MatchArm, NameKind, NameNode,
    ParamNode, SourceFile, StaticVar, StmtKind, StmtNode, StringPart, UnaryOp, UseItem, UseKind,
};
use nphp_syntax::{LineIndex, SourceSpan};

use crate::bytecode::{
    AttributeInfo, BinaryOperator, CastTarget, ClassReference, CompileDiagnostic, CompiledFunction,
    CompiledScript, ConstantValue, DeprecationNote, DimensionKey, ElementPath, FetchMode,
    IncludeKind, Instruction, Operand, ParameterInfo, PathRoot, ReferenceSource, StepKind,
    StoreTarget, TypeDecl, UnaryOperator, ValueSource,
};
use class_compiler::{ClassContext, has_nullsafe_link};

/// Why a file couldn't be compiled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompileError {
    /// A compile-time error PHP reports as "Fatal error", such as
    /// `'break' not in the 'loop' or 'switch' context`.
    Fatal {
        error_message: String,
        line_number: u32,
    },
    /// Valid PHP that nphp can't compile yet.
    Unsupported {
        feature_name: String,
        line_number: u32,
    },
}

/// Compiles a parsed file. `source_code` is the file's text, for line
/// numbers; `script_path` is its full path, for `__FILE__` and `__DIR__`.
pub fn compile_script(
    source_file: &SourceFile,
    source_code: &[u8],
    script_path: &str,
) -> Result<CompiledScript, CompileError> {
    compile_source(source_file, source_code, script_path, false)
}

/// Compiles an extension's stub: the declarations of built-in functions
/// and classes, which may use names PHP code can't declare (`assert`).
pub fn compile_extension_stub(
    source_file: &SourceFile,
    source_code: &[u8],
    script_path: &str,
) -> Result<CompiledScript, CompileError> {
    compile_source(source_file, source_code, script_path, true)
}

fn compile_source(
    source_file: &SourceFile,
    source_code: &[u8],
    script_path: &str,
    is_extension_stub: bool,
) -> Result<CompiledScript, CompileError> {
    let line_index = LineIndex::new(source_code);
    // `__COMPILER_HALT_OFFSET__`: where the data after `__halt_compiler();`
    // starts, for the code of this file only.
    let halt_offset =
        source_file
            .stmt_items
            .iter()
            .find_map(|stmt_item| match stmt_item.stmt_kind {
                StmtKind::HaltCompiler { data_offset } => Some(data_offset),
                _ => None,
            });
    let script_state = RefCell::new(ScriptState {
        is_extension_stub,
        halt_offset,
        ..ScriptState::default()
    });
    let mut function_compiler = FunctionCompiler::create_compiler(
        &line_index,
        source_code,
        script_path,
        &script_state,
        Box::default(),
    );
    function_compiler.is_main_function = true;
    if !is_extension_stub {
        // The request's variables come first in the global scope, as in
        // PHP (`get_defined_vars()` lists them in this order).
        for request_name in REQUEST_VARIABLE_NAME_ITEMS {
            function_compiler.get_variable_slot(request_name);
        }
        function_compiler.bind_superglobal_items(SourceSpan {
            start_offset: 0,
            end_offset: source_code.len() as u32,
        });
    }
    function_compiler.check_namespace_layout(&source_file.stmt_items)?;
    function_compiler.read_strict_types(&source_file.stmt_items)?;
    // Top-level functions are declared before anything runs, so the
    // script can call them before their declaration. Both passes follow
    // `namespace` and `use` statements in order.
    function_compiler.walk_top_level(&source_file.stmt_items, true)?;
    function_compiler.script_state.borrow_mut().name_context = NameContext::default();
    function_compiler.walk_top_level(&source_file.stmt_items, false)?;
    function_compiler.resolve_goto_items()?;
    // A file's top level returns 1 when it doesn't return a value (what
    // `include` gives back).
    let return_operand = function_compiler.add_constant(ConstantValue::Int(1));
    function_compiler.emit_instruction(Instruction::Return {
        value_operand: Some(return_operand),
    });
    let mut main_function = function_compiler.compiled_function;
    let mut script_state = script_state.into_inner();
    // `declare(strict_types=1)` applies to the whole file.
    main_function.is_strict = script_state.is_strict;
    for compiled_function in &mut script_state.function_items {
        compiled_function.is_strict = script_state.is_strict;
    }
    Ok(CompiledScript {
        main_function,
        function_items: script_state.function_items,
        early_function_items: script_state.early_function_items,
        class_items: script_state.class_items,
        early_class_items: script_state.early_class_items,
        compile_diagnostic_items: script_state.compile_diagnostic_items,
    })
}

/// What the compilers of a file's functions share.
#[derive(Default)]
struct ScriptState {
    function_items: Vec<CompiledFunction>,
    /// Where the data after the file's `__halt_compiler();` starts.
    halt_offset: Option<u32>,
    early_function_items: Vec<u32>,
    /// Lowercase name to declaration line, for "Cannot redeclare".
    early_function_map: HashMap<Vec<u8>, u32>,
    class_items: Vec<crate::bytecode::CompiledClass>,
    early_class_items: Vec<u32>,
    compile_diagnostic_items: Vec<CompileDiagnostic>,
    /// Compiling an extension's stub (see [`compile_extension_stub`]).
    is_extension_stub: bool,
    /// The namespace and imports in effect where the compiler is now.
    name_context: NameContext,
    /// True during the first walk over the file (functions only), so
    /// warnings from `use` statements are reported once.
    is_function_pass: bool,
    /// Set while a property's hooks are compiled when one of them uses
    /// `$this->name` (the property then has storage).
    is_backing_used: bool,
    /// The file has `declare(strict_types=1)`.
    is_strict: bool,
    /// Where the file's valid `strict_types` declarations start.
    strict_declare_offset_set: std::collections::HashSet<u32>,
}

/// The namespace and `use` imports in effect at a point in a file.
#[derive(Default, Clone)]
struct NameContext {
    /// The namespace, without leading or trailing `\` (empty: global).
    namespace_name: Vec<u8>,
    /// `use A\B;` and `use A\B as C;`: lowercase alias to full name.
    class_import_map: HashMap<Vec<u8>, Vec<u8>>,
    /// `use function A\f;`: lowercase alias to full name.
    function_import_map: HashMap<Vec<u8>, Vec<u8>>,
    /// `use const A\X;`: alias (case-sensitive) to full name.
    constant_import_map: HashMap<Vec<u8>, Vec<u8>>,
    /// Functions (lowercase full names) and constants (full names)
    /// declared so far in this namespace block, for "the name is already
    /// in use" checks (php-src's `seen_symbols`).
    seen_function_set: std::collections::HashSet<Vec<u8>>,
    seen_constant_set: std::collections::HashSet<Vec<u8>>,
}

/// A loop or `switch` the compiler is inside, for `break` and `continue`.
struct LoopContext {
    is_switch: bool,
    /// Jumps to the end of the loop, patched when it is reached.
    break_jump_items: Vec<usize>,
    /// Jumps to the loop's "continue" point, patched when it is known.
    continue_jump_items: Vec<usize>,
    /// How many `finally` blocks were open when the loop started (a jump
    /// out of the loop from deeper runs the ones in between).
    finally_depth: usize,
    /// Unique in the function: tells a `goto` whether its label is in
    /// this loop.
    loop_id: u32,
    /// What leaving the loop with `goto` frees: a `foreach` iterator or a
    /// `switch` subject (php-src's `FE_FREE` / `FREE` on the loop stack).
    release_instruction: Option<Instruction>,
}

/// Where a label is (php-src's `zend_label`).
struct LabelTarget {
    instruction_index: u32,
    /// The loop the label is in (innermost), if any.
    loop_id: Option<u32>,
}

/// A `goto` whose label is resolved when the function ends (php-src's
/// `zend_resolve_goto_label` in pass two).
struct PendingGoto {
    label_name: Vec<u8>,
    source_span: SourceSpan,
    /// The placeholder jump.
    jump_index: usize,
    /// The loops the `goto` is in, innermost last.
    loop_id_items: Vec<u32>,
    /// The release instructions emitted before the jump, innermost loop
    /// first: (position of the loop in `loop_id_items`, instruction index).
    release_index_items: Vec<(usize, usize)>,
}

/// A key for de-duplicating constants (floats by their bits).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum ConstantKey {
    Null,
    Bool(bool),
    Int(i64),
    Float(u64),
    String(Box<[u8]>),
}

struct FunctionCompiler<'compile> {
    compiled_function: CompiledFunction,
    line_index: &'compile LineIndex,
    /// The file's text, for checks that look at the exact syntax used.
    source_code: &'compile [u8],
    script_path: &'compile str,
    script_state: &'compile RefCell<ScriptState>,
    /// Names declared with `static` in this function.
    static_name_items: std::collections::HashSet<Vec<u8>>,
    variable_slot_map: HashMap<Box<[u8]>, u32>,
    constant_index_map: HashMap<ConstantKey, u32>,
    loop_context_items: Vec<LoopContext>,
    current_line: u32,
    /// The class this function is a method (or an initializer) of.
    class_context: Option<ClassContext>,
    /// True for a file's top level.
    is_main_function: bool,
    /// Open `?->` chains, innermost last: the chain's result slot, and the
    /// jumps that skip to its end.
    nullsafe_jump_stack: Vec<(u32, Vec<usize>)>,
    /// A closure or an arrow function.
    is_closure: bool,
    /// The `try` statements with a `finally` block whose `try` or `catch`
    /// part is being compiled, innermost last (region indexes).
    open_finally_items: Vec<u32>,
    /// For each `finally` block being compiled: how many loops were open
    /// when it started (`break` can't leave the block).
    finally_loop_depth_items: Vec<usize>,
    /// The next [`LoopContext::loop_id`].
    next_loop_id: u32,
    /// The labels defined so far, by name (case-sensitive).
    label_target_map: HashMap<Vec<u8>, LabelTarget>,
    /// The instruction index of the label defined last.
    last_label_index: Option<u32>,
    pending_goto_items: Vec<PendingGoto>,
    /// Hidden slots bound to a variable named when the code runs (`$$name`,
    /// `$GLOBALS['name']`) for a write being compiled. They are unset when
    /// the write ends, so the variable doesn't stay a reference.
    hidden_slot_items: Vec<u32>,
    /// php-src's `CG(context).has_assigned_to_http_response_header`: the
    /// function wrote `$http_response_header` itself, so reading it is no
    /// longer deprecated.
    has_assigned_response_header: bool,
}

impl<'compile> FunctionCompiler<'compile> {
    fn create_compiler(
        line_index: &'compile LineIndex,
        source_code: &'compile [u8],
        script_path: &'compile str,
        script_state: &'compile RefCell<ScriptState>,
        function_name: Box<[u8]>,
    ) -> Self {
        Self {
            compiled_function: CompiledFunction {
                function_name,
                ..CompiledFunction::default()
            },
            line_index,
            source_code,
            script_path,
            script_state,
            static_name_items: std::collections::HashSet::new(),
            variable_slot_map: HashMap::new(),
            constant_index_map: HashMap::new(),
            loop_context_items: Vec::new(),
            current_line: 1,
            class_context: None,
            is_main_function: false,
            nullsafe_jump_stack: Vec::new(),
            is_closure: false,
            open_finally_items: Vec::new(),
            finally_loop_depth_items: Vec::new(),
            next_loop_id: 0,
            label_target_map: HashMap::new(),
            last_label_index: None,
            pending_goto_items: Vec::new(),
            hidden_slot_items: Vec::new(),
            has_assigned_response_header: false,
        }
    }

    /// PHP 8.5 deprecates reading the `$http_response_header` the
    /// `http://` wrapper sets, at compile time (php-src's
    /// `zend_try_compile_cv()`), unless the function assigned it first.
    fn check_response_header_read(&mut self, variable_name: &[u8]) {
        if variable_name != b"http_response_header" || self.has_assigned_response_header {
            return;
        }
        let line_number = self.current_line;
        self.script_state
            .borrow_mut()
            .compile_diagnostic_items
            .push(CompileDiagnostic {
                is_deprecation: true,
                diagnostic_message: "The predefined locally scoped $http_response_header variable is deprecated, call http_get_last_response_headers() instead".to_string(),
                line_number,
            });
    }

    /// Walks a file's (or a braced namespace's) top-level statements:
    /// functions only (`is_function_pass`) or everything else.
    fn walk_top_level(
        &mut self,
        stmt_item_slice: &[StmtNode],
        is_function_pass: bool,
    ) -> Result<bool, CompileError> {
        self.script_state.borrow_mut().is_function_pass = is_function_pass;
        self.walk_statement_level(stmt_item_slice, is_function_pass, false)
    }

    fn walk_statement_level(
        &mut self,
        stmt_item_slice: &[StmtNode],
        is_function_pass: bool,
        is_inside_namespace: bool,
    ) -> Result<bool, CompileError> {
        for stmt_item in stmt_item_slice {
            match &stmt_item.stmt_kind {
                StmtKind::HaltCompiler { .. } => return Ok(false),
                StmtKind::Namespace {
                    namespace_name,
                    body_items,
                } => {
                    if is_inside_namespace {
                        return Err(self.make_fatal_error(
                            "Namespace declarations cannot be nested".to_string(),
                            stmt_item.source_span,
                        ));
                    }
                    if let Some(name_node) = namespace_name
                        && name_node.name_text.matches_ignoring_case("namespace")
                    {
                        return Err(self.make_fatal_error(
                            format!(
                                "Cannot use '{}' as namespace name",
                                String::from_utf8_lossy(name_node.name_text.get_byte_slice())
                            ),
                            name_node.source_span,
                        ));
                    }
                    let namespace_text = namespace_name
                        .as_ref()
                        .map(|name_node| name_node.name_text.get_byte_slice().to_vec())
                        .unwrap_or_default();
                    self.script_state.borrow_mut().name_context = NameContext {
                        namespace_name: namespace_text,
                        ..NameContext::default()
                    };
                    if let Some(body_items) = body_items {
                        let should_continue =
                            self.walk_statement_level(body_items, is_function_pass, true)?;
                        self.script_state.borrow_mut().name_context = NameContext::default();
                        if !should_continue {
                            return Ok(false);
                        }
                    }
                }
                StmtKind::Use {
                    use_kind,
                    use_items,
                } => self.add_use_imports(*use_kind, use_items, stmt_item.source_span)?,
                StmtKind::Function(function_decl) => {
                    self.record_declared_function(function_decl)?;
                    if is_function_pass {
                        let function_index = self.compile_function_declaration(function_decl)?;
                        self.register_early_function(function_decl, function_index)?;
                    }
                }
                StmtKind::Class(class_decl) => {
                    if !is_function_pass {
                        self.compile_class_statement(class_decl, true)?;
                    }
                }
                StmtKind::Const { const_items, .. } => {
                    for const_item in const_items {
                        self.record_declared_constant(&const_item.const_name)?;
                    }
                    if !is_function_pass {
                        self.compile_statement(stmt_item)?;
                    }
                }
                _ => {
                    if !is_function_pass {
                        self.compile_statement(stmt_item)?;
                    }
                }
            }
        }
        Ok(true)
    }

    /// PHP's rules for where `namespace` may appear, checked in file
    /// order as php-src's `zend_compile_namespace` does.
    fn check_namespace_layout(&self, stmt_item_slice: &[StmtNode]) -> Result<(), CompileError> {
        let mut first_namespace_braced = None;
        let mut has_code_before = false;
        self.check_namespace_level(
            stmt_item_slice,
            false,
            &mut first_namespace_braced,
            &mut has_code_before,
        )
    }

    fn check_namespace_level(
        &self,
        stmt_item_slice: &[StmtNode],
        is_inside_namespace: bool,
        first_namespace_braced: &mut Option<bool>,
        has_code_before: &mut bool,
    ) -> Result<(), CompileError> {
        for stmt_item in stmt_item_slice {
            match &stmt_item.stmt_kind {
                StmtKind::Namespace { body_items, .. } => {
                    let is_braced = body_items.is_some();
                    match *first_namespace_braced {
                        None => {
                            if *has_code_before {
                                return Err(self.make_fatal_error(
                                    "Namespace declaration statement has to be the very first statement or after any declare call in the script".to_string(),
                                    stmt_item.source_span,
                                ));
                            }
                            *first_namespace_braced = Some(is_braced);
                        }
                        Some(first_braced) => {
                            if first_braced != is_braced {
                                return Err(self.make_fatal_error(
                                    "Cannot mix bracketed namespace declarations with unbracketed namespace declarations".to_string(),
                                    stmt_item.source_span,
                                ));
                            }
                            if is_braced && is_inside_namespace {
                                return Err(self.make_fatal_error(
                                    "Namespace declarations cannot be nested".to_string(),
                                    stmt_item.source_span,
                                ));
                            }
                        }
                    }
                    if let Some(body_items) = body_items {
                        self.check_namespace_level(
                            body_items,
                            true,
                            first_namespace_braced,
                            has_code_before,
                        )?;
                    }
                }
                StmtKind::Declare {
                    body_items: None, ..
                }
                | StmtKind::Nop
                | StmtKind::HaltCompiler { .. } => {}
                _ if is_inside_namespace => {}
                _ => {
                    if *first_namespace_braced == Some(true) {
                        return Err(self.make_fatal_error(
                            "No code may exist outside of namespace {}".to_string(),
                            stmt_item.source_span,
                        ));
                    }
                    *has_code_before = true;
                }
            }
        }
        Ok(())
    }

    /// `use A\B;`, `use function A\f;`, `use const A\X;` and group uses,
    /// with php-src's checks (`zend_compile_use`).
    fn add_use_imports(
        &mut self,
        use_kind: UseKind,
        use_items: &[UseItem],
        source_span: SourceSpan,
    ) -> Result<(), CompileError> {
        let line_number = self.find_line_number(source_span);
        for use_item in use_items {
            let item_kind = if use_item.use_kind == UseKind::Normal {
                use_kind
            } else {
                use_item.use_kind
            };
            let full_name = use_item.imported_name.name_text.get_byte_slice();
            let full_name = full_name.strip_prefix(b"\\").unwrap_or(full_name).to_vec();
            let mut script_state = self.script_state.borrow_mut();
            let is_function_pass = script_state.is_function_pass;
            let namespace_name = script_state.name_context.namespace_name.clone();
            let alias_name = match &use_item.alias_name {
                Some(alias_name) => alias_name.name_text.get_byte_slice().to_vec(),
                None => match full_name.iter().rposition(|name_byte| *name_byte == b'\\') {
                    Some(split_index) => full_name[split_index + 1..].to_vec(),
                    None => {
                        if namespace_name.is_empty() && is_function_pass {
                            script_state.compile_diagnostic_items.push(CompileDiagnostic {
                                is_deprecation: false,
                                diagnostic_message: format!(
                                    "The use statement with non-compound name '{}' has no effect",
                                    String::from_utf8_lossy(&full_name)
                                ),
                                line_number,
                            });
                        }
                        full_name.clone()
                    }
                },
            };
            let is_constant = item_kind == UseKind::Const;
            let lookup_name = if is_constant {
                alias_name.clone()
            } else {
                alias_name.to_ascii_lowercase()
            };
            let check_name = if namespace_name.is_empty() {
                lookup_name.clone()
            } else {
                [
                    namespace_name.to_ascii_lowercase().as_slice(),
                    b"\\",
                    lookup_name.as_slice(),
                ]
                .concat()
            };
            const SPECIAL_CLASS_NAME_ITEMS: &[&[u8]] = &[
                b"bool",
                b"false",
                b"float",
                b"int",
                b"null",
                b"parent",
                b"self",
                b"static",
                b"string",
                b"true",
                b"void",
                b"never",
                b"iterable",
                b"object",
                b"mixed",
            ];
            if item_kind == UseKind::Normal
                && SPECIAL_CLASS_NAME_ITEMS.contains(&lookup_name.as_slice())
            {
                return Err(CompileError::Fatal {
                    error_message: format!(
                        "Cannot use {} as {} because '{}' is a special class name",
                        String::from_utf8_lossy(&full_name),
                        String::from_utf8_lossy(&alias_name),
                        String::from_utf8_lossy(&alias_name)
                    ),
                    line_number,
                });
            }
            let name_context = &mut script_state.name_context;
            let is_seen = match item_kind {
                UseKind::Function => name_context.seen_function_set.contains(&check_name),
                UseKind::Const => name_context.seen_constant_set.contains(&check_name),
                UseKind::Normal => false,
            };
            let kind_word = match item_kind {
                UseKind::Normal => "",
                UseKind::Function => " function",
                UseKind::Const => " const",
            };
            let make_in_use_error = || CompileError::Fatal {
                error_message: format!(
                    "Cannot use{kind_word} {} as {} because the name is already in use",
                    String::from_utf8_lossy(&full_name),
                    String::from_utf8_lossy(&alias_name)
                ),
                line_number,
            };
            if is_seen && !full_name.eq_ignore_ascii_case(&check_name) {
                return Err(make_in_use_error());
            }
            let import_map = match item_kind {
                UseKind::Normal => &mut name_context.class_import_map,
                UseKind::Function => &mut name_context.function_import_map,
                UseKind::Const => &mut name_context.constant_import_map,
            };
            if import_map.contains_key(&lookup_name) {
                return Err(make_in_use_error());
            }
            import_map.insert(lookup_name, full_name);
        }
        Ok(())
    }

    /// Records a function declared in this namespace block, after checking
    /// it doesn't clash with a `use function` import.
    fn record_declared_function(
        &mut self,
        function_decl: &FunctionDecl,
    ) -> Result<(), CompileError> {
        let declared_name = function_decl.function_name.name_text.get_byte_slice();
        if declared_name.eq_ignore_ascii_case(b"assert")
            && !self.script_state.borrow().is_extension_stub
        {
            return Err(self.make_fatal_error(
                "Defining a custom assert() function is not allowed, as the function has special semantics".to_string(),
                function_decl.source_span,
            ));
        }
        let full_name = self.qualify_declared_name(declared_name);
        let lower_name = full_name.to_ascii_lowercase();
        let mut script_state = self.script_state.borrow_mut();
        if let Some(imported_name) = script_state
            .name_context
            .function_import_map
            .get(&declared_name.to_ascii_lowercase())
            && !imported_name.eq_ignore_ascii_case(&lower_name)
        {
            return Err(CompileError::Fatal {
                error_message: format!(
                    "Cannot redeclare function {}() (previously declared as local import)",
                    String::from_utf8_lossy(&full_name)
                ),
                line_number: self
                    .line_index
                    .find_line_column(function_decl.source_span.start_offset)
                    .0,
            });
        }
        script_state
            .name_context
            .seen_function_set
            .insert(lower_name);
        Ok(())
    }

    /// Records a constant declared in this namespace block, after checking
    /// it doesn't clash with a `use const` import.
    fn record_declared_constant(&mut self, const_name: &IdentNode) -> Result<(), CompileError> {
        let declared_name = const_name.name_text.get_byte_slice();
        if matches!(
            declared_name.to_ascii_lowercase().as_slice(),
            b"true" | b"false" | b"null"
        ) {
            return Err(self.make_fatal_error(
                format!(
                    "Cannot redeclare constant '{}'",
                    String::from_utf8_lossy(declared_name)
                ),
                const_name.source_span,
            ));
        }
        let full_name = self.qualify_declared_name(declared_name);
        let mut script_state = self.script_state.borrow_mut();
        if let Some(imported_name) = script_state
            .name_context
            .constant_import_map
            .get(declared_name)
            && *imported_name != full_name
        {
            return Err(CompileError::Fatal {
                error_message: format!(
                    "Cannot declare const {} because the name is already in use",
                    String::from_utf8_lossy(&full_name)
                ),
                line_number: self
                    .line_index
                    .find_line_column(const_name.source_span.start_offset)
                    .0,
            });
        }
        let namespace_name = script_state
            .name_context
            .namespace_name
            .to_ascii_lowercase();
        let seen_name = if namespace_name.is_empty() {
            full_name
        } else {
            [namespace_name.as_slice(), b"\\", declared_name].concat()
        };
        script_state
            .name_context
            .seen_constant_set
            .insert(seen_name);
        Ok(())
    }

    /// The full name of something declared here: `NAME` in `namespace A`
    /// is `A\NAME`.
    fn qualify_declared_name(&self, declared_name: &[u8]) -> Vec<u8> {
        let script_state = self.script_state.borrow();
        let namespace_name = &script_state.name_context.namespace_name;
        if namespace_name.is_empty() {
            declared_name.to_vec()
        } else {
            [namespace_name.as_slice(), b"\\", declared_name].concat()
        }
    }

    /// The full name of a function or constant used here, and the global
    /// name to fall back to (unqualified names inside a namespace only).
    fn resolve_used_name(
        &self,
        name_node: &NameNode,
        is_function: bool,
    ) -> (Vec<u8>, Option<Vec<u8>>) {
        let name_bytes = name_node.name_text.get_byte_slice();
        let script_state = self.script_state.borrow();
        let name_context = &script_state.name_context;
        let prefix_namespace = |rest_name: &[u8]| -> Vec<u8> {
            if name_context.namespace_name.is_empty() {
                rest_name.to_vec()
            } else {
                [name_context.namespace_name.as_slice(), b"\\", rest_name].concat()
            }
        };
        match name_node.name_kind {
            NameKind::FullyQualified => (name_bytes[1..].to_vec(), None),
            NameKind::Relative => {
                let rest_name = name_bytes.get(b"namespace\\".len()..).unwrap_or_default();
                (prefix_namespace(rest_name), None)
            }
            NameKind::Qualified => {
                let (first_segment, rest_name) = match name_bytes
                    .iter()
                    .position(|name_byte| *name_byte == b'\\')
                {
                    Some(split_index) => (&name_bytes[..split_index], &name_bytes[split_index..]),
                    None => (name_bytes, &name_bytes[name_bytes.len()..]),
                };
                match name_context
                    .class_import_map
                    .get(&first_segment.to_ascii_lowercase())
                {
                    Some(imported_name) => ([imported_name.as_slice(), rest_name].concat(), None),
                    None => (prefix_namespace(name_bytes), None),
                }
            }
            NameKind::Unqualified => {
                let imported_name = if is_function {
                    name_context
                        .function_import_map
                        .get(&name_bytes.to_ascii_lowercase())
                } else {
                    name_context.constant_import_map.get(name_bytes)
                };
                if let Some(imported_name) = imported_name {
                    return (imported_name.clone(), None);
                }
                if name_context.namespace_name.is_empty() {
                    (name_bytes.to_vec(), None)
                } else {
                    (prefix_namespace(name_bytes), Some(name_bytes.to_vec()))
                }
            }
        }
    }

    /// Compiles a function's body into the script's function list and
    /// returns its index.
    fn compile_function_declaration(
        &mut self,
        function_decl: &FunctionDecl,
    ) -> Result<u32, CompileError> {
        let function_name: Box<[u8]> = self
            .qualify_declared_name(function_decl.function_name.name_text.get_byte_slice())
            .into();
        self.compile_function_body(function_decl, function_name, None)
    }

    /// Compiles a function or a method into the script's function list.
    fn compile_function_body(
        &mut self,
        function_decl: &FunctionDecl,
        function_name: Box<[u8]>,
        class_context: Option<ClassContext>,
    ) -> Result<u32, CompileError> {
        let span = function_decl.source_span;
        let mut function_compiler = FunctionCompiler::create_compiler(
            self.line_index,
            self.source_code,
            self.script_path,
            self.script_state,
            function_name,
        );
        let attribute_target = if class_context.is_some() {
            ATTRIBUTE_TARGET_METHOD
        } else {
            ATTRIBUTE_TARGET_FUNCTION
        };
        function_compiler.compiled_function.attribute_items = self.compile_attribute_items(
            &function_decl.attribute_items,
            class_context.as_ref(),
            attribute_target,
            0,
        )?;
        function_compiler.class_context = class_context;
        function_compiler.current_line = self.find_line_number(span);
        // The line of the name, not of an attribute above it.
        function_compiler.compiled_function.declared_line =
            self.find_line_number(function_decl.function_name.source_span);
        function_compiler.compiled_function.is_generator = function_decl.is_generator;
        function_compiler.compiled_function.returns_reference = function_decl.by_ref;
        function_compiler.compiled_function.end_line = self.find_end_line(span);
        function_compiler.compiled_function.doc_comment = function_decl
            .doc_comment
            .as_ref()
            .map(|comment_text| comment_text.get_byte_slice().into());
        // A stub marks a tentative return type as php-src's stubs do; a
        // built-in method has no doc comment of its own.
        if function_compiler.script_state.borrow().is_extension_stub
            && let Some(doc_comment) = function_compiler.compiled_function.doc_comment.take()
        {
            function_compiler
                .compiled_function
                .has_tentative_return_type = doc_comment
                .windows(TENTATIVE_RETURN_MARK.len())
                .any(|comment_part| comment_part == TENTATIVE_RETURN_MARK);
        }
        let (deprecation_note, no_discard_note) =
            self.read_attribute_notes(&function_decl.attribute_items);
        function_compiler.compiled_function.deprecation_note = deprecation_note;
        function_compiler.compiled_function.no_discard_note = no_discard_note;
        function_compiler.compile_parameter_items(&function_decl.param_items)?;
        if !function_compiler.script_state.borrow().is_extension_stub {
            function_compiler.bind_superglobal_items(span);
        }
        if let Some(return_type) = &function_decl.return_type {
            function_compiler.compile_return_type(return_type)?;
        } else if function_compiler
            .class_context
            .as_ref()
            .is_some_and(|class_context| {
                class_context
                    .method_name
                    .eq_ignore_ascii_case(b"__tostring")
            })
        {
            // PHP gives `__toString()` an implicit `string` return type.
            function_compiler.compiled_function.return_type = Some(TypeDecl {
                type_mask: TypeDecl::STRING_MASK,
                class_items: Vec::new(),
            });
        }
        if let Some(body_items) = &function_decl.body_items {
            function_compiler.compile_statement_items(body_items)?;
        }
        function_compiler.resolve_goto_items()?;
        function_compiler.emit_instruction(Instruction::Return {
            value_operand: None,
        });
        let mut script_state = self.script_state.borrow_mut();
        script_state
            .function_items
            .push(function_compiler.compiled_function);
        Ok((script_state.function_items.len() - 1) as u32)
    }

    /// Records a top-level function, or fails with "Cannot redeclare".
    fn register_early_function(
        &mut self,
        function_decl: &FunctionDecl,
        function_index: u32,
    ) -> Result<(), CompileError> {
        let qualified_name =
            self.qualify_declared_name(function_decl.function_name.name_text.get_byte_slice());
        let function_name = qualified_name.as_slice();
        let line_number = self.find_line_number(function_decl.source_span);
        let lower_name = function_name.to_ascii_lowercase();
        let previous_line = self
            .script_state
            .borrow()
            .early_function_map
            .get(&lower_name)
            .copied();
        if let Some(previous_line) = previous_line {
            return Err(CompileError::Fatal {
                error_message: format!(
                    "Cannot redeclare function {}() (previously declared in {}:{previous_line})",
                    String::from_utf8_lossy(function_name),
                    self.script_path
                ),
                line_number,
            });
        }
        let mut script_state = self.script_state.borrow_mut();
        script_state
            .early_function_map
            .insert(lower_name, line_number);
        script_state.early_function_items.push(function_index);
        Ok(())
    }

    /// A default value that php-src keeps as a constant expression (one
    /// that uses a constant, a class constant or `new` inside it), as
    /// `zend_ast_export()` writes it back for `ReflectionParameter`
    /// (`new \Foo(1, 2)`, `[1, 'a' => PHP_EOL]`, `\A::B * 2`); `None` for
    /// a literal or a lone constant, which reflection shows by value or
    /// by name.
    fn export_default_expression(&self, default_expr: &ExprNode) -> Option<Box<str>> {
        if matches!(
            default_expr.expr_kind,
            ExprKind::Name(_) | ExprKind::ClassConstFetch { .. }
        ) || !self.uses_constant_expression(default_expr)
        {
            return None;
        }
        let mut export_text = String::new();
        self.write_exported_expression(&mut export_text, default_expr, 0)
            .then(|| export_text.into())
    }

    /// Whether a constant expression reads a constant, a class constant
    /// or makes an object (what php-src can't fold at compile time).
    fn uses_constant_expression(&self, expr_node: &ExprNode) -> bool {
        match &expr_node.expr_kind {
            ExprKind::Name(name_node) => {
                let lower_name = name_node.name_text.get_byte_slice().to_ascii_lowercase();
                !matches!(
                    lower_name.strip_prefix(b"\\").unwrap_or(&lower_name),
                    b"null" | b"true" | b"false"
                )
            }
            ExprKind::ClassConstFetch { const_name, .. } => !matches!(
                const_name,
                nphp_syntax::syntax_tree::MemberName::Ident(const_ident)
                    if const_ident.name_text.get_byte_slice().eq_ignore_ascii_case(b"class")
            ),
            ExprKind::New { .. } => true,
            ExprKind::Array { array_items, .. } => array_items.iter().flatten().any(|array_item| {
                array_item
                    .key_expr
                    .as_ref()
                    .is_some_and(|key_expr| self.uses_constant_expression(key_expr))
                    || self.uses_constant_expression(&array_item.value_expr)
            }),
            ExprKind::Unary { operand_expr, .. } => self.uses_constant_expression(operand_expr),
            ExprKind::Binary {
                left_expr,
                right_expr,
                ..
            } => {
                self.uses_constant_expression(left_expr)
                    || self.uses_constant_expression(right_expr)
            }
            ExprKind::Ternary {
                condition_expr,
                then_expr,
                else_expr,
            } => {
                self.uses_constant_expression(condition_expr)
                    || then_expr
                        .as_ref()
                        .is_some_and(|then_expr| self.uses_constant_expression(then_expr))
                    || self.uses_constant_expression(else_expr)
            }
            _ => false,
        }
    }

    /// php-src's `zend_ast_export_ex()` for the expressions a default
    /// value may hold; false for one it can't write.
    fn write_exported_expression(
        &self,
        export_text: &mut String,
        expr_node: &ExprNode,
        outer_priority: u32,
    ) -> bool {
        use nphp_syntax::syntax_tree::{MemberName, NewClass};
        match &expr_node.expr_kind {
            ExprKind::Int(int_value) => export_text.push_str(&int_value.to_string()),
            ExprKind::Float(float_value) => {
                export_text.push_str(&format_general_float(*float_value))
            }
            ExprKind::String(text_value) => {
                export_text.push('\'');
                for text_char in String::from_utf8_lossy(text_value.get_byte_slice()).chars() {
                    if matches!(text_char, '\'' | '\\') {
                        export_text.push('\\');
                    }
                    export_text.push(text_char);
                }
                export_text.push('\'');
            }
            ExprKind::Name(name_node) => {
                let lower_name = name_node.name_text.get_byte_slice().to_ascii_lowercase();
                match lower_name.strip_prefix(b"\\").unwrap_or(&lower_name) {
                    b"null" => export_text.push_str("null"),
                    b"true" => export_text.push_str("true"),
                    b"false" => export_text.push_str("false"),
                    _ => {
                        let (constant_name, _) = self.resolve_used_name(name_node, false);
                        export_text.push_str(&String::from_utf8_lossy(&constant_name));
                    }
                }
            }
            ExprKind::ClassConstFetch {
                class_expr,
                const_name: MemberName::Ident(const_ident),
            } => {
                let ExprKind::Name(class_name) = &class_expr.expr_kind else {
                    return false;
                };
                let const_text = String::from_utf8_lossy(const_ident.name_text.get_byte_slice());
                if const_text.eq_ignore_ascii_case("class") {
                    let resolved_class = self.resolve_class_name(class_name);
                    let class_expr = ExprNode {
                        expr_kind: ExprKind::String(ByteString(resolved_class)),
                        source_span: expr_node.source_span,
                    };
                    return self.write_exported_expression(export_text, &class_expr, 0);
                }
                self.write_exported_class_name(export_text, class_name);
                export_text.push_str("::");
                export_text.push_str(&const_text);
            }
            ExprKind::Array { array_items, .. } => {
                export_text.push('[');
                for (item_index, array_item) in array_items.iter().enumerate() {
                    let Some(array_item) = array_item else {
                        return false;
                    };
                    if item_index > 0 {
                        export_text.push_str(", ");
                    }
                    if array_item.is_spread {
                        export_text.push_str("...");
                    }
                    if let Some(key_expr) = &array_item.key_expr {
                        if !self.write_exported_expression(export_text, key_expr, 80) {
                            return false;
                        }
                        export_text.push_str(" => ");
                    }
                    if !self.write_exported_expression(export_text, &array_item.value_expr, 80) {
                        return false;
                    }
                }
                export_text.push(']');
            }
            ExprKind::New {
                new_class: NewClass::Expr(class_expr),
                arg_items,
            } => {
                let ExprKind::Name(class_name) = &class_expr.expr_kind else {
                    return false;
                };
                export_text.push_str("new ");
                self.write_exported_class_name(export_text, class_name);
                export_text.push('(');
                if let Some(ArgItemList::List(arg_node_items)) = arg_items {
                    for (arg_index, arg_node) in arg_node_items.iter().enumerate() {
                        if arg_index > 0 {
                            export_text.push_str(", ");
                        }
                        if arg_node.is_spread {
                            export_text.push_str("...");
                        }
                        if let Some(arg_name) = &arg_node.arg_name {
                            export_text.push_str(&String::from_utf8_lossy(
                                arg_name.name_text.get_byte_slice(),
                            ));
                            export_text.push_str(": ");
                        }
                        if !self.write_exported_expression(export_text, &arg_node.value_expr, 0) {
                            return false;
                        }
                    }
                }
                export_text.push(')');
            }
            ExprKind::Unary {
                unary_op,
                operand_expr,
            } => {
                let operator_text = match unary_op {
                    UnaryOp::Not => "!",
                    UnaryOp::Neg => "-",
                    UnaryOp::Plus => "+",
                    UnaryOp::BitNot => "~",
                    UnaryOp::Silence => return false,
                };
                let needs_paren = outer_priority > 240;
                if needs_paren {
                    export_text.push('(');
                }
                export_text.push_str(operator_text);
                if !self.write_exported_expression(export_text, operand_expr, 241) {
                    return false;
                }
                if needs_paren {
                    export_text.push(')');
                }
            }
            ExprKind::Binary {
                binary_op,
                left_expr,
                right_expr,
            } => {
                let Some((operator_text, own_priority, left_priority, right_priority)) =
                    find_export_operator(*binary_op)
                else {
                    return false;
                };
                let needs_paren = outer_priority > own_priority;
                if needs_paren {
                    export_text.push('(');
                }
                if !self.write_exported_expression(export_text, left_expr, left_priority) {
                    return false;
                }
                export_text.push_str(operator_text);
                if !self.write_exported_expression(export_text, right_expr, right_priority) {
                    return false;
                }
                if needs_paren {
                    export_text.push(')');
                }
            }
            ExprKind::Ternary {
                condition_expr,
                then_expr,
                else_expr,
            } => {
                let needs_paren = outer_priority > 100;
                if needs_paren {
                    export_text.push('(');
                }
                if !self.write_exported_expression(export_text, condition_expr, 100) {
                    return false;
                }
                match then_expr {
                    Some(then_expr) => {
                        export_text.push_str(" ? ");
                        if !self.write_exported_expression(export_text, then_expr, 101) {
                            return false;
                        }
                        export_text.push_str(" : ");
                    }
                    None => export_text.push_str(" ?: "),
                }
                if !self.write_exported_expression(export_text, else_expr, 101) {
                    return false;
                }
                if needs_paren {
                    export_text.push(')');
                }
            }
            _ => return false,
        }
        true
    }

    /// A class name in an exported expression: `self`, `parent` and
    /// `static` as written, any other with its namespace and a leading
    /// backslash.
    fn write_exported_class_name(&self, export_text: &mut String, class_name: &NameNode) {
        let class_bytes = class_name.name_text.get_byte_slice();
        if class_name.name_kind == NameKind::Unqualified
            && [&b"self"[..], b"parent", b"static"]
                .iter()
                .any(|special_name| class_bytes.eq_ignore_ascii_case(special_name))
        {
            export_text.push_str(&String::from_utf8_lossy(class_bytes));
            return;
        }
        export_text.push('\\');
        export_text.push_str(&String::from_utf8_lossy(
            &self.resolve_class_name(class_name),
        ));
    }

    /// A default value as php-src's `zend_get_function_declaration`
    /// writes it: literals, constants and class constants by their
    /// resolved names, `self::class` as the class name.
    fn describe_default_value(&self, default_expr: &ExprNode) -> Box<str> {
        let default_text = match &default_expr.expr_kind {
            ExprKind::Int(int_value) => int_value.to_string(),
            ExprKind::Float(float_value) => format_general_float(*float_value),
            ExprKind::String(text_value) => {
                let text_bytes = text_value.get_byte_slice();
                if text_bytes.len() > 10 {
                    format!("'{}...'", String::from_utf8_lossy(&text_bytes[..10]))
                } else {
                    format!("'{}'", String::from_utf8_lossy(text_bytes))
                }
            }
            ExprKind::Array { array_items, .. } => {
                if array_items.is_empty() {
                    "[]".to_string()
                } else {
                    "[...]".to_string()
                }
            }
            ExprKind::Name(name_node) => {
                let lower_name = name_node.name_text.get_byte_slice().to_ascii_lowercase();
                match lower_name.strip_prefix(b"\\").unwrap_or(&lower_name) {
                    b"null" => "null".to_string(),
                    b"true" => "true".to_string(),
                    b"false" => "false".to_string(),
                    _ => {
                        let (constant_name, fallback_name) =
                            self.resolve_used_name(name_node, false);
                        String::from_utf8_lossy(&fallback_name.unwrap_or(constant_name))
                            .into_owned()
                    }
                }
            }
            ExprKind::ClassConstFetch {
                class_expr,
                const_name: nphp_syntax::syntax_tree::MemberName::Ident(const_ident),
            } => match &class_expr.expr_kind {
                ExprKind::Name(class_name) => {
                    let lower_class = class_name.name_text.get_byte_slice().to_ascii_lowercase();
                    let resolved_class = if lower_class == b"self" {
                        self.class_context
                            .as_ref()
                            .map(|class_context| class_context.class_name.clone())
                            .unwrap_or(lower_class)
                    } else {
                        self.resolve_class_name(class_name)
                    };
                    let class_text = String::from_utf8_lossy(&resolved_class).into_owned();
                    let const_text =
                        String::from_utf8_lossy(const_ident.name_text.get_byte_slice());
                    if const_text.eq_ignore_ascii_case("class") {
                        format!("'{class_text}'")
                    } else {
                        format!("{class_text}::{const_text}")
                    }
                }
                _ => "<expression>".to_string(),
            },
            _ => "<expression>".to_string(),
        };
        default_text.into()
    }

    /// A function that computes a parameter's default value on its own,
    /// in the function's class scope (for `ReflectionParameter`). Calls
    /// don't use it: the function's opening code fills in defaults.
    fn compile_default_initializer(
        &mut self,
        default_expr: &ExprNode,
    ) -> Result<u32, CompileError> {
        // Compiling the expression a second time mustn't report its
        // deprecations twice.
        let diagnostic_count = self.script_state.borrow().compile_diagnostic_items.len();
        let class_context = self.class_context.clone();
        let initializer_index =
            self.compile_value_initializer(default_expr, class_context.as_ref())?;
        self.script_state
            .borrow_mut()
            .compile_diagnostic_items
            .truncate(diagnostic_count);
        Ok(initializer_index)
    }

    /// A function that computes a value on its own, in the class scope of
    /// `class_context` (a parameter's default, an attribute's arguments).
    fn compile_value_initializer(
        &mut self,
        value_expr: &ExprNode,
        class_context: Option<&ClassContext>,
    ) -> Result<u32, CompileError> {
        let mut function_compiler = FunctionCompiler::create_compiler(
            self.line_index,
            self.source_code,
            self.script_path,
            self.script_state,
            Box::default(),
        );
        function_compiler.class_context = class_context.cloned();
        function_compiler.compiled_function.is_initializer = true;
        function_compiler.compiled_function.is_strict = self.compiled_function.is_strict;
        function_compiler.current_line = self.find_line_number(value_expr.source_span);
        function_compiler.compiled_function.declared_line = function_compiler.current_line;
        let value_operand = function_compiler.compile_expression(value_expr)?;
        function_compiler.emit_instruction(Instruction::Return {
            value_operand: Some(value_operand),
        });
        let mut script_state = self.script_state.borrow_mut();
        script_state
            .function_items
            .push(function_compiler.compiled_function);
        Ok((script_state.function_items.len() - 1) as u32)
    }

    /// The constant a default value names, as php-src's
    /// `ReflectionParameter::getDefaultValueConstantName()` gives it: a
    /// constant by its resolved name, a class constant with its class as
    /// written (`self::X`) or resolved (`A\B::X`); `None` for anything
    /// else (`null`, `true` and `false` aren't constants here).
    fn find_default_constant_name(&self, default_expr: &ExprNode) -> Option<Box<[u8]>> {
        match &default_expr.expr_kind {
            ExprKind::Name(name_node) => {
                let lower_name = name_node.name_text.get_byte_slice().to_ascii_lowercase();
                if matches!(
                    lower_name.strip_prefix(b"\\").unwrap_or(&lower_name),
                    b"null" | b"true" | b"false"
                ) {
                    return None;
                }
                let (constant_name, _) = self.resolve_used_name(name_node, false);
                Some(constant_name.into())
            }
            ExprKind::ClassConstFetch {
                class_expr,
                const_name: nphp_syntax::syntax_tree::MemberName::Ident(const_ident),
            } => {
                let ExprKind::Name(class_name) = &class_expr.expr_kind else {
                    return None;
                };
                let const_bytes = const_ident.name_text.get_byte_slice();
                if const_bytes.eq_ignore_ascii_case(b"class") {
                    return None;
                }
                let class_bytes = class_name.name_text.get_byte_slice();
                let mut constant_name = if class_name.name_kind == NameKind::Unqualified
                    && [&b"self"[..], b"parent", b"static"]
                        .iter()
                        .any(|special_name| class_bytes.eq_ignore_ascii_case(special_name))
                {
                    class_bytes.to_vec()
                } else {
                    self.resolve_class_name(class_name)
                };
                constant_name.extend_from_slice(b"::");
                constant_name.extend_from_slice(const_bytes);
                Some(constant_name.into())
            }
            _ => None,
        }
    }

    /// An attribute argument is a constant expression in which `new` is
    /// allowed too (php-src's `allow_dynamic`).
    fn check_attribute_argument(&self, value_expr: &ExprNode) -> Result<(), CompileError> {
        match &value_expr.expr_kind {
            ExprKind::New { .. } => Ok(()),
            ExprKind::Array { array_items, .. } => {
                for array_item in array_items.iter().flatten() {
                    if let Some(key_expr) = &array_item.key_expr {
                        self.check_attribute_argument(key_expr)?;
                    }
                    self.check_attribute_argument(&array_item.value_expr)?;
                }
                Ok(())
            }
            _ => self.check_constant_expression(value_expr),
        }
    }

    /// php-src's `zend_compile_attributes()`: each attribute with its
    /// argument names and a function that computes the arguments, in the
    /// class scope of `class_context`. On a promoted constructor parameter
    /// (`promoted_target` set), PHP's own attributes go only where they
    /// may: a parameter's to the parameter, a property's to the property.
    pub(super) fn compile_attribute_items(
        &mut self,
        attribute_items: &[AttributeNode],
        class_context: Option<&ClassContext>,
        attribute_target: u32,
        promoted_target: u32,
    ) -> Result<Vec<AttributeInfo>, CompileError> {
        let mut attribute_infos: Vec<(AttributeInfo, SourceSpan)> = Vec::new();
        for attribute_node in attribute_items {
            let attribute_name = self.resolve_class_name(&attribute_node.attribute_name);
            if let Some(internal_flags) = find_internal_attribute_flags(&attribute_name)
                && attribute_target & internal_flags == 0
                && promoted_target & internal_flags != 0
            {
                continue;
            }
            let mut argument_name_items: Vec<Option<Box<[u8]>>> = Vec::new();
            for arg_node in &attribute_node.arg_items {
                if arg_node.is_spread {
                    return Err(self.make_fatal_error(
                        "Cannot use unpacking in attribute argument list".to_string(),
                        arg_node.source_span,
                    ));
                }
                match &arg_node.arg_name {
                    Some(arg_name) => {
                        let name_bytes = arg_name.name_text.get_byte_slice();
                        if argument_name_items
                            .iter()
                            .flatten()
                            .any(|known_name| &known_name[..] == name_bytes)
                        {
                            return Err(self.make_fatal_error(
                                format!(
                                    "Duplicate named parameter ${}",
                                    String::from_utf8_lossy(name_bytes)
                                ),
                                arg_node.source_span,
                            ));
                        }
                        argument_name_items.push(Some(name_bytes.into()));
                    }
                    None => {
                        if argument_name_items.iter().any(Option::is_some) {
                            return Err(self.make_fatal_error(
                                "Cannot use positional argument after named argument".to_string(),
                                arg_node.source_span,
                            ));
                        }
                        argument_name_items.push(None);
                    }
                }
                self.check_attribute_argument(&arg_node.value_expr)?;
            }
            let arguments_index = if attribute_node.arg_items.is_empty() {
                None
            } else {
                let argument_list = ExprNode {
                    expr_kind: ExprKind::Array {
                        array_items: attribute_node
                            .arg_items
                            .iter()
                            .map(|arg_node| {
                                Some(nphp_syntax::syntax_tree::ArrayItem {
                                    key_expr: None,
                                    value_expr: arg_node.value_expr.clone(),
                                    by_ref: false,
                                    is_spread: false,
                                    source_span: arg_node.source_span,
                                })
                            })
                            .collect(),
                        is_short: true,
                    },
                    source_span: attribute_node.source_span,
                };
                Some(self.compile_value_initializer(&argument_list, class_context)?)
            };
            attribute_infos.push((
                AttributeInfo {
                    attribute_name: attribute_name.into(),
                    argument_name_items,
                    arguments_index,
                    line_number: self.find_line_number(attribute_node.source_span),
                },
                attribute_node.source_span,
            ));
        }
        // PHP's own attributes: where they may go, and whether twice.
        let has_delayed_validation = attribute_infos.iter().any(|(attribute_info, _)| {
            attribute_info
                .attribute_name
                .eq_ignore_ascii_case(b"DelayedTargetValidation")
        });
        for (attribute_index, (attribute_info, attribute_span)) in
            attribute_infos.iter().enumerate()
        {
            let Some(internal_flags) =
                find_internal_attribute_flags(&attribute_info.attribute_name)
            else {
                continue;
            };
            if attribute_target & internal_flags == 0 && !has_delayed_validation {
                return Err(self.make_fatal_error(
                    format!(
                        "Attribute \"{}\" cannot target {} (allowed targets: {})",
                        String::from_utf8_lossy(&attribute_info.attribute_name),
                        describe_attribute_targets(attribute_target),
                        describe_attribute_targets(internal_flags)
                    ),
                    *attribute_span,
                ));
            }
            if internal_flags & ATTRIBUTE_REPEATABLE_FLAG == 0
                && attribute_infos
                    .iter()
                    .enumerate()
                    .any(|(other_index, (other_info, _))| {
                        other_index != attribute_index
                            && other_info
                                .attribute_name
                                .eq_ignore_ascii_case(&attribute_info.attribute_name)
                    })
            {
                return Err(self.make_fatal_error(
                    format!(
                        "Attribute \"{}\" must not be repeated",
                        String::from_utf8_lossy(&attribute_info.attribute_name)
                    ),
                    *attribute_span,
                ));
            }
        }
        Ok(attribute_infos
            .into_iter()
            .map(|(attribute_info, _)| attribute_info)
            .collect())
    }

    /// `#[\Deprecated(message, since)]` and `#[\NoDiscard(message)]` on a
    /// function, a method or a class constant.
    pub(super) fn read_attribute_notes(
        &self,
        attribute_items: &[AttributeNode],
    ) -> (Option<DeprecationNote>, Option<Box<str>>) {
        let mut deprecation_note = None;
        let mut no_discard_note = None;
        for attribute_node in attribute_items {
            let attribute_name = self.resolve_class_name(&attribute_node.attribute_name);
            let read_argument = |parameter_name: &str, position: usize| -> Option<Box<str>> {
                attribute_node
                    .arg_items
                    .iter()
                    .enumerate()
                    .find(|(argument_position, arg_node)| match &arg_node.arg_name {
                        Some(arg_name) => {
                            arg_name.name_text.get_byte_slice() == parameter_name.as_bytes()
                        }
                        None => *argument_position == position,
                    })
                    .and_then(|(_, arg_node)| match &arg_node.value_expr.expr_kind {
                        ExprKind::String(text_value) => {
                            Some(String::from_utf8_lossy(text_value.get_byte_slice()).into())
                        }
                        _ => None,
                    })
            };
            if attribute_name.eq_ignore_ascii_case(b"Deprecated") {
                deprecation_note = Some(DeprecationNote {
                    note_message: read_argument("message", 0),
                    since_text: read_argument("since", 1),
                });
            } else if attribute_name.eq_ignore_ascii_case(b"NoDiscard") {
                no_discard_note = Some(read_argument("message", 0).unwrap_or_default());
            }
        }
        (deprecation_note, no_discard_note)
    }

    /// The parameter list, and the opening code that fills in defaults.
    fn compile_parameter_items(&mut self, param_items: &[ParamNode]) -> Result<(), CompileError> {
        let last_required_index = param_items
            .iter()
            .rposition(|param_node| param_node.default_value.is_none() && !param_node.is_variadic);
        for (parameter_index, param_node) in param_items.iter().enumerate() {
            let span = param_node.source_span;
            // php-src's `zend_compile_params()`: a parameter of that name
            // counts as an assignment.
            if param_node.param_name.name_text.get_byte_slice() == b"http_response_header" {
                self.has_assigned_response_header = true;
            }
            if param_node.modifier_set.is_static {
                return Err(self.make_fatal_error(
                    "Cannot use the static modifier on a parameter".to_string(),
                    span,
                ));
            }
            if !param_node.modifier_set.is_empty() || !param_node.hook_items.is_empty() {
                let is_constructor = self.class_context.as_ref().is_some_and(|class_context| {
                    class_context
                        .method_name
                        .eq_ignore_ascii_case(b"__construct")
                });
                if !is_constructor {
                    return Err(self.make_fatal_error(
                        "Cannot declare promoted property outside a constructor".to_string(),
                        span,
                    ));
                }
            }
            let is_promoted =
                !param_node.modifier_set.is_empty() || !param_node.hook_items.is_empty();
            let class_context = self.class_context.clone();
            let parameter_attribute_items = self.compile_attribute_items(
                &param_node.attribute_items,
                class_context.as_ref(),
                ATTRIBUTE_TARGET_PARAMETER,
                if is_promoted {
                    ATTRIBUTE_TARGET_PROPERTY
                } else {
                    0
                },
            )?;
            let parameter_name = param_node.param_name.name_text.get_byte_slice();
            if parameter_name == b"this" {
                return Err(
                    self.make_fatal_error("Cannot use $this as parameter".to_string(), span)
                );
            }
            if self.variable_slot_map.contains_key(parameter_name) {
                return Err(self.make_fatal_error(
                    format!(
                        "Redefinition of parameter ${}",
                        String::from_utf8_lossy(parameter_name)
                    ),
                    span,
                ));
            }
            if param_node.is_variadic && param_node.default_value.is_some() {
                return Err(self.make_fatal_error(
                    "Variadic parameter cannot have a default value".to_string(),
                    span,
                ));
            }
            if param_node.is_variadic && parameter_index + 1 != param_items.len() {
                return Err(self.make_fatal_error(
                    "Only the last parameter can be variadic".to_string(),
                    span,
                ));
            }
            let line_number = self.find_line_number(span);
            let parameter_type = match &param_node.param_type {
                Some(type_node) => {
                    Some(self.compile_parameter_type(type_node, param_node, line_number)?)
                }
                None => None,
            };
            // An optional parameter before a required one is required.
            let is_optional = param_node.default_value.is_some()
                && last_required_index
                    .is_none_or(|required_index| parameter_index > required_index);
            if param_node.default_value.is_some() && !is_optional {
                let required_name = &param_items[last_required_index.unwrap_or(0)]
                    .param_name
                    .name_text;
                self.script_state.borrow_mut().compile_diagnostic_items.push(CompileDiagnostic {
                    is_deprecation: true,
                    diagnostic_message: format!(
                        "{}(): Optional parameter ${} declared before required parameter ${} is implicitly treated as a required parameter",
                        String::from_utf8_lossy(&self.get_display_name()),
                        String::from_utf8_lossy(parameter_name),
                        String::from_utf8_lossy(required_name.get_byte_slice())
                    ),
                    line_number,
                });
            }
            let variable_slot = self.get_variable_slot(parameter_name);
            let is_prefer_reference = self.script_state.borrow().is_extension_stub
                && param_node.attribute_items.iter().any(|attribute_node| {
                    self.resolve_class_name(&attribute_node.attribute_name)
                        .eq_ignore_ascii_case(b"PreferReference")
                });
            let is_sensitive = param_node.attribute_items.iter().any(|attribute_node| {
                self.resolve_class_name(&attribute_node.attribute_name)
                    .eq_ignore_ascii_case(b"SensitiveParameter")
            });
            let (default_initializer_index, default_constant_name) = match &param_node.default_value
            {
                Some(default_expr) => (
                    Some(self.compile_default_initializer(default_expr)?),
                    self.find_default_constant_name(default_expr),
                ),
                None => (None, None),
            };
            self.compiled_function.parameter_items.push(ParameterInfo {
                parameter_name: parameter_name.into(),
                variable_slot,
                is_by_reference: param_node.by_ref,
                is_prefer_reference,
                is_sensitive,
                is_variadic: param_node.is_variadic,
                is_optional: is_optional || param_node.is_variadic,
                line_number,
                parameter_type,
                default_text: param_node
                    .default_value
                    .as_ref()
                    .map(|default_expr| self.describe_default_value(default_expr)),
                default_export_text: param_node
                    .default_value
                    .as_ref()
                    .and_then(|default_expr| self.export_default_expression(default_expr)),
                default_initializer_index,
                default_constant_name,
                is_promoted,
                attribute_items: parameter_attribute_items,
            });
        }
        for (parameter_index, param_node) in param_items.iter().enumerate() {
            let Some(default_expr) = &param_node.default_value else {
                continue;
            };
            if !self.compiled_function.parameter_items[parameter_index].is_optional {
                continue;
            }
            self.current_line = self.find_line_number(param_node.source_span);
            let skip_jump = self.emit_instruction(Instruction::JumpIfArgumentPassed {
                parameter_index: parameter_index as u32,
                target_index: 0,
            });
            let value_operand = self.compile_expression(default_expr)?;
            let variable_slot =
                self.compiled_function.parameter_items[parameter_index].variable_slot;
            self.emit_instruction(Instruction::Assign {
                variable_slot,
                value_operand,
                result_slot: None,
            });
            self.patch_jump_here(skip_jump);
        }
        // Promoted parameters (`__construct(public $x)`) are copied into
        // their properties before the body runs.
        for (parameter_index, param_node) in param_items.iter().enumerate() {
            if param_node.modifier_set.is_empty() && param_node.hook_items.is_empty() {
                continue;
            }
            self.current_line = self.find_line_number(param_node.source_span);
            let this_slot = self.allocate_temporary();
            self.emit_instruction(Instruction::FetchThis {
                result_slot: this_slot,
            });
            let name_index = self.add_constant_index(ConstantValue::String(
                param_node.param_name.name_text.get_byte_slice().into(),
            ));
            let element_path = ElementPath {
                path_root: PathRoot::Property {
                    object_operand: Operand::Temporary(this_slot),
                    property_name: crate::bytecode::MemberNameOperand::Constant(name_index),
                },
                dimension_items: Vec::new(),
            };
            let variable_slot =
                self.compiled_function.parameter_items[parameter_index].variable_slot;
            if param_node.by_ref {
                self.emit_instruction(Instruction::AssignReference {
                    store_target: StoreTarget::Path(element_path),
                    reference_source: ReferenceSource::Variable(variable_slot),
                });
            } else {
                self.emit_instruction(Instruction::AssignPath {
                    element_path,
                    value_operand: Operand::Variable(variable_slot),
                    result_slot: None,
                });
            }
        }
        Ok(())
    }

    fn compile_static_statement(
        &mut self,
        static_var_items: &[StaticVar],
    ) -> Result<(), CompileError> {
        for static_var in static_var_items {
            let static_name = static_var.var_name.name_text.get_byte_slice();
            if static_name == b"this" {
                return Err(self.make_fatal_error(
                    "Cannot use $this as static variable".to_string(),
                    static_var.var_name.source_span,
                ));
            }
            if !self.static_name_items.insert(static_name.to_vec()) {
                return Err(self.make_fatal_error(
                    format!(
                        "Duplicate declaration of static variable ${}",
                        String::from_utf8_lossy(static_name)
                    ),
                    static_var.var_name.source_span,
                ));
            }
            let variable_slot =
                self.get_variable_slot(static_var.var_name.name_text.get_byte_slice());
            let static_index = self.compiled_function.static_count;
            self.compiled_function.static_count += 1;
            let bind_jump = self.emit_instruction(Instruction::BindStatic {
                variable_slot,
                static_index,
                end_index: 0,
            });
            let value_operand = match &static_var.default_value {
                Some(default_expr) => self.compile_expression(default_expr)?,
                None => self.add_constant(ConstantValue::Null),
            };
            self.emit_instruction(Instruction::InitializeStatic {
                variable_slot,
                static_index,
                value_operand,
            });
            self.patch_jump_here(bind_jump);
        }
        Ok(())
    }

    fn compile_global_statement(
        &mut self,
        global_expr_items: &[ExprNode],
    ) -> Result<(), CompileError> {
        for global_expr in global_expr_items {
            let ExprKind::Variable(variable_name) = &global_expr.expr_kind else {
                return Err(self.make_unsupported_error(
                    "global with a variable name".to_string(),
                    global_expr.source_span,
                ));
            };
            if variable_name.get_byte_slice() == b"this" {
                return Err(self.make_fatal_error(
                    "Cannot use $this as global variable".to_string(),
                    global_expr.source_span,
                ));
            }
            let variable_slot = self.get_variable_slot(variable_name.get_byte_slice());
            let name_index = self
                .add_constant_index(ConstantValue::String(variable_name.get_byte_slice().into()));
            self.emit_instruction(Instruction::BindGlobal {
                variable_slot,
                name_index,
            });
        }
        Ok(())
    }
    fn compile_statement(&mut self, stmt_node: &StmtNode) -> Result<(), CompileError> {
        self.current_line = self.find_line_number(stmt_node.source_span);
        match &stmt_node.stmt_kind {
            StmtKind::Expr(expr_node) => self.compile_discarded_expression(expr_node)?,
            StmtKind::Echo(echo_expr_items) => {
                for echo_expr in echo_expr_items {
                    let value_operand = self.compile_expression(echo_expr)?;
                    self.current_line = self.find_line_number(echo_expr.source_span);
                    self.emit_instruction(Instruction::Echo { value_operand });
                }
            }
            StmtKind::InlineHtml(html_text) => {
                let value_operand =
                    self.add_constant(ConstantValue::String(html_text.get_byte_slice().into()));
                self.emit_instruction(Instruction::Echo { value_operand });
            }
            StmtKind::Return(return_expr) => {
                self.check_return_statement(return_expr.as_ref(), stmt_node.source_span)?;
                // `return $variable;` in `function &f()` returns a reference
                // (in a `finally` region, a generator or with any other
                // expression, the value).
                if let Some(return_expr) = return_expr
                    && self.compiled_function.returns_reference
                    && !self.compiled_function.is_generator
                    && self.open_finally_items.is_empty()
                    && self.is_variable_path(return_expr)
                {
                    let reference_source = self.compile_reference_source(return_expr)?;
                    self.emit_instruction(Instruction::ReturnReference { reference_source });
                    return Ok(());
                }
                let value_operand = match return_expr {
                    Some(return_expr) => Some(self.compile_expression(return_expr)?),
                    None => None,
                };
                match self.open_finally_items.last() {
                    Some(region_index) => {
                        let region_index = *region_index;
                        self.emit_instruction(Instruction::ReturnViaFinally {
                            region_index,
                            value_operand,
                        });
                    }
                    None => {
                        self.emit_instruction(Instruction::Return { value_operand });
                    }
                }
            }
            StmtKind::Try {
                body_items,
                catch_items,
                finally_items,
            } => self.compile_try_statement(body_items, catch_items, finally_items.as_deref())?,
            StmtKind::Break(level_expr) => {
                self.compile_loop_jump("break", level_expr.as_ref(), stmt_node.source_span)?
            }
            StmtKind::Continue(level_expr) => {
                self.compile_loop_jump("continue", level_expr.as_ref(), stmt_node.source_span)?
            }
            StmtKind::Label(label_ident) => self.compile_label_statement(label_ident)?,
            StmtKind::Goto(label_ident) => self.compile_goto_statement(label_ident),
            StmtKind::Unset(unset_expr_items) => {
                let release_mark = self.hidden_slot_items.len();
                for unset_expr in unset_expr_items {
                    if let ExprKind::VariableVariable(name_expr) = &unset_expr.expr_kind {
                        let name_operand = self.compile_expression(name_expr)?;
                        self.emit_instruction(Instruction::UnsetVariableVariable {
                            name_operand,
                            is_global_lookup: false,
                        });
                        continue;
                    }
                    // `unset($GLOBALS['x'])` unsets the global variable.
                    if let Some(global_name_expr) = find_global_name_expr(unset_expr) {
                        let Some(global_name_expr) = global_name_expr else {
                            return Err(self.make_fatal_error(
                                "Cannot use [] for unsetting".to_string(),
                                unset_expr.source_span,
                            ));
                        };
                        let name_operand = self.compile_expression(global_name_expr)?;
                        self.emit_instruction(Instruction::UnsetVariableVariable {
                            name_operand,
                            is_global_lookup: true,
                        });
                        continue;
                    }
                    match self.compile_store_target(unset_expr, "unset() of this expression")? {
                        StoreTarget::Variable(variable_slot) => {
                            self.emit_instruction(Instruction::UnsetVariable { variable_slot });
                        }
                        StoreTarget::Path(element_path) => {
                            if element_path
                                .dimension_items
                                .iter()
                                .any(|dimension_key| matches!(dimension_key, DimensionKey::Append))
                            {
                                return Err(self.make_fatal_error(
                                    "Cannot use [] for unsetting".to_string(),
                                    unset_expr.source_span,
                                ));
                            }
                            self.emit_instruction(Instruction::UnsetPath { element_path });
                        }
                    }
                }
                self.release_hidden_slots(release_mark);
            }
            StmtKind::Foreach {
                subject_expr,
                key_expr,
                value_expr,
                by_ref,
                body_items,
            } => self.compile_foreach_statement(
                subject_expr,
                key_expr.as_ref(),
                value_expr,
                *by_ref,
                body_items,
            )?,
            StmtKind::If {
                condition_expr,
                then_items,
                elseif_items,
                else_items,
            } => self.compile_if_statement(
                condition_expr,
                then_items,
                elseif_items,
                else_items.as_deref(),
            )?,
            StmtKind::While {
                condition_expr,
                body_items,
            } => self.compile_while_statement(condition_expr, body_items)?,
            StmtKind::DoWhile {
                body_items,
                condition_expr,
            } => self.compile_do_while_statement(body_items, condition_expr)?,
            StmtKind::For {
                init_items,
                condition_items,
                step_items,
                body_items,
            } => self.compile_for_statement(init_items, condition_items, step_items, body_items)?,
            StmtKind::Switch {
                subject_expr,
                case_items,
            } => self.compile_switch_statement(subject_expr, case_items)?,
            StmtKind::Block(block_items) => self.compile_statement_items(block_items)?,
            StmtKind::Nop => {}
            StmtKind::Class(class_decl) => self.compile_class_statement(class_decl, false)?,
            StmtKind::Function(function_decl) => {
                self.record_declared_function(function_decl)?;
                let function_index = self.compile_function_declaration(function_decl)?;
                self.current_line = self.find_line_number(stmt_node.source_span);
                self.emit_instruction(Instruction::DeclareFunction { function_index });
            }
            StmtKind::Const {
                attribute_items,
                const_items,
            } => {
                if !attribute_items.is_empty() && const_items.len() > 1 {
                    return Err(self.make_fatal_error(
                        "Cannot apply attributes to multiple constants at once".to_string(),
                        stmt_node.source_span,
                    ));
                }
                let constant_attribute_items = self.compile_attribute_items(
                    attribute_items,
                    None,
                    ATTRIBUTE_TARGET_CONSTANT,
                    0,
                )?;
                if let Some(const_item) = const_items.first()
                    && !constant_attribute_items.is_empty()
                {
                    let full_name = self
                        .qualify_declared_name(const_item.const_name.name_text.get_byte_slice());
                    self.compiled_function
                        .constant_attribute_items
                        .push((full_name.into(), constant_attribute_items));
                }
                let (deprecation_note, _) = self.read_attribute_notes(attribute_items);
                for const_item in const_items {
                    let value_operand = self.compile_expression(&const_item.value_expr)?;
                    let full_name = self
                        .qualify_declared_name(const_item.const_name.name_text.get_byte_slice());
                    let name_index =
                        self.add_constant_index(ConstantValue::String(full_name.into()));
                    self.current_line = self.find_line_number(stmt_node.source_span);
                    self.emit_instruction(Instruction::DeclareConstant {
                        name_index,
                        value_operand,
                    });
                    if let Some(deprecation_note) = &deprecation_note {
                        self.emit_instruction(Instruction::DeprecateConstant {
                            name_index,
                            deprecation_note: deprecation_note.clone(),
                        });
                    }
                }
            }
            StmtKind::StaticVars(static_var_items) => {
                self.compile_static_statement(static_var_items)?
            }
            StmtKind::Global(global_expr_items) => {
                self.compile_global_statement(global_expr_items)?
            }
            StmtKind::Declare {
                directive_items,
                body_items,
            } => {
                // Other directives (`ticks`, `encoding`) are no-ops for
                // the CLI.
                for (directive_name, _) in directive_items {
                    if !directive_name
                        .name_text
                        .get_byte_slice()
                        .eq_ignore_ascii_case(b"strict_types")
                    {
                        continue;
                    }
                    if body_items.is_some() {
                        return Err(self.make_fatal_error(
                            "strict_types declaration must not use block mode".to_string(),
                            stmt_node.source_span,
                        ));
                    }
                    if !self
                        .script_state
                        .borrow()
                        .strict_declare_offset_set
                        .contains(&stmt_node.source_span.start_offset)
                    {
                        return Err(self.make_fatal_error(
                            "strict_types declaration must be the very first statement in the script"
                                .to_string(),
                            stmt_node.source_span,
                        ));
                    }
                }
                if let Some(body_items) = body_items {
                    self.compile_statement_items(body_items)?;
                }
            }
            other_kind => {
                return Err(self.make_unsupported_error(
                    describe_statement_kind(other_kind),
                    stmt_node.source_span,
                ));
            }
        }
        Ok(())
    }

    fn compile_statement_items(
        &mut self,
        stmt_item_slice: &[StmtNode],
    ) -> Result<(), CompileError> {
        for stmt_item in stmt_item_slice {
            self.compile_statement(stmt_item)?;
        }
        Ok(())
    }

    fn compile_if_statement(
        &mut self,
        condition_expr: &ExprNode,
        then_items: &[StmtNode],
        elseif_items: &[(ExprNode, Vec<StmtNode>)],
        else_items: Option<&[StmtNode]>,
    ) -> Result<(), CompileError> {
        let mut end_jump_items = Vec::new();
        let mut branch_items: Vec<(&ExprNode, &[StmtNode])> = vec![(condition_expr, then_items)];
        branch_items.extend(
            elseif_items
                .iter()
                .map(|(elseif_condition, elseif_body)| (elseif_condition, elseif_body.as_slice())),
        );
        for (branch_condition, branch_body) in branch_items {
            let condition_operand = self.compile_expression(branch_condition)?;
            let skip_jump = self.emit_instruction(Instruction::JumpIfFalse {
                condition_operand,
                target_index: 0,
            });
            self.compile_statement_items(branch_body)?;
            end_jump_items.push(self.emit_instruction(Instruction::Jump { target_index: 0 }));
            self.patch_jump_here(skip_jump);
        }
        if let Some(else_items) = else_items {
            self.compile_statement_items(else_items)?;
        }
        for end_jump in end_jump_items {
            self.patch_jump_here(end_jump);
        }
        Ok(())
    }

    fn compile_while_statement(
        &mut self,
        condition_expr: &ExprNode,
        body_items: &[StmtNode],
    ) -> Result<(), CompileError> {
        let start_index = self.get_next_index();
        let condition_operand = self.compile_expression(condition_expr)?;
        let exit_jump = self.emit_instruction(Instruction::JumpIfFalse {
            condition_operand,
            target_index: 0,
        });
        self.push_loop_context(false, vec![exit_jump], None);
        self.compile_statement_items(body_items)?;
        self.emit_instruction(Instruction::Jump {
            target_index: start_index,
        });
        self.finish_loop_context(start_index);
        Ok(())
    }

    fn compile_do_while_statement(
        &mut self,
        body_items: &[StmtNode],
        condition_expr: &ExprNode,
    ) -> Result<(), CompileError> {
        let start_index = self.get_next_index();
        self.push_loop_context(false, Vec::new(), None);
        self.compile_statement_items(body_items)?;
        let continue_index = self.get_next_index();
        let condition_operand = self.compile_expression(condition_expr)?;
        self.emit_instruction(Instruction::JumpIfTrue {
            condition_operand,
            target_index: start_index,
        });
        self.finish_loop_context(continue_index);
        Ok(())
    }

    fn compile_for_statement(
        &mut self,
        init_items: &[ExprNode],
        condition_items: &[ExprNode],
        step_items: &[ExprNode],
        body_items: &[StmtNode],
    ) -> Result<(), CompileError> {
        for init_expr in init_items {
            self.compile_discarded_expression(init_expr)?;
        }
        let start_index = self.get_next_index();
        let mut exit_jump_items = Vec::new();
        if let Some((last_condition, earlier_condition_items)) = condition_items.split_last() {
            for earlier_condition in earlier_condition_items {
                self.compile_discarded_expression(earlier_condition)?;
            }
            let condition_operand = self.compile_expression(last_condition)?;
            exit_jump_items.push(self.emit_instruction(Instruction::JumpIfFalse {
                condition_operand,
                target_index: 0,
            }));
        }
        self.push_loop_context(false, exit_jump_items, None);
        self.compile_statement_items(body_items)?;
        let continue_index = self.get_next_index();
        for step_expr in step_items {
            self.compile_discarded_expression(step_expr)?;
        }
        self.emit_instruction(Instruction::Jump {
            target_index: start_index,
        });
        self.finish_loop_context(continue_index);
        Ok(())
    }

    fn compile_switch_statement(
        &mut self,
        subject_expr: &ExprNode,
        case_items: &[nphp_syntax::syntax_tree::SwitchCase],
    ) -> Result<(), CompileError> {
        let subject_operand = self.compile_expression(subject_expr)?;
        // The subject is read once, even if it is a variable that a case
        // body changes.
        let subject_slot = match subject_operand {
            Operand::Temporary(temporary_slot) => temporary_slot,
            _ => {
                let subject_slot = self.allocate_temporary();
                self.emit_instruction(Instruction::Copy {
                    value_operand: subject_operand,
                    result_slot: subject_slot,
                });
                subject_slot
            }
        };
        let mut body_jump_items = Vec::new();
        for case_item in case_items {
            match &case_item.case_condition {
                Some(case_expr) => {
                    let case_operand = self.compile_expression(case_expr)?;
                    let match_slot = self.allocate_temporary();
                    self.emit_instruction(Instruction::Binary {
                        binary_operator: BinaryOperator::Equal,
                        left_operand: Operand::Temporary(subject_slot),
                        right_operand: case_operand,
                        result_slot: match_slot,
                    });
                    body_jump_items.push(Some(self.emit_instruction(Instruction::JumpIfTrue {
                        condition_operand: Operand::Temporary(match_slot),
                        target_index: 0,
                    })));
                }
                None => body_jump_items.push(None),
            }
        }
        let fallback_jump = self.emit_instruction(Instruction::Jump { target_index: 0 });
        self.push_loop_context(
            true,
            Vec::new(),
            Some(Instruction::ReleaseTemporary {
                temporary_slot: subject_slot,
            }),
        );
        let mut default_index = None;
        for (case_item, body_jump) in case_items.iter().zip(body_jump_items) {
            match body_jump {
                Some(body_jump) => self.patch_jump_here(body_jump),
                None => default_index = Some(self.get_next_index()),
            }
            self.compile_statement_items(&case_item.body_items)?;
        }
        let end_index = self.get_next_index();
        self.patch_jump(fallback_jump, default_index.unwrap_or(end_index));
        self.finish_loop_context(end_index);
        // The end of the `switch` (also reached by `break`) frees the
        // subject, as php-src's `FREE` does.
        self.emit_instruction(Instruction::ReleaseTemporary {
            temporary_slot: subject_slot,
        });
        Ok(())
    }

    /// `break` / `continue`, with an optional level (`break 2`).
    fn compile_loop_jump(
        &mut self,
        keyword_text: &str,
        level_expr: Option<&ExprNode>,
        source_span: SourceSpan,
    ) -> Result<(), CompileError> {
        let jump_level = match level_expr.map(|level_expr| &level_expr.expr_kind) {
            None => 1,
            Some(ExprKind::Int(level_value)) if *level_value >= 1 => *level_value as usize,
            Some(ExprKind::Int(_)) => {
                return Err(self.make_fatal_error(
                    format!("'{keyword_text}' operator accepts only positive integers"),
                    source_span,
                ));
            }
            Some(_) => {
                return Err(self.make_fatal_error(
                    format!(
                        "'{keyword_text}' operator with non-integer operand is no longer supported"
                    ),
                    source_span,
                ));
            }
        };
        if self.loop_context_items.is_empty() {
            return Err(self.make_fatal_error(
                format!("'{keyword_text}' not in the 'loop' or 'switch' context"),
                source_span,
            ));
        }
        if jump_level > self.loop_context_items.len() {
            let level_word = if jump_level == 1 { "level" } else { "levels" };
            return Err(self.make_fatal_error(
                format!("Cannot '{keyword_text}' {jump_level} {level_word}"),
                source_span,
            ));
        }
        let context_index = self.loop_context_items.len() - jump_level;
        if self
            .finally_loop_depth_items
            .last()
            .is_some_and(|loop_depth| context_index < *loop_depth)
        {
            return Err(self.make_fatal_error(
                "jump out of a finally block is disallowed".to_string(),
                source_span,
            ));
        }
        let is_continue = keyword_text == "continue";
        if is_continue && self.loop_context_items[context_index].is_switch {
            // PHP warns at compile time and treats it as `break`.
            return Err(self
                .make_unsupported_error("\"continue\" targeting switch".to_string(), source_span));
        }
        // The loops left on the way free what they hold.
        for loop_position in (context_index + 1..self.loop_context_items.len()).rev() {
            if let Some(release_instruction) = self.loop_context_items[loop_position]
                .release_instruction
                .clone()
            {
                self.emit_instruction(release_instruction);
            }
        }
        // Leaving `try` blocks that have `finally`: run those first.
        let jump_index = if self.open_finally_items.len()
            > self.loop_context_items[context_index].finally_depth
        {
            let region_index = *self.open_finally_items.last().expect("checked above");
            self.emit_instruction(Instruction::JumpViaFinally {
                region_index,
                target_index: 0,
            })
        } else {
            self.emit_instruction(Instruction::Jump { target_index: 0 })
        };
        let loop_context = &mut self.loop_context_items[context_index];
        if is_continue {
            loop_context.continue_jump_items.push(jump_index);
        } else {
            loop_context.break_jump_items.push(jump_index);
        }
        Ok(())
    }

    /// Ends the innermost loop: its `break`s jump here, its `continue`s to
    /// `continue_index`.
    fn finish_loop_context(&mut self, continue_index: u32) {
        let loop_context = self.loop_context_items.pop().expect("a loop is open");
        for break_jump in loop_context.break_jump_items {
            self.patch_jump_here(break_jump);
        }
        for continue_jump in loop_context.continue_jump_items {
            self.patch_jump(continue_jump, continue_index);
        }
    }

    /// An expression whose value isn't used (an expression statement).
    fn compile_discarded_expression(&mut self, expr_node: &ExprNode) -> Result<(), CompileError> {
        let release_mark = self.hidden_slot_items.len();
        self.current_line = self.find_line_number(expr_node.source_span);
        match &expr_node.expr_kind {
            ExprKind::Assign {
                target_expr,
                value_expr,
            } => {
                self.compile_assignment(target_expr, value_expr, None)?;
            }
            ExprKind::IncDec {
                inc_dec_op,
                operand_expr,
            } => self.compile_step(*inc_dec_op, operand_expr, None)?,
            ExprKind::AssignRef {
                target_expr,
                value_expr,
            } if is_named_variable(target_expr) => {
                self.compile_named_reference_assignment(target_expr, value_expr, None)?;
            }
            ExprKind::AssignRef {
                target_expr,
                value_expr,
            } => {
                let store_target = self.compile_store_target(
                    target_expr,
                    "assignment by reference to this expression",
                )?;
                let reference_source = self.compile_reference_source(value_expr)?;
                self.current_line = self.find_line_number(expr_node.source_span);
                self.emit_instruction(Instruction::AssignReference {
                    store_target,
                    reference_source,
                });
            }
            ExprKind::Call { .. } => {
                self.compile_call(expr_node, None)?;
            }
            ExprKind::MethodCall { .. } if !has_nullsafe_link(expr_node) => {
                self.compile_method_call(expr_node, None)?;
            }
            ExprKind::StaticCall { .. } => self.compile_static_call(expr_node, None)?,
            // `(void) f()` uses the result, so `#[\NoDiscard]` doesn't warn.
            ExprKind::Cast {
                cast_kind: CastKind::Void,
                operand_expr,
            } => {
                let value_operand = self.compile_expression(operand_expr)?;
                if let Operand::Temporary(temporary_slot) = value_operand {
                    self.emit_instruction(Instruction::ReleaseTemporary { temporary_slot });
                }
            }
            _ => {
                if let Operand::Temporary(temporary_slot) = self.compile_expression(expr_node)? {
                    self.emit_instruction(Instruction::ReleaseTemporary { temporary_slot });
                }
            }
        }
        self.release_hidden_slots(release_mark);
        Ok(())
    }

    /// Compiles an expression and returns where its value is.
    fn compile_expression(&mut self, expr_node: &ExprNode) -> Result<Operand, CompileError> {
        self.current_line = self.find_line_number(expr_node.source_span);
        let span = expr_node.source_span;
        Ok(match &expr_node.expr_kind {
            ExprKind::Variable(variable_name) => {
                if variable_name.get_byte_slice() == b"this" {
                    self.compiled_function.uses_this = true;
                    let result_slot = self.allocate_temporary();
                    self.emit_instruction(Instruction::FetchThis { result_slot });
                    return Ok(Operand::Temporary(result_slot));
                }
                if variable_name.get_byte_slice() == b"GLOBALS" {
                    let result_slot = self.allocate_temporary();
                    self.emit_instruction(Instruction::FetchGlobalsArray { result_slot });
                    return Ok(Operand::Temporary(result_slot));
                }
                self.check_response_header_read(variable_name.get_byte_slice());
                Operand::Variable(self.get_variable_slot(variable_name.get_byte_slice()))
            }
            ExprKind::Int(int_value) => self.add_constant(ConstantValue::Int(*int_value)),
            ExprKind::Float(float_value) => self.add_constant(ConstantValue::Float(*float_value)),
            ExprKind::String(string_value) => {
                self.add_constant(ConstantValue::String(string_value.get_byte_slice().into()))
            }
            ExprKind::Name(name_node) => self.compile_constant_name(name_node)?,
            ExprKind::VariableVariable(name_expr) => {
                let name_operand = self.compile_expression(name_expr)?;
                self.current_line = self.find_line_number(span);
                let result_slot = self.allocate_temporary();
                self.emit_instruction(Instruction::FetchVariableVariable {
                    name_operand,
                    is_quiet: false,
                    is_name_quiet: false,
                    is_global_lookup: false,
                    result_slot,
                });
                Operand::Temporary(result_slot)
            }
            ExprKind::Eval(code_expr) => {
                let code_operand = self.compile_expression(code_expr)?;
                self.current_line = self.find_line_number(span);
                let result_slot = self.allocate_temporary();
                self.emit_instruction(Instruction::Eval {
                    code_operand,
                    result_slot,
                });
                Operand::Temporary(result_slot)
            }
            ExprKind::Yield {
                key_expr,
                value_expr,
            } => {
                self.check_yield_place(span)?;
                let key_operand = match key_expr {
                    Some(key_expr) => Some(self.compile_expression(key_expr)?),
                    None => None,
                };
                let value_operand = match value_expr {
                    Some(value_expr) => Some(self.compile_expression(value_expr)?),
                    None => None,
                };
                self.current_line = self.find_line_number(span);
                let result_slot = self.allocate_temporary();
                self.emit_instruction(Instruction::Yield {
                    key_operand,
                    value_operand,
                    result_slot,
                });
                Operand::Temporary(result_slot)
            }
            ExprKind::YieldFrom(source_expr) => {
                self.check_yield_place(span)?;
                let source_operand = self.compile_expression(source_expr)?;
                self.current_line = self.find_line_number(span);
                let result_slot = self.allocate_temporary();
                self.emit_instruction(Instruction::YieldFrom {
                    source_operand,
                    result_slot,
                });
                Operand::Temporary(result_slot)
            }
            ExprKind::Throw(thrown_expr) => {
                let value_operand = self.compile_expression(thrown_expr)?;
                self.current_line = self.find_line_number(span);
                self.emit_instruction(Instruction::Throw { value_operand });
                // `throw` as an expression never produces a value.
                self.add_constant(ConstantValue::Null)
            }
            ExprKind::MagicConst(magic_const) => self.compile_magic_constant(*magic_const, span),
            ExprKind::Unary {
                unary_op,
                operand_expr,
            } => self.compile_unary_expression(*unary_op, operand_expr)?,
            ExprKind::Binary {
                binary_op,
                left_expr,
                right_expr,
            } => self.compile_binary_expression(*binary_op, left_expr, right_expr, span)?,
            ExprKind::Assign {
                target_expr,
                value_expr,
            } => {
                let release_mark = self.hidden_slot_items.len();
                let result_slot = self.allocate_temporary();
                self.compile_assignment(target_expr, value_expr, Some(result_slot))?;
                self.release_hidden_slots(release_mark);
                Operand::Temporary(result_slot)
            }
            ExprKind::CompoundAssign {
                binary_op,
                target_expr,
                value_expr,
            } => {
                let release_mark = self.hidden_slot_items.len();
                let result_operand =
                    self.compile_compound_assignment(*binary_op, target_expr, value_expr)?;
                self.release_hidden_slots(release_mark);
                result_operand
            }
            ExprKind::IncDec {
                inc_dec_op,
                operand_expr,
            } => {
                let release_mark = self.hidden_slot_items.len();
                let result_slot = self.allocate_temporary();
                self.compile_step(*inc_dec_op, operand_expr, Some(result_slot))?;
                self.release_hidden_slots(release_mark);
                Operand::Temporary(result_slot)
            }
            ExprKind::ArrayDim { .. }
            | ExprKind::PropertyFetch { .. }
            | ExprKind::MethodCall { .. } => {
                self.compile_chain_expression(expr_node, FetchMode::Read)?
            }
            ExprKind::StaticCall { .. } => {
                let result_slot = self.allocate_temporary();
                self.compile_static_call(expr_node, Some(result_slot))?;
                Operand::Temporary(result_slot)
            }
            ExprKind::StaticPropertyFetch {
                class_expr,
                property_expr,
            } => self.compile_static_property_fetch(
                class_expr,
                property_expr,
                FetchMode::Read,
                expr_node,
            )?,
            ExprKind::ClassConstFetch {
                class_expr,
                const_name,
            } => self.compile_class_constant_fetch(class_expr, const_name, expr_node)?,
            ExprKind::New {
                new_class,
                arg_items,
            } => self.compile_new_expression(new_class, arg_items.as_ref(), expr_node)?,
            ExprKind::InstanceOf {
                operand_expr,
                class_expr,
            } => self.compile_instanceof_expression(operand_expr, class_expr)?,
            ExprKind::Clone {
                operand_expr,
                with_expr,
            } => {
                let value_operand = self.compile_expression(operand_expr)?;
                let with_operand = match with_expr {
                    Some(with_expr) => Some(self.compile_expression(with_expr)?),
                    None => None,
                };
                self.current_line = self.find_line_number(span);
                let result_slot = self.allocate_temporary();
                self.emit_instruction(Instruction::CloneObject {
                    value_operand,
                    with_operand,
                    result_slot,
                });
                Operand::Temporary(result_slot)
            }
            ExprKind::Array { array_items, .. } => self.compile_array_literal(array_items)?,
            ExprKind::Include {
                include_kind,
                path_expr,
            } => {
                let path_operand = self.compile_expression(path_expr)?;
                self.current_line = self.find_line_number(span);
                let result_slot = self.allocate_temporary();
                self.emit_instruction(Instruction::Include {
                    include_kind: match include_kind {
                        SyntaxIncludeKind::Include => IncludeKind::Include,
                        SyntaxIncludeKind::IncludeOnce => IncludeKind::IncludeOnce,
                        SyntaxIncludeKind::Require => IncludeKind::Require,
                        SyntaxIncludeKind::RequireOnce => IncludeKind::RequireOnce,
                    },
                    path_operand,
                    result_slot,
                });
                Operand::Temporary(result_slot)
            }
            ExprKind::Interpolated(string_part_items) => {
                self.compile_interpolated_string(string_part_items)?
            }
            // `` `command` `` is a call to the global `shell_exec()`
            // (php-src's `zend_compile_shell_exec()`).
            ExprKind::ShellExec(string_part_items) => {
                let call_line = self.find_line_number(span);
                self.script_state
                    .borrow_mut()
                    .compile_diagnostic_items
                    .push(CompileDiagnostic {
                        is_deprecation: true,
                        diagnostic_message:
                            "The backtick (`) operator is deprecated, use shell_exec() instead"
                                .to_string(),
                        line_number: call_line,
                    });
                self.current_line = call_line;
                let name_index =
                    self.add_constant_index(ConstantValue::String(b"shell_exec".as_slice().into()));
                self.emit_instruction(Instruction::InitCall {
                    name_index,
                    fallback_index: None,
                });
                let value_operand = self.compile_interpolated_string(string_part_items)?;
                self.current_line = call_line;
                self.emit_instruction(Instruction::SendValue {
                    value_operand,
                    value_source: ValueSource::Expression,
                    name_index: None,
                });
                let result_slot = self.allocate_temporary();
                self.emit_instruction(Instruction::DoCall {
                    result_slot: Some(result_slot),
                });
                Operand::Temporary(result_slot)
            }
            ExprKind::List(_) => {
                return Err(self.make_fatal_error(
                    "Cannot use list() as standalone expression".to_string(),
                    span,
                ));
            }
            ExprKind::AssignRef {
                target_expr,
                value_expr,
            } if is_named_variable(target_expr) => {
                let result_slot = self.allocate_temporary();
                self.compile_named_reference_assignment(
                    target_expr,
                    value_expr,
                    Some(result_slot),
                )?;
                Operand::Temporary(result_slot)
            }
            // The value is the reference's, read after the assignment (a
            // destructor it runs may change the target).
            ExprKind::AssignRef {
                target_expr,
                value_expr,
            } => {
                let release_mark = self.hidden_slot_items.len();
                let store_target = self.compile_store_target(
                    target_expr,
                    "assignment by reference to this expression",
                )?;
                let reference_source = self.compile_reference_source(value_expr)?;
                self.current_line = self.find_line_number(span);
                let reference_slot = self.bind_reference_slot(reference_source);
                self.emit_instruction(Instruction::AssignReference {
                    store_target,
                    reference_source: ReferenceSource::Variable(reference_slot),
                });
                let result_slot = self.allocate_temporary();
                self.emit_instruction(Instruction::Copy {
                    value_operand: Operand::Variable(reference_slot),
                    result_slot,
                });
                self.release_hidden_slots(release_mark);
                Operand::Temporary(result_slot)
            }
            ExprKind::Ternary {
                condition_expr,
                then_expr,
                else_expr,
            } => {
                self.compile_ternary_expression(condition_expr, then_expr.as_deref(), else_expr)?
            }
            ExprKind::Cast {
                cast_kind,
                operand_expr,
            } => {
                let cast_target = match cast_kind {
                    CastKind::Bool => CastTarget::Bool,
                    CastKind::Int => CastTarget::Int,
                    CastKind::Float => CastTarget::Float,
                    CastKind::String => CastTarget::String,
                    CastKind::Array => CastTarget::Array,
                    CastKind::Object => CastTarget::Object,
                    other_kind => {
                        return Err(
                            self.make_unsupported_error(format!("the {other_kind:?} cast"), span)
                        );
                    }
                };
                let value_operand = self.compile_expression(operand_expr)?;
                let result_slot = self.allocate_temporary();
                self.emit_instruction(Instruction::Cast {
                    cast_target,
                    value_operand,
                    result_slot,
                });
                Operand::Temporary(result_slot)
            }
            ExprKind::Isset(isset_expr_items) => self.compile_isset_expression(isset_expr_items)?,
            ExprKind::Empty(empty_expr) => {
                let result_slot = self.allocate_temporary();
                if is_globals_variable(empty_expr) {
                    // `empty($GLOBALS)` is always false.
                    let false_operand = self.add_constant(ConstantValue::Bool(false));
                    self.emit_instruction(Instruction::Copy {
                        value_operand: false_operand,
                        result_slot,
                    });
                } else if let ExprKind::Variable(variable_name) = &empty_expr.expr_kind
                    && variable_name.get_byte_slice() != b"this"
                {
                    let variable_slot = self.get_variable_slot(variable_name.get_byte_slice());
                    self.emit_instruction(Instruction::EmptyVariable {
                        variable_slot,
                        result_slot,
                    });
                } else {
                    // `empty($a['x'])` reads without warnings.
                    let value_operand = self.compile_quiet_expression(empty_expr)?;
                    self.mark_dimension_check(value_operand, FetchMode::EmptyCheck);
                    self.emit_instruction(Instruction::EmptyValue {
                        value_operand,
                        result_slot,
                    });
                }
                Operand::Temporary(result_slot)
            }
            ExprKind::Print(print_expr) => {
                let value_operand = self.compile_expression(print_expr)?;
                let result_slot = self.allocate_temporary();
                self.emit_instruction(Instruction::Print {
                    value_operand,
                    result_slot,
                });
                Operand::Temporary(result_slot)
            }
            ExprKind::Exit(exit_expr) => {
                let value_operand = match exit_expr {
                    Some(exit_expr) => Some(self.compile_expression(exit_expr)?),
                    None => None,
                };
                self.emit_instruction(Instruction::Exit { value_operand });
                self.add_constant(ConstantValue::Null)
            }
            ExprKind::Call { .. } => {
                let result_slot = self.allocate_temporary();
                self.compile_call(expr_node, Some(result_slot))?;
                Operand::Temporary(result_slot)
            }
            ExprKind::Match {
                subject_expr,
                arm_items,
            } => self.compile_match_expression(subject_expr, arm_items, span)?,
            ExprKind::Closure(closure_node) => {
                self.compile_closure_expression(closure_node, span)?
            }
            ExprKind::ArrowFn(arrow_fn) => self.compile_arrow_function(arrow_fn, span)?,
            other_kind => {
                return Err(self.make_unsupported_error(describe_expression_kind(other_kind), span));
            }
        })
    }

    fn compile_constant_name(&mut self, name_node: &NameNode) -> Result<Operand, CompileError> {
        let name_bytes = name_node.name_text.get_byte_slice();
        let plain_name = match name_node.name_kind {
            NameKind::Unqualified => Some(name_bytes),
            NameKind::FullyQualified if !name_bytes[1..].contains(&b'\\') => Some(&name_bytes[1..]),
            _ => None,
        };
        if let Some(plain_name) = plain_name {
            match plain_name.to_ascii_lowercase().as_slice() {
                b"true" => return Ok(self.add_constant(ConstantValue::Bool(true))),
                b"false" => return Ok(self.add_constant(ConstantValue::Bool(false))),
                b"null" => return Ok(self.add_constant(ConstantValue::Null)),
                _ => {}
            }
            // php-src registers it for the file being compiled only.
            if plain_name == b"__COMPILER_HALT_OFFSET__"
                && let Some(halt_offset) = self.script_state.borrow().halt_offset
            {
                return Ok(self.add_constant(ConstantValue::Int(i64::from(halt_offset))));
            }
        }
        let (constant_name, fallback_name) = self.resolve_used_name(name_node, false);
        let name_index = self.add_constant_index(ConstantValue::String(constant_name.into()));
        let fallback_index = fallback_name.map(|fallback_name| {
            self.add_constant_index(ConstantValue::String(fallback_name.into()))
        });
        let result_slot = self.allocate_temporary();
        self.emit_instruction(Instruction::FetchConstant {
            name_index,
            fallback_index,
            result_slot,
        });
        Ok(Operand::Temporary(result_slot))
    }

    fn compile_magic_constant(
        &mut self,
        magic_const: MagicConst,
        source_span: SourceSpan,
    ) -> Operand {
        let constant_value = match magic_const {
            MagicConst::Line => ConstantValue::Int(i64::from(self.find_line_number(source_span))),
            MagicConst::File | MagicConst::Dir => {
                let result_slot = self.allocate_temporary();
                self.emit_instruction(Instruction::FetchUnitPath {
                    is_directory: magic_const == MagicConst::Dir,
                    result_slot,
                });
                return Operand::Temporary(result_slot);
            }
            MagicConst::Function | MagicConst::Method if self.is_closure => {
                let result_slot = self.allocate_temporary();
                self.emit_instruction(Instruction::FetchClosureName { result_slot });
                return Operand::Temporary(result_slot);
            }
            MagicConst::Function => {
                ConstantValue::String(self.compiled_function.function_name.clone())
            }
            MagicConst::Class => {
                if self
                    .class_context
                    .as_ref()
                    .is_some_and(|class_context| class_context.is_runtime_name)
                {
                    // In a trait: the class that uses it.
                    let result_slot = self.allocate_temporary();
                    self.emit_instruction(Instruction::FetchClassName {
                        class_reference: ClassReference::SelfClass,
                        result_slot,
                    });
                    return Operand::Temporary(result_slot);
                }
                ConstantValue::String(
                    self.class_context
                        .as_ref()
                        .map(|class_context| class_context.class_name.as_slice())
                        .unwrap_or_default()
                        .into(),
                )
            }
            MagicConst::Property => ConstantValue::String(
                self.class_context
                    .as_ref()
                    .map(|class_context| class_context.property_name.as_slice())
                    .unwrap_or_default()
                    .into(),
            ),
            MagicConst::Trait => ConstantValue::String(
                self.class_context
                    .as_ref()
                    .map(|class_context| class_context.trait_name.as_slice())
                    .unwrap_or_default()
                    .into(),
            ),
            MagicConst::Method => ConstantValue::String(self.get_display_name().into()),
            MagicConst::Namespace => ConstantValue::String(
                self.script_state
                    .borrow()
                    .name_context
                    .namespace_name
                    .as_slice()
                    .into(),
            ),
            // Outside any class these are empty.
        };
        self.add_constant(constant_value)
    }

    fn compile_unary_expression(
        &mut self,
        unary_op: UnaryOp,
        operand_expr: &ExprNode,
    ) -> Result<Operand, CompileError> {
        if unary_op == UnaryOp::Silence {
            self.emit_instruction(Instruction::BeginSilence);
            let value_operand = self.compile_expression(operand_expr)?;
            // Read the value inside the silenced region, so that an
            // undefined variable doesn't warn.
            let result_slot = self.allocate_temporary();
            self.emit_instruction(Instruction::Copy {
                value_operand,
                result_slot,
            });
            self.emit_instruction(Instruction::EndSilence);
            return Ok(Operand::Temporary(result_slot));
        }
        let value_operand = self.compile_expression(operand_expr)?;
        let result_slot = self.allocate_temporary();
        let unary_operator = match unary_op {
            UnaryOp::Not => UnaryOperator::BoolNot,
            UnaryOp::Neg => UnaryOperator::Negate,
            UnaryOp::Plus => UnaryOperator::Identity,
            UnaryOp::BitNot => UnaryOperator::BitNot,
            UnaryOp::Silence => unreachable!("handled above"),
        };
        self.emit_instruction(Instruction::Unary {
            unary_operator,
            value_operand,
            result_slot,
        });
        Ok(Operand::Temporary(result_slot))
    }

    fn compile_binary_expression(
        &mut self,
        binary_op: BinaryOp,
        left_expr: &ExprNode,
        right_expr: &ExprNode,
        source_span: SourceSpan,
    ) -> Result<Operand, CompileError> {
        match binary_op {
            BinaryOp::And | BinaryOp::LogicalAnd => {
                return self.compile_short_circuit(left_expr, right_expr, false);
            }
            BinaryOp::Or | BinaryOp::LogicalOr => {
                return self.compile_short_circuit(left_expr, right_expr, true);
            }
            BinaryOp::Coalesce => return self.compile_coalesce_expression(left_expr, right_expr),
            BinaryOp::Pipe => {
                return self.compile_pipe_expression(left_expr, right_expr, source_span);
            }
            _ => {}
        }
        let left_operand = self.compile_expression(left_expr)?;
        let right_operand = self.compile_expression(right_expr)?;
        self.current_line = self.find_line_number(source_span);
        let (binary_operator, is_swapped) = match binary_op {
            BinaryOp::Add => (BinaryOperator::Add, false),
            BinaryOp::Sub => (BinaryOperator::Subtract, false),
            BinaryOp::Mul => (BinaryOperator::Multiply, false),
            BinaryOp::Div => (BinaryOperator::Divide, false),
            BinaryOp::Mod => (BinaryOperator::Modulo, false),
            BinaryOp::Pow => (BinaryOperator::Power, false),
            BinaryOp::Concat => (BinaryOperator::Concat, false),
            BinaryOp::Shl => (BinaryOperator::ShiftLeft, false),
            BinaryOp::Shr => (BinaryOperator::ShiftRight, false),
            BinaryOp::BitAnd => (BinaryOperator::BitAnd, false),
            BinaryOp::BitOr => (BinaryOperator::BitOr, false),
            BinaryOp::BitXor => (BinaryOperator::BitXor, false),
            BinaryOp::LogicalXor => (BinaryOperator::LogicalXor, false),
            BinaryOp::Equal => (BinaryOperator::Equal, false),
            BinaryOp::NotEqual => (BinaryOperator::NotEqual, false),
            BinaryOp::Identical => (BinaryOperator::Identical, false),
            BinaryOp::NotIdentical => (BinaryOperator::NotIdentical, false),
            BinaryOp::Less => (BinaryOperator::Less, false),
            BinaryOp::LessEqual => (BinaryOperator::LessEqual, false),
            // PHP computes `a > b` as `b < a` (after evaluating a, then b).
            BinaryOp::Greater => (BinaryOperator::Less, true),
            BinaryOp::GreaterEqual => (BinaryOperator::LessEqual, true),
            BinaryOp::Spaceship => (BinaryOperator::Spaceship, false),
            BinaryOp::And
            | BinaryOp::Or
            | BinaryOp::LogicalAnd
            | BinaryOp::LogicalOr
            | BinaryOp::Coalesce
            | BinaryOp::Pipe => unreachable!("handled above"),
        };
        let (left_operand, right_operand) = if is_swapped {
            (right_operand, left_operand)
        } else {
            (left_operand, right_operand)
        };
        let result_slot = self.allocate_temporary();
        self.emit_instruction(Instruction::Binary {
            binary_operator,
            left_operand,
            right_operand,
            result_slot,
        });
        Ok(Operand::Temporary(result_slot))
    }

    /// `a && b` (or `a || b` when `is_or`): the result is a bool, and `b`
    /// is skipped when `a` decides it.
    fn compile_short_circuit(
        &mut self,
        left_expr: &ExprNode,
        right_expr: &ExprNode,
        is_or: bool,
    ) -> Result<Operand, CompileError> {
        let result_slot = self.allocate_temporary();
        let left_operand = self.compile_expression(left_expr)?;
        self.emit_instruction(Instruction::ToBool {
            value_operand: left_operand,
            result_slot,
        });
        let condition_operand = Operand::Temporary(result_slot);
        let skip_jump = self.emit_instruction(if is_or {
            Instruction::JumpIfTrue {
                condition_operand,
                target_index: 0,
            }
        } else {
            Instruction::JumpIfFalse {
                condition_operand,
                target_index: 0,
            }
        });
        let right_operand = self.compile_expression(right_expr)?;
        self.emit_instruction(Instruction::ToBool {
            value_operand: right_operand,
            result_slot,
        });
        self.patch_jump_here(skip_jump);
        Ok(Operand::Temporary(result_slot))
    }

    fn compile_coalesce_expression(
        &mut self,
        left_expr: &ExprNode,
        right_expr: &ExprNode,
    ) -> Result<Operand, CompileError> {
        let result_slot = self.allocate_temporary();
        let value_operand = self.compile_quiet_expression(left_expr)?;
        let coalesce_jump = self.emit_instruction(Instruction::CoalesceJump {
            value_operand,
            result_slot,
            end_index: 0,
        });
        let right_operand = self.compile_expression(right_expr)?;
        self.emit_instruction(Instruction::Copy {
            value_operand: right_operand,
            result_slot,
        });
        self.patch_jump_here(coalesce_jump);
        Ok(Operand::Temporary(result_slot))
    }

    /// The left side of `??`, or the inside of `isset()`/`empty()`:
    /// variables and array elements are read without "undefined"
    /// warnings.
    fn compile_quiet_expression(&mut self, expr_node: &ExprNode) -> Result<Operand, CompileError> {
        match &expr_node.expr_kind {
            ExprKind::VariableVariable(name_expr) => {
                let name_operand = self.compile_expression(name_expr)?;
                let result_slot = self.allocate_temporary();
                self.emit_instruction(Instruction::FetchVariableVariable {
                    name_operand,
                    is_quiet: true,
                    is_name_quiet: false,
                    is_global_lookup: false,
                    result_slot,
                });
                Ok(Operand::Temporary(result_slot))
            }
            ExprKind::Variable(variable_name)
                if !matches!(variable_name.get_byte_slice(), b"this" | b"GLOBALS") =>
            {
                Ok(Operand::Variable(
                    self.get_variable_slot(variable_name.get_byte_slice()),
                ))
            }
            ExprKind::ArrayDim {
                index_expr: Some(_),
                ..
            }
            | ExprKind::PropertyFetch { .. } => {
                self.compile_chain_expression(expr_node, FetchMode::Quiet)
            }
            ExprKind::StaticPropertyFetch {
                class_expr,
                property_expr,
            } => self.compile_static_property_fetch(
                class_expr,
                property_expr,
                FetchMode::Quiet,
                expr_node,
            ),
            _ => self.compile_expression(expr_node),
        }
    }

    /// `match ($x) { 1, 2 => 'a', default => 'b' }`: each condition is
    /// compared with `===`, in order; the default arm comes last whatever
    /// its position, and no match throws `UnhandledMatchError`.
    fn compile_match_expression(
        &mut self,
        subject_expr: &ExprNode,
        arm_items: &[MatchArm],
        source_span: SourceSpan,
    ) -> Result<Operand, CompileError> {
        let default_items: Vec<&MatchArm> = arm_items
            .iter()
            .filter(|match_arm| match_arm.condition_items.is_none())
            .collect();
        if default_items.len() > 1 {
            return Err(self.make_fatal_error(
                "Match expressions may only contain one default arm".to_string(),
                default_items[1].source_span,
            ));
        }
        let subject_operand = self.compile_expression(subject_expr)?;
        let subject_slot = self.allocate_temporary();
        self.emit_instruction(Instruction::Copy {
            value_operand: subject_operand,
            result_slot: subject_slot,
        });
        let result_slot = self.allocate_temporary();
        let mut end_jump_items = Vec::new();
        for match_arm in arm_items {
            let Some(condition_items) = &match_arm.condition_items else {
                continue;
            };
            let mut body_jump_items = Vec::new();
            for condition_expr in condition_items {
                let condition_operand = self.compile_expression(condition_expr)?;
                let compare_slot = self.allocate_temporary();
                self.emit_instruction(Instruction::Binary {
                    binary_operator: BinaryOperator::Identical,
                    left_operand: Operand::Temporary(subject_slot),
                    right_operand: condition_operand,
                    result_slot: compare_slot,
                });
                body_jump_items.push(self.emit_instruction(Instruction::JumpIfTrue {
                    condition_operand: Operand::Temporary(compare_slot),
                    target_index: 0,
                }));
            }
            let next_jump = self.emit_instruction(Instruction::Jump { target_index: 0 });
            for body_jump in body_jump_items {
                self.patch_jump_here(body_jump);
            }
            let body_operand = self.compile_expression(&match_arm.body_expr)?;
            self.emit_instruction(Instruction::Copy {
                value_operand: body_operand,
                result_slot,
            });
            end_jump_items.push(self.emit_instruction(Instruction::Jump { target_index: 0 }));
            self.patch_jump_here(next_jump);
        }
        match default_items.first() {
            Some(default_arm) => {
                let body_operand = self.compile_expression(&default_arm.body_expr)?;
                self.emit_instruction(Instruction::Copy {
                    value_operand: body_operand,
                    result_slot,
                });
            }
            None => {
                self.current_line = self.find_line_number(source_span);
                self.emit_instruction(Instruction::ThrowUnhandledMatch {
                    value_operand: Operand::Temporary(subject_slot),
                });
            }
        }
        for end_jump in end_jump_items {
            self.patch_jump_here(end_jump);
        }
        Ok(Operand::Temporary(result_slot))
    }

    fn compile_ternary_expression(
        &mut self,
        condition_expr: &ExprNode,
        then_expr: Option<&ExprNode>,
        else_expr: &ExprNode,
    ) -> Result<Operand, CompileError> {
        let result_slot = self.allocate_temporary();
        let condition_operand = self.compile_expression(condition_expr)?;
        let end_jump = match then_expr {
            Some(then_expr) => {
                let else_jump = self.emit_instruction(Instruction::JumpIfFalse {
                    condition_operand,
                    target_index: 0,
                });
                let then_operand = self.compile_expression(then_expr)?;
                self.emit_instruction(Instruction::Copy {
                    value_operand: then_operand,
                    result_slot,
                });
                let end_jump = self.emit_instruction(Instruction::Jump { target_index: 0 });
                self.patch_jump_here(else_jump);
                end_jump
            }
            None => {
                // `a ?: b`: a itself when it is truthy.
                self.emit_instruction(Instruction::Copy {
                    value_operand: condition_operand,
                    result_slot,
                });
                self.emit_instruction(Instruction::JumpIfTrue {
                    condition_operand: Operand::Temporary(result_slot),
                    target_index: 0,
                })
            }
        };
        let else_operand = self.compile_expression(else_expr)?;
        self.emit_instruction(Instruction::Copy {
            value_operand: else_operand,
            result_slot,
        });
        self.patch_jump_here(end_jump);
        Ok(Operand::Temporary(result_slot))
    }

    /// Makes the element read that produced `value_operand` (the last
    /// instruction, when it is one) an `isset()` or `empty()` check, so an
    /// `ArrayAccess` object is asked `offsetExists()` as PHP does.
    fn mark_dimension_check(&mut self, value_operand: Operand, check_mode: FetchMode) {
        if let Some(Instruction::FetchDimension {
            fetch_mode,
            result_slot,
            ..
        }) = self.compiled_function.instruction_items.last_mut()
            && *fetch_mode == FetchMode::Quiet
            && value_operand == Operand::Temporary(*result_slot)
        {
            *fetch_mode = check_mode;
        }
        // `empty($o->p)`: an internal class's own `has_property` handler
        // answers (php-src's `ISSET_ISEMPTY_PROP_OBJ`).
        if check_mode == FetchMode::EmptyCheck
            && let Some(Instruction::FetchProperty {
                fetch_mode,
                result_slot,
                ..
            }) = self.compiled_function.instruction_items.last_mut()
            && *fetch_mode == FetchMode::Quiet
            && value_operand == Operand::Temporary(*result_slot)
        {
            *fetch_mode = check_mode;
        }
    }

    fn compile_isset_expression(
        &mut self,
        isset_expr_items: &[ExprNode],
    ) -> Result<Operand, CompileError> {
        // isset($a, $b) is isset($a) && isset($b).
        let result_slot = self.allocate_temporary();
        let mut false_jump_items = Vec::new();
        for isset_expr in isset_expr_items {
            match &isset_expr.expr_kind {
                // `isset($GLOBALS)` is always true.
                ExprKind::Variable(_) if is_globals_variable(isset_expr) => {
                    let true_operand = self.add_constant(ConstantValue::Bool(true));
                    self.emit_instruction(Instruction::Copy {
                        value_operand: true_operand,
                        result_slot,
                    });
                }
                ExprKind::ArrayDim {
                    array_expr,
                    index_expr: None,
                } if is_globals_variable(array_expr) => {
                    return Err(self.make_fatal_error(
                        "Cannot use [] for reading".to_string(),
                        isset_expr.source_span,
                    ));
                }
                ExprKind::Variable(variable_name) if variable_name.get_byte_slice() != b"this" => {
                    let variable_slot = self.get_variable_slot(variable_name.get_byte_slice());
                    self.emit_instruction(Instruction::IssetVariable {
                        variable_slot,
                        result_slot,
                    });
                }
                ExprKind::Variable(_) => {
                    self.compiled_function.uses_this = true;
                    self.emit_instruction(Instruction::IssetThis { result_slot });
                }
                ExprKind::ArrayDim { .. } | ExprKind::StaticPropertyFetch { .. } => {
                    let value_operand = self.compile_quiet_expression(isset_expr)?;
                    self.mark_dimension_check(value_operand, FetchMode::IssetCheck);
                    self.emit_instruction(Instruction::IssetValue {
                        value_operand,
                        result_slot,
                    });
                }
                ExprKind::PropertyFetch { .. } => {
                    self.compile_isset_property(isset_expr, result_slot)?
                }
                ExprKind::VariableVariable(name_expr) => {
                    // isset() reads the name quietly too.
                    let name_operand = self.compile_quiet_expression(name_expr)?;
                    let fetch_slot = self.allocate_temporary();
                    self.emit_instruction(Instruction::FetchVariableVariable {
                        name_operand,
                        is_quiet: true,
                        is_name_quiet: true,
                        is_global_lookup: false,
                        result_slot: fetch_slot,
                    });
                    let value_operand = Operand::Temporary(fetch_slot);
                    self.emit_instruction(Instruction::IssetValue {
                        value_operand,
                        result_slot,
                    });
                }
                _ => {
                    return Err(self.make_fatal_error(
                        "Cannot use isset() on the result of an expression (you can use \"null !== expression\" instead)"
                            .to_string(),
                        isset_expr.source_span,
                    ));
                }
            }
            false_jump_items.push(self.emit_instruction(Instruction::JumpIfFalse {
                condition_operand: Operand::Temporary(result_slot),
                target_index: 0,
            }));
        }
        for false_jump in false_jump_items {
            self.patch_jump_here(false_jump);
        }
        Ok(Operand::Temporary(result_slot))
    }

    /// `target = value`, where the target is a variable, an array element
    /// or a destructuring pattern (`[$a, $b] = ...`).
    fn compile_assignment(
        &mut self,
        target_expr: &ExprNode,
        value_expr: &ExprNode,
        result_slot: Option<u32>,
    ) -> Result<(), CompileError> {
        if let ExprKind::Array {
            is_short: false, ..
        } = &target_expr.expr_kind
        {
            return Err(self.make_fatal_error(
                "Cannot assign to array(), use [] instead".to_string(),
                target_expr.source_span,
            ));
        }
        if let ExprKind::Array { array_items, .. } | ExprKind::List(array_items) =
            &target_expr.expr_kind
        {
            if has_reference_item(array_items)
                && !self.is_variable_path(value_expr)
                && !matches!(
                    value_expr.expr_kind,
                    ExprKind::Call { .. }
                        | ExprKind::MethodCall { .. }
                        | ExprKind::StaticCall { .. }
                )
            {
                return Err(self.make_fatal_error(
                    "Cannot assign reference to non referenceable value".to_string(),
                    value_expr.source_span,
                ));
            }
            if has_reference_item(array_items) {
                let release_mark = self.hidden_slot_items.len();
                let reference_source = self.compile_reference_source(value_expr)?;
                let source_slot = self.bind_reference_slot(reference_source);
                self.compile_reference_destructuring(
                    array_items,
                    matches!(target_expr.expr_kind, ExprKind::List(_)),
                    &ElementPath {
                        path_root: PathRoot::Variable(source_slot),
                        dimension_items: Vec::new(),
                    },
                    target_expr.source_span,
                )?;
                if let Some(result_slot) = result_slot {
                    self.emit_instruction(Instruction::Copy {
                        value_operand: Operand::Variable(source_slot),
                        result_slot,
                    });
                }
                self.release_hidden_slots(release_mark);
                return Ok(());
            }
            let value_operand = self.compile_expression(value_expr)?;
            let source_slot = self.allocate_temporary();
            self.emit_instruction(Instruction::Copy {
                value_operand,
                result_slot: source_slot,
            });
            self.compile_destructuring(
                array_items,
                matches!(target_expr.expr_kind, ExprKind::List(_)),
                source_slot,
                target_expr.source_span,
            )?;
            if let Some(result_slot) = result_slot {
                self.emit_instruction(Instruction::Copy {
                    value_operand: Operand::Temporary(source_slot),
                    result_slot,
                });
            }
            return Ok(());
        }
        let store_target =
            self.compile_store_target(target_expr, "assignment to this expression")?;
        let value_operand = self.compile_expression(value_expr)?;
        self.current_line = self.find_line_number(target_expr.source_span);
        self.store_operand(store_target, value_operand, result_slot);
        Ok(())
    }

    fn compile_compound_assignment(
        &mut self,
        binary_op: BinaryOp,
        target_expr: &ExprNode,
        value_expr: &ExprNode,
    ) -> Result<Operand, CompileError> {
        let store_target =
            self.compile_store_target(target_expr, "assignment to this expression")?;
        let result_slot = self.allocate_temporary();
        if binary_op == BinaryOp::Coalesce {
            let coalesce_jump = match &store_target {
                StoreTarget::Variable(variable_slot) => {
                    self.emit_instruction(Instruction::CoalesceAssignJump {
                        variable_slot: *variable_slot,
                        result_slot: Some(result_slot),
                        end_index: 0,
                    })
                }
                StoreTarget::Path(element_path) => {
                    let current_operand = self.compile_quiet_path_read(element_path)?;
                    self.emit_instruction(Instruction::CoalesceJump {
                        value_operand: current_operand,
                        result_slot,
                        end_index: 0,
                    })
                }
            };
            let value_operand = self.compile_expression(value_expr)?;
            self.store_operand(store_target, value_operand, Some(result_slot));
            self.patch_jump_here(coalesce_jump);
            return Ok(Operand::Temporary(result_slot));
        }
        let binary_operator = match binary_op {
            BinaryOp::Add => BinaryOperator::Add,
            BinaryOp::Sub => BinaryOperator::Subtract,
            BinaryOp::Mul => BinaryOperator::Multiply,
            BinaryOp::Div => BinaryOperator::Divide,
            BinaryOp::Mod => BinaryOperator::Modulo,
            BinaryOp::Pow => BinaryOperator::Power,
            BinaryOp::Concat => BinaryOperator::Concat,
            BinaryOp::Shl => BinaryOperator::ShiftLeft,
            BinaryOp::Shr => BinaryOperator::ShiftRight,
            BinaryOp::BitAnd => BinaryOperator::BitAnd,
            BinaryOp::BitOr => BinaryOperator::BitOr,
            BinaryOp::BitXor => BinaryOperator::BitXor,
            other_op => {
                return Err(self.make_unsupported_error(
                    format!("the {other_op:?}= operator"),
                    target_expr.source_span,
                ));
            }
        };
        let value_operand = self.compile_expression(value_expr)?;
        self.current_line = self.find_line_number(target_expr.source_span);
        match store_target {
            StoreTarget::Variable(variable_slot) => {
                self.emit_instruction(Instruction::CompoundAssign {
                    binary_operator,
                    variable_slot,
                    value_operand,
                    result_slot: Some(result_slot),
                });
            }
            StoreTarget::Path(element_path) => {
                self.emit_instruction(Instruction::CompoundAssignPath {
                    binary_operator,
                    element_path,
                    value_operand,
                    result_slot: Some(result_slot),
                });
            }
        }
        Ok(Operand::Temporary(result_slot))
    }

    /// Reads an element path without warnings, for `??=`.
    fn compile_quiet_path_read(
        &mut self,
        element_path: &ElementPath,
    ) -> Result<Operand, CompileError> {
        let mut container_operand = match element_path.path_root {
            PathRoot::Variable(variable_slot) => Operand::Variable(variable_slot),
            PathRoot::Property {
                object_operand,
                property_name,
            } => {
                let result_slot = self.allocate_temporary();
                self.emit_instruction(Instruction::FetchProperty {
                    object_operand,
                    property_name,
                    fetch_mode: FetchMode::Quiet,
                    result_slot,
                });
                Operand::Temporary(result_slot)
            }
            PathRoot::StaticProperty {
                class_reference,
                property_name_index,
            } => {
                let result_slot = self.allocate_temporary();
                self.emit_instruction(Instruction::FetchStaticProperty {
                    class_reference,
                    property_name_index,
                    fetch_mode: FetchMode::Quiet,
                    result_slot,
                });
                Operand::Temporary(result_slot)
            }
            PathRoot::DynamicStaticProperty {
                class_reference,
                name_operand,
            } => {
                let result_slot = self.allocate_temporary();
                self.emit_instruction(Instruction::FetchDynamicStaticProperty {
                    class_reference,
                    name_operand,
                    fetch_mode: FetchMode::Quiet,
                    result_slot,
                });
                Operand::Temporary(result_slot)
            }
        };
        for dimension_key in &element_path.dimension_items {
            let DimensionKey::Key(key_operand) = dimension_key else {
                return Err(CompileError::Fatal {
                    error_message: "Cannot use [] for reading".to_string(),
                    line_number: self.current_line,
                });
            };
            let result_slot = self.allocate_temporary();
            self.emit_instruction(Instruction::FetchDimension {
                container_operand,
                key_operand: *key_operand,
                fetch_mode: FetchMode::Quiet,
                result_slot,
            });
            container_operand = Operand::Temporary(result_slot);
        }
        Ok(container_operand)
    }

    /// Stores a value in a variable or an element path.
    fn store_operand(
        &mut self,
        store_target: StoreTarget,
        value_operand: Operand,
        result_slot: Option<u32>,
    ) {
        match store_target {
            StoreTarget::Variable(variable_slot) => {
                self.emit_instruction(Instruction::Assign {
                    variable_slot,
                    value_operand,
                    result_slot,
                });
            }
            StoreTarget::Path(element_path) => {
                self.emit_instruction(Instruction::AssignPath {
                    element_path,
                    value_operand,
                    result_slot,
                });
            }
        }
    }

    /// Whether an expression is `$var[...]...` (a place in a variable).
    fn is_variable_path(&self, expr_node: &ExprNode) -> bool {
        match &expr_node.expr_kind {
            ExprKind::Variable(variable_name) => variable_name.get_byte_slice() != b"this",
            ExprKind::VariableVariable(_) => true,
            ExprKind::ArrayDim { array_expr, .. } => self.is_variable_path(array_expr),
            // A property of a constant (`Suit::Hearts->value`) can only
            // be read.
            ExprKind::PropertyFetch { object_expr, .. } => {
                !has_nullsafe_link(expr_node)
                    && !matches!(
                        object_expr.expr_kind,
                        ExprKind::ClassConstFetch { .. }
                            | ExprKind::Name(_)
                            | ExprKind::String(_)
                            | ExprKind::Int(_)
                            | ExprKind::Float(_)
                            | ExprKind::Array { .. }
                    )
            }
            ExprKind::StaticPropertyFetch { .. } => true,
            _ => false,
        }
    }

    /// A place to store into: `$a`, or `$a[k1][k2][]`. Keys are evaluated
    /// left to right, before the value being stored.
    fn compile_store_target(
        &mut self,
        expr_node: &ExprNode,
        feature_name: &str,
    ) -> Result<StoreTarget, CompileError> {
        match &expr_node.expr_kind {
            ExprKind::Variable(variable_name)
                if !matches!(variable_name.get_byte_slice(), b"this" | b"GLOBALS") =>
            {
                // php-src's `zend_try_compile_cv()`: only a write
                // (`BP_VAR_W`) counts as an assignment, not `unset()`.
                if variable_name.get_byte_slice() == b"http_response_header"
                    && !feature_name.starts_with("unset")
                {
                    self.has_assigned_response_header = true;
                }
                Ok(StoreTarget::Variable(
                    self.get_variable_slot(variable_name.get_byte_slice()),
                ))
            }
            ExprKind::Variable(variable_name) if variable_name.get_byte_slice() == b"this" => {
                Err(self.make_fatal_error(
                    if feature_name.starts_with("unset") {
                        "Cannot unset $this".to_string()
                    } else {
                        "Cannot re-assign $this".to_string()
                    },
                    expr_node.source_span,
                ))
            }
            ExprKind::VariableVariable(name_expr) => {
                // Writes go through a hidden slot bound to the variable.
                let name_operand = self.compile_expression(name_expr)?;
                let hidden_name = format!("\0{}", self.compiled_function.variable_name_items.len());
                let variable_slot = self.get_variable_slot(hidden_name.as_bytes());
                self.emit_instruction(Instruction::BindVariableVariable {
                    name_operand,
                    is_global_lookup: false,
                    variable_slot,
                });
                self.hidden_slot_items.push(variable_slot);
                Ok(StoreTarget::Variable(variable_slot))
            }
            ExprKind::Variable(_) if is_globals_variable(expr_node) => Err(self.make_fatal_error(
                "$GLOBALS can only be modified using the $GLOBALS[$name] = $value syntax"
                    .to_string(),
                expr_node.source_span,
            )),
            // `$GLOBALS['x'] = ...` writes the global variable `$x`, through
            // a hidden slot bound to it.
            ExprKind::ArrayDim {
                array_expr,
                index_expr,
            } if is_globals_variable(array_expr) => {
                let Some(index_expr) = index_expr else {
                    return Err(self.make_fatal_error(
                        "Cannot append to $GLOBALS".to_string(),
                        expr_node.source_span,
                    ));
                };
                let name_operand = self.compile_expression(index_expr)?;
                let hidden_name = format!("\0{}", self.compiled_function.variable_name_items.len());
                let variable_slot = self.get_variable_slot(hidden_name.as_bytes());
                self.emit_instruction(Instruction::BindVariableVariable {
                    name_operand,
                    is_global_lookup: true,
                    variable_slot,
                });
                self.hidden_slot_items.push(variable_slot);
                Ok(StoreTarget::Variable(variable_slot))
            }
            ExprKind::PropertyFetch { .. } | ExprKind::StaticPropertyFetch { .. } => {
                self.compile_member_store_target(expr_node)
            }
            ExprKind::ArrayDim {
                array_expr,
                index_expr,
            } if self.is_variable_path(array_expr) => {
                let mut element_path = match self.compile_store_target(array_expr, feature_name)? {
                    StoreTarget::Variable(variable_slot) => ElementPath {
                        path_root: PathRoot::Variable(variable_slot),
                        dimension_items: Vec::new(),
                    },
                    StoreTarget::Path(element_path) => element_path,
                };
                let dimension_key = match index_expr {
                    Some(index_expr) => DimensionKey::Key(self.compile_expression(index_expr)?),
                    None => DimensionKey::Append,
                };
                element_path.dimension_items.push(dimension_key);
                Ok(StoreTarget::Path(element_path))
            }
            ExprKind::ArrayDim {
                array_expr,
                index_expr,
            } if (!feature_name.starts_with("unset") && is_call_root(array_expr))
                || is_this_root(array_expr) =>
            {
                // `f()[] = $v`, `f()['k'] = $v`: PHP writes to an element of
                // the call's result, kept in a temporary. An `ArrayAccess`
                // result gets `offsetSet()`; a change to an array result is
                // lost with the temporary.
                let mut element_path = match &array_expr.expr_kind {
                    ExprKind::ArrayDim { .. } => {
                        match self.compile_store_target(array_expr, feature_name)? {
                            StoreTarget::Path(element_path) => element_path,
                            StoreTarget::Variable(variable_slot) => ElementPath {
                                path_root: PathRoot::Variable(variable_slot),
                                dimension_items: Vec::new(),
                            },
                        }
                    }
                    _ => {
                        let result_operand = self.compile_expression(array_expr)?;
                        let hidden_name =
                            format!("\0{}", self.compiled_function.variable_name_items.len());
                        let variable_slot = self.get_variable_slot(hidden_name.as_bytes());
                        self.emit_instruction(Instruction::Assign {
                            variable_slot,
                            value_operand: result_operand,
                            result_slot: None,
                        });
                        ElementPath {
                            path_root: PathRoot::Variable(variable_slot),
                            dimension_items: Vec::new(),
                        }
                    }
                };
                let dimension_key = match index_expr {
                    Some(index_expr) => DimensionKey::Key(self.compile_expression(index_expr)?),
                    None => DimensionKey::Append,
                };
                element_path.dimension_items.push(dimension_key);
                Ok(StoreTarget::Path(element_path))
            }
            _ => {
                // A call's result can't be written to.
                let mut root_expr = expr_node;
                while let ExprKind::ArrayDim { array_expr, .. } = &root_expr.expr_kind {
                    root_expr = array_expr;
                }
                let call_word = match &root_expr.expr_kind {
                    ExprKind::Call { .. } => Some("function"),
                    ExprKind::MethodCall { .. } | ExprKind::StaticCall { .. } => Some("method"),
                    _ => None,
                };
                match call_word {
                    Some(call_word) if !feature_name.starts_with("unset") => Err(self
                        .make_fatal_error(
                            format!("Can't use {call_word} return value in write context"),
                            expr_node.source_span,
                        )),
                    _ => Err(self
                        .make_unsupported_error(feature_name.to_string(), expr_node.source_span)),
                }
            }
        }
    }

    /// Where `&expr` takes its reference from.
    fn compile_reference_source(
        &mut self,
        value_expr: &ExprNode,
    ) -> Result<ReferenceSource, CompileError> {
        if is_globals_variable(value_expr) {
            return Err(self.make_fatal_error(
                "Cannot acquire reference to $GLOBALS".to_string(),
                value_expr.source_span,
            ));
        }
        match &value_expr.expr_kind {
            ExprKind::Variable(_)
            | ExprKind::VariableVariable(_)
            | ExprKind::ArrayDim { .. }
            | ExprKind::PropertyFetch { .. }
            | ExprKind::StaticPropertyFetch { .. }
                if self.is_variable_path(value_expr) =>
            {
                Ok(
                    match self.compile_store_target(value_expr, "a reference to this expression")? {
                        StoreTarget::Variable(variable_slot) => {
                            ReferenceSource::Variable(variable_slot)
                        }
                        StoreTarget::Path(element_path) => ReferenceSource::Path(element_path),
                    },
                )
            }
            // `$a = &$this`: a new reference to the object (php-src
            // fetches `$this` for writing into a temporary).
            ExprKind::Variable(variable_name) if variable_name.get_byte_slice() == b"this" => {
                match self.compile_expression(value_expr)? {
                    Operand::Temporary(result_slot) => Ok(ReferenceSource::Temporary(result_slot)),
                    _ => Err(self.make_unsupported_error(
                        "a reference to this expression".to_string(),
                        value_expr.source_span,
                    )),
                }
            }
            // `$a = &f()`: the reference the function returns.
            ExprKind::Call { .. } | ExprKind::MethodCall { .. } | ExprKind::StaticCall { .. } => {
                match self.compile_expression(value_expr)? {
                    Operand::Temporary(result_slot) => Ok(ReferenceSource::CallResult(result_slot)),
                    _ => Err(self.make_unsupported_error(
                        "a reference to this expression".to_string(),
                        value_expr.source_span,
                    )),
                }
            }
            _ => Err(self.make_unsupported_error(
                "a reference to this expression".to_string(),
                value_expr.source_span,
            )),
        }
    }

    /// `++`/`--` on a variable or an element.
    fn compile_step(
        &mut self,
        inc_dec_op: IncDecOp,
        operand_expr: &ExprNode,
        result_slot: Option<u32>,
    ) -> Result<(), CompileError> {
        let step_kind = convert_step_kind(inc_dec_op);
        match self.compile_store_target(operand_expr, "++/-- on this expression")? {
            StoreTarget::Variable(variable_slot) => {
                self.emit_instruction(Instruction::StepVariable {
                    step_kind,
                    variable_slot,
                    result_slot,
                });
            }
            StoreTarget::Path(element_path) => {
                self.emit_instruction(Instruction::StepPath {
                    step_kind,
                    element_path,
                    result_slot,
                });
            }
        }
        Ok(())
    }

    /// `"text $var {$expr} more"`, and heredocs with interpolation: each
    /// expression is converted to a string as soon as it is evaluated,
    /// then the parts are joined.
    fn compile_interpolated_string(
        &mut self,
        string_part_items: &[StringPart],
    ) -> Result<Operand, CompileError> {
        let mut part_items = Vec::new();
        for string_part in string_part_items {
            match string_part {
                StringPart::Literal(literal_text) => {
                    part_items.push(
                        self.add_constant(ConstantValue::String(
                            literal_text.get_byte_slice().into(),
                        )),
                    );
                }
                StringPart::Expr(part_expr) => {
                    self.check_dollar_brace_syntax(part_expr);
                    let value_operand = self.compile_expression(part_expr)?;
                    let result_slot = self.allocate_temporary();
                    self.current_line = self.find_line_number(part_expr.source_span);
                    self.emit_instruction(Instruction::Cast {
                        cast_target: CastTarget::String,
                        value_operand,
                        result_slot,
                    });
                    part_items.push(Operand::Temporary(result_slot));
                }
            }
        }
        let result_slot = self.allocate_temporary();
        self.emit_instruction(Instruction::BuildString {
            part_items,
            result_slot,
        });
        Ok(Operand::Temporary(result_slot))
    }

    /// PHP 8.2+ deprecates `"${var}"` and `"${expr}"` in strings, at
    /// compile time. The parser keeps the `${` in the expression's span.
    fn check_dollar_brace_syntax(&mut self, part_expr: &ExprNode) {
        let start_offset = part_expr.source_span.start_offset as usize;
        if self.source_code.get(start_offset..start_offset + 2) != Some(b"${") {
            return;
        }
        let diagnostic_message = if matches!(part_expr.expr_kind, ExprKind::Variable(_)) {
            "Using ${var} in strings is deprecated, use {$var} instead"
        } else {
            "Using ${expr} (variable variables) in strings is deprecated, use {${expr}} instead"
        };
        let line_number = self.find_line_number(part_expr.source_span);
        self.script_state
            .borrow_mut()
            .compile_diagnostic_items
            .push(CompileDiagnostic {
                is_deprecation: true,
                diagnostic_message: diagnostic_message.to_string(),
                line_number,
            });
    }

    /// `[1, 'k' => 2, ...$rest, &$x]` or `array(...)`.
    fn compile_array_literal(
        &mut self,
        array_items: &[Option<ArrayItem>],
    ) -> Result<Operand, CompileError> {
        let array_slot = self.allocate_temporary();
        self.emit_instruction(Instruction::InitArray {
            result_slot: array_slot,
        });
        for array_item in array_items {
            let Some(array_item) = array_item else {
                return Err(CompileError::Fatal {
                    error_message: "Cannot use empty array elements in arrays".to_string(),
                    line_number: self.current_line,
                });
            };
            self.current_line = self.find_line_number(array_item.source_span);
            if array_item.is_spread {
                let value_operand = self.compile_expression(&array_item.value_expr)?;
                self.emit_instruction(Instruction::AddArraySpread {
                    array_slot,
                    value_operand,
                });
                continue;
            }
            let key_operand = match &array_item.key_expr {
                Some(key_expr) => Some(self.compile_expression(key_expr)?),
                None => None,
            };
            if array_item.by_ref {
                let reference_source = self.compile_reference_source(&array_item.value_expr)?;
                self.emit_instruction(Instruction::AddArrayReference {
                    array_slot,
                    key_operand,
                    reference_source,
                });
            } else {
                let value_operand = self.compile_expression(&array_item.value_expr)?;
                self.emit_instruction(Instruction::AddArrayElement {
                    array_slot,
                    key_operand,
                    value_operand,
                });
            }
        }
        Ok(Operand::Temporary(array_slot))
    }

    /// `[$a, 'k' => $b, [$c]] = <the value in source_slot>`.
    fn compile_destructuring(
        &mut self,
        array_items: &[Option<ArrayItem>],
        is_list_style: bool,
        source_slot: u32,
        source_span: SourceSpan,
    ) -> Result<(), CompileError> {
        self.check_destructuring_items(array_items, source_span)?;
        for (item_position, array_item) in array_items.iter().enumerate() {
            let Some(array_item) = array_item else {
                continue;
            };
            let key_operand = self.compile_destructuring_key(array_item, item_position)?;
            self.current_line = self.find_line_number(array_item.source_span);
            let element_slot = self.allocate_temporary();
            self.emit_instruction(Instruction::FetchDimension {
                container_operand: Operand::Temporary(source_slot),
                key_operand,
                fetch_mode: FetchMode::Destructure,
                result_slot: element_slot,
            });
            self.check_nested_pattern(array_item, is_list_style)?;
            self.compile_store_from_slot(&array_item.value_expr, element_slot)?;
        }
        Ok(())
    }

    /// A destructuring pattern with `&` items (`[$a, &$b] = $source`), on
    /// the place `base_path` names (a hidden slot bound to the source, and
    /// the keys of the patterns around this one): each `&$x` item becomes
    /// a reference to its element, created when missing, as php-src's
    /// `FETCH_LIST_W` does; the other items are read.
    fn compile_reference_destructuring(
        &mut self,
        array_items: &[Option<ArrayItem>],
        is_list_style: bool,
        base_path: &ElementPath,
        source_span: SourceSpan,
    ) -> Result<(), CompileError> {
        self.check_destructuring_items(array_items, source_span)?;
        for (item_position, array_item) in array_items.iter().enumerate() {
            let Some(array_item) = array_item else {
                continue;
            };
            let key_operand = self.compile_destructuring_key(array_item, item_position)?;
            self.current_line = self.find_line_number(array_item.source_span);
            let mut item_path = base_path.clone();
            item_path
                .dimension_items
                .push(DimensionKey::Key(key_operand));
            self.check_nested_pattern(array_item, is_list_style)?;
            if let ExprKind::Array {
                array_items: nested_items,
                ..
            }
            | ExprKind::List(nested_items) = &array_item.value_expr.expr_kind
                && has_reference_item(nested_items)
            {
                self.compile_reference_destructuring(
                    nested_items,
                    matches!(array_item.value_expr.expr_kind, ExprKind::List(_)),
                    &item_path,
                    array_item.value_expr.source_span,
                )?;
                continue;
            }
            if array_item.by_ref {
                let release_mark = self.hidden_slot_items.len();
                let store_target =
                    self.compile_store_target(&array_item.value_expr, "a reference target")?;
                self.emit_instruction(Instruction::AssignReference {
                    store_target,
                    reference_source: ReferenceSource::Path(item_path),
                });
                self.release_hidden_slots(release_mark);
                continue;
            }
            let element_slot = self.read_element_path(&item_path);
            self.compile_store_from_slot(&array_item.value_expr, element_slot)?;
        }
        Ok(())
    }

    /// Reads the value at `element_path` (a variable and keys) into a new
    /// temporary, as destructuring reads it.
    fn read_element_path(&mut self, element_path: &ElementPath) -> u32 {
        let PathRoot::Variable(variable_slot) = element_path.path_root else {
            unreachable!("destructuring paths start at a hidden variable");
        };
        let mut container_operand = Operand::Variable(variable_slot);
        let mut element_slot = 0;
        for dimension_key in &element_path.dimension_items {
            let DimensionKey::Key(key_operand) = dimension_key else {
                unreachable!("destructuring paths have keys");
            };
            element_slot = self.allocate_temporary();
            self.emit_instruction(Instruction::FetchDimension {
                container_operand,
                key_operand: *key_operand,
                fetch_mode: FetchMode::Destructure,
                result_slot: element_slot,
            });
            container_operand = Operand::Temporary(element_slot);
        }
        element_slot
    }

    /// The key of one destructuring item: its own, or its position.
    fn compile_destructuring_key(
        &mut self,
        array_item: &ArrayItem,
        item_position: usize,
    ) -> Result<Operand, CompileError> {
        match &array_item.key_expr {
            Some(key_expr) => self.compile_expression(key_expr),
            None => Ok(self.add_constant(ConstantValue::Int(item_position as i64))),
        }
    }

    /// The compile errors of a nested pattern: `array()` as a target, and
    /// `[]` mixed with `list()`.
    fn check_nested_pattern(
        &mut self,
        array_item: &ArrayItem,
        is_list_style: bool,
    ) -> Result<(), CompileError> {
        if let ExprKind::Array {
            is_short: false, ..
        } = &array_item.value_expr.expr_kind
        {
            return Err(self.make_fatal_error(
                "Cannot assign to array(), use [] instead".to_string(),
                array_item.value_expr.source_span,
            ));
        }
        if let ExprKind::Array { .. } | ExprKind::List(_) = &array_item.value_expr.expr_kind
            && matches!(array_item.value_expr.expr_kind, ExprKind::List(_)) != is_list_style
        {
            return Err(self.make_fatal_error(
                "Cannot mix [] and list()".to_string(),
                array_item.value_expr.source_span,
            ));
        }
        Ok(())
    }

    /// The compile errors of a destructuring pattern as a whole.
    fn check_destructuring_items(
        &mut self,
        array_items: &[Option<ArrayItem>],
        source_span: SourceSpan,
    ) -> Result<(), CompileError> {
        let keyed_count = array_items
            .iter()
            .flatten()
            .filter(|array_item| array_item.key_expr.is_some())
            .count();
        let present_count = array_items.iter().flatten().count();
        if keyed_count != 0 && keyed_count != present_count {
            return Err(self.make_fatal_error(
                "Cannot mix keyed and unkeyed array entries in assignments".to_string(),
                source_span,
            ));
        }
        if keyed_count != 0 && present_count != array_items.len() {
            return Err(self.make_fatal_error(
                "Cannot use empty array entries in keyed array assignment".to_string(),
                source_span,
            ));
        }
        if present_count == 0 {
            return Err(self.make_fatal_error("Cannot use empty list".to_string(), source_span));
        }
        if let Some(spread_item) = array_items
            .iter()
            .flatten()
            .find(|array_item| array_item.is_spread)
        {
            return Err(self.make_fatal_error(
                "Spread operator is not supported in assignments".to_string(),
                spread_item.source_span,
            ));
        }
        Ok(())
    }

    /// Stores the value in a temporary into an assignment target (a
    /// variable, an element, or a nested destructuring pattern).
    fn compile_store_from_slot(
        &mut self,
        target_expr: &ExprNode,
        value_slot: u32,
    ) -> Result<(), CompileError> {
        if let ExprKind::Array { array_items, .. } | ExprKind::List(array_items) =
            &target_expr.expr_kind
        {
            return self.compile_destructuring(
                array_items,
                matches!(target_expr.expr_kind, ExprKind::List(_)),
                value_slot,
                target_expr.source_span,
            );
        }
        let release_mark = self.hidden_slot_items.len();
        let store_target =
            self.compile_store_target(target_expr, "assignment to this expression")?;
        self.store_operand(store_target, Operand::Temporary(value_slot), None);
        self.release_hidden_slots(release_mark);
        Ok(())
    }

    fn compile_foreach_statement(
        &mut self,
        subject_expr: &ExprNode,
        key_expr: Option<&ExprNode>,
        value_expr: &ExprNode,
        is_by_reference: bool,
        body_items: &[StmtNode],
    ) -> Result<(), CompileError> {
        // `foreach ($items as [$a, &$b])` iterates by reference, as php-src
        // decides with `zend_propagate_list_refs()`.
        let is_by_reference = is_by_reference
            || matches!(
                &value_expr.expr_kind,
                ExprKind::Array { array_items, .. } | ExprKind::List(array_items)
                    if has_reference_item(array_items)
            );
        let iterator_index = self.compiled_function.iterator_count;
        self.compiled_function.iterator_count += 1;
        let start_jump = if is_by_reference {
            // `foreach ($GLOBALS as &$v)` changes a copy.
            let reference_source =
                if self.is_variable_path(subject_expr) && !is_globals_variable(subject_expr) {
                    self.compile_reference_source(subject_expr)?
                } else {
                    // `foreach (f() as &$v)` iterates over a temporary copy.
                    let value_operand = self.compile_expression(subject_expr)?;
                    let subject_slot = self.allocate_temporary();
                    self.emit_instruction(Instruction::Copy {
                        value_operand,
                        result_slot: subject_slot,
                    });
                    ReferenceSource::Temporary(subject_slot)
                };
            self.emit_instruction(Instruction::ForeachStartReference {
                reference_source,
                iterator_index,
                end_index: 0,
            })
        } else {
            let value_operand = self.compile_expression(subject_expr)?;
            self.emit_instruction(Instruction::ForeachStart {
                value_operand,
                iterator_index,
                end_index: 0,
            })
        };
        let next_index = self.get_next_index();
        let value_slot = self.allocate_temporary();
        let key_slot = key_expr.map(|_| self.allocate_temporary());
        let next_jump = self.emit_instruction(Instruction::ForeachNext {
            iterator_index,
            value_slot,
            key_slot,
            end_index: 0,
        });
        if let Some(key_expr) = key_expr
            && let ExprKind::Array { .. } | ExprKind::List(_) = &key_expr.expr_kind
        {
            return Err(self.make_fatal_error(
                "Cannot use list as key element".to_string(),
                key_expr.source_span,
            ));
        }
        if let (Some(key_expr), Some(key_slot)) = (key_expr, key_slot) {
            self.compile_store_from_slot(key_expr, key_slot)?;
        }
        if let ExprKind::Array { array_items, .. } | ExprKind::List(array_items) =
            &value_expr.expr_kind
            && is_by_reference
        {
            let release_mark = self.hidden_slot_items.len();
            let source_slot = self.bind_reference_slot(ReferenceSource::Temporary(value_slot));
            self.compile_reference_destructuring(
                array_items,
                matches!(value_expr.expr_kind, ExprKind::List(_)),
                &ElementPath {
                    path_root: PathRoot::Variable(source_slot),
                    dimension_items: Vec::new(),
                },
                value_expr.source_span,
            )?;
            self.release_hidden_slots(release_mark);
        } else if is_by_reference && is_named_variable(value_expr) {
            self.bind_named_variable(value_expr, ReferenceSource::Temporary(value_slot))?;
        } else if is_by_reference {
            let release_mark = self.hidden_slot_items.len();
            let store_target =
                self.compile_store_target(value_expr, "this foreach target by reference")?;
            self.emit_instruction(Instruction::AssignReference {
                store_target,
                reference_source: ReferenceSource::Temporary(value_slot),
            });
            self.release_hidden_slots(release_mark);
        } else {
            self.compile_store_from_slot(value_expr, value_slot)?;
        }
        self.push_loop_context(
            false,
            vec![start_jump, next_jump],
            Some(Instruction::ForeachFree { iterator_index }),
        );
        self.compile_statement_items(body_items)?;
        self.emit_instruction(Instruction::Jump {
            target_index: next_index,
        });
        self.finish_loop_context(next_index);
        self.emit_instruction(Instruction::ForeachFree { iterator_index });
        Ok(())
    }

    fn compile_call(
        &mut self,
        call_expr: &ExprNode,
        result_slot: Option<u32>,
    ) -> Result<(), CompileError> {
        let ExprKind::Call {
            callee_expr,
            arg_items,
        } = &call_expr.expr_kind
        else {
            unreachable!("only called for calls");
        };
        let call_line = self.find_line_number(call_expr.source_span);
        if let ExprKind::Name(name_node) = &callee_expr.expr_kind
            && let ArgItemList::List(arg_node_items) = arg_items
            && is_assert_name(name_node)
        {
            return self.compile_assert_call(name_node, arg_node_items, result_slot, call_line);
        }
        match &callee_expr.expr_kind {
            ExprKind::Name(name_node) => {
                let (function_name, fallback_name) = self.resolve_used_name(name_node, true);
                self.current_line = call_line;
                let name_index =
                    self.add_constant_index(ConstantValue::String(function_name.into()));
                let fallback_index = fallback_name.map(|fallback_name| {
                    self.add_constant_index(ConstantValue::String(fallback_name.into()))
                });
                self.emit_instruction(Instruction::InitCall {
                    name_index,
                    fallback_index,
                });
            }
            _ => {
                let callee_operand = self.compile_expression(callee_expr)?;
                self.current_line = call_line;
                // `$closure(...)` is the closure itself.
                if matches!(arg_items, ArgItemList::FirstClassCallable) {
                    let result_slot = result_slot.unwrap_or_else(|| self.allocate_temporary());
                    self.emit_instruction(Instruction::MakeCallableValue {
                        callee_operand,
                        result_slot,
                    });
                    return Ok(());
                }
                self.emit_instruction(Instruction::InitDynamicCall { callee_operand });
            }
        }
        self.finish_call(arg_items, result_slot, call_line)
    }

    /// `assert($condition)`, as php-src's `zend_compile_assert()`: skipped
    /// when assertions are off, and with one argument given, the
    /// assertion's text is passed as its description.
    fn compile_assert_call(
        &mut self,
        name_node: &NameNode,
        arg_node_items: &[ArgNode],
        result_slot: Option<u32>,
        call_line: u32,
    ) -> Result<(), CompileError> {
        let result_slot = result_slot.unwrap_or_else(|| self.allocate_temporary());
        self.current_line = call_line;
        let check_jump = self.emit_instruction(Instruction::AssertCheck {
            result_slot,
            end_index: 0,
        });
        let (function_name, fallback_name) = self.resolve_used_name(name_node, true);
        let name_index = self.add_constant_index(ConstantValue::String(function_name.into()));
        let fallback_index = fallback_name.map(|fallback_name| {
            self.add_constant_index(ConstantValue::String(fallback_name.into()))
        });
        self.emit_instruction(Instruction::InitCall {
            name_index,
            fallback_index,
        });
        let mut call_arg_items = arg_node_items.to_vec();
        if let [first_arg] = arg_node_items
            && !first_arg.is_spread
        {
            // php-src prints the expression back with `zend_ast_export()`;
            // nphp uses the source text as written.
            let value_span = first_arg.value_expr.source_span;
            let argument_span = first_arg.source_span;
            let mut description_bytes = b"assert(".to_vec();
            description_bytes.extend_from_slice(
                &self.source_code
                    [argument_span.start_offset as usize..argument_span.end_offset as usize],
            );
            description_bytes.push(b')');
            call_arg_items.push(ArgNode {
                arg_name: first_arg.arg_name.as_ref().map(|_| IdentNode {
                    name_text: ByteString::from("description"),
                    source_span: value_span,
                }),
                value_expr: ExprNode {
                    expr_kind: ExprKind::String(ByteString(description_bytes)),
                    source_span: value_span,
                },
                is_spread: false,
                source_span: value_span,
            });
        }
        self.finish_call(
            &ArgItemList::List(call_arg_items),
            Some(result_slot),
            call_line,
        )?;
        self.patch_jump_here(check_jump);
        Ok(())
    }

    /// `$value |> $callable` (PHP 8.5): calls the callable with the value
    /// (evaluated first) as its only argument.
    fn compile_pipe_expression(
        &mut self,
        left_expr: &ExprNode,
        right_expr: &ExprNode,
        source_span: SourceSpan,
    ) -> Result<Operand, CompileError> {
        let left_operand = self.compile_expression(left_expr)?;
        let argument_slot = self.allocate_temporary();
        self.emit_instruction(Instruction::Copy {
            value_operand: left_operand,
            result_slot: argument_slot,
        });
        // `f(...)` on the right calls `f` directly.
        match &right_expr.expr_kind {
            ExprKind::Call {
                callee_expr,
                arg_items: ArgItemList::FirstClassCallable,
            } if matches!(callee_expr.expr_kind, ExprKind::Name(_)) => {
                let ExprKind::Name(name_node) = &callee_expr.expr_kind else {
                    unreachable!("checked by the guard");
                };
                let (function_name, fallback_name) = self.resolve_used_name(name_node, true);
                let name_index =
                    self.add_constant_index(ConstantValue::String(function_name.into()));
                let fallback_index = fallback_name.map(|fallback_name| {
                    self.add_constant_index(ConstantValue::String(fallback_name.into()))
                });
                self.current_line = self.find_line_number(source_span);
                self.emit_instruction(Instruction::InitCall {
                    name_index,
                    fallback_index,
                });
            }
            _ => {
                let callee_operand = self.compile_expression(right_expr)?;
                self.current_line = self.find_line_number(source_span);
                self.emit_instruction(Instruction::InitDynamicCall { callee_operand });
            }
        }
        self.emit_instruction(Instruction::SendValue {
            value_operand: Operand::Temporary(argument_slot),
            value_source: ValueSource::Expression,
            name_index: None,
        });
        let result_slot = self.allocate_temporary();
        self.emit_instruction(Instruction::DoCall {
            result_slot: Some(result_slot),
        });
        Ok(Operand::Temporary(result_slot))
    }

    /// The arguments and the call itself, after an `Init...Call`; or, for
    /// `f(...)`, the closure of the prepared call.
    fn finish_call(
        &mut self,
        arg_items: &ArgItemList,
        result_slot: Option<u32>,
        call_line: u32,
    ) -> Result<(), CompileError> {
        match arg_items {
            ArgItemList::List(arg_node_items) => {
                self.compile_argument_items(arg_node_items)?;
                self.current_line = call_line;
                self.emit_instruction(Instruction::DoCall { result_slot });
            }
            ArgItemList::FirstClassCallable => {
                let result_slot = result_slot.unwrap_or_else(|| self.allocate_temporary());
                self.current_line = call_line;
                self.emit_instruction(Instruction::MakeCallableClosure { result_slot });
            }
        }
        Ok(())
    }

    /// The arguments of a call, after its `InitCall` (or method or `new`
    /// equivalent).
    fn compile_argument_items(&mut self, arg_node_items: &[ArgNode]) -> Result<(), CompileError> {
        let mut has_named_argument = false;
        let mut has_spread_argument = false;
        for arg_node in arg_node_items {
            let span = arg_node.source_span;
            if arg_node.is_spread {
                has_spread_argument = true;
                if has_named_argument {
                    return Err(self.make_fatal_error(
                        "Cannot use argument unpacking after named arguments".to_string(),
                        span,
                    ));
                }
                let source_slot = match &arg_node.value_expr.expr_kind {
                    ExprKind::Variable(variable_name)
                        if !matches!(variable_name.get_byte_slice(), b"this" | b"GLOBALS") =>
                    {
                        Some(self.get_variable_slot(variable_name.get_byte_slice()))
                    }
                    _ => None,
                };
                let value_operand = self.compile_expression(&arg_node.value_expr)?;
                self.emit_instruction(Instruction::SendSpread {
                    value_operand,
                    source_slot,
                });
                continue;
            }
            let name_index = match &arg_node.arg_name {
                Some(arg_name) => {
                    has_named_argument = true;
                    Some(self.add_constant_index(ConstantValue::String(
                        arg_name.name_text.get_byte_slice().into(),
                    )))
                }
                None => {
                    if has_spread_argument {
                        return Err(self.make_fatal_error(
                            "Cannot use positional argument after argument unpacking".to_string(),
                            span,
                        ));
                    }
                    if has_named_argument {
                        return Err(self.make_fatal_error(
                            "Cannot use positional argument after named argument".to_string(),
                            span,
                        ));
                    }
                    None
                }
            };
            // `$GLOBALS['x']...` and `$o->a->b` are fetched for writing only
            // when they go to a reference (php-src's `FETCH_*_FUNC_ARG`).
            if has_global_root(&arg_node.value_expr)
                || (has_nested_property_link(&arg_node.value_expr)
                    && self.is_variable_path(&arg_node.value_expr))
            {
                self.compile_global_argument(&arg_node.value_expr, name_index, span)?;
                continue;
            }
            match &arg_node.value_expr.expr_kind {
                ExprKind::Variable(variable_name)
                    if !matches!(variable_name.get_byte_slice(), b"this" | b"GLOBALS") =>
                {
                    let variable_slot = self.get_variable_slot(variable_name.get_byte_slice());
                    self.current_line = self.find_line_number(span);
                    self.emit_instruction(Instruction::SendVariable {
                        variable_slot,
                        name_index,
                    });
                }
                ExprKind::ArrayDim { .. }
                | ExprKind::PropertyFetch { .. }
                | ExprKind::StaticPropertyFetch { .. }
                    if self.is_variable_path(&arg_node.value_expr) =>
                {
                    let StoreTarget::Path(element_path) =
                        self.compile_store_target(&arg_node.value_expr, "this argument")?
                    else {
                        unreachable!("an element or a property is a path");
                    };
                    self.current_line = self.find_line_number(span);
                    self.emit_instruction(Instruction::SendPath {
                        element_path,
                        name_index,
                    });
                }
                value_kind => {
                    let value_source = if matches!(
                        value_kind,
                        ExprKind::Call { .. }
                            | ExprKind::MethodCall { .. }
                            | ExprKind::StaticCall { .. }
                    ) {
                        ValueSource::CallResult
                    } else if matches!(
                        value_kind,
                        ExprKind::Variable(variable_name) if variable_name.get_byte_slice() == b"this"
                    ) {
                        ValueSource::ThisObject
                    } else {
                        ValueSource::Expression
                    };
                    let value_operand = self.compile_expression(&arg_node.value_expr)?;
                    self.current_line = self.find_line_number(span);
                    self.emit_instruction(Instruction::SendValue {
                        value_operand,
                        value_source,
                        name_index,
                    });
                }
            }
        }
        Ok(())
    }

    fn get_variable_slot(&mut self, variable_name: &[u8]) -> u32 {
        if let Some(variable_slot) = self.variable_slot_map.get(variable_name) {
            return *variable_slot;
        }
        let variable_slot = self.compiled_function.variable_name_items.len() as u32;
        self.compiled_function
            .variable_name_items
            .push(variable_name.into());
        self.variable_slot_map
            .insert(variable_name.into(), variable_slot);
        variable_slot
    }

    /// `$$name = &source` or `$GLOBALS['name'] = &source`: the name is
    /// read first, then the source, and the named variable is bound to it.
    fn compile_named_reference_assignment(
        &mut self,
        target_expr: &ExprNode,
        value_expr: &ExprNode,
        result_slot: Option<u32>,
    ) -> Result<(), CompileError> {
        let release_mark = self.hidden_slot_items.len();
        let (name_operand, is_global_lookup) = self.compile_variable_name(target_expr)?;
        let reference_source = self.compile_reference_source(value_expr)?;
        self.current_line = self.find_line_number(target_expr.source_span);
        let reference_slot = self.bind_reference_slot(reference_source);
        self.emit_instruction(Instruction::AssignVariableReference {
            name_operand,
            is_global_lookup,
            reference_slot,
        });
        if let Some(result_slot) = result_slot {
            self.emit_instruction(Instruction::Copy {
                value_operand: Operand::Variable(reference_slot),
                result_slot,
            });
        }
        self.release_hidden_slots(release_mark);
        Ok(())
    }

    /// Binds `$$name` or `$GLOBALS['name']` to a reference (a `foreach`
    /// value by reference).
    fn bind_named_variable(
        &mut self,
        target_expr: &ExprNode,
        reference_source: ReferenceSource,
    ) -> Result<(), CompileError> {
        let release_mark = self.hidden_slot_items.len();
        let (name_operand, is_global_lookup) = self.compile_variable_name(target_expr)?;
        let reference_slot = self.bind_reference_slot(reference_source);
        self.emit_instruction(Instruction::AssignVariableReference {
            name_operand,
            is_global_lookup,
            reference_slot,
        });
        self.release_hidden_slots(release_mark);
        Ok(())
    }

    /// The name of `$$name` or `$GLOBALS['name']`, and whether it is a
    /// global variable.
    fn compile_variable_name(
        &mut self,
        target_expr: &ExprNode,
    ) -> Result<(Operand, bool), CompileError> {
        match &target_expr.expr_kind {
            ExprKind::VariableVariable(name_expr) => {
                Ok((self.compile_expression(name_expr)?, false))
            }
            _ => match find_global_name_expr(target_expr) {
                Some(Some(name_expr)) => Ok((self.compile_expression(name_expr)?, true)),
                _ => Err(self.make_fatal_error(
                    "Cannot append to $GLOBALS".to_string(),
                    target_expr.source_span,
                )),
            },
        }
    }

    /// A new hidden slot holding the reference `reference_source` gives.
    fn bind_reference_slot(&mut self, reference_source: ReferenceSource) -> u32 {
        let hidden_name = format!("\0{}", self.compiled_function.variable_name_items.len());
        let reference_slot = self.get_variable_slot(hidden_name.as_bytes());
        self.emit_instruction(Instruction::AssignReference {
            store_target: StoreTarget::Variable(reference_slot),
            reference_source,
        });
        self.hidden_slot_items.push(reference_slot);
        reference_slot
    }

    /// Unsets the hidden slots bound since `release_mark` (see
    /// `hidden_slot_items`): the write that needed them is done.
    fn release_hidden_slots(&mut self, release_mark: usize) {
        for variable_slot in self.hidden_slot_items.split_off(release_mark) {
            self.emit_instruction(Instruction::UnsetVariable { variable_slot });
        }
    }

    /// An argument that is `$GLOBALS['name']...` or `$o->a->b`: by
    /// reference, the global variable or the inner property is fetched for
    /// writing and passed; by value, it is only read (with "Undefined
    /// global variable" or "Undefined property" when missing), as php-src's
    /// `FETCH_FUNC_ARG` decides when the call runs.
    fn compile_global_argument(
        &mut self,
        value_expr: &ExprNode,
        name_index: Option<u32>,
        source_span: SourceSpan,
    ) -> Result<(), CompileError> {
        let value_jump = self.emit_instruction(Instruction::JumpIfSendByValue {
            name_index,
            target_index: 0,
        });
        let release_mark = self.hidden_slot_items.len();
        match self.compile_store_target(value_expr, "this argument")? {
            StoreTarget::Variable(variable_slot) => {
                self.current_line = self.find_line_number(source_span);
                self.emit_instruction(Instruction::SendVariable {
                    variable_slot,
                    name_index,
                });
            }
            StoreTarget::Path(element_path) => {
                self.current_line = self.find_line_number(source_span);
                self.emit_instruction(Instruction::SendPath {
                    element_path,
                    name_index,
                });
            }
        }
        self.release_hidden_slots(release_mark);
        let end_jump = self.emit_instruction(Instruction::Jump { target_index: 0 });
        self.patch_jump_here(value_jump);
        let value_operand = self.compile_expression(value_expr)?;
        self.current_line = self.find_line_number(source_span);
        self.emit_instruction(Instruction::SendValue {
            value_operand,
            value_source: ValueSource::Expression,
            name_index,
        });
        self.patch_jump_here(end_jump);
        Ok(())
    }

    /// Binds each auto-global (`$_SERVER`, `$_GET`, ...) the code in
    /// `source_span` names to the global variable, as PHP makes them
    /// visible in every scope. Emitted at the start of a function or file;
    /// at the top level the binding only makes `$_ENV` and `$_REQUEST`
    /// exist (they are made when first used).
    fn bind_superglobal_items(&mut self, source_span: SourceSpan) {
        let start_offset = (source_span.start_offset as usize).min(self.source_code.len());
        let end_offset =
            (source_span.end_offset as usize).clamp(start_offset, self.source_code.len());
        let body_bytes = &self.source_code[start_offset..end_offset];
        let mut found_items: Vec<(usize, &[u8])> = SUPERGLOBAL_NAME_ITEMS
            .iter()
            .filter_map(|superglobal_name| {
                find_variable_use(body_bytes, superglobal_name)
                    .map(|found_offset| (found_offset, *superglobal_name))
            })
            .collect();
        found_items.sort();
        for (_, superglobal_name) in found_items {
            let variable_slot = self.get_variable_slot(superglobal_name);
            let name_index =
                self.add_constant_index(ConstantValue::String(superglobal_name.into()));
            self.emit_instruction(Instruction::BindGlobal {
                variable_slot,
                name_index,
            });
        }
    }

    fn allocate_temporary(&mut self) -> u32 {
        let temporary_slot = self.compiled_function.temporary_count;
        self.compiled_function.temporary_count += 1;
        temporary_slot
    }

    fn add_constant(&mut self, constant_value: ConstantValue) -> Operand {
        Operand::Constant(self.add_constant_index(constant_value))
    }

    fn add_constant_index(&mut self, constant_value: ConstantValue) -> u32 {
        let constant_key = match &constant_value {
            ConstantValue::Null => ConstantKey::Null,
            ConstantValue::Bool(bool_value) => ConstantKey::Bool(*bool_value),
            ConstantValue::Int(int_value) => ConstantKey::Int(*int_value),
            ConstantValue::Float(float_value) => ConstantKey::Float(float_value.to_bits()),
            ConstantValue::String(string_bytes_box) => {
                ConstantKey::String(string_bytes_box.clone())
            }
        };
        if let Some(constant_index) = self.constant_index_map.get(&constant_key) {
            return *constant_index;
        }
        let constant_index = self.compiled_function.constant_items.len() as u32;
        self.compiled_function.constant_items.push(constant_value);
        self.constant_index_map.insert(constant_key, constant_index);
        constant_index
    }

    fn emit_instruction(&mut self, instruction: Instruction) -> usize {
        self.compiled_function.instruction_items.push(instruction);
        self.compiled_function
            .line_number_items
            .push(self.current_line);
        self.compiled_function.instruction_items.len() - 1
    }

    fn get_next_index(&self) -> u32 {
        self.compiled_function.instruction_items.len() as u32
    }

    fn patch_jump_here(&mut self, jump_index: usize) {
        let target_index = self.get_next_index();
        self.patch_jump(jump_index, target_index);
    }

    fn patch_jump(&mut self, jump_index: usize, new_target: u32) {
        match &mut self.compiled_function.instruction_items[jump_index] {
            Instruction::Jump { target_index }
            | Instruction::JumpIfFalse { target_index, .. }
            | Instruction::JumpIfTrue { target_index, .. }
            | Instruction::CoalesceJump {
                end_index: target_index,
                ..
            }
            | Instruction::CoalesceAssignJump {
                end_index: target_index,
                ..
            }
            | Instruction::JumpIfArgumentPassed { target_index, .. }
            | Instruction::JumpIfSendByValue { target_index, .. }
            | Instruction::BindStatic {
                end_index: target_index,
                ..
            }
            | Instruction::ForeachStart {
                end_index: target_index,
                ..
            }
            | Instruction::ForeachStartReference {
                end_index: target_index,
                ..
            }
            | Instruction::ForeachNext {
                end_index: target_index,
                ..
            }
            | Instruction::JumpViaFinally { target_index, .. }
            | Instruction::AssertCheck {
                end_index: target_index,
                ..
            }
            | Instruction::CatchException {
                next_index: target_index,
                ..
            }
            | Instruction::JumpIfNull {
                end_index: target_index,
                ..
            } => *target_index = new_target,
            other_instruction => unreachable!("not a jump: {other_instruction:?}"),
        }
    }

    /// The name in messages and `__METHOD__`: `Class::method` for a
    /// method, empty in an initializer.
    fn get_display_name(&self) -> Vec<u8> {
        match &self.class_context {
            Some(class_context) if class_context.method_name.is_empty() => Vec::new(),
            Some(class_context) => [
                class_context.class_name.as_slice(),
                b"::",
                class_context.method_name.as_slice(),
            ]
            .concat(),
            None => self.compiled_function.function_name.to_vec(),
        }
    }

    fn find_line_number(&self, source_span: SourceSpan) -> u32 {
        self.line_index.find_line_column(source_span.start_offset).0
    }

    /// The line a span ends on (its last byte).
    fn find_end_line(&self, source_span: SourceSpan) -> u32 {
        self.line_index
            .find_line_column(source_span.end_offset.max(source_span.start_offset + 1) - 1)
            .0
    }

    fn make_fatal_error(&self, error_message: String, source_span: SourceSpan) -> CompileError {
        CompileError::Fatal {
            error_message,
            line_number: self.find_line_number(source_span),
        }
    }

    fn make_unsupported_error(
        &self,
        feature_name: String,
        source_span: SourceSpan,
    ) -> CompileError {
        CompileError::Unsupported {
            feature_name,
            line_number: self.find_line_number(source_span),
        }
    }
}

fn convert_step_kind(inc_dec_op: IncDecOp) -> StepKind {
    match inc_dec_op {
        IncDecOp::PreInc => StepKind::PreIncrement,
        IncDecOp::PreDec => StepKind::PreDecrement,
        IncDecOp::PostInc => StepKind::PostIncrement,
        IncDecOp::PostDec => StepKind::PostDecrement,
    }
}

/// "the Foreach statement", for "not supported yet" messages.
fn describe_statement_kind(stmt_kind: &StmtKind) -> String {
    format!(
        "the {} statement",
        read_debug_name(&format!("{stmt_kind:?}"))
    )
}

fn describe_expression_kind(expr_kind: &ExprKind) -> String {
    format!(
        "the {} expression",
        read_debug_name(&format!("{expr_kind:?}"))
    )
}

fn read_debug_name(debug_text: &str) -> String {
    debug_text
        .chars()
        .take_while(|name_char| name_char.is_ascii_alphanumeric())
        .collect()
}

/// How `zend_ast_export()` writes a binary operator: its text, its
/// priority and the priorities its left and right operands need (an
/// operand with a lower one gets parentheses).
fn find_export_operator(binary_op: BinaryOp) -> Option<(&'static str, u32, u32, u32)> {
    Some(match binary_op {
        BinaryOp::Add => (" + ", 200, 200, 201),
        BinaryOp::Sub => (" - ", 200, 200, 201),
        BinaryOp::Mul => (" * ", 210, 210, 211),
        BinaryOp::Div => (" / ", 210, 210, 211),
        BinaryOp::Mod => (" % ", 210, 210, 211),
        BinaryOp::Pow => (" ** ", 250, 251, 250),
        BinaryOp::Concat => (" . ", 185, 185, 186),
        BinaryOp::Shl => (" << ", 190, 190, 191),
        BinaryOp::Shr => (" >> ", 190, 190, 191),
        BinaryOp::BitAnd => (" & ", 160, 160, 161),
        BinaryOp::BitOr => (" | ", 140, 140, 141),
        BinaryOp::BitXor => (" ^ ", 150, 150, 151),
        BinaryOp::And => (" && ", 130, 130, 131),
        BinaryOp::Or => (" || ", 120, 120, 121),
        BinaryOp::LogicalAnd => (" && ", 130, 130, 131),
        BinaryOp::LogicalOr => (" || ", 120, 120, 121),
        BinaryOp::LogicalXor => (" xor ", 40, 40, 41),
        BinaryOp::Equal => (" == ", 170, 171, 171),
        BinaryOp::NotEqual => (" != ", 170, 171, 171),
        BinaryOp::Identical => (" === ", 170, 171, 171),
        BinaryOp::NotIdentical => (" !== ", 170, 171, 171),
        BinaryOp::Less => (" < ", 180, 181, 181),
        BinaryOp::LessEqual => (" <= ", 180, 181, 181),
        BinaryOp::Greater => (" > ", 180, 181, 181),
        BinaryOp::GreaterEqual => (" >= ", 180, 181, 181),
        BinaryOp::Spaceship => (" <=> ", 180, 181, 181),
        BinaryOp::Coalesce => (" ?? ", 110, 111, 110),
        BinaryOp::Pipe => return None,
    })
}

/// A float as PHP's `%.*G` with `precision` 14 writes it.
fn format_general_float(float_value: f64) -> String {
    if !float_value.is_finite() {
        return if float_value.is_nan() {
            "NAN".to_string()
        } else if float_value > 0.0 {
            "INF".to_string()
        } else {
            "-INF".to_string()
        };
    }
    if float_value == 0.0 {
        return "0".to_string();
    }
    let exponent = float_value.abs().log10().floor() as i32;
    if !(-5..14).contains(&exponent) {
        let mantissa_text = format!("{:.13e}", float_value);
        let (mantissa, exponent_text) = mantissa_text
            .split_once('e')
            .unwrap_or((&mantissa_text, "0"));
        let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
        let exponent_value: i32 = exponent_text.parse().unwrap_or(0);
        return format!(
            "{mantissa}E{}{}",
            if exponent_value < 0 { "-" } else { "+" },
            exponent_value.abs()
        );
    }
    let decimal_count = (13 - exponent).max(0) as usize;
    let fixed_text = format!("{float_value:.decimal_count$}");
    if fixed_text.contains('.') {
        fixed_text
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    } else {
        fixed_text
    }
}

/// `Attribute::TARGET_*` and `Attribute::IS_REPEATABLE`.
pub(crate) const ATTRIBUTE_TARGET_CLASS: u32 = 1;
pub(crate) const ATTRIBUTE_TARGET_FUNCTION: u32 = 2;
pub(crate) const ATTRIBUTE_TARGET_METHOD: u32 = 4;
pub(crate) const ATTRIBUTE_TARGET_PROPERTY: u32 = 8;
pub(crate) const ATTRIBUTE_TARGET_CLASS_CONSTANT: u32 = 16;
pub(crate) const ATTRIBUTE_TARGET_PARAMETER: u32 = 32;
pub(crate) const ATTRIBUTE_TARGET_CONSTANT: u32 = 64;
const ATTRIBUTE_REPEATABLE_FLAG: u32 = 128;

/// PHP's own attributes and the targets their `#[Attribute(...)]` allows
/// (php-src's `zend_internal_attribute_register()` calls).
const INTERNAL_ATTRIBUTE_ITEMS: &[(&[u8], u32)] = &[
    (b"Attribute", 1),
    (b"ReturnTypeWillChange", 4),
    (b"AllowDynamicProperties", 1),
    (b"SensitiveParameter", 32),
    (b"Override", 12),
    (b"Deprecated", 87),
    (b"NoDiscard", 6),
    (b"DelayedTargetValidation", 127),
];

/// The flags of one of PHP's own attributes, by its resolved name.
fn find_internal_attribute_flags(attribute_name: &[u8]) -> Option<u32> {
    INTERNAL_ATTRIBUTE_ITEMS
        .iter()
        .find(|(internal_name, _)| internal_name.eq_ignore_ascii_case(attribute_name))
        .map(|(_, internal_flags)| *internal_flags)
}

/// php-src's `zend_get_attribute_target_names()`: "class, method".
pub fn describe_attribute_targets(target_flags: u32) -> String {
    const TARGET_NAME_ITEMS: [&str; 7] = [
        "class",
        "function",
        "method",
        "property",
        "class constant",
        "parameter",
        "constant",
    ];
    TARGET_NAME_ITEMS
        .iter()
        .enumerate()
        .filter(|(target_index, _)| target_flags & (1 << target_index) != 0)
        .map(|(_, target_name)| *target_name)
        .collect::<Vec<_>>()
        .join(", ")
}

/// The doc comment tag a stub puts before a method whose return type is
/// tentative.
const TENTATIVE_RETURN_MARK: &[u8] = b"@tentative-return-type";

/// The auto-globals a function sees without `global`.
const SUPERGLOBAL_NAME_ITEMS: &[&[u8]] = &[
    b"_SERVER",
    b"_GET",
    b"_POST",
    b"_COOKIE",
    b"_FILES",
    b"_ENV",
    b"_REQUEST",
    b"_SESSION",
];

/// The variables PHP defines before a script runs, in its order.
const REQUEST_VARIABLE_NAME_ITEMS: &[&[u8]] = &[
    b"argv", b"argc", b"_GET", b"_POST", b"_COOKIE", b"_FILES", b"_SERVER",
];

/// Whether an expression is `$GLOBALS` itself.
fn is_globals_variable(expr_node: &ExprNode) -> bool {
    matches!(
        &expr_node.expr_kind,
        ExprKind::Variable(variable_name) if variable_name.get_byte_slice() == b"GLOBALS"
    )
}

/// For `$GLOBALS[...]`: the name expression (none for `$GLOBALS[]`).
fn find_global_name_expr(expr_node: &ExprNode) -> Option<Option<&ExprNode>> {
    match &expr_node.expr_kind {
        ExprKind::ArrayDim {
            array_expr,
            index_expr,
        } if is_globals_variable(array_expr) => Some(index_expr.as_deref()),
        _ => None,
    }
}

/// Whether an expression names a variable when the code runs: `$$name`
/// or `$GLOBALS['name']`.
fn is_named_variable(expr_node: &ExprNode) -> bool {
    matches!(expr_node.expr_kind, ExprKind::VariableVariable(_))
        || find_global_name_expr(expr_node).is_some()
}

/// Whether an expression is a place in a global variable named through
/// `$GLOBALS`: `$GLOBALS['a']`, `$GLOBALS['a']['b']`, `$GLOBALS['a']->c`.
fn has_global_root(expr_node: &ExprNode) -> bool {
    match &expr_node.expr_kind {
        ExprKind::ArrayDim { array_expr, .. } => {
            is_globals_variable(array_expr) || has_global_root(array_expr)
        }
        ExprKind::PropertyFetch { object_expr, .. } => has_global_root(object_expr),
        _ => false,
    }
}

/// Whether a write to the path fetches a property for writing on the way
/// (`$o->a->b`, `$o->a->b['k']`, `$o->a[0]->b`): the object of its first
/// property is itself a property or an element.
fn has_nested_property_link(expr_node: &ExprNode) -> bool {
    let mut current_expr = expr_node;
    while let ExprKind::ArrayDim { array_expr, .. } = &current_expr.expr_kind {
        current_expr = array_expr;
    }
    match &current_expr.expr_kind {
        ExprKind::PropertyFetch { object_expr, .. } => matches!(
            object_expr.expr_kind,
            ExprKind::PropertyFetch { .. } | ExprKind::ArrayDim { .. }
        ),
        _ => false,
    }
}

/// Whether a destructuring pattern takes a reference (`[&$a] = ...`),
/// at any depth.
fn has_reference_item(array_items: &[Option<ArrayItem>]) -> bool {
    array_items.iter().flatten().any(|array_item| {
        array_item.by_ref
            || matches!(
                &array_item.value_expr.expr_kind,
                ExprKind::Array { array_items, .. } | ExprKind::List(array_items)
                    if has_reference_item(array_items)
            )
    })
}

/// Where `$name` (not followed by more name characters) first is in the
/// source text.
fn find_variable_use(body_bytes: &[u8], variable_name: &[u8]) -> Option<usize> {
    let mut search_start = 0;
    while let Some(dollar_offset) = body_bytes[search_start..]
        .iter()
        .position(|body_byte| *body_byte == b'$')
    {
        let name_start = search_start + dollar_offset + 1;
        let name_end = name_start + variable_name.len();
        if body_bytes.get(name_start..name_end) == Some(variable_name)
            && !body_bytes.get(name_end).is_some_and(|next_byte| {
                next_byte.is_ascii_alphanumeric() || *next_byte == b'_' || *next_byte >= 0x80
            })
        {
            return Some(name_start - 1);
        }
        search_start = name_start;
    }
    None
}

/// True for `f()`, `$o->m()`, `A::m()`, or an element of one of them
/// (`f()['a']`): an expression whose elements PHP can write to through a
/// temporary.
/// `assert` or `\assert`: php-src always compiles it as the built-in
/// (a namespace can't declare its own).
fn is_assert_name(name_node: &NameNode) -> bool {
    let name_bytes = name_node.name_text.get_byte_slice();
    let name_bytes = name_bytes.strip_prefix(b"\\").unwrap_or(name_bytes);
    matches!(
        name_node.name_kind,
        NameKind::Unqualified | NameKind::FullyQualified
    ) && name_bytes.eq_ignore_ascii_case(b"assert")
}

/// `$this`, or an element of it (`$this['a']`): a write goes to the
/// object's `offsetSet()` (through `offsetGet()` for a deeper element).
fn is_this_root(expr_node: &ExprNode) -> bool {
    match &expr_node.expr_kind {
        ExprKind::Variable(variable_name) => variable_name.get_byte_slice() == b"this",
        ExprKind::ArrayDim { array_expr, .. } => is_this_root(array_expr),
        _ => false,
    }
}

fn is_call_root(expr_node: &ExprNode) -> bool {
    match &expr_node.expr_kind {
        ExprKind::Call { .. } | ExprKind::MethodCall { .. } | ExprKind::StaticCall { .. } => true,
        ExprKind::ArrayDim { array_expr, .. } => is_call_root(array_expr),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compile_source(source_text: &str) -> Result<CompiledScript, CompileError> {
        let parse_result = nphp_syntax::parse_source(source_text.as_bytes());
        assert!(
            parse_result.error_items.is_empty(),
            "{:?}",
            parse_result.error_items
        );
        compile_script(
            &parse_result.source_file,
            source_text.as_bytes(),
            "/test.php",
        )
    }

    #[test]
    fn test_echo_sum() {
        let compiled_script = compile_source("<?php echo 1 + 2;").unwrap();
        let main_function = &compiled_script.main_function;
        assert_eq!(
            main_function.instruction_items,
            vec![
                Instruction::Binary {
                    binary_operator: BinaryOperator::Add,
                    left_operand: Operand::Constant(0),
                    right_operand: Operand::Constant(1),
                    result_slot: 0,
                },
                Instruction::Echo {
                    value_operand: Operand::Temporary(0)
                },
                Instruction::Return {
                    value_operand: Some(Operand::Constant(0))
                },
            ]
        );
        assert_eq!(
            main_function.constant_items,
            vec![ConstantValue::Int(1), ConstantValue::Int(2)]
        );
    }

    #[test]
    fn test_constant_and_variable_reuse() {
        let compiled_script = compile_source("<?php $a = 'x'; $b = 'x'; $a = $b;").unwrap();
        let main_function = &compiled_script.main_function;
        // 'x' and the final `return 1`.
        assert_eq!(main_function.constant_items.len(), 2);
        // `$a`, `$b`, after the request's variables (`$argv`, ...).
        assert_eq!(
            main_function.variable_name_items.len(),
            REQUEST_VARIABLE_NAME_ITEMS.len() + 2
        );
    }

    #[test]
    fn test_loop_jump_patch() {
        let compiled_script = compile_source("<?php while (true) { break; }").unwrap();
        let instruction_items = &compiled_script.main_function.instruction_items;
        let end_index = (instruction_items.len() - 1) as u32;
        assert!(
            matches!(instruction_items[0], Instruction::JumpIfFalse { target_index, .. } if target_index == end_index)
        );
        assert!(
            matches!(instruction_items[1], Instruction::Jump { target_index } if target_index == end_index)
        );
        assert!(matches!(
            instruction_items[2],
            Instruction::Jump { target_index: 0 }
        ));
    }

    #[test]
    fn test_attribute_items() {
        let compiled_script = compile_source(
            "<?php\n#[A\\Route('/x', name: 'home')]\n#[\\AllowDynamicProperties]\nclass C { #[Tag] public function m(#[Inject] $p) {} }",
        )
        .unwrap();
        let compiled_class = &compiled_script.class_items[0];
        let route_attribute = &compiled_class.attribute_items[0];
        assert_eq!(&*route_attribute.attribute_name, b"A\\Route");
        assert_eq!(
            route_attribute.argument_name_items,
            vec![None, Some(Box::from(&b"name"[..]))]
        );
        assert_eq!(route_attribute.line_number, 2);
        assert!(route_attribute.arguments_index.is_some());
        let method_index = compiled_class.method_items[0].function_index as usize;
        let method_function = &compiled_script.function_items[method_index];
        assert_eq!(&*method_function.attribute_items[0].attribute_name, b"Tag");
        assert!(method_function.attribute_items[0].arguments_index.is_none());
        assert_eq!(
            &*method_function.parameter_items[0].attribute_items[0].attribute_name,
            b"Inject"
        );
    }

    #[test]
    fn test_attribute_errors() {
        for (source_text, error_text) in [
            (
                "<?php #[A(...$x)] function f() {}",
                "Cannot use unpacking in attribute argument list",
            ),
            (
                "<?php #[A(a: 1, 2)] function f() {}",
                "Cannot use positional argument after named argument",
            ),
            (
                "<?php #[A(a: 1, a: 2)] function f() {}",
                "Duplicate named parameter $a",
            ),
            (
                "<?php #[A($x)] function f() {}",
                "Constant expression contains invalid operations",
            ),
            (
                "<?php #[Attribute] function f() {}",
                "Attribute \"Attribute\" cannot target function (allowed targets: class)",
            ),
            (
                "<?php class C { #[Override, Override] public function m() {} }",
                "Attribute \"Override\" must not be repeated",
            ),
            (
                "<?php #[A] const X = 1, Y = 2;",
                "Cannot apply attributes to multiple constants at once",
            ),
            (
                "<?php #[Deprecated] interface I {}",
                "Cannot apply #[\\Deprecated] to interface I",
            ),
        ] {
            match compile_source(source_text) {
                Err(CompileError::Fatal { error_message, .. }) => {
                    assert_eq!(error_message, error_text, "{source_text}");
                }
                other_result => panic!("{source_text}: {other_result:?}"),
            }
        }
    }

    #[test]
    fn test_function_declaration() {
        let compiled_script = compile_source(
            "<?php echo f(1);\nfunction f($a, $b = 2, ...$c) { static $s; return $a; }",
        )
        .unwrap();
        // The function comes after the initializer of `$b`'s default.
        assert_eq!(compiled_script.early_function_items.len(), 1);
        let function_index = compiled_script.early_function_items[0] as usize;
        let compiled_function = &compiled_script.function_items[function_index];
        assert_eq!(&*compiled_function.function_name, b"f");
        let default_index = compiled_function.parameter_items[1]
            .default_initializer_index
            .expect("$b has a default");
        assert!(compiled_script.function_items[default_index as usize].is_initializer);
        assert!(
            compiled_function.parameter_items[0]
                .default_initializer_index
                .is_none()
        );
        assert_eq!(compiled_function.declared_line, 2);
        assert_eq!(compiled_function.static_count, 1);
        let optional_flag_items: Vec<(bool, bool)> = compiled_function
            .parameter_items
            .iter()
            .map(|parameter_info| (parameter_info.is_optional, parameter_info.is_variadic))
            .collect();
        assert_eq!(
            optional_flag_items,
            vec![(false, false), (true, false), (true, true)]
        );
    }

    #[test]
    fn test_function_compile_error() {
        assert_eq!(
            compile_source("<?php\nfunction f() {}\nfunction F() {}"),
            Err(CompileError::Fatal {
                error_message: "Cannot redeclare function F() (previously declared in /test.php:2)"
                    .to_string(),
                line_number: 3,
            })
        );
        assert!(matches!(
            compile_source("<?php function f($a, $a) {}"),
            Err(CompileError::Fatal { error_message, .. }) if error_message == "Redefinition of parameter $a"
        ));
        assert!(matches!(
            compile_source("<?php function f(void $a) {}"),
            Err(CompileError::Fatal { error_message, .. }) if error_message == "void cannot be used as a parameter type"
        ));
    }

    #[test]
    fn test_class_declaration() {
        let compiled_script = compile_source(
            "<?php\nclass A extends B implements I {\n const X = 1;\n public $p = 2;\n private static $s;\n protected function f($a) { return $this->p; }\n}",
        )
        .unwrap();
        let compiled_class = &compiled_script.class_items[0];
        assert_eq!(&*compiled_class.class_name, b"A");
        assert_eq!(compiled_class.parent_name.as_deref(), Some(&b"B"[..]));
        assert_eq!(compiled_class.declared_line, 2);
        assert_eq!(compiled_class.constant_items.len(), 1);
        assert_eq!(compiled_class.property_items.len(), 2);
        assert!(compiled_class.property_items[1].is_static);
        let method_info = &compiled_class.method_items[0];
        assert_eq!(
            method_info.visibility,
            crate::bytecode::MemberVisibility::Protected
        );
        // A class that implements an interface isn't declared early.
        assert!(compiled_script.early_class_items.is_empty());
        assert!(matches!(
            compile_source("<?php class A { abstract function f(); }"),
            Err(CompileError::Fatal { error_message, .. })
                if error_message == "Class A declares abstract method f() and must therefore be declared abstract"
        ));
        assert!(matches!(
            compile_source("<?php function f() { return self::X; }"),
            Err(CompileError::Fatal { error_message, .. })
                if error_message == "Cannot use \"self\" when no class scope is active"
        ));
    }

    #[test]
    fn test_path_free_bytecode() {
        // The same file compiled under two paths gives the same bytecode:
        // __FILE__ and __DIR__ are filled in when the unit is loaded.
        let source_text = "<?php echo __FILE__, __DIR__, __LINE__;";
        let parse_result = nphp_syntax::parse_source(source_text.as_bytes());
        let first_script = compile_script(
            &parse_result.source_file,
            source_text.as_bytes(),
            "/one/a.php",
        )
        .unwrap();
        let second_script = compile_script(
            &parse_result.source_file,
            source_text.as_bytes(),
            "/two/b.php",
        )
        .unwrap();
        assert_eq!(first_script, second_script);
        assert!(!format!("{first_script:?}").contains("/one"));
    }

    #[test]
    fn test_compile_error() {
        assert_eq!(
            compile_source("<?php\nbreak;"),
            Err(CompileError::Fatal {
                error_message: "'break' not in the 'loop' or 'switch' context".to_string(),
                line_number: 2,
            })
        );
        assert_eq!(
            compile_source("<?php while (1) { break 2; }"),
            Err(CompileError::Fatal {
                error_message: "Cannot 'break' 2 levels".to_string(),
                line_number: 1,
            })
        );
        assert!(matches!(
            compile_source("<?php class Foo { public readonly $untyped; }"),
            Err(CompileError::Fatal { error_message, .. }) if error_message == "Readonly property Foo::$untyped must have type"
        ));
    }
}
