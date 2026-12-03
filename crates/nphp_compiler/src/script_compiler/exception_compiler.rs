//! `try`, `catch` and `finally`.
//!
//! Each `try` statement becomes a [`TryRegion`] in the function's table:
//! the VM looks there for where to go when an exception is thrown. The
//! `catch` clauses start with `CatchException` instructions that test the
//! exception's class; when none matches, `Rethrow` passes it on.
//!
//! Leaving a `try` or `catch` block that has a `finally` block (at its
//! end, with `return`, `break` or `continue`) goes through the `finally`
//! block: `JumpViaFinally` and `ReturnViaFinally` record what to do, and
//! the `FinallyEnd` instruction at the end of the block does it.

use nphp_syntax::syntax_tree::{CatchClause, StmtNode};

use super::{CompileError, FunctionCompiler};
use crate::bytecode::{ConstantValue, Instruction, TryRegion};

impl<'compile> FunctionCompiler<'compile> {
    pub(super) fn compile_try_statement(
        &mut self,
        body_items: &[StmtNode],
        catch_items: &[CatchClause],
        finally_items: Option<&[StmtNode]>,
    ) -> Result<(), CompileError> {
        if catch_items.is_empty() && finally_items.is_none() {
            return Err(CompileError::Fatal {
                error_message: "Cannot use try without catch or finally".to_string(),
                line_number: self.current_line,
            });
        }
        self.separate_label_from_try();
        let region_index = self.compiled_function.try_region_items.len() as u32;
        self.compiled_function
            .try_region_items
            .push(TryRegion::default());
        let has_finally = finally_items.is_some();
        if has_finally {
            self.open_finally_items.push(region_index);
        }
        let try_start = self.get_next_index();
        self.compile_statement_items(body_items)?;
        let mut end_jump_items = vec![self.emit_block_exit(region_index, has_finally)];
        let try_end = self.get_next_index();
        for catch_clause in catch_items {
            self.current_line = self.find_line_number(catch_clause.source_span);
            let class_name_index_items = catch_clause
                .type_items
                .iter()
                .map(|name_node| {
                    let class_name = self.resolve_class_name(name_node);
                    self.add_constant_index(ConstantValue::String(class_name.into()))
                })
                .collect();
            let variable_slot = match &catch_clause.var_name {
                Some(var_name) => {
                    let variable_name = var_name.name_text.get_byte_slice();
                    if variable_name == b"this" {
                        return Err(self.make_fatal_error(
                            "Cannot re-assign $this".to_string(),
                            var_name.source_span,
                        ));
                    }
                    Some(self.get_variable_slot(variable_name))
                }
                None => None,
            };
            let catch_index = self.emit_instruction(Instruction::CatchException {
                class_name_index_items,
                variable_slot,
                next_index: 0,
            });
            self.compile_statement_items(&catch_clause.body_items)?;
            end_jump_items.push(self.emit_block_exit(region_index, has_finally));
            self.patch_jump_here(catch_index);
        }
        if !catch_items.is_empty() {
            self.emit_instruction(Instruction::Rethrow);
        }
        let catch_end = self.get_next_index();
        let mut try_region = TryRegion {
            try_start,
            try_end,
            catch_end,
            catch_start: (!catch_items.is_empty()).then_some(try_end),
            finally_start: None,
            finally_end: None,
        };
        if let Some(finally_items) = finally_items {
            self.open_finally_items.pop();
            try_region.finally_start = Some(self.get_next_index());
            self.finally_loop_depth_items
                .push(self.loop_context_items.len());
            self.compile_statement_items(finally_items)?;
            self.finally_loop_depth_items.pop();
            try_region.finally_end =
                Some(self.emit_instruction(Instruction::FinallyEnd { region_index }) as u32);
        }
        self.compiled_function.try_region_items[region_index as usize] = try_region;
        for end_jump in end_jump_items {
            self.patch_jump_here(end_jump);
        }
        Ok(())
    }

    /// The jump at the end of a `try` or `catch` block to after the
    /// statement: through the `finally` block when there is one.
    fn emit_block_exit(&mut self, region_index: u32, has_finally: bool) -> usize {
        if has_finally {
            self.emit_instruction(Instruction::JumpViaFinally {
                region_index,
                target_index: 0,
            })
        } else {
            self.emit_instruction(Instruction::Jump { target_index: 0 })
        }
    }
}
