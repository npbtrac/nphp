//! Compiling a syntax tree to bytecode.
//!
//! The compiler walks the tree once and emits instructions as it goes.
//! Expressions compile to an [`Operand`] that holds their value; jumps
//! whose targets aren't known yet are patched when the target is reached.
//!
//! Anything this compiler doesn't handle yet stops with
//! [`CompileError::Unsupported`], so `nphp run` can say "not supported
//! yet" instead of running it wrongly.

use std::collections::HashMap;

use nphp_syntax::syntax_tree::{
    ArgItemList, BinaryOp, CastKind, ExprKind, ExprNode, IncDecOp, MagicConst, NameKind, NameNode,
    SourceFile, StmtKind, StmtNode, UnaryOp,
};
use nphp_syntax::{LineIndex, SourceSpan};

use crate::bytecode::{
    BinaryOperator, CastTarget, CompiledFunction, CompiledScript, ConstantValue, Instruction,
    Operand, StepKind, UnaryOperator,
};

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
    let line_index = LineIndex::new(source_code);
    let mut function_compiler = FunctionCompiler {
        compiled_function: CompiledFunction::default(),
        line_index: &line_index,
        script_path,
        variable_slot_map: HashMap::new(),
        constant_index_map: HashMap::new(),
        loop_context_items: Vec::new(),
        current_line: 1,
    };
    for stmt_item in &source_file.stmt_items {
        if matches!(stmt_item.stmt_kind, StmtKind::HaltCompiler { .. }) {
            break;
        }
        function_compiler.compile_statement(stmt_item)?;
    }
    function_compiler.emit_instruction(Instruction::Return {
        value_operand: None,
    });
    Ok(CompiledScript {
        main_function: function_compiler.compiled_function,
    })
}

/// A loop or `switch` the compiler is inside, for `break` and `continue`.
struct LoopContext {
    is_switch: bool,
    /// Jumps to the end of the loop, patched when it is reached.
    break_jump_items: Vec<usize>,
    /// Jumps to the loop's "continue" point, patched when it is known.
    continue_jump_items: Vec<usize>,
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
    script_path: &'compile str,
    variable_slot_map: HashMap<Box<[u8]>, u32>,
    constant_index_map: HashMap<ConstantKey, u32>,
    loop_context_items: Vec<LoopContext>,
    current_line: u32,
}

