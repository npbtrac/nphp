//! Closures and arrow functions.
//!
//! A closure compiles to its own function. The code that creates it runs
//! a `MakeClosure` instruction, which copies the variables in its `use`
//! list (or makes them references, for `use (&$x)`) into the new
//! `Closure` object. An arrow function captures, by value, every outer
//! variable its body uses; the compiler finds them by compiling the body
//! first.

use std::collections::HashSet;

use nphp_syntax::SourceSpan;
use nphp_syntax::syntax_tree::{ArrowFn, ClosureNode, StmtKind, StmtNode};

use super::{CompileError, FunctionCompiler};
use crate::bytecode::{CaptureInfo, Instruction, Operand};

impl<'compile> FunctionCompiler<'compile> {
    /// `function ($a) use ($b, &$c) { ... }`.
    pub(super) fn compile_closure_expression(
        &mut self,
        closure_node: &ClosureNode,
        source_span: SourceSpan,
    ) -> Result<Operand, CompileError> {
        if closure_node.by_ref {
            return Err(self.make_unsupported_error(
                "closures that return by reference".to_string(),
                source_span,
            ));
        }
        let parameter_name_set: HashSet<&[u8]> = closure_node
            .param_items
            .iter()
            .map(|param_node| param_node.param_name.name_text.get_byte_slice())
            .collect();
        let mut use_name_set = HashSet::new();
        for closure_use in &closure_node.use_items {
            let use_name = closure_use.var_name.name_text.get_byte_slice();
            let use_text = String::from_utf8_lossy(use_name);
            let use_error = if use_name == b"this" {
                Some("Cannot use $this as lexical variable".to_string())
            } else if matches!(
                use_name,
                b"GLOBALS"
                    | b"_SERVER"
                    | b"_GET"
                    | b"_POST"
                    | b"_FILES"
                    | b"_COOKIE"
                    | b"_SESSION"
                    | b"_REQUEST"
                    | b"_ENV"
            ) {
                Some("Cannot use auto-global as lexical variable".to_string())
            } else if !use_name_set.insert(use_name) {
                Some(format!("Cannot use variable ${use_text} twice"))
            } else if parameter_name_set.contains(use_name) {
                Some(format!(
                    "Cannot use lexical variable ${use_text} as a parameter name"
                ))
            } else {
                None
            };
            if let Some(use_error) = use_error {
                return Err(self.make_fatal_error(use_error, closure_use.var_name.source_span));
            }
        }
        let mut closure_compiler = self.create_closure_compiler(source_span);
        closure_compiler.compiled_function.is_generator = closure_node.is_generator;
        let closure_context = closure_compiler.class_context.clone();
        closure_compiler.compiled_function.attribute_items = closure_compiler
            .compile_attribute_items(
                &closure_node.attribute_items,
                closure_context.as_ref(),
                super::ATTRIBUTE_TARGET_FUNCTION,
                0,
            )?;
        let (deprecation_note, no_discard_note) =
            self.read_attribute_notes(&closure_node.attribute_items);
        closure_compiler.compiled_function.deprecation_note = deprecation_note;
        closure_compiler.compiled_function.no_discard_note = no_discard_note;
        closure_compiler.compile_parameter_items(&closure_node.param_items)?;
        closure_compiler.bind_superglobal_items(source_span);
        if let Some(return_type) = &closure_node.return_type {
            closure_compiler.compile_return_type(return_type)?;
        }
        let mut capture_items = Vec::new();
        for closure_use in &closure_node.use_items {
            let use_name = closure_use.var_name.name_text.get_byte_slice();
            // `static $x` of the same name is then a duplicate.
            closure_compiler.static_name_items.insert(use_name.to_vec());
            capture_items.push((
                closure_compiler.get_variable_slot(use_name),
                use_name.to_vec(),
                closure_use.by_ref,
            ));
        }
        closure_compiler.compile_statement_items(&closure_node.body_items)?;
        closure_compiler.resolve_goto_items()?;
        closure_compiler.emit_instruction(Instruction::Return {
            value_operand: None,
        });
        let function_index = self.push_closure_function(closure_compiler);
        let capture_items = capture_items
            .into_iter()
            .map(|(target_slot, use_name, is_by_reference)| CaptureInfo {
                source_slot: self.get_variable_slot(&use_name),
                target_slot,
                is_by_reference,
            })
            .collect();
        self.current_line = self.find_line_number(source_span);
        let result_slot = self.allocate_temporary();
        self.emit_instruction(Instruction::MakeClosure {
            function_index,
            capture_items,
            is_static: closure_node.is_static,
            is_arrow: false,
            result_slot,
        });
        Ok(Operand::Temporary(result_slot))
    }

