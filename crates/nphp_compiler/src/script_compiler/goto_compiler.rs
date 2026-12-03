//! `goto` and labels, ported from php-src's `zend_compile_goto`,
//! `zend_compile_label` and `zend_resolve_goto_label`.
//!
//! Labels belong to a function (or to a file's top level). A `goto` may
//! jump to a label defined later, so it is resolved when the function
//! ends, as php-src does in pass two. Like php-src, a `goto` first emits
//! what leaving every loop around it needs (freeing a `foreach` iterator
//! or a `switch` subject), then the jump; when the label is known, the
//! frees for loops the jump doesn't leave become no-ops. The jump goes
//! through the `finally` blocks of the `try` statements it leaves.

use nphp_syntax::SourceSpan;
use nphp_syntax::syntax_tree::IdentNode;

use super::{CompileError, FunctionCompiler, LabelTarget, LoopContext, PendingGoto};
use crate::bytecode::Instruction;

impl<'compile> FunctionCompiler<'compile> {
    /// Opens a loop or `switch` for `break`, `continue` and `goto`.
    pub(super) fn push_loop_context(
        &mut self,
        is_switch: bool,
        break_jump_items: Vec<usize>,
        release_instruction: Option<Instruction>,
    ) {
        let loop_id = self.next_loop_id;
        self.next_loop_id += 1;
        self.loop_context_items.push(LoopContext {
            is_switch,
            break_jump_items,
            continue_jump_items: Vec::new(),
            finally_depth: self.open_finally_items.len(),
            loop_id,
            release_instruction,
        });
    }

    /// `name:`.
    pub(super) fn compile_label_statement(
        &mut self,
        label_ident: &IdentNode,
    ) -> Result<(), CompileError> {
        let label_name = label_ident.name_text.get_byte_slice().to_vec();
        if self.label_target_map.contains_key(&label_name) {
            return Err(self.make_fatal_error(
                format!(
                    "Label '{}' already defined",
                    String::from_utf8_lossy(&label_name)
                ),
                label_ident.source_span,
            ));
        }
        let instruction_index = self.get_next_index();
        self.label_target_map.insert(
            label_name,
            LabelTarget {
                instruction_index,
                loop_id: self
                    .loop_context_items
                    .last()
                    .map(|loop_context| loop_context.loop_id),
            },
        );
        self.last_label_index = Some(instruction_index);
        Ok(())
    }

    /// `label: try { }` must not be the same as `try { label: }`: a label
    /// right before a `try` gets an instruction of its own (php-src emits
    /// a `NOP`), so a `goto` to it leaves the `try` block.
    pub(super) fn separate_label_from_try(&mut self) {
        let next_index = self.get_next_index();
        if self.last_label_index == Some(next_index) {
            self.emit_instruction(Instruction::Jump {
                target_index: next_index + 1,
            });
        }
    }

    /// `goto name;`.
    pub(super) fn compile_goto_statement(&mut self, label_ident: &IdentNode) {
        let loop_id_items: Vec<u32> = self
            .loop_context_items
            .iter()
            .map(|loop_context| loop_context.loop_id)
            .collect();
        let mut release_index_items = Vec::new();
        for loop_position in (0..self.loop_context_items.len()).rev() {
            if let Some(release_instruction) = self.loop_context_items[loop_position]
                .release_instruction
                .clone()
            {
                let release_index = self.emit_instruction(release_instruction);
                release_index_items.push((loop_position, release_index));
            }
        }
        let jump_index = self.emit_instruction(Instruction::Jump { target_index: 0 });
        self.pending_goto_items.push(PendingGoto {
            label_name: label_ident.name_text.get_byte_slice().to_vec(),
            source_span: label_ident.source_span,
            jump_index,
            loop_id_items,
            release_index_items,
        });
    }

    /// Resolves the function's `goto` statements, in the order they were
    /// written: called once its body is compiled.
    pub(super) fn resolve_goto_items(&mut self) -> Result<(), CompileError> {
        let pending_goto_items = std::mem::take(&mut self.pending_goto_items);
        for pending_goto in pending_goto_items {
            self.resolve_goto(&pending_goto)?;
        }
        Ok(())
    }

    fn resolve_goto(&mut self, pending_goto: &PendingGoto) -> Result<(), CompileError> {
        let source_span = pending_goto.source_span;
        let Some(label_target) = self.label_target_map.get(&pending_goto.label_name) else {
            return Err(self.make_fatal_error(
                format!(
                    "'goto' to undefined label '{}'",
                    String::from_utf8_lossy(&pending_goto.label_name)
                ),
                source_span,
            ));
        };
        let target_index = label_target.instruction_index;
        // The loops the jump stays in: the label's loop and those around it.
        let kept_loop_count = match label_target.loop_id {
            None => 0,
            Some(label_loop_id) => {
                match pending_goto
                    .loop_id_items
                    .iter()
                    .position(|loop_id| *loop_id == label_loop_id)
                {
                    Some(loop_position) => loop_position + 1,
                    None => {
                        return Err(self.make_goto_error(
                            "'goto' into loop or switch statement is disallowed",
                            source_span,
                        ));
                    }
                }
            }
        };
        for (loop_position, release_index) in &pending_goto.release_index_items {
            if *loop_position < kept_loop_count {
                self.compiled_function.instruction_items[*release_index] = Instruction::Jump {
                    target_index: *release_index as u32 + 1,
                };
            }
        }
        let jump_index = pending_goto.jump_index as u32;
        self.check_finally_breakout(jump_index, target_index, source_span)?;
        // The innermost `try` with a `finally` that the jump leaves: its
        // `finally` runs first (and the outer ones it leaves, after it).
        let holds_index = |try_region: &crate::bytecode::TryRegion, instruction_index: u32| {
            try_region.try_start <= instruction_index && instruction_index < try_region.catch_end
        };
        let left_region_index = self
            .compiled_function
            .try_region_items
            .iter()
            .enumerate()
            .rev()
            .find(|(_, try_region)| {
                try_region.finally_start.is_some()
                    && holds_index(try_region, jump_index)
                    && !holds_index(try_region, target_index)
            })
            .map(|(region_index, _)| region_index as u32);
        self.compiled_function.instruction_items[pending_goto.jump_index] = match left_region_index
        {
            Some(region_index) => Instruction::JumpViaFinally {
                region_index,
                target_index,
            },
            None => Instruction::Jump { target_index },
        };
        Ok(())
    }

    /// php-src's `zend_check_finally_breakout`.
    fn check_finally_breakout(
        &self,
        jump_index: u32,
        target_index: u32,
        source_span: SourceSpan,
    ) -> Result<(), CompileError> {
        for try_region in &self.compiled_function.try_region_items {
            let (Some(finally_start), Some(finally_end)) =
                (try_region.finally_start, try_region.finally_end)
            else {
                continue;
            };
            let is_target_inside = finally_start <= target_index && target_index <= finally_end;
            let is_jump_before_end = finally_start <= jump_index && jump_index < finally_end;
            if !is_jump_before_end && is_target_inside {
                return Err(
                    self.make_goto_error("jump into a finally block is disallowed", source_span)
                );
            }
            let is_jump_inside = finally_start <= jump_index && jump_index <= finally_end;
            if is_jump_inside && !is_target_inside {
                return Err(
                    self.make_goto_error("jump out of a finally block is disallowed", source_span)
                );
            }
        }
        Ok(())
    }

    fn make_goto_error(&self, error_message: &str, source_span: SourceSpan) -> CompileError {
        self.make_fatal_error(error_message.to_string(), source_span)
    }
}