impl FunctionCompiler<'_> {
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
                let value_operand = match return_expr {
                    Some(return_expr) => Some(self.compile_expression(return_expr)?),
                    None => None,
                };
                self.emit_instruction(Instruction::Return { value_operand });
            }
            StmtKind::Break(level_expr) => {
                self.compile_loop_jump("break", level_expr.as_ref(), stmt_node.source_span)?
            }
            StmtKind::Continue(level_expr) => {
                self.compile_loop_jump("continue", level_expr.as_ref(), stmt_node.source_span)?
            }
            StmtKind::Unset(unset_expr_items) => {
                for unset_expr in unset_expr_items {
                    let variable_slot =
                        self.require_variable_slot(unset_expr, "unset() of this expression")?;
                    self.emit_instruction(Instruction::UnsetVariable { variable_slot });
                }
            }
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
            StmtKind::Declare {
                directive_items,
                body_items,
            } => {
                // strict_types only affects calls with typed parameters,
                // which come in a later step; other directives are no-ops
                // for the CLI.
                let _ = directive_items;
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
        self.loop_context_items.push(LoopContext {
            is_switch: false,
            break_jump_items: vec![exit_jump],
            continue_jump_items: Vec::new(),
        });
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
        self.loop_context_items.push(LoopContext {
            is_switch: false,
            break_jump_items: Vec::new(),
            continue_jump_items: Vec::new(),
        });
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
        self.loop_context_items.push(LoopContext {
            is_switch: false,
            break_jump_items: exit_jump_items,
            continue_jump_items: Vec::new(),
        });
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
        let subject_slot = self.allocate_temporary();
        self.emit_instruction(Instruction::Copy {
            value_operand: subject_operand,
            result_slot: subject_slot,
        });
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
        self.loop_context_items.push(LoopContext {
            is_switch: true,
            break_jump_items: Vec::new(),
            continue_jump_items: Vec::new(),
        });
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
        let is_continue = keyword_text == "continue";
        if is_continue && self.loop_context_items[context_index].is_switch {
            // PHP warns at compile time and treats it as `break`.
            return Err(self
                .make_unsupported_error("\"continue\" targeting switch".to_string(), source_span));
        }
        let jump_index = self.emit_instruction(Instruction::Jump { target_index: 0 });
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
            } => {
                let variable_slot =
                    self.require_variable_slot(operand_expr, "++/-- on this expression")?;
                self.emit_instruction(Instruction::StepVariable {
                    step_kind: convert_step_kind(*inc_dec_op),
                    variable_slot,
                    result_slot: None,
                });
            }
            ExprKind::Call { .. } => {
                self.compile_call(expr_node, None)?;
            }
            ExprKind::Cast {
                cast_kind: CastKind::Void,
                operand_expr,
            } => self.compile_discarded_expression(operand_expr)?,
            _ => {
                self.compile_expression(expr_node)?;
            }
        }
        Ok(())
    }

    /// Compiles an expression and returns where its value is.
    fn compile_expression(&mut self, expr_node: &ExprNode) -> Result<Operand, CompileError> {
        self.current_line = self.find_line_number(expr_node.source_span);
        let span = expr_node.source_span;
        Ok(match &expr_node.expr_kind {
            ExprKind::Variable(variable_name) => {
                if variable_name.get_byte_slice() == b"this" {
                    return Err(self.make_unsupported_error("$this".to_string(), span));
                }
                Operand::Variable(self.get_variable_slot(variable_name.get_byte_slice()))
            }
            ExprKind::Int(int_value) => self.add_constant(ConstantValue::Int(*int_value)),
            ExprKind::Float(float_value) => self.add_constant(ConstantValue::Float(*float_value)),
            ExprKind::String(string_value) => {
                self.add_constant(ConstantValue::String(string_value.get_byte_slice().into()))
            }
            ExprKind::Name(name_node) => self.compile_constant_name(name_node)?,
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
                let result_slot = self.allocate_temporary();
                self.compile_assignment(target_expr, value_expr, Some(result_slot))?;
                Operand::Temporary(result_slot)
            }
            ExprKind::CompoundAssign {
                binary_op,
                target_expr,
                value_expr,
            } => self.compile_compound_assignment(*binary_op, target_expr, value_expr)?,
            ExprKind::IncDec {
                inc_dec_op,
                operand_expr,
            } => {
                let variable_slot =
                    self.require_variable_slot(operand_expr, "++/-- on this expression")?;
                let result_slot = self.allocate_temporary();
                self.emit_instruction(Instruction::StepVariable {
                    step_kind: convert_step_kind(*inc_dec_op),
                    variable_slot,
                    result_slot: Some(result_slot),
                });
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
                if let ExprKind::Variable(variable_name) = &empty_expr.expr_kind
                    && variable_name.get_byte_slice() != b"this"
                {
                    let variable_slot = self.get_variable_slot(variable_name.get_byte_slice());
                    self.emit_instruction(Instruction::EmptyVariable {
                        variable_slot,
                        result_slot,
                    });
                } else {
                    let value_operand = self.compile_expression(empty_expr)?;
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
            other_kind => {
                return Err(self.make_unsupported_error(describe_expression_kind(other_kind), span));
            }
        })
    }

    fn compile_constant_name(&mut self, name_node: &NameNode) -> Result<Operand, CompileError> {
        let constant_name = self.resolve_global_name(name_node)?;
        let lower_name = constant_name.to_ascii_lowercase();
        Ok(match lower_name.as_slice() {
            b"true" => self.add_constant(ConstantValue::Bool(true)),
            b"false" => self.add_constant(ConstantValue::Bool(false)),
            b"null" => self.add_constant(ConstantValue::Null),
            _ => {
                let name_index =
                    self.add_constant_index(ConstantValue::String(constant_name.into()));
                let result_slot = self.allocate_temporary();
                self.emit_instruction(Instruction::FetchConstant {
                    name_index,
                    result_slot,
                });
                Operand::Temporary(result_slot)
            }
        })
    }

    /// A name outside any namespace: `foo` or `\foo`. Namespaced names
    /// come with namespace support.
    fn resolve_global_name(&self, name_node: &NameNode) -> Result<Vec<u8>, CompileError> {
        let name_bytes = name_node.name_text.get_byte_slice();
        let plain_name = match name_node.name_kind {
            NameKind::Unqualified => name_bytes,
            NameKind::FullyQualified => &name_bytes[1..],
            NameKind::Qualified | NameKind::Relative => {
                return Err(self.make_unsupported_error(
                    "namespaced names".to_string(),
                    name_node.source_span,
                ));
            }
        };
        if plain_name.contains(&b'\\') {
            return Err(
                self.make_unsupported_error("namespaced names".to_string(), name_node.source_span)
            );
        }
        Ok(plain_name.to_vec())
    }

    fn compile_magic_constant(
        &mut self,
        magic_const: MagicConst,
        source_span: SourceSpan,
    ) -> Operand {
        let constant_value = match magic_const {
            MagicConst::Line => ConstantValue::Int(i64::from(self.find_line_number(source_span))),
            MagicConst::File => ConstantValue::String(self.script_path.as_bytes().into()),
            MagicConst::Dir => {
                let dir_path = std::path::Path::new(self.script_path)
                    .parent()
                    .map(|parent_path| parent_path.to_string_lossy().into_owned())
                    .unwrap_or_default();
                ConstantValue::String(dir_path.into_bytes().into())
            }
            // Outside any function, class or namespace these are empty.
            _ => ConstantValue::String(Box::from(&b""[..])),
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
                return Err(self.make_unsupported_error("the |> operator".to_string(), source_span));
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

    /// The left side of `??` or `isset()`: a variable is read without the
    /// "Undefined variable" warning.
    fn compile_quiet_expression(&mut self, expr_node: &ExprNode) -> Result<Operand, CompileError> {
        match &expr_node.expr_kind {
            ExprKind::Variable(variable_name) if variable_name.get_byte_slice() != b"this" => Ok(
                Operand::Variable(self.get_variable_slot(variable_name.get_byte_slice())),
            ),
            _ => self.compile_expression(expr_node),
        }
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

    fn compile_isset_expression(
        &mut self,
        isset_expr_items: &[ExprNode],
    ) -> Result<Operand, CompileError> {
        // isset($a, $b) is isset($a) && isset($b).
        let result_slot = self.allocate_temporary();
        let mut false_jump_items = Vec::new();
        for isset_expr in isset_expr_items {
            let variable_slot =
                self.require_variable_slot(isset_expr, "isset() of this expression")?;
            self.emit_instruction(Instruction::IssetVariable {
                variable_slot,
                result_slot,
            });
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

    fn compile_assignment(
        &mut self,
        target_expr: &ExprNode,
        value_expr: &ExprNode,
        result_slot: Option<u32>,
    ) -> Result<(), CompileError> {
        let variable_slot =
            self.require_variable_slot(target_expr, "assignment to this expression")?;
        let value_operand = self.compile_expression(value_expr)?;
        self.current_line = self.find_line_number(target_expr.source_span);
        self.emit_instruction(Instruction::Assign {
            variable_slot,
            value_operand,
            result_slot,
        });
        Ok(())
    }

    fn compile_compound_assignment(
        &mut self,
        binary_op: BinaryOp,
        target_expr: &ExprNode,
        value_expr: &ExprNode,
    ) -> Result<Operand, CompileError> {
        let variable_slot =
            self.require_variable_slot(target_expr, "assignment to this expression")?;
        let result_slot = self.allocate_temporary();
        if binary_op == BinaryOp::Coalesce {
            let coalesce_jump = self.emit_instruction(Instruction::CoalesceAssignJump {
                variable_slot,
                result_slot: Some(result_slot),
                end_index: 0,
            });
            let value_operand = self.compile_expression(value_expr)?;
            self.emit_instruction(Instruction::Assign {
                variable_slot,
                value_operand,
                result_slot: Some(result_slot),
            });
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
        self.emit_instruction(Instruction::CompoundAssign {
            binary_operator,
            variable_slot,
            value_operand,
            result_slot: Some(result_slot),
        });
        Ok(Operand::Temporary(result_slot))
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
        let ExprKind::Name(name_node) = &callee_expr.expr_kind else {
            return Err(self.make_unsupported_error(
                "calls through a variable".to_string(),
                call_expr.source_span,
            ));
        };
        let function_name = self.resolve_global_name(name_node)?;
        let ArgItemList::List(arg_node_items) = arg_items else {
            return Err(self.make_unsupported_error(
                "first-class callables".to_string(),
                call_expr.source_span,
            ));
        };
        let mut argument_items = Vec::new();
        for arg_node in arg_node_items {
            if arg_node.arg_name.is_some() || arg_node.is_spread {
                return Err(self.make_unsupported_error(
                    "named and spread arguments".to_string(),
                    arg_node.source_span,
                ));
            }
            let argument_operand = self.compile_expression(&arg_node.value_expr)?;
            // PHP reads a variable argument when it is passed, not when
            // the call starts: in `f($i++, $i)` the second one sees the
            // new value.
            let argument_operand = if let Operand::Variable(_) = argument_operand {
                let snapshot_slot = self.allocate_temporary();
                self.emit_instruction(Instruction::Copy {
                    value_operand: argument_operand,
                    result_slot: snapshot_slot,
                });
                Operand::Temporary(snapshot_slot)
            } else {
                argument_operand
            };
            argument_items.push(argument_operand);
        }
        self.current_line = self.find_line_number(call_expr.source_span);
        let name_index = self.add_constant_index(ConstantValue::String(function_name.into()));
        self.emit_instruction(Instruction::CallFunction {
            name_index,
            argument_items,
            result_slot,
        });
        Ok(())
    }

    /// The slot of a plain variable (`$name`), or "unsupported" for
    /// anything else (`$a[0]`, `$obj->p`, `$$name`).
    fn require_variable_slot(
        &mut self,
        expr_node: &ExprNode,
        feature_name: &str,
    ) -> Result<u32, CompileError> {
        match &expr_node.expr_kind {
            ExprKind::Variable(variable_name) if variable_name.get_byte_slice() != b"this" => {
                Ok(self.get_variable_slot(variable_name.get_byte_slice()))
            }
            _ => Err(self.make_unsupported_error(feature_name.to_string(), expr_node.source_span)),
        }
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
            } => *target_index = new_target,
            other_instruction => unreachable!("not a jump: {other_instruction:?}"),
        }
    }

    fn find_line_number(&self, source_span: SourceSpan) -> u32 {
        self.line_index.find_line_column(source_span.start_offset).0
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
                    value_operand: None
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
        assert_eq!(main_function.constant_items.len(), 1);
        assert_eq!(main_function.variable_name_items.len(), 2);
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
            compile_source("<?php foreach ($a as $b) {}"),
            Err(CompileError::Unsupported { .. })
        ));
    }
}