    /// `fn ($a) => $a + $b`: `$b` is captured by value.
    pub(super) fn compile_arrow_function(
        &mut self,
        arrow_fn: &ArrowFn,
        source_span: SourceSpan,
    ) -> Result<Operand, CompileError> {
        if arrow_fn.by_ref {
            return Err(self.make_unsupported_error(
                "arrow functions that return by reference".to_string(),
                source_span,
            ));
        }
        let mut closure_compiler = self.create_closure_compiler(source_span);
        closure_compiler.compiled_function.is_generator = arrow_fn.is_generator;
        let closure_context = closure_compiler.class_context.clone();
        closure_compiler.compiled_function.attribute_items = closure_compiler
            .compile_attribute_items(
                &arrow_fn.attribute_items,
                closure_context.as_ref(),
                super::ATTRIBUTE_TARGET_FUNCTION,
                0,
            )?;
        let (deprecation_note, no_discard_note) =
            self.read_attribute_notes(&arrow_fn.attribute_items);
        closure_compiler.compiled_function.deprecation_note = deprecation_note;
        closure_compiler.compiled_function.no_discard_note = no_discard_note;
        closure_compiler.compile_parameter_items(&arrow_fn.param_items)?;
        if let Some(return_type) = &arrow_fn.return_type {
            closure_compiler.compile_return_type(return_type)?;
        }
        // Bound before the count, so the auto-globals aren't captured.
        closure_compiler.bind_superglobal_items(source_span);
        let parameter_count = closure_compiler.compiled_function.variable_name_items.len();
        closure_compiler.compile_statement_items(&[StmtNode {
            stmt_kind: StmtKind::Return(Some(arrow_fn.body_expr.clone())),
            source_span: arrow_fn.body_expr.source_span,
        }])?;
        // Every other variable the body uses comes from the outer scope.
        let captured_name_items: Vec<(u32, Box<[u8]>)> = closure_compiler
            .compiled_function
            .variable_name_items
            .iter()
            .enumerate()
            .skip(parameter_count)
            .map(|(target_slot, variable_name)| (target_slot as u32, variable_name.clone()))
            .collect();
        let function_index = self.push_closure_function(closure_compiler);
        let capture_items = captured_name_items
            .into_iter()
            .map(|(target_slot, variable_name)| CaptureInfo {
                source_slot: self.get_variable_slot(&variable_name),
                target_slot,
                is_by_reference: false,
            })
            .collect();
        self.current_line = self.find_line_number(source_span);
        let result_slot = self.allocate_temporary();
        self.emit_instruction(Instruction::MakeClosure {
            function_index,
            capture_items,
            is_static: arrow_fn.is_static,
            is_arrow: true,
            result_slot,
        });
        Ok(Operand::Temporary(result_slot))
    }

    /// A compiler for a closure's body, in the class scope of the code
    /// around it.
    fn create_closure_compiler(&self, source_span: SourceSpan) -> FunctionCompiler<'compile> {
        let mut closure_compiler = FunctionCompiler::create_compiler(
            self.line_index,
            self.source_code,
            self.script_path,
            self.script_state,
            Box::from(&b"{closure}"[..]),
        );
        closure_compiler.is_closure = true;
        closure_compiler.class_context = self.class_context.clone().map(|mut class_context| {
            class_context.method_name = Vec::new();
            class_context.property_name = Vec::new();
            class_context
        });
        closure_compiler.current_line = self.find_line_number(source_span);
        closure_compiler.compiled_function.declared_line = closure_compiler.current_line;
        closure_compiler.compiled_function.end_line = self.find_end_line(source_span);
        closure_compiler.compiled_function.is_closure = true;
        closure_compiler.compiled_function.closure_scope_label = self.get_closure_scope_label();
        closure_compiler
    }

    /// What a closure written here is named after: `f()` or `A::m()`;
    /// `None` at a file's top level or in another closure (known when the
    /// code runs).
    fn get_closure_scope_label(&self) -> Option<Box<[u8]>> {
        if self.is_closure || self.is_main_function {
            return None;
        }
        let mut scope_label = self.get_display_name();
        scope_label.extend_from_slice(b"()");
        Some(scope_label.into())
    }

    fn push_closure_function(&self, closure_compiler: FunctionCompiler<'compile>) -> u32 {
        let mut script_state = self.script_state.borrow_mut();
        script_state
            .function_items
            .push(closure_compiler.compiled_function);
        (script_state.function_items.len() - 1) as u32
    }
}
