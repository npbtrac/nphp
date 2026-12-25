//! What a compiled program needs of nphp's extensions (epic 34, story 1;
//! dev-docs/10-extensions.md), noted while the script is compiled: those
//! whose functions, settings and constants it names, and whether it looks
//! for names only known when it runs. Then it carries all that could have
//! such a name: a program that is smaller must not answer otherwise.

use crate::extension_registry::{
    EXTENSION_ITEMS, FunctionIndex, find_constant, find_entry, find_lower_function, find_setting,
};
use crate::script_bytecode::{CodeInstruction, ValueOperand};
use crate::script_program::{ScriptConstant, ScriptExpression};
use crate::value_rules::{
    ARRAY_CALL_FUNCTION, CALLABLE_FUNCTION, CONSTANT_FUNCTION, DEFINE_FUNCTION, DEFINED_FUNCTION,
    EXISTS_FUNCTION, INI_ALTER_FUNCTION, INI_GET_FUNCTION, INI_RESTORE_FUNCTION, INI_SET_FUNCTION,
    REGISTER_SHUTDOWN_FUNCTION, SET_HANDLER_FUNCTION, USER_CALL_FUNCTION,
};
use crate::value_types::TypeSet;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ExtensionNeeds {
    /// The extensions the script names something of, by their place in
    /// [`EXTENSION_ITEMS`].
    named_extensions: Vec<usize>,
    finds_functions: bool,
    finds_settings: bool,
    finds_constants: bool,
    /// Whether code nobody knows yet may run: `eval`, a file found then.
    runs_other_code: bool,
    /// Whether it calls a function of an extension that calls the script.
    pub calls_back: bool,
}

impl ExtensionNeeds {
    /// The extensions a compiled program carries, in the order of
    /// [`EXTENSION_ITEMS`], and whether the script names it: the code of
    /// one it only could name is made ready to run the first time it does.
    pub fn list_carried(&self) -> Vec<(usize, bool)> {
        (0..EXTENSION_ITEMS.len())
            .map(|extension_index| {
                let is_named = self.named_extensions.contains(&extension_index);
                (extension_index, is_named)
            })
            .filter(|&(extension_index, is_named)| {
                let extension_facts = &EXTENSION_ITEMS[extension_index];
                self.runs_other_code
                    || is_named
                    || self.finds_functions && extension_facts.function_count > 0
                    || self.finds_settings && extension_facts.setting_count > 0
                    || self.finds_constants && !extension_facts.constant_items.is_empty()
            })
            .collect()
    }

    /// An instruction of the program.
    pub fn note_instruction(
        &mut self,
        code_instruction: CodeInstruction,
        constant_items: &[ScriptConstant],
    ) {
        match code_instruction {
            CodeInstruction::CallExtension { function_index, .. }
            | CodeInstruction::CallExtensionSlots { function_index, .. } => {
                self.note_function(function_index);
                self.calls_back |= find_entry(function_index).function_facts.calls_script;
            }
            CodeInstruction::FindFunction {
                name_operand: found_operand,
                ..
            }
            | CodeInstruction::CheckFunction {
                checked_operand: found_operand,
                ..
            } => self.note_found_name(found_operand, constant_items),
            CodeInstruction::CheckType {
                source_operand,
                type_set,
                ..
            } if type_set.has_types(TypeSet::CALLABLE_TYPE) => {
                self.note_found_name(source_operand, constant_items);
            }
            CodeInstruction::EvalCode { .. } | CodeInstruction::IncludePath { .. } => {
                self.runs_other_code = true;
            }
            _ => {}
        }
    }

    fn note_function(&mut self, function_index: FunctionIndex) {
        self.add_extension(find_entry(function_index).extension_index as usize);
    }

    fn add_extension(&mut self, extension_index: usize) {
        if !self.named_extensions.contains(&extension_index) {
            self.named_extensions.push(extension_index);
        }
    }

    /// A value looked for as a function.
    fn note_found_name(&mut self, found_operand: ValueOperand, constant_items: &[ScriptConstant]) {
        match found_operand {
            ValueOperand::ConstantValue(_) => {}
            ValueOperand::ConstantItem(constant_index) => {
                if let Some(ScriptConstant::TextBytes(name_bytes)) =
                    constant_items.get(constant_index as usize)
                {
                    self.note_function_name(name_bytes);
                }
            }
            ValueOperand::SlotValue(_) => self.note_any_name(),
        }
    }

    /// A name written in the script that is looked for as a function. One
    /// of nphp's own functions may look for a name itself, with values
    /// nobody knows here.
    fn note_function_name(&mut self, name_bytes: &[u8]) {
        let bare_name = name_bytes.strip_prefix(b"\\").unwrap_or(name_bytes);
        let lower_name = bare_name.to_ascii_lowercase();
        if let Some(function_index) = find_lower_function(&lower_name) {
            self.note_function(function_index);
        } else if crate::script_bytecode::find_named_own(&lower_name).is_some_and(finds_names) {
            self.note_any_name();
        }
    }

    /// A function nobody knows here: it may be one of nphp's own that
    /// looks for a function, a setting or a constant.
    fn note_any_name(&mut self) {
        self.finds_functions = true;
        self.finds_settings = true;
        self.finds_constants = true;
    }

    /// A call of nphp's own function `own_number`, which may look for a
    /// name among its values.
    pub fn note_own_call(
        &mut self,
        own_number: i64,
        argument_items: &[ScriptExpression],
        has_names: bool,
    ) {
        if !finds_names(own_number) {
            return;
        }
        // The name is the first value; one given by name may be anywhere.
        let looked_count = if has_names { argument_items.len() } else { 1 };
        for argument_value in argument_items.iter().take(looked_count) {
            let name_bytes = match argument_value {
                ScriptExpression::ConstantValue(ScriptConstant::TextBytes(name_bytes)) => {
                    Some(name_bytes)
                }
                ScriptExpression::ConstantValue(_) => continue,
                _ => None,
            };
            match (own_number, name_bytes) {
                (
                    INI_GET_FUNCTION | INI_SET_FUNCTION | INI_ALTER_FUNCTION | INI_RESTORE_FUNCTION,
                    None,
                ) => self.finds_settings = true,
                (
                    INI_GET_FUNCTION | INI_SET_FUNCTION | INI_ALTER_FUNCTION | INI_RESTORE_FUNCTION,
                    Some(setting_name),
                ) => {
                    if let Some(setting_index) = find_setting(setting_name) {
                        self.add_owner(|extension_facts| {
                            (extension_facts.first_setting
                                ..extension_facts.first_setting + extension_facts.setting_count)
                                .contains(&setting_index)
                        });
                    }
                }
                (CONSTANT_FUNCTION | DEFINE_FUNCTION | DEFINED_FUNCTION, None) => {
                    self.finds_constants = true;
                }
                (CONSTANT_FUNCTION | DEFINE_FUNCTION | DEFINED_FUNCTION, Some(constant_name)) => {
                    let bare_name = constant_name.strip_prefix(b"\\").unwrap_or(constant_name);
                    if let Some(constant_item) = find_constant(bare_name) {
                        self.add_owner(|extension_facts| {
                            extension_facts
                                .constant_items
                                .iter()
                                .any(|owned_item| core::ptr::eq(owned_item, constant_item))
                        });
                    }
                }
                (_, None) => self.note_any_name(),
                (_, Some(function_name)) => self.note_function_name(function_name),
            }
        }
    }

    fn add_owner(&mut self, is_owner: impl Fn(&crate::extension_registry::ExtensionFacts) -> bool) {
        if let Some(extension_index) = EXTENSION_ITEMS.iter().position(is_owner) {
            self.add_extension(extension_index);
        }
    }
}

/// Whether nphp's own function looks for what a value names.
fn finds_names(own_number: i64) -> bool {
    matches!(
        own_number,
        EXISTS_FUNCTION
            | CALLABLE_FUNCTION
            | USER_CALL_FUNCTION
            | ARRAY_CALL_FUNCTION
            | SET_HANDLER_FUNCTION
            | REGISTER_SHUTDOWN_FUNCTION
            | INI_GET_FUNCTION
            | INI_SET_FUNCTION
            | INI_ALTER_FUNCTION
            | INI_RESTORE_FUNCTION
            | CONSTANT_FUNCTION
            | DEFINE_FUNCTION
            | DEFINED_FUNCTION
    )
}
