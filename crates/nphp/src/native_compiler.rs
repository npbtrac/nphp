//! Compiler mode: turns a script's instructions
//! ([`crate::script_bytecode`]) into a Linux x86-64 program, written as a
//! static ELF file by nphp itself: no assembler, no linker, no libc. The
//! program runs with no nphp and no PHP installed, and behaves as
//! interpreter mode does: the same output, the same `rand()` (wyrand and
//! Lemire's method, seeded by `getrandom`), the same error messages and
//! exit codes.
//!
//! The program's file holds its headers, the runtime written in Rust
//! (`runtime/native_runtime.rs`, which `build.rs` builds), the code
//! written here, and the constant data; [`native_layout`] says where.
//!
//! The program's memory, all at `DATA_ADDRESS` and pointed to by rbx:
//! a few fixed fields, the web server's fields, the strings' heap state,
//! the 64 KiB output buffer, the server's buffers for a request, then the
//! slots: a 16-byte cell for each variable and temporary value, with its
//! type in the byte at [`CELL_TAG_OFFSET`] (no value yet: 0).
//!
//! With `--http` or `--fastcgi` the program is a web server instead
//! ([`native_server`]).

#[path = "native_arrays.rs"]
mod native_arrays;
use native_arrays::{JoinedItems, JoinedKeyRead, JoinedKeyWrite, ListTurns, WalkTurns};
#[path = "native_server.rs"]
mod native_server;

use crate::array_blocks::{
    ARRAY_HEADER_SIZE, ARRAY_KIND, ArrayKey, ArrayView, ELEMENT_COUNT_OFFSET, LIST_FORM,
    MOST_REFILLED_VALUES, NEXT_KEY_OFFSET, POINTER_PLACE_OFFSET, UNCOUNTED_USES, WRITTEN_FORM,
    WRITTEN_SEED, hash_array_key, is_text_hash,
};
use crate::array_items::create_table_index;
use crate::closure_blocks::{FIRST_VALUE_OFFSET, FUNCTION_NUMBER_OFFSET, PROGRAM_MARK_OFFSET};
use crate::extension_pieces::{CarriedExtension, CarriedExtensions, CompiledPiece};
use crate::extension_registry::{FunctionIndex, find_lower_function};
use crate::key_texts::{is_packed_word, pack_key_bytes};
use crate::native_layout::{
    ARRAY_CALL_FIELD, ARRAY_TAG, ARRAYS_RUNTIME_ADDRESS, BUILT_IN_MEMORY_LIMIT, CALL_RULE_FIELD,
    CALL_TRACE_SIZE, CALLED_CLOSURE_FIELD, CAST_PART_FACT, CELL_SIZE, CELL_TAG_OFFSET,
    CHANGE_RESULT_FACT, CHANGE_SPREAD_FACT, CHANGE_STRICT_FACT, CLOSURE_TAG, CODE_ADDRESS,
    CODE_END_ADDRESS, DATA_ADDRESS, ERROR_LEVEL_FIELD, EVAL_LINKS_FIELD, EVAL_LINKS_SIZE,
    EVAL_RUNTIME_ADDRESS, EXIT_STATUS_FIELD, EXTENSION_NAME_INDEX, EXTENSION_RECORD_LINE,
    EXTENSION_TABLE_FIELD, FAILED_CALL_TAG, FALSE_TAG, FLOAT_TAG, FUNCTION_ENTRIES_START,
    FUNCTION_ENTRY_SIZE, FUNCTION_FILTER_SIZE, GIVEN_COUNT_SLOT, GLOBAL_BASE_FIELD,
    GLOBAL_TABLE_FIELD, GLOBAL_USE_FIELD, HANDLER_CALL_FIELD, HEAP_STATE_FIELD, HEAP_STATE_SIZE,
    HIDDEN_NAME_LENGTH, INCLUDE_COUNT_FIELD, INCLUDE_MARKS_FIELD, INCLUDE_TABLE_FIELD,
    INCLUDE_TOP_FIELD, INTEGER_TAG, INTERNAL_PLACE_FLAG, KEY_PARTS_SHIFT, LINKS_GLOBALS_USE,
    LOOSE_PART_FACT, MAKES_REFERENCES_USE, MEMORY_LIMIT_FIELD, MESSAGE_FIELD,
    NAMES_RUNTIME_ADDRESS, NULL_TAG, NUMBER_CALL_FIELD, NUMBERS_RUNTIME_ADDRESS, OUTPUT_LINK_FIELD,
    PENDING_FIELD, PLACE_PATH_OFFSET, POWER_PATH_FIELD, REACHES_GLOBALS_USE, RETURN_CELL_FIELD,
    ROOT_BUFFER_SIZE, RUNTIME_ADDRESS, SEEDED_STATE_FIELD, SETTINGS_BLOCK_FIELD,
    SHARED_PARAMETER_FLAG, SHARED_REST_FLAG, SHARED_RESULT_FLAG, SHOW_RULE_FIELD, SPARE_CELL_FIELD,
    STACK_MARGIN_SIZE, STATIC_COUNT, STORE_TAG, STRICT_CALL_FACT, STRICT_PLACE_FLAG,
    STRICT_SCOPE_USE, TARGET_CELL_SHIFT, TEXT_CALL_FIELD, TEXT_HEADER_SIZE, TEXT_LENGTH_OFFSET,
    TEXT_TAG, TEXTS_RUNTIME_ADDRESS, TIME_PENDING_FIELD, TRACE_TABLE_FIELD, TRUE_TAG,
    TYPES_RUNTIME_ADDRESS, UNSET_TAG,
};
use crate::number_functions::BELOW_HALF_BITS;
use crate::php_messages::{E_ALL, E_WARNING, SILENCE_MASK, ThrownClass};
use crate::reference_blocks::{AskedUse, find_unbuilt_text};
use crate::request_protocol::find_script_name;
use crate::scope_names::ScopeNames;
use crate::script_bytecode::{
    AskedPlace, BytecodeProgram, CallFailure, ChangedCopy, ClosureStep, CodeInstruction,
    FRAME_MEMORY_SIZE, FrameLayout, GLOBAL_FRAME, INNER_PLACE_SHIFT, InlineSite, InstructionPlace,
    JOINED_PART_COUNT, MAX_CALL_DEPTH, NO_RESULT_SLOT, PartOperand, PlaceItem,
    SHORT_ARGUMENT_COUNT, SPREAD_CHANGE_BIT, STRICT_CALL_BIT, SetVariableMap, SharingSource,
    StoredOperand, ValueOperand, WholeCast, compile_bytecode, find_added_slot, find_array_refill,
    find_changed_copy, find_character_jump, find_jump_target, find_once_read_texts,
    find_remade_array, find_set_variables, find_whole_cast, find_written_slot, list_operands,
    list_shown_slots, replace_operand, view_constant,
};
use crate::script_error::{ErrorKind, ScriptError};
use crate::script_program::{NameMap, ScriptConstant, ScriptProgram, describe_shared_argument};
use crate::script_reader::is_php_function;
use crate::seeded_source::{NEXT_INDEX_OFFSET, READY_WORD_COUNT, READY_WORDS_OFFSET};
use crate::slot_types::{SlotFact, SlotKinds, SlotTypes};
use crate::text_parts::gives_new_text;
use crate::value_rules::CLOSURE_NUMBER_BASE;
use crate::value_rules::float_power::PATH_FUSED;
use crate::value_rules::{
    ABSOLUTE_FUNCTION, ARRAY_CALL_FUNCTION, ArithmeticOperator, BREAK_LINES_FUNCTION,
    CHANGE_CASE_FUNCTION, CHUNK_ARRAY_FUNCTION, COLLATE_FUNCTION, COLUMN_FUNCTION,
    COMBINE_FUNCTION, COMMON_LOG_FUNCTION, COMPARE_ANY_CASE_FUNCTION,
    COMPARE_NATURALLY_ANY_CASE_FUNCTION, COMPARE_NATURALLY_FUNCTION, COMPARE_PART_FUNCTION,
    COMPARE_STARTS_ANY_CASE_FUNCTION, COMPARE_STARTS_FUNCTION, COMPARE_TEXTS_FUNCTION,
    COMPARE_VERSIONS_FUNCTION, CONSTANT_FUNCTION, CONVERT_BASE_FUNCTION, COUNT_ALIKE_FUNCTION,
    COUNT_ARGUMENTS_FUNCTION, COUNT_BYTES_FUNCTION, COUNT_FOUND_FUNCTION, COUNT_RANGE_LOOK,
    COUNT_REPLACED_ANY_CASE_FUNCTION, COUNT_REPLACED_FUNCTION, COUNT_RESULT_LOOK,
    COUNT_START_IN_FUNCTION, COUNT_START_OUT_FUNCTION, COUNT_VALUES_FUNCTION, COUNT_WORDS_FUNCTION,
    CREATE_BYTE_FUNCTION, CUT_ANY_CASE_FUNCTION, CUT_AT_ANY_FUNCTION, CUT_FOUND_ALIAS_FUNCTION,
    CUT_FOUND_FUNCTION, CUT_LAST_FUNCTION, CUT_TEXT_FUNCTION, CastKind, ComparisonOperator,
    DECREMENT_TEXT_FUNCTION, DEFINED_FUNCTION, DIVIDE_FLOAT_FUNCTION, DIVIDE_WHOLE_FUNCTION,
    ENDS_TEXT_FUNCTION, ERROR_REPORTING_FUNCTION, EXPONENTIAL_FUNCTION, FILL_KEYS_FUNCTION,
    FILL_LIST_FUNCTION, FIND_ANY_CASE_FUNCTION, FIND_LAST_ANY_CASE_FUNCTION, FIND_LAST_FUNCTION,
    FIND_TEXT_FUNCTION, FIRST_ARRAY_FUNCTION, FIRST_KEY_FUNCTION, FIRST_VALUE_FUNCTION,
    FLIP_ARRAY_FUNCTION, FindKind, FunctionFailure, GET_HANDLER_FUNCTION, GIVEN_VALUE,
    GREATEST_FUNCTION, GREATEST_PAIR_FUNCTION, HOLDS_TEXT_FUNCTION, HYPOTENUSE_FUNCTION,
    INCLUDED_FILES_FUNCTION, INCREMENT_TEXT_FUNCTION, INI_GET_FUNCTION, INI_RESTORE_FUNCTION,
    INI_SET_FUNCTION, INTEGER_VALUE_FUNCTION, IS_FINITE_FUNCTION, IS_INFINITE_FUNCTION,
    IS_LIST_FUNCTION, IS_NAN_FUNCTION, JOIN_ITEMS_ALIAS_FUNCTION, JOIN_ITEMS_FUNCTION,
    JOINED_KEY_LOOK, KEEP_ARRAY_LOOK, KEY_EXISTS_FUNCTION, LAST_KEY_FUNCTION, LAST_VALUE_FUNCTION,
    LEAST_FUNCTION, LEAST_PAIR_FUNCTION, LIST_ARGUMENTS_FUNCTION, LIST_KEYS_FUNCTION,
    LIST_PIECES_FUNCTION, LIST_VALUES_FUNCTION, LOWER_FIRST_FUNCTION, LOWER_TEXT_FUNCTION,
    MEASURE_ALIKE_FUNCTION, MEASURE_DISTANCE_FUNCTION, MERGE_DEEP_FUNCTION, MERGE_FUNCTION,
    MERSENNE_RAND_FUNCTION, MERSENNE_SEED_FUNCTION, NAME_TABLE_ENTRY_SIZE, NAME_TABLE_HEADER_SIZE,
    NAMED_KEY_FUNCTION, NAMED_SEARCH_FUNCTION, NATURAL_LOG_FUNCTION, NameFailure, NameFilter,
    NumberValue, OffsetReadKind, PAD_ARRAY_FUNCTION, PAD_TEXT_FUNCTION, PARSE_QUANTITY_FUNCTION,
    PHONE_CODE_FUNCTION, PICK_KEYS_FUNCTION, PLAN_COLUMN_LOOK, PLAN_COUNTS_LOOK, PLAN_FLOATS_LOOK,
    PLAN_KEYS_LOOK, PLAN_MATCHES_LOOK, PLAN_RANGE_LOOK, PLAN_ROWS_LOOK, PLAN_VALUES_LOOK,
    PRODUCT_FUNCTION, PointerUse, RAISE_FLOAT_FUNCTION, RAISE_FUNCTION, RAND_FUNCTION,
    RANGE_FUNCTION, READ_ARGUMENT_FUNCTION, READ_BINARY_FUNCTION, READ_BYTE_FUNCTION,
    READ_COLUMN_LOOK, READ_COUNTS_LOOK, READ_FIELDS_FUNCTION, READ_FLOATS_LOOK, READ_HEX_FUNCTION,
    READ_KEYS_LOOK, READ_OCTAL_FUNCTION, READ_RANGE_LOOK, READ_ROWS_LOOK, READ_TOKEN_FUNCTION,
    READ_VALUES_LOOK, REGISTER_SHUTDOWN_FUNCTION, REMAINDER_FUNCTION, REORDER_HEBREW_FUNCTION,
    REPEAT_TEXT_FUNCTION, REPLACE_ANY_CASE_FUNCTION, REPLACE_DEEP_FUNCTION, REPLACE_ITEMS_FUNCTION,
    REPLACE_PART_FUNCTION, REPLACE_TEXTS_FUNCTION, REQUIRED_FILES_FUNCTION,
    RESTORE_HANDLER_FUNCTION, REVERSE_ARRAY_FUNCTION, REVERSE_TEXT_FUNCTION,
    ROTATE_LETTERS_FUNCTION, ROUND_DOWN_FUNCTION, ROUND_FUNCTION, ROUND_UP_FUNCTION,
    SEARCH_FUNCTION, SEED_FUNCTION, SET_HANDLER_FUNCTION, SHUFFLE_TEXT_FUNCTION,
    SLICE_ARRAY_FUNCTION, SOUND_CODE_FUNCTION, SPECIAL_NAME_FLAG, SPLIT_CHUNKS_FUNCTION,
    SPLIT_TEXT_FUNCTION, SPREAD_ARRAY_CALL, SPREAD_CALL, SQUARE_ROOT_FUNCTION,
    STARTS_TEXT_FUNCTION, STRIP_TAGS_FUNCTION, SUM_COUNTS_LOOK, SUM_FUNCTION, ScopeUse,
    StepDirection, TEXT_LENGTH_FUNCTION, TIME_LIMIT_FUNCTION, TRANSLATE_TEXT_FUNCTION,
    TRIGGER_ERROR_FUNCTION, TRIM_BOTH_FUNCTION, TRIM_END_ALIAS_FUNCTION, TRIM_END_FUNCTION,
    TRIM_START_FUNCTION, UNIQUE_VALUES_FUNCTION, UPPER_FIRST_FUNCTION, UPPER_TEXT_FUNCTION,
    UPPER_WORDS_FUNCTION, USER_CALL_FUNCTION, USER_ERROR_FUNCTION, ValueBuffer, ValueView,
    WRAP_WORDS_FUNCTION, WRITE_BINARY_FUNCTION, WRITE_HEX_FUNCTION, WRITE_OCTAL_FUNCTION,
    find_own_name, find_part_number, format_value, gives_new_array, is_array_function, is_cut_part,
    is_number_function, is_text_function, is_text_operation, is_unshown_call, read_plain_number,
    write_missing_argument,
};
use crate::value_types::{CallRule, RefusedValue, StrictRule, TypeSet, write_type_refusal};
use crate::whole_loops::{
    SlotSet, WholeLoop, find_whole_loops, has_whole_form, list_written_slots,
};
use crate::x86_assembler::*;
use native_server::{
    HEAD_BUFFER_SIZE, OUTPUT_MODE_FIELD, PARAMS_BUFFER_SIZE, PLAIN_OUTPUT, SAVED_STACK_FIELD,
    SERVER_FIELDS_END, STACK_LIMIT_FIELD, STACK_TOP_FIELD, ServedScript, ServerLabels,
};
use std::collections::{BTreeMap, HashMap};

/// The runtime every program carries, and its routines' addresses.
const RUNTIME_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/native_runtime.bin"));
/// The runtime's piece for variables and functions found by name, which
/// only a program that finds some carries, at [`NAMES_RUNTIME_ADDRESS`].
const NAMES_RUNTIME_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/names_runtime.bin"));
const _: () =
    assert!(NAMES_RUNTIME_BYTES.len() as u64 <= TYPES_RUNTIME_ADDRESS - NAMES_RUNTIME_ADDRESS);
/// The runtime's piece for types, which only a program that checks some
/// while it runs carries, at [`TYPES_RUNTIME_ADDRESS`].
const TYPES_RUNTIME_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/types_runtime.bin"));
const _: () = assert!(TYPES_RUNTIME_BYTES.len() as u64 <= DATA_ADDRESS - TYPES_RUNTIME_ADDRESS);
/// The runtime's piece for `eval` (nphp's reader and interpreter), which
/// only a program that uses `eval` carries, at [`EVAL_RUNTIME_ADDRESS`].
const EVAL_RUNTIME_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/eval_runtime.bin"));
const _: () =
    assert!(EVAL_RUNTIME_BYTES.len() as u64 <= TEXTS_RUNTIME_ADDRESS - EVAL_RUNTIME_ADDRESS);
/// The runtime's piece for PHP's functions on numbers, which only a
/// program that can call one carries, at [`NUMBERS_RUNTIME_ADDRESS`].
const NUMBERS_RUNTIME_BYTES: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/numbers_runtime.bin"));
const _: () =
    assert!(NUMBERS_RUNTIME_BYTES.len() as u64 <= NAMES_RUNTIME_ADDRESS - NUMBERS_RUNTIME_ADDRESS);
/// The runtime's piece for PHP's functions on arrays, which only a
/// program that can call one carries, at [`ARRAYS_RUNTIME_ADDRESS`].
const ARRAYS_RUNTIME_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/arrays_runtime.bin"));
const _: () =
    assert!(ARRAYS_RUNTIME_BYTES.len() as u64 <= NUMBERS_RUNTIME_ADDRESS - ARRAYS_RUNTIME_ADDRESS);
/// The runtime's piece for PHP's functions that print or format, which only
/// a program that can call one carries, at [`TEXTS_RUNTIME_ADDRESS`].
const TEXTS_RUNTIME_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/texts_runtime.bin"));
const _: () =
    assert!(TEXTS_RUNTIME_BYTES.len() as u64 <= ARRAYS_RUNTIME_ADDRESS - TEXTS_RUNTIME_ADDRESS);
mod native_runtime_symbols {
    #![allow(dead_code)]
    include!(concat!(env!("OUT_DIR"), "/native_runtime_symbols.rs"));
}
use native_runtime_symbols::{
    NPHP_ADD_ARRAY_VALUES_ADDRESS, NPHP_ADD_BY_JOINED_NAME_ADDRESS, NPHP_ADD_ELEMENT_ADDRESS,
    NPHP_ADD_TURNS_ADDRESS, NPHP_ADD_VALUE_COUNTS_ADDRESS, NPHP_APPEND_TURNS_ADDRESS,
    NPHP_ASK_PARAMETER_ADDRESS, NPHP_BIND_RESULT_ADDRESS, NPHP_BREAK_LINES_PART_ADDRESS,
    NPHP_CALL_ARRAY_ADDRESS, NPHP_CALL_ARRAY_LIST_ADDRESS, NPHP_CALL_CONVERT_BASE_ADDRESS,
    NPHP_CALL_ERROR_REPORTING_ADDRESS, NPHP_CALL_EVAL_ARRAY_ADDRESS, NPHP_CALL_EVAL_NUMBER_ADDRESS,
    NPHP_CALL_EVAL_TEXT_ADDRESS, NPHP_CALL_GET_HANDLER_ADDRESS, NPHP_CALL_GET_SETTING_ADDRESS,
    NPHP_CALL_GREATEST_ADDRESS, NPHP_CALL_GREATEST_LIST_ADDRESS, NPHP_CALL_KNOWN_ADDRESS,
    NPHP_CALL_LEAST_ADDRESS, NPHP_CALL_LEAST_LIST_ADDRESS, NPHP_CALL_LIMIT_TIME_ADDRESS,
    NPHP_CALL_LIST_FILES_ADDRESS, NPHP_CALL_NUMBER_ADDRESS, NPHP_CALL_PARSE_QUANTITY_ADDRESS,
    NPHP_CALL_RAISE_ADDRESS, NPHP_CALL_READ_BINARY_ADDRESS, NPHP_CALL_READ_HEX_ADDRESS,
    NPHP_CALL_READ_OCTAL_ADDRESS, NPHP_CALL_READ_WHOLE_ADDRESS, NPHP_CALL_RESTORE_HANDLER_ADDRESS,
    NPHP_CALL_RESTORE_SETTING_ADDRESS, NPHP_CALL_ROUND_ADDRESS, NPHP_CALL_SET_HANDLER_ADDRESS,
    NPHP_CALL_SET_SETTING_ADDRESS, NPHP_CALL_TEXT_ADDRESS, NPHP_CALL_TEXT_LIST_ADDRESS,
    NPHP_CALL_TRIGGER_ERROR_ADDRESS, NPHP_CALL_WRITE_BINARY_ADDRESS, NPHP_CALL_WRITE_HEX_ADDRESS,
    NPHP_CALL_WRITE_OCTAL_ADDRESS, NPHP_CAST_VALUE_ADDRESS, NPHP_CHANGE_KEY_CASE_ADDRESS,
    NPHP_CHANGE_PATH_ADDRESS, NPHP_CHECK_ARRAY_LIST_ADDRESS, NPHP_CHECK_JOINED_NAME_ADDRESS,
    NPHP_CHECK_NAME_ADDRESS, NPHP_CHECK_OFFSET_ADDRESS, NPHP_CHECK_TYPE_ADDRESS,
    NPHP_CODE_START_ARRAYS_RUNTIME, NPHP_CODE_START_EVAL_RUNTIME, NPHP_CODE_START_NAMES_RUNTIME,
    NPHP_CODE_START_NATIVE_RUNTIME, NPHP_CODE_START_NUMBERS_RUNTIME, NPHP_CODE_START_TEXTS_RUNTIME,
    NPHP_CODE_START_TYPES_RUNTIME, NPHP_COLLATE_PART_ADDRESS, NPHP_COLLECT_ARRAY_COLUMN_ADDRESS,
    NPHP_COMBINE_ARRAYS_ADDRESS, NPHP_COMPACT_SLOT_ADDRESS, NPHP_COMPARE_ANY_CASE_PART_ADDRESS,
    NPHP_COMPARE_NATURALLY_ANY_CASE_PART_ADDRESS, NPHP_COMPARE_NATURALLY_PART_ADDRESS,
    NPHP_COMPARE_NUMBER_JOIN_ADDRESS, NPHP_COMPARE_PART_PART_ADDRESS, NPHP_COMPARE_PARTS_ADDRESS,
    NPHP_COMPARE_STARTS_ANY_CASE_PART_ADDRESS, NPHP_COMPARE_STARTS_PART_ADDRESS,
    NPHP_COMPARE_TEXTS_PART_ADDRESS, NPHP_COMPARE_VALUES_ADDRESS,
    NPHP_COMPARE_VERSIONS_PART_ADDRESS, NPHP_COMPARE_WITH_ADDRESS, NPHP_COMPUTE_ARITHMETIC_ADDRESS,
    NPHP_COPY_IF_SET_ADDRESS, NPHP_COPY_VALUE_ADDRESS, NPHP_COUNT_ALIKE_PART_ADDRESS,
    NPHP_COUNT_ARRAY_VALUES_ADDRESS, NPHP_COUNT_BYTES_PART_ADDRESS, NPHP_COUNT_FOUND_PART_ADDRESS,
    NPHP_COUNT_MATCHING_KEYS_ADDRESS, NPHP_COUNT_RANGE_ITEMS_ADDRESS,
    NPHP_COUNT_REPLACED_ANY_CASE_PART_ADDRESS, NPHP_COUNT_REPLACED_PART_ADDRESS,
    NPHP_COUNT_RESULT_ITEMS_ADDRESS, NPHP_COUNT_START_IN_PART_ADDRESS,
    NPHP_COUNT_START_OUT_PART_ADDRESS, NPHP_COUNT_VARIABLES_ADDRESS, NPHP_COUNT_WORDS_PART_ADDRESS,
    NPHP_CREATE_BYTE_PART_ADDRESS, NPHP_CREATE_CLOSURE_ADDRESS, NPHP_CREATE_NUMBER_RANGE_ADDRESS,
    NPHP_CUT_ANY_CASE_PART_ADDRESS, NPHP_CUT_AT_ANY_PART_ADDRESS,
    NPHP_CUT_FOUND_ALIAS_PART_ADDRESS, NPHP_CUT_FOUND_PART_ADDRESS, NPHP_CUT_LAST_PART_ADDRESS,
    NPHP_CUT_TEXT_PART_ADDRESS, NPHP_DECLARE_FUNCTION_ADDRESS, NPHP_DECREMENT_TEXT_PART_ADDRESS,
    NPHP_EMPTY_LIST_ADDRESS, NPHP_END_PLAIN_WALK_ADDRESS, NPHP_END_SHARED_WALK_ADDRESS,
    NPHP_ENDS_TEXT_PART_ADDRESS, NPHP_EXTRACT_SLOT_ADDRESS, NPHP_FILL_ARRAY_KEYS_ADDRESS,
    NPHP_FILL_NEW_ARRAY_ADDRESS, NPHP_FIND_ANY_CASE_PART_ADDRESS, NPHP_FIND_ARRAY_KEY_ADDRESS,
    NPHP_FIND_COMMON_LOG_ADDRESS, NPHP_FIND_EXPONENTIAL_ADDRESS, NPHP_FIND_FIRST_KEY_ADDRESS,
    NPHP_FIND_FIRST_VALUE_ADDRESS, NPHP_FIND_FUNCTION_ADDRESS, NPHP_FIND_HYPOTENUSE_ADDRESS,
    NPHP_FIND_JOINED_FUNCTION_ADDRESS, NPHP_FIND_JOINED_ITEM_ADDRESS,
    NPHP_FIND_LAST_ANY_CASE_PART_ADDRESS, NPHP_FIND_LAST_KEY_ADDRESS, NPHP_FIND_LAST_PART_ADDRESS,
    NPHP_FIND_LAST_VALUE_ADDRESS, NPHP_FIND_NATURAL_LOG_ADDRESS, NPHP_FIND_NUMBER_ITEM_ADDRESS,
    NPHP_FIND_REMAINDER_ADDRESS, NPHP_FIND_SHARING_ADDRESS, NPHP_FIND_SITE_ROOT_ADDRESS,
    NPHP_FIND_TEXT_ITEM_ADDRESS, NPHP_FIND_TEXT_PART_ADDRESS, NPHP_FIND_UNIQUE_VALUES_ADDRESS,
    NPHP_FIND_WRITTEN_ITEM_ADDRESS, NPHP_FLIP_ARRAY_ADDRESS, NPHP_GIVE_FUNCTION_ADDRESS,
    NPHP_GIVE_NOTICE_ADDRESS, NPHP_HAS_ARRAY_KEY_ADDRESS, NPHP_HAS_JOINED_KEY_ADDRESS,
    NPHP_HAS_NAMED_KEY_ADDRESS, NPHP_HAS_NUMBER_KEY_ADDRESS, NPHP_HAS_TEXT_KEY_ADDRESS,
    NPHP_HOLDS_TEXT_PART_ADDRESS, NPHP_INCREMENT_TEXT_PART_ADDRESS, NPHP_IS_EQUAL_ADDRESS,
    NPHP_IS_IDENTICAL_ADDRESS, NPHP_JOIN_ITEMS_ALIAS_PART_ADDRESS, NPHP_JOIN_ITEMS_PART_ADDRESS,
    NPHP_JOIN_NUMBER_ADDRESS, NPHP_JOIN_OWN_LIST_ADDRESS, NPHP_JOIN_PARTS_ADDRESS,
    NPHP_JOIN_VALUES_ADDRESS, NPHP_JOIN_WRITTEN_ITEMS_ADDRESS, NPHP_KEEP_ARGUMENT_ADDRESS,
    NPHP_KEEP_MADE_ARRAY_ADDRESS, NPHP_LINK_BY_NAME_ADDRESS, NPHP_LINK_PLAIN_NAME_ADDRESS,
    NPHP_LIST_ARGUMENTS_ADDRESS, NPHP_LIST_ARRAY_KEYS_ADDRESS, NPHP_LIST_ARRAY_VALUES_ADDRESS,
    NPHP_LIST_GLOBALS_ADDRESS, NPHP_LIST_PIECES_PART_ADDRESS, NPHP_LOWER_FIRST_PART_ADDRESS,
    NPHP_LOWER_TEXT_PART_ADDRESS, NPHP_MAKE_LIST_ROOM_ADDRESS, NPHP_MAKE_PLACE_TEXTS_ADDRESS,
    NPHP_MARK_USER_CALL_ADDRESS, NPHP_MEASURE_ALIKE_PART_ADDRESS,
    NPHP_MEASURE_DISTANCE_PART_ADDRESS, NPHP_MERGE_ARRAYS_ADDRESS, NPHP_MERGE_DEEP_ARRAYS_ADDRESS,
    NPHP_MULTIPLY_ARRAY_VALUES_ADDRESS, NPHP_OPEN_ITEM_ADDRESS, NPHP_PAD_ARRAY_ADDRESS,
    NPHP_PAD_TEXT_PART_ADDRESS, NPHP_PASS_ARGUMENTS_ADDRESS, NPHP_PHONE_CODE_PART_ADDRESS,
    NPHP_PICK_ARRAY_KEYS_ADDRESS, NPHP_PICK_EVAL_SEEDED_ADDRESS, NPHP_PICK_SEEDED_ADDRESS,
    NPHP_PLACE_ARGUMENTS_ADDRESS, NPHP_PLAN_FLOAT_RANGE_ADDRESS, NPHP_PLAN_INDEXED_ROWS_ADDRESS,
    NPHP_PLAN_LISTED_KEYS_ADDRESS, NPHP_PLAN_LISTED_VALUES_ADDRESS, NPHP_PLAN_NUMBER_RANGE_ADDRESS,
    NPHP_PLAN_ROW_COLUMN_ADDRESS, NPHP_PLAN_VALUE_COUNTS_ADDRESS, NPHP_POP_ARRAY_VALUE_ADDRESS,
    NPHP_PRINT_NOTICES_ADDRESS, NPHP_PRINT_WARNING_ADDRESS, NPHP_PUSH_ARRAY_VALUES_ADDRESS,
    NPHP_RAISE_FLOAT_ADDRESS, NPHP_READ_ARGUMENT_ADDRESS, NPHP_READ_ARGUMENT_AT_ADDRESS,
    NPHP_READ_BY_JOINED_NAME_ADDRESS, NPHP_READ_BY_NAME_ADDRESS, NPHP_READ_BYTE_PART_ADDRESS,
    NPHP_READ_CALLEE_ADDRESS, NPHP_READ_CONSTANT_ADDRESS, NPHP_READ_CONSTANT_NAMED_ADDRESS,
    NPHP_READ_FIELDS_PART_ADDRESS, NPHP_READ_INDEXED_ROW_ADDRESS, NPHP_READ_LISTED_KEY_ADDRESS,
    NPHP_READ_LISTED_VALUE_ADDRESS, NPHP_READ_OFFSET_ADDRESS, NPHP_READ_PATH_ADDRESS,
    NPHP_READ_RANGE_FLOAT_ADDRESS, NPHP_READ_RANGE_NUMBER_ADDRESS, NPHP_READ_ROW_COLUMN_ADDRESS,
    NPHP_READ_SHARED_ADDRESS, NPHP_READ_TOKEN_PART_ADDRESS, NPHP_READ_VALUE_COUNT_ADDRESS,
    NPHP_REFILL_ARRAY_ADDRESS, NPHP_REFILL_LIST_ADDRESS, NPHP_REFUSE_COUNT_ADDRESS,
    NPHP_REFUSE_FEW_ADDRESS, NPHP_REFUSE_REFERENCE_ADDRESS, NPHP_RELEASE_ARGUMENTS_ADDRESS,
    NPHP_RELEASE_CELL_ADDRESS, NPHP_RELEASE_PLACES_ADDRESS, NPHP_RELEASE_STORE_ADDRESS,
    NPHP_REMOVE_OWN_ITEM_ADDRESS, NPHP_REORDER_HEBREW_PART_ADDRESS, NPHP_REPEAT_TEXT_PART_ADDRESS,
    NPHP_REPLACE_ANY_CASE_PART_ADDRESS, NPHP_REPLACE_ARRAY_ITEMS_ADDRESS,
    NPHP_REPLACE_DEEP_ITEMS_ADDRESS, NPHP_REPLACE_PART_PART_ADDRESS, NPHP_REPLACE_TEXT_ADDRESS,
    NPHP_REPLACE_TEXTS_PART_ADDRESS, NPHP_REPORT_STOP_ADDRESS, NPHP_RESOLVE_CALL_ADDRESS,
    NPHP_REVERSE_ARRAY_ADDRESS, NPHP_REVERSE_TEXT_PART_ADDRESS, NPHP_ROTATE_LETTERS_PART_ADDRESS,
    NPHP_ROUND_DOWN_ADDRESS, NPHP_ROUND_FLOAT_ADDRESS, NPHP_ROUND_UP_ADDRESS,
    NPHP_RUN_EVAL_ADDRESS, NPHP_RUN_SHUTDOWN_CALLS_ADDRESS, NPHP_SEARCH_ARRAY_ADDRESS,
    NPHP_SET_PLACE_ADDRESS, NPHP_SHARE_SPREAD_ADDRESS, NPHP_SHARE_VALUE_ADDRESS,
    NPHP_SHIFT_ARRAY_VALUE_ADDRESS, NPHP_SHUFFLE_TEXT_PART_ADDRESS, NPHP_SLICE_ARRAY_ADDRESS,
    NPHP_SOUND_CODE_PART_ADDRESS, NPHP_SPLICE_ARRAY_ADDRESS, NPHP_SPLIT_ARRAY_ADDRESS,
    NPHP_SPLIT_CHUNKS_PART_ADDRESS, NPHP_SPLIT_TEXT_PART_ADDRESS, NPHP_SPREAD_ARRAY_ADDRESS,
    NPHP_START_ARRAY_ADDRESS, NPHP_START_PLAIN_WALK_ADDRESS, NPHP_START_SHARED_WALK_ADDRESS,
    NPHP_START_TIME_LIMIT_ADDRESS, NPHP_START_WALK_ADDRESS, NPHP_STARTS_TEXT_PART_ADDRESS,
    NPHP_STEP_VALUE_ADDRESS, NPHP_STRIP_TAGS_PART_ADDRESS, NPHP_TAKE_CAPTURED_ADDRESS,
    NPHP_TAKE_INNER_ARRAY_ADDRESS, NPHP_TEST_VALUE_ADDRESS, NPHP_TEXT_LENGTH_PART_ADDRESS,
    NPHP_TRANSLATE_TEXT_PART_ADDRESS, NPHP_TRIM_BOTH_PART_ADDRESS,
    NPHP_TRIM_END_ALIAS_PART_ADDRESS, NPHP_TRIM_END_PART_ADDRESS, NPHP_TRIM_START_PART_ADDRESS,
    NPHP_UNSET_BY_NAME_ADDRESS, NPHP_UNSHIFT_ARRAY_VALUES_ADDRESS, NPHP_UPPER_FIRST_PART_ADDRESS,
    NPHP_UPPER_TEXT_PART_ADDRESS, NPHP_UPPER_WORDS_PART_ADDRESS, NPHP_USE_CUT_ANY_CASE_ADDRESS,
    NPHP_USE_CUT_AT_ANY_ADDRESS, NPHP_USE_CUT_FOUND_ADDRESS, NPHP_USE_CUT_LAST_ADDRESS,
    NPHP_USE_CUT_TEXT_ADDRESS, NPHP_USE_LOWER_TEXT_ADDRESS, NPHP_USE_PAD_TEXT_ADDRESS,
    NPHP_USE_POINTER_ADDRESS, NPHP_USE_REPLACE_TEXTS_ADDRESS, NPHP_USE_SCOPE_ADDRESS,
    NPHP_USE_TRIM_BOTH_ADDRESS, NPHP_USE_TRIM_END_ADDRESS, NPHP_USE_TRIM_END_ALIAS_ADDRESS,
    NPHP_USE_TRIM_START_ADDRESS, NPHP_USE_UPPER_TEXT_ADDRESS, NPHP_VALUES_END_ARRAYS_RUNTIME,
    NPHP_VALUES_END_EVAL_RUNTIME, NPHP_VALUES_END_NAMES_RUNTIME, NPHP_VALUES_END_NATIVE_RUNTIME,
    NPHP_VALUES_END_NUMBERS_RUNTIME, NPHP_VALUES_END_TEXTS_RUNTIME, NPHP_VALUES_END_TYPES_RUNTIME,
    NPHP_VIEW_TEXT_ADDRESS, NPHP_WALK_SHARED_ADDRESS, NPHP_WALK_TURNS_ADDRESS,
    NPHP_WRAP_VALUE_ADDRESS, NPHP_WRAP_WORDS_PART_ADDRESS, NPHP_WRITE_BY_NAME_ADDRESS,
    NPHP_WRITE_CALL_FAILURE_ADDRESS, NPHP_WRITE_CHANGED_COPY_ADDRESS,
    NPHP_WRITE_CHANGED_NUMBER_ADDRESS, NPHP_WRITE_FEW_ARGUMENTS_ADDRESS,
    NPHP_WRITE_FRAMES_STOP_ADDRESS, NPHP_WRITE_KEY_ADDRESS, NPHP_WRITE_OFFSET_ADDRESS,
    NPHP_WRITE_OWN_STOP_ADDRESS, NPHP_WRITE_SHARED_ADDRESS, NPHP_WRITE_TIME_STOP_ADDRESS,
    NPHP_WRITE_UNMATCHED_ADDRESS, NPHP_WRITE_WHOLE_BINARY_ADDRESS, NPHP_WRITE_WHOLE_HEX_ADDRESS,
    NPHP_WRITE_WHOLE_OCTAL_ADDRESS,
};

/// The bits of an infinite float shifted left by one, which loses its
/// sign: a NAN's are above them, those of any other float below.
const INFINITE_BITS: u64 = f64::INFINITY.to_bits() << 1;

/// The most values past a function's parameters its frame keeps.
const MAX_EXTRA_ROOM: u32 = 64;
/// The room a function that keeps its call's values has at least, for
/// calls by name.
const LEAST_EXTRA_ROOM: u32 = 2;

/// Gives each function that keeps its call's values room in its frame,
/// after the count's slot and the list's, for the values past its
/// parameters that the calls written in the code give it (since
/// improvement 15.2): as many as the most any of them gives, at least
/// [`LEAST_EXTRA_ROOM`], or none past [`MAX_EXTRA_ROOM`]. A call with no
/// more values than that copies them there; one with more (by name)
/// keeps them all in the list, as before. Gives the room of each
/// function.
fn add_extra_rooms(
    bytecode_program: &mut BytecodeProgram,
    script_program: &ScriptProgram,
) -> Vec<u32> {
    let mut extra_room_items = vec![0u32; script_program.function_items.len()];
    for code_block in &bytecode_program.block_items {
        for &code_instruction in &code_block.instruction_items {
            if let CodeInstruction::FinishCall {
                function_index,
                argument_count,
                ..
            } = code_instruction
            {
                let parameter_count =
                    bytecode_program.find_parameter_count(script_program, function_index);
                if let Some(extra_room) = extra_room_items.get_mut(function_index as usize) {
                    *extra_room = (*extra_room).max(argument_count.saturating_sub(parameter_count));
                }
            }
        }
    }
    for (function_index, extra_room) in extra_room_items.iter_mut().enumerate() {
        let frame_index = bytecode_program.function_block_items[function_index]
            .map(|function_block| bytecode_program.block_items[function_block].frame_index);
        let Some(frame_layout) =
            frame_index.and_then(|frame_index| bytecode_program.frame_items.get_mut(frame_index))
        else {
            *extra_room = 0;
            continue;
        };
        *extra_room = match frame_layout.argument_list_slot {
            Some(count_slot) if *extra_room <= MAX_EXTRA_ROOM => {
                debug_assert_eq!(count_slot + 2, frame_layout.slot_count);
                // One with default values only counts them, and shows
                // them in a stack trace.
                let asks_values = script_program.function_items[function_index]
                    .function_body
                    .as_ref()
                    .is_some_and(|function_body| function_body.keeps_argument_list);
                (*extra_room).max(if asks_values { LEAST_EXTRA_ROOM } else { 0 })
            }
            _ => 0,
        };
        frame_layout.slot_count += *extra_room;
    }
    extra_room_items
}

/// How many instructions read or write a variable by name, find a
/// function by name or call `extract`: each may keep what it found.
fn count_name_sites(bytecode_program: &BytecodeProgram) -> u32 {
    let site_count = bytecode_program
        .block_items
        .iter()
        .flat_map(|code_block| &code_block.instruction_items)
        .filter(|code_instruction| {
            matches!(
                code_instruction,
                CodeInstruction::ReadByName { .. }
                    | CodeInstruction::WriteByName { .. }
                    | CodeInstruction::LinkByName { .. }
                    | CodeInstruction::FindFunction { .. }
                    | CodeInstruction::UseScope {
                        scope_use: ScopeUse::ExtractArray,
                        ..
                    }
            )
        })
        .count();
    u32::try_from(site_count).unwrap_or(u32::MAX - 1)
}

/// `extract(...)` of a variable, with flags and a prefix written in the
/// script ([`find_quick_extract`]).
struct QuickExtract {
    target_slot: u32,
    array_slot: u32,
    extract_flags: u32,
    prefix_bytes: Option<Vec<u8>>,
    frame_index: u32,
    /// The call's instruction, which what the place keeps is of.
    use_index: usize,
    /// The instruction after the ends of the call's own values.
    after_index: usize,
}

/// The [`QuickExtract`] whose values start at `copy_index`: a variable
/// copied for the call, then a whole number and a string written in the
/// script where the call has them, the call, and the ends of the three
/// values. With flags the quick way never takes, none.
fn find_quick_extract(
    bytecode_program: &BytecodeProgram,
    instruction_items: &[CodeInstruction],
    copy_index: usize,
    variable_count: u32,
) -> Option<QuickExtract> {
    let CodeInstruction::CopyValue {
        target_slot: first_slot,
        source_operand: ValueOperand::SlotValue(array_slot),
    } = *instruction_items.get(copy_index)?
    else {
        return None;
    };
    if first_slot < variable_count || array_slot == first_slot {
        return None;
    }
    let mut extract_flags = 0;
    let mut prefix_bytes = None;
    let mut value_count = 1;
    if let Some(&CodeInstruction::CopyValue {
        target_slot,
        source_operand: ValueOperand::ConstantValue(flags_number),
    }) = instruction_items.get(copy_index + 1)
        && target_slot == first_slot + 1
    {
        extract_flags = flags_number;
        value_count = 2;
        if let Some(&CodeInstruction::CopyValue {
            target_slot,
            source_operand: ValueOperand::ConstantItem(constant_index),
        }) = instruction_items.get(copy_index + 2)
            && target_slot == first_slot + 2
        {
            let crate::value_rules::ValueView::TextBytes(constant_bytes) =
                view_constant(&bytecode_program.constant_items[constant_index as usize])
            else {
                return None;
            };
            prefix_bytes = Some(constant_bytes.to_vec());
            value_count = 3;
        }
    }
    // The flags the quick way takes, two of them with a prefix.
    let has_known_flags = match extract_flags {
        0 | 1 | 6 => true,
        3 | 4 => prefix_bytes.is_some(),
        _ => false,
    };
    let use_index = copy_index + value_count;
    let CodeInstruction::UseScope {
        target_slot,
        scope_use: ScopeUse::ExtractArray,
        argument_slot,
        argument_count,
        frame_index,
    } = *instruction_items.get(use_index)?
    else {
        return None;
    };
    let has_ends = (0..value_count).all(|value_index| {
        matches!(
            instruction_items.get(use_index + 1 + value_index),
            Some(CodeInstruction::UnsetSlot { variable_slot, .. })
                if *variable_slot == first_slot + value_index as u32
        )
    });
    if !has_known_flags
        || !has_ends
        || argument_slot != first_slot
        || argument_count as usize != value_count
        || (first_slot..first_slot + value_count as u32).contains(&target_slot)
    {
        return None;
    }
    Some(QuickExtract {
        target_slot,
        array_slot,
        extract_flags: extract_flags as u32,
        prefix_bytes,
        frame_index,
        use_index,
        after_index: use_index + 1 + value_count,
    })
}

/// `count(get_defined_vars())` at `copy_index`: the number the step is
/// given, the step and the number's end. Its target, its frame and the
/// instruction after the three.
fn find_variable_count(
    instruction_items: &[CodeInstruction],
    copy_index: usize,
    variable_count: u32,
) -> Option<(u32, u32, usize)> {
    let (
        CodeInstruction::CopyValue {
            target_slot: number_slot,
            source_operand: ValueOperand::ConstantValue(_),
        },
        CodeInstruction::UseScope {
            target_slot,
            scope_use: ScopeUse::ListVariables,
            argument_slot,
            argument_count: 1,
            frame_index,
        },
        CodeInstruction::UnsetSlot {
            variable_slot: ended_slot,
            ..
        },
    ) = (
        *instruction_items.get(copy_index)?,
        *instruction_items.get(copy_index + 1)?,
        *instruction_items.get(copy_index + 2)?,
    )
    else {
        return None;
    };
    (number_slot >= variable_count
        && argument_slot == number_slot
        && ended_slot == number_slot
        && target_slot != number_slot)
        .then_some((target_slot, frame_index, copy_index + 3))
}

/// `${'<text>' . $right} += <added>`, whose joined name and sum nothing
/// else reads ([`find_joined_addition`]).
struct JoinedAddition {
    right_slot: u32,
    added_operand: ValueOperand,
    frame_index: u32,
    left_bytes: Vec<u8>,
    /// The instruction after the write, and after the end of the sum's
    /// temporary value when that follows.
    after_index: usize,
}

/// Whether the first instruction from `first_index` on that has the slot
/// writes it, or none has it: nothing reads what it holds there.
fn is_slot_left(instruction_items: &[CodeInstruction], first_index: usize, left_slot: u32) -> bool {
    for &code_instruction in &instruction_items[first_index.min(instruction_items.len())..] {
        if list_operands(code_instruction).contains(&Some(ValueOperand::SlotValue(left_slot))) {
            return false;
        }
        if find_written_slot(code_instruction) == Some(left_slot) {
            break;
        }
    }
    true
}

/// The [`JoinedAddition`] at `join_index`: a join of a string written in
/// the code and a slot, a [`CodeInstruction::ReadByName`] of that name,
/// an addition to what was read, and its [`CodeInstruction::WriteByName`]
/// to the same name; the name's slot and the sum's are temporary values
/// that nothing after reads.
fn find_joined_addition(
    bytecode_program: &BytecodeProgram,
    instruction_items: &[CodeInstruction],
    join_index: usize,
    variable_count: u32,
) -> Option<JoinedAddition> {
    let (
        CodeInstruction::JoinValues {
            target_slot: join_slot,
            left_operand: ValueOperand::ConstantItem(constant_index),
            right_operand: ValueOperand::SlotValue(right_slot),
        },
        CodeInstruction::ReadByName {
            target_slot: sum_slot,
            name_operand: ValueOperand::SlotValue(read_name_slot),
            frame_index,
            is_quiet: false,
            is_taken: false,
        },
        CodeInstruction::ArithmeticValue {
            arithmetic_operator: ArithmeticOperator::AddOperator,
            target_slot,
            left_operand: ValueOperand::SlotValue(left_slot),
            right_operand: added_operand,
        },
        CodeInstruction::WriteByName {
            name_operand: ValueOperand::SlotValue(written_name_slot),
            source_operand: ValueOperand::SlotValue(source_slot),
            frame_index: written_frame_index,
        },
    ) = (
        *instruction_items.get(join_index)?,
        *instruction_items.get(join_index + 1)?,
        *instruction_items.get(join_index + 2)?,
        *instruction_items.get(join_index + 3)?,
    )
    else {
        return None;
    };
    let is_sum_ended = matches!(
        instruction_items.get(join_index + 4),
        Some(CodeInstruction::UnsetSlot { variable_slot, .. }) if *variable_slot == sum_slot
    );
    let after_index = join_index + 4 + usize::from(is_sum_ended);
    if [read_name_slot, written_name_slot] != [join_slot; 2]
        || [target_slot, left_slot, source_slot] != [sum_slot; 3]
        || frame_index != written_frame_index
        || join_slot < variable_count
        || sum_slot < variable_count
        || [right_slot, sum_slot].contains(&join_slot)
        || right_slot == sum_slot
        || [join_slot, sum_slot]
            .iter()
            .any(|&used_slot| added_operand == ValueOperand::SlotValue(used_slot))
        || !is_slot_left(instruction_items, join_index + 4, join_slot)
        || !(is_sum_ended || is_slot_left(instruction_items, join_index + 4, sum_slot))
    {
        return None;
    }
    let crate::value_rules::ValueView::TextBytes(left_bytes) =
        view_constant(&bytecode_program.constant_items[constant_index as usize])
    else {
        return None;
    };
    Some(JoinedAddition {
        right_slot,
        added_operand,
        frame_index,
        left_bytes: left_bytes.to_vec(),
        after_index,
    })
}

/// `${'<text>' . $right}` read, whose joined name nothing else reads
/// ([`find_joined_read`]).
struct JoinedRead {
    target_slot: u32,
    join_slot: u32,
    right_slot: u32,
    frame_index: u32,
    left_bytes: Vec<u8>,
}

/// The [`JoinedRead`] at `join_index`: a join of a string written in the
/// code and a slot, into a slot that only the [`CodeInstruction::ReadByName`]
/// right after reads (the first instruction after it that has the slot
/// writes it, or none has it).
fn find_joined_read(
    bytecode_program: &BytecodeProgram,
    instruction_items: &[CodeInstruction],
    join_index: usize,
) -> Option<JoinedRead> {
    let (
        CodeInstruction::JoinValues {
            target_slot: join_slot,
            left_operand: ValueOperand::ConstantItem(constant_index),
            right_operand: ValueOperand::SlotValue(right_slot),
        },
        CodeInstruction::ReadByName {
            target_slot,
            name_operand: ValueOperand::SlotValue(name_slot),
            frame_index,
            ..
        },
    ) = (
        *instruction_items.get(join_index)?,
        *instruction_items.get(join_index + 1)?,
    )
    else {
        return None;
    };
    if name_slot != join_slot || right_slot == join_slot || target_slot == join_slot {
        return None;
    }
    let crate::value_rules::ValueView::TextBytes(left_bytes) =
        view_constant(&bytecode_program.constant_items[constant_index as usize])
    else {
        return None;
    };
    for &code_instruction in &instruction_items[join_index + 2..] {
        if list_operands(code_instruction).contains(&Some(ValueOperand::SlotValue(join_slot))) {
            return None;
        }
        if find_written_slot(code_instruction) == Some(join_slot) {
            break;
        }
    }
    Some(JoinedRead {
        target_slot,
        join_slot,
        right_slot,
        frame_index,
        left_bytes: left_bytes.to_vec(),
    })
}

/// `defined(<name>)` or `constant(<name>)`, whose function and name only
/// the call reads ([`find_named_constant_read`]).
struct NamedConstantRead {
    target_slot: u32,
    right_slot: u32,
    is_reading: bool,
    left_bytes: Vec<u8>,
}

/// The [`NamedConstantRead`] at `first_index`: the copy of the number of
/// `defined` or `constant` into a slot, then the copy of a slot or the join
/// of a string written in the code and a slot into another, then the call
/// of the first with the second; both slots are temporary ones that only
/// the call reads (the first instruction after it that has either writes
/// it, or none has them).
fn find_named_constant_read(
    bytecode_program: &BytecodeProgram,
    instruction_items: &[CodeInstruction],
    temporary_start: u32,
    first_index: usize,
) -> Option<NamedConstantRead> {
    let CodeInstruction::CopyValue {
        target_slot: callee_slot,
        source_operand:
            ValueOperand::ConstantValue(function_number @ (DEFINED_FUNCTION | CONSTANT_FUNCTION)),
    } = *instruction_items.get(first_index)?
    else {
        return None;
    };
    let (name_slot, right_slot, left_bytes) = match *instruction_items.get(first_index + 1)? {
        CodeInstruction::CopyValue {
            target_slot,
            source_operand: ValueOperand::SlotValue(source_slot),
        } => (target_slot, source_slot, Vec::new()),
        CodeInstruction::JoinValues {
            target_slot,
            left_operand: ValueOperand::ConstantItem(constant_index),
            right_operand: ValueOperand::SlotValue(right_slot),
        } => {
            let crate::value_rules::ValueView::TextBytes(left_bytes) =
                view_constant(&bytecode_program.constant_items[constant_index as usize])
            else {
                return None;
            };
            (target_slot, right_slot, left_bytes.to_vec())
        }
        _ => return None,
    };
    let CodeInstruction::CallFound {
        target_slot,
        callee_slot: called_slot,
        argument_slot,
        argument_count: 1,
    } = *instruction_items.get(first_index + 2)?
    else {
        return None;
    };
    let is_single = callee_slot >= temporary_start
        && name_slot >= temporary_start
        && [callee_slot, name_slot]
            .iter()
            .all(|&call_slot| is_unread_after(instruction_items, first_index + 3, call_slot));
    (is_single
        && called_slot == callee_slot
        && argument_slot == name_slot
        && callee_slot != name_slot
        && right_slot != name_slot
        && right_slot != callee_slot)
        .then_some(NamedConstantRead {
            target_slot,
            right_slot,
            is_reading: function_number == CONSTANT_FUNCTION,
            left_bytes,
        })
}

/// What a script does with PHP's functions on numbers and on arrays, each
/// in a piece of the runtime of its own.
#[derive(Clone, Copy, Default)]
struct NumberUse {
    /// It calls one, or may: the program carries their piece.
    calls_functions: bool,
    /// It calls one on arrays: the program carries the piece for those.
    calls_array_functions: bool,
    /// The same for one that prints or formats.
    calls_text_functions: bool,
    /// One is called by its number, which the piece for names has: it asks
    /// [`NUMBER_CALL_FIELD`] and [`ARRAY_CALL_FIELD`] where they are.
    calls_by_number: bool,
    /// It calls `srand` or `mt_srand`, or may: `rand` then asks whether
    /// there is a seed.
    may_give_seed: bool,
    /// It has `eval`, or an include the program didn't compile, so the
    /// program carries the piece for those, which has the functions on
    /// numbers too.
    runs_code: bool,
}

impl NumberUse {
    /// Whether the program carries the piece for numbers: the script names
    /// one, or it calls them by number and no other piece has them.
    fn needs_piece(&self) -> bool {
        self.calls_functions || (self.calls_by_number && !self.runs_code)
    }

    /// The same for the piece for arrays.
    fn needs_array_piece(&self) -> bool {
        self.calls_array_functions || (self.calls_by_number && !self.runs_code)
    }

    /// The same for the piece for those that print or format.
    fn needs_text_piece(&self) -> bool {
        self.calls_text_functions || (self.calls_by_number && !self.runs_code)
    }

    /// The routine that gives the next number of a seed.
    fn find_seeded_routine(&self) -> u64 {
        if self.needs_piece() {
            NPHP_PICK_SEEDED_ADDRESS
        } else {
            NPHP_PICK_EVAL_SEEDED_ADDRESS
        }
    }
}

/// What a script does with the functions on numbers. A function whose
/// name it works out when it runs may be any of them, and so may one that
/// code from `eval` or an include the program didn't compile calls.
fn find_number_use(bytecode_program: &BytecodeProgram) -> NumberUse {
    let mut number_use = NumberUse::default();
    for code_block in &bytecode_program.block_items {
        for (instruction_index, code_instruction) in code_block.instruction_items.iter().enumerate()
        {
            let may_call_any = match *code_instruction {
                CodeInstruction::EvalCode { .. } | CodeInstruction::IncludePath { .. } => {
                    number_use.runs_code = true;
                    true
                }
                // In the piece every program has.
                CodeInstruction::ChangeArray { function_place, .. }
                    if FIRST_ARRAY_FUNCTION - i64::from(function_place)
                        == crate::value_rules::TAKE_INNER_FUNCTION =>
                {
                    false
                }
                CodeInstruction::ChangeArray { .. } => {
                    number_use.calls_array_functions = true;
                    false
                }
                CodeInstruction::CallArray { function_place, .. } => {
                    if is_text_function(FIRST_ARRAY_FUNCTION - i64::from(function_place)) {
                        number_use.calls_text_functions = true;
                    } else {
                        number_use.calls_array_functions = true;
                    }
                    false
                }
                CodeInstruction::CallFound { .. } | CodeInstruction::CallNamed { .. } => {
                    // How many values one with names has is known when it
                    // runs: with none, every function on numbers is one.
                    let mut argument_count = match *code_instruction {
                        CodeInstruction::CallFound { argument_count, .. } => argument_count,
                        _ => 0,
                    };
                    let instruction_items = &code_block.instruction_items;
                    let mut called_number =
                        find_called_number(instruction_items, instruction_index);
                    let mut is_by_number =
                        matches!(code_instruction, CodeInstruction::CallNamed { .. });
                    // `name(...$values)` and `call_user_func_array`: the
                    // function is the call's first value, and how many
                    // values it gets is known when it runs. The piece
                    // for names calls it.
                    if let (
                        Some(SPREAD_CALL | SPREAD_ARRAY_CALL),
                        CodeInstruction::CallFound { argument_slot, .. },
                    ) = (called_number, *code_instruction)
                    {
                        called_number =
                            find_slot_constant(instruction_items, instruction_index, argument_slot);
                        argument_count = 0;
                        is_by_number = true;
                    }
                    match called_number {
                        // The functions that call one by its name.
                        None
                        | Some(
                            USER_CALL_FUNCTION
                            | ARRAY_CALL_FUNCTION
                            | SET_HANDLER_FUNCTION
                            | REGISTER_SHUTDOWN_FUNCTION,
                        ) => true,
                        Some(function_number) => {
                            let is_number = is_number_function(function_number, argument_count);
                            let is_array = is_array_function(function_number);
                            number_use.calls_functions |= is_number;
                            number_use.calls_array_functions |= is_array;
                            let is_text = is_text_function(function_number);
                            number_use.calls_text_functions |= is_text;
                            number_use.calls_by_number |=
                                (is_number || is_array || is_text) && is_by_number;
                            number_use.may_give_seed |=
                                matches!(function_number, SEED_FUNCTION | MERSENNE_SEED_FUNCTION);
                            false
                        }
                    }
                }
                _ => false,
            };
            if may_call_any {
                number_use.calls_by_number = true;
                number_use.may_give_seed = true;
            }
        }
    }
    number_use
}

/// The number of the function a [`CodeInstruction::CallFound`] or a
/// [`CodeInstruction::CallNamed`] calls, when the script names it: the number is written into the call's
/// own slot before its values are worked out (after them for a function on
/// numbers), and nothing else writes that slot in between. `None` for a name worked out when the script runs.
fn find_called_number(instruction_items: &[CodeInstruction], call_index: usize) -> Option<i64> {
    let (CodeInstruction::CallFound { callee_slot, .. }
    | CodeInstruction::CallNamed { callee_slot, .. }) = instruction_items[call_index]
    else {
        return None;
    };
    find_slot_constant(instruction_items, call_index, callee_slot)
}

/// The number the last instruction before `call_index` that writes
/// `number_slot` puts there, when it is one the script's code has.
fn find_slot_constant(
    instruction_items: &[CodeInstruction],
    call_index: usize,
    number_slot: u32,
) -> Option<i64> {
    let last_writer = instruction_items[..call_index]
        .iter()
        .rev()
        .find(|&&code_instruction| find_written_slot(code_instruction) == Some(number_slot))?;
    let CodeInstruction::CopyValue {
        source_operand: ValueOperand::ConstantValue(function_number),
        ..
    } = *last_writer
    else {
        return None;
    };
    Some(function_number)
}

/// Whether a function on numbers that [`NativeCompiler::emit_quick_number`]
/// has code for gives a float for every value it takes.
fn gives_float(own_number: i64) -> bool {
    matches!(
        own_number,
        ROUND_FUNCTION
            | ROUND_DOWN_FUNCTION
            | ROUND_UP_FUNCTION
            | SQUARE_ROOT_FUNCTION
            | EXPONENTIAL_FUNCTION
            | NATURAL_LOG_FUNCTION
            | COMMON_LOG_FUNCTION
            | HYPOTENUSE_FUNCTION
            | REMAINDER_FUNCTION
            | RAISE_FLOAT_FUNCTION
            | DIVIDE_FLOAT_FUNCTION
    )
}

/// The temporary slot that the instruction before `reader_index` reads an
/// element into, when one instruction alone reads it
/// ([`find_once_read_texts`]).
fn find_read_element(
    instruction_items: &[CodeInstruction],
    once_read_items: &[bool],
    reader_index: usize,
) -> Option<u32> {
    let read_index = reader_index.checked_sub(1)?;
    match instruction_items[read_index] {
        CodeInstruction::ReadOffset { target_slot, .. } if once_read_items[read_index] => {
            Some(target_slot)
        }
        _ => None,
    }
}

/// The number of nphp's own function a [`CodeInstruction::CallFound`]
/// calls, when the script names it ([`find_called_number`]). `None` for
/// the script's functions too, and the functions that call another or
/// give no value of their own.
fn find_own_callee(instruction_items: &[CodeInstruction], call_index: usize) -> Option<i64> {
    let function_number = find_called_number(instruction_items, call_index)?;
    let CodeInstruction::CallFound { argument_count, .. } = instruction_items[call_index] else {
        return None;
    };
    let has_value = match function_number {
        // With two values, `rand` is the compiled code's.
        RAND_FUNCTION => is_number_function(function_number, argument_count),
        USER_CALL_FUNCTION
        | ARRAY_CALL_FUNCTION
        | COUNT_ARGUMENTS_FUNCTION
        | READ_ARGUMENT_FUNCTION
        | LIST_ARGUMENTS_FUNCTION => false,
        _ => find_own_name(function_number).is_some(),
    };
    has_value.then_some(function_number)
}

/// Whether no instruction from `start_index` on reads `slot_index` before
/// one writes it.
fn is_unread_after(
    instruction_items: &[CodeInstruction],
    start_index: usize,
    slot_index: u32,
) -> bool {
    for &code_instruction in instruction_items.get(start_index..).unwrap_or_default() {
        if list_operands(code_instruction).contains(&Some(ValueOperand::SlotValue(slot_index))) {
            return false;
        }
        if find_written_slot(code_instruction) == Some(slot_index) {
            break;
        }
    }
    true
}

/// `$name === __FILE__` or `!==`, with `__DIR__` too, as a jump: the path
/// that a temporary slot holds only for the comparison right after
/// ([`find_place_compare`]).
struct PlaceCompare {
    other_slot: u32,
    place_index: u32,
    jumps_on_identical: bool,
    target_index: u32,
}

/// The [`PlaceCompare`] at `load_index`: a path loaded into a temporary
/// slot that the `===` or `!==` jump right after compares with a slot,
/// and that nothing after it reads.
fn find_place_compare(
    instruction_items: &[CodeInstruction],
    temporary_start: u32,
    load_index: usize,
) -> Option<PlaceCompare> {
    let (
        CodeInstruction::LoadPlacePath {
            target_slot: place_slot,
            place_index,
        },
        CodeInstruction::JumpIfCompare {
            comparison_operator:
                comparison_operator @ (ComparisonOperator::IsIdentical
                | ComparisonOperator::NotIdentical),
            jump_when,
            left_operand: ValueOperand::SlotValue(left_slot),
            right_operand: ValueOperand::SlotValue(right_slot),
            target_index,
        },
    ) = (
        *instruction_items.get(load_index)?,
        *instruction_items.get(load_index + 1)?,
    )
    else {
        return None;
    };
    let other_slot = match (left_slot == place_slot, right_slot == place_slot) {
        (true, false) => right_slot,
        (false, true) => left_slot,
        _ => return None,
    };
    (place_slot >= temporary_start
        && is_unread_after(instruction_items, load_index + 2, place_slot))
    .then_some(PlaceCompare {
        other_slot,
        place_index,
        jumps_on_identical: jump_when == (comparison_operator == ComparisonOperator::IsIdentical),
        target_index,
    })
}

/// `function_exists('<text>' . $right)` or `is_callable(...)`, whose joined
/// name nothing else reads ([`find_joined_check`]).
struct JoinedCheck {
    target_slot: u32,
    right_slot: u32,
    find_kind: u8,
    left_bytes: Vec<u8>,
}

/// The [`JoinedCheck`] at `join_index`: a join of a string written in the
/// code and a slot, into a temporary slot that [`find_once_read_texts`]
/// found read only by the [`CodeInstruction::CheckFunction`] right after.
fn find_joined_check(
    bytecode_program: &BytecodeProgram,
    instruction_items: &[CodeInstruction],
    join_index: usize,
) -> Option<JoinedCheck> {
    let (
        CodeInstruction::JoinValues {
            target_slot: join_slot,
            left_operand: ValueOperand::ConstantItem(constant_index),
            right_operand: ValueOperand::SlotValue(right_slot),
        },
        CodeInstruction::CheckFunction {
            target_slot,
            checked_operand: ValueOperand::SlotValue(checked_slot),
            find_kind,
        },
    ) = (
        *instruction_items.get(join_index)?,
        *instruction_items.get(join_index + 1)?,
    )
    else {
        return None;
    };
    if checked_slot != join_slot || right_slot == join_slot {
        return None;
    }
    let crate::value_rules::ValueView::TextBytes(left_bytes) =
        view_constant(&bytecode_program.constant_items[constant_index as usize])
    else {
        return None;
    };
    Some(JoinedCheck {
        target_slot,
        right_slot,
        find_kind: find_kind as u8,
        left_bytes: left_bytes.to_vec(),
    })
}

/// The [`JoinedCheck`] of `$name = '<text>' . $right; $name(...)` or
/// `call_user_func('<text>' . $right, ...)` at `join_index`: a join of a
/// string written in the code and a slot, into a temporary slot that
/// [`find_once_read_texts`] found read only by the find of a function
/// right after (`find_kind` is then a call's).
fn find_joined_find(
    bytecode_program: &BytecodeProgram,
    instruction_items: &[CodeInstruction],
    join_index: usize,
) -> Option<JoinedCheck> {
    let (
        CodeInstruction::JoinValues {
            target_slot: join_slot,
            left_operand: ValueOperand::ConstantItem(constant_index),
            right_operand: ValueOperand::SlotValue(right_slot),
        },
        CodeInstruction::FindFunction {
            target_slot,
            name_operand: ValueOperand::SlotValue(name_slot),
            find_kind,
        },
    ) = (
        *instruction_items.get(join_index)?,
        *instruction_items.get(join_index + 1)?,
    )
    else {
        return None;
    };
    if name_slot != join_slot || right_slot == join_slot || target_slot == right_slot {
        return None;
    }
    let crate::value_rules::ValueView::TextBytes(left_bytes) =
        view_constant(&bytecode_program.constant_items[constant_index as usize])
    else {
        return None;
    };
    Some(JoinedCheck {
        target_slot,
        right_slot,
        find_kind: find_kind as u8,
        left_bytes: left_bytes.to_vec(),
    })
}

/// A join into a temporary slot that the `==`, `!=`, `===` or `!==` jump
/// right after compares with another value, and nothing else reads
/// ([`find_once_read_texts`]): the runtime compares the parts with it,
/// with no joined string.
#[derive(Clone, Copy)]
struct JoinedCompare {
    part_items: [PartOperand; JOINED_PART_COUNT],
    other_operand: ValueOperand,
    comparison_operator: ComparisonOperator,
    jump_when: bool,
    target_index: u32,
    /// The slot the comparison's result is written to, when the
    /// instruction after the join is no jump.
    value_slot: Option<u32>,
}

/// The [`JoinedCompare`] at `join_index`, which [`find_once_read_texts`]
/// found read only by the instruction after it.
fn find_joined_compare(
    instruction_items: &[CodeInstruction],
    constant_items: &[ScriptConstant],
    join_index: usize,
) -> Option<JoinedCompare> {
    let (join_slot, part_items) = match *instruction_items.get(join_index)? {
        CodeInstruction::JoinParts {
            target_slot,
            part_items,
        } => (target_slot, part_items),
        CodeInstruction::JoinValues {
            target_slot,
            left_operand,
            right_operand,
        } => {
            let mut part_items = [PartOperand::NO_PART; JOINED_PART_COUNT];
            part_items[0] = PartOperand::create_part(left_operand)?;
            part_items[1] = PartOperand::create_part(right_operand)?;
            (target_slot, part_items)
        }
        _ => return None,
    };
    find_text_compare(
        instruction_items,
        constant_items,
        join_index,
        (join_slot, part_items),
    )
}

/// The comparison after the instruction at `join_index`, which makes the
/// string in `join_slot`.
fn find_text_compare(
    instruction_items: &[CodeInstruction],
    constant_items: &[ScriptConstant],
    join_index: usize,
    (join_slot, part_items): (u32, [PartOperand; JOINED_PART_COUNT]),
) -> Option<JoinedCompare> {
    let (comparison_operator, left_operand, right_operand, jump_when, target_index, value_slot) =
        match *instruction_items.get(join_index + 1)? {
            CodeInstruction::JumpIfCompare {
                comparison_operator,
                jump_when,
                left_operand,
                right_operand,
                target_index,
            } => (
                comparison_operator,
                left_operand,
                right_operand,
                jump_when,
                target_index,
                None,
            ),
            CodeInstruction::CompareValues {
                comparison_operator,
                target_slot,
                left_operand,
                right_operand,
            } => (
                comparison_operator,
                left_operand,
                right_operand,
                true,
                join_index as u32 + 2,
                Some(target_slot),
            ),
            _ => return None,
        };
    if !matches!(
        comparison_operator,
        ComparisonOperator::IsEqual
            | ComparisonOperator::NotEqual
            | ComparisonOperator::IsIdentical
            | ComparisonOperator::NotIdentical
    ) {
        return None;
    }
    let join_operand = ValueOperand::SlotValue(join_slot);
    let other_operand = match (left_operand == join_operand, right_operand == join_operand) {
        (true, false) => right_operand,
        (false, true) => left_operand,
        _ => return None,
    };
    // A value written in the script that `nphp_compare_parts` would never
    // compare: not a string, or one that `==` and `!=` may compare as a
    // number. The code joins and compares as written, with no call.
    let is_loose = matches!(
        comparison_operator,
        ComparisonOperator::IsEqual | ComparisonOperator::NotEqual
    );
    match other_operand {
        ValueOperand::ConstantValue(_) => return None,
        ValueOperand::ConstantItem(constant_index) => {
            match constant_items.get(constant_index as usize)? {
                ScriptConstant::TextBytes(text_bytes) => {
                    if is_loose
                        && text_bytes.first().is_some_and(|&first_byte| {
                            first_byte.is_ascii_digit()
                                || matches!(
                                    first_byte,
                                    b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C | b'+' | b'-' | b'.'
                                )
                        })
                    {
                        return None;
                    }
                }
                _ => return None,
            }
        }
        ValueOperand::SlotValue(_) => {}
    }
    // A part that is the slot itself reads the value it had before.
    if part_items.contains(&PartOperand::create_part(join_operand)?) {
        return None;
    }
    Some(JoinedCompare {
        part_items,
        other_operand,
        comparison_operator,
        jump_when,
        target_index,
        value_slot,
    })
}

/// A call that cuts or changes a string ([`is_cut_part`]) into a temporary slot that
/// only the cast or the comparison right after reads: the runtime uses the
/// bytes where they are, with no string made of them.
#[derive(Clone, Copy)]
struct UsedPart {
    function_number: i64,
    argument_items: [PartOperand; SHORT_ARGUMENT_COUNT],
    argument_count: u8,
    call_bits: u8,
    part_slot: u32,
    part_use: PartUse,
}

#[derive(Clone, Copy)]
enum PartUse {
    /// `(int)`, into this slot.
    CastInto(u32),
    ComparePart(JoinedCompare),
}

/// The [`UsedPart`] at `call_index`, which [`find_once_read_texts`] found
/// read only by the instruction after it.
fn find_used_part(
    instruction_items: &[CodeInstruction],
    constant_items: &[ScriptConstant],
    call_index: usize,
) -> Option<UsedPart> {
    let CodeInstruction::CallArray {
        target_slot: part_slot,
        function_place,
        argument_count,
        call_bits,
        argument_items,
    } = *instruction_items.get(call_index)?
    else {
        return None;
    };
    let function_number = FIRST_ARRAY_FUNCTION - i64::from(function_place);
    if !is_cut_part(function_number) || argument_count == 0 {
        return None;
    }
    let part_use = match *instruction_items.get(call_index + 1)? {
        CodeInstruction::CastValue {
            cast_kind: CastKind::IntegerNumber,
            target_slot,
            source_operand,
        } if source_operand == ValueOperand::SlotValue(part_slot) => PartUse::CastInto(target_slot),
        // The other side goes where a fourth value would.
        _ if argument_count > 3 => return None,
        _ => {
            let part_compare = find_text_compare(
                instruction_items,
                constant_items,
                call_index,
                (part_slot, [PartOperand::NO_PART; JOINED_PART_COUNT]),
            )?;
            // `==` may compare two strings as numbers; one written in the
            // script that is none was looked at.
            if matches!(
                part_compare.comparison_operator,
                ComparisonOperator::IsEqual | ComparisonOperator::NotEqual
            ) && matches!(part_compare.other_operand, ValueOperand::SlotValue(_))
            {
                return None;
            }
            PartUse::ComparePart(part_compare)
        }
    };
    Some(UsedPart {
        function_number,
        argument_items,
        argument_count,
        call_bits,
        part_slot,
        part_use,
    })
}

/// The entry of the runtime that uses what a function cuts.
fn find_use_entry(function_number: i64) -> u64 {
    match find_part_number(function_number) {
        CUT_TEXT_FUNCTION => NPHP_USE_CUT_TEXT_ADDRESS,
        CUT_ANY_CASE_FUNCTION => NPHP_USE_CUT_ANY_CASE_ADDRESS,
        CUT_LAST_FUNCTION => NPHP_USE_CUT_LAST_ADDRESS,
        CUT_AT_ANY_FUNCTION => NPHP_USE_CUT_AT_ANY_ADDRESS,
        TRIM_BOTH_FUNCTION => NPHP_USE_TRIM_BOTH_ADDRESS,
        TRIM_START_FUNCTION => NPHP_USE_TRIM_START_ADDRESS,
        TRIM_END_FUNCTION => NPHP_USE_TRIM_END_ADDRESS,
        TRIM_END_ALIAS_FUNCTION => NPHP_USE_TRIM_END_ALIAS_ADDRESS,
        REPLACE_TEXTS_FUNCTION => NPHP_USE_REPLACE_TEXTS_ADDRESS,
        PAD_TEXT_FUNCTION => NPHP_USE_PAD_TEXT_ADDRESS,
        LOWER_TEXT_FUNCTION => NPHP_USE_LOWER_TEXT_ADDRESS,
        UPPER_TEXT_FUNCTION => NPHP_USE_UPPER_TEXT_ADDRESS,
        _ => NPHP_USE_CUT_FOUND_ADDRESS,
    }
}

/// What `nphp_compare_parts` gives when it can't tell with no join
/// (`runtime/native_runtime.rs`).
const NOT_COMPARED: u64 = 2;
/// The longest string written in the script that `nphp_compare_number_join`
/// compares: the runtime's `MOST_COMPARED_TEXT`.
const MOST_COMPARED_TEXT: usize = 24;
/// The kinds of the table of call places (`runtime/stop_reports.rs`).
const CALL_KIND: u64 = 0;
const ENTRANCE_KIND: u64 = 1;
const FOUND_KIND: u64 = 2;
const HANDLER_KIND: u64 = 3;
const NAMED_KIND: u64 = 4;
const EVAL_KIND: u64 = 5;
/// The bytes a call whose last values have names keeps on the stack
/// while its function runs (`NamedState` in `runtime/named_calls.rs`).
const NAMED_STATE_SIZE: u32 = 192;
/// The first byte of a message nphp writes when it compiles, after the
/// classes PHP throws (`runtime/value_cells.rs`).
const FATAL_KIND: u8 = 7;
/// The flag of a message nphp wrote when it compiled, which may mark
/// paths.
const MARKED_MESSAGE: u32 = 1;
/// The flag of an error PHP finds when it compiles a file, whose
/// include is not a frame yet.
const COMPILE_ERROR_MESSAGE: u32 = 2;
const OWN_LIMIT_KIND: u8 = 8;
/// Mark a file's path below the site's root in a message nphp writes
/// when it compiles: the program puts the root before it.
const PATH_START: char = '\u{1}';
const PATH_END: char = '\u{2}';

/// The most memory a program may have, so every address fits in 31 bits.
const MAX_DATA_SIZE: u64 = 0x3000_0000;
/// The largest file of code and constant data, below the runtime's
/// pieces for `eval` and for names.
const MAX_CODE_SIZE: u64 = CODE_END_ADDRESS - CODE_ADDRESS;

const ELF_HEADER_SIZE: u32 = 64;
const PROGRAM_HEADER_SIZE: u32 = 56;
/// The program headers: the runtime's constant data; its code and the
/// program's; the program's constant data; the memory; the stack; then the
/// two parts of each piece of the runtime the program uses, and of each
/// extension it carries.
const FIRST_HEADER_COUNT: u32 = 5;
const _: () = assert!(
    (ELF_HEADER_SIZE + PROGRAM_HEADER_SIZE * (FIRST_HEADER_COUNT + 2 * RUNTIME_PIECE_COUNT as u32))
        as u64
        + 2 * PROGRAM_HEADER_SIZE as u64 * crate::native_layout::MOST_EXTENSIONS
        <= RUNTIME_FILE_OFFSET
);
/// The unit in which a program's parts are mapped.
const PAGE_SIZE: u64 = 0x1000;
/// The pieces of the runtime that only some programs carry: for names,
/// for types, for functions on numbers, for those on arrays and for `eval`.
const RUNTIME_PIECE_COUNT: usize = 6;
/// Where the runtime starts in the file; the code follows it, from
/// [`find_code_file_offset`].
const RUNTIME_FILE_OFFSET: u64 = RUNTIME_ADDRESS - CODE_ADDRESS;
/// The code starts on a multiple of this, so that its loops and jumps stand
/// where they did in the processor's lines whatever size the runtime before
/// it has: 192 bytes further on, the same code of `inner-returns.php` took
/// 17% longer.
const CODE_START_STEP: u64 = 256;

/// The fixed fields of the program's memory, by offset.
const RANDOM_STATE_FIELD: u32 = 0;
const BUFFER_LENGTH_FIELD: u32 = 8;
const RANDOM_MINIMUM_FIELD: u32 = 16;
const RANDOM_LIMIT_FIELD: u32 = 24;
const RANDOM_THRESHOLD_FIELD: u32 = 32;
const RANDOM_HIGH_FIELD: u32 = 40;
const SAVED_SECOND_FIELD: u32 = 48;
const SAVED_THIRD_FIELD: u32 = 56;
const SAVED_FOURTH_FIELD: u32 = 64;
/// Set while an error is reported: writing the output may fail then.
const IN_ERROR_FIELD: u32 = 72;
/// How many calls are running.
const CALL_DEPTH_FIELD: u32 = 120;
const _: () = assert!(HEAP_STATE_FIELD >= SERVER_FIELDS_END);
const OUTPUT_BUFFER_FIELD: u32 = HEAP_STATE_FIELD + HEAP_STATE_SIZE;
const OUTPUT_BUFFER_SIZE: u32 = 64 * 1024;
/// Where the server reads an HTTP request's head.
const HEAD_BUFFER_FIELD: u32 = OUTPUT_BUFFER_FIELD + OUTPUT_BUFFER_SIZE;
/// Where the server keeps a FastCGI request's parameters.
const PARAMS_BUFFER_FIELD: u32 = HEAD_BUFFER_FIELD + HEAD_BUFFER_SIZE;
/// Where the site's root is written when the program starts
/// ([`ROOT_ADDRESS_FIELD`] points at it).
const ROOT_BUFFER_FIELD: u32 = PARAMS_BUFFER_FIELD + PARAMS_BUFFER_SIZE;
const SLOTS_FIELD: u32 = ROOT_BUFFER_FIELD + ROOT_BUFFER_SIZE;

/// Linux's system call numbers and error numbers.
/// What a program says when Linux refuses to run the code of an extension
/// it only now uses.
const OPENING_FAILURE: &[u8] = b"nphp: cannot make the code of an extension ready to run\n";
const WRITE_SYSCALL: i64 = 1;
const SIGACTION_SYSCALL: i64 = 13;
const EXIT_GROUP_SYSCALL: i64 = 231;
const GETRANDOM_SYSCALL: i64 = 318;
const MMAP_SYSCALL: i64 = 9;
const MPROTECT_SYSCALL: i64 = 10;
const EINTR_ERROR: i32 = -4;
const EPIPE_ERROR: i32 = -32;
const SIGPIPE_SIGNAL: i64 = 13;

/// The exit code of a script that stops with an error, as interpreter
/// mode's.
const FAILURE_EXIT_CODE: i64 = 255;

/// The stack the script runs on, reserved when the program starts: its
/// pages take memory only when calls reach them. The 8 MiB that Linux
/// gives a program would hold far fewer calls than
/// [`MAX_CALL_DEPTH`]. Its size is the frames' memory interpreter mode
/// allows too.
const SCRIPT_STACK_SIZE: u64 = FRAME_MEMORY_SIZE;

/// A program's file, and what `nphp compile` says of it.
pub struct CompiledProgram {
    pub program_bytes: Vec<u8>,
    /// The extensions it carries, each with the bytes its code takes.
    pub extension_sizes: Vec<(&'static str, usize)>,
}

/// Compiles `script_program` into the bytes of a Linux x86-64 program,
/// which names each file by the part of its path below `site_root` (the
/// site's root when compiling, with every link followed).
pub fn compile_native_program(
    script_program: &mut ScriptProgram,
    site_root: &str,
    start_settings: &crate::setting_files::StartSettings,
) -> Result<CompiledProgram, ScriptError> {
    mark_closure_names(script_program, site_root);
    let mut bytecode_program = compile_bytecode(script_program);
    let extra_room_items = add_extra_rooms(&mut bytecode_program, script_program);
    let script_program = &*script_program;
    // After the script's slots, the functions calls by name found
    // (`FOUND_NAMES_SIZE`), then a byte for each function, 1 when it is on.
    let switch_field = u64::from(SLOTS_FIELD)
        + u64::from(CELL_SIZE) * u64::from(bytecode_program.frame_items[0].slot_count)
        + u64::from(crate::native_layout::FOUND_NAMES_SIZE);
    // After them, when the script reads or makes constants (`define` can
    // be called by name): the cell for its constants, then a cell for
    // each place that reads one by its name.
    let constant_field = (switch_field + script_program.function_items.len() as u64)
        .next_multiple_of(u64::from(CELL_SIZE));
    let uses_constants = bytecode_program.block_items.iter().any(|code_block| {
        code_block.instruction_items.iter().any(|code_instruction| {
            matches!(
                code_instruction,
                CodeInstruction::ReadConstant { .. }
                    | CodeInstruction::StartDefault { .. }
                    | CodeInstruction::CallFound { .. }
                    | CodeInstruction::CallNamed { .. }
                    | CodeInstruction::EvalCode { .. }
                    | CodeInstruction::IncludePath { .. }
            )
        })
    });
    let data_size = if uses_constants {
        constant_field
            + u64::from(CELL_SIZE) * (1 + u64::from(bytecode_program.constant_site_count))
    } else {
        switch_field + script_program.function_items.len() as u64
    };
    // After everything: 8 bytes for each file the program carries (by its
    // canonical path), for `include_once` and `get_included_files`: 0, or
    // the number of the file among those that ran.
    let include_field = data_size.next_multiple_of(8);
    let include_place_items = find_include_places(script_program);
    let data_size =
        include_field + 8 * (u64::from(include_place_items.iter().copied().max().unwrap_or(0)) + 1);
    // Then a cell for each text `__FILE__` and `__DIR__` give, made when
    // the program starts.
    let place_field = data_size.next_multiple_of(u64::from(CELL_SIZE));
    let data_size =
        place_field + u64::from(CELL_SIZE) * bytecode_program.place_path_items.len() as u64;
    // Then what each place that reads or writes a variable by name, or
    // finds a function by name, keeps (`runtime/variable_names.rs`,
    // `runtime/function_names.rs`), and one more that places past them
    // share; none in a program with no such place.
    let name_site_field = data_size.next_multiple_of(8);
    let name_site_count = match count_name_sites(&bytecode_program) {
        0 => 0,
        site_count => site_count + 1,
    };
    let data_size = name_site_field
        + u64::from(crate::native_layout::NAME_SITE_SIZE) * u64::from(name_site_count);
    // Then the place where each key written in the script was found last.
    let place_hint_field = data_size.next_multiple_of(4);
    let place_hint_count = native_arrays::count_place_hints(&bytecode_program);
    let data_size = place_hint_field + 4 * u64::from(place_hint_count);
    // Then what each extension the program carries has.
    let carried_indexes = bytecode_program.extension_needs.list_carried();
    let extension_field = data_size.next_multiple_of(8);
    let data_size = match carried_indexes.len() {
        0 => data_size,
        carried_count => extension_field + CarriedExtensions::count_data_bytes(carried_count),
    };
    // A function's frame is on the stack: far smaller than it.
    let is_frame_too_large = bytecode_program.frame_items.iter().any(|frame_layout| {
        u64::from(CELL_SIZE) * u64::from(frame_layout.slot_count) > SCRIPT_STACK_SIZE / 16
    });
    if data_size > MAX_DATA_SIZE || is_frame_too_large {
        return Err(create_size_error(script_program));
    }
    let mut code_assembler = CodeAssembler::default();
    code_assembler.set_slot_windows(SLOTS_FIELD);
    let function_end_label = code_assembler.create_label();
    let number_use = find_number_use(&bytecode_program);
    let mut native_compiler = NativeCompiler {
        code_assembler,
        constant_bytes: Vec::new(),
        script_program,
        // A function that code from `eval` declares gives arrays with them.
        makes_references: bytecode_program.makes_references() || script_program.uses_eval,
        slot_base: SLOTS_FIELD,
        frame_variable_count: 0,
        variable_names: &script_program.variable_names,
        block_file_items: bytecode_program
            .block_items
            .iter()
            .map(|code_block| code_block.file_index)
            .collect(),
        function_end_label,
        switch_field: switch_field as u32,
        constant_field: constant_field as u32,
        runtime_labels: RuntimeLabels::default(),
        server_labels: None,
        error_stub_items: Vec::new(),
        constant_cell_map: HashMap::new(),
        text_payload_offsets: Vec::new(),
        inline_site: 0,
        current_line: 0,
        inline_site_items: bytecode_program.inline_site_items.clone(),
        extra_room_items,
        constant_item_copies: bytecode_program.constant_items.clone(),
        place_record_map: HashMap::new(),
        shared_text_map: HashMap::new(),
        runs_own_function: false,
        keeps_call_rule: script_program
            .file_items
            .iter()
            .any(|script_file| script_file.is_strict)
            || script_program.uses_eval,
        trace_entry_items: Vec::new(),
        trace_link_offset: 0,
        checked_slots: [None; 2],
        set_variable_map: SetVariableMap::default(),
        slot_types: SlotTypes::default(),
        fixed_tag_items: Vec::new(),
        unstored_float: None,
        handed_facts: Vec::new(),
        allows_handing: false,
        block_index: 0,
        instruction_index: None,
        whole_slots: SlotSet::default(),
        whole_operand_slots: [None; 2],
        fresh_slot_items: Vec::new(),
        held_value: None,
        held_float: None,
        allows_held: false,
        read_count_items: Vec::new(),
        jump_labels: Vec::new(),
        unstored_slot: None,
        current_block: 0,
        whole_range_items: Vec::new(),
        repeated_items: Vec::new(),
        reads_shared: false,
        missing_item: None,
        read_item: None,
        whole_items: None,
        release_item: None,
        look_item: None,
        check_item: None,
        passed_labels: Vec::new(),
        element_read_index: None,
        writes_ordinary_form: false,
        unjumped_items: Vec::new(),
        held_slot: None,
        shares_variables: bytecode_program.block_items.iter().any(|code_block| {
            code_block.instruction_items.iter().any(|code_instruction| {
                matches!(
                    code_instruction,
                    CodeInstruction::WriteShared { .. } | CodeInstruction::ReadShared { .. }
                )
            })
        }),
        next_label: function_end_label,
        name_table_offsets: HashMap::new(),
        function_table_offset: None,
        name_list_map: NameMap::default(),
        call_found_label: None,
        run_file_label: None,
        checked_label_map: BTreeMap::new(),
        own_callee: None,
        read_element_slot: None,
        uses_names_runtime: false,
        number_use,
        uses_types_runtime: false,
        eval_labels: None,
        include_field: include_field as u32,
        include_place_items,
        site_part_items: script_program
            .file_items
            .iter()
            .map(|script_file| find_site_part(&script_file.canonical_path, site_root))
            .collect(),
        place_field: place_field as u32,
        name_site_field: name_site_field as u32,
        name_site_count,
        name_site_map: HashMap::new(),
        place_hint_field: place_hint_field as u32,
        place_hint_count,
        used_hint_count: 0,
        carried_extensions: CarriedExtensions::create_items(
            &carried_indexes,
            DATA_ADDRESS + extension_field,
            script_program.function_items.len() as u32,
        ),
        extension_table_offset: 0,
        late_ask_items: Vec::new(),
        opening_failure_offset: None,
        static_text_map: HashMap::new(),
        place_table: create_place_table(&bytecode_program.place_path_items, site_root),
        start_settings: create_start_fields(start_settings),
        checks_time: bytecode_program.may_limit_time
            || crate::script_clock::find_time_seconds(
                start_settings.own_values
                    [crate::php_settings::OwnSetting::MaxExecutionTime as usize]
                    .as_deref(),
            ) > 0,
    };
    if bytecode_program.extension_needs.calls_back {
        // The function it calls is called by its number.
        let found_label = native_compiler.code_assembler.create_label();
        native_compiler.call_found_label = Some(found_label);
    }
    native_compiler.create_runtime_labels();
    native_compiler.emit_entry_point(&bytecode_program);
    native_compiler.emit_runtime_routines();
    let block_labels: Vec<CodeLabel> = (0..bytecode_program.block_items.len())
        .map(|_| native_compiler.code_assembler.create_label())
        .collect();
    let served_items = find_served_scripts(script_program, &block_labels);
    native_compiler.emit_server_routines(&served_items);
    for (block_index, code_block) in bytecode_program.block_items.iter().enumerate() {
        let frame_layout = bytecode_program.frame_items[code_block.frame_index];
        native_compiler.slot_base = match frame_layout.function_index {
            None => SLOTS_FIELD,
            Some(_) => FRAME_OFFSET_FLAG,
        };
        native_compiler.frame_variable_count = frame_layout.variable_count;
        // Those with a default value have one from the function's start on,
        // which the instructions there say.
        let required_count = code_block
            .body_function
            .filter(|&function_index| {
                bytecode_program.few_block_items[function_index] != Some(block_index)
            })
            .and_then(|function_index| {
                script_program.function_items[function_index]
                    .function_body
                    .as_ref()
            })
            .map_or(0, |function_body| function_body.count_required() as u32);
        native_compiler.set_variable_map = find_set_variables(
            &code_block.instruction_items,
            (frame_layout.variable_count, required_count),
            script_program.find_unset_scope(frame_layout.function_index),
        );
        native_compiler.variable_names =
            bytecode_program.find_variable_names(script_program, code_block.frame_index);
        native_compiler.fresh_slot_items = find_fresh_slots(&bytecode_program, block_index);
        native_compiler.slot_types = SlotTypes::create_types(
            &bytecode_program,
            (
                block_index,
                frame_layout.function_index.map_or(0, |function_index| {
                    bytecode_program.find_parameter_count(script_program, function_index as u32)
                }),
            ),
            &find_own_callee,
            &gives_float,
        );
        native_compiler.fixed_tag_items =
            find_fixed_tags(&bytecode_program, block_index, &native_compiler.slot_types);
        native_compiler.read_count_items = count_slot_reads(&bytecode_program, block_index);
        native_compiler.code_assembler.begin_body();
        native_compiler.emit_block(
            &bytecode_program,
            block_index,
            &code_block.instruction_items,
            &code_block.place_items,
            &block_labels,
        );
        native_compiler.code_assembler.end_body();
    }
    if native_compiler.call_found_label.is_some() {
        native_compiler.emit_call_found(&bytecode_program, &block_labels);
    }
    native_compiler.emit_handler_call();
    if native_compiler.eval_labels.is_some() {
        native_compiler.emit_eval_routines(&bytecode_program);
    }
    native_compiler.fill_extension_table(&bytecode_program);
    native_compiler.emit_late_asks();
    native_compiler.emit_run_file();
    native_compiler.emit_error_stubs();
    let NativeCompiler {
        carried_extensions,
        mut code_assembler,
        mut constant_bytes,
        text_payload_offsets,
        uses_names_runtime,
        uses_types_runtime,
        eval_labels,
        trace_entry_items,
        trace_link_offset,
        late_ask_items,
        extension_table_offset,
        ..
    } = native_compiler;
    code_assembler.shorten_jumps();
    // The table of call places, sorted by return address once they are
    // known.
    while constant_bytes.len() % 8 != 0 {
        constant_bytes.push(0);
    }
    let trace_table_offset = constant_bytes.len();
    constant_bytes.extend_from_slice(&(trace_entry_items.len() as u64).to_le_bytes());
    constant_bytes.resize(trace_table_offset + 8 + 24 * trace_entry_items.len(), 0);
    let code_file_offset = find_code_file_offset();
    // The constant data starts on a page, so that it is mapped apart from
    // the code.
    let code_size = (code_file_offset + code_assembler.find_code_size() as u64)
        .next_multiple_of(PAGE_SIZE)
        - code_file_offset;
    let file_size = code_file_offset + code_size + constant_bytes.len() as u64;
    if file_size > MAX_CODE_SIZE {
        return Err(create_size_error(script_program));
    }
    let code_address = CODE_ADDRESS + code_file_offset;
    let constant_address = (code_address + code_size) as u32;
    let trace_labels: Vec<CodeLabel> = trace_entry_items
        .iter()
        .map(|&(return_label, _, _)| return_label)
        .chain(late_ask_items.iter().map(|&(ask_label, _)| ask_label))
        .collect();
    let (mut code_bytes, return_addresses) =
        code_assembler.finish_with_labels(code_address, constant_address, &trace_labels);
    code_bytes.resize(code_size as usize, 0xCC);
    let mut trace_entries: Vec<[u64; 3]> = trace_entry_items
        .iter()
        .zip(&return_addresses)
        .map(|(&(_, call_kind, record_offset), &return_address)| {
            [
                return_address,
                call_kind,
                u64::from(constant_address) + u64::from(record_offset),
            ]
        })
        .collect();
    trace_entries.sort_unstable();
    for (entry_index, trace_entry) in trace_entries.iter().enumerate() {
        let entry_offset = trace_table_offset + 8 + 24 * entry_index;
        for (value_index, entry_value) in trace_entry.iter().enumerate() {
            constant_bytes[entry_offset + 8 * value_index..entry_offset + 8 * value_index + 8]
                .copy_from_slice(&entry_value.to_le_bytes());
        }
    }
    let ask_addresses = &return_addresses[trace_entry_items.len()..];
    for (&(_, word_offset), ask_address) in late_ask_items.iter().zip(ask_addresses) {
        let word_start = (extension_table_offset + word_offset) as usize;
        constant_bytes[word_start..word_start + 8].copy_from_slice(&ask_address.to_le_bytes());
    }
    let link_range = trace_link_offset as usize..trace_link_offset as usize + 8;
    constant_bytes[link_range]
        .copy_from_slice(&(u64::from(constant_address) + trace_table_offset as u64).to_le_bytes());
    // A string written in the script: its cell points at its block; a
    // record at another.
    for payload_offset in text_payload_offsets {
        let payload_range = payload_offset as usize..payload_offset as usize + 8;
        let block_offset = u64::from_le_bytes(
            constant_bytes[payload_range.clone()]
                .try_into()
                .expect("8 bytes"),
        );
        constant_bytes[payload_range]
            .copy_from_slice(&(u64::from(constant_address) + block_offset).to_le_bytes());
    }
    #[cfg(test)]
    native_compiler_tests::keep_code_size(code_bytes.len());
    let program_bytes = write_elf_file(
        &code_bytes,
        &constant_bytes,
        data_size,
        [
            uses_names_runtime,
            uses_types_runtime,
            number_use.needs_piece(),
            number_use.needs_array_piece(),
            number_use.needs_text_piece(),
            eval_labels.is_some() || number_use.runs_code,
        ],
        &carried_extensions,
    );
    Ok(CompiledProgram {
        program_bytes,
        extension_sizes: carried_extensions.list_sizes(),
    })
}

/// Where the code written here starts in the file: after the runtime,
/// on a multiple of 32 bytes ([`CodeAssembler::emit_jump_if`] counts on it).
fn find_code_file_offset() -> u64 {
    (RUNTIME_FILE_OFFSET + RUNTIME_BYTES.len() as u64).next_multiple_of(CODE_START_STEP)
}

/// The scripts the server runs: the compiled files in the first file's
/// folder whose names a request can give (`/name.php`, by the rules of
/// [`find_script_name`]), as interpreter mode's server finds them there.
fn find_served_scripts(
    script_program: &ScriptProgram,
    block_labels: &[CodeLabel],
) -> Vec<ServedScript> {
    let folder_prefix = |file_name: &str| match file_name.rfind('/') {
        Some(slash_offset) => file_name[..=slash_offset].to_string(),
        None => String::new(),
    };
    let main_folder = folder_prefix(&script_program.file_items[0].file_name);
    let mut served_items: Vec<ServedScript> = Vec::new();
    for (script_file, &block_label) in script_program.file_items.iter().zip(block_labels) {
        // A file read for a function's include runs in that function's frame.
        if script_file.frame_function.is_some() {
            continue;
        }
        let Some(base_name) = script_file.file_name.strip_prefix(main_folder.as_str()) else {
            continue;
        };
        let request_path = format!("/{base_name}");
        let is_servable = find_script_name(request_path.as_bytes()).as_deref() == Some(base_name);
        let is_new = served_items
            .iter()
            .all(|served_script| served_script.request_path != request_path);
        if is_servable && is_new {
            served_items.push(ServedScript {
                request_path,
                block_label,
            });
        }
    }
    served_items
}

fn create_size_error(script_program: &ScriptProgram) -> ScriptError {
    ScriptError::create_error(
        ErrorKind::NotSupported,
        "a program this large (its code or memory would be over 768 MiB)",
        &script_program.file_items[0].file_name,
        0,
    )
}

/// The runtime's routines, written once into every program.
#[derive(Default)]
struct RuntimeLabels {
    entry_point: Option<CodeLabel>,
    first_block: Option<CodeLabel>,
    write_all: Option<CodeLabel>,
    flush_output: Option<CodeLabel>,
    write_output: Option<CodeLabel>,
    echo_number: Option<CodeLabel>,
    produce_bits: Option<CodeLabel>,
    pick_number: Option<CodeLabel>,
    pick_again: Option<CodeLabel>,
    report_message: Option<CodeLabel>,
    exit_success: Option<CodeLabel>,
    exit_failure: Option<CodeLabel>,
    seed_random: Option<CodeLabel>,
    run_script: Option<CodeLabel>,
    report_stop: Option<CodeLabel>,
    print_link: Option<CodeLabel>,
    handler_call: Option<CodeLabel>,
}

/// An error found while the program runs: where its code goes, and what
/// it does.
struct ErrorStub {
    stub_label: CodeLabel,
    stub_kind: StubKind,
}

enum StubKind {
    /// An error that ends the script ([`NativeCompiler::emit_report_stop`]):
    /// the message at this offset of the constant data, or (`None`) the
    /// one a routine of the runtime wrote, whose length is in rax.
    StopReport {
        message_item: Option<(u32, u32)>,
        /// [`MARKED_MESSAGE`] and [`COMPILE_ERROR_MESSAGE`].
        message_flags: u32,
        place_offset: u32,
    },
    /// Calls that nest too deep or would take the stack too low: the
    /// runtime writes the message, PHP's for the memory limit when that
    /// stops them first (epic 16, story 5), nphp's for its own limit
    /// when not.
    FramesStop {
        call_failure: CallFailure,
        name_offset: u32,
        name_length: u32,
        place_offset: u32,
    },
    /// The head of a loop found the stack limit above the stack (epic
    /// 16, story 6): when the script passed its time limit, the runtime
    /// writes PHP's error; when the strings raised the limit, the loop
    /// goes on at `return_label`.
    TimeStop {
        place_offset: u32,
        return_label: CodeLabel,
    },
    /// The warnings that wait after a routine of the runtime, printed at
    /// the place's record; rax and rdx are kept.
    PrintNotices {
        place_offset: u32,
        return_label: CodeLabel,
    },
    /// The warning that a variable has no value, at the place's record;
    /// then the code goes on at `return_label`.
    PrintWarning {
        message_offset: u32,
        message_length: u32,
        place_offset: u32,
        return_label: CodeLabel,
    },
    /// Not an error: lets go of the string in a slot about to be
    /// overwritten, keeping `kept_registers`, then goes back to
    /// `return_label`. Out of the way, so a store that has no string to
    /// let go of jumps nowhere.
    ReleaseString {
        cell_field: u32,
        kept_registers: (RegisterCode, RegisterCode),
        return_label: CodeLabel,
        /// In code that runs once, which a routine of all such places does
        /// for it: a site of many files has hundreds of them.
        is_single: bool,
        /// Only an array is let go of; else a string or an array, and the
        /// jump here leaves the flags of the type's compare with a string's.
        is_array: bool,
    },
    /// Not an error: a slot whose reference nothing else has gets the
    /// value of it, then goes back to `return_label`; one whose reference
    /// something else has too goes to `shared_label`.
    SettleReference {
        cell_field: u32,
        shared_label: CodeLabel,
        return_label: CodeLabel,
    },
}

/// The register that has the record of the place for the code of
/// [`NativeCompiler::emit_checked_routines`]: r11, which gives a routine
/// nothing.
const PLACE_EXTENDED_INDEX: u8 = 3;

/// Where the code is that the stubs share
/// ([`NativeCompiler::emit_shared_stubs`]).
struct SharedStubLabels {
    /// Reports an error a routine of the runtime wrote (rax: its
    /// message's length; rdx: the place's record), in this frame.
    placed_stop: CodeLabel,
    /// Prints the warnings that wait (rdi: the place's record); rax and
    /// rdx are kept.
    print_notices: CodeLabel,
    /// Prints a warning (rdi: its text, rsi: its length, rcx: the
    /// place's record).
    print_warning: CodeLabel,
}

/// A value the instruction just written left in rax as well as in its
/// slot, for the next instruction to take from there
/// ([`NativeCompiler::emit_held_form`]): the next one need not wait for
/// the slot's memory to give back what was just written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct HeldValue {
    slot_index: u32,
    /// The register that holds its tag word too; `None` for a whole
    /// number.
    tag_register: Option<RegisterCode>,
    /// Whether the slot holds it too. A temporary value that only the
    /// next instruction reads stays in rax alone: that instruction's
    /// form for a held value stores it, out of the way, before it
    /// leaves for its ordinary form.
    is_stored: bool,
    /// Not a value: rdx is the address of the element just written, in
    /// an array of the variable's own, for a read of that element
    /// ([`NativeCompiler::plan_held_element`]). `slot_index` is the
    /// variable's.
    is_element: bool,
}

/// The most places of an array written in the script whose copy the
/// program's own code looks at before it writes over it
/// ([`NativeCompiler::emit_refill_look`]).
const MOST_LOOKED_PLACES: u32 = 8;

struct NativeCompiler<'program> {
    code_assembler: CodeAssembler,
    /// Texts and messages, after the code in the file.
    constant_bytes: Vec<u8>,
    script_program: &'program ScriptProgram,
    /// Whether an element may be a reference: with none made
    /// ([`BytecodeProgram::makes_references`]), the quick ways to read an
    /// array don't ask.
    makes_references: bool,
    /// Where the slots of the block being written are:
    /// [`SLOTS_FIELD`] for the script's own, [`FRAME_OFFSET_FLAG`] for a
    /// function's frame.
    slot_base: u32,
    /// How many of the frame's slots are variables, and their names.
    frame_variable_count: u32,
    variable_names: &'program ScopeNames,
    /// Each block's file, by the block's index, for messages.
    block_file_items: Vec<usize>,
    /// Where `return` goes in the function's block being written.
    function_end_label: CodeLabel,
    /// Where the functions' bytes are in the program's memory, one each
    /// by index: 1 when an included file's function is switched on.
    switch_field: u32,
    /// Where the cell for the script's constants is, when it has some:
    /// the cell of each place that reads one by its name follows.
    constant_field: u32,
    runtime_labels: RuntimeLabels,
    server_labels: Option<ServerLabels>,
    error_stub_items: Vec<ErrorStub>,
    /// The constant cells made so far, by (type, payload).
    constant_cell_map: HashMap<(u8, u64), u32>,
    /// The 8-byte values in the constant data that hold an offset in it,
    /// to be made its address: a constant string's block, a record's.
    text_payload_offsets: Vec<u32>,
    /// The call copied into its caller the instruction being written
    /// comes from ([`InstructionPlace::inline_site`]), and its line.
    inline_site: u32,
    current_line: u32,
    inline_site_items: Vec<InlineSite>,
    constant_item_copies: Vec<ScriptConstant>,
    /// The records of places made so far, by (file, line, inline site,
    /// whether one of PHP's functions runs there), as
    /// `runtime/stop_reports.rs` reads them.
    place_record_map: HashMap<(usize, u32, u32, bool), u32>,
    /// Where the texts many places use are ([`Self::add_shared_text`]).
    shared_text_map: HashMap<Vec<u8>, u32>,
    /// Whether the instruction being written runs one of PHP's functions,
    /// which then calls an error handler itself.
    runs_own_function: bool,
    carried_extensions: CarriedExtensions,
    /// Where the table of them is ([`Self::emit_extension_link`]).
    extension_table_offset: u32,
    /// For each extension whose code isn't open when the program starts,
    /// the routine that opens it and asks it ([`Self::emit_late_asks`]), and
    /// where the table has its address.
    late_ask_items: Vec<(CodeLabel, u32)>,
    /// Where [`OPENING_FAILURE`] is in the constant data, once it is.
    opening_failure_offset: Option<u32>,
    /// Whether each call by name keeps whose rules it follows
    /// ([`Self::emit_call_rule`]).
    keeps_call_rule: bool,
    /// The table of call places: the label right after each call, its
    /// kind, and its record's offset.
    trace_entry_items: Vec<(CodeLabel, u64, u32)>,
    /// The 8 bytes of the constant data that hold the table's address.
    trace_link_offset: u32,
    /// The variables of the instruction being written that were checked
    /// before it ([`Self::emit_instruction`]).
    checked_slots: [Option<u32>; 2],
    /// The variables of the block being written that surely have a value
    /// when each of its instructions starts: reading them needs no look.
    set_variable_map: SetVariableMap,
    /// The types the slots of the block being written can hold.
    slot_types: SlotTypes,
    /// The temporary slots of that block whose type is written once, where
    /// the block starts ([`find_fixed_tags`]), by index: the type.
    fixed_tag_items: Vec<Option<u8>>,
    /// The slot whose float the instruction just written left in xmm0
    /// alone, for the next one: nothing else reads it.
    unstored_float: Option<u32>,
    /// While a call is written: the variables it reads in place of its
    /// arguments ([`NativeCompiler::find_handed_source`]), with what is
    /// known of their values, which is kept for what reads them by name.
    handed_facts: Vec<(u32, SlotFact)>,
    /// Whether an instruction may leave its float only in xmm0
    /// ([`Self::is_float_handed`]): in the block's own instructions, once
    /// each, not in a loop's second copy.
    allows_handing: bool,
    /// The block being written, by index.
    block_index: usize,
    /// The instruction of the block being written, by index; `None`
    /// outside the block's instructions.
    instruction_index: Option<usize>,
    /// Where the instruction after the one being written starts.
    next_label: CodeLabel,
    /// In a loop's second copy ([`crate::whole_loops`]), the slots that
    /// hold whole numbers when the instruction being written starts, if it
    /// has a faster form; none anywhere else.
    whole_slots: SlotSet,
    /// The slots the code just written for this instruction found to
    /// hold whole numbers, while the code that follows that look is
    /// written: one of them written over keeps its type, and holds
    /// nothing to let go of.
    whole_operand_slots: [Option<u32>; 2],
    /// In that copy, the slot whose whole number rax holds too.
    held_slot: Option<u32>,
    /// Whether the program uses variables that may be references.
    shares_variables: bool,
    /// The temporary slots of the function being written that one
    /// instruction writes, at most once a call ([`find_fresh_slots`]):
    /// they hold nothing when it does.
    fresh_slot_items: Vec<bool>,
    /// What the instruction just written left in rax, when the next one
    /// starts only from there.
    held_value: Option<HeldValue>,
    /// A slot the instruction just written gave a float, for certain, that
    /// xmm0 holds too, and the index of the one that may take it from there
    /// ([`Self::find_held_float`]).
    held_float: Option<(u32, usize)>,
    /// Whether an instruction may leave its value in rax for the next
    /// one: in the instructions of a block, once each.
    allows_held: bool,
    /// How many instructions of the frame's blocks read each slot
    /// ([`count_slot_reads`]); empty when one may read any of them.
    read_count_items: Vec<u8>,
    /// The label of each instruction of the block being written, or of
    /// the copy of its loop being written.
    jump_labels: Vec<CodeLabel>,
    /// The slot whose store [`Self::emit_store_tagged`] leaves out: the
    /// next instruction takes the value from rax alone
    /// ([`HeldValue::is_stored`]).
    unstored_slot: Option<u32>,
    /// The block whose instructions are being written.
    current_block: usize,
    /// The first and last instruction of each of its loops that has a
    /// second copy ([`crate::whole_loops`]): the look before the copy
    /// reads the types the slots hold, so every value is stored there.
    whole_range_items: Vec<(usize, usize)>,
    /// For each instruction of the block being written, whether it may run
    /// many times: in a loop, or in a function. Another runs once each time
    /// its file does, and less code is worth more there than a faster way
    /// for types it seldom sees.
    repeated_items: Vec<bool>,
    /// Whether the block reads variables that may be references, whose
    /// kinds are never known.
    reads_shared: bool,
    /// The routine that gives `null`, with its warning, for a variable that
    /// has no value, once something calls it ([`emit_missing_routine`]).
    missing_item: Option<CodeLabel>,
    /// The routine that reads a variable used with `&` in code that runs
    /// once ([`emit_read_routine`]).
    read_item: Option<CodeLabel>,
    /// The routines that load a whole number or a boolean as a whole number,
    /// into rax and into rcx ([`emit_whole_routine`]).
    whole_items: Option<[CodeLabel; 2]>,
    /// The routine that lets go of what a slot holds, likewise
    /// ([`emit_release_routine`]).
    release_item: Option<CodeLabel>,
    /// The routine that prints the warnings that wait, if any, likewise
    /// ([`emit_look_routine`]).
    look_item: Option<CodeLabel>,
    /// The routine that then stops the script if the runtime's routine
    /// failed, likewise ([`emit_check_routine`]).
    check_item: Option<CodeLabel>,
    /// The labels of the instructions that emit nothing, passed with a
    /// value held: placed with the ordinary form of the one that takes
    /// it.
    passed_labels: Vec<CodeLabel>,
    /// The instruction that reads the element whose address is held in
    /// rdx ([`Self::plan_held_element`]).
    element_read_index: Option<usize>,
    /// Whether the instruction being written is the ordinary form of one
    /// that has a form for a held value: it is out of the way, where
    /// code that puts more out of the way can't be.
    writes_ordinary_form: bool,
    /// The instructions of the block being written that no jump goes to,
    /// by index: only the one before leads there.
    unjumped_items: Vec<bool>,
    /// The table of each frame's names, by the frame's index, for a frame
    /// whose variables are found by name: its offset in the constant data.
    name_table_offsets: HashMap<u32, u32>,
    /// The table of the script's functions, for a function found by name:
    /// its offset in the constant data, once one is.
    function_table_offset: Option<u32>,
    /// Where the names of each call's last values are, once a call asks
    /// for them ([`NativeCompiler::find_name_list`]).
    name_list_map: NameMap<u32, u32>,
    /// The routine that calls a function found by name
    /// ([`Self::emit_call_found`]), once a call needs it.
    call_found_label: Option<CodeLabel>,
    /// The routine that runs a file for an `include`
    /// ([`Self::emit_run_file`]), once one needs it.
    run_file_label: Option<CodeLabel>,
    /// The code that calls a routine and looks at what it gave, for the
    /// code that runs once ([`Self::emit_checked_routines`]), by the
    /// routine's address.
    checked_label_map: BTreeMap<u64, CodeLabel>,
    /// The number of nphp's own function the instruction being written
    /// calls, when the script names it ([`find_own_callee`]).
    own_callee: Option<i64>,
    /// The temporary slot the instruction before read an element into, when
    /// only this one reads it ([`find_read_element`]).
    read_element_slot: Option<u32>,
    /// Whether the code calls a routine of the runtime's piece for names,
    /// which the program then carries.
    uses_names_runtime: bool,
    /// Whether the program carries the piece for numbers, and whether its
    /// script may give `rand` a seed.
    number_use: NumberUse,
    /// Whether the program calls the runtime's piece for types.
    uses_types_runtime: bool,
    /// The routines for the runtime's piece for `eval`, once the code
    /// uses it (the program then carries it).
    eval_labels: Option<EvalLabels>,
    /// The marks of the files that ran, 8 bytes for each canonical path
    /// ([`find_include_places`]).
    include_field: u32,
    /// Each file's mark among them, by the file's index.
    include_place_items: Vec<u32>,
    /// Each file's path below the site's root, by the file's index: how
    /// the program names it, in its messages too (epic 16, story 1).
    site_part_items: Vec<String>,
    /// Where the cells of the texts of `__FILE__` and `__DIR__` are.
    place_field: u32,
    /// Where what places that read or write a variable by name keep
    /// starts, how many there are room for, and each one's place (its
    /// block and instruction).
    name_site_field: u32,
    name_site_count: u32,
    /// Where the places found last are ([`native_arrays`]), how many there
    /// is room for, and how many keys have one: those past the room share the
    /// last.
    place_hint_field: u32,
    place_hint_count: u32,
    used_hint_count: u32,
    /// The block of each string in the constant data.
    static_text_map: HashMap<Vec<u8>, u32>,
    name_site_map: HashMap<(usize, usize), u32>,
    /// For each function, how many values past its parameters its frame
    /// has room for ([`add_extra_rooms`]).
    extra_room_items: Vec<u32>,
    /// Their parts below the site's root ([`create_place_table`]).
    place_table: Vec<u8>,
    /// What the program sets when it starts for the settings it was
    /// compiled with; `None` for PHP's built-in ones, or once written.
    start_settings: Option<StartFields>,
    /// Whether loops look for the time limit (epic 16, story 6): the
    /// script may set one, or starts with one.
    checks_time: bool,
}

/// The settings a program was compiled with, as its entry point writes
/// them: the block it carries, and the first values of the fields for
/// how messages are shown and the level of errors reported.
struct StartFields {
    block_bytes: Vec<u8>,
    show_value: i64,
    level_value: i64,
    /// The memory limit (epic 16, story 5), and PHP's warnings about
    /// the settings, printed when the program starts.
    limit_bytes: u64,
    warning_items: Vec<String>,
    /// The time limit (epic 16, story 6), in seconds: 0 or less is none.
    time_seconds: i64,
}

/// The [`StartFields`] of `start_settings`; `None` for PHP's built-in
/// settings, which need nothing written.
fn create_start_fields(
    start_settings: &crate::setting_files::StartSettings,
) -> Option<StartFields> {
    if start_settings.is_built_in() {
        return None;
    }
    let own_values = &start_settings.own_values;
    let error_level = crate::php_settings::find_error_level(
        own_values[crate::php_settings::OwnSetting::ErrorReporting as usize].as_deref(),
    );
    Some(StartFields {
        block_bytes: start_settings.write_block(),
        show_value: crate::script_interpreter::find_show_rule(own_values).create_field_value()
            as i64,
        level_value: error_level ^ E_ALL,
        limit_bytes: crate::php_settings::find_limit_bytes(
            own_values[crate::php_settings::OwnSetting::MemoryLimit as usize].as_deref(),
        ),
        warning_items: start_settings.start_warning_items.clone(),
        time_seconds: crate::script_clock::find_time_seconds(
            own_values[crate::php_settings::OwnSetting::MaxExecutionTime as usize].as_deref(),
        ),
    })
}

/// The routines of the compiled code the piece for `eval` uses
/// ([`NativeCompiler::emit_eval_routines`]).
#[derive(Clone, Copy)]
struct EvalLabels {
    /// Writes the program's links for the piece (`EVAL_LINKS_FIELD`).
    write_links: CodeLabel,
    /// The routines the piece calls, as C functions.
    print_bytes: CodeLabel,
    report_failure: CodeLabel,
    call_function: CodeLabel,
    /// Inside the routine for calls by name: the jump to the entrance of
    /// the function whose number is in rax.
    function_dispatch: CodeLabel,
}

impl NativeCompiler<'_> {
    fn create_runtime_labels(&mut self) {
        let code_assembler = &mut self.code_assembler;
        let runtime_labels = &mut self.runtime_labels;
        for label_field in [
            &mut runtime_labels.entry_point,
            &mut runtime_labels.write_all,
            &mut runtime_labels.flush_output,
            &mut runtime_labels.write_output,
            &mut runtime_labels.echo_number,
            &mut runtime_labels.produce_bits,
            &mut runtime_labels.pick_number,
            &mut runtime_labels.pick_again,
            &mut runtime_labels.report_message,
            &mut runtime_labels.exit_success,
            &mut runtime_labels.exit_failure,
            &mut runtime_labels.seed_random,
            &mut runtime_labels.run_script,
            &mut runtime_labels.report_stop,
            &mut runtime_labels.print_link,
            &mut runtime_labels.handler_call,
        ] {
            *label_field = Some(code_assembler.create_label());
        }
        self.server_labels = Some(ServerLabels::create_labels(code_assembler));
    }

    fn find_label(&self, label_field: Option<CodeLabel>) -> CodeLabel {
        label_field.expect("runtime labels are created first")
    }

    /// [`Self::add_constant`] of a text many places use, kept once.
    fn add_shared_text(&mut self, text_bytes: &[u8]) -> u32 {
        if let Some(&text_offset) = self.shared_text_map.get(text_bytes) {
            return text_offset;
        }
        let text_offset = self.add_constant(text_bytes);
        self.shared_text_map
            .insert(text_bytes.to_vec(), text_offset);
        text_offset
    }

    /// Adds bytes to the constant data; gives their offset.
    fn add_constant(&mut self, constant_bytes: &[u8]) -> u32 {
        let constant_offset = self.constant_bytes.len() as u32;
        self.constant_bytes.extend_from_slice(constant_bytes);
        constant_offset
    }

    /// The program starts here: rbx = its memory, SIGPIPE ignored (a
    /// closed pipe ends the program quietly, as in interpreter mode). With
    /// arguments it is a web server; with none, `rand()` is seeded, the
    /// script run, its output written, exit 0.
    fn emit_entry_point(&mut self, bytecode_program: &BytecodeProgram) {
        let entry_label = self.find_label(self.runtime_labels.entry_point);
        let seed_label = self.find_label(self.runtime_labels.seed_random);
        let server_label = self.server_labels().server_main;
        // The script's first block is labeled later; call through a jump.
        let script_label = self.code_assembler.create_label();
        self.runtime_labels.first_block = Some(script_label);
        // rt_sigaction(SIGPIPE, {SIG_IGN}, NULL, 8).
        let action_offset = self.add_constant(&[
            1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            0, 0, 0,
        ]);
        let flush_label = self.find_label(self.runtime_labels.flush_output);
        let exit_label = self.find_label(self.runtime_labels.exit_success);
        let run_label = self.find_label(self.runtime_labels.run_script);
        let failure_label = self.find_label(self.runtime_labels.exit_failure);
        let stack_text = b"nphp: cannot reserve the stack the script runs on\n";
        let stack_offset = self.add_constant(stack_text);
        let assembler = &mut self.code_assembler;
        let reserved_label = assembler.create_label();
        assembler.place_label(entry_label);
        assembler.emit_load_constant(RBX_REGISTER, DATA_ADDRESS as i64);
        assembler.emit_load_windows(DATA_ADDRESS);
        // The runtime's links: the routine that prints, the table of call
        // places.
        let print_link = self
            .runtime_labels
            .print_link
            .expect("labels are made first");
        self.trace_link_offset = {
            while !self.constant_bytes.len().is_multiple_of(8) {
                self.constant_bytes.push(0);
            }
            self.add_constant(&[0; 8])
        };
        let assembler = &mut self.code_assembler;
        assembler.emit_load_label_address(RAX_REGISTER, print_link);
        assembler.emit_store_memory(OUTPUT_LINK_FIELD, RAX_REGISTER);
        assembler.emit_load_address(RAX_REGISTER, self.trace_link_offset);
        assembler.emit_store_memory(TRACE_TABLE_FIELD, RAX_REGISTER);
        let handler_label = self.find_label(self.runtime_labels.handler_call);
        let assembler = &mut self.code_assembler;
        assembler.emit_load_label_address(RAX_REGISTER, handler_label);
        assembler.emit_store_memory(HANDLER_CALL_FIELD, RAX_REGISTER);
        self.emit_extension_link();
        let assembler = &mut self.code_assembler;
        if self.number_use.calls_by_number {
            let call_routine = if self.number_use.needs_piece() {
                NPHP_CALL_NUMBER_ADDRESS
            } else {
                NPHP_CALL_EVAL_NUMBER_ADDRESS
            };
            assembler.emit_load_constant(RAX_REGISTER, call_routine as i64);
            assembler.emit_store_memory(NUMBER_CALL_FIELD, RAX_REGISTER);
            let call_routine = if self.number_use.needs_array_piece() {
                NPHP_CALL_ARRAY_LIST_ADDRESS
            } else {
                NPHP_CALL_EVAL_ARRAY_ADDRESS
            };
            assembler.emit_load_constant(RAX_REGISTER, call_routine as i64);
            assembler.emit_store_memory(ARRAY_CALL_FIELD, RAX_REGISTER);
            let call_routine = if self.number_use.needs_text_piece() {
                NPHP_CALL_TEXT_LIST_ADDRESS
            } else {
                NPHP_CALL_EVAL_TEXT_ADDRESS
            };
            assembler.emit_load_constant(RAX_REGISTER, call_routine as i64);
            assembler.emit_store_memory(TEXT_CALL_FIELD, RAX_REGISTER);
        }
        self.emit_scope_links(bytecode_program);
        // The settings it was compiled with (epic 16, story 4), when they
        // are not PHP's built-in ones.
        let start_fields = self.start_settings.take();
        let limit_bytes = start_fields
            .as_ref()
            .map_or(BUILT_IN_MEMORY_LIMIT, |start_fields| {
                start_fields.limit_bytes
            });
        let time_seconds = start_fields
            .as_ref()
            .map_or(0, |start_fields| start_fields.time_seconds);
        let mut warning_offsets = Vec::new();
        if let Some(start_fields) = start_fields {
            for warning_text in &start_fields.warning_items {
                let warning_offset = self.add_constant(warning_text.as_bytes());
                warning_offsets.push((warning_offset, warning_text.len()));
            }
            while !self.constant_bytes.len().is_multiple_of(8) {
                self.constant_bytes.push(0);
            }
            let block_offset =
                self.add_constant(&(start_fields.block_bytes.len() as u64).to_le_bytes());
            self.add_constant(&start_fields.block_bytes);
            let assembler = &mut self.code_assembler;
            assembler.emit_load_address(RAX_REGISTER, block_offset);
            assembler.emit_store_memory(SETTINGS_BLOCK_FIELD, RAX_REGISTER);
            for (field_offset, field_value) in [
                (SHOW_RULE_FIELD, start_fields.show_value),
                (ERROR_LEVEL_FIELD, start_fields.level_value),
                (
                    MEMORY_LIMIT_FIELD,
                    (start_fields.limit_bytes ^ BUILT_IN_MEMORY_LIMIT) as i64,
                ),
            ] {
                if field_value != 0 {
                    assembler.emit_load_constant(RAX_REGISTER, field_value);
                    assembler.emit_store_memory(field_offset, RAX_REGISTER);
                }
            }
        }
        let assembler = &mut self.code_assembler;
        assembler.emit_load_constant(RAX_REGISTER, SIGACTION_SYSCALL);
        assembler.emit_load_constant(RDI_REGISTER, SIGPIPE_SIGNAL);
        assembler.emit_load_address(RSI_REGISTER, action_offset);
        assembler.emit_load_constant(RDX_REGISTER, 0);
        assembler.emit_bytes(&[0x41, 0xBA, 8, 0, 0, 0]); // mov r10d, 8
        assembler.emit_syscall();
        // mmap(NULL, size, PROT_READ | PROT_WRITE, MAP_PRIVATE |
        // MAP_ANONYMOUS | MAP_NORESERVE, -1, 0): the script's stack.
        assembler.emit_load_constant(RAX_REGISTER, MMAP_SYSCALL);
        assembler.emit_load_constant(RDI_REGISTER, 0);
        assembler.emit_load_constant(RSI_REGISTER, SCRIPT_STACK_SIZE as i64);
        assembler.emit_load_constant(RDX_REGISTER, 3);
        assembler.emit_load_extended_constant(2, 0x4022);
        assembler.emit_load_extended_constant(0, u32::MAX);
        assembler.emit_load_extended_constant(1, 0);
        assembler.emit_syscall();
        // An error is -4095 to -1.
        assembler.emit_compare_constant(RAX_REGISTER, -4096);
        assembler.emit_jump_if(BELOW_EQUAL_CONDITION, reserved_label);
        assembler.emit_load_constant(RAX_REGISTER, WRITE_SYSCALL);
        assembler.emit_load_constant(RDI_REGISTER, 2);
        assembler.emit_load_address(RSI_REGISTER, stack_offset);
        assembler.emit_load_constant(RDX_REGISTER, stack_text.len() as i64);
        assembler.emit_syscall();
        assembler.emit_jump(failure_label);
        assembler.place_label(reserved_label);
        assembler.emit_register_operation(MOV_OPCODE, RCX_REGISTER, RAX_REGISTER);
        assembler.emit_load_constant(RDX_REGISTER, STACK_MARGIN_SIZE as i64);
        assembler.emit_register_operation(ADD_OPCODE, RCX_REGISTER, RDX_REGISTER);
        assembler.emit_store_memory(STACK_LIMIT_FIELD, RCX_REGISTER);
        assembler.emit_load_constant(RDX_REGISTER, SCRIPT_STACK_SIZE as i64);
        assembler.emit_register_operation(ADD_OPCODE, RAX_REGISTER, RDX_REGISTER);
        assembler.emit_store_memory(STACK_TOP_FIELD, RAX_REGISTER);
        // Calls take the stack no lower than the memory limit allows
        // (epic 16, story 5): the runtime moves this as strings come and
        // go (`script_memory::update_stack_limit`).
        if limit_bytes < SCRIPT_STACK_SIZE - STACK_MARGIN_SIZE {
            assembler.emit_load_constant(RDX_REGISTER, limit_bytes as i64);
            assembler.emit_bytes(&[0x48, 0x29, 0xD0]); // sub rax, rdx
            assembler.emit_store_memory(STACK_LIMIT_FIELD, RAX_REGISTER);
        }
        // The site's root, and `--root` taken out of the arguments.
        assembler.emit_bytes(&[0x48, 0x89, 0xE7]); // mov rdi, rsp
        assembler.emit_load_effective(RSI_REGISTER, ROOT_BUFFER_FIELD);
        assembler.emit_call_address(NPHP_FIND_SITE_ROOT_ADDRESS);
        assembler.emit_bytes(&[0x48, 0x01, 0xC4]); // add rsp, rax
        if !self.place_table.is_empty() {
            let table_offset = self.add_constant(&self.place_table.clone());
            let assembler = &mut self.code_assembler;
            assembler.emit_load_address(RDI_REGISTER, table_offset);
            assembler.emit_load_effective(RSI_REGISTER, self.place_field);
            assembler.emit_call_address(NPHP_MAKE_PLACE_TEXTS_ADDRESS);
        }
        let assembler = &mut self.code_assembler;
        // argc, at the top of the stack.
        assembler.emit_bytes(&[0x48, 0x83, 0x3C, 0x24, 0x01]); // cmp qword [rsp], 1
        assembler.emit_jump_if(0xF, server_label); // jg
        // PHP's warnings about the settings, "in Unknown on line 0".
        // The stack aligned for the call, with where it was kept on it
        // twice (rbx holds the data's address).
        for (warning_offset, warning_length) in warning_offsets {
            assembler.emit_bytes(&[0x48, 0x89, 0xE0]); // mov rax, rsp
            assembler.emit_bytes(&[0x48, 0x83, 0xE4, 0xF0]); // and rsp, -16
            assembler.emit_push(RAX_REGISTER);
            assembler.emit_push(RAX_REGISTER);
            assembler.emit_load_address(RDI_REGISTER, warning_offset);
            assembler.emit_load_constant(RSI_REGISTER, warning_length as i64);
            assembler.emit_load_constant(RDX_REGISTER, E_WARNING);
            assembler.emit_bytes(&[0x31, 0xC9]); // xor ecx, ecx
            assembler.emit_bytes(&[0x45, 0x31, 0xC0]); // xor r8d, r8d
            assembler.emit_call_address(NPHP_PRINT_WARNING_ADDRESS);
            assembler.emit_bytes(&[0x48, 0x8B, 0x24, 0x24]); // mov rsp, [rsp]
        }
        // The time limit it was compiled with counts from here (epic 16,
        // story 6), called as the warnings are.
        if time_seconds > 0 {
            assembler.emit_bytes(&[0x48, 0x89, 0xE0]); // mov rax, rsp
            assembler.emit_bytes(&[0x48, 0x83, 0xE4, 0xF0]); // and rsp, -16
            assembler.emit_push(RAX_REGISTER);
            assembler.emit_push(RAX_REGISTER);
            assembler.emit_load_constant(RDI_REGISTER, time_seconds);
            assembler.emit_call_address(NPHP_START_TIME_LIMIT_ADDRESS);
            assembler.emit_bytes(&[0x48, 0x8B, 0x24, 0x24]); // mov rsp, [rsp]
        }
        assembler.emit_call(seed_label);
        assembler.emit_load_label_address(RAX_REGISTER, script_label);
        assembler.emit_call(run_label);
        assembler.emit_call(flush_label);
        assembler.emit_jump(exit_label);
    }

    /// run_script(rax = a block): runs it on the script's own stack, then
    /// goes back to the stack it was called from.
    fn emit_run_script(&mut self) {
        let routine_label = self.find_label(self.runtime_labels.run_script);
        let assembler = &mut self.code_assembler;
        assembler.place_label(routine_label);
        assembler.emit_push(RBP_REGISTER);
        assembler.emit_bytes(&[0x48, 0x89, 0xE1]); // mov rcx, rsp
        assembler.emit_store_memory(SAVED_STACK_FIELD, RCX_REGISTER);
        assembler.emit_load_memory(RCX_REGISTER, STACK_TOP_FIELD);
        assembler.emit_bytes(&[0x48, 0x89, 0xCC]); // mov rsp, rcx
        // No function's frame: a stack trace ends here.
        assembler.emit_bytes(&[0x31, 0xED]); // xor ebp, ebp
        assembler.emit_store_constant(INCLUDE_TOP_FIELD, 0);
        // 8 bytes, so the block finds the stack aligned
        // (`CodeAssembler::begin_body`).
        assembler.emit_push(RCX_REGISTER);
        assembler.emit_call_register(RAX_REGISTER);
        // The functions for the end (epic 16, story 3), on the script's
        // stack, whose top is aligned for the call.
        let ended_label = assembler.create_label();
        assembler.emit_call_address(NPHP_RUN_SHUTDOWN_CALLS_ADDRESS);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, ended_label);
        self.emit_unplaced_stop();
        let assembler = &mut self.code_assembler;
        assembler.place_label(ended_label);
        assembler.emit_load_memory(RCX_REGISTER, SAVED_STACK_FIELD);
        assembler.emit_bytes(&[0x48, 0x89, 0xCC]); // mov rsp, rcx
        assembler.emit_pop(RBP_REGISTER);
        assembler.emit_return();
    }

    /// seed_random(): getrandom(&state, 8, 0); if it fails, the clock
    /// (rdtsc).
    fn emit_seed_random(&mut self) {
        let routine_label = self.find_label(self.runtime_labels.seed_random);
        let assembler = &mut self.code_assembler;
        let seeded_label = assembler.create_label();
        assembler.place_label(routine_label);
        assembler.emit_load_constant(RAX_REGISTER, GETRANDOM_SYSCALL);
        assembler.emit_load_effective(RDI_REGISTER, RANDOM_STATE_FIELD);
        assembler.emit_load_constant(RSI_REGISTER, 8);
        assembler.emit_load_constant(RDX_REGISTER, 0);
        assembler.emit_syscall();
        assembler.emit_compare_constant(RAX_REGISTER, 8);
        assembler.emit_jump_if(EQUAL_CONDITION, seeded_label);
        assembler.emit_bytes(&[0x0F, 0x31]); // rdtsc
        assembler.emit_bytes(&[0x48, 0xC1, 0xE2, 0x20]); // shl rdx, 32
        assembler.emit_bytes(&[0x48, 0x09, 0xD0]); // or rax, rdx
        assembler.emit_store_memory(RANDOM_STATE_FIELD, RAX_REGISTER);
        assembler.place_label(seeded_label);
        assembler.emit_return();
    }

    fn emit_runtime_routines(&mut self) {
        self.emit_exit_routines();
        self.emit_seed_random();
        self.emit_run_script();
        self.emit_write_all();
        self.emit_flush_output();
        self.emit_write_output();
        self.emit_echo_number();
        self.emit_produce_bits();
        self.emit_pick_number();
        self.emit_pick_again();
        self.emit_report_message();
        self.emit_report_stop();
        self.emit_print_link();
    }

    fn emit_exit_routines(&mut self) {
        let success_label = self.find_label(self.runtime_labels.exit_success);
        let failure_label = self.find_label(self.runtime_labels.exit_failure);
        let assembler = &mut self.code_assembler;
        for (exit_label, exit_code) in [(success_label, 0), (failure_label, FAILURE_EXIT_CODE)] {
            assembler.place_label(exit_label);
            assembler.emit_load_constant(RAX_REGISTER, EXIT_GROUP_SYSCALL);
            assembler.emit_load_constant(RDI_REGISTER, exit_code);
            assembler.emit_syscall();
        }
    }

    /// write_all(rdi = fd, rsi = bytes, rdx = length): writes them all.
    /// A closed pipe on the output ends the program with 0, as interpreter
    /// mode does; another failure says so and exits with 255. While an
    /// error is reported, a failure just gives up.
    fn emit_write_all(&mut self) {
        let message_text = b"nphp: cannot write the output\n";
        let message_offset = self.add_constant(message_text);
        let routine_label = self.find_label(self.runtime_labels.write_all);
        let success_label = self.find_label(self.runtime_labels.exit_success);
        let failure_label = self.find_label(self.runtime_labels.exit_failure);
        let assembler = &mut self.code_assembler;
        let loop_label = assembler.create_label();
        let done_label = assembler.create_label();
        let failed_label = assembler.create_label();
        let other_label = assembler.create_label();
        assembler.place_label(routine_label);
        assembler.place_label(loop_label);
        assembler.emit_register_operation(TEST_OPCODE, RDX_REGISTER, RDX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, done_label);
        assembler.emit_load_constant(RAX_REGISTER, WRITE_SYSCALL);
        assembler.emit_syscall();
        assembler.emit_compare_constant(RAX_REGISTER, EINTR_ERROR);
        assembler.emit_jump_if(EQUAL_CONDITION, loop_label);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(SIGN_CONDITION, failed_label);
        assembler.emit_register_operation(ADD_OPCODE, RSI_REGISTER, RAX_REGISTER);
        assembler.emit_register_operation(SUB_OPCODE, RDX_REGISTER, RAX_REGISTER);
        assembler.emit_jump(loop_label);
        assembler.place_label(done_label);
        assembler.emit_return();
        assembler.place_label(failed_label);
        assembler.emit_compare_byte_zero(IN_ERROR_FIELD);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, done_label);
        assembler.emit_compare_constant(RDI_REGISTER, 1);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, failure_label);
        assembler.emit_compare_constant(RAX_REGISTER, EPIPE_ERROR);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, other_label);
        assembler.emit_jump(success_label);
        assembler.place_label(other_label);
        assembler.emit_load_constant(RAX_REGISTER, WRITE_SYSCALL);
        assembler.emit_load_constant(RDI_REGISTER, 2);
        assembler.emit_load_address(RSI_REGISTER, message_offset);
        assembler.emit_load_constant(RDX_REGISTER, message_text.len() as i64);
        assembler.emit_syscall();
        assembler.emit_jump(failure_label);
    }

    /// flush_output(): writes the buffer (to stdout, or to the request's
    /// connection) and empties it.
    fn emit_flush_output(&mut self) {
        let routine_label = self.find_label(self.runtime_labels.flush_output);
        let output_label = self.server_labels().output_bytes;
        let assembler = &mut self.code_assembler;
        assembler.place_label(routine_label);
        assembler.emit_load_effective(RSI_REGISTER, OUTPUT_BUFFER_FIELD);
        assembler.emit_load_memory(RDX_REGISTER, BUFFER_LENGTH_FIELD);
        assembler.emit_call(output_label);
        assembler.emit_store_constant(BUFFER_LENGTH_FIELD, 0);
        assembler.emit_return();
    }

    /// write_output(rsi = bytes, rdx = length): adds them to the buffer,
    /// writing the buffer first when they don't fit, and writing them
    /// directly when they are larger than the buffer.
    fn emit_write_output(&mut self) {
        let routine_label = self.find_label(self.runtime_labels.write_output);
        let flush_label = self.find_label(self.runtime_labels.flush_output);
        let output_label = self.server_labels().output_bytes;
        let assembler = &mut self.code_assembler;
        let copy_label = assembler.create_label();
        assembler.place_label(routine_label);
        assembler.emit_load_memory(RAX_REGISTER, BUFFER_LENGTH_FIELD);
        assembler.emit_register_operation(ADD_OPCODE, RAX_REGISTER, RDX_REGISTER);
        assembler.emit_compare_constant(RAX_REGISTER, OUTPUT_BUFFER_SIZE as i32);
        assembler.emit_jump_if(BELOW_EQUAL_CONDITION, copy_label);
        assembler.emit_push(RSI_REGISTER);
        assembler.emit_push(RDX_REGISTER);
        assembler.emit_call(flush_label);
        assembler.emit_pop(RDX_REGISTER);
        assembler.emit_pop(RSI_REGISTER);
        assembler.emit_compare_constant(RDX_REGISTER, OUTPUT_BUFFER_SIZE as i32);
        assembler.emit_jump_if(BELOW_EQUAL_CONDITION, copy_label);
        assembler.emit_jump(output_label);
        assembler.place_label(copy_label);
        assembler.emit_load_effective(RDI_REGISTER, OUTPUT_BUFFER_FIELD);
        assembler.emit_add_memory(RDI_REGISTER, BUFFER_LENGTH_FIELD);
        assembler.emit_add_into_memory(BUFFER_LENGTH_FIELD, RDX_REGISTER);
        self.emit_copy_bytes();
    }

    /// Copies rdx bytes from rsi to rdi, and returns. Up to 512 bytes go
    /// in pieces that may overlap, the last one ending at the end: `rep
    /// movsb` takes about 30 cycles to start.
    fn emit_copy_bytes(&mut self) {
        let assembler = &mut self.code_assembler;
        let piece_label = assembler.create_label();
        let short_label = assembler.create_label();
        let shorter_label = assembler.create_label();
        let shortest_label = assembler.create_label();
        let done_label = assembler.create_label();
        let long_label = assembler.create_label();
        assembler.emit_compare_constant(RDX_REGISTER, 16);
        assembler.emit_jump_if(BELOW_CONDITION, short_label);
        assembler.emit_compare_constant(RDX_REGISTER, 512);
        assembler.emit_jump_if(ABOVE_CONDITION, long_label);
        assembler.emit_bytes(&[
            0x4C, 0x8D, 0x42, 0xF0, // lea r8, [rdx - 16]
            0x31, 0xC9, // xor ecx, ecx
            0x42, 0x0F, 0x10, 0x04, 0x06, // movups xmm0, [rsi + r8]
        ]);
        assembler.place_label(piece_label);
        assembler.emit_bytes(&[
            0x0F, 0x10, 0x0C, 0x0E, // movups xmm1, [rsi + rcx]
            0x0F, 0x11, 0x0C, 0x0F, // movups [rdi + rcx], xmm1
            0x48, 0x83, 0xC1, 0x10, // add rcx, 16
            0x4C, 0x39, 0xC1, // cmp rcx, r8
        ]);
        assembler.emit_jump_if(BELOW_CONDITION, piece_label);
        assembler.emit_bytes(&[0x42, 0x0F, 0x11, 0x04, 0x07]); // movups [rdi + r8], xmm0
        assembler.emit_return();
        assembler.place_label(short_label);
        assembler.emit_compare_constant(RDX_REGISTER, 8);
        assembler.emit_jump_if(BELOW_CONDITION, shorter_label);
        assembler.emit_bytes(&[
            0x48, 0x8B, 0x06, // mov rax, [rsi]
            0x48, 0x8B, 0x4C, 0x16, 0xF8, // mov rcx, [rsi + rdx - 8]
            0x48, 0x89, 0x07, // mov [rdi], rax
            0x48, 0x89, 0x4C, 0x17, 0xF8, // mov [rdi + rdx - 8], rcx
        ]);
        assembler.emit_return();
        assembler.place_label(shorter_label);
        assembler.emit_compare_constant(RDX_REGISTER, 4);
        assembler.emit_jump_if(BELOW_CONDITION, shortest_label);
        assembler.emit_bytes(&[
            0x8B, 0x06, // mov eax, [rsi]
            0x8B, 0x4C, 0x16, 0xFC, // mov ecx, [rsi + rdx - 4]
            0x89, 0x07, // mov [rdi], eax
            0x89, 0x4C, 0x17, 0xFC, // mov [rdi + rdx - 4], ecx
        ]);
        assembler.emit_return();
        assembler.place_label(shortest_label);
        assembler.emit_register_operation(TEST_OPCODE, RDX_REGISTER, RDX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, done_label);
        // The first, the middle and the last of one to three bytes.
        assembler.emit_bytes(&[
            0x0F, 0xB6, 0x06, // movzx eax, byte [rsi]
            0x0F, 0xB6, 0x4C, 0x16, 0xFF, // movzx ecx, byte [rsi + rdx - 1]
            0x88, 0x07, // mov [rdi], al
            0x49, 0x89, 0xD0, // mov r8, rdx
            0x49, 0xD1, 0xE8, // shr r8, 1
            0x42, 0x0F, 0xB6, 0x04, 0x06, // movzx eax, byte [rsi + r8]
            0x42, 0x88, 0x04, 0x07, // mov [rdi + r8], al
            0x88, 0x4C, 0x17, 0xFF, // mov [rdi + rdx - 1], cl
        ]);
        assembler.place_label(done_label);
        assembler.emit_return();
        assembler.place_label(long_label);
        assembler.emit_register_operation(MOV_OPCODE, RCX_REGISTER, RDX_REGISTER);
        assembler.emit_bytes(&[0xF3, 0xA4]); // rep movsb
        assembler.emit_return();
    }

    /// echo_number(rdi = value): writes it in decimal straight into the
    /// output buffer, two digits at a time, from the last; its length
    /// comes first, from the number's highest bit and a table of powers of
    /// ten.
    fn emit_echo_number(&mut self) {
        let routine_label = self.find_label(self.runtime_labels.echo_number);
        let flush_label = self.find_label(self.runtime_labels.flush_output);
        let power_bytes: Vec<u8> = (0..20)
            // 0 for the first, so that 0 has one digit.
            .map(|exponent_value| match exponent_value {
                0 => 0,
                _ => 10u64.pow(exponent_value),
            })
            .flat_map(u64::to_le_bytes)
            .collect();
        let power_offset = self.add_constant(&power_bytes);
        let pair_offset = self.add_constant(&crate::value_rules::DIGIT_PAIRS);
        let assembler = &mut self.code_assembler;
        let pair_label = assembler.create_label();
        let last_label = assembler.create_label();
        let single_label = assembler.create_label();
        let full_label = assembler.create_label();
        assembler.place_label(routine_label);
        // r9 = the pairs of digits, r10 = the powers of ten.
        assembler.emit_load_extended_address(1, pair_offset);
        assembler.emit_load_extended_address(2, power_offset);
        assembler.emit_bytes(&[
            0x48, 0x89, 0xF8, // mov rax, rdi
            0x49, 0x89, 0xFB, // mov r11, rdi
            0x49, 0xC1, 0xFB, 0x3F, // sar r11, 63
            0x4C, 0x31, 0xD8, // xor rax, r11
            0x4C, 0x29, 0xD8, // sub rax, r11: without its sign
            0x48, 0x89, 0xC1, // mov rcx, rax
            0x48, 0x83, 0xC9, 0x01, // or rcx, 1
            0x48, 0x0F, 0xBD, 0xC9, // bsr rcx, rcx
            0x83, 0xC1, 0x01, // add ecx, 1
            0x69, 0xC9, 0xD1, 0x04, 0x00, 0x00, // imul ecx, ecx, 1233
            0xC1, 0xE9, 0x0C, // shr ecx, 12: its bits * log10(2)
            0x49, 0x3B, 0x04, 0xCA, // cmp rax, [r10 + rcx * 8]
            0x48, 0x83, 0xD9, 0xFF, // sbb rcx, -1: one more from there on
            0x4C, 0x29, 0xD9, // sub rcx, r11: and one for the sign
        ]);
        assembler.emit_load_memory(RDX_REGISTER, BUFFER_LENGTH_FIELD);
        assembler.emit_register_operation(ADD_OPCODE, RDX_REGISTER, RCX_REGISTER);
        assembler.emit_compare_constant(RDX_REGISTER, OUTPUT_BUFFER_SIZE as i32);
        assembler.emit_jump_if(ABOVE_CONDITION, full_label);
        assembler.emit_load_effective(RSI_REGISTER, OUTPUT_BUFFER_FIELD);
        assembler.emit_add_memory(RSI_REGISTER, BUFFER_LENGTH_FIELD);
        assembler.emit_store_memory(BUFFER_LENGTH_FIELD, RDX_REGISTER);
        assembler.emit_bytes(&[
            0xC6, 0x06, b'-', // mov byte [rsi], '-': a digit's place without one
            0x48, 0x01, 0xCE, // add rsi, rcx: the end
            0x49, 0xB8, 0xC3, 0xF5, 0x28, 0x5C, 0x8F, 0xC2, 0xF5,
            0x28, // mov r8, 2^66 / 25: n / 100 is (n / 4) * r8 / 2^66
        ]);
        assembler.place_label(pair_label);
        assembler.emit_compare_constant(RAX_REGISTER, 100);
        assembler.emit_jump_if(BELOW_CONDITION, last_label);
        assembler.emit_bytes(&[
            0x48, 0x89, 0xC1, // mov rcx, rax
            0x48, 0xC1, 0xE8, 0x02, // shr rax, 2
            0x49, 0xF7, 0xE0, // mul r8
            0x48, 0xC1, 0xEA, 0x02, // shr rdx, 2: the number / 100
            0x48, 0x6B, 0xC2, 0x64, // imul rax, rdx, 100
            0x48, 0x29, 0xC1, // sub rcx, rax: its last two digits
            0x41, 0x0F, 0xB7, 0x0C, 0x49, // movzx ecx, word [r9 + rcx * 2]
            0x48, 0x83, 0xEE, 0x02, // sub rsi, 2
            0x66, 0x89, 0x0E, // mov [rsi], cx
            0x48, 0x89, 0xD0, // mov rax, rdx
        ]);
        assembler.emit_jump(pair_label);
        assembler.place_label(last_label);
        assembler.emit_compare_constant(RAX_REGISTER, 10);
        assembler.emit_jump_if(BELOW_CONDITION, single_label);
        assembler.emit_bytes(&[
            0x41, 0x0F, 0xB7, 0x0C, 0x41, // movzx ecx, word [r9 + rax * 2]
            0x66, 0x89, 0x4E, 0xFE, // mov [rsi - 2], cx
        ]);
        assembler.emit_return();
        assembler.place_label(single_label);
        assembler.emit_bytes(&[
            0x04, b'0', // add al, '0'
            0x88, 0x46, 0xFF, // mov [rsi - 1], al
        ]);
        assembler.emit_return();
        // No room: the buffer is written, and is empty then.
        assembler.place_label(full_label);
        assembler.emit_push(RDI_REGISTER);
        assembler.emit_call(flush_label);
        assembler.emit_pop(RDI_REGISTER);
        assembler.emit_jump(routine_label);
    }

    /// produce_bits(): 64 random bits in rax (wyrand, as interpreter
    /// mode's); uses rcx and rdx.
    fn emit_produce_bits(&mut self) {
        let routine_label = self.find_label(self.runtime_labels.produce_bits);
        self.code_assembler.place_label(routine_label);
        self.emit_random_bits();
        self.code_assembler.emit_return();
    }

    /// rax = 64 random bits, with rcx and rdx used on the way.
    fn emit_random_bits(&mut self) {
        let assembler = &mut self.code_assembler;
        assembler.emit_load_constant(RAX_REGISTER, 0xA076_1D64_78BD_642F_u64 as i64);
        assembler.emit_add_memory(RAX_REGISTER, RANDOM_STATE_FIELD);
        assembler.emit_store_memory(RANDOM_STATE_FIELD, RAX_REGISTER);
        assembler.emit_load_constant(RCX_REGISTER, 0xE703_7ED1_A0B4_28DB_u64 as i64);
        assembler.emit_register_operation(XOR_OPCODE, RCX_REGISTER, RAX_REGISTER);
        assembler.emit_multiply(RCX_REGISTER);
        assembler.emit_register_operation(XOR_OPCODE, RAX_REGISTER, RDX_REGISTER);
    }

    /// pick_number(rdi = min, rsi = max): rax = rand(min, max), as
    /// interpreter mode's (Lemire's method).
    fn emit_pick_number(&mut self) {
        let routine_label = self.find_label(self.runtime_labels.pick_number);
        let bits_label = self.find_label(self.runtime_labels.produce_bits);
        let again_label = self.find_label(self.runtime_labels.pick_again);
        let assembler = &mut self.code_assembler;
        let ordered_label = assembler.create_label();
        let range_label = assembler.create_label();
        let done_label = assembler.create_label();
        assembler.place_label(routine_label);
        let seeded_routine = self.number_use.find_seeded_routine();
        if self.number_use.may_give_seed {
            let unseeded_label = assembler.create_label();
            assembler.emit_compare_memory_constant(SEEDED_STATE_FIELD, 0);
            assembler.emit_jump_if(EQUAL_CONDITION, unseeded_label);
            assembler.emit_call_address(seeded_routine);
            assembler.emit_return();
            assembler.place_label(unseeded_label);
        }
        assembler.emit_register_operation(CMP_OPCODE, RDI_REGISTER, RSI_REGISTER);
        assembler.emit_jump_if(LESS_EQUAL_CONDITION, ordered_label);
        assembler.emit_register_operation(MOV_OPCODE, RAX_REGISTER, RDI_REGISTER);
        assembler.emit_register_operation(MOV_OPCODE, RDI_REGISTER, RSI_REGISTER);
        assembler.emit_register_operation(MOV_OPCODE, RSI_REGISTER, RAX_REGISTER);
        assembler.place_label(ordered_label);
        assembler.emit_store_memory(RANDOM_MINIMUM_FIELD, RDI_REGISTER);
        assembler.emit_register_operation(SUB_OPCODE, RSI_REGISTER, RDI_REGISTER);
        assembler.emit_compare_constant(RSI_REGISTER, -1);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, range_label);
        // Every 64-bit number: the bits as they are.
        assembler.emit_jump(bits_label);
        assembler.place_label(range_label);
        assembler.emit_add_small(RSI_REGISTER, 1);
        assembler.emit_store_memory(RANDOM_LIMIT_FIELD, RSI_REGISTER);
        assembler.emit_call(bits_label);
        assembler.emit_load_memory(RCX_REGISTER, RANDOM_LIMIT_FIELD);
        assembler.emit_multiply(RCX_REGISTER);
        assembler.emit_register_operation(CMP_OPCODE, RAX_REGISTER, RCX_REGISTER);
        assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, done_label);
        assembler.emit_call(again_label);
        assembler.place_label(done_label);
        assembler.emit_register_operation(MOV_OPCODE, RAX_REGISTER, RDX_REGISTER);
        assembler.emit_add_memory(RAX_REGISTER, RANDOM_MINIMUM_FIELD);
        assembler.emit_return();
    }

    /// pick_again(rax, rdx = a product's low and high half, rcx = the
    /// range): rdx = the number picked, after as many new picks as
    /// Lemire's method needs.
    fn emit_pick_again(&mut self) {
        let routine_label = self.find_label(self.runtime_labels.pick_again);
        let assembler = &mut self.code_assembler;
        let check_label = assembler.create_label();
        let done_label = assembler.create_label();
        assembler.place_label(routine_label);
        assembler.emit_store_memory(RANDOM_LIMIT_FIELD, RCX_REGISTER);
        // The threshold, (-limit) % limit; below it, pick again.
        assembler.emit_store_memory(RANDOM_HIGH_FIELD, RDX_REGISTER);
        assembler.emit_store_memory(SAVED_SECOND_FIELD, RAX_REGISTER);
        assembler.emit_register_operation(MOV_OPCODE, RAX_REGISTER, RCX_REGISTER);
        assembler.emit_negate(RAX_REGISTER);
        assembler.emit_bytes(&[0x31, 0xD2]); // xor edx, edx
        assembler.emit_divide(RCX_REGISTER);
        assembler.emit_store_memory(RANDOM_THRESHOLD_FIELD, RDX_REGISTER);
        assembler.emit_load_memory(RAX_REGISTER, SAVED_SECOND_FIELD);
        assembler.emit_load_memory(RDX_REGISTER, RANDOM_HIGH_FIELD);
        assembler.place_label(check_label);
        assembler.emit_compare_memory(RAX_REGISTER, RANDOM_THRESHOLD_FIELD);
        assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, done_label);
        self.emit_random_bits();
        let assembler = &mut self.code_assembler;
        assembler.emit_load_memory(RCX_REGISTER, RANDOM_LIMIT_FIELD);
        assembler.emit_multiply(RCX_REGISTER);
        assembler.emit_jump(check_label);
        assembler.place_label(done_label);
        assembler.emit_return();
    }

    /// Starts an error report: marks it, writes what the script printed
    /// (or, in a request, the 500 answer).
    fn emit_error_start(&mut self) {
        let error_label = self.server_labels().start_error_output;
        self.code_assembler.emit_call(error_label);
    }

    /// report_message(rsi = message, rdx = length): the output, the
    /// message on stderr, exit 255.
    fn emit_report_message(&mut self) {
        let routine_label = self.find_label(self.runtime_labels.report_message);
        let write_label = self.find_label(self.runtime_labels.write_all);
        let failure_label = self.find_label(self.runtime_labels.exit_failure);
        self.code_assembler.place_label(routine_label);
        self.code_assembler
            .emit_store_memory(SAVED_SECOND_FIELD, RSI_REGISTER);
        self.code_assembler
            .emit_store_memory(SAVED_THIRD_FIELD, RDX_REGISTER);
        self.emit_error_start();
        let assembler = &mut self.code_assembler;
        assembler.emit_load_constant(RDI_REGISTER, 2);
        assembler.emit_load_memory(RSI_REGISTER, SAVED_SECOND_FIELD);
        assembler.emit_load_memory(RDX_REGISTER, SAVED_THIRD_FIELD);
        assembler.emit_call(write_label);
        assembler.emit_jump(failure_label);
    }

    /// report_stop(rdi = message, rsi = its length, rdx = the record of
    /// the place, rcx = the frame, r8 = [`MARKED_MESSAGE`]'s flag): PHP's
    /// report after the output, then exit 255, or the end `exit` asked
    /// for, with its status (a request ends as when its script ends: PHP
    /// shows its errors); one of nphp's own limits
    /// is nphp's message on stderr, as before.
    fn emit_report_stop(&mut self) {
        let routine_label = self.find_label(self.runtime_labels.report_stop);
        let flush_label = self.find_label(self.runtime_labels.flush_output);
        let failure_label = self.find_label(self.runtime_labels.exit_failure);
        let finish_label = self.server_labels().finish_request;
        let assembler = &mut self.code_assembler;
        let own_label = assembler.create_label();
        let server_label = assembler.create_label();
        assembler.place_label(routine_label);
        assembler.emit_store_memory(SAVED_SECOND_FIELD, RDI_REGISTER);
        assembler.emit_store_memory(SAVED_THIRD_FIELD, RSI_REGISTER);
        assembler.emit_store_memory(SAVED_FOURTH_FIELD, RDX_REGISTER);
        assembler.emit_call_address(NPHP_REPORT_STOP_ADDRESS);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, own_label);
        // The functions for the end run after PHP's report, on the
        // script's stack as the calls that stopped left it (their frames
        // no longer count for the memory limit); an error that ends one
        // is reported the same way (and ends them all).
        let ended_label = assembler.create_label();
        assembler.emit_load_memory(RCX_REGISTER, STACK_TOP_FIELD);
        assembler.emit_bytes(&[0x48, 0x89, 0xCC]); // mov rsp, rcx
        assembler.emit_bytes(&[0x31, 0xED]); // xor ebp, ebp
        assembler.emit_call_address(NPHP_RUN_SHUTDOWN_CALLS_ADDRESS);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, ended_label);
        self.emit_unplaced_stop();
        let assembler = &mut self.code_assembler;
        assembler.place_label(ended_label);
        assembler.emit_compare_memory_constant(OUTPUT_MODE_FIELD, PLAIN_OUTPUT);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, server_label);
        assembler.emit_call(flush_label);
        assembler.emit_load_memory(RDI_REGISTER, EXIT_STATUS_FIELD);
        assembler.emit_load_constant(RAX_REGISTER, EXIT_GROUP_SYSCALL);
        assembler.emit_syscall();
        assembler.place_label(server_label);
        assembler.emit_jump(finish_label);
        assembler.place_label(own_label);
        self.emit_error_start();
        let assembler = &mut self.code_assembler;
        assembler.emit_load_memory(RDI_REGISTER, SAVED_SECOND_FIELD);
        assembler.emit_load_memory(RSI_REGISTER, SAVED_THIRD_FIELD);
        assembler.emit_load_memory(RDX_REGISTER, SAVED_FOURTH_FIELD);
        assembler.emit_call_address(NPHP_WRITE_OWN_STOP_ADDRESS);
        assembler.emit_jump(failure_label);
    }

    /// An error with no place (rax: the length of the message a routine of
    /// the runtime wrote), reported with no frame.
    fn emit_unplaced_stop(&mut self) {
        let stop_label = self.find_label(self.runtime_labels.report_stop);
        let assembler = &mut self.code_assembler;
        assembler.emit_register_operation(MOV_OPCODE, RSI_REGISTER, RAX_REGISTER);
        assembler.emit_load_memory(RDI_REGISTER, MESSAGE_FIELD);
        assembler.emit_bytes(&[0x31, 0xD2]); // xor edx, edx
        assembler.emit_bytes(&[0x31, 0xC9]); // xor ecx, ecx
        assembler.emit_bytes(&[0x45, 0x31, 0xC0]); // xor r8d, r8d
        assembler.emit_jump(stop_label);
    }

    /// handler_call(rdi = a function's number, rsi = the first of the
    /// values' cells, rdx = how many, rcx = the record of the place the
    /// call shows, r8 = the frame it is made from), a C function: calls
    /// the function as call_found does, for the runtime (an error
    /// handler, a function for the end); gives what call_found gives.
    /// The place is kept above the return address, which the table of
    /// call places marks ([`HANDLER_KIND`]), and the frame is the one the
    /// function's frame points to: a stack trace goes on through it. A
    /// program that calls nothing by name has nothing to call: 0.
    fn emit_handler_call(&mut self) {
        let routine_label = self.find_label(self.runtime_labels.handler_call);
        let Some(found_label) = self.call_found_label else {
            let assembler = &mut self.code_assembler;
            assembler.place_label(routine_label);
            assembler.emit_bytes(&[0x31, 0xC0]); // xor eax, eax
            assembler.emit_return();
            return;
        };
        let assembler = &mut self.code_assembler;
        assembler.place_label(routine_label);
        assembler.emit_push(RBX_REGISTER);
        assembler.emit_push(RBP_REGISTER);
        // The runtime's own values are in the window registers: the
        // script's code a function may run (a file it includes) finds its
        // slots through them.
        assembler.emit_keep_windows(false);
        // The place, for a stack trace; the routine is then called with the
        // stack as a block of the script has it
        // (`CodeAssembler::begin_body`).
        assembler.emit_push(RCX_REGISTER);
        assembler.emit_bytes(&[0x4C, 0x89, 0xC5]); // mov rbp, r8
        assembler.emit_load_constant(RBX_REGISTER, DATA_ADDRESS as i64);
        assembler.emit_load_windows(DATA_ADDRESS);
        assembler.emit_register_operation(MOV_OPCODE, RAX_REGISTER, RDI_REGISTER);
        assembler.emit_call(found_label);
        self.add_trace_entry(HANDLER_KIND, 0);
        let assembler = &mut self.code_assembler;
        assembler.emit_move_stack(8, true);
        assembler.emit_keep_windows(true);
        assembler.emit_pop(RBP_REGISTER);
        assembler.emit_pop(RBX_REGISTER);
        assembler.emit_return();
    }

    /// print_link(rdi = bytes, rsi = length), a C function: adds to the
    /// output, for the runtime's reports.
    fn emit_print_link(&mut self) {
        let routine_label = self.find_label(self.runtime_labels.print_link);
        let write_label = self.find_label(self.runtime_labels.write_output);
        let assembler = &mut self.code_assembler;
        assembler.place_label(routine_label);
        assembler.emit_push(RBX_REGISTER);
        assembler.emit_load_constant(RBX_REGISTER, DATA_ADDRESS as i64);
        assembler.emit_register_operation(MOV_OPCODE, RDX_REGISTER, RSI_REGISTER);
        assembler.emit_register_operation(MOV_OPCODE, RSI_REGISTER, RDI_REGISTER);
        assembler.emit_call(write_label);
        assembler.emit_pop(RBX_REGISTER);
        assembler.emit_return();
    }

    /// One file's code: a routine that `include` calls.
    fn emit_block(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        instruction_items: &[CodeInstruction],
        place_items: &[InstructionPlace],
        block_labels: &[CodeLabel],
    ) {
        if block_index == 0 {
            let script_label = self.find_label(self.runtime_labels.first_block);
            self.code_assembler.place_label(script_label);
        }
        self.code_assembler.place_label(block_labels[block_index]);
        if block_index == 0 {
            // The script's own file has run, for `include_once`.
            let mark_field = self.find_mark_field(0);
            let assembler = &mut self.code_assembler;
            assembler.emit_load_constant(RAX_REGISTER, 1);
            assembler.emit_store_memory(INCLUDE_COUNT_FIELD, RAX_REGISTER);
            assembler.emit_store_memory(mark_field, RAX_REGISTER);
        }
        for (slot_index, value_tag) in (0..).zip(self.fixed_tag_items.clone()) {
            if let Some(value_tag) = value_tag {
                self.code_assembler
                    .emit_store_tag(find_tag_field(self.slot_base, slot_index), value_tag);
            }
        }
        self.function_end_label = self.code_assembler.create_label();
        let mut instruction_labels: Vec<CodeLabel> = (0..=instruction_items.len())
            .map(|_| self.code_assembler.create_label())
            .collect();
        // Where loops jump back to, which look for the time limit.
        let mut loop_head_items = vec![false; instruction_items.len()];
        let whole_loops = find_whole_loops(bytecode_program, block_index);
        self.whole_range_items = whole_loops
            .iter()
            .map(|whole_loop| (whole_loop.start_index, whole_loop.end_index))
            .collect();
        // Where each head's types are looked at, for the second copy.
        let mut look_label_map: HashMap<usize, CodeLabel> = HashMap::new();
        if self.checks_time || !whole_loops.is_empty() {
            for (instruction_index, &code_instruction) in instruction_items.iter().enumerate() {
                if let Some(target_index) = find_jump_target(code_instruction)
                    && target_index as usize <= instruction_index
                {
                    loop_head_items[target_index as usize] = true;
                }
            }
        }
        let frame_index = bytecode_program.block_items[block_index].frame_index;
        let is_function = bytecode_program.frame_items[frame_index]
            .function_index
            .is_some();
        self.repeated_items = vec![is_function; instruction_items.len()];
        self.reads_shared = instruction_items
            .iter()
            .any(|code_instruction| matches!(code_instruction, CodeInstruction::ReadShared { .. }));
        for (instruction_index, &code_instruction) in instruction_items.iter().enumerate() {
            if let Some(target_index) = find_jump_target(code_instruction)
                && target_index as usize <= instruction_index
            {
                self.repeated_items[target_index as usize..=instruction_index].fill(true);
            }
        }
        for whole_loop in &whole_loops {
            for head_index in whole_loop.start_index..=whole_loop.end_index {
                if whole_loop.is_head(head_index) {
                    look_label_map.insert(head_index, self.code_assembler.create_label());
                }
            }
        }
        self.unjumped_items = vec![true; instruction_items.len() + 1];
        for &code_instruction in instruction_items {
            if let Some(target_index) = find_jump_target(code_instruction) {
                self.unjumped_items[target_index as usize] = false;
            }
        }
        // A changed copy written where it is goes on past its three.
        for copy_index in 0..instruction_items.len() {
            if find_changed_copy(instruction_items, copy_index).is_some() {
                self.unjumped_items[copy_index + 3] = false;
            }
            if find_shared_change(instruction_items, copy_index).is_some() {
                self.unjumped_items[copy_index + 4] = false;
            }
        }
        let once_read_items = find_once_read_texts(
            &bytecode_program.block_items[block_index],
            &bytecode_program.inline_site_items,
            self.frame_variable_count,
        );
        self.jump_labels = instruction_labels.clone();
        self.allows_held = true;
        self.held_value = None;
        self.held_float = None;
        self.block_index = block_index;
        self.allows_handing = true;
        // The jump an instruction before it was written with.
        let mut joined_index = None;
        self.current_block = block_index;
        for (instruction_index, (&code_instruction, &instruction_place)) in
            instruction_items.iter().zip(place_items).enumerate()
        {
            if joined_index == Some(instruction_index) {
                continue;
            }
            self.own_callee = find_own_callee(instruction_items, instruction_index);
            self.read_element_slot =
                find_read_element(instruction_items, &once_read_items, instruction_index);
            // The keys of the path just read emit nothing: the value
            // held passes them.
            if self.held_value.is_some()
                && matches!(code_instruction, CodeInstruction::PathKey { .. })
                && self.unjumped_items[instruction_index]
            {
                self.passed_labels
                    .push(instruction_labels[instruction_index]);
                continue;
            }
            let passed_labels = core::mem::take(&mut self.passed_labels);
            let is_handed = self
                .find_handed_source(bytecode_program, instruction_index)
                .is_some();
            if let Some(held_value) = self.held_value.take()
                && !is_handed
                && self.has_held_form(code_instruction, held_value, instruction_index)
            {
                self.inline_site = instruction_place.inline_site;
                self.current_line = instruction_place.instruction_line;
                self.next_label = instruction_labels[instruction_index + 1];
                self.instruction_index = Some(instruction_index);
                self.emit_held_form(
                    bytecode_program,
                    block_index,
                    code_instruction,
                    held_value,
                    (instruction_labels[instruction_index], &instruction_labels),
                );
                let next_held = self.held_value.take();
                // The ordinary form, for the slower ways of the one before.
                self.allows_held = false;
                self.allows_handing = false;
                // The usual way here has its value in rax, not in xmm0.
                self.held_float = None;
                self.writes_ordinary_form = true;
                self.code_assembler.begin_cold_code();
                for passed_label in passed_labels {
                    self.code_assembler.place_label(passed_label);
                }
                self.code_assembler
                    .place_label(instruction_labels[instruction_index]);
                if !self.unjumped_items[instruction_index]
                    && let Some(list_turns) =
                        ListTurns::find_turns(instruction_items, instruction_index)
                {
                    self.emit_list_turns(list_turns, instruction_labels[list_turns.end_index]);
                }
                if let Some(walk_turns) =
                    WalkTurns::find_turns(instruction_items, instruction_index)
                {
                    self.emit_walk_turns(walk_turns, instruction_labels[walk_turns.end_index]);
                }
                self.emit_instruction(
                    bytecode_program,
                    block_index,
                    code_instruction,
                    instruction_place,
                    &instruction_labels,
                    block_labels,
                );
                self.code_assembler
                    .emit_jump(instruction_labels[instruction_index + 1]);
                self.code_assembler.end_cold_code();
                self.allows_held = true;
                self.allows_handing = true;
                self.held_float = None;
                self.writes_ordinary_form = false;
                self.held_value = next_held;
                self.instruction_index = None;
                continue;
            }
            for passed_label in passed_labels {
                self.code_assembler.place_label(passed_label);
            }
            self.code_assembler
                .place_label(instruction_labels[instruction_index]);
            self.inline_site = instruction_place.inline_site;
            if self.checks_time && loop_head_items[instruction_index] {
                self.emit_time_check(
                    block_index,
                    instruction_items,
                    place_items,
                    instruction_index,
                );
            }
            self.code_assembler.check_body_depth();
            self.current_line = instruction_place.instruction_line;
            self.next_label = instruction_labels[instruction_index + 1];
            self.instruction_index = Some(instruction_index);
            if is_handed || self.is_unread_callee(instruction_items, instruction_index) {
                // Nothing is written, so xmm0 is as it was.
                self.held_float = self
                    .find_held_float()
                    .map(|held_slot| (held_slot, instruction_index + 1));
                continue;
            }
            if self.emit_tested_call(bytecode_program, instruction_items, &instruction_labels) {
                joined_index = Some(instruction_index + 1);
                self.instruction_index = None;
                continue;
            }
            if !self.unjumped_items[instruction_index]
                && let Some(list_turns) =
                    ListTurns::find_turns(instruction_items, instruction_index)
            {
                self.emit_list_turns(list_turns, instruction_labels[list_turns.end_index]);
            }
            if let Some(walk_turns) = WalkTurns::find_turns(instruction_items, instruction_index) {
                self.emit_walk_turns(walk_turns, instruction_labels[walk_turns.end_index]);
            }
            // Shorter ways, for what may run many times: elsewhere they only
            // take room.
            if self.repeated_items[instruction_index] {
                if let Some((text_byte, jumps_on_equal, target_index)) = find_character_jump(
                    instruction_items,
                    instruction_index,
                    &bytecode_program.constant_items,
                ) {
                    let target_label = instruction_labels[target_index as usize];
                    let after_label = instruction_labels[instruction_index + 2];
                    let (equal_label, other_label) = if jumps_on_equal {
                        (target_label, after_label)
                    } else {
                        (after_label, target_label)
                    };
                    self.emit_character_jump(
                        code_instruction,
                        text_byte,
                        (equal_label, other_label),
                    );
                }
                if once_read_items[instruction_index]
                    && self.unjumped_items[instruction_index + 1]
                    && let Some(joined_compare) = find_joined_compare(
                        instruction_items,
                        &bytecode_program.constant_items,
                        instruction_index,
                    )
                {
                    self.emit_joined_compare(
                        bytecode_program,
                        block_index,
                        joined_compare,
                        (
                            instruction_labels[joined_compare.target_index as usize],
                            instruction_labels[instruction_index + 2],
                        ),
                    );
                }
                if once_read_items[instruction_index]
                    && self.unjumped_items[instruction_index + 1]
                    && let Some(used_part) = find_used_part(
                        instruction_items,
                        &bytecode_program.constant_items,
                        instruction_index,
                    )
                {
                    let target_index = match used_part.part_use {
                        PartUse::CastInto(_) => instruction_index + 2,
                        PartUse::ComparePart(part_compare) => part_compare.target_index as usize,
                    };
                    self.emit_used_part(
                        bytecode_program,
                        block_index,
                        used_part,
                        (
                            instruction_labels[target_index],
                            instruction_labels[instruction_index + 2],
                        ),
                    );
                }
                if self.repeated_items[instruction_index]
                    && let Some(shared_change) =
                        find_shared_change(instruction_items, instruction_index)
                {
                    self.emit_shared_change(
                        shared_change,
                        instruction_labels[instruction_index + 4],
                    );
                }
                if self.unjumped_items[instruction_index + 1]
                    && self.unjumped_items.get(instruction_index + 2) == Some(&true)
                    && let Some(changed_copy) =
                        find_changed_copy(instruction_items, instruction_index)
                {
                    self.emit_changed_copy(changed_copy, instruction_labels[instruction_index + 3]);
                }
                if once_read_items[instruction_index]
                    && self.unjumped_items[instruction_index + 1]
                    && let Some(whole_cast) = find_whole_cast(
                        instruction_items,
                        &bytecode_program.constant_items,
                        instruction_index,
                    )
                {
                    self.emit_whole_cast(whole_cast, instruction_labels[instruction_index + 2]);
                }
                if once_read_items[instruction_index]
                    && self.unjumped_items[instruction_index + 1]
                    && let Some(joined_check) =
                        find_joined_check(bytecode_program, instruction_items, instruction_index)
                {
                    self.emit_joined_check(
                        bytecode_program,
                        joined_check,
                        instruction_labels[instruction_index + 2],
                    );
                }
                if once_read_items[instruction_index]
                    && self.unjumped_items[instruction_index + 1]
                    && let Some(key_read) = JoinedKeyRead::find_read(
                        bytecode_program,
                        instruction_items,
                        instruction_index,
                    )
                {
                    self.emit_joined_key_read(
                        bytecode_program,
                        &key_read,
                        instruction_labels[instruction_index + 2],
                    );
                }
                if once_read_items[instruction_index]
                    && self.unjumped_items[instruction_index + 1]
                    && let Some(key_write) = JoinedKeyWrite::find_write(
                        bytecode_program,
                        instruction_items,
                        instruction_index,
                    )
                {
                    self.emit_joined_key_write(
                        bytecode_program,
                        &key_write,
                        instruction_labels[instruction_index + 2],
                    );
                }
                if self.unjumped_items[instruction_index + 1]
                    && self.unjumped_items.get(instruction_index + 2) == Some(&true)
                    && let Some(joined_items) = JoinedItems::find_items(
                        instruction_items,
                        &once_read_items,
                        instruction_index,
                    )
                {
                    self.emit_joined_items(
                        block_index,
                        joined_items,
                        place_items[instruction_index + 2].instruction_line,
                        instruction_labels[instruction_index + 3],
                    );
                }
                if once_read_items[instruction_index]
                    && self.unjumped_items[instruction_index + 1]
                    && let Some(joined_find) =
                        find_joined_find(bytecode_program, instruction_items, instruction_index)
                {
                    self.emit_joined_find(
                        bytecode_program,
                        (block_index, instruction_index + 1),
                        joined_find,
                        instruction_labels[instruction_index + 2],
                    );
                }
                if let Some(place_compare) = find_place_compare(
                    instruction_items,
                    self.frame_variable_count,
                    instruction_index,
                ) && self.unjumped_items[instruction_index + 1]
                {
                    let target_label = instruction_labels[place_compare.target_index as usize];
                    self.emit_place_compare(
                        place_compare,
                        (target_label, instruction_labels[instruction_index + 2]),
                    );
                }
                if let Some(constant_read) = find_named_constant_read(
                    bytecode_program,
                    instruction_items,
                    self.frame_variable_count,
                    instruction_index,
                ) && self.unjumped_items[instruction_index + 1]
                    && self.unjumped_items[instruction_index + 2]
                {
                    self.emit_named_constant_read(
                        block_index,
                        constant_read,
                        instruction_labels[instruction_index + 3],
                    );
                }
                if let Some(quick_extract) = find_quick_extract(
                    bytecode_program,
                    instruction_items,
                    instruction_index,
                    self.frame_variable_count,
                ) {
                    let after_label = instruction_labels[quick_extract.after_index];
                    self.emit_quick_extract(
                        bytecode_program,
                        block_index,
                        quick_extract,
                        after_label,
                    );
                } else if let Some((target_slot, frame_index, after_index)) = find_variable_count(
                    instruction_items,
                    instruction_index,
                    self.frame_variable_count,
                ) {
                    self.emit_variable_count(
                        bytecode_program,
                        (target_slot, frame_index),
                        instruction_labels[after_index],
                    );
                }
                if let Some(joined_addition) = find_joined_addition(
                    bytecode_program,
                    instruction_items,
                    instruction_index,
                    self.frame_variable_count,
                ) {
                    let after_label = instruction_labels[joined_addition.after_index];
                    self.emit_joined_addition(
                        bytecode_program,
                        block_index,
                        joined_addition,
                        after_label,
                    );
                } else if let Some(joined_read) =
                    find_joined_read(bytecode_program, instruction_items, instruction_index)
                    && joined_read.join_slot >= self.frame_variable_count
                {
                    self.emit_joined_read(
                        bytecode_program,
                        block_index,
                        joined_read,
                        instruction_labels[instruction_index + 2],
                    );
                }
            }
            // A jump back goes to the look, which leads to the second copy
            // or to the head itself.
            let look_item = find_jump_target(code_instruction)
                .map(|target_index| target_index as usize)
                .filter(|&target_index| target_index <= instruction_index)
                .and_then(|target_index| Some((target_index, *look_label_map.get(&target_index)?)));
            let head_label = look_item.map(|(head_index, look_label)| {
                core::mem::replace(&mut instruction_labels[head_index], look_label)
            });
            self.emit_instruction(
                bytecode_program,
                block_index,
                code_instruction,
                instruction_place,
                &instruction_labels,
                block_labels,
            );
            if let (Some((head_index, _)), Some(head_label)) = (look_item, head_label) {
                instruction_labels[head_index] = head_label;
            }
            self.instruction_index = None;
        }
        self.allows_held = false;
        self.allows_handing = false;
        self.held_value = None;
        self.held_float = None;
        let past_label = instruction_labels[instruction_items.len()];
        if bytecode_program.block_items[block_index]
            .body_function
            .is_some()
        {
            let frame_index = bytecode_program.block_items[block_index].frame_index;
            // Its end gives `null`; a `return` has given its value. After a
            // `return` at the end, only a jump gets there: out of the way,
            // so that `return` goes straight on to what ends the function.
            let ends_returning = matches!(
                instruction_items.last(),
                Some(CodeInstruction::ReturnValue { .. })
            );
            let function_end_label = self.function_end_label;
            let assembler = &mut self.code_assembler;
            if ends_returning {
                assembler.begin_cold_code();
            }
            assembler.place_label(past_label);
            assembler.emit_store_tag(RETURN_CELL_FIELD + CELL_TAG_OFFSET, NULL_TAG);
            if ends_returning {
                assembler.emit_jump(function_end_label);
                assembler.end_cold_code();
            }
            self.code_assembler.place_label(self.function_end_label);
            self.emit_function_end(&bytecode_program.frame_items[frame_index]);
        } else {
            // A file's `return` ends its block.
            self.code_assembler.place_label(past_label);
            self.code_assembler.place_label(self.function_end_label);
        }
        self.code_assembler.emit_return();
        for whole_loop in &whole_loops {
            self.emit_whole_loop(
                bytecode_program,
                block_index,
                whole_loop,
                &instruction_labels,
                &look_label_map,
                block_labels,
            );
        }
    }

    /// A loop's second copy, for the case where its variables hold whole
    /// numbers ([`crate::whole_loops`]), and the looks at their types that
    /// lead to it. `ordinary_labels` are the block's own instructions.
    fn emit_whole_loop(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        whole_loop: &WholeLoop,
        ordinary_labels: &[CodeLabel],
        look_label_map: &HashMap<usize, CodeLabel>,
        block_labels: &[CodeLabel],
    ) {
        let code_block = &bytecode_program.block_items[block_index];
        let instruction_items = &code_block.instruction_items;
        let loop_range = whole_loop.start_index..=whole_loop.end_index;
        // A jump out of the loop goes to the ordinary code.
        let mut copy_labels = ordinary_labels.to_vec();
        for instruction_index in loop_range.clone() {
            copy_labels[instruction_index] = self.code_assembler.create_label();
        }
        let mut reached_items = vec![false; instruction_items.len() + 1];
        for instruction_index in loop_range.clone() {
            if let Some(target_index) = find_jump_target(instruction_items[instruction_index]) {
                reached_items[target_index as usize] = true;
            }
        }
        let once_read_items = find_once_read_texts(
            &bytecode_program.block_items[block_index],
            &bytecode_program.inline_site_items,
            self.frame_variable_count,
        );
        // A float the next instruction takes from xmm0 is never whole, so
        // that instruction has no form that goes to the ordinary code.
        self.held_float = None;
        self.allows_handing = true;
        let mut joined_index = None;
        self.jump_labels = copy_labels.clone();
        for instruction_index in loop_range.clone() {
            if joined_index == Some(instruction_index) {
                continue;
            }
            let copy_label = copy_labels[instruction_index];
            self.code_assembler.place_label(copy_label);
            let Some(whole_slots) = whole_loop.find_whole_slots(instruction_index) else {
                assert_eq!(self.unstored_float, None, "nothing else takes the float");
                self.code_assembler
                    .emit_jump(ordinary_labels[instruction_index]);
                continue;
            };
            let code_instruction = instruction_items[instruction_index];
            let instruction_place = code_block.place_items[instruction_index];
            if reached_items[instruction_index] {
                self.held_slot = None;
            }
            self.inline_site = instruction_place.inline_site;
            if self.checks_time && whole_loop.is_head(instruction_index) {
                self.emit_time_check(
                    block_index,
                    instruction_items,
                    &code_block.place_items,
                    instruction_index,
                );
            }
            self.code_assembler.check_body_depth();
            self.current_line = instruction_place.instruction_line;
            self.next_label = copy_labels[instruction_index + 1];
            self.instruction_index = Some(instruction_index);
            let is_handed = self
                .find_handed_source(bytecode_program, instruction_index)
                .is_some();
            if is_handed || self.is_unread_callee(instruction_items, instruction_index) {
                self.held_float = self
                    .find_held_float()
                    .map(|held_slot| (held_slot, instruction_index + 1));
                self.instruction_index = None;
                continue;
            }
            self.own_callee = find_own_callee(instruction_items, instruction_index);
            self.read_element_slot =
                find_read_element(instruction_items, &once_read_items, instruction_index);
            if self.emit_tested_call(bytecode_program, instruction_items, &copy_labels) {
                self.held_slot = None;
                joined_index = Some(instruction_index + 1);
                self.instruction_index = None;
                continue;
            }
            // Before the whole form: the number of `constant` or `defined`,
            // written into its call's slot, has one.
            if let Some(constant_read) = find_named_constant_read(
                bytecode_program,
                instruction_items,
                self.frame_variable_count,
                instruction_index,
            ) && self.unjumped_items[instruction_index + 1]
                && self.unjumped_items[instruction_index + 2]
            {
                self.held_slot = None;
                self.emit_named_constant_read(
                    block_index,
                    constant_read,
                    copy_labels[instruction_index + 3],
                );
            }
            if reached_items[instruction_index]
                && let Some(list_turns) =
                    ListTurns::find_turns(instruction_items, instruction_index)
            {
                self.emit_list_turns(list_turns, copy_labels[list_turns.end_index]);
            }
            if reached_items[instruction_index]
                && let Some(walk_turns) =
                    WalkTurns::find_turns(instruction_items, instruction_index)
            {
                self.emit_walk_turns(walk_turns, copy_labels[walk_turns.end_index]);
            }
            if has_whole_form(code_instruction, whole_slots) {
                self.whole_slots = whole_slots.clone();
                self.emit_whole_form(
                    code_instruction,
                    ordinary_labels[instruction_index],
                    &copy_labels,
                );
                self.whole_slots = SlotSet::default();
            } else {
                self.held_slot = None;
                if let Some((text_byte, jumps_on_equal, target_index)) = find_character_jump(
                    instruction_items,
                    instruction_index,
                    &bytecode_program.constant_items,
                ) {
                    let target_label = copy_labels[target_index as usize];
                    let after_label = copy_labels[instruction_index + 2];
                    self.emit_character_jump(
                        code_instruction,
                        text_byte,
                        if jumps_on_equal {
                            (target_label, after_label)
                        } else {
                            (after_label, target_label)
                        },
                    );
                }
                if once_read_items[instruction_index]
                    && self.unjumped_items[instruction_index + 1]
                    && let Some(joined_compare) = find_joined_compare(
                        instruction_items,
                        &bytecode_program.constant_items,
                        instruction_index,
                    )
                {
                    self.emit_joined_compare(
                        bytecode_program,
                        block_index,
                        joined_compare,
                        (
                            copy_labels[joined_compare.target_index as usize],
                            copy_labels[instruction_index + 2],
                        ),
                    );
                }
                if once_read_items[instruction_index]
                    && self.unjumped_items[instruction_index + 1]
                    && let Some(used_part) = find_used_part(
                        instruction_items,
                        &bytecode_program.constant_items,
                        instruction_index,
                    )
                {
                    let target_index = match used_part.part_use {
                        PartUse::CastInto(_) => instruction_index + 2,
                        PartUse::ComparePart(part_compare) => part_compare.target_index as usize,
                    };
                    self.emit_used_part(
                        bytecode_program,
                        block_index,
                        used_part,
                        (
                            copy_labels[target_index],
                            copy_labels[instruction_index + 2],
                        ),
                    );
                }
                if self.unjumped_items[instruction_index + 1]
                    && self.unjumped_items.get(instruction_index + 2) == Some(&true)
                    && let Some(&after_label) = copy_labels.get(instruction_index + 3)
                    && let Some(changed_copy) =
                        find_changed_copy(instruction_items, instruction_index)
                {
                    self.emit_changed_copy(changed_copy, after_label);
                }
                if once_read_items[instruction_index]
                    && self.unjumped_items[instruction_index + 1]
                    && let Some(whole_cast) = find_whole_cast(
                        instruction_items,
                        &bytecode_program.constant_items,
                        instruction_index,
                    )
                {
                    self.emit_whole_cast(whole_cast, copy_labels[instruction_index + 2]);
                }
                if once_read_items[instruction_index]
                    && self.unjumped_items[instruction_index + 1]
                    && let Some(joined_check) =
                        find_joined_check(bytecode_program, instruction_items, instruction_index)
                {
                    self.emit_joined_check(
                        bytecode_program,
                        joined_check,
                        copy_labels[instruction_index + 2],
                    );
                }
                if once_read_items[instruction_index]
                    && self.unjumped_items[instruction_index + 1]
                    && let Some(key_read) = JoinedKeyRead::find_read(
                        bytecode_program,
                        instruction_items,
                        instruction_index,
                    )
                {
                    self.emit_joined_key_read(
                        bytecode_program,
                        &key_read,
                        copy_labels[instruction_index + 2],
                    );
                }
                if once_read_items[instruction_index]
                    && self.unjumped_items[instruction_index + 1]
                    && let Some(key_write) = JoinedKeyWrite::find_write(
                        bytecode_program,
                        instruction_items,
                        instruction_index,
                    )
                {
                    self.emit_joined_key_write(
                        bytecode_program,
                        &key_write,
                        copy_labels[instruction_index + 2],
                    );
                }
                if self.unjumped_items[instruction_index + 1]
                    && self.unjumped_items.get(instruction_index + 2) == Some(&true)
                    && let Some(joined_items) = JoinedItems::find_items(
                        instruction_items,
                        &once_read_items,
                        instruction_index,
                    )
                {
                    self.emit_joined_items(
                        block_index,
                        joined_items,
                        code_block.place_items[instruction_index + 2].instruction_line,
                        copy_labels[instruction_index + 3],
                    );
                }
                if let Some(place_compare) = find_place_compare(
                    instruction_items,
                    self.frame_variable_count,
                    instruction_index,
                ) && self.unjumped_items[instruction_index + 1]
                {
                    let target_label = copy_labels[place_compare.target_index as usize];
                    self.emit_place_compare(
                        place_compare,
                        (target_label, copy_labels[instruction_index + 2]),
                    );
                }
                self.emit_instruction(
                    bytecode_program,
                    block_index,
                    code_instruction,
                    instruction_place,
                    &copy_labels,
                    block_labels,
                );
            }
            self.instruction_index = None;
        }
        assert_eq!(self.unstored_float, None, "nothing else takes the float");
        self.allows_handing = false;
        self.held_float = None;
        self.held_slot = None;
        self.code_assembler
            .emit_jump(ordinary_labels[whole_loop.end_index + 1]);
        for head_index in loop_range {
            if !whole_loop.is_head(head_index) {
                continue;
            }
            self.code_assembler.place_label(look_label_map[&head_index]);
            for slot_index in whole_loop.find_head_slots(head_index) {
                self.emit_integer_check(
                    ValueOperand::SlotValue(slot_index),
                    ordinary_labels[head_index],
                );
            }
            self.code_assembler.emit_jump(copy_labels[head_index]);
        }
    }

    /// An instruction whose values are whole numbers, as
    /// [`has_whole_form`] says; it goes to `ordinary_label`, where it is
    /// written for every type, before it changes anything, when what it
    /// gives is something else.
    fn emit_whole_form(
        &mut self,
        code_instruction: CodeInstruction,
        ordinary_label: CodeLabel,
        copy_labels: &[CodeLabel],
    ) {
        match code_instruction {
            CodeInstruction::ArithmeticValue {
                arithmetic_operator,
                target_slot,
                left_operand,
                right_operand,
            } => {
                let is_turned = matches!(
                    arithmetic_operator,
                    ArithmeticOperator::AddOperator | ArithmeticOperator::MultiplyOperator
                ) && self
                    .held_slot
                    .is_some_and(|held_slot| right_operand == ValueOperand::SlotValue(held_slot));
                let (first_operand, second_operand) = if is_turned {
                    (right_operand, left_operand)
                } else {
                    (left_operand, right_operand)
                };
                let memory_opcode = match arithmetic_operator {
                    ArithmeticOperator::AddOperator => Some(0x03),
                    ArithmeticOperator::SubtractOperator => Some(0x2B),
                    _ => None,
                };
                match (memory_opcode, second_operand) {
                    (Some(memory_opcode), ValueOperand::SlotValue(second_slot)) => {
                        self.emit_load_held(first_operand);
                        let second_field = find_cell_field(self.slot_base, second_slot);
                        let assembler = &mut self.code_assembler;
                        assembler.emit_operate_memory(memory_opcode, RAX_REGISTER, second_field);
                        assembler.emit_jump_if(OVERFLOW_CONDITION, ordinary_label);
                        self.emit_store_slot(target_slot, RAX_REGISTER);
                        self.held_slot = Some(target_slot);
                    }
                    (Some(_), ValueOperand::ConstantValue(second_number))
                        if let Ok(small_number) =
                            i8::try_from(if memory_opcode == Some(0x03) {
                                second_number
                            } else {
                                second_number.wrapping_neg()
                            }) =>
                    {
                        self.emit_load_held(first_operand);
                        let assembler = &mut self.code_assembler;
                        assembler.emit_add_small(RAX_REGISTER, small_number);
                        assembler.emit_jump_if(OVERFLOW_CONDITION, ordinary_label);
                        self.emit_store_slot(target_slot, RAX_REGISTER);
                        self.held_slot = Some(target_slot);
                    }
                    _ => {
                        self.held_slot = None;
                        let done_label = self.code_assembler.create_label();
                        self.emit_integer_arithmetic(
                            arithmetic_operator,
                            (target_slot, left_operand, right_operand),
                            (ordinary_label, done_label),
                        );
                        self.code_assembler.place_label(done_label);
                    }
                }
            }
            CodeInstruction::StepSlot {
                variable_slot,
                step_direction,
            }
            | CodeInstruction::StepInto {
                variable_slot,
                step_direction,
                ..
            } => {
                self.emit_load_held(ValueOperand::SlotValue(variable_slot));
                let variable_field = find_cell_field(self.slot_base, variable_slot);
                let assembler = &mut self.code_assembler;
                let is_value_used = matches!(code_instruction, CodeInstruction::StepInto { .. });
                let stepped_register = if is_value_used {
                    assembler.emit_register_operation(MOV_OPCODE, RCX_REGISTER, RAX_REGISTER);
                    RCX_REGISTER
                } else {
                    RAX_REGISTER
                };
                assembler.emit_add_small(
                    stepped_register,
                    match step_direction {
                        StepDirection::StepUp => 1,
                        StepDirection::StepDown => -1,
                    },
                );
                assembler.emit_jump_if(OVERFLOW_CONDITION, ordinary_label);
                assembler.emit_store_memory(variable_field, stepped_register);
                self.held_slot = Some(variable_slot);
                if let CodeInstruction::StepInto { target_slot, .. } = code_instruction {
                    self.emit_store_slot(target_slot, RAX_REGISTER);
                    self.held_slot = Some(target_slot);
                }
            }
            CodeInstruction::CopyValue {
                target_slot,
                source_operand,
            } => {
                self.emit_load_held(source_operand);
                self.emit_store_slot(target_slot, RAX_REGISTER);
                self.held_slot = Some(target_slot);
            }
            CodeInstruction::EchoValue {
                echo_operand: ValueOperand::SlotValue(slot_index),
            } => {
                self.held_slot = None;
                let echo_label = self.find_label(self.runtime_labels.echo_number);
                let assembler = &mut self.code_assembler;
                assembler
                    .emit_load_memory(RDI_REGISTER, find_cell_field(self.slot_base, slot_index));
                assembler.emit_call(echo_label);
            }
            CodeInstruction::RandomInto {
                target_slot,
                minimum_operand: ValueOperand::ConstantValue(minimum_value),
                maximum_operand: ValueOperand::ConstantValue(maximum_value),
            } => {
                self.emit_random_number(minimum_value, maximum_value);
                self.emit_store_slot(target_slot, RAX_REGISTER);
                self.held_slot = Some(target_slot);
            }
            CodeInstruction::JumpIfLess {
                left_operand,
                right_operand,
                target_index,
            } => self.emit_whole_jump(
                (ComparisonOperator::IsLess, left_operand, right_operand),
                (true, copy_labels[target_index as usize]),
            ),
            CodeInstruction::JumpIfCompare {
                comparison_operator,
                jump_when,
                left_operand,
                right_operand,
                target_index,
            } => self.emit_whole_jump(
                (comparison_operator, left_operand, right_operand),
                (jump_when, copy_labels[target_index as usize]),
            ),
            _ => unreachable!("has no form for whole numbers"),
        }
    }

    /// Compares two whole numbers and jumps when the comparison is
    /// `jump_when`.
    fn emit_whole_jump(
        &mut self,
        (comparison_operator, left_operand, right_operand): (
            ComparisonOperator,
            ValueOperand,
            ValueOperand,
        ),
        (jump_when, target_label): (bool, CodeLabel),
    ) {
        match (left_operand, right_operand) {
            (ValueOperand::SlotValue(left_slot), ValueOperand::ConstantValue(right_number))
                if let Ok(right_number) = i32::try_from(right_number) =>
            {
                if self.held_slot == Some(left_slot) {
                    self.code_assembler
                        .emit_compare_constant(RAX_REGISTER, right_number);
                } else {
                    self.code_assembler.emit_compare_memory_constant(
                        find_cell_field(self.slot_base, left_slot),
                        right_number,
                    );
                }
            }
            (_, ValueOperand::SlotValue(right_slot)) => {
                self.emit_load_held(left_operand);
                self.code_assembler
                    .emit_compare_memory(RAX_REGISTER, find_cell_field(self.slot_base, right_slot));
            }
            _ => {
                self.emit_load_held(left_operand);
                self.emit_load_integer(RCX_REGISTER, right_operand);
                self.code_assembler
                    .emit_register_operation(CMP_OPCODE, RAX_REGISTER, RCX_REGISTER);
            }
        }
        // A condition code with its lowest bit flipped is its opposite.
        let condition_code = find_condition_code(comparison_operator);
        self.code_assembler.emit_jump_if(
            if jump_when {
                condition_code
            } else {
                condition_code ^ 1
            },
            target_label,
        );
    }

    /// rax = an operand that holds a whole number, when it doesn't have it
    /// already.
    fn emit_load_held(&mut self, value_operand: ValueOperand) {
        match value_operand {
            ValueOperand::SlotValue(slot_index) if self.held_slot == Some(slot_index) => {}
            _ => {
                self.emit_load_integer(RAX_REGISTER, value_operand);
                self.held_slot = match value_operand {
                    ValueOperand::SlotValue(slot_index) => Some(slot_index),
                    _ => None,
                };
            }
        }
    }

    /// rax = `rand(min, max)` for two numbers the script writes: its range
    /// is known, and in code that may repeat the number is made here. Only
    /// a pick that must be made again, once in 2^64 divided by the range,
    /// calls the routine.
    fn emit_random_number(&mut self, minimum_value: i64, maximum_value: i64) {
        let (low_value, high_value) = if minimum_value <= maximum_value {
            (minimum_value, maximum_value)
        } else {
            (maximum_value, minimum_value)
        };
        if !self.is_repeated() {
            // Where it runs once, a call is a third of the code.
            let pick_label = self.find_label(self.runtime_labels.pick_number);
            let assembler = &mut self.code_assembler;
            assembler.emit_load_constant(RDI_REGISTER, low_value);
            assembler.emit_load_constant(RSI_REGISTER, high_value);
            assembler.emit_call(pick_label);
            return;
        }
        let range_size = crate::random_source::measure_range(low_value, high_value);
        if self.number_use.may_give_seed {
            // The seed's next number, when the script gave a seed.
            let seeded_routine = self.number_use.find_seeded_routine();
            let assembler = &mut self.code_assembler;
            let seeded_label = assembler.create_label();
            let done_label = assembler.create_label();
            assembler.emit_compare_memory_constant(SEEDED_STATE_FIELD, 0);
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, seeded_label);
            self.emit_unseeded_number(low_value, range_size);
            let assembler = &mut self.code_assembler;
            assembler.place_label(done_label);
            assembler.begin_cold_code();
            assembler.place_label(seeded_label);
            let routine_label = assembler.create_label();
            if let Ok(range_size @ 1..) = u32::try_from(range_size) {
                self.emit_seeded_number(low_value, range_size, routine_label);
                self.code_assembler.emit_jump(done_label);
            }
            let assembler = &mut self.code_assembler;
            assembler.place_label(routine_label);
            assembler.emit_load_constant(RDI_REGISTER, low_value);
            assembler.emit_load_constant(RSI_REGISTER, high_value);
            assembler.emit_call_address(seeded_routine);
            assembler.emit_jump(done_label);
            assembler.end_cold_code();
            return;
        }
        self.emit_unseeded_number(low_value, range_size);
    }

    /// rax = the seed's next number from `low_value` on, among
    /// `range_size` values, as [`crate::seeded_source::pick_within`] picks
    /// it. Goes to `routine_label`, with nothing taken, when no number is
    /// ready, and for one of the last `range_size` words, which may be
    /// picked again.
    fn emit_seeded_number(&mut self, low_value: i64, range_size: u32, routine_label: CodeLabel) {
        let words_offset = TEXT_HEADER_SIZE as u32 + READY_WORDS_OFFSET;
        let index_offset = TEXT_HEADER_SIZE as u32 + NEXT_INDEX_OFFSET;
        let assembler = &mut self.code_assembler;
        assembler.emit_load_memory(RCX_REGISTER, SEEDED_STATE_FIELD);
        assembler.emit_bytes(&[0x8B, 0x91]); // mov edx, [rcx + disp32]
        assembler.emit_bytes(&index_offset.to_le_bytes());
        assembler.emit_bytes(&[0x81, 0xFA]); // cmp edx, imm32
        assembler.emit_bytes(&READY_WORD_COUNT.to_le_bytes());
        assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, routine_label);
        assembler.emit_bytes(&[0x8B, 0x84, 0x91]); // mov eax, [rcx + rdx * 4 + disp32]
        assembler.emit_bytes(&words_offset.to_le_bytes());
        if !range_size.is_power_of_two() {
            assembler.emit_bytes(&[0x3D]); // cmp eax, imm32
            assembler.emit_bytes(&(u32::MAX - range_size).to_le_bytes());
            assembler.emit_jump_if(ABOVE_CONDITION, routine_label);
        }
        assembler.emit_bytes(&[0xFF, 0x81]); // inc dword [rcx + disp32]
        assembler.emit_bytes(&index_offset.to_le_bytes());
        if range_size.is_power_of_two() {
            assembler.emit_bytes(&[0x25]); // and eax, imm32
            assembler.emit_bytes(&(range_size - 1).to_le_bytes());
        } else {
            // The remainder of a division by a number known now, by two
            // multiplications: exact for 32 bits (Lemire, Kaser and Kurz,
            // "Faster remainder by direct computation", 2019).
            let inverse_value = u64::MAX / u64::from(range_size) + 1;
            assembler.emit_load_constant(RCX_REGISTER, inverse_value as i64);
            assembler.emit_bytes(&[0x48, 0x0F, 0xAF, 0xC1]); // imul rax, rcx
            assembler.emit_load_constant(RCX_REGISTER, i64::from(range_size));
            assembler.emit_multiply(RCX_REGISTER);
            assembler.emit_register_operation(MOV_OPCODE, RAX_REGISTER, RDX_REGISTER);
        }
        self.emit_add_low_value(low_value);
    }

    /// rax += the lowest number of a range.
    fn emit_add_low_value(&mut self, low_value: i64) {
        let assembler = &mut self.code_assembler;
        match i8::try_from(low_value) {
            Ok(0) => {}
            Ok(small_value) => assembler.emit_add_small(RAX_REGISTER, small_value),
            Err(_) => {
                assembler.emit_load_constant(RCX_REGISTER, low_value);
                assembler.emit_register_operation(ADD_OPCODE, RAX_REGISTER, RCX_REGISTER);
            }
        }
    }

    /// rax = a number from `low_value` on, among `range_size` values
    /// ([`crate::random_source::measure_range`]), of the numbers with no
    /// seed.
    fn emit_unseeded_number(&mut self, low_value: i64, range_size: u64) {
        if range_size == 0 {
            let bits_label = self.find_label(self.runtime_labels.produce_bits);
            self.code_assembler.emit_call(bits_label);
            return;
        }
        let again_label = self.code_assembler.create_label();
        let picked_label = self.code_assembler.create_label();
        self.emit_random_bits();
        let repick_label = self.find_label(self.runtime_labels.pick_again);
        let assembler = &mut self.code_assembler;
        assembler.emit_load_constant(RCX_REGISTER, range_size as i64);
        assembler.emit_multiply(RCX_REGISTER);
        assembler.emit_register_operation(CMP_OPCODE, RAX_REGISTER, RCX_REGISTER);
        assembler.emit_jump_if(BELOW_CONDITION, again_label);
        assembler.place_label(picked_label);
        assembler.emit_register_operation(MOV_OPCODE, RAX_REGISTER, RDX_REGISTER);
        self.emit_add_low_value(low_value);
        let assembler = &mut self.code_assembler;
        assembler.begin_cold_code();
        assembler.place_label(again_label);
        assembler.emit_call(repick_label);
        assembler.emit_jump(picked_label);
        assembler.end_cold_code();
    }

    /// The head of a loop, at `head_index`: one look at whether the
    /// script passed its time limit (epic 16, story 6). The timer's
    /// signal sets the stack limit above any stack, so the look is the
    /// one a call makes, `cmp rsp, [limit]`, which the processor joins
    /// with its jump: a byte compared with 0 can't be. PHP names the
    /// line of the loop's first step: where the head tests the loop's
    /// condition, or has no line of its own, the line of the next step
    /// that has one.
    fn emit_time_check(
        &mut self,
        block_index: usize,
        instruction_items: &[CodeInstruction],
        place_items: &[InstructionPlace],
        head_index: usize,
    ) {
        let stop_line = (head_index..instruction_items.len())
            .find(|&step_index| {
                !matches!(
                    instruction_items[step_index],
                    CodeInstruction::JumpIfCompare { .. }
                        | CodeInstruction::JumpIfValue { .. }
                        | CodeInstruction::JumpIfLess { .. }
                ) && place_items[step_index].find_step_line() != 0
            })
            .map_or(0, |step_index| place_items[step_index].find_step_line());
        let place_offset = self.add_place_record(block_index, stop_line);
        let return_label = self.code_assembler.create_label();
        let stop_label = self.add_error_stub(StubKind::TimeStop {
            place_offset,
            return_label,
        });
        self.code_assembler
            .emit_compare_memory(RSP_REGISTER, STACK_LIMIT_FIELD);
        self.code_assembler
            .emit_jump_if(BELOW_CONDITION, stop_label);
        self.code_assembler.place_label(return_label);
    }

    /// An instruction. A variable it reads that has no value gives PHP's
    /// warning, out of the way, where the instruction is written again
    /// with `null` in its place; then the code goes on after it.
    fn emit_instruction(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        code_instruction: CodeInstruction,
        instruction_place: InstructionPlace,
        instruction_labels: &[CodeLabel],
        block_labels: &[CodeLabel],
    ) {
        self.runs_own_function = false;
        let operand_items = match code_instruction {
            // The runtime reads these in PHP's order
            // ([`Self::emit_offset_names`], [`Self::add_parts_record`]).
            CodeInstruction::WriteOffset { .. }
            | CodeInstruction::ReadPath { .. }
            | CodeInstruction::ChangePath { .. }
            | CodeInstruction::PathKey { .. }
            // A temporary value.
            | CodeInstruction::MoveValue { .. }
            | CodeInstruction::JoinParts { .. }
            // One with no value is `null` there, of which PHP says nothing.
            | CodeInstruction::UsePointer {
                pointer_use:
                    PointerUse::MoveNext
                    | PointerUse::MovePrevious
                    | PointerUse::MoveFirst
                    | PointerUse::MoveLast,
                ..
            }
            // It warned before, where its value was compared.
            | CodeInstruction::StopUnmatched { .. } => [None; JOINED_PART_COUNT],
            _ => list_operands(code_instruction),
        };
        let checked_items: Vec<(usize, u32)> = operand_items
            .into_iter()
            .enumerate()
            .filter_map(|(operand_index, value_operand)| match value_operand {
                Some(ValueOperand::SlotValue(slot_index))
                    if slot_index < self.frame_variable_count
                        && !self.is_surely_set(slot_index) =>
                {
                    Some((operand_index, slot_index))
                }
                _ => None,
            })
            .collect();
        let replay_labels: Vec<CodeLabel> = checked_items
            .iter()
            .map(|_| self.code_assembler.create_label())
            .collect();
        for (&(_, slot_index), &replay_label) in checked_items.iter().zip(&replay_labels) {
            const _: () = assert!(UNSET_TAG == 0);
            self.code_assembler
                .emit_compare_byte_zero(find_tag_field(self.slot_base, slot_index));
            self.code_assembler
                .emit_jump_if(EQUAL_CONDITION, replay_label);
        }
        // Code follows the instruction here: nothing is held past it.
        let saved_allows = self.allows_held;
        let saved_handing = self.allows_handing;
        if !checked_items.is_empty() {
            self.allows_held = false;
            self.allows_handing = false;
        }
        let saved_slots = self.checked_slots;
        self.checked_slots = [
            checked_items.first().map(|&(_, slot_index)| slot_index),
            checked_items.get(1).map(|&(_, slot_index)| slot_index),
        ];
        self.emit_instruction_body(
            bytecode_program,
            block_index,
            code_instruction,
            instruction_place,
            instruction_labels,
            block_labels,
        );
        self.checked_slots = saved_slots;
        if checked_items.is_empty() {
            return;
        }
        self.held_value = None;
        self.held_float = None;
        let next_label = self.next_label;
        self.code_assembler.emit_jump(next_label);
        self.code_assembler.begin_cold_code();
        let null_operand = ValueOperand::ConstantItem(bytecode_program.constant_items.len() as u32);
        for (&(operand_index, slot_index), &replay_label) in
            checked_items.iter().zip(&replay_labels)
        {
            self.code_assembler.place_label(replay_label);
            let return_label = self.code_assembler.create_label();
            let warning_label = self.add_warning_stub(
                block_index,
                slot_index,
                instruction_place
                    .operand_lines
                    .get(operand_index)
                    .copied()
                    .unwrap_or(instruction_place.instruction_line),
                return_label,
            );
            self.code_assembler.emit_jump(warning_label);
            self.code_assembler.place_label(return_label);
            self.emit_instruction(
                bytecode_program,
                block_index,
                replace_operand(code_instruction, operand_index, null_operand),
                instruction_place,
                instruction_labels,
                block_labels,
            );
            self.code_assembler.emit_jump(next_label);
        }
        self.code_assembler.end_cold_code();
        self.allows_held = saved_allows;
        self.allows_handing = saved_handing;
        self.held_value = None;
        self.held_float = None;
    }

    /// The slot whose float xmm0 holds here, where the instruction being
    /// written starts: what the one right before it gave, when nothing
    /// jumps in between.
    fn find_held_float(&self) -> Option<u32> {
        let (held_slot, taking_index) = self.held_float?;
        (self.instruction_index == Some(taking_index)
            && self.unjumped_items.get(taking_index) == Some(&true))
        .then_some(held_slot)
    }

    /// The variable whose number the copy at `copy_index` puts in a slot
    /// that only a call after it reads, one that has all of its code here
    /// ([`Self::is_exact_call`]): the call reads the variable itself, and the
    /// copy writes nothing. `None` for any other instruction.
    fn find_handed_source(
        &self,
        bytecode_program: &BytecodeProgram,
        copy_index: usize,
    ) -> Option<u32> {
        let instruction_items = &bytecode_program.block_items[self.block_index].instruction_items;
        let Some(&CodeInstruction::CopyValue {
            target_slot,
            source_operand: ValueOperand::SlotValue(source_slot),
        }) = instruction_items.get(copy_index)
        else {
            return None;
        };
        // Copies are all that runs in between, none of them to the variable.
        let copy_count = instruction_items[copy_index + 1..]
            .iter()
            .take_while(|code_instruction| {
                matches!(code_instruction, CodeInstruction::CopyValue { target_slot, .. }
                    if *target_slot != source_slot)
            })
            .count();
        let call_index = copy_index + 1 + copy_count;
        let Some(&CodeInstruction::CallFound {
            argument_slot,
            argument_count,
            ..
        }) = instruction_items.get(call_index)
        else {
            return None;
        };
        let value_fact = self.slot_types.find_slot_fact(call_index, target_slot);
        ((argument_slot..argument_slot + argument_count).contains(&target_slot)
            && value_fact.is_number()
            && self.is_text_free(target_slot)
            && !matches!(
                find_own_callee(instruction_items, call_index),
                Some(IS_NAN_FUNCTION | IS_INFINITE_FUNCTION | IS_FINITE_FUNCTION)
            )
            && self.is_exact_call(instruction_items, call_index)
            && self.slot_types.find_sole_reader(
                bytecode_program,
                (instruction_items, &self.unjumped_items),
                copy_index,
                target_slot,
            ) == Some(call_index))
        .then_some(source_slot)
    }

    /// The variable the call being written reads in place of its argument in
    /// `argument_slot` ([`Self::find_handed_source`]), with what is known of
    /// its value.
    fn find_handed_argument(
        &self,
        bytecode_program: &BytecodeProgram,
        argument_slot: u32,
    ) -> Option<(u32, SlotFact)> {
        let call_index = self.instruction_index?;
        let instruction_items = &bytecode_program.block_items[self.block_index].instruction_items;
        let copy_index = (0..call_index)
            .rev()
            .map_while(|copy_index| match instruction_items[copy_index] {
                CodeInstruction::CopyValue { target_slot, .. } => Some((copy_index, target_slot)),
                _ => None,
            })
            .find_map(|(copy_index, target_slot)| {
                (target_slot == argument_slot).then_some(copy_index)
            })?;
        let source_slot = self.find_handed_source(bytecode_program, copy_index)?;
        Some((
            source_slot,
            self.slot_types.find_slot_fact(call_index, argument_slot),
        ))
    }

    /// Whether an instruction copies the number of a function on numbers
    /// into the slot of the call right after it, which names the function
    /// itself: nothing reads the slot.
    fn is_unread_callee(
        &self,
        instruction_items: &[CodeInstruction],
        instruction_index: usize,
    ) -> bool {
        let call_index = instruction_index + 1;
        let (
            Some(&CodeInstruction::CopyValue {
                target_slot,
                source_operand: ValueOperand::ConstantValue(function_number),
            }),
            Some(&CodeInstruction::CallFound {
                callee_slot,
                argument_count,
                ..
            }),
        ) = (
            instruction_items.get(instruction_index),
            instruction_items.get(call_index),
        )
        else {
            return false;
        };
        callee_slot == target_slot
            && target_slot >= self.frame_variable_count
            && is_number_function(function_number, argument_count)
            && self.unjumped_items.get(call_index) == Some(&true)
            && find_own_callee(instruction_items, call_index) == Some(function_number)
    }

    /// Whether the call at `call_index` is of a function on numbers whose
    /// code here ([`Self::emit_quick_number`]) does for every value its
    /// arguments can have: it has no other way to go.
    fn is_exact_call(&self, instruction_items: &[CodeInstruction], call_index: usize) -> bool {
        let Some(&CodeInstruction::CallFound {
            argument_slot,
            argument_count,
            ..
        }) = instruction_items.get(call_index)
        else {
            return false;
        };
        let Some(own_number) = find_own_callee(instruction_items, call_index) else {
            return false;
        };
        let find_fact = |argument_index: u32| {
            self.slot_types
                .find_slot_fact(call_index, argument_slot + argument_index)
        };
        match (own_number, argument_count) {
            (
                ROUND_FUNCTION | ROUND_DOWN_FUNCTION | ROUND_UP_FUNCTION | SQUARE_ROOT_FUNCTION
                | EXPONENTIAL_FUNCTION | NATURAL_LOG_FUNCTION | COMMON_LOG_FUNCTION
                | IS_NAN_FUNCTION | IS_INFINITE_FUNCTION | IS_FINITE_FUNCTION,
                1,
            ) => find_fact(0).is_number(),
            (
                HYPOTENUSE_FUNCTION
                | REMAINDER_FUNCTION
                | RAISE_FLOAT_FUNCTION
                | DIVIDE_FLOAT_FUNCTION,
                2,
            ) => find_fact(0).is_number() && find_fact(1).is_number(),
            (LEAST_PAIR_FUNCTION | GREATEST_PAIR_FUNCTION, 2) => {
                find_fact(0).is_whole() && find_fact(1).is_whole()
            }
            // (More values than this are left to the runtime's loop.)
            (LEAST_FUNCTION | GREATEST_FUNCTION, 3..=8) => {
                (0..argument_count).all(|argument_index| find_fact(argument_index).is_whole())
            }
            (WRITE_BINARY_FUNCTION | WRITE_OCTAL_FUNCTION | WRITE_HEX_FUNCTION, 1) => {
                find_fact(0).is_whole()
            }
            (ABSOLUTE_FUNCTION, 1) => find_fact(0).is_within(i64::MIN + 1, i64::MAX),
            (DIVIDE_WHOLE_FUNCTION, 2) => {
                find_fact(0).is_whole()
                    && (find_fact(1).is_within(1, i64::MAX) || find_fact(1).is_within(i64::MIN, -2))
            }
            _ => false,
        }
    }

    /// Whether the float the instruction being written puts in
    /// `target_slot` is only read by the next one, which takes it from
    /// xmm0 whatever its other value is: the slot's memory is then left as
    /// it is.
    fn is_float_handed(&self, bytecode_program: &BytecodeProgram, target_slot: u32) -> bool {
        let Some(instruction_index) = self.instruction_index else {
            return false;
        };
        let instruction_items = &bytecode_program.block_items[self.block_index].instruction_items;
        if !self.allows_handing || !self.is_text_free(target_slot) {
            return false;
        }
        let Some(reader_index) = self.slot_types.find_sole_reader(
            bytecode_program,
            (instruction_items, &self.unjumped_items),
            instruction_index,
            target_slot,
        ) else {
            return false;
        };
        let is_next = reader_index == instruction_index + 1
            || (reader_index == instruction_index + 2
                && self.is_unread_callee(instruction_items, instruction_index + 1));
        if !is_next {
            return false;
        }
        match instruction_items[reader_index] {
            CodeInstruction::CallFound {
                argument_slot,
                argument_count,
                ..
            } => {
                argument_slot + argument_count - 1 == target_slot
                    && !matches!(
                        find_own_callee(instruction_items, reader_index),
                        Some(ABSOLUTE_FUNCTION | LEAST_PAIR_FUNCTION | GREATEST_PAIR_FUNCTION)
                    )
                    && self.is_exact_call(instruction_items, reader_index)
            }
            CodeInstruction::ArithmeticValue {
                arithmetic_operator,
                left_operand,
                right_operand,
                ..
            } => {
                let target_operand = ValueOperand::SlotValue(target_slot);
                let is_left = left_operand == target_operand;
                let other_operand = if is_left { right_operand } else { left_operand };
                let other_fact =
                    self.find_number_fact(bytecode_program, reader_index, other_operand);
                other_operand != target_operand
                    && other_fact.is_number()
                    && match arithmetic_operator {
                        ArithmeticOperator::AddOperator
                        | ArithmeticOperator::SubtractOperator
                        | ArithmeticOperator::MultiplyOperator => true,
                        ArithmeticOperator::DivideOperator => {
                            is_left
                                && other_fact
                                    .find_written_float()
                                    .is_some_and(|written_float| {
                                        written_float != 0.0 && !written_float.is_nan()
                                    })
                        }
                        _ => false,
                    }
            }
            _ => false,
        }
    }

    /// What an operand of the instruction at `instruction_index` holds,
    /// when it is a number; nothing is known of a constant of another type.
    fn find_number_fact(
        &self,
        bytecode_program: &BytecodeProgram,
        instruction_index: usize,
        value_operand: ValueOperand,
    ) -> SlotFact {
        match value_operand {
            ValueOperand::ConstantValue(_) => self.find_operand_fact(value_operand),
            ValueOperand::ConstantItem(constant_index) => bytecode_program
                .constant_items
                .get(constant_index as usize)
                .map(view_constant)
                .and_then(|constant_view| match constant_view {
                    crate::value_rules::ValueView::FloatNumber(float_value) => {
                        Some(SlotFact::create_float(float_value))
                    }
                    _ => None,
                })
                .unwrap_or(SlotFact::ANY_VALUE),
            ValueOperand::SlotValue(slot_index) => self
                .slot_types
                .find_slot_fact(instruction_index, slot_index),
        }
    }

    /// Whether the number written in the script that the instruction being
    /// written copies into `target_slot` is only read by a call that has it
    /// in its code: the slot's memory is then left as it is.
    fn is_constant_handed(&self, bytecode_program: &BytecodeProgram, target_slot: u32) -> bool {
        let Some(instruction_index) = self.instruction_index else {
            return false;
        };
        let instruction_items = &bytecode_program.block_items[self.block_index].instruction_items;
        self.is_text_free(target_slot)
            && self
                .slot_types
                .find_sole_reader(
                    bytecode_program,
                    (instruction_items, &self.unjumped_items),
                    instruction_index,
                    target_slot,
                )
                .is_some_and(|reader_index| {
                    self.slot_types
                        .find_slot_fact(reader_index, target_slot)
                        .find_written_float()
                        .is_some()
                        && !matches!(
                            find_own_callee(instruction_items, reader_index),
                            Some(ABSOLUTE_FUNCTION)
                        )
                        && self.is_exact_call(instruction_items, reader_index)
                })
    }

    /// `is_nan(...)`, `is_infinite(...)` or `is_finite(...)` of a number,
    /// for certain, that only the jump right after it tests: compared and
    /// jumped on at once. `false`, with nothing written, for any other
    /// instruction.
    fn emit_tested_call(
        &mut self,
        bytecode_program: &BytecodeProgram,
        instruction_items: &[CodeInstruction],
        instruction_labels: &[CodeLabel],
    ) -> bool {
        let Some(call_index) = self.instruction_index else {
            return false;
        };
        let (
            CodeInstruction::CallFound {
                target_slot,
                argument_slot,
                ..
            },
            Some(&CodeInstruction::JumpIfValue {
                condition_operand,
                jump_when,
                target_index,
            }),
            Some(own_number @ (IS_NAN_FUNCTION | IS_INFINITE_FUNCTION | IS_FINITE_FUNCTION)),
        ) = (
            instruction_items[call_index],
            instruction_items.get(call_index + 1),
            self.own_callee,
        )
        else {
            return false;
        };
        if condition_operand != ValueOperand::SlotValue(target_slot)
            || target_index as usize <= call_index
            || !self.is_text_free(target_slot)
            || !self.is_exact_call(instruction_items, call_index)
            || self.slot_types.find_sole_reader(
                bytecode_program,
                (instruction_items, &self.unjumped_items),
                call_index,
                target_slot,
            ) != Some(call_index + 1)
        {
            return false;
        }
        let general_label = self.code_assembler.create_label();
        let condition_code = self.emit_kind_compare(own_number, argument_slot, general_label);
        self.code_assembler.place_label(general_label);
        self.code_assembler.emit_jump_if(
            if jump_when {
                condition_code
            } else {
                condition_code ^ 1
            },
            instruction_labels[target_index as usize],
        );
        true
    }

    /// Compares the bits of the number in `argument_slot`, with no sign,
    /// with those of INF (a NAN's are more); gives the condition for what
    /// `is_nan`, `is_infinite` or `is_finite` asks.
    fn emit_kind_compare(
        &mut self,
        own_number: i64,
        argument_slot: u32,
        general_label: CodeLabel,
    ) -> u8 {
        if !self.take_held_float(argument_slot) {
            self.emit_load_number(0, ValueOperand::SlotValue(argument_slot), general_label);
        }
        let assembler = &mut self.code_assembler;
        assembler.emit_float_bits(RAX_REGISTER);
        assembler.emit_register_operation(ADD_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_load_constant(RCX_REGISTER, INFINITE_BITS as i64);
        assembler.emit_register_operation(CMP_OPCODE, RAX_REGISTER, RCX_REGISTER);
        match own_number {
            IS_NAN_FUNCTION => ABOVE_CONDITION,
            IS_INFINITE_FUNCTION => EQUAL_CONDITION,
            _ => BELOW_CONDITION,
        }
    }

    /// Whether xmm0 holds the float of `slot_index` here, which the
    /// instruction being written then takes from there.
    fn take_held_float(&mut self, slot_index: u32) -> bool {
        let is_held = self.find_held_float() == Some(slot_index);
        if self.unstored_float == Some(slot_index) {
            assert!(
                is_held,
                "a float handed on is taken by the next instruction"
            );
            self.unstored_float = None;
        }
        is_held
    }

    /// Says that the instruction being written ends with a float in
    /// `target_slot` and in xmm0, whichever way it went.
    fn hold_float(&mut self, target_slot: u32) {
        self.held_float = self
            .instruction_index
            .map(|instruction_index| (target_slot, instruction_index + 1));
    }

    fn emit_instruction_body(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        code_instruction: CodeInstruction,
        instruction_place: InstructionPlace,
        instruction_labels: &[CodeLabel],
        block_labels: &[CodeLabel],
    ) {
        let operand_lines = instruction_place.operand_lines;
        let instruction_line = instruction_place.instruction_line;
        self.runs_own_function = matches!(
            code_instruction,
            CodeInstruction::CallFound { .. }
                | CodeInstruction::CallNamed { .. }
                | CodeInstruction::RandomInto { .. }
                | CodeInstruction::CallExtension { .. }
                | CodeInstruction::CallExtensionSlots { .. }
                | CodeInstruction::ChangeArray { .. }
        ) || matches!(
            code_instruction,
            CodeInstruction::CallArray { function_place, .. }
                if !is_unshown_call(FIRST_ARRAY_FUNCTION - i64::from(function_place))
        );
        match code_instruction {
            CodeInstruction::CallArray {
                target_slot,
                function_place,
                argument_count,
                call_bits,
                argument_items,
            } => self.emit_array_call(
                bytecode_program,
                (block_index, instruction_line),
                (
                    FIRST_ARRAY_FUNCTION - i64::from(function_place),
                    target_slot,
                ),
                (&argument_items[..usize::from(argument_count)], call_bits),
            ),
            CodeInstruction::CallExtension {
                target_slot,
                function_index,
                argument_count,
                call_bits,
                argument_items,
            } => self.emit_extension_call(
                bytecode_program,
                (block_index, instruction_line),
                (function_index, target_slot),
                (&argument_items[..usize::from(argument_count)], call_bits),
            ),
            CodeInstruction::CallExtensionSlots {
                target_slot,
                function_index,
                is_strict,
                argument_slot,
                argument_count,
            } => self.emit_slots_call(
                bytecode_program,
                (block_index, instruction_line),
                (function_index, target_slot, is_strict),
                (argument_slot, argument_count),
            ),
            CodeInstruction::ChangeArray {
                target_slot,
                changed_slot,
                argument_slot,
                argument_count,
                function_place,
                call_bits,
            } => self.emit_array_change(
                (block_index, instruction_line),
                (target_slot, changed_slot),
                (argument_slot, argument_count),
                (function_place, call_bits),
            ),
            CodeInstruction::SilenceStart { saved_slot } => {
                // The field holds the level xor E_ALL; `@` leaves on only
                // the errors that end a script.
                self.code_assembler
                    .emit_load_memory(RAX_REGISTER, ERROR_LEVEL_FIELD);
                self.emit_store_slot(saved_slot, RAX_REGISTER);
                let assembler = &mut self.code_assembler;
                assembler.emit_load_memory(RCX_REGISTER, ERROR_LEVEL_FIELD);
                assembler.emit_bytes(&[0x48, 0x81, 0xF1]); // xor rcx, imm32
                assembler.emit_bytes(&(E_ALL as i32).to_le_bytes());
                assembler.emit_bytes(&[0x48, 0x81, 0xE1]); // and rcx, imm32
                assembler.emit_bytes(&(SILENCE_MASK as i32).to_le_bytes());
                assembler.emit_bytes(&[0x48, 0x81, 0xF1]); // xor rcx, imm32
                assembler.emit_bytes(&(E_ALL as i32).to_le_bytes());
                assembler.emit_store_memory(ERROR_LEVEL_FIELD, RCX_REGISTER);
            }
            CodeInstruction::SilenceEnd { saved_slot } => {
                // The level comes back, unless the script changed it.
                let assembler = &mut self.code_assembler;
                let changed_label = assembler.create_label();
                assembler.emit_load_memory(RAX_REGISTER, ERROR_LEVEL_FIELD);
                assembler.emit_bytes(&[0x48, 0x35]); // xor rax, imm32
                assembler.emit_bytes(&(E_ALL as i32).to_le_bytes());
                assembler.emit_bytes(&[0x48, 0xA9]); // test rax, imm32
                assembler.emit_bytes(&(!SILENCE_MASK as i32).to_le_bytes());
                assembler.emit_jump_if(NOT_EQUAL_CONDITION, changed_label);
                assembler
                    .emit_load_memory(RAX_REGISTER, find_cell_field(self.slot_base, saved_slot));
                assembler.emit_store_memory(ERROR_LEVEL_FIELD, RAX_REGISTER);
                assembler.place_label(changed_label);
            }
            CodeInstruction::PrintText { text_index } => {
                let text_bytes = &bytecode_program.text_items[text_index as usize];
                let text_offset = self.add_constant(text_bytes);
                let write_label = self.find_label(self.runtime_labels.write_output);
                let assembler = &mut self.code_assembler;
                assembler.emit_load_address(RSI_REGISTER, text_offset);
                assembler.emit_load_constant(RDX_REGISTER, text_bytes.len() as i64);
                assembler.emit_call(write_label);
            }
            CodeInstruction::EchoValue { echo_operand } => {
                self.emit_echo(
                    bytecode_program,
                    block_index,
                    echo_operand,
                    (operand_lines[0], instruction_line),
                );
            }
            CodeInstruction::DeclareFunction { function_index }
                if self.script_program.function_items[function_index as usize].is_contested =>
            {
                self.emit_contested_declaration(
                    bytecode_program,
                    block_index,
                    function_index,
                    instruction_line,
                );
            }
            CodeInstruction::DeclareFunction { function_index } => {
                let stub_label = self.add_call_stub(
                    bytecode_program,
                    block_index,
                    (CallFailure::FunctionRedeclared, function_index, 0),
                    instruction_line,
                );
                let switch_field = self.switch_field + function_index;
                let assembler = &mut self.code_assembler;
                assembler.emit_compare_byte_zero(switch_field);
                assembler.emit_jump_if(NOT_EQUAL_CONDITION, stub_label);
                assembler.emit_store_byte(switch_field, 1);
            }
            CodeInstruction::ReturnValue { return_operand } => self.emit_return_value(
                bytecode_program,
                block_index,
                return_operand,
                operand_lines[0],
            ),
            CodeInstruction::LoadPlacePath {
                target_slot,
                place_index,
            } => {
                let place_cell = self.place_field + CELL_SIZE * place_index;
                let target_cell = find_cell_field(self.slot_base, target_slot);
                let is_repeated = self.is_repeated();
                let assembler = &mut self.code_assembler;
                let copy_label = assembler.create_label();
                let done_label = assembler.create_label();
                // A slot that holds that very string already, as a loop
                // that copies it on each turn leaves it, stays: the same
                // string and the same type, with its count of users the
                // same after a copy.
                if is_repeated {
                    assembler.emit_load_memory(RAX_REGISTER, place_cell);
                    assembler.emit_compare_memory(RAX_REGISTER, target_cell);
                    assembler.emit_jump_if(NOT_EQUAL_CONDITION, copy_label);
                    assembler.emit_load_memory(RAX_REGISTER, place_cell + CELL_TAG_OFFSET);
                    assembler.emit_compare_memory(RAX_REGISTER, target_cell + CELL_TAG_OFFSET);
                    assembler.emit_jump_if(EQUAL_CONDITION, done_label);
                }
                assembler.place_label(copy_label);
                assembler.emit_load_effective(RDI_REGISTER, target_cell);
                assembler.emit_load_effective(RSI_REGISTER, place_cell);
                assembler.emit_call_address(NPHP_COPY_VALUE_ADDRESS);
                assembler.place_label(done_label);
            }
            CodeInstruction::CopyValue {
                target_slot,
                source_operand,
            } => {
                if self.is_constant_handed(bytecode_program, target_slot) {
                    return;
                }
                self.emit_copy(
                    bytecode_program,
                    block_index,
                    target_slot,
                    source_operand,
                    operand_lines[0],
                );
            }
            CodeInstruction::ArithmeticValue {
                arithmetic_operator,
                target_slot,
                left_operand,
                right_operand,
            } => self.emit_arithmetic(
                bytecode_program,
                block_index,
                (
                    arithmetic_operator,
                    target_slot,
                    left_operand,
                    right_operand,
                ),
                instruction_place,
            ),
            CodeInstruction::CompareValues {
                comparison_operator,
                target_slot,
                left_operand,
                right_operand,
            } => {
                // rax = 1 or 0, then the type `true` or `false`.
                self.emit_compare(
                    bytecode_program,
                    block_index,
                    (comparison_operator, left_operand, right_operand),
                    operand_lines,
                );
                self.emit_store_boolean(target_slot);
            }
            CodeInstruction::NotValue {
                target_slot,
                source_operand,
            } => {
                self.emit_operand_address(
                    bytecode_program,
                    RDI_REGISTER,
                    source_operand,
                    block_index,
                    operand_lines[0],
                );
                self.emit_test_value(block_index, instruction_place.instruction_line);
                let assembler = &mut self.code_assembler;
                assembler.emit_bytes(&[0x48, 0x83, 0xF0, 0x01]); // xor rax, 1
                self.emit_store_boolean(target_slot);
            }
            CodeInstruction::JumpIfCompare {
                comparison_operator,
                jump_when,
                left_operand,
                right_operand,
                target_index,
            } => self.emit_jump_if_compare(
                bytecode_program,
                block_index,
                (comparison_operator, left_operand, right_operand),
                operand_lines,
                (jump_when, instruction_labels[target_index as usize]),
            ),
            CodeInstruction::JumpIfValue {
                condition_operand, ..
            } if let Some(constant_choice) = self.instruction_index.and_then(|jump_index| {
                find_constant_choice(
                    &bytecode_program.block_items[block_index].instruction_items,
                    &bytecode_program.constant_items,
                    jump_index,
                )
            }) =>
            {
                let equal_when = self.emit_condition_flags(
                    bytecode_program,
                    block_index,
                    condition_operand,
                    (operand_lines[0], instruction_line),
                );
                self.emit_constant_choice(bytecode_program, constant_choice, equal_when);
                self.code_assembler
                    .emit_jump(instruction_labels[constant_choice.after_index]);
            }
            CodeInstruction::JumpIfValue {
                condition_operand,
                jump_when,
                target_index,
            } if let ValueOperand::SlotValue(condition_slot) = condition_operand
                && self.is_boolean_operand(condition_operand) =>
            {
                let tag_field = find_tag_field(self.slot_base, condition_slot);
                self.code_assembler.emit_compare_byte(tag_field, TRUE_TAG);
                self.code_assembler.emit_jump_if(
                    if jump_when {
                        EQUAL_CONDITION
                    } else {
                        NOT_EQUAL_CONDITION
                    },
                    instruction_labels[target_index as usize],
                );
            }
            CodeInstruction::JumpIfValue {
                condition_operand,
                jump_when,
                target_index,
            } => {
                let condition_fact = self.find_operand_fact(condition_operand);
                if let ValueOperand::SlotValue(condition_slot) = condition_operand
                    && (condition_fact.is_boolean() || condition_fact.is_whole())
                {
                    // The flags are "equal" for true, or for 0.
                    let is_boolean = condition_fact.is_boolean();
                    let assembler = &mut self.code_assembler;
                    if is_boolean {
                        assembler.emit_compare_byte(
                            find_tag_field(self.slot_base, condition_slot),
                            TRUE_TAG,
                        );
                    } else {
                        assembler.emit_compare_memory_constant(
                            find_cell_field(self.slot_base, condition_slot),
                            0,
                        );
                    }
                    assembler.emit_jump_if(
                        if jump_when == is_boolean {
                            EQUAL_CONDITION
                        } else {
                            NOT_EQUAL_CONDITION
                        },
                        instruction_labels[target_index as usize],
                    );
                    return;
                }
                self.emit_operand_address(
                    bytecode_program,
                    RDI_REGISTER,
                    condition_operand,
                    block_index,
                    operand_lines[0],
                );
                self.emit_test_value(block_index, instruction_place.instruction_line);
                let assembler = &mut self.code_assembler;
                assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
                assembler.emit_jump_if(
                    if jump_when {
                        NOT_EQUAL_CONDITION
                    } else {
                        EQUAL_CONDITION
                    },
                    instruction_labels[target_index as usize],
                );
            }
            CodeInstruction::JumpUnlessDeclared {
                function_index,
                target_index,
            } => {
                let switch_field = self.switch_field + function_index;
                self.code_assembler.emit_compare_byte_zero(switch_field);
                self.code_assembler
                    .emit_jump_if(EQUAL_CONDITION, instruction_labels[target_index as usize]);
            }
            CodeInstruction::JumpUnlessArray {
                checked_slot,
                target_index,
            } => {
                let tag_field = find_tag_field(self.slot_base, checked_slot);
                self.code_assembler.emit_compare_byte(tag_field, ARRAY_TAG);
                self.code_assembler.emit_jump_if(
                    NOT_EQUAL_CONDITION,
                    instruction_labels[target_index as usize],
                );
            }
            CodeInstruction::JumpUnlessClosure {
                checked_slot,
                function_index,
                is_named,
                target_index,
            } => self.emit_closure_look(
                checked_slot,
                (function_index, is_named),
                instruction_labels[target_index as usize],
            ),
            CodeInstruction::CheckDeclared { function_index } => self.emit_switch_check(
                bytecode_program,
                block_index,
                function_index,
                instruction_line,
            ),
            CodeInstruction::JumpIfShared {
                looks_for_handler,
                first_slot,
                slot_bits,
                target_index,
                ..
            } => {
                if looks_for_handler {
                    let assembler = &mut self.code_assembler;
                    assembler
                        .emit_compare_memory_constant(crate::native_layout::HANDLER_STATE_FIELD, 0);
                    assembler.emit_jump_if(
                        NOT_EQUAL_CONDITION,
                        instruction_labels[target_index as usize],
                    );
                }
                for slot_index in crate::script_bytecode::list_marked_slots(first_slot, slot_bits) {
                    let next_label = self.code_assembler.create_label();
                    let settle_label = self.add_error_stub(StubKind::SettleReference {
                        cell_field: find_cell_field(self.slot_base, slot_index),
                        shared_label: instruction_labels[target_index as usize],
                        return_label: next_label,
                    });
                    let tag_field = find_tag_field(self.slot_base, slot_index);
                    let assembler = &mut self.code_assembler;
                    assembler.emit_compare_byte(tag_field, crate::native_layout::REFERENCE_TAG);
                    assembler.emit_jump_if(EQUAL_CONDITION, settle_label);
                    assembler.place_label(next_label);
                }
            }
            CodeInstruction::JumpIfPresent {
                checked_slot,
                jump_when,
                target_index,
            } => self.emit_jump_if_present(
                checked_slot,
                jump_when,
                instruction_labels[target_index as usize],
            ),
            CodeInstruction::CastValue {
                cast_kind,
                target_slot,
                source_operand,
            } => {
                self.emit_cast(
                    bytecode_program,
                    (block_index, instruction_line),
                    (cast_kind, target_slot, source_operand),
                    operand_lines[0],
                );
                // An element made a number: with its string let go of here,
                // not when the slot is written again, the array has the
                // only use of it, and `explode` can write over it.
                let is_read_once = self.read_element_slot.is_some_and(|element_slot| {
                    element_slot != target_slot
                        && source_operand == ValueOperand::SlotValue(element_slot)
                });
                let is_number = matches!(
                    cast_kind,
                    CastKind::IntegerNumber | CastKind::FloatNumber | CastKind::BooleanValue
                );
                self.emit_moved_release(source_operand, is_read_once && is_number);
            }
            CodeInstruction::UnsetSlot {
                variable_slot,
                keeps_room,
            } => {
                const _: () = assert!(UNSET_TAG == 0);
                let done_label = self.code_assembler.create_label();
                if keeps_room {
                    self.emit_list_refill(variable_slot, None, done_label);
                }
                if self.is_repeated() || self.holds_no_text(variable_slot) {
                    self.code_assembler.emit_load_constant(RAX_REGISTER, 0);
                    self.emit_release_check(variable_slot, RAX_REGISTER);
                    self.code_assembler.emit_store_memory(
                        find_tag_field(self.slot_base, variable_slot),
                        RAX_REGISTER,
                    );
                } else {
                    // The routine, which unsets the slot too: less code.
                    let release_label = *self
                        .release_item
                        .get_or_insert_with(|| self.code_assembler.create_label());
                    let assembler = &mut self.code_assembler;
                    assembler.emit_load_effective(
                        RDI_REGISTER,
                        find_cell_field(self.slot_base, variable_slot),
                    );
                    assembler.emit_call(release_label);
                }
                self.code_assembler.place_label(done_label);
            }
            CodeInstruction::UnsetByName {
                name_operand,
                frame_index,
            } => {
                self.emit_operand_address(
                    bytecode_program,
                    RSI_REGISTER,
                    name_operand,
                    block_index,
                    operand_lines[0],
                );
                self.emit_name_call(
                    bytecode_program,
                    (block_index, frame_index, instruction_line),
                    NPHP_UNSET_BY_NAME_ADDRESS,
                );
            }
            CodeInstruction::StopUnmatched { subject_operand } => {
                // A variable may have no value: it warned already.
                self.emit_operand_address(
                    bytecode_program,
                    RDI_REGISTER,
                    subject_operand,
                    block_index,
                    0,
                );
                let place_offset = self.add_place_record(block_index, instruction_line);
                let stop_label = self.add_error_stub(StubKind::StopReport {
                    message_item: None,
                    message_flags: 0,
                    place_offset,
                });
                let assembler = &mut self.code_assembler;
                assembler.emit_call_address(NPHP_WRITE_UNMATCHED_ADDRESS);
                assembler.emit_jump(stop_label);
            }
            CodeInstruction::ReadOffset {
                target_slot,
                container_operand,
                key_operand,
                read_kind,
                ..
            } => {
                // Out of the way already, after a write that went the
                // general way: the runtime reads it.
                let general_label = if self.writes_ordinary_form {
                    None
                } else {
                    self.emit_item_read(
                        bytecode_program,
                        (target_slot, container_operand),
                        &[Some(key_operand)],
                        read_kind,
                    )
                };
                if let Some(general_label) = general_label {
                    self.code_assembler.begin_cold_code();
                    self.code_assembler.place_label(general_label);
                }
                self.emit_operand_address(
                    bytecode_program,
                    RSI_REGISTER,
                    container_operand,
                    block_index,
                    // Read quietly, a variable may have no value.
                    if read_kind.is_quiet() {
                        0
                    } else {
                        operand_lines[0]
                    },
                );
                self.emit_operand_address(
                    bytecode_program,
                    RDX_REGISTER,
                    key_operand,
                    block_index,
                    operand_lines[1],
                );
                self.code_assembler.emit_load_effective(
                    RDI_REGISTER,
                    find_cell_field(self.slot_base, target_slot),
                );
                let is_plain = read_kind == OffsetReadKind::PlainRead;
                if !is_plain {
                    self.code_assembler
                        .emit_load_constant(RCX_REGISTER, read_kind as i64);
                }
                self.emit_stopping_routine(
                    if is_plain {
                        NPHP_READ_OFFSET_ADDRESS
                    } else {
                        NPHP_CHECK_OFFSET_ADDRESS
                    },
                    block_index,
                    instruction_line,
                );
                self.end_general_way(general_label);
            }
            CodeInstruction::WriteOffset {
                result_slot,
                container_slot,
                key_operand,
                stored_operand,
                is_moved,
            } => {
                let general_label = self.emit_item_change(
                    bytecode_program,
                    native_arrays::PathChange {
                        container_slot,
                        key_items: &[Some(key_operand)],
                        path_action: crate::array_paths::PathAction::StoreValue,
                        source_operand: Some(stored_operand.find_operand()),
                        is_moved,
                        result_slot,
                    },
                );
                if let Some(general_label) = general_label {
                    self.code_assembler.begin_cold_code();
                    self.code_assembler.place_label(general_label);
                }
                let source_operand = stored_operand.find_operand();
                // No line: a variable with no value is the runtime's to see.
                for (register_code, value_operand) in
                    [(RDX_REGISTER, key_operand), (RCX_REGISTER, source_operand)]
                {
                    self.emit_operand_address(
                        bytecode_program,
                        register_code,
                        value_operand,
                        block_index,
                        0,
                    );
                }
                self.emit_offset_names([key_operand, source_operand]);
                let assembler = &mut self.code_assembler;
                assembler.emit_load_effective(
                    RSI_REGISTER,
                    find_cell_field(self.slot_base, container_slot),
                );
                if result_slot == NO_RESULT_SLOT {
                    assembler.emit_load_constant(RDI_REGISTER, 0);
                } else {
                    assembler.emit_load_effective(
                        RDI_REGISTER,
                        find_cell_field(self.slot_base, result_slot),
                    );
                }
                self.emit_stopping_routine(
                    NPHP_WRITE_OFFSET_ADDRESS,
                    block_index,
                    instruction_line,
                );
                self.emit_moved_release(source_operand, is_moved);
                self.end_general_way(general_label);
            }
            CodeInstruction::ChangePath {
                result_slot,
                container_slot,
                stored_operand,
                path_action,
                key_count,
                is_moved,
            } => {
                let key_items = self.find_path_keys(bytecode_program, block_index, key_count);
                let general_label = self.emit_item_change(
                    bytecode_program,
                    native_arrays::PathChange {
                        container_slot,
                        key_items: &key_items,
                        path_action,
                        source_operand: (stored_operand != StoredOperand::NO_VALUE)
                            .then(|| stored_operand.find_operand()),
                        is_moved,
                        result_slot,
                    },
                );
                if let Some(general_label) = general_label {
                    self.code_assembler.begin_cold_code();
                    self.code_assembler.place_label(general_label);
                }
                let source_operand = (stored_operand != StoredOperand::NO_VALUE)
                    .then(|| stored_operand.find_operand());
                self.emit_path_record(
                    bytecode_program,
                    (block_index, key_count),
                    source_operand,
                    ValueOperand::SlotValue(container_slot),
                );
                let assembler = &mut self.code_assembler;
                assembler.emit_load_effective(
                    RSI_REGISTER,
                    find_cell_field(self.slot_base, container_slot),
                );
                if result_slot == NO_RESULT_SLOT {
                    assembler.emit_load_constant(RDX_REGISTER, 0);
                } else {
                    assembler.emit_load_effective(
                        RDX_REGISTER,
                        find_cell_field(self.slot_base, result_slot),
                    );
                }
                assembler.emit_load_constant(RDI_REGISTER, i64::from(path_action.find_number()));
                self.emit_stopping_routine(NPHP_CHANGE_PATH_ADDRESS, block_index, instruction_line);
                if let Some(source_operand) = source_operand {
                    self.emit_moved_release(source_operand, is_moved);
                }
                self.end_general_way(general_label);
            }
            CodeInstruction::ReadPath {
                target_slot,
                container_operand,
                read_kind,
                key_count,
            } => {
                let key_items = self.find_path_keys(bytecode_program, block_index, key_count);
                // As [`CodeInstruction::ReadOffset`].
                let general_label = if self.writes_ordinary_form {
                    None
                } else {
                    self.emit_item_read(
                        bytecode_program,
                        (target_slot, container_operand),
                        &key_items,
                        read_kind,
                    )
                };
                if let Some(general_label) = general_label {
                    self.code_assembler.begin_cold_code();
                    self.code_assembler.place_label(general_label);
                }
                self.emit_path_record(
                    bytecode_program,
                    (block_index, key_count),
                    None,
                    container_operand,
                );
                self.emit_operand_address(
                    bytecode_program,
                    RSI_REGISTER,
                    container_operand,
                    block_index,
                    0,
                );
                let assembler = &mut self.code_assembler;
                assembler.emit_load_effective(
                    RDI_REGISTER,
                    find_cell_field(self.slot_base, target_slot),
                );
                assembler.emit_load_constant(RDX_REGISTER, read_kind as i64);
                self.emit_stopping_routine(NPHP_READ_PATH_ADDRESS, block_index, instruction_line);
                self.end_general_way(general_label);
            }
            // The record of the instruction before it has it.
            CodeInstruction::PathKey { .. } => {}
            CodeInstruction::StartArray {
                target_slot,
                element_count,
                has_keys,
            } => {
                let assembler = &mut self.code_assembler;
                assembler.emit_load_effective(
                    RDI_REGISTER,
                    find_cell_field(self.slot_base, target_slot),
                );
                assembler.emit_load_constant(RSI_REGISTER, i64::from(element_count));
                assembler.emit_load_constant(RDX_REGISTER, i64::from(has_keys));
                self.emit_remade_address(bytecode_program, block_index, target_slot, has_keys);
                self.emit_stopping_routine(NPHP_START_ARRAY_ADDRESS, block_index, instruction_line);
            }
            CodeInstruction::AddElement {
                target_slot,
                source_operand,
                key_operand,
                is_moved,
            } => {
                let general_label = key_operand.is_none().then(|| {
                    self.emit_element_append(
                        bytecode_program,
                        target_slot,
                        source_operand,
                        is_moved,
                    )
                });
                if let Some(general_label) = general_label {
                    self.code_assembler.begin_cold_code();
                    self.code_assembler.place_label(general_label);
                }
                self.emit_operand_address(
                    bytecode_program,
                    RDX_REGISTER,
                    source_operand,
                    block_index,
                    0,
                );
                match key_operand {
                    // A variable with no value, which warned already, is
                    // `''` with no other message.
                    Some(ValueOperand::ConstantItem(constant_index))
                        if constant_index as usize == bytecode_program.constant_items.len() =>
                    {
                        let empty_text = ScriptConstant::TextBytes(Vec::new());
                        let cell_offset = self.find_constant_cell(&empty_text);
                        self.code_assembler
                            .emit_load_address(RSI_REGISTER, cell_offset);
                    }
                    Some(key_operand) => self.emit_operand_address(
                        bytecode_program,
                        RSI_REGISTER,
                        key_operand,
                        block_index,
                        0,
                    ),
                    None => self.code_assembler.emit_load_constant(RSI_REGISTER, 0),
                }
                self.code_assembler.emit_load_effective(
                    RDI_REGISTER,
                    find_cell_field(self.slot_base, target_slot),
                );
                self.emit_stopping_routine(NPHP_ADD_ELEMENT_ADDRESS, block_index, instruction_line);
                self.emit_moved_release(source_operand, is_moved);
                self.end_general_way(general_label);
            }
            CodeInstruction::SpreadArray {
                target_slot,
                source_operand,
                later_count,
                is_call,
            } => {
                self.emit_operand_address(
                    bytecode_program,
                    RSI_REGISTER,
                    source_operand,
                    block_index,
                    0,
                );
                let assembler = &mut self.code_assembler;
                assembler.emit_load_effective(
                    RDI_REGISTER,
                    find_cell_field(self.slot_base, target_slot),
                );
                assembler.emit_load_constant(
                    RDX_REGISTER,
                    i64::from(later_count) << 1 | i64::from(is_call),
                );
                self.emit_stopping_routine(
                    NPHP_SPREAD_ARRAY_ADDRESS,
                    block_index,
                    instruction_line,
                );
            }
            CodeInstruction::SetPlace {
                target_slot,
                source_operand,
                place_index,
                is_moved,
            } => {
                let instruction_items =
                    &bytecode_program.block_items[block_index].instruction_items;
                let is_own_array = self.instruction_index.is_some_and(|instruction_index| {
                    is_filled_before(
                        bytecode_program,
                        instruction_items,
                        &self.unjumped_items,
                        instruction_index,
                    )
                });
                let Some(general_label) = self.emit_place_store(
                    bytecode_program,
                    (target_slot, place_index),
                    source_operand,
                    (is_moved, is_own_array),
                ) else {
                    return;
                };
                self.code_assembler.begin_cold_code();
                self.code_assembler.place_label(general_label);
                self.emit_operand_address(
                    bytecode_program,
                    RDX_REGISTER,
                    source_operand,
                    block_index,
                    0,
                );
                let assembler = &mut self.code_assembler;
                assembler.emit_load_effective(
                    RDI_REGISTER,
                    find_cell_field(self.slot_base, target_slot),
                );
                assembler.emit_load_constant(RSI_REGISTER, i64::from(place_index));
                self.emit_stopping_routine(NPHP_SET_PLACE_ADDRESS, block_index, instruction_line);
                self.emit_moved_release(source_operand, is_moved);
                self.end_general_way(Some(general_label));
            }
            CodeInstruction::MoveValue {
                target_slot,
                source_slot,
            } => {
                self.emit_release_check(target_slot, RAX_REGISTER);
                let slot_base = self.slot_base;
                let assembler = &mut self.code_assembler;
                assembler.emit_load_memory(RAX_REGISTER, find_cell_field(slot_base, source_slot));
                assembler.emit_load_memory(RCX_REGISTER, find_tag_field(slot_base, source_slot));
                assembler.emit_store_memory(find_cell_field(slot_base, target_slot), RAX_REGISTER);
                assembler.emit_store_memory(find_tag_field(slot_base, target_slot), RCX_REGISTER);
                assembler.emit_store_tag(find_tag_field(slot_base, source_slot), UNSET_TAG);
            }
            CodeInstruction::UsePointer {
                target_slot,
                source_operand,
                pointer_use,
                is_moved,
            } => {
                // The usual case here; any other in the runtime, out of
                // the way.
                let call_label = match source_operand {
                    ValueOperand::SlotValue(source_slot) if !is_moved => {
                        let call_label =
                            self.emit_quick_pointer([target_slot, source_slot], pointer_use);
                        self.code_assembler.begin_cold_code();
                        self.code_assembler.place_label(call_label);
                        Some(self.code_assembler.create_label())
                    }
                    _ => None,
                };
                self.emit_operand_address(
                    bytecode_program,
                    RSI_REGISTER,
                    source_operand,
                    block_index,
                    0,
                );
                let assembler = &mut self.code_assembler;
                assembler.emit_load_effective(
                    RDI_REGISTER,
                    find_cell_field(self.slot_base, target_slot),
                );
                assembler.emit_load_constant(RDX_REGISTER, pointer_use as i64);
                self.emit_stopping_routine(NPHP_USE_POINTER_ADDRESS, block_index, instruction_line);
                self.emit_moved_release(source_operand, is_moved);
                if let Some(done_label) = call_label {
                    self.code_assembler.emit_jump(done_label);
                    self.code_assembler.end_cold_code();
                    self.code_assembler.place_label(done_label);
                }
            }
            CodeInstruction::RefuseReference { function_number } => {
                self.code_assembler
                    .emit_load_constant(RDI_REGISTER, i64::from(function_number));
                self.emit_stopping_routine(
                    NPHP_REFUSE_REFERENCE_ADDRESS,
                    block_index,
                    instruction_line,
                );
            }
            CodeInstruction::RefuseUnbuilt { is_call } => {
                let stub_label = self.add_static_stub(
                    (block_index, instruction_line),
                    (OWN_LIMIT_KIND, 0),
                    find_unbuilt_text(is_call),
                    "",
                );
                self.code_assembler.emit_jump(stub_label);
            }
            CodeInstruction::RefuseArgument {
                function_index,
                parameter_index,
            } => {
                let error_message = describe_shared_argument(
                    self.script_program,
                    function_index as usize,
                    parameter_index as usize,
                );
                let stub_label = self.add_static_stub(
                    (block_index, instruction_line),
                    (ThrownClass::Error as u8, 0),
                    &error_message,
                    "",
                );
                self.code_assembler.emit_jump(stub_label);
            }
            CodeInstruction::StartWalk {
                list_slot,
                source_operand,
                is_moved,
            } => {
                self.emit_operand_address(
                    bytecode_program,
                    RSI_REGISTER,
                    source_operand,
                    block_index,
                    0,
                );
                self.code_assembler
                    .emit_load_effective(RDI_REGISTER, find_cell_field(self.slot_base, list_slot));
                self.emit_value_routine(NPHP_START_WALK_ADDRESS, block_index);
                self.emit_moved_release(source_operand, is_moved);
            }
            CodeInstruction::WalkNext {
                list_slot,
                value_slot,
                key_slot,
                target_index,
            } => self.emit_walk_step(
                (block_index, instruction_line),
                [list_slot, value_slot, key_slot],
                instruction_labels[target_index as usize],
            ),
            CodeInstruction::CountItems {
                target_slot,
                source_operand,
                is_size_name,
                is_moved,
            } => self.emit_count(
                bytecode_program,
                (block_index, instruction_line),
                (target_slot, source_operand, is_moved),
                is_size_name,
            ),
            CodeInstruction::GiveNotice {
                error_level,
                text_index,
            } => {
                let text_bytes = &bytecode_program.text_items[text_index as usize];
                let text_offset = self.add_constant(text_bytes);
                let assembler = &mut self.code_assembler;
                assembler.emit_load_constant(RDI_REGISTER, i64::from(error_level));
                assembler.emit_load_address(RSI_REGISTER, text_offset);
                assembler.emit_load_constant(RDX_REGISTER, text_bytes.len() as i64);
                self.emit_value_routine(NPHP_GIVE_NOTICE_ADDRESS, block_index);
            }
            CodeInstruction::JoinValues {
                target_slot,
                left_operand,
                right_operand,
            } => {
                let joined_label = self.code_assembler.create_label();
                if let (
                    ValueOperand::ConstantItem(constant_index),
                    ValueOperand::SlotValue(right_slot),
                ) = (left_operand, right_operand)
                    && right_slot != target_slot
                    && let Some(left_constant) =
                        bytecode_program.constant_items.get(constant_index as usize)
                    && let crate::value_rules::ValueView::TextBytes(left_bytes) =
                        view_constant(left_constant)
                {
                    let left_bytes = left_bytes.to_vec();
                    self.emit_number_join(target_slot, right_slot, &left_bytes, joined_label);
                }
                self.emit_operand_address(
                    bytecode_program,
                    RSI_REGISTER,
                    left_operand,
                    block_index,
                    operand_lines[0],
                );
                self.emit_operand_address(
                    bytecode_program,
                    RDX_REGISTER,
                    right_operand,
                    block_index,
                    operand_lines[1],
                );
                let assembler = &mut self.code_assembler;
                assembler.emit_load_effective(
                    RDI_REGISTER,
                    find_cell_field(self.slot_base, target_slot),
                );
                self.emit_stopping_routine(NPHP_JOIN_VALUES_ADDRESS, block_index, instruction_line);
                self.code_assembler.place_label(joined_label);
            }
            CodeInstruction::JoinParts {
                target_slot,
                part_items,
            } => {
                let record_offset = self.add_parts_record(bytecode_program, part_items);
                let assembler = &mut self.code_assembler;
                assembler.emit_load_effective(
                    RDI_REGISTER,
                    find_cell_field(self.slot_base, target_slot),
                );
                assembler.emit_load_effective(RSI_REGISTER, find_cell_field(self.slot_base, 0));
                assembler.emit_load_address(RDX_REGISTER, record_offset);
                self.emit_stopping_routine(NPHP_JOIN_PARTS_ADDRESS, block_index, instruction_line);
            }
            CodeInstruction::StepSlot {
                variable_slot,
                step_direction,
            } => self.emit_step(
                block_index,
                variable_slot,
                None,
                step_direction,
                instruction_line,
            ),
            CodeInstruction::StepInto {
                target_slot,
                variable_slot,
                step_direction,
            } => self.emit_step(
                block_index,
                variable_slot,
                Some(target_slot),
                step_direction,
                instruction_line,
            ),
            CodeInstruction::RandomInto {
                target_slot,
                minimum_operand: ValueOperand::ConstantValue(minimum_value),
                maximum_operand: ValueOperand::ConstantValue(maximum_value),
            } => {
                if self.is_repeated() {
                    self.emit_random_number(minimum_value, maximum_value);
                } else {
                    let pick_label = self.find_label(self.runtime_labels.pick_number);
                    let assembler = &mut self.code_assembler;
                    assembler.emit_load_constant(RDI_REGISTER, minimum_value);
                    assembler.emit_load_constant(RSI_REGISTER, maximum_value);
                    assembler.emit_call(pick_label);
                }
                self.emit_store_slot(target_slot, RAX_REGISTER);
            }
            CodeInstruction::RandomInto {
                target_slot,
                minimum_operand,
                maximum_operand,
            } => {
                self.emit_call_rule(block_index);
                // The minimum waits on the stack while the maximum is read.
                self.emit_load_argument(
                    bytecode_program,
                    block_index,
                    (minimum_operand, 1, [minimum_operand, maximum_operand]),
                    (operand_lines[0], instruction_line),
                );
                self.code_assembler.emit_push(RAX_REGISTER);
                self.emit_load_argument(
                    bytecode_program,
                    block_index,
                    (maximum_operand, 2, [minimum_operand, maximum_operand]),
                    (operand_lines[1], instruction_line),
                );
                let pick_label = self.find_label(self.runtime_labels.pick_number);
                let assembler = &mut self.code_assembler;
                assembler.emit_register_operation(MOV_OPCODE, RSI_REGISTER, RAX_REGISTER);
                assembler.emit_pop(RDI_REGISTER);
                assembler.emit_call(pick_label);
                self.emit_store_slot(target_slot, RAX_REGISTER);
            }
            CodeInstruction::IncludeFile {
                file_index,
                target_slot,
                include_kind,
                ..
            } => self.emit_include_file(
                (block_index, file_index, include_kind.find_word()),
                target_slot,
                include_kind.is_once(),
                block_labels,
            ),
            CodeInstruction::JumpTo { target_index } => {
                self.code_assembler
                    .emit_jump(instruction_labels[target_index as usize]);
            }
            CodeInstruction::StartCall { function_index } => {
                self.emit_start_call(
                    bytecode_program,
                    block_index,
                    function_index,
                    instruction_line,
                );
            }
            CodeInstruction::PassArgument {
                function_index,
                argument_index,
                argument_operand,
                is_moved,
            } => {
                self.emit_pass_argument(
                    bytecode_program,
                    block_index,
                    (function_index, argument_index, argument_operand),
                    operand_lines[0],
                );
                self.emit_moved_release(argument_operand, is_moved);
            }
            CodeInstruction::FinishCall {
                function_index,
                argument_count,
                target_slot,
                leaves_gap,
            } => self.emit_finish_call(
                bytecode_program,
                block_index,
                (function_index, argument_count, target_slot, leaves_gap),
                instruction_line,
                block_labels,
            ),
            CodeInstruction::ReadByName {
                target_slot,
                name_operand,
                frame_index,
                is_quiet,
                is_taken,
            } => {
                self.emit_operand_address(
                    bytecode_program,
                    RSI_REGISTER,
                    name_operand,
                    block_index,
                    operand_lines[0],
                );
                self.code_assembler.emit_load_effective(
                    RDI_REGISTER,
                    find_cell_field(self.slot_base, target_slot),
                );
                // mov r8d, how it is read: 1 for no warning, 2 to take an
                // array, 4 for the script's own; or xor r8d, r8d
                let read_flags = u8::from(is_quiet)
                    + 2 * u8::from(is_taken)
                    + 4 * u8::from(frame_index == GLOBAL_FRAME);
                if read_flags == 0 {
                    self.code_assembler.emit_bytes(&[0x45, 0x31, 0xC0]);
                } else {
                    self.code_assembler
                        .emit_bytes(&[0x41, 0xB8, read_flags, 0, 0, 0]);
                }
                self.emit_name_call(
                    bytecode_program,
                    (block_index, frame_index, instruction_line),
                    NPHP_READ_BY_NAME_ADDRESS,
                );
            }
            CodeInstruction::WriteByName {
                name_operand,
                source_operand,
                frame_index,
            } => {
                self.emit_operand_address(
                    bytecode_program,
                    RSI_REGISTER,
                    name_operand,
                    block_index,
                    operand_lines[0],
                );
                self.emit_operand_address(
                    bytecode_program,
                    RDI_REGISTER,
                    source_operand,
                    block_index,
                    operand_lines[1],
                );
                self.emit_name_call(
                    bytecode_program,
                    (block_index, frame_index, instruction_line),
                    NPHP_WRITE_BY_NAME_ADDRESS,
                );
            }
            CodeInstruction::LinkByName {
                linked_slot,
                name_operand,
                frame_index,
                is_stored,
                checked_slot,
                own_frame,
            } => {
                self.emit_operand_address(
                    bytecode_program,
                    RSI_REGISTER,
                    name_operand,
                    block_index,
                    operand_lines[0],
                );
                self.code_assembler.emit_load_effective(
                    RDI_REGISTER,
                    find_cell_field(self.slot_base, linked_slot),
                );
                if checked_slot != NO_RESULT_SLOT {
                    self.emit_plain_link(
                        bytecode_program,
                        (block_index, frame_index, instruction_line),
                        [checked_slot, own_frame],
                    );
                    return;
                }
                // mov r8d, 8 to store the reference, else 0
                self.code_assembler
                    .emit_bytes(&[0x41, 0xB8, 8 * u8::from(is_stored), 0, 0, 0]);
                self.emit_name_call(
                    bytecode_program,
                    (block_index, frame_index, instruction_line),
                    NPHP_LINK_BY_NAME_ADDRESS,
                );
            }
            CodeInstruction::ReadGlobal {
                target_slot,
                global_slot,
                is_quiet,
                is_taken,
            } => self.emit_read_global(
                block_index,
                (target_slot, global_slot),
                (is_quiet, is_taken),
            ),
            CodeInstruction::WriteGlobal {
                global_slot,
                source_operand,
            } => {
                let global_field = find_cell_field(SLOTS_FIELD, global_slot);
                let tag_field = find_tag_field(SLOTS_FIELD, global_slot);
                let general_label = self.code_assembler.create_label();
                let done_label = self.code_assembler.create_label();
                if let ValueOperand::SlotValue(source_slot) = source_operand {
                    self.emit_value_check(source_slot, block_index, operand_lines[0]);
                    // A whole number over another.
                    let source_field = find_cell_field(self.slot_base, source_slot);
                    let source_tag = find_tag_field(self.slot_base, source_slot);
                    let assembler = &mut self.code_assembler;
                    assembler.emit_compare_byte(source_tag, INTEGER_TAG);
                    assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
                    assembler.emit_compare_byte(tag_field, INTEGER_TAG);
                    assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
                    assembler.emit_load_memory(RAX_REGISTER, source_field);
                    assembler.emit_store_memory(global_field, RAX_REGISTER);
                    assembler.emit_jump(done_label);
                }
                self.code_assembler.place_label(general_label);
                self.emit_operand_address(
                    bytecode_program,
                    RSI_REGISTER,
                    source_operand,
                    block_index,
                    0,
                );
                let assembler = &mut self.code_assembler;
                assembler.emit_load_effective(RDI_REGISTER, global_field);
                // It may be a variable used with `&`.
                assembler.emit_call_address(NPHP_WRITE_SHARED_ADDRESS);
                assembler.place_label(done_label);
            }
            CodeInstruction::UnsetGlobal { global_slot } => {
                let assembler = &mut self.code_assembler;
                assembler
                    .emit_load_effective(RDI_REGISTER, find_cell_field(SLOTS_FIELD, global_slot));
                assembler.emit_call_address(NPHP_RELEASE_CELL_ADDRESS);
            }
            CodeInstruction::FillGlobal { global_slot } => {
                const _: () = assert!(UNSET_TAG == 0);
                let tag_field = find_tag_field(SLOTS_FIELD, global_slot);
                let assembler = &mut self.code_assembler;
                let done_label = assembler.create_label();
                assembler.emit_compare_byte_zero(tag_field);
                assembler.emit_jump_if(NOT_EQUAL_CONDITION, done_label);
                assembler.emit_store_tag(tag_field, NULL_TAG);
                assembler.place_label(done_label);
            }
            CodeInstruction::ShareGlobal {
                target_slot,
                global_slot,
            } => {
                let target_field = find_cell_field(self.slot_base, target_slot);
                let assembler = &mut self.code_assembler;
                assembler
                    .emit_load_effective(RSI_REGISTER, find_cell_field(SLOTS_FIELD, global_slot));
                assembler.emit_load_effective(RDI_REGISTER, target_field);
                self.emit_stopping_routine(NPHP_SHARE_VALUE_ADDRESS, block_index, instruction_line);
            }
            CodeInstruction::ReadShared {
                target_slot,
                variable_slot,
                frame_index,
                is_quiet,
                is_taken,
            } => self.emit_read_shared(
                block_index,
                (target_slot, variable_slot, frame_index),
                (is_quiet, is_taken),
                self.instruction_index.and_then(|read_index| {
                    let code_block = &bytecode_program.block_items[block_index];
                    code_block.instruction_items.get(read_index + 1).copied()
                }),
            ),
            CodeInstruction::WriteShared {
                variable_slot,
                source_operand,
            } => {
                self.emit_write_shared(
                    bytecode_program,
                    (block_index, operand_lines[0]),
                    variable_slot,
                    source_operand,
                );
            }
            CodeInstruction::ShareSlot {
                target_slot,
                source_slot,
            } => {
                let target_field = find_cell_field(self.slot_base, target_slot);
                let source_field = find_cell_field(self.slot_base, source_slot);
                let assembler = &mut self.code_assembler;
                assembler.emit_load_effective(RSI_REGISTER, source_field);
                assembler.emit_load_effective(RDI_REGISTER, target_field);
                self.emit_stopping_routine(NPHP_SHARE_VALUE_ADDRESS, block_index, instruction_line);
            }
            CodeInstruction::BindResult {
                target_slot,
                source_slot,
                text_index,
            } => {
                let notice_text = text_index.map(|text_index| {
                    let text_bytes = &bytecode_program.text_items[text_index as usize];
                    (self.add_constant(text_bytes), text_bytes.len() as i64)
                });
                let slot_base = self.slot_base;
                let assembler = &mut self.code_assembler;
                if target_slot == NO_RESULT_SLOT {
                    assembler.emit_load_constant(RDI_REGISTER, 0);
                } else {
                    assembler
                        .emit_load_effective(RDI_REGISTER, find_cell_field(slot_base, target_slot));
                }
                assembler
                    .emit_load_effective(RSI_REGISTER, find_cell_field(slot_base, source_slot));
                if let Some((text_offset, _)) = notice_text {
                    assembler.emit_load_address(RDX_REGISTER, text_offset);
                }
                let text_length = notice_text.map_or(0, |(_, text_length)| text_length);
                assembler.emit_load_constant(RCX_REGISTER, text_length);
                self.emit_value_routine(NPHP_BIND_RESULT_ADDRESS, block_index);
            }
            CodeInstruction::AskParameter {
                target_slot,
                callee_slot,
                asked_place,
                asked_use,
            } => {
                let (name_offset, place_number) = match asked_place {
                    AskedPlace::PlaceNumber(place_number) => (None, i64::from(place_number)),
                    AskedPlace::NamedText(text_index) => {
                        let name_bytes = &bytecode_program.text_items[text_index as usize];
                        (Some(self.add_constant(name_bytes)), name_bytes.len() as i64)
                    }
                    AskedPlace::AnyPlace => (None, -1),
                };
                let callee_field = find_cell_field(self.slot_base, callee_slot);
                let assembler = &mut self.code_assembler;
                assembler.emit_load_memory(RDI_REGISTER, callee_field);
                match name_offset {
                    Some(name_offset) => assembler.emit_load_address(RSI_REGISTER, name_offset),
                    None => assembler.emit_load_constant(RSI_REGISTER, 0),
                }
                assembler.emit_load_constant(RDX_REGISTER, place_number);
                assembler.emit_load_constant(RCX_REGISTER, asked_use as i64);
                self.emit_names_routine(NPHP_ASK_PARAMETER_ADDRESS);
                // A question alone has no message.
                if asked_use != AskedUse::GiveAnswer {
                    self.emit_names_check(block_index, instruction_line);
                    self.code_assembler.emit_load_constant(RDX_REGISTER, 0);
                }
                self.emit_store_slot(target_slot, RDX_REGISTER);
            }
            CodeInstruction::ShareSpread {
                array_slot,
                source_slot,
                sharing_source,
            } => {
                let slot_base = self.slot_base;
                let end_label = self.code_assembler.create_label();
                match sharing_source {
                    SharingSource::WrittenText(text_index) => {
                        let sharing_bytes = &bytecode_program.text_items[text_index as usize];
                        let text_offset = self.add_constant(sharing_bytes);
                        let assembler = &mut self.code_assembler;
                        assembler.emit_load_address(RDX_REGISTER, text_offset);
                        assembler.emit_load_constant(RCX_REGISTER, sharing_bytes.len() as i64);
                    }
                    SharingSource::FoundCallee {
                        callee_slot,
                        sharing_way,
                    } => {
                        let callee_field = find_cell_field(slot_base, callee_slot);
                        let assembler = &mut self.code_assembler;
                        assembler.emit_load_memory(RDI_REGISTER, callee_field);
                        assembler.emit_load_constant(RSI_REGISTER, i64::from(sharing_way));
                        self.emit_names_routine(NPHP_FIND_SHARING_ADDRESS);
                        // The bytes' address is in the second register.
                        let assembler = &mut self.code_assembler;
                        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
                        assembler.emit_jump_if(EQUAL_CONDITION, end_label);
                        assembler.emit_register_operation(MOV_OPCODE, RCX_REGISTER, RAX_REGISTER);
                    }
                }
                let assembler = &mut self.code_assembler;
                for (address_register, value_slot) in
                    [(RDI_REGISTER, array_slot), (RSI_REGISTER, source_slot)]
                {
                    if value_slot == NO_RESULT_SLOT {
                        assembler.emit_load_constant(address_register, 0);
                    } else {
                        assembler.emit_load_effective(
                            address_register,
                            find_cell_field(slot_base, value_slot),
                        );
                    }
                }
                self.emit_stopping_routine(
                    NPHP_SHARE_SPREAD_ADDRESS,
                    block_index,
                    instruction_line,
                );
                self.code_assembler.place_label(end_label);
            }
            CodeInstruction::StartSharedWalk {
                list_slot,
                walked_slot,
            } => {
                self.code_assembler
                    .emit_load_effective(RDI_REGISTER, find_cell_field(self.slot_base, list_slot));
                self.code_assembler.emit_load_effective(
                    RSI_REGISTER,
                    find_cell_field(self.slot_base, walked_slot),
                );
                self.emit_stopping_routine(
                    NPHP_START_SHARED_WALK_ADDRESS,
                    block_index,
                    instruction_line,
                );
            }
            CodeInstruction::WalkShared {
                list_slot,
                walked_slot,
                value_slot,
                key_slot,
                target_index,
            } => {
                let assembler = &mut self.code_assembler;
                assembler.emit_load_effective(
                    RCX_REGISTER,
                    find_cell_field(self.slot_base, walked_slot),
                );
                assembler
                    .emit_load_effective(RDI_REGISTER, find_cell_field(self.slot_base, list_slot));
                assembler
                    .emit_load_effective(RSI_REGISTER, find_cell_field(self.slot_base, value_slot));
                if key_slot == NO_RESULT_SLOT {
                    assembler.emit_load_constant(RDX_REGISTER, 0);
                } else {
                    assembler.emit_load_effective(
                        RDX_REGISTER,
                        find_cell_field(self.slot_base, key_slot),
                    );
                }
                self.emit_stopping_routine(NPHP_WALK_SHARED_ADDRESS, block_index, instruction_line);
                // The record's cell has no value once there is no turn.
                let assembler = &mut self.code_assembler;
                assembler
                    .emit_compare_byte(find_tag_field(self.slot_base, list_slot + 1), INTEGER_TAG);
                assembler.emit_jump_if(EQUAL_CONDITION, instruction_labels[target_index as usize]);
            }
            CodeInstruction::StartPlainWalk {
                list_slot,
                walked_slot,
                plain_slot,
                read_slots,
                target_index,
            } => {
                let slot_base = self.slot_base;
                let assembler = &mut self.code_assembler;
                let walk_label = instruction_labels[target_index as usize];
                for read_slot in read_slots
                    .into_iter()
                    .take_while(|&slot| slot != NO_RESULT_SLOT)
                {
                    assembler.emit_load_byte(RAX_REGISTER, find_tag_field(slot_base, read_slot));
                    assembler.emit_bytes(&[0x83, 0xE8, INTEGER_TAG]); // sub eax, imm8
                    assembler
                        .emit_compare_constant(RAX_REGISTER, i32::from(FLOAT_TAG - INTEGER_TAG));
                    assembler.emit_jump_if(ABOVE_CONDITION, walk_label);
                }
                for (address_register, cell_slot) in [
                    (RDI_REGISTER, list_slot),
                    (RSI_REGISTER, walked_slot),
                    (RDX_REGISTER, plain_slot),
                ] {
                    assembler.emit_load_effective(
                        address_register,
                        find_cell_field(slot_base, cell_slot),
                    );
                }
                assembler.emit_call_address(NPHP_START_PLAIN_WALK_ADDRESS);
                assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
                assembler.emit_jump_if(EQUAL_CONDITION, walk_label);
            }
            CodeInstruction::TurnPlainWalk {
                list_slot,
                walked_slot,
                value_slot,
                plain_slot,
                target_index,
            } => {
                let slot_base = self.slot_base;
                let plain_field = find_cell_field(slot_base, plain_slot);
                let plain_tag = find_tag_field(slot_base, plain_slot);
                let list_field = find_cell_field(slot_base, list_slot);
                let assembler = &mut self.code_assembler;
                // The number to the element at the place in `list_slot`.
                assembler.emit_load_memory(RSI_REGISTER, list_field);
                assembler.emit_load_memory(RAX_REGISTER, find_cell_field(slot_base, walked_slot));
                assembler.emit_load_memory(RCX_REGISTER, plain_field);
                assembler.emit_load_byte(RDI_REGISTER, plain_tag);
                native_arrays::emit_walked_place(assembler);
                assembler.emit_base_operation(
                    native_arrays::STORE_WORD,
                    RCX_REGISTER,
                    RDX_REGISTER,
                    0,
                );
                assembler.emit_base_operation(
                    native_arrays::STORE_WORD,
                    RDI_REGISTER,
                    RDX_REGISTER,
                    CELL_TAG_OFFSET as u8,
                );
                // On to the next one, when there is one and it is a number.
                let end_label = assembler.create_label();
                native_arrays::emit_next_place(assembler, end_label);
                assembler.emit_base_operation(
                    native_arrays::LOAD_WORD,
                    RDI_REGISTER,
                    RDX_REGISTER,
                    NEXT_TAG_PLACE,
                );
                assembler.emit_register_operation(MOV_OPCODE, RAX_REGISTER, RDI_REGISTER);
                assembler.emit_add_constant(RAX_REGISTER, i32::from(INTEGER_TAG), true);
                assembler.emit_compare_constant(RAX_REGISTER, i32::from(FLOAT_TAG - INTEGER_TAG));
                assembler.emit_jump_if(ABOVE_CONDITION, end_label);
                assembler.emit_base_operation(
                    native_arrays::LOAD_WORD,
                    RCX_REGISTER,
                    RDX_REGISTER,
                    CELL_SIZE as u8,
                );
                assembler.emit_store_memory(list_field, RSI_REGISTER);
                assembler.emit_store_memory(plain_field, RCX_REGISTER);
                assembler.emit_store_memory(plain_tag, RDI_REGISTER);
                assembler.emit_jump(instruction_labels[target_index as usize]);
                assembler.place_label(end_label);
                for (address_register, cell_slot) in [
                    (RDI_REGISTER, list_slot),
                    (RSI_REGISTER, walked_slot),
                    (RDX_REGISTER, value_slot),
                ] {
                    assembler.emit_load_effective(
                        address_register,
                        find_cell_field(slot_base, cell_slot),
                    );
                }
                self.emit_stopping_routine(
                    NPHP_END_PLAIN_WALK_ADDRESS,
                    block_index,
                    instruction_line,
                );
            }
            CodeInstruction::EndSharedWalk { list_slot } => {
                self.code_assembler
                    .emit_load_effective(RDI_REGISTER, find_cell_field(self.slot_base, list_slot));
                self.emit_value_routine(NPHP_END_SHARED_WALK_ADDRESS, block_index);
            }
            CodeInstruction::UseClosure {
                target_slot,
                closure_step,
            } => self.emit_closure_step((block_index, instruction_line), target_slot, closure_step),
            CodeInstruction::ListGlobals { target_slot } => {
                self.code_assembler.emit_load_effective(
                    RDI_REGISTER,
                    find_cell_field(self.slot_base, target_slot),
                );
                self.emit_name_call(
                    bytecode_program,
                    (block_index, GLOBAL_FRAME, instruction_line),
                    NPHP_LIST_GLOBALS_ADDRESS,
                );
            }
            CodeInstruction::UseScope {
                target_slot,
                scope_use,
                argument_slot,
                argument_count,
                frame_index,
            } => {
                let slot_base = self.slot_base;
                let mut use_number = scope_use as u32;
                if scope_use == ScopeUse::ExtractArray && self.is_strict_place(block_index) {
                    use_number |= STRICT_SCOPE_USE as u32;
                }
                let assembler = &mut self.code_assembler;
                assembler
                    .emit_load_effective(RDI_REGISTER, find_cell_field(slot_base, target_slot));
                assembler
                    .emit_load_effective(RSI_REGISTER, find_cell_field(slot_base, argument_slot));
                assembler.emit_load_extended_constant(0, argument_count);
                assembler.emit_load_extended_constant(1, use_number);
                self.emit_name_call(
                    bytecode_program,
                    (block_index, frame_index, instruction_line),
                    NPHP_USE_SCOPE_ADDRESS,
                );
            }
            CodeInstruction::CompactSlot {
                target_slot,
                variable_slot,
                name_operand,
            } => {
                self.emit_operand_address(
                    bytecode_program,
                    RSI_REGISTER,
                    name_operand,
                    block_index,
                    0,
                );
                let slot_base = self.slot_base;
                let assembler = &mut self.code_assembler;
                assembler
                    .emit_load_effective(RDI_REGISTER, find_cell_field(slot_base, target_slot));
                assembler
                    .emit_load_effective(RDX_REGISTER, find_cell_field(slot_base, variable_slot));
                self.emit_names_routine(NPHP_COMPACT_SLOT_ADDRESS);
                self.emit_names_check(block_index, instruction_line);
            }
            CodeInstruction::FindFunction {
                target_slot,
                name_operand,
                find_kind,
            } => {
                self.emit_operand_address(
                    bytecode_program,
                    RDI_REGISTER,
                    name_operand,
                    block_index,
                    operand_lines[0],
                );
                self.emit_find_function(bytecode_program, find_kind as u8);
                self.emit_names_check(block_index, instruction_line);
                self.emit_store_slot(target_slot, RDX_REGISTER);
            }
            CodeInstruction::CheckFunction {
                target_slot,
                checked_operand,
                find_kind,
            } => {
                if find_kind == FindKind::ExistsCheck {
                    self.emit_call_rule(block_index);
                }
                self.emit_operand_address(
                    bytecode_program,
                    RDI_REGISTER,
                    checked_operand,
                    block_index,
                    operand_lines[0],
                );
                self.emit_find_function(bytecode_program, find_kind as u8);
                self.emit_names_check(block_index, instruction_line);
                self.code_assembler
                    .emit_register_operation(MOV_OPCODE, RAX_REGISTER, RDX_REGISTER);
                self.emit_store_boolean(target_slot);
            }
            CodeInstruction::CallFound {
                target_slot,
                callee_slot,
                argument_slot,
                argument_count,
            } => {
                // A function on numbers asks for it only on its slow way
                // ([`Self::emit_number_call`]).
                if !self
                    .own_callee
                    .is_some_and(|own_number| is_number_function(own_number, argument_count))
                {
                    self.emit_call_rule(block_index);
                }
                if let Some(own_number) = self.own_callee {
                    self.emit_own_call(
                        bytecode_program,
                        (block_index, instruction_line),
                        own_number,
                        target_slot,
                        (argument_slot, argument_count),
                    );
                    return;
                }
                let call_found_label = *self
                    .call_found_label
                    .get_or_insert_with(|| self.code_assembler.create_label());
                let assembler = &mut self.code_assembler;
                assembler
                    .emit_load_memory(RAX_REGISTER, find_cell_field(self.slot_base, callee_slot));
                assembler.emit_load_effective(
                    RSI_REGISTER,
                    find_cell_field(self.slot_base, argument_slot),
                );
                assembler.emit_load_constant(RDX_REGISTER, i64::from(argument_count));
                assembler.emit_call(call_found_label);
                let found_record = self.add_found_record(
                    (block_index, instruction_line),
                    (callee_slot, argument_slot, argument_count),
                );
                self.add_trace_entry(FOUND_KIND, found_record);
                self.emit_names_check(block_index, instruction_line);
                self.emit_array_release(
                    (argument_slot, argument_count),
                    (RAX_REGISTER, RAX_REGISTER),
                );
                self.emit_take_return(target_slot);
            }
            CodeInstruction::FillParameter {
                parameter_slot,
                default_operand,
            } => self.emit_fill_parameter(
                bytecode_program,
                block_index,
                parameter_slot,
                default_operand,
            ),
            CodeInstruction::StartDefault {
                parameter_slot,
                cache_index,
                is_left_out,
                target_index,
            } => {
                // A value the call gave, or one kept from the first time.
                let cache_field = self.constant_field + CELL_SIZE * (1 + cache_index);
                let target_label = instruction_labels[target_index as usize];
                let slot_base = self.slot_base;
                let assembler = &mut self.code_assembler;
                let first_label = assembler.create_label();
                if !is_left_out {
                    assembler
                        .emit_compare_byte(find_tag_field(slot_base, parameter_slot), UNSET_TAG);
                    assembler.emit_jump_if(NOT_EQUAL_CONDITION, target_label);
                }
                assembler.emit_compare_byte(cache_field + CELL_TAG_OFFSET, UNSET_TAG);
                assembler.emit_jump_if(EQUAL_CONDITION, first_label);
                assembler.emit_load_memory(RAX_REGISTER, cache_field);
                assembler.emit_load_memory(RCX_REGISTER, cache_field + CELL_TAG_OFFSET);
                if is_left_out {
                    self.emit_pair_release(parameter_slot, (RAX_REGISTER, RCX_REGISTER));
                }
                let assembler = &mut self.code_assembler;
                assembler
                    .emit_store_memory(find_cell_field(slot_base, parameter_slot), RAX_REGISTER);
                assembler
                    .emit_store_memory(find_tag_field(slot_base, parameter_slot), RCX_REGISTER);
                assembler.emit_jump(target_label);
                assembler.place_label(first_label);
            }
            CodeInstruction::KeepDefault {
                parameter_slot,
                cache_index,
            } => {
                // Not a string or an array, whose uses are counted.
                let cache_field = self.constant_field + CELL_SIZE * (1 + cache_index);
                let slot_base = self.slot_base;
                let assembler = &mut self.code_assembler;
                let counted_label = assembler.create_label();
                assembler.emit_compare_byte(find_tag_field(slot_base, parameter_slot), TEXT_TAG);
                assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, counted_label);
                assembler
                    .emit_load_memory(RAX_REGISTER, find_cell_field(slot_base, parameter_slot));
                assembler.emit_load_memory(RCX_REGISTER, find_tag_field(slot_base, parameter_slot));
                assembler.emit_store_memory(cache_field, RAX_REGISTER);
                assembler.emit_store_memory(cache_field + CELL_TAG_OFFSET, RCX_REGISTER);
                assembler.place_label(counted_label);
            }
            CodeInstruction::CheckName {
                callee_slot,
                named_index,
                name_index,
            } => {
                let list_offset = self.find_name_list(bytecode_program, named_index);
                let table_offset = self.find_function_table(bytecode_program);
                let assembler = &mut self.code_assembler;
                assembler
                    .emit_load_memory(RDI_REGISTER, find_cell_field(self.slot_base, callee_slot));
                assembler.emit_load_address(RSI_REGISTER, list_offset);
                assembler.emit_load_constant(RDX_REGISTER, i64::from(name_index));
                assembler.emit_load_address(RCX_REGISTER, table_offset);
                self.emit_names_routine(NPHP_CHECK_NAME_ADDRESS);
                self.emit_names_check(block_index, instruction_line);
            }
            CodeInstruction::CallNamed {
                target_slot,
                callee_slot,
                argument_slot,
                named_index,
            } => self.emit_named_call(
                bytecode_program,
                (block_index, instruction_line, operand_lines[0]),
                (target_slot, callee_slot, argument_slot),
                named_index,
            ),
            CodeInstruction::StopName {
                name_index,
                is_repeated,
            } => {
                let ScriptConstant::TextBytes(name_bytes) =
                    &bytecode_program.constant_items[name_index as usize]
                else {
                    unreachable!("a parameter's name is a string")
                };
                let name_failure = if is_repeated {
                    FunctionFailure::RepeatedParameter(name_bytes)
                } else {
                    FunctionFailure::UnknownParameter(name_bytes)
                };
                let mut error_message = String::new();
                let _ = name_failure.write_message(&mut error_message);
                let stub_label = self.add_static_stub(
                    (block_index, instruction_line),
                    (ThrownClass::Error as u8, 0),
                    &error_message,
                    "",
                );
                self.code_assembler.emit_jump(stub_label);
            }
            CodeInstruction::CheckType {
                target_slot,
                source_operand,
                type_set,
                strict_rule,
                is_moved,
                function_index,
                parameter_index,
            } => {
                let record_offset = self.add_type_record(
                    (block_index, instruction_line),
                    (u32::from(type_set.find_number()), strict_rule as u32),
                    (function_index, parameter_index),
                );
                self.emit_type_check(
                    bytecode_program,
                    (block_index, instruction_line, operand_lines[0]),
                    (target_slot, source_operand, is_moved),
                    (type_set, strict_rule, record_offset),
                );
            }
            CodeInstruction::CheckGiven {
                function_index,
                parameter_index,
            } => {
                let given_label = self.code_assembler.create_label();
                let parameter_tag = find_tag_field(self.slot_base, parameter_index);
                let assembler = &mut self.code_assembler;
                assembler.emit_compare_byte(parameter_tag, UNSET_TAG);
                assembler.emit_jump_if(NOT_EQUAL_CONDITION, given_label);
                // As a check of a type: how many values the function needs
                // for the types, and how many parameters it has.
                let required_count =
                    bytecode_program.find_required_count(self.script_program, function_index);
                let parameter_count =
                    bytecode_program.find_parameter_count(self.script_program, function_index);
                let record_offset = self.add_type_record(
                    (block_index, instruction_line),
                    (required_count, parameter_count),
                    (function_index, parameter_index),
                );
                let place_offset = self.add_place_record(block_index, instruction_line);
                let stub_label = self.add_error_stub(StubKind::StopReport {
                    message_item: None,
                    message_flags: MARKED_MESSAGE,
                    place_offset,
                });
                let assembler = &mut self.code_assembler;
                assembler.emit_load_address(RDI_REGISTER, record_offset);
                assembler.emit_register_operation(MOV_OPCODE, RSI_REGISTER, RBP_REGISTER);
                assembler.emit_call_address(NPHP_REFUSE_FEW_ADDRESS);
                assembler.emit_jump(stub_label);
                assembler.place_label(given_label);
                self.uses_types_runtime = true;
            }
            // The return address is still the call's: the function's block
            // ends the call.
            CodeInstruction::EnterBody { function_index } => {
                let function_block = bytecode_program.function_block_items[function_index as usize]
                    .expect("a function with a frame has a block");
                self.code_assembler.emit_jump(block_labels[function_block]);
            }
            CodeInstruction::StopReturn {
                function_index,
                returned_type,
            } => {
                let mut error_message = String::new();
                let _ = write_type_refusal(
                    self.script_program.function_items[function_index as usize]
                        .function_name
                        .as_bytes(),
                    RefusedValue::ReturnedValue,
                    (returned_type, "none"),
                    &mut error_message,
                );
                let stub_label = self.add_static_stub(
                    (block_index, instruction_line),
                    (ThrownClass::TypeError as u8, 0),
                    &error_message,
                    "",
                );
                self.code_assembler.emit_jump(stub_label);
            }
            CodeInstruction::StopMissing {
                function_index,
                argument_count,
                parameter_index,
            } => self.emit_missing_stop(
                bytecode_program,
                block_index,
                (function_index, argument_count, Some(parameter_index)),
                instruction_line,
            ),
            CodeInstruction::ReturnFromFile { return_operand } => {
                // The file's variables stay: a copy of the value.
                self.emit_operand_address(
                    bytecode_program,
                    RSI_REGISTER,
                    return_operand,
                    block_index,
                    operand_lines[0],
                );
                let assembler = &mut self.code_assembler;
                assembler.emit_load_effective(RDI_REGISTER, RETURN_CELL_FIELD);
                assembler.emit_call_address(NPHP_COPY_VALUE_ADDRESS);
                assembler.emit_jump(self.function_end_label);
            }
            CodeInstruction::IncludePath {
                target_slot,
                path_operand,
                frame_index,
                line_number,
                include_kind,
                // The block knows its file.
                file_index: _,
            } => self.emit_arriving_code(
                bytecode_program,
                (block_index, frame_index, line_number, operand_lines[0]),
                (target_slot, path_operand),
                include_kind.find_number(),
            ),
            CodeInstruction::EvalCode {
                target_slot,
                code_operand,
                frame_index,
                line_number,
                // The block knows its file.
                file_index: _,
            } => self.emit_arriving_code(
                bytecode_program,
                (block_index, frame_index, line_number, operand_lines[0]),
                (target_slot, code_operand),
                0,
            ),
            CodeInstruction::ReadConstant {
                target_slot,
                name_operand,
                cache_index,
            } => self.emit_read_constant(
                bytecode_program,
                block_index,
                (target_slot, name_operand, cache_index),
                instruction_line,
            ),
            CodeInstruction::CountArguments {
                target_slot,
                frame_index,
            } => {
                let Some(count_slot) =
                    bytecode_program.frame_items[frame_index as usize].argument_list_slot
                else {
                    self.emit_context_failure(block_index, ("func_num_args", ""), instruction_line);
                    return;
                };
                self.code_assembler
                    .emit_load_memory(RAX_REGISTER, find_cell_field(self.slot_base, count_slot));
                self.emit_store_slot(target_slot, RAX_REGISTER);
            }
            CodeInstruction::ListArguments {
                target_slot,
                frame_index,
                first_position,
                keeps_references,
            } => {
                let frame_layout = &bytecode_program.frame_items[frame_index as usize];
                let (Some(count_slot), Some(function_index)) =
                    (frame_layout.argument_list_slot, frame_layout.function_index)
                else {
                    self.emit_context_failure(block_index, ("func_get_args", ""), instruction_line);
                    return;
                };
                let parameter_count = bytecode_program
                    .find_parameter_count(self.script_program, function_index as u32);
                let assembler = &mut self.code_assembler;
                assembler.emit_load_effective(
                    RDI_REGISTER,
                    find_cell_field(self.slot_base, target_slot),
                );
                assembler.emit_load_constant(RSI_REGISTER, i64::from(first_position));
                assembler.emit_load_effective(RDX_REGISTER, find_cell_field(self.slot_base, 0));
                assembler.emit_load_constant(
                    RCX_REGISTER,
                    i64::from(parameter_count) | i64::from(keeps_references) << 32,
                );
                assembler.emit_load_extended_constant(0, count_slot);
                self.emit_names_routine(NPHP_LIST_ARGUMENTS_ADDRESS);
                self.emit_names_check(block_index, instruction_line);
            }
            CodeInstruction::ReadArgument {
                target_slot,
                position_operand,
                frame_index,
            } => {
                self.emit_call_rule(block_index);
                let frame_layout = &bytecode_program.frame_items[frame_index as usize];
                let (Some(count_slot), Some(function_index)) =
                    (frame_layout.argument_list_slot, frame_layout.function_index)
                else {
                    // A position worked out is not shown.
                    let position_text = match position_operand {
                        ValueOperand::ConstantValue(position_number) => position_number.to_string(),
                        _ => String::new(),
                    };
                    self.emit_context_failure(
                        block_index,
                        ("func_get_arg", &position_text),
                        instruction_line,
                    );
                    return;
                };
                let parameter_count = bytecode_program
                    .find_parameter_count(self.script_program, function_index as u32);
                let done_label = self.code_assembler.create_label();
                if let ValueOperand::ConstantValue(argument_position) = position_operand
                    && (0..i64::from(parameter_count)).contains(&argument_position)
                {
                    self.emit_parameter_read(
                        target_slot,
                        (count_slot, argument_position as u32),
                        done_label,
                    );
                }
                self.emit_operand_address(
                    bytecode_program,
                    RSI_REGISTER,
                    position_operand,
                    block_index,
                    operand_lines[0],
                );
                let assembler = &mut self.code_assembler;
                assembler.emit_load_effective(
                    RDI_REGISTER,
                    find_cell_field(self.slot_base, target_slot),
                );
                assembler.emit_load_effective(RDX_REGISTER, find_cell_field(self.slot_base, 0));
                assembler.emit_load_constant(RCX_REGISTER, i64::from(parameter_count));
                assembler.emit_load_extended_constant(0, count_slot);
                self.emit_names_routine(NPHP_READ_ARGUMENT_AT_ADDRESS);
                self.emit_names_check(block_index, instruction_line);
                self.code_assembler.place_label(done_label);
            }
            CodeInstruction::JumpIfLess {
                left_operand,
                right_operand,
                target_index,
            } => {
                let target_label = instruction_labels[target_index as usize];
                let general_label = self.code_assembler.create_label();
                let done_label = self.code_assembler.create_label();
                let has_literal = matches!(left_operand, ValueOperand::ConstantItem(_))
                    || matches!(right_operand, ValueOperand::ConstantItem(_));
                // Two whole numbers: compared here.
                self.emit_integer_check(left_operand, general_label);
                self.emit_integer_check(right_operand, general_label);
                if has_literal {
                    self.code_assembler.emit_jump(general_label);
                } else {
                    self.emit_load_integer(RAX_REGISTER, left_operand);
                    match right_operand {
                        ValueOperand::ConstantValue(constant_value)
                            if i32::try_from(constant_value).is_ok() =>
                        {
                            self.code_assembler
                                .emit_compare_constant(RAX_REGISTER, constant_value as i32);
                        }
                        _ => {
                            self.emit_load_integer(RCX_REGISTER, right_operand);
                            self.code_assembler.emit_register_operation(
                                CMP_OPCODE,
                                RAX_REGISTER,
                                RCX_REGISTER,
                            );
                        }
                    }
                    self.code_assembler
                        .emit_jump_if(LESS_CONDITION, target_label);
                    // Any other types: out of the way.
                    self.code_assembler.begin_cold_code();
                }
                // Any other types: PHP's comparison, in the runtime.
                self.code_assembler.place_label(general_label);
                self.emit_operand_address(
                    bytecode_program,
                    RDI_REGISTER,
                    left_operand,
                    block_index,
                    operand_lines[0],
                );
                self.emit_operand_address(
                    bytecode_program,
                    RSI_REGISTER,
                    right_operand,
                    block_index,
                    operand_lines[1],
                );
                self.emit_value_routine(NPHP_COMPARE_VALUES_ADDRESS, block_index);
                let assembler = &mut self.code_assembler;
                assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
                assembler.emit_jump_if(SIGN_CONDITION, target_label);
                if !has_literal {
                    assembler.emit_jump(done_label);
                    assembler.end_cold_code();
                }
                assembler.place_label(done_label);
            }
        }
    }

    /// What the runtime asks of the program itself, stored when it starts:
    /// the script's own scope, for `$GLOBALS`, and the files it carries,
    /// for `get_included_files`. A program that can't ask has none.
    fn emit_scope_links(&mut self, bytecode_program: &BytecodeProgram) {
        if bytecode_program.frame_items[0].name_store_slot.is_some() {
            let table_offset = self.find_name_table(bytecode_program, 0);
            let assembler = &mut self.code_assembler;
            assembler.emit_load_effective(RAX_REGISTER, SLOTS_FIELD);
            assembler.emit_store_memory(GLOBAL_BASE_FIELD, RAX_REGISTER);
            assembler.emit_load_address(RAX_REGISTER, table_offset);
            assembler.emit_store_memory(GLOBAL_TABLE_FIELD, RAX_REGISTER);
        }
        let global_use = [
            (bytecode_program.reaches_globals, REACHES_GLOBALS_USE),
            (self.script_program.links_globals, LINKS_GLOBALS_USE),
            (self.script_program.keeps_files, MAKES_REFERENCES_USE),
        ]
        .into_iter()
        .filter(|&(is_so, _)| is_so)
        .map(|(_, use_bit)| use_bit)
        .sum::<u64>();
        if self.script_program.uses_eval && global_use != 0 {
            let assembler = &mut self.code_assembler;
            assembler.emit_load_constant(RAX_REGISTER, global_use as i64);
            assembler.emit_store_memory(GLOBAL_USE_FIELD, RAX_REGISTER);
        }
        // A function of an extension may call one by its name too.
        let calls_found = self.call_found_label.is_some()
            || bytecode_program
                .block_items
                .iter()
                .flat_map(|code_block| &code_block.instruction_items)
                .any(|code_instruction| {
                    matches!(
                        code_instruction,
                        CodeInstruction::CallFound { .. }
                            | CodeInstruction::EvalCode { .. }
                            | CodeInstruction::IncludePath { .. }
                    )
                });
        if calls_found {
            let include_table =
                create_include_table(&self.site_part_items, &self.include_place_items);
            let include_offset = self.add_constant(&include_table);
            let assembler = &mut self.code_assembler;
            assembler.emit_load_address(RAX_REGISTER, include_offset);
            assembler.emit_store_memory(INCLUDE_TABLE_FIELD, RAX_REGISTER);
            assembler.emit_load_effective(RAX_REGISTER, self.include_field);
            assembler.emit_store_memory(INCLUDE_MARKS_FIELD, RAX_REGISTER);
        }
    }

    /// `target = $GLOBALS['name']` of a variable the script names; with
    /// `is_taken` an array is moved, and the variable has `[]`.
    fn emit_read_global(
        &mut self,
        block_index: usize,
        (target_slot, global_slot): (u32, u32),
        (is_quiet, is_taken): (bool, bool),
    ) {
        let global_field = find_cell_field(SLOTS_FIELD, global_slot);
        let tag_field = find_tag_field(SLOTS_FIELD, global_slot);
        let assembler = &mut self.code_assembler;
        let general_label = assembler.create_label();
        let unset_label = assembler.create_label();
        let done_label = assembler.create_label();
        assembler.emit_compare_byte(tag_field, INTEGER_TAG);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
        assembler.emit_load_memory(RAX_REGISTER, global_field);
        self.emit_store_slot(target_slot, RAX_REGISTER);
        let assembler = &mut self.code_assembler;
        assembler.emit_jump(done_label);
        assembler.place_label(general_label);
        assembler.emit_compare_byte(tag_field, UNSET_TAG);
        assembler.emit_jump_if(EQUAL_CONDITION, unset_label);
        assembler.emit_load_effective(RSI_REGISTER, global_field);
        assembler.emit_load_effective(RDI_REGISTER, find_cell_field(self.slot_base, target_slot));
        assembler.emit_load_constant(RDX_REGISTER, i64::from(is_taken));
        // It may be a variable used with `&`.
        assembler.emit_call_address(NPHP_READ_SHARED_ADDRESS);
        assembler.emit_jump(done_label);
        assembler.place_label(unset_label);
        if !is_quiet {
            let variable_name = self
                .script_program
                .variable_names
                .find_name(global_slot as usize)
                .unwrap_or_default();
            let mut error_message = String::new();
            let _ = NameFailure::UnsetGlobal(variable_name.as_bytes())
                .write_message(&mut error_message);
            let text_offset = self.add_shared_text(error_message.as_bytes());
            let assembler = &mut self.code_assembler;
            assembler.emit_load_constant(RDI_REGISTER, E_WARNING);
            assembler.emit_load_address(RSI_REGISTER, text_offset);
            assembler.emit_load_constant(RDX_REGISTER, error_message.len() as i64);
            self.emit_value_routine(NPHP_GIVE_NOTICE_ADDRESS, block_index);
        }
        // An error handler still finds what the variable held.
        self.code_assembler.emit_load_constant(RAX_REGISTER, 0);
        self.emit_release_check(target_slot, RAX_REGISTER);
        self.code_assembler
            .emit_store_tag(find_tag_field(self.slot_base, target_slot), NULL_TAG);
        self.code_assembler.place_label(done_label);
    }

    /// What the routines for a variable with no value read
    /// ([`emit_missing_routine`]): its warning and the record of the place.
    fn add_read_record(
        &mut self,
        block_index: usize,
        (variable_slot, frame_index): (u32, u32),
    ) -> u32 {
        let place_offset = self.add_place_record(block_index, self.current_line);
        let mut error_message = String::new();
        let variable_name = self.find_variable_name(variable_slot);
        let name_failure = match frame_index {
            GLOBAL_FRAME => NameFailure::UnsetGlobal(variable_name.as_bytes()),
            _ => NameFailure::UnsetName(variable_name.as_bytes()),
        };
        let _ = name_failure.write_message(&mut error_message);
        let text_offset = self.add_shared_text(error_message.as_bytes());
        let record_offset = self.add_constant(&text_offset.to_le_bytes());
        self.add_constant(&(error_message.len() as u32).to_le_bytes());
        self.add_constant(&place_offset.to_le_bytes());
        record_offset
    }

    /// `$name` of a variable used with `&`: what its reference holds, when
    /// it has one.
    fn emit_read_shared(
        &mut self,
        block_index: usize,
        (target_slot, variable_slot, frame_index): (u32, u32, u32),
        (is_quiet, is_taken): (bool, bool),
        change_step: Option<CodeInstruction>,
    ) {
        let variable_field = find_cell_field(self.slot_base, variable_slot);
        let tag_field = find_tag_field(self.slot_base, variable_slot);
        let target_field = find_cell_field(self.slot_base, target_slot);
        let target_tag = find_tag_field(self.slot_base, target_slot);
        // `$list += 5` stops the script, and what runs at its end still
        // finds the list: it is taken when an array is added.
        let added_slot = change_step.map_or(Some(NO_RESULT_SLOT), find_added_slot);
        let may_take = is_taken && added_slot != Some(NO_RESULT_SLOT);
        // Where it runs once, the routine alone takes less code.
        let is_repeated = self.is_repeated();
        if !is_repeated && !is_quiet && !may_take {
            let record_offset = self.add_read_record(block_index, (variable_slot, frame_index));
            let read_label = *self
                .read_item
                .get_or_insert_with(|| self.code_assembler.create_label());
            let assembler = &mut self.code_assembler;
            assembler.emit_load_effective(RSI_REGISTER, variable_field);
            assembler.emit_load_effective(RDI_REGISTER, target_field);
            assembler.emit_load_extended_address(PLACE_EXTENDED_INDEX, record_offset);
            assembler.emit_call(read_label);
            return;
        }
        let assembler = &mut self.code_assembler;
        let unset_label = assembler.create_label();
        let done_label = assembler.create_label();
        let routine_label = assembler.create_label();
        if is_repeated {
            // A reference's value that is no string or array: copied here.
            let general_label = assembler.create_label();
            assembler.emit_compare_byte(tag_field, crate::native_layout::REFERENCE_TAG);
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
            assembler.emit_load_memory(RDX_REGISTER, variable_field);
            assembler.emit_base_operation(
                native_arrays::LOAD_WORD,
                RCX_REGISTER,
                RDX_REGISTER,
                HELD_TAG_PLACE,
            );
            assembler.emit_compare_constant(RCX_REGISTER, i32::from(FLOAT_TAG));
            assembler.emit_jump_if(ABOVE_CONDITION, general_label);
            assembler.emit_compare_byte(target_tag, FLOAT_TAG);
            assembler.emit_jump_if(ABOVE_CONDITION, general_label);
            assembler.emit_base_operation(
                native_arrays::LOAD_WORD,
                RAX_REGISTER,
                RDX_REGISTER,
                HELD_VALUE_PLACE,
            );
            assembler.emit_store_memory(target_field, RAX_REGISTER);
            assembler.emit_store_memory(target_tag, RCX_REGISTER);
            assembler.begin_cold_code();
            assembler.place_label(general_label);
        }
        assembler.emit_compare_byte(tag_field, UNSET_TAG);
        assembler.emit_jump_if(EQUAL_CONDITION, unset_label);
        if is_repeated {
            // The value of a variable that is none, over one of no string.
            assembler.emit_load_memory(RCX_REGISTER, tag_field);
            assembler.emit_compare_constant(RCX_REGISTER, i32::from(FLOAT_TAG));
            assembler.emit_jump_if(ABOVE_CONDITION, routine_label);
            assembler.emit_compare_byte(target_tag, FLOAT_TAG);
            assembler.emit_jump_if(ABOVE_CONDITION, routine_label);
            assembler.emit_load_memory(RAX_REGISTER, variable_field);
            assembler.emit_store_memory(target_field, RAX_REGISTER);
            assembler.emit_store_memory(target_tag, RCX_REGISTER);
            assembler.emit_jump(done_label);
        }
        assembler.place_label(routine_label);
        assembler.emit_load_effective(RSI_REGISTER, variable_field);
        assembler.emit_load_effective(RDI_REGISTER, target_field);
        assembler.emit_load_constant(RDX_REGISTER, 0);
        if may_take {
            let kept_label = assembler.create_label();
            if let Some(added_slot) = added_slot {
                let added_field = find_tag_field(self.slot_base, added_slot);
                assembler.emit_compare_byte(added_field, ARRAY_TAG);
                assembler.emit_jump_if(NOT_EQUAL_CONDITION, kept_label);
            }
            assembler.emit_load_constant(RDX_REGISTER, 1);
            assembler.place_label(kept_label);
        }
        assembler.emit_call_address(NPHP_READ_SHARED_ADDRESS);
        if is_repeated {
            assembler.emit_jump(done_label);
        } else {
            assembler.begin_cold_code();
        }
        assembler.place_label(unset_label);
        if !is_quiet {
            let record_offset = self.add_read_record(block_index, (variable_slot, frame_index));
            let missing_label = *self
                .missing_item
                .get_or_insert_with(|| self.code_assembler.create_label());
            let assembler = &mut self.code_assembler;
            assembler.emit_load_effective(RDI_REGISTER, target_field);
            assembler.emit_load_extended_address(PLACE_EXTENDED_INDEX, record_offset);
            assembler.emit_call(missing_label);
            assembler.emit_jump(done_label);
            assembler.end_cold_code();
            assembler.place_label(done_label);
            return;
        }
        // An error handler still finds what the variable held.
        self.code_assembler.emit_load_constant(RAX_REGISTER, 0);
        self.emit_release_check(target_slot, RAX_REGISTER);
        self.code_assembler
            .emit_store_tag(find_tag_field(self.slot_base, target_slot), NULL_TAG);
        let assembler = &mut self.code_assembler;
        assembler.emit_jump(done_label);
        assembler.end_cold_code();
        assembler.place_label(done_label);
    }

    /// Compares a condition: gives whether the processor's "equal" then
    /// stands for `true`, or for `false`.
    fn emit_condition_flags(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        condition_operand: ValueOperand,
        (read_line, instruction_line): (u32, u32),
    ) -> bool {
        let condition_fact = self.find_operand_fact(condition_operand);
        let tested_label = self.code_assembler.create_label();
        if let ValueOperand::SlotValue(condition_slot) = condition_operand {
            let tag_field = find_tag_field(self.slot_base, condition_slot);
            let cell_field = find_cell_field(self.slot_base, condition_slot);
            if condition_fact.is_boolean() || self.is_boolean_operand(condition_operand) {
                self.code_assembler.emit_compare_byte(tag_field, TRUE_TAG);
                return true;
            }
            if condition_fact.is_whole() {
                self.code_assembler
                    .emit_compare_memory_constant(cell_field, 0);
                return false;
            }
            // A whole number first, as `rand` gives.
            let assembler = &mut self.code_assembler;
            let other_label = assembler.create_label();
            assembler.emit_compare_byte(tag_field, INTEGER_TAG);
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, other_label);
            assembler.emit_compare_memory_constant(cell_field, 0);
            assembler.emit_jump(tested_label);
            assembler.place_label(other_label);
        }
        self.emit_operand_address(
            bytecode_program,
            RDI_REGISTER,
            condition_operand,
            block_index,
            read_line,
        );
        self.emit_test_value(block_index, instruction_line);
        let assembler = &mut self.code_assembler;
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.place_label(tested_label);
        false
    }

    /// `$name = condition ? 'one' : 'other'`, once the condition is
    /// compared ([`Self::emit_condition_flags`]): the string is chosen
    /// with no jump, which the processor could not guess when the
    /// condition changes from turn to turn.
    fn emit_constant_choice(
        &mut self,
        bytecode_program: &BytecodeProgram,
        constant_choice: ConstantChoice,
        equal_when: bool,
    ) {
        let [true_cell, false_cell] = constant_choice.constant_items.map(|constant_index| {
            self.find_constant_cell(&bytecode_program.constant_items[constant_index as usize])
        });
        let (equal_cell, other_cell) = if equal_when {
            (true_cell, false_cell)
        } else {
            (false_cell, true_cell)
        };
        let target_slot = constant_choice.target_slot;
        let assembler = &mut self.code_assembler;
        assembler.emit_load_address(RCX_REGISTER, other_cell);
        assembler.emit_load_address(RDX_REGISTER, equal_cell);
        assembler.emit_bytes(&[0x0F, 0x44, 0xCA]); // cmove ecx, edx
        assembler.emit_base_operation(native_arrays::LOAD_WORD, RAX_REGISTER, RCX_REGISTER, 0);
        self.emit_release_check(target_slot, RAX_REGISTER);
        let assembler = &mut self.code_assembler;
        assembler.emit_store_memory(find_cell_field(self.slot_base, target_slot), RAX_REGISTER);
        assembler.emit_store_tag(find_tag_field(self.slot_base, target_slot), TEXT_TAG);
    }

    /// `$name <operator>= right` where both are whole numbers and the
    /// variable is a reference: the number is changed where it is, and the
    /// program goes on at `after_label`. The steps as they are written
    /// follow, for any other values.
    fn emit_shared_change(&mut self, shared_change: SharedChange, after_label: CodeLabel) {
        let slot_base = self.slot_base;
        let general_label = self.code_assembler.create_label();
        let assembler = &mut self.code_assembler;
        assembler.emit_compare_byte(
            find_tag_field(slot_base, shared_change.shared_slot),
            crate::native_layout::REFERENCE_TAG,
        );
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
        assembler.emit_load_memory(
            RDX_REGISTER,
            find_cell_field(slot_base, shared_change.shared_slot),
        );
        // cmp byte [rdx + tag], a whole number's
        assembler.emit_base_operation(&[0x80], 7, RDX_REGISTER, HELD_TAG_PLACE);
        assembler.emit_bytes(&[INTEGER_TAG]);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
        match shared_change.right_operand {
            ValueOperand::SlotValue(right_slot) => {
                assembler.emit_compare_byte(find_tag_field(slot_base, right_slot), INTEGER_TAG);
                assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
                assembler.emit_load_memory(RCX_REGISTER, find_cell_field(slot_base, right_slot));
            }
            ValueOperand::ConstantValue(right_number) => {
                assembler.emit_load_constant(RCX_REGISTER, right_number);
            }
            ValueOperand::ConstantItem(_) => unreachable!("a slot or a whole number"),
        }
        assembler.emit_base_operation(
            native_arrays::LOAD_WORD,
            RAX_REGISTER,
            RDX_REGISTER,
            HELD_VALUE_PLACE,
        );
        match shared_change.arithmetic_operator {
            ArithmeticOperator::AddOperator => {
                assembler.emit_register_operation(ADD_OPCODE, RAX_REGISTER, RCX_REGISTER);
            }
            ArithmeticOperator::SubtractOperator => {
                assembler.emit_register_operation(SUB_OPCODE, RAX_REGISTER, RCX_REGISTER);
            }
            // imul rax, rcx
            _ => assembler.emit_bytes(&[0x48, 0x0F, 0xAF, 0xC1]),
        }
        assembler.emit_jump_if(OVERFLOW_CONDITION, general_label);
        assembler.emit_base_operation(
            native_arrays::STORE_WORD,
            RAX_REGISTER,
            RDX_REGISTER,
            HELD_VALUE_PLACE,
        );
        assembler.emit_jump(after_label);
        assembler.place_label(general_label);
        self.held_slot = None;
    }

    /// `$name = source`, a variable used with `&`.
    fn emit_write_shared(
        &mut self,
        bytecode_program: &BytecodeProgram,
        (block_index, line_number): (usize, u32),
        variable_slot: u32,
        source_operand: ValueOperand,
    ) {
        let variable_field = find_cell_field(self.slot_base, variable_slot);
        let done_label = self.code_assembler.create_label();
        let source_slot = match source_operand {
            ValueOperand::SlotValue(source_slot) => Some(source_slot),
            _ => None,
        };
        // Where it runs once, the routine alone takes less code.
        let short_slot = source_slot.filter(|_| self.is_repeated());
        if let Some(source_slot) = short_slot {
            // Over a value that is no string or array, another that is
            // none: copied here.
            let tag_field = find_tag_field(self.slot_base, variable_slot);
            let source_field = find_cell_field(self.slot_base, source_slot);
            let assembler = &mut self.code_assembler;
            let general_label = assembler.create_label();
            assembler.emit_compare_byte(tag_field, crate::native_layout::REFERENCE_TAG);
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
            assembler.emit_load_memory(RDX_REGISTER, variable_field);
            assembler.emit_load_byte(RCX_REGISTER, find_tag_field(self.slot_base, source_slot));
            assembler.emit_base_operation(
                native_arrays::LOAD_WORD,
                RAX_REGISTER,
                RDX_REGISTER,
                HELD_TAG_PLACE,
            );
            assembler.emit_compare_constant(RAX_REGISTER, i32::from(FLOAT_TAG));
            assembler.emit_jump_if(ABOVE_CONDITION, general_label);
            // No value is a warning's; it goes the long way too.
            assembler.emit_register_operation(MOV_OPCODE, RAX_REGISTER, RCX_REGISTER);
            assembler.emit_add_constant(RAX_REGISTER, 1, true);
            assembler.emit_compare_constant(RAX_REGISTER, i32::from(FLOAT_TAG) - 1);
            assembler.emit_jump_if(ABOVE_CONDITION, general_label);
            assembler.emit_load_memory(RAX_REGISTER, source_field);
            assembler.emit_base_operation(
                native_arrays::STORE_WORD,
                RAX_REGISTER,
                RDX_REGISTER,
                HELD_VALUE_PLACE,
            );
            assembler.emit_base_operation(
                native_arrays::STORE_WORD,
                RCX_REGISTER,
                RDX_REGISTER,
                HELD_TAG_PLACE,
            );
            assembler.begin_cold_code();
            assembler.place_label(general_label);
        }
        self.emit_operand_address(
            bytecode_program,
            RSI_REGISTER,
            source_operand,
            block_index,
            line_number,
        );
        let assembler = &mut self.code_assembler;
        assembler.emit_load_effective(RDI_REGISTER, variable_field);
        assembler.emit_call_address(NPHP_WRITE_SHARED_ADDRESS);
        if short_slot.is_some() {
            assembler.emit_jump(done_label);
            assembler.end_cold_code();
        }
        assembler.place_label(done_label);
    }

    /// Calls a routine of the runtime's piece for names, which the program
    /// then carries.
    fn emit_names_routine(&mut self, routine_address: u64) {
        self.uses_names_runtime = true;
        self.code_assembler.emit_call_address(routine_address);
    }

    /// After a routine that gives 0 or the length of a message: a message
    /// stops the program at `line_number`.
    fn emit_names_check(&mut self, block_index: usize, line_number: u32) {
        if !self.is_repeated() {
            let notice_offset = self.add_place_record(block_index, self.current_line);
            let place_offset = self.add_place_record(block_index, line_number);
            if place_offset == notice_offset {
                // Both looks are in a routine: less code.
                let check_label = *self
                    .check_item
                    .get_or_insert_with(|| self.code_assembler.create_label());
                let assembler = &mut self.code_assembler;
                assembler.emit_load_address(RDI_REGISTER, place_offset);
                assembler.emit_call(check_label);
                return;
            }
        }
        self.emit_notice_check(block_index);
        let stub_label = self.add_runtime_stub(block_index, line_number);
        let assembler = &mut self.code_assembler;
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, stub_label);
    }

    /// `func_num_args()` or `func_get_arg()` outside a function: stops
    /// the program.
    fn emit_context_failure(
        &mut self,
        block_index: usize,
        (function_name, value_text): (&'static str, &str),
        line_number: u32,
    ) {
        let mut error_message = String::new();
        let _ = FunctionFailure::NoFunctionContext(function_name).write_message(&mut error_message);
        let stub_label = self.add_static_stub(
            (block_index, line_number),
            (ThrownClass::Error as u8, 0),
            &error_message,
            &format!("{function_name}({value_text})"),
        );
        self.code_assembler.emit_jump(stub_label);
    }

    /// A declaration of a function whose name another declaration, code
    /// that arrives or PHP can have: the runtime looks for the name, then
    /// switches the function on or stops the program.
    fn emit_contested_declaration(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        function_index: u32,
        declared_line: u32,
    ) {
        let function_name =
            &self.script_program.function_items[function_index as usize].function_name;
        let is_php_name = is_php_function(function_name);
        let function_name = function_name.as_bytes();
        let name_offset = self.add_constant(function_name);
        let table_offset = self.find_function_table(bytecode_program);
        let assembler = &mut self.code_assembler;
        assembler.emit_load_address(RDI_REGISTER, name_offset);
        assembler.emit_load_constant(RSI_REGISTER, function_name.len() as i64);
        assembler.emit_load_address(RDX_REGISTER, table_offset);
        assembler.emit_load_effective(RCX_REGISTER, self.switch_field);
        let is_extension_name = find_lower_function(&function_name.to_ascii_lowercase()).is_some();
        let declared_index = if is_extension_name {
            EXTENSION_NAME_INDEX
        } else {
            function_index
        };
        assembler.emit_load_extended_constant(0, declared_index);
        assembler.emit_load_extended_constant(1, u32::from(is_php_name));
        self.emit_names_routine(NPHP_DECLARE_FUNCTION_ADDRESS);
        let place_offset = self.add_place_record(block_index, declared_line);
        let stub_label = self.add_error_stub(StubKind::StopReport {
            message_item: None,
            message_flags: self.find_declaration_flags(function_index),
            place_offset,
        });
        let assembler = &mut self.code_assembler;
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, stub_label);
    }

    /// The flags of the message of a function declared again, beside those
    /// of how it is written: at the top level of a file, PHP finds it when
    /// it compiles the file, before it runs, and its trace doesn't have
    /// the include.
    fn find_declaration_flags(&self, function_index: u32) -> u32 {
        let is_top_level = self.script_program.function_items[function_index as usize]
            .function_body
            .as_ref()
            .is_some_and(|function_body| function_body.is_top_level);
        if is_top_level {
            COMPILE_ERROR_MESSAGE
        } else {
            0
        }
    }

    /// Finds the function the cell at rdi names (`find_kind` a
    /// `FindKind`'s number): rax is 0 or a message's length, rdx what was
    /// found.
    fn emit_find_function(&mut self, bytecode_program: &BytecodeProgram, find_kind: u8) {
        let table_offset = self.find_function_table(bytecode_program);
        let assembler = &mut self.code_assembler;
        assembler.emit_load_address(RSI_REGISTER, table_offset);
        assembler.emit_load_effective(RDX_REGISTER, self.switch_field);
        assembler.emit_load_constant(RCX_REGISTER, i64::from(find_kind));
        self.emit_names_routine(NPHP_FIND_FUNCTION_ADDRESS);
    }

    /// The offset of the table of the script's functions in the constant
    /// data, made the first time.
    fn find_function_table(&mut self, bytecode_program: &BytecodeProgram) -> u32 {
        if let Some(table_offset) = self.function_table_offset {
            return table_offset;
        }
        let table_bytes = create_function_table(
            self.script_program,
            bytecode_program,
            &self.site_part_items,
            &self.carried_extensions,
        );
        let table_offset = self.add_constant(&table_bytes);
        self.function_table_offset = Some(table_offset);
        table_offset
    }

    /// `target = <NAME>`: the place's own cell keeps the constant once it
    /// is read; the runtime reads it the first time.
    fn emit_read_constant(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        (target_slot, name_operand, cache_index): (u32, ValueOperand, u32),
        line_number: u32,
    ) {
        let cache_field = self.constant_field + CELL_SIZE * (1 + cache_index);
        let read_label = self.code_assembler.create_label();
        let ready_label = self.code_assembler.create_label();
        let text_label = self.code_assembler.create_label();
        let plain_label = self.code_assembler.create_label();
        let counted_label = self.code_assembler.create_label();
        let done_label = self.code_assembler.create_label();
        self.code_assembler
            .emit_compare_byte(cache_field + CELL_TAG_OFFSET, UNSET_TAG);
        self.code_assembler
            .emit_jump_if(EQUAL_CONDITION, read_label);
        self.code_assembler.place_label(ready_label);
        self.code_assembler
            .emit_compare_byte(cache_field + CELL_TAG_OFFSET, TEXT_TAG);
        self.code_assembler
            .emit_jump_if(ABOVE_EQUAL_CONDITION, text_label);
        // Any value but a string or an array, and a string or an array
        // the program never frees: its 16 bytes.
        self.code_assembler.place_label(plain_label);
        self.emit_release_check(target_slot, RAX_REGISTER);
        let assembler = &mut self.code_assembler;
        assembler.emit_load_memory(RAX_REGISTER, cache_field);
        assembler.emit_load_memory(RCX_REGISTER, cache_field + CELL_TAG_OFFSET);
        assembler.emit_store_memory(find_cell_field(self.slot_base, target_slot), RAX_REGISTER);
        assembler.emit_store_memory(find_tag_field(self.slot_base, target_slot), RCX_REGISTER);
        assembler.emit_jump(done_label);
        // A string or an array: counted once more, by the runtime, unless
        // it has no count (an array written in the script, as most
        // constants hold).
        assembler.place_label(text_label);
        assembler.emit_compare_byte(cache_field + CELL_TAG_OFFSET, ARRAY_TAG);
        assembler.emit_jump_if(ABOVE_CONDITION, counted_label);
        assembler.emit_load_memory(RAX_REGISTER, cache_field);
        assembler.emit_bytes(&[0x83, 0x38, 0xFF]); // cmp dword [rax], -1
        assembler.emit_jump_if(EQUAL_CONDITION, plain_label);
        assembler.place_label(counted_label);
        assembler.emit_load_effective(RSI_REGISTER, cache_field);
        assembler.emit_load_effective(RDI_REGISTER, find_cell_field(self.slot_base, target_slot));
        assembler.emit_call_address(NPHP_COPY_VALUE_ADDRESS);
        assembler.emit_jump(done_label);
        // The first time: the runtime finds it.
        assembler.place_label(read_label);
        self.emit_operand_address(bytecode_program, RSI_REGISTER, name_operand, block_index, 0);
        let assembler = &mut self.code_assembler;
        assembler.emit_load_effective(RDI_REGISTER, cache_field);
        assembler.emit_load_effective(RDX_REGISTER, self.constant_field);
        self.emit_names_routine(NPHP_READ_CONSTANT_ADDRESS);
        self.emit_names_check(block_index, line_number);
        self.code_assembler.emit_jump(ready_label);
        self.code_assembler.place_label(done_label);
    }

    /// `target = name(...)` of one of nphp's own functions the script
    /// names: a call of the function's own entry in the runtime, which
    /// gives the value in rax and its tag in rdx.
    fn emit_own_call(
        &mut self,
        bytecode_program: &BytecodeProgram,
        (block_index, line_number): (usize, u32),
        own_number: i64,
        target_slot: u32,
        (argument_slot, argument_count): (u32, u32),
    ) {
        if is_number_function(own_number, argument_count) {
            let general_label = self.code_assembler.create_label();
            let instruction_items = &bytecode_program.block_items[block_index].instruction_items;
            let is_exact = self
                .instruction_index
                .is_some_and(|call_index| self.is_exact_call(instruction_items, call_index));
            // Where each value is: in the variable it is a copy of, for some.
            let mut value_operands = Vec::new();
            for value_slot in argument_slot..argument_slot + argument_count {
                let handed_fact = self.find_handed_argument(bytecode_program, value_slot);
                value_operands.push(ValueOperand::SlotValue(
                    handed_fact.map_or(value_slot, |(source_slot, _)| source_slot),
                ));
                self.handed_facts.extend(handed_fact);
            }
            assert!(
                is_exact || self.handed_facts.is_empty(),
                "a copy that wasn't written is read nowhere else"
            );
            if is_exact
                && matches!(
                    own_number,
                    WRITE_BINARY_FUNCTION | WRITE_OCTAL_FUNCTION | WRITE_HEX_FUNCTION
                )
            {
                self.emit_whole_digits(block_index, own_number, target_slot, value_operands[0]);
                self.handed_facts.clear();
                self.emit_failure_check(block_index, line_number);
                return self.emit_pair_store(target_slot);
            }
            if is_exact && matches!(own_number, LEAST_FUNCTION | GREATEST_FUNCTION) {
                self.emit_extreme_integer(own_number == LEAST_FUNCTION, &value_operands);
                self.handed_facts.clear();
                return self.emit_store_slot(target_slot, RAX_REGISTER);
            }
            let has_quick_code = self.emit_quick_number(own_number, &value_operands, general_label);
            self.handed_facts.clear();
            if !has_quick_code {
                self.code_assembler.place_label(general_label);
                self.emit_number_call(
                    block_index,
                    own_number,
                    target_slot,
                    (argument_slot, argument_count),
                );
                self.emit_result_checks(block_index, line_number);
                // `min($list)`: as after a call by name. (More values are
                // numbers nearly always, and need no look at each.)
                if argument_count == 1 {
                    self.emit_array_release(
                        (argument_slot, argument_count),
                        (RAX_REGISTER, RDX_REGISTER),
                    );
                }
                return self.emit_pair_store(target_slot);
            }
            if is_exact {
                self.code_assembler.place_label(general_label);
                if gives_float(own_number) {
                    self.emit_store_float(bytecode_program, target_slot);
                } else if matches!(
                    own_number,
                    IS_NAN_FUNCTION | IS_INFINITE_FUNCTION | IS_FINITE_FUNCTION
                ) {
                    self.emit_pair_store(target_slot);
                } else {
                    self.emit_store_slot(target_slot, RAX_REGISTER);
                }
                return;
            }
            if gives_float(own_number) || own_number == RAISE_FUNCTION {
                let assembler = &mut self.code_assembler;
                assembler.emit_float_bits(RAX_REGISTER);
                assembler.emit_load_constant(RDX_REGISTER, i64::from(FLOAT_TAG));
            }
            // Values of other types, and errors: out of the way.
            let ready_label = self.code_assembler.create_label();
            self.code_assembler.place_label(ready_label);
            self.emit_pair_store(target_slot);
            if gives_float(own_number) {
                // For certain: not looked at as a whole number.
                self.held_value = None;
                self.hold_float(target_slot);
            }
            self.code_assembler.begin_cold_code();
            self.code_assembler.place_label(general_label);
            self.emit_number_call(
                block_index,
                own_number,
                target_slot,
                (argument_slot, argument_count),
            );
            self.emit_result_checks(block_index, line_number);
            self.code_assembler.emit_float_from_bits(0, RAX_REGISTER);
            self.code_assembler.emit_jump(ready_label);
            self.code_assembler.end_cold_code();
            return;
        }
        let is_text = is_text_function(own_number);
        if is_text || is_array_function(own_number) {
            // With too many values for a call that gives where each is,
            // or too few: the error.
            let assembler = &mut self.code_assembler;
            assembler
                .emit_load_effective(RDI_REGISTER, find_cell_field(self.slot_base, argument_slot));
            assembler.emit_load_constant(RSI_REGISTER, i64::from(argument_count));
            assembler.emit_load_constant(RDX_REGISTER, own_number);
            assembler.emit_call_address(if is_text {
                NPHP_CALL_TEXT_LIST_ADDRESS
            } else {
                NPHP_CALL_ARRAY_LIST_ADDRESS
            });
            return self.emit_own_result(block_index, line_number, target_slot);
        }
        // An error handler or a function for the end is called through
        // the routine for calls by number.
        self.call_found_label
            .get_or_insert_with(|| self.code_assembler.create_label());
        let routine_address = match own_number {
            GET_HANDLER_FUNCTION => NPHP_CALL_GET_HANDLER_ADDRESS,
            RESTORE_HANDLER_FUNCTION => NPHP_CALL_RESTORE_HANDLER_ADDRESS,
            SET_HANDLER_FUNCTION => NPHP_CALL_SET_HANDLER_ADDRESS,
            ERROR_REPORTING_FUNCTION => NPHP_CALL_ERROR_REPORTING_ADDRESS,
            INI_GET_FUNCTION => NPHP_CALL_GET_SETTING_ADDRESS,
            INI_SET_FUNCTION => NPHP_CALL_SET_SETTING_ADDRESS,
            INI_RESTORE_FUNCTION => NPHP_CALL_RESTORE_SETTING_ADDRESS,
            PARSE_QUANTITY_FUNCTION => NPHP_CALL_PARSE_QUANTITY_ADDRESS,
            TIME_LIMIT_FUNCTION => NPHP_CALL_LIMIT_TIME_ADDRESS,
            TRIGGER_ERROR_FUNCTION | USER_ERROR_FUNCTION => NPHP_CALL_TRIGGER_ERROR_ADDRESS,
            INCLUDED_FILES_FUNCTION | REQUIRED_FILES_FUNCTION => NPHP_CALL_LIST_FILES_ADDRESS,
            _ => NPHP_CALL_KNOWN_ADDRESS,
        };
        let is_trigger = routine_address == NPHP_CALL_TRIGGER_ERROR_ADDRESS;
        let assembler = &mut self.code_assembler;
        assembler.emit_load_effective(RDI_REGISTER, find_cell_field(self.slot_base, argument_slot));
        assembler.emit_load_constant(RSI_REGISTER, i64::from(argument_count));
        if is_trigger {
            let place_offset = self.add_place_record(block_index, line_number);
            let assembler = &mut self.code_assembler;
            assembler.emit_load_address(RDX_REGISTER, place_offset);
            assembler.emit_register_operation(MOV_OPCODE, RCX_REGISTER, RBP_REGISTER);
            assembler.emit_bytes(&[0x49, 0xC7, 0xC0]); // mov r8, imm32
            assembler.emit_bytes(&(own_number as i32).to_le_bytes());
        } else {
            let table_offset = self.find_function_table(bytecode_program);
            let assembler = &mut self.code_assembler;
            assembler.emit_load_address(RDX_REGISTER, table_offset);
            assembler.emit_load_effective(RCX_REGISTER, self.switch_field);
            assembler.emit_bytes(&[0x4C, 0x8D, 0x83]); // lea r8, [rbx+disp32]
            assembler.emit_bytes(&self.constant_field.to_le_bytes());
            if matches!(
                routine_address,
                NPHP_CALL_KNOWN_ADDRESS | NPHP_CALL_LIST_FILES_ADDRESS
            ) {
                assembler.emit_bytes(&[0x49, 0xC7, 0xC1]); // mov r9, imm32
                assembler.emit_bytes(&(own_number as i32).to_le_bytes());
            }
        }
        self.emit_names_routine(routine_address);
        self.emit_own_result(block_index, line_number, target_slot);
    }

    /// rax = what a function on numbers gives for the types it usually
    /// gets, rdx = its tag, or xmm0 = the float it gives ([`gives_float`],
    /// and `pow`): worked out here, or by an entry that takes floats in
    /// registers. Other types, and what may warn or be an error,
    /// go to `general_label`; `false`, with nothing written, for a function
    /// that has no such code.
    fn emit_quick_number(
        &mut self,
        own_number: i64,
        value_operands: &[ValueOperand],
        general_label: CodeLabel,
    ) -> bool {
        if value_operands
            .iter()
            .any(|&value_operand| self.is_boolean_operand(value_operand))
        {
            return false;
        }
        match (own_number, value_operands) {
            (
                DIVIDE_WHOLE_FUNCTION
                | LEAST_PAIR_FUNCTION
                | GREATEST_PAIR_FUNCTION
                | MERSENNE_RAND_FUNCTION,
                &[first_operand, second_operand],
            ) => {
                let value_facts =
                    [first_operand, second_operand].map(|operand| self.find_operand_fact(operand));
                if matches!(own_number, LEAST_PAIR_FUNCTION | GREATEST_PAIR_FUNCTION)
                    && value_facts.iter().all(|value_fact| value_fact.is_number())
                    && !value_facts.iter().all(|value_fact| value_fact.is_whole())
                {
                    self.emit_extreme_number(
                        own_number == LEAST_PAIR_FUNCTION,
                        [first_operand, second_operand],
                        general_label,
                    );
                    return true;
                }
                self.emit_integer_check(first_operand, general_label);
                self.emit_integer_check(second_operand, general_label);
                self.emit_quick_integers(
                    own_number,
                    [first_operand, second_operand],
                    general_label,
                );
                return true;
            }
            (ABSOLUTE_FUNCTION, &[ValueOperand::SlotValue(value_slot)]) => {
                self.emit_quick_absolute(value_slot, general_label);
                return true;
            }
            _ => {}
        }
        let entry_address = match (own_number, value_operands.len()) {
            (ROUND_FUNCTION, 1) => NPHP_ROUND_FLOAT_ADDRESS,
            (ROUND_DOWN_FUNCTION, 1) => NPHP_ROUND_DOWN_ADDRESS,
            (ROUND_UP_FUNCTION, 1) => NPHP_ROUND_UP_ADDRESS,
            (EXPONENTIAL_FUNCTION, 1) => NPHP_FIND_EXPONENTIAL_ADDRESS,
            (NATURAL_LOG_FUNCTION, 1) => NPHP_FIND_NATURAL_LOG_ADDRESS,
            (COMMON_LOG_FUNCTION, 1) => NPHP_FIND_COMMON_LOG_ADDRESS,
            (HYPOTENUSE_FUNCTION, 2) => NPHP_FIND_HYPOTENUSE_ADDRESS,
            (REMAINDER_FUNCTION, 2) => NPHP_FIND_REMAINDER_ADDRESS,
            (RAISE_FUNCTION | RAISE_FLOAT_FUNCTION, 2) => NPHP_RAISE_FLOAT_ADDRESS,
            (
                SQUARE_ROOT_FUNCTION | IS_NAN_FUNCTION | IS_INFINITE_FUNCTION | IS_FINITE_FUNCTION,
                1,
            )
            | (DIVIDE_FLOAT_FUNCTION, 2) => 0,
            _ => return false,
        };
        // The last value may still be in xmm0, a float for certain.
        let Some(&ValueOperand::SlotValue(last_slot)) = value_operands.last() else {
            return false;
        };
        if matches!(
            own_number,
            IS_NAN_FUNCTION | IS_INFINITE_FUNCTION | IS_FINITE_FUNCTION
        ) {
            let condition_code = self.emit_kind_compare(own_number, last_slot, general_label);
            let assembler = &mut self.code_assembler;
            assembler.emit_set_if(condition_code);
            assembler.emit_register_operation(MOV_OPCODE, RDX_REGISTER, RAX_REGISTER);
            assembler.emit_add_small(RDX_REGISTER, FALSE_TAG as i8);
            assembler.emit_bytes(&[0x31, 0xC0]); // xor eax, eax
            return true;
        }
        let holds_last = self.take_held_float(last_slot);
        let has_float_power = self
            .find_operand_fact(ValueOperand::SlotValue(last_slot))
            .is_float();
        if own_number == RAISE_FUNCTION && !holds_last && !has_float_power {
            // Two whole numbers have rules of their own, and so has 0.
            let tag_field = find_tag_field(self.slot_base, last_slot);
            let assembler = &mut self.code_assembler;
            assembler.emit_compare_byte(tag_field, FLOAT_TAG);
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
        }
        if holds_last && value_operands.len() == 2 {
            self.code_assembler.emit_copy_float();
        }
        let loaded_count = value_operands.len() - usize::from(holds_last);
        for (float_register, &value_operand) in (0..).zip(&value_operands[..loaded_count]) {
            self.emit_load_number(float_register, value_operand, general_label);
        }
        let assembler = &mut self.code_assembler;
        match own_number {
            ROUND_FUNCTION | ROUND_DOWN_FUNCTION | ROUND_UP_FUNCTION => {
                // `roundsd` where the processor has it for certain: found
                // at the first call of the runtime's function.
                let call_label = assembler.create_label();
                let done_label = assembler.create_label();
                assembler.emit_compare_byte(POWER_PATH_FIELD, PATH_FUSED);
                assembler.emit_jump_if(NOT_EQUAL_CONDITION, call_label);
                let round_kind = match own_number {
                    ROUND_DOWN_FUNCTION => 9,
                    ROUND_UP_FUNCTION => 10,
                    _ => {
                        // xmm1 = the largest float below a half, with the
                        // sign of xmm0, added to it.
                        assembler.emit_load_constant(RAX_REGISTER, i64::MIN);
                        assembler.emit_float_from_bits(1, RAX_REGISTER);
                        assembler.emit_bytes(&[0x66, 0x0F, 0x54, 0xC8]); // andpd xmm1, xmm0
                        assembler.emit_load_constant(RAX_REGISTER, BELOW_HALF_BITS as i64);
                        assembler.emit_float_from_bits(2, RAX_REGISTER);
                        assembler.emit_bytes(&[0x66, 0x0F, 0x56, 0xCA]); // orpd xmm1, xmm2
                        assembler.emit_float_operation(FLOAT_ADD_OPCODE);
                        11
                    }
                };
                // roundsd xmm0, xmm0, round_kind
                assembler.emit_bytes(&[0x66, 0x0F, 0x3A, 0x0B, 0xC0, round_kind]);
                assembler.place_label(done_label);
                assembler.begin_cold_code();
                assembler.place_label(call_label);
                assembler.emit_call_address(entry_address);
                assembler.emit_jump(done_label);
                assembler.end_cold_code();
            }
            RAISE_FUNCTION => {
                assembler.emit_float_bits(RAX_REGISTER);
                assembler.emit_register_operation(ADD_OPCODE, RAX_REGISTER, RAX_REGISTER);
                assembler.emit_jump_if(EQUAL_CONDITION, general_label);
                assembler.emit_call_address(entry_address);
            }
            SQUARE_ROOT_FUNCTION => {
                assembler.emit_bytes(&[0xF2, 0x0F, 0x51, 0xC0]); // sqrtsd xmm0, xmm0
            }
            DIVIDE_FLOAT_FUNCTION => assembler.emit_float_operation(FLOAT_DIVIDE_OPCODE),
            _ => assembler.emit_call_address(entry_address),
        }
        true
    }

    /// rax = the least or the greatest of several values, each a whole
    /// number for certain.
    fn emit_extreme_integer(&mut self, finds_least: bool, value_operands: &[ValueOperand]) {
        self.emit_load_integer(RAX_REGISTER, value_operands[0]);
        for &value_operand in &value_operands[1..] {
            self.emit_load_integer(RCX_REGISTER, value_operand);
            self.emit_extreme_pick(finds_least);
        }
    }

    /// rax = the least or the greatest of the whole numbers in rax and rcx.
    fn emit_extreme_pick(&mut self, finds_least: bool) {
        let assembler = &mut self.code_assembler;
        assembler.emit_register_operation(CMP_OPCODE, RCX_REGISTER, RAX_REGISTER);
        // cmovl or cmovg rax, rcx
        let move_opcode = if finds_least { 0x4C } else { 0x4F };
        assembler.emit_bytes(&[0x48, 0x0F, move_opcode, 0xC1]);
    }

    /// rax and rdx = the least or the greatest of two numbers, of which at
    /// least one may be a float: compared as floats, as PHP does. Which of
    /// them are floats, and which is less, is picked with no jump, as
    /// neither can be guessed. Two that are the same as floats, and NAN, go
    /// to `general_label`.
    fn emit_extreme_number(
        &mut self,
        finds_least: bool,
        [first_operand, second_operand]: [ValueOperand; 2],
        general_label: CodeLabel,
    ) {
        self.emit_load_tagged(0, (RAX_REGISTER, RDX_REGISTER), first_operand);
        self.emit_load_tagged(1, (RCX_REGISTER, RSI_REGISTER), second_operand);
        let assembler = &mut self.code_assembler;
        assembler.emit_bytes(&[0x66, 0x0F, 0x2E, 0xC1]); // ucomisd xmm0, xmm1
        assembler.emit_jump_if(EQUAL_CONDITION, general_label);
        // cmova or cmovb rax, rcx; then rdx, rsi
        let move_opcode = if finds_least { 0x47 } else { 0x42 };
        assembler.emit_bytes(&[0x48, 0x0F, move_opcode, 0xC1]);
        assembler.emit_bytes(&[0x48, 0x0F, move_opcode, 0xD6]);
    }

    /// The payload and the tag of what is a number for certain in two
    /// registers, and the float it is in `float_register`, with no jump; rdi
    /// changes.
    fn emit_load_tagged(
        &mut self,
        float_register: u8,
        (payload_register, tag_register): (RegisterCode, RegisterCode),
        value_operand: ValueOperand,
    ) {
        let value_fact = self.find_operand_fact(value_operand);
        let ValueOperand::SlotValue(slot_index) = value_operand else {
            unreachable!("the values of a call are in its slots");
        };
        let (cell_field, tag_field) = (
            find_cell_field(self.slot_base, slot_index),
            find_tag_field(self.slot_base, slot_index),
        );
        if value_fact.is_whole() {
            self.emit_load_integer(payload_register, value_operand);
            let assembler = &mut self.code_assembler;
            assembler.emit_load_constant(tag_register, i64::from(INTEGER_TAG));
            assembler.emit_float_from_register(float_register, payload_register);
            return;
        }
        let assembler = &mut self.code_assembler;
        assembler.emit_load_memory(payload_register, cell_field);
        if value_fact.is_float() {
            assembler.emit_load_constant(tag_register, i64::from(FLOAT_TAG));
            assembler.emit_float_from_bits(float_register, payload_register);
            return;
        }
        assembler.emit_load_byte(tag_register, tag_field);
        assembler.emit_float_from_register(float_register, payload_register);
        // movq rdi, xmm; the float itself where it is one.
        assembler.emit_bytes(&[0x66, 0x48, 0x0F, 0x7E, 0xC7 | (float_register << 3)]);
        assembler.emit_compare_constant(tag_register, i32::from(FLOAT_TAG));
        assembler.emit_bytes(&[0x48, 0x0F, 0x44, 0xF8 | payload_register]); // cmove rdi, payload
        assembler.emit_float_from_bits(float_register, RDI_REGISTER);
    }

    /// The call of `decbin`, `decoct` or `dechex` on what is a whole number
    /// for certain, which goes in a register: rax and rdx are the string.
    fn emit_whole_digits(
        &mut self,
        block_index: usize,
        own_number: i64,
        target_slot: u32,
        value_operand: ValueOperand,
    ) {
        self.emit_call_rule(block_index);
        self.emit_load_integer(RDI_REGISTER, value_operand);
        // The string that this one may be written over.
        let holds_no_text = self.holds_no_text(target_slot);
        let assembler = &mut self.code_assembler;
        if holds_no_text {
            assembler.emit_load_constant(RSI_REGISTER, 0);
        } else {
            assembler
                .emit_load_effective(RSI_REGISTER, find_cell_field(self.slot_base, target_slot));
        }
        assembler.emit_call_address(match own_number {
            WRITE_BINARY_FUNCTION => NPHP_WRITE_WHOLE_BINARY_ADDRESS,
            WRITE_OCTAL_FUNCTION => NPHP_WRITE_WHOLE_OCTAL_ADDRESS,
            _ => NPHP_WRITE_WHOLE_HEX_ADDRESS,
        });
    }

    /// [`Self::emit_quick_number`] of two whole numbers.
    fn emit_quick_integers(
        &mut self,
        own_number: i64,
        [first_operand, second_operand]: [ValueOperand; 2],
        general_label: CodeLabel,
    ) {
        let pick_label = self.find_label(self.runtime_labels.pick_number);
        let (first_register, second_register) = match own_number {
            MERSENNE_RAND_FUNCTION => (RDI_REGISTER, RSI_REGISTER),
            _ => (RAX_REGISTER, RCX_REGISTER),
        };
        self.emit_load_integer(first_register, first_operand);
        self.emit_load_integer(second_register, second_operand);
        let (first_fact, second_fact) = (
            self.find_operand_fact(first_operand),
            self.find_operand_fact(second_operand),
        );
        let assembler = &mut self.code_assembler;
        match own_number {
            MERSENNE_RAND_FUNCTION => {
                // `rand`'s own numbers; a minimum above the maximum is an
                // error for this one.
                assembler.emit_register_operation(CMP_OPCODE, RSI_REGISTER, RDI_REGISTER);
                assembler.emit_jump_if(LESS_CONDITION, general_label);
                assembler.emit_call(pick_label);
            }
            DIVIDE_WHOLE_FUNCTION => {
                // 0 is an error, and so may be -1.
                self.emit_divisor_check(second_fact, general_label);
                self.emit_whole_division(first_fact, second_fact);
            }
            _ => {
                self.emit_extreme_pick(own_number == LEAST_PAIR_FUNCTION);
            }
        }
        self.code_assembler
            .emit_load_constant(RDX_REGISTER, i64::from(INTEGER_TAG));
    }

    /// Goes to `general_label` when the divisor in rcx is 0 (an error) or
    /// -1 (which may overflow); rsi changes.
    fn emit_divisor_check(&mut self, divisor_fact: SlotFact, general_label: CodeLabel) {
        if divisor_fact.is_within(1, i64::MAX) || divisor_fact.is_within(i64::MIN, -2) {
            return;
        }
        let assembler = &mut self.code_assembler;
        assembler.emit_register_operation(MOV_OPCODE, RSI_REGISTER, RCX_REGISTER);
        assembler.emit_add_small(RSI_REGISTER, 1);
        assembler.emit_compare_constant(RSI_REGISTER, 1);
        assembler.emit_jump_if(BELOW_EQUAL_CONDITION, general_label);
    }

    /// rax = rax / rcx and rdx = the remainder, of whole numbers whose
    /// quotient fits. Numbers of 32 bits are divided as such, which takes
    /// a processor less than half the time.
    fn emit_whole_division(&mut self, left_fact: SlotFact, right_fact: SlotFact) {
        const CONVERT_AND_DIVIDE: [u8; 3] = [0x99, 0xF7, 0xF9]; // cdq; idiv ecx
        const EXTEND_BOTH: [u8; 5] = [0x48, 0x98, 0x48, 0x63, 0xD2]; // cdqe; movsxd rdx, edx
        let is_short =
            |slot_fact: SlotFact| slot_fact.is_within(i64::from(i32::MIN) + 1, i64::from(i32::MAX));
        let assembler = &mut self.code_assembler;
        if is_short(left_fact) && is_short(right_fact) {
            assembler.emit_bytes(&CONVERT_AND_DIVIDE);
            assembler.emit_bytes(&EXTEND_BOTH);
            return;
        }
        let wide_label = assembler.create_label();
        let done_label = assembler.create_label();
        // Both from 0 to 2^32 - 1.
        assembler.emit_register_operation(MOV_OPCODE, RDX_REGISTER, RAX_REGISTER);
        assembler.emit_register_operation(OR_OPCODE, RDX_REGISTER, RCX_REGISTER);
        assembler.emit_shift_right(RDX_REGISTER, 32);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, wide_label);
        assembler.emit_bytes(&[0xF7, 0xF1]); // div ecx, with edx 0
        assembler.place_label(done_label);
        assembler.begin_cold_code();
        assembler.place_label(wide_label);
        assembler.emit_sign_extend();
        assembler.emit_signed_divide(RCX_REGISTER);
        assembler.emit_jump(done_label);
        assembler.end_cold_code();
    }

    /// [`Self::emit_quick_number`] of `abs`: of a whole number a whole
    /// number, of a float a float.
    fn emit_quick_absolute(&mut self, argument_slot: u32, general_label: CodeLabel) {
        let argument_operand = ValueOperand::SlotValue(argument_slot);
        let is_whole = self.find_operand_fact(argument_operand).is_whole();
        let float_label = self.code_assembler.create_label();
        let done_label = self.code_assembler.create_label();
        self.emit_integer_check(argument_operand, float_label);
        let argument_field = find_cell_field(self.slot_base, argument_slot);
        let tag_field = find_tag_field(self.slot_base, argument_slot);
        let assembler = &mut self.code_assembler;
        assembler.emit_load_memory(RCX_REGISTER, argument_field);
        assembler.emit_register_operation(MOV_OPCODE, RAX_REGISTER, RCX_REGISTER);
        assembler.emit_negate(RAX_REGISTER);
        // The smallest whole number has none above 0: a float.
        assembler.emit_jump_if(OVERFLOW_CONDITION, general_label);
        assembler.emit_bytes(&[0x48, 0x0F, 0x48, 0xC1]); // cmovs rax, rcx
        assembler.emit_load_constant(RDX_REGISTER, i64::from(INTEGER_TAG));
        assembler.place_label(done_label);
        if is_whole {
            assembler.place_label(float_label);
            return;
        }
        assembler.begin_cold_code();
        assembler.place_label(float_label);
        assembler.emit_compare_byte(tag_field, FLOAT_TAG);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
        assembler.emit_load_memory(RAX_REGISTER, argument_field);
        assembler.emit_register_operation(ADD_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_shift_right(RAX_REGISTER, 1);
        assembler.emit_load_constant(RDX_REGISTER, i64::from(FLOAT_TAG));
        assembler.emit_jump(done_label);
        assembler.end_cold_code();
    }

    /// The call of a function on numbers the script names, in the piece
    /// of the runtime for them.
    fn emit_number_call(
        &mut self,
        block_index: usize,
        own_number: i64,
        target_slot: u32,
        (argument_slot, argument_count): (u32, u32),
    ) {
        debug_assert!(self.number_use.calls_functions);
        self.emit_call_rule(block_index);
        let routine_address = match own_number {
            ROUND_FUNCTION => NPHP_CALL_ROUND_ADDRESS,
            RAISE_FUNCTION => NPHP_CALL_RAISE_ADDRESS,
            LEAST_PAIR_FUNCTION => NPHP_CALL_LEAST_ADDRESS,
            GREATEST_PAIR_FUNCTION => NPHP_CALL_GREATEST_ADDRESS,
            LEAST_FUNCTION => NPHP_CALL_LEAST_LIST_ADDRESS,
            GREATEST_FUNCTION => NPHP_CALL_GREATEST_LIST_ADDRESS,
            READ_BINARY_FUNCTION => NPHP_CALL_READ_BINARY_ADDRESS,
            WRITE_BINARY_FUNCTION => NPHP_CALL_WRITE_BINARY_ADDRESS,
            READ_HEX_FUNCTION => NPHP_CALL_READ_HEX_ADDRESS,
            WRITE_HEX_FUNCTION => NPHP_CALL_WRITE_HEX_ADDRESS,
            READ_OCTAL_FUNCTION => NPHP_CALL_READ_OCTAL_ADDRESS,
            WRITE_OCTAL_FUNCTION => NPHP_CALL_WRITE_OCTAL_ADDRESS,
            CONVERT_BASE_FUNCTION => NPHP_CALL_CONVERT_BASE_ADDRESS,
            INTEGER_VALUE_FUNCTION if argument_count == 2 => NPHP_CALL_READ_WHOLE_ADDRESS,
            _ => NPHP_CALL_NUMBER_ADDRESS,
        };
        let holds_no_text = self.holds_no_text(target_slot);
        let assembler = &mut self.code_assembler;
        assembler.emit_load_effective(RDI_REGISTER, find_cell_field(self.slot_base, argument_slot));
        assembler.emit_load_constant(RSI_REGISTER, i64::from(argument_count));
        if routine_address == NPHP_CALL_NUMBER_ADDRESS {
            assembler.emit_load_constant(RDX_REGISTER, own_number);
        }
        if matches!(
            own_number,
            WRITE_BINARY_FUNCTION
                | WRITE_HEX_FUNCTION
                | WRITE_OCTAL_FUNCTION
                | CONVERT_BASE_FUNCTION
        ) {
            // The string these may write over.
            if holds_no_text {
                assembler.emit_load_constant(RDX_REGISTER, 0);
            } else {
                assembler.emit_load_effective(
                    RDX_REGISTER,
                    find_cell_field(self.slot_base, target_slot),
                );
            }
        }
        assembler.emit_call_address(routine_address);
    }

    /// What one of nphp's own functions gave (rax = the value, rdx = its
    /// tag) into `target_slot`, after its warnings; or its error.
    fn emit_own_result(&mut self, block_index: usize, line_number: u32, target_slot: u32) {
        self.emit_result_checks(block_index, line_number);
        self.emit_pair_store(target_slot);
    }

    /// Prints the warnings of one of nphp's own functions, or stops with
    /// its error (rdx = [`FAILED_CALL_TAG`]).
    fn emit_result_checks(&mut self, block_index: usize, line_number: u32) {
        self.emit_notice_check(block_index);
        self.emit_failure_check(block_index, line_number);
    }

    /// [`Self::emit_result_checks`] of a function that has no warning to
    /// give for the values it gets.
    fn emit_failure_check(&mut self, block_index: usize, line_number: u32) {
        let stub_label = self.add_runtime_stub(block_index, line_number);
        let assembler = &mut self.code_assembler;
        assembler.emit_bytes(&[0x83, 0xFA, FAILED_CALL_TAG]); // cmp edx, imm8
        assembler.emit_jump_if(EQUAL_CONDITION, stub_label);
    }

    /// A value (rax) and its tag (rdx) into `target_slot`.
    fn emit_pair_store(&mut self, target_slot: u32) {
        self.emit_pair_release(target_slot, (RAX_REGISTER, RDX_REGISTER));
        let assembler = &mut self.code_assembler;
        assembler.emit_store_memory(find_cell_field(self.slot_base, target_slot), RAX_REGISTER);
        assembler.emit_store_memory(find_tag_field(self.slot_base, target_slot), RDX_REGISTER);
        if self.allows_held {
            self.held_value = Some(HeldValue {
                slot_index: target_slot,
                tag_register: Some(RDX_REGISTER),
                is_stored: true,
                is_element: false,
            });
        }
    }

    /// Lets go of the arrays among the values a call by name was given:
    /// one kept until the place's next call would make the next write to
    /// the variable it came from copy all of it. The registers kept may be
    /// one twice.
    fn emit_array_release(
        &mut self,
        (argument_slot, argument_count): (u32, u32),
        kept_registers: (RegisterCode, RegisterCode),
    ) {
        for slot_index in argument_slot..argument_slot + argument_count {
            if self.is_text_free(slot_index) {
                continue;
            }
            let next_label = self.code_assembler.create_label();
            let release_label = self.add_error_stub(StubKind::ReleaseString {
                cell_field: find_cell_field(self.slot_base, slot_index),
                kept_registers,
                return_label: next_label,
                is_single: false,
                is_array: true,
            });
            let assembler = &mut self.code_assembler;
            assembler.emit_compare_byte(find_tag_field(self.slot_base, slot_index), ARRAY_TAG);
            assembler.emit_jump_if(EQUAL_CONDITION, release_label);
            assembler.place_label(next_label);
        }
    }

    /// A parameter the call gave no value has its default one, which is
    /// written in the script.
    fn emit_fill_parameter(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        parameter_slot: u32,
        default_operand: ValueOperand,
    ) {
        let cell_field = find_cell_field(self.slot_base, parameter_slot);
        let tag_field = find_tag_field(self.slot_base, parameter_slot);
        let given_label = self.code_assembler.create_label();
        self.code_assembler.emit_compare_byte(tag_field, UNSET_TAG);
        self.code_assembler
            .emit_jump_if(NOT_EQUAL_CONDITION, given_label);
        let plain_value = match default_operand {
            ValueOperand::ConstantValue(default_number) => {
                Some((INTEGER_TAG, default_number as u64))
            }
            _ => Self::find_plain_constant(bytecode_program, default_operand),
        };
        if let Some((value_tag, cell_payload)) = plain_value {
            let assembler = &mut self.code_assembler;
            assembler.emit_load_constant(RAX_REGISTER, cell_payload as i64);
            assembler.emit_store_memory(cell_field, RAX_REGISTER);
            assembler.emit_store_tag(tag_field, value_tag);
        } else {
            self.emit_operand_address(
                bytecode_program,
                RSI_REGISTER,
                default_operand,
                block_index,
                0,
            );
            let assembler = &mut self.code_assembler;
            assembler.emit_load_effective(RDI_REGISTER, cell_field);
            assembler.emit_call_address(NPHP_COPY_VALUE_ADDRESS);
        }
        self.code_assembler.place_label(given_label);
    }

    /// A check of a type ([`CodeInstruction::CheckType`]): a value of one
    /// of the types passes one test and is copied, if it isn't in place;
    /// any other is out of the way of the code that runs, where a whole
    /// number becomes a float or, without `strict_types`, a string, a
    /// float with no fraction a whole number, and the runtime does the
    /// rest.
    fn emit_type_check(
        &mut self,
        bytecode_program: &BytecodeProgram,
        (block_index, instruction_line, read_line): (usize, u32, u32),
        (target_slot, source_operand, is_moved): (u32, ValueOperand, bool),
        (type_set, strict_rule, record_offset): (TypeSet, StrictRule, u32),
    ) {
        let is_in_place = source_operand == ValueOperand::SlotValue(target_slot);
        let fits_label = self.code_assembler.create_label();
        let done_label = self.code_assembler.create_label();
        let ValueOperand::SlotValue(source_slot) = source_operand else {
            // One that fits isn't checked, but for a name of a function.
            self.emit_general_check(
                bytecode_program,
                (block_index, instruction_line),
                (target_slot, source_operand),
                (type_set, record_offset),
                fits_label,
            );
            if type_set.has_types(TypeSet::CALLABLE_TYPE) {
                self.code_assembler.emit_jump(done_label);
                self.code_assembler.place_label(fits_label);
                self.emit_copy(
                    bytecode_program,
                    block_index,
                    target_slot,
                    source_operand,
                    read_line,
                );
            }
            self.code_assembler.place_label(done_label);
            return;
        };
        self.emit_value_check(source_slot, block_index, read_line);
        let source_field = find_cell_field(self.slot_base, source_slot);
        let source_tag = find_tag_field(self.slot_base, source_slot);
        let other_label = self.code_assembler.create_label();
        // A value's type is the number of its bit, from 1.
        let tag_mask = u32::from(
            type_set
                .find_shared_types(TypeSet::MIXED_TYPE)
                .find_number(),
        ) << 1;
        let assembler = &mut self.code_assembler;
        if tag_mask == 0 {
            assembler.emit_jump(other_label);
        } else if tag_mask.is_power_of_two() {
            assembler.emit_compare_byte(source_tag, tag_mask.trailing_zeros() as u8);
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, other_label);
        } else {
            assembler.emit_load_byte(RCX_REGISTER, source_tag);
            assembler.emit_bytes(&[0xB8]); // mov eax, imm32
            assembler.emit_bytes(&tag_mask.to_le_bytes());
            assembler.emit_bytes(&[0x0F, 0xA3, 0xC8]); // bt eax, ecx
            assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, other_label);
        }
        assembler.place_label(fits_label);
        if !is_in_place {
            if is_moved {
                self.emit_release_check(target_slot, RAX_REGISTER);
                let target_field = find_cell_field(self.slot_base, target_slot);
                let target_tag = find_tag_field(self.slot_base, target_slot);
                let assembler = &mut self.code_assembler;
                assembler.emit_load_memory(RAX_REGISTER, source_field);
                assembler.emit_load_memory(RCX_REGISTER, source_tag);
                assembler.emit_store_memory(target_field, RAX_REGISTER);
                assembler.emit_store_memory(target_tag, RCX_REGISTER);
                assembler.emit_store_tag(source_tag, UNSET_TAG);
            } else {
                self.emit_copy(
                    bytecode_program,
                    block_index,
                    target_slot,
                    source_operand,
                    0,
                );
            }
        }
        self.code_assembler.place_label(done_label);
        self.code_assembler.begin_cold_code();
        self.code_assembler.place_label(other_label);
        if type_set.has_types(TypeSet::FLOAT_TYPE) && !type_set.has_types(TypeSet::INTEGER_TYPE) {
            let general_label = self.code_assembler.create_label();
            let assembler = &mut self.code_assembler;
            assembler.emit_compare_byte(source_tag, INTEGER_TAG);
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
            assembler.emit_float_from_memory(0, source_field);
            assembler.emit_float_bits(RAX_REGISTER);
            self.emit_store_tagged(target_slot, RAX_REGISTER, FLOAT_TAG);
            self.code_assembler.emit_jump(done_label);
            self.code_assembler.place_label(general_label);
        } else if strict_rule == StrictRule::NeverStrict {
            if type_set.has_types(TypeSet::INTEGER_TYPE) && !type_set.has_types(TypeSet::FLOAT_TYPE)
            {
                self.emit_whole_check(source_slot, target_slot, done_label);
            }
            if type_set.has_types(TypeSet::TEXT_TYPE) && !type_set.has_types(TypeSet::INTEGER_TYPE)
            {
                self.emit_number_join(target_slot, source_slot, b"", done_label);
            }
        }
        self.emit_general_check(
            bytecode_program,
            (block_index, instruction_line),
            (target_slot, source_operand),
            (type_set, record_offset),
            fits_label,
        );
        self.code_assembler.emit_jump(done_label);
        self.code_assembler.end_cold_code();
    }

    /// A float that is a whole number, for a type with `int`: the number
    /// it is, then on to `done_label`. On to the runtime's check
    /// otherwise: the number, as a float again, has other bytes for a
    /// float with a fraction or past 64 bits, for `NAN` and for `-0.0`.
    fn emit_whole_check(&mut self, source_slot: u32, target_slot: u32, done_label: CodeLabel) {
        let source_field = find_cell_field(self.slot_base, source_slot);
        let source_tag = find_tag_field(self.slot_base, source_slot);
        let general_label = self.code_assembler.create_label();
        let assembler = &mut self.code_assembler;
        assembler.emit_compare_byte(source_tag, FLOAT_TAG);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
        assembler.emit_load_float(0, source_field);
        assembler.emit_bytes(&[0xF2, 0x48, 0x0F, 0x2C, 0xC0]); // cvttsd2si rax, xmm0
        assembler.emit_float_from_register(0, RAX_REGISTER);
        assembler.emit_float_bits(RCX_REGISTER);
        assembler.emit_load_memory(RDX_REGISTER, source_field);
        assembler.emit_register_operation(CMP_OPCODE, RCX_REGISTER, RDX_REGISTER);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
        self.emit_store_tagged(target_slot, RAX_REGISTER, INTEGER_TAG);
        self.code_assembler.emit_jump(done_label);
        self.code_assembler.place_label(general_label);
    }

    /// The check of a value of none of the types, by the runtime: it is
    /// converted, or stops the program. One that names a function goes on
    /// at `fits_label` for `callable`.
    fn emit_general_check(
        &mut self,
        bytecode_program: &BytecodeProgram,
        (block_index, instruction_line): (usize, u32),
        (target_slot, source_operand): (u32, ValueOperand),
        (type_set, record_offset): (TypeSet, u32),
        fits_label: CodeLabel,
    ) {
        if type_set.has_types(TypeSet::CALLABLE_TYPE) {
            let general_label = self.code_assembler.create_label();
            self.emit_operand_address(
                bytecode_program,
                RDI_REGISTER,
                source_operand,
                block_index,
                0,
            );
            if let ValueOperand::SlotValue(source_slot) = source_operand {
                let assembler = &mut self.code_assembler;
                assembler.emit_compare_byte(find_tag_field(self.slot_base, source_slot), TEXT_TAG);
                assembler.emit_jump_if(BELOW_CONDITION, general_label);
            }
            self.emit_find_function(bytecode_program, FindKind::CallableCheck as u8);
            self.emit_names_check(block_index, instruction_line);
            let assembler = &mut self.code_assembler;
            assembler.emit_register_operation(TEST_OPCODE, RDX_REGISTER, RDX_REGISTER);
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, fits_label);
            assembler.place_label(general_label);
        }
        self.emit_operand_address(
            bytecode_program,
            RDI_REGISTER,
            source_operand,
            block_index,
            0,
        );
        let place_offset = self.add_place_record(block_index, instruction_line);
        let stub_label = self.add_error_stub(StubKind::StopReport {
            message_item: None,
            message_flags: MARKED_MESSAGE,
            place_offset,
        });
        let assembler = &mut self.code_assembler;
        assembler.emit_load_effective(RSI_REGISTER, find_cell_field(self.slot_base, target_slot));
        assembler.emit_load_address(RDX_REGISTER, record_offset);
        assembler.emit_register_operation(MOV_OPCODE, RCX_REGISTER, RBP_REGISTER);
        self.uses_types_runtime = true;
        self.emit_value_routine(NPHP_CHECK_TYPE_ADDRESS, block_index);
        let assembler = &mut self.code_assembler;
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, stub_label);
    }

    /// The record of a check of a type (`runtime/type_checks.rs`).
    fn add_type_record(
        &mut self,
        (block_index, instruction_line): (usize, u32),
        (type_number, rule_number): (u32, u32),
        (function_index, parameter_index): (u32, u32),
    ) -> u32 {
        let place_offset = self.add_place_record(block_index, instruction_line);
        let script_function = &self.script_program.function_items[function_index as usize];
        let function_name = script_function.function_name.clone();
        let parameter_name = script_function
            .function_body
            .as_ref()
            .and_then(|function_body| {
                function_body
                    .list_parameter_names()
                    .nth(parameter_index as usize)
            })
            .map(String::from)
            .unwrap_or_default();
        self.align_constants();
        let record_offset = self.constant_bytes.len() as u32;
        for record_number in [
            type_number,
            rule_number,
            // 0 for what the function returns.
            parameter_index.wrapping_add(1),
            function_name.len() as u32,
            parameter_name.len() as u32,
            0,
        ] {
            self.add_constant(&record_number.to_le_bytes());
        }
        self.add_constant_link(place_offset);
        self.add_constant(function_name.as_bytes());
        self.add_constant(parameter_name.as_bytes());
        record_offset
    }

    /// Keeps whose rules the next call by name follows, for the functions
    /// of code from `eval` and nphp's own, in a program where that can
    /// differ.
    fn emit_call_rule(&mut self, block_index: usize) {
        if !self.keeps_call_rule {
            return;
        }
        let call_rule = CallRule::create_code(self.is_strict_place(block_index));
        self.code_assembler
            .emit_store_constant(CALL_RULE_FIELD, call_rule as i32);
    }

    /// Whether the file of the instruction being written has
    /// `declare(strict_types=1)`.
    fn is_strict_place(&self, block_index: usize) -> bool {
        let file_index = self.find_place_file(block_index);
        self.script_program.file_items[file_index].is_strict
    }

    /// The file of the instruction being written, by index: that of the
    /// function whose body a call copied there.
    fn find_place_file(&self, block_index: usize) -> usize {
        match self.inline_site {
            0 => self.block_file_items[block_index],
            inline_site => {
                let inline_call = &self.inline_site_items[inline_site as usize - 1];
                self.script_program.function_items[inline_call.function_index as usize]
                    .function_body
                    .as_ref()
                    .expect("an inlined function is declared")
                    .file_index
            }
        }
    }

    /// The record of a call by name (`runtime/stop_reports.rs`): its
    /// place, and where the function's number and the values are.
    fn add_found_record(
        &mut self,
        (block_index, line_number): (usize, u32),
        (callee_slot, argument_slot, argument_count): (u32, u32, u32),
    ) -> u32 {
        let place_offset = self.add_place_record(block_index, line_number);
        self.align_constants();
        let record_offset = self.constant_bytes.len() as u32;
        self.add_constant_link(place_offset);
        for slot_index in [callee_slot, argument_slot] {
            let (cell_kind, cell_value) = self.find_cell_place(slot_index);
            self.add_constant(&cell_kind.to_le_bytes());
            self.add_constant(&cell_value.to_le_bytes());
        }
        self.add_constant(&u64::from(argument_count).to_le_bytes());
        record_offset
    }

    /// Where a slot's cell is, as the runtime's records say it: 0 and an
    /// offset in the frame, or 1 and an address.
    fn find_cell_place(&self, slot_index: u32) -> (u64, u64) {
        let cell_field = find_cell_field(self.slot_base, slot_index);
        if cell_field & FRAME_OFFSET_FLAG != 0 {
            (0, u64::from(cell_field & !FRAME_OFFSET_FLAG))
        } else {
            (1, DATA_ADDRESS + u64::from(cell_field))
        }
    }

    /// One step of making a closure or of calling one.
    fn emit_closure_step(
        &mut self,
        (block_index, line_number): (usize, u32),
        target_slot: u32,
        closure_step: ClosureStep,
    ) {
        let slot_base = self.slot_base;
        let target_field = find_cell_field(slot_base, target_slot);
        let assembler = &mut self.code_assembler;
        match closure_step {
            ClosureStep::CreateClosure {
                function_index,
                first_slot,
                value_count,
                ..
            } => {
                assembler.emit_load_constant(RDI_REGISTER, i64::from(function_index));
                if value_count == 0 {
                    assembler.emit_load_constant(RSI_REGISTER, 0);
                } else {
                    assembler
                        .emit_load_effective(RSI_REGISTER, find_cell_field(slot_base, first_slot));
                }
                assembler.emit_load_constant(RDX_REGISTER, i64::from(value_count));
                assembler.emit_load_effective(RCX_REGISTER, target_field);
                self.emit_names_routine(NPHP_CREATE_CLOSURE_ADDRESS);
                self.emit_names_check(block_index, line_number);
            }
            ClosureStep::NameFunction { function_index } => {
                assembler.emit_load_constant(RDI_REGISTER, i64::from(function_index));
                assembler.emit_load_effective(RSI_REGISTER, target_field);
                self.emit_names_routine(NPHP_GIVE_FUNCTION_ADDRESS);
                self.emit_names_check(block_index, line_number);
            }
            ClosureStep::GiveFunction { callee_slot } => {
                assembler.emit_load_memory(RDI_REGISTER, find_cell_field(slot_base, callee_slot));
                assembler.emit_load_effective(RSI_REGISTER, target_field);
                self.emit_names_routine(NPHP_GIVE_FUNCTION_ADDRESS);
                self.emit_names_check(block_index, line_number);
            }
            ClosureStep::CopyIfSet { source_slot } => {
                assembler
                    .emit_load_effective(RDI_REGISTER, find_cell_field(slot_base, source_slot));
                assembler.emit_load_effective(RSI_REGISTER, target_field);
                self.emit_names_routine(NPHP_COPY_IF_SET_ADDRESS);
            }
            ClosureStep::WrapValue => {
                assembler.emit_load_effective(RDI_REGISTER, target_field);
                self.emit_names_routine(NPHP_WRAP_VALUE_ADDRESS);
                self.emit_names_check(block_index, line_number);
            }
            ClosureStep::ReadNumber { callee_slot } => {
                assembler.emit_load_memory(RDI_REGISTER, find_cell_field(slot_base, callee_slot));
                self.emit_names_routine(NPHP_READ_CALLEE_ADDRESS);
                self.emit_store_slot(target_slot, RAX_REGISTER);
            }
            // The first instruction of a closure's function, whose variable
            // has no value yet; or that of a copy of its body.
            ClosureStep::TakeValue { value_index, .. }
            | ClosureStep::CopyTaken { value_index, .. } => {
                let closure_field = match closure_step {
                    ClosureStep::CopyTaken { closure_slot, .. } => {
                        find_cell_field(slot_base, closure_slot)
                    }
                    _ => CALLED_CLOSURE_FIELD,
                };
                let is_copied = closure_field != CALLED_CLOSURE_FIELD;
                let counted_label = assembler.create_label();
                let done_label = assembler.create_label();
                let value_offset = FIRST_VALUE_OFFSET as u32 + CELL_SIZE * value_index;
                let is_near = value_offset + CELL_TAG_OFFSET < 0x80;
                if is_near {
                    assembler.emit_load_memory(RDX_REGISTER, closure_field);
                    // mov rcx, [rdx + tag]; mov rax, [rdx + value]
                    for (register_code, field_offset) in [
                        (RCX_REGISTER, value_offset + CELL_TAG_OFFSET),
                        (RAX_REGISTER, value_offset),
                    ] {
                        assembler.emit_base_operation(
                            &[0x48, 0x8B],
                            register_code,
                            RDX_REGISTER,
                            field_offset as u8,
                        );
                    }
                    let store_label = assembler.create_label();
                    assembler.emit_bytes(&[0x80, 0xF9, TEXT_TAG]); // cmp cl, TEXT
                    if is_copied {
                        // A reference's use is counted here.
                        assembler.emit_jump_if(BELOW_CONDITION, store_label);
                        // cmp cl, REFERENCE
                        assembler.emit_bytes(&[0x80, 0xF9, crate::native_layout::REFERENCE_TAG]);
                        assembler.emit_jump_if(NOT_EQUAL_CONDITION, counted_label);
                        assembler.emit_bytes(&[0xFF, 0x00]); // inc dword [rax]
                    } else {
                        assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, counted_label);
                    }
                    assembler.place_label(store_label);
                    if is_copied {
                        self.emit_pair_release(target_slot, (RAX_REGISTER, RCX_REGISTER));
                    }
                    let assembler = &mut self.code_assembler;
                    assembler.emit_store_memory(target_field, RAX_REGISTER);
                    assembler.emit_store_memory(target_field + CELL_TAG_OFFSET, RCX_REGISTER);
                    assembler.emit_jump(done_label);
                    assembler.place_label(counted_label);
                }
                if is_copied {
                    // What an earlier turn left there, then the closure
                    // where the routine finds it.
                    self.emit_release_check(target_slot, RAX_REGISTER);
                    self.code_assembler
                        .emit_store_tag(find_tag_field(slot_base, target_slot), UNSET_TAG);
                    self.code_assembler
                        .emit_load_memory(RAX_REGISTER, closure_field);
                    self.code_assembler
                        .emit_store_memory(CALLED_CLOSURE_FIELD, RAX_REGISTER);
                }
                let assembler = &mut self.code_assembler;
                assembler.emit_load_constant(RDI_REGISTER, i64::from(value_index));
                assembler.emit_load_effective(RSI_REGISTER, target_field);
                self.emit_names_routine(NPHP_TAKE_CAPTURED_ADDRESS);
                self.code_assembler.place_label(done_label);
            }
        }
    }

    /// Goes to `other_label` when the slot holds no closure of the program's
    /// function, with every value it takes along
    /// ([`crate::closure_blocks::ClosureView::calls_function`]).
    fn emit_closure_look(
        &mut self,
        checked_slot: u32,
        (function_index, is_named): (u32, bool),
        other_label: CodeLabel,
    ) {
        let checked_field = find_cell_field(self.slot_base, checked_slot);
        let assembler = &mut self.code_assembler;
        assembler.emit_compare_byte(
            find_tag_field(self.slot_base, checked_slot),
            crate::native_layout::CLOSURE_TAG,
        );
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, other_label);
        assembler.emit_load_memory(RDX_REGISTER, checked_field);
        // cmp qword [rdx + number], function_index
        assembler.emit_base_operation(&[0x48, 0x81], 7, RDX_REGISTER, FUNCTION_NUMBER_OFFSET as u8);
        assembler.emit_bytes(&function_index.to_le_bytes());
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, other_label);
        // The mark of the script's own program, 0, then whether it is
        // named and whether it lacks a value.
        assembler.emit_load_constant(RCX_REGISTER, i64::from(is_named) << 32);
        assembler.emit_base_operation(
            &[0x48, 0x3B],
            RCX_REGISTER,
            RDX_REGISTER,
            PROGRAM_MARK_OFFSET as u8,
        );
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, other_label);
    }

    /// `target = $name(value, size: value)`: the runtime puts the values
    /// in the order of the function's parameters, then the call is as one
    /// with no names ([`Self::emit_call_found`]).
    fn emit_named_call(
        &mut self,
        bytecode_program: &BytecodeProgram,
        (block_index, line_number, last_line): (usize, u32, u32),
        (target_slot, callee_slot, argument_slot): (u32, u32, u32),
        named_index: u32,
    ) {
        self.emit_call_rule(block_index);
        let list_offset = self.find_name_list(bytecode_program, named_index);
        let table_offset = self.find_function_table(bytecode_program);
        let call_found_label = *self
            .call_found_label
            .get_or_insert_with(|| self.code_assembler.create_label());
        // What the call keeps while its function runs.
        let assembler = &mut self.code_assembler;
        assembler.emit_move_stack(NAMED_STATE_SIZE, false);
        assembler.emit_load_memory(RAX_REGISTER, find_cell_field(self.slot_base, callee_slot));
        assembler.emit_stack_operation(MOV_OPCODE, RAX_REGISTER, 0);
        assembler.emit_load_effective(RAX_REGISTER, find_cell_field(self.slot_base, argument_slot));
        assembler.emit_stack_operation(MOV_OPCODE, RAX_REGISTER, 8);
        assembler.emit_bytes(&[0x48, 0x89, 0xE7]); // mov rdi, rsp
        assembler.emit_load_address(RSI_REGISTER, list_offset);
        assembler.emit_load_address(RDX_REGISTER, table_offset);
        assembler.emit_load_effective(RCX_REGISTER, self.switch_field);
        self.emit_names_routine(NPHP_PLACE_ARGUMENTS_ADDRESS);
        // A value left out stops at the last value's line, anything else
        // at the call's.
        self.emit_notice_check(block_index);
        let last_stub = self.add_runtime_stub(block_index, last_line);
        let other_stub = self.add_runtime_stub(block_index, line_number);
        let assembler = &mut self.code_assembler;
        let placed_label = assembler.create_label();
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, placed_label);
        assembler.emit_stack_operation(0x8B, RCX_REGISTER, 48);
        assembler.emit_register_operation(TEST_OPCODE, RCX_REGISTER, RCX_REGISTER);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, last_stub);
        assembler.emit_jump(other_stub);
        assembler.place_label(placed_label);
        let assembler = &mut self.code_assembler;
        assembler.emit_stack_operation(0x8B, RAX_REGISTER, 0);
        assembler.emit_stack_operation(0x8B, RSI_REGISTER, 8);
        assembler.emit_stack_operation(0x8B, RDX_REGISTER, 16);
        assembler.emit_call(call_found_label);
        let found_place = self.add_place_record(block_index, line_number);
        self.add_trace_entry(NAMED_KIND, found_place);
        let done_label = self.code_assembler.create_label();
        let assembler = &mut self.code_assembler;
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, done_label);
        assembler.emit_bytes(&[0x48, 0x89, 0xE7]); // mov rdi, rsp
        assembler.emit_register_operation(MOV_OPCODE, RSI_REGISTER, RAX_REGISTER);
        self.emit_names_routine(NPHP_MARK_USER_CALL_ADDRESS);
        self.code_assembler.place_label(done_label);
        self.emit_names_check(block_index, line_number);
        // The values had a block of their own only when they are many.
        let released_label = self.code_assembler.create_label();
        let assembler = &mut self.code_assembler;
        assembler.emit_stack_operation(0x8B, RAX_REGISTER, 24);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, released_label);
        assembler.emit_bytes(&[0x48, 0x89, 0xE7]); // mov rdi, rsp
        self.emit_names_routine(NPHP_RELEASE_PLACES_ADDRESS);
        self.code_assembler.place_label(released_label);
        self.code_assembler.emit_move_stack(NAMED_STATE_SIZE, true);
        self.emit_take_return(target_slot);
    }

    /// The offset in the constant data of the names of a call's last
    /// values (`runtime/named_calls.rs`), made the first time: how many
    /// values come before, how many names, then where the bytes of each
    /// are and how many.
    fn find_name_list(&mut self, bytecode_program: &BytecodeProgram, named_index: u32) -> u32 {
        if let Some(&list_offset) = self.name_list_map.get(&named_index) {
            return list_offset;
        }
        let named_arguments = &bytecode_program.named_call_items[named_index as usize];
        let argument_names = &named_arguments.argument_names;
        let mut list_bytes = Vec::new();
        list_bytes.extend_from_slice(&named_arguments.positional_count.to_le_bytes());
        list_bytes.extend_from_slice(&(argument_names.len() as u32).to_le_bytes());
        let mut name_offset = 8 + 8 * argument_names.len();
        for argument_name in argument_names {
            list_bytes.extend_from_slice(&(name_offset as u32).to_le_bytes());
            list_bytes.extend_from_slice(&(argument_name.len() as u32).to_le_bytes());
            name_offset += argument_name.len();
        }
        for argument_name in argument_names {
            list_bytes.extend_from_slice(argument_name.as_bytes());
        }
        let list_offset = self.add_constant(&list_bytes);
        self.name_list_map.insert(named_index, list_offset);
        list_offset
    }

    /// Takes the value a function left into `target_slot`: moved, with
    /// its count of uses.
    fn emit_take_return(&mut self, target_slot: u32) {
        self.emit_release_check(target_slot, RAX_REGISTER);
        let assembler = &mut self.code_assembler;
        assembler.emit_load_memory(RAX_REGISTER, RETURN_CELL_FIELD);
        assembler.emit_load_memory(RCX_REGISTER, RETURN_CELL_FIELD + CELL_TAG_OFFSET);
        assembler.emit_store_memory(find_cell_field(self.slot_base, target_slot), RAX_REGISTER);
        assembler.emit_store_memory(find_tag_field(self.slot_base, target_slot), RCX_REGISTER);
        assembler.emit_store_tag(RETURN_CELL_FIELD + CELL_TAG_OFFSET, UNSET_TAG);
        if self.allows_held {
            self.held_value = Some(HeldValue {
                slot_index: target_slot,
                tag_register: Some(RCX_REGISTER),
                is_stored: true,
                is_element: false,
            });
        }
    }

    /// call_found(rax = a function's number, rsi = the first of its
    /// values' cells, rdx = how many): calls a function found by name,
    /// whose value is then in the return cell; gives rax 0, or the length
    /// of the message of why the call fails. The runtime works the call
    /// out first (`call_user_func`, nphp's own functions); a function of
    /// the script is then called through its entrance.
    fn emit_call_found(&mut self, bytecode_program: &BytecodeProgram, block_labels: &[CodeLabel]) {
        let routine_label = self.call_found_label.expect("a call needs the routine");
        let table_offset = self.find_function_table(bytecode_program);
        let function_index_items: Vec<u32> = (0..bytecode_program.function_block_items.len()
            as u32)
            .filter(|&function_index| find_frame_size(bytecode_program, function_index).is_some())
            .collect();
        let pick_label = self.find_label(self.runtime_labels.pick_number);
        let assembler = &mut self.code_assembler;
        let failed_label = assembler.create_label();
        let other_label = assembler.create_label();
        let script_label = assembler.create_label();
        let direct_label = assembler.create_label();
        let entrance_labels: Vec<CodeLabel> = function_index_items
            .iter()
            .map(|_| assembler.create_label())
            .collect();
        assembler.place_label(routine_label);
        // A function of the script (a number below their count, which the
        // others aren't, unsigned) needs nothing worked out first.
        let function_count = bytecode_program.function_block_items.len() as i32;
        let extension_count = self.carried_extensions.count_functions() as i32;
        assembler.emit_compare_constant(RAX_REGISTER, function_count + extension_count);
        assembler.emit_jump_if(BELOW_CONDITION, direct_label);
        // A closure of the program: noted for its function, which takes
        // its values from there, and called by its function's number.
        if self.script_program.makes_closures {
            let general_label = assembler.create_label();
            assembler.emit_register_operation(MOV_OPCODE, RCX_REGISTER, RAX_REGISTER);
            assembler.emit_shift_right(RCX_REGISTER, CLOSURE_NUMBER_BASE.trailing_zeros() as u8);
            assembler.emit_compare_constant(RCX_REGISTER, 1);
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
            // The address: the bits below.
            assembler.emit_register_operation(MOV_OPCODE, RCX_REGISTER, RAX_REGISTER);
            // btr rcx, 60
            let base_bit = CLOSURE_NUMBER_BASE.trailing_zeros() as u8;
            assembler.emit_bytes(&[0x48, 0x0F, 0xBA, 0xF1, base_bit]);
            // cmp dword [rcx + mark], 0: a closure of code from `eval` has one.
            assembler.emit_base_operation(&[0x83], 7, RCX_REGISTER, PROGRAM_MARK_OFFSET as u8);
            assembler.emit_bytes(&[0]);
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
            assembler.emit_store_memory(CALLED_CLOSURE_FIELD, RCX_REGISTER);
            // mov rax, [rcx + number]
            assembler.emit_base_operation(
                &[0x48, 0x8B],
                RAX_REGISTER,
                RCX_REGISTER,
                FUNCTION_NUMBER_OFFSET as u8,
            );
            assembler.emit_jump(routine_label);
            assembler.place_label(general_label);
        }
        // The call's state, which the runtime works out, on the stack
        // (which is then aligned for calls).
        assembler.emit_move_stack(24, false);
        assembler.emit_stack_operation(MOV_OPCODE, RAX_REGISTER, 0);
        assembler.emit_stack_operation(MOV_OPCODE, RSI_REGISTER, 8);
        assembler.emit_stack_operation(MOV_OPCODE, RDX_REGISTER, 16);
        assembler.emit_bytes(&[0x48, 0x89, 0xE7]); // mov rdi, rsp
        assembler.emit_load_address(RSI_REGISTER, table_offset);
        assembler.emit_load_effective(RDX_REGISTER, self.switch_field);
        assembler.emit_load_effective(RCX_REGISTER, self.constant_field);
        assembler.emit_call_address(NPHP_RESOLVE_CALL_ADDRESS);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, failed_label);
        assembler.emit_stack_operation(0x8B, RAX_REGISTER, 0);
        // rand(): a number between the minimum and the maximum.
        assembler.emit_compare_constant(RAX_REGISTER, RAND_FUNCTION as i32);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, other_label);
        assembler.emit_stack_operation(0x8B, RDI_REGISTER, 8);
        assembler.emit_stack_operation(0x8B, RSI_REGISTER, 16);
        assembler.emit_call(pick_label);
        assembler.emit_store_memory(RETURN_CELL_FIELD, RAX_REGISTER);
        assembler.emit_store_tag(RETURN_CELL_FIELD + CELL_TAG_OFFSET, INTEGER_TAG);
        assembler.emit_move_stack(24, true);
        assembler.emit_bytes(&[0x31, 0xC0]); // xor eax, eax
        assembler.emit_return();
        // Another of nphp's own functions: what it gives, worked out.
        assembler.place_label(other_label);
        assembler.emit_compare_constant(RAX_REGISTER, GIVEN_VALUE as i32);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, script_label);
        assembler.emit_stack_operation(0x8B, RAX_REGISTER, 8);
        assembler.emit_stack_operation(0x8B, RCX_REGISTER, 16);
        assembler.emit_store_memory(RETURN_CELL_FIELD, RAX_REGISTER);
        assembler.emit_store_memory(RETURN_CELL_FIELD + CELL_TAG_OFFSET, RCX_REGISTER);
        assembler.emit_move_stack(24, true);
        assembler.emit_bytes(&[0x31, 0xC0]); // xor eax, eax
        assembler.emit_return();
        assembler.place_label(failed_label);
        assembler.emit_move_stack(24, true);
        assembler.emit_return();
        // A function of the script: found by its number.
        assembler.place_label(script_label);
        assembler.emit_stack_operation(0x8B, RSI_REGISTER, 8);
        assembler.emit_stack_operation(0x8B, RDX_REGISTER, 16);
        assembler.emit_move_stack(24, true);
        assembler.place_label(direct_label);
        if let Some(eval_labels) = self.eval_labels {
            assembler.place_label(eval_labels.function_dispatch);
        }
        let extension_label = assembler.create_label();
        if extension_count > 0 {
            assembler.emit_compare_constant(RAX_REGISTER, function_count);
            assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, extension_label);
        }
        emit_number_search(assembler, &function_index_items, &entrance_labels);
        for (&function_index, &entrance_label) in function_index_items.iter().zip(&entrance_labels)
        {
            self.emit_function_entrance(
                bytecode_program,
                function_index,
                entrance_label,
                block_labels,
            );
        }
        if extension_count > 0 {
            self.code_assembler.place_label(extension_label);
            self.emit_extension_entrances();
        }
        self.uses_names_runtime = true;
    }

    /// The entrances of the extensions' functions for calls by name (rax =
    /// the number, rsi = the first of the values' cells, rdx = how many;
    /// the stack as call_found found it): one for all those of an
    /// extension, but for a function that calls the script, which a stack
    /// trace must find. Each gives what call_found gives.
    fn emit_extension_entrances(&mut self) {
        let carried_extensions = std::mem::take(&mut self.carried_extensions);
        for (carried_index, carried_extension) in
            carried_extensions.carried_items.iter().enumerate()
        {
            let next_label = self.code_assembler.create_label();
            let extension_facts = carried_extension.extension_facts;
            let first_number = carried_extension.first_number;
            let is_last = carried_index + 1 == carried_extensions.carried_items.len();
            if !is_last {
                let end_number = first_number + extension_facts.function_count as u32;
                let assembler = &mut self.code_assembler;
                assembler.emit_compare_constant(RAX_REGISTER, end_number as i32);
                assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, next_label);
            }
            if let Some(open_address) = carried_extension.open_address {
                self.emit_piece_opening(carried_extension.compiled_piece, open_address);
            }
            for function_index in 0..extension_facts.function_count {
                let function_facts = crate::extension_registry::find_entry(
                    (extension_facts.first_function + function_index) as FunctionIndex,
                )
                .function_facts;
                if !function_facts.calls_script {
                    continue;
                }
                let other_label = self.code_assembler.create_label();
                let assembler = &mut self.code_assembler;
                assembler.emit_compare_constant(
                    RAX_REGISTER,
                    (first_number + function_index as u32) as i32,
                );
                assembler.emit_jump_if(NOT_EQUAL_CONDITION, other_label);
                let frame_size = CALL_TRACE_SIZE - CELL_SIZE;
                self.emit_extension_entrance(
                    carried_extension,
                    Some((function_facts.function_name, frame_size)),
                );
                self.code_assembler.place_label(other_label);
            }
            self.emit_extension_entrance(carried_extension, None);
            self.code_assembler.place_label(next_label);
        }
        self.carried_extensions = carried_extensions;
    }

    /// Makes the code of an extension's piece one that can be run, the first
    /// time something of it is used: every register but r11 stays as it is.
    /// Linux refuses when it has no memory left for its own records, or
    /// where a rule of the machine forbids it: the program says so and ends
    /// then.
    fn emit_piece_opening(&mut self, compiled_piece: &CompiledPiece, open_address: u32) {
        let (_, piece_code) = compiled_piece.split_parts();
        let report_label = self.find_label(self.runtime_labels.report_message);
        let message_offset = match self.opening_failure_offset {
            Some(message_offset) => message_offset,
            None => {
                let message_offset = self.add_constant(OPENING_FAILURE);
                self.opening_failure_offset = Some(message_offset);
                message_offset
            }
        };
        let assembler = &mut self.code_assembler;
        let open_label = assembler.create_label();
        let done_label = assembler.create_label();
        assembler.emit_bytes(&[0x80, 0x3C, 0x25]); // cmp byte [address], 0
        assembler.emit_bytes(&open_address.to_le_bytes());
        assembler.emit_bytes(&[0]);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, done_label);
        // push rax, rdi, rsi, rdx, rcx, r8, r9
        assembler.emit_bytes(&[0x50, 0x57, 0x56, 0x52, 0x51, 0x41, 0x50, 0x41, 0x51]);
        assembler.emit_load_constant(RAX_REGISTER, MPROTECT_SYSCALL);
        assembler.emit_load_constant(RDI_REGISTER, compiled_piece.code_address as i64);
        assembler.emit_load_constant(RSI_REGISTER, piece_code.len() as i64);
        assembler.emit_load_constant(RDX_REGISTER, 0b101); // to read and to run
        assembler.emit_syscall();
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, open_label);
        // The runtime may have called this, with its own rbx.
        assembler.emit_load_constant(RBX_REGISTER, DATA_ADDRESS as i64);
        assembler.emit_load_address(RSI_REGISTER, message_offset);
        assembler.emit_load_constant(RDX_REGISTER, OPENING_FAILURE.len() as i64);
        assembler.emit_jump(report_label);
        assembler.place_label(open_label);
        assembler.emit_bytes(&[0xC6, 0x04, 0x25]); // mov byte [address], 1
        assembler.emit_bytes(&open_address.to_le_bytes());
        assembler.emit_bytes(&[1]);
        assembler.emit_bytes(&[0x41, 0x59, 0x41, 0x58, 0x59, 0x5A, 0x5E, 0x5F, 0x58]);
        assembler.place_label(done_label);
    }

    /// The routines through which the runtime asks a piece that isn't open
    /// for a setting or a constant (`nphp_ask_extension`).
    fn emit_late_asks(&mut self) {
        let late_labels: Vec<CodeLabel> = self
            .late_ask_items
            .iter()
            .map(|&(ask_label, _)| ask_label)
            .collect();
        let late_pieces: Vec<(&'static CompiledPiece, u32)> = self
            .carried_extensions
            .carried_items
            .iter()
            .filter(|carried_extension| carried_extension.has_named_values())
            .filter_map(|carried_extension| {
                Some((
                    carried_extension.compiled_piece,
                    carried_extension.open_address?,
                ))
            })
            .collect();
        for (ask_label, (compiled_piece, open_address)) in late_labels.into_iter().zip(late_pieces)
        {
            self.code_assembler.place_label(ask_label);
            self.emit_piece_opening(compiled_piece, open_address);
            self.code_assembler
                .emit_jump_address(compiled_piece.ask_address);
        }
    }

    /// One entrance; `traced_call` is the name of a function that calls
    /// the script and the size its frame has for a stack trace.
    fn emit_extension_entrance(
        &mut self,
        carried_extension: &CarriedExtension,
        traced_call: Option<(&str, u32)>,
    ) {
        let compiled_piece = carried_extension.compiled_piece;
        let keeps_call_rule = self.keeps_call_rule;
        let assembler = &mut self.code_assembler;
        let stack_size = 8 + traced_call.map_or(0, |_| CALL_TRACE_SIZE);
        let return_label = assembler.create_label();
        // 8 bytes, so the stack is aligned for calls.
        assembler.emit_move_stack(stack_size, false);
        assembler.emit_bytes(&[0x48, 0x8D, 0xB8]); // lea rdi, [rax + disp32]
        assembler.emit_bytes(&(-(carried_extension.first_number as i32)).to_le_bytes());
        if keeps_call_rule {
            // Whether code with `strict_types` calls, on the count.
            const _: () = assert!(CallRule::StrictCode as u64 == 2);
            assembler.emit_load_memory(RAX_REGISTER, CALL_RULE_FIELD);
            assembler.emit_bytes(&[0x48, 0xD1, 0xE8]); // shr rax, 1
            assembler.emit_bytes(&[0x48, 0xC1, 0xE0, 32]); // shl rax, 32
            const _: () = assert!(crate::extension_calls::STRICT_CALL_FLAG == 1 << 32);
            assembler.emit_bytes(&[0x48, 0x09, 0xC2]); // or rdx, rax
        }
        assembler.emit_load_constant(RCX_REGISTER, carried_extension.place_address as i64);
        if traced_call.is_some() {
            Self::emit_call_trace(assembler, return_label);
        } else {
            assembler.emit_bytes(&[0x45, 0x31, 0xC0]); // xor r8d, r8d
        }
        assembler.emit_call_address(compiled_piece.slots_address);
        assembler.place_return_label(return_label);
        if let Some((function_name, frame_size)) = traced_call {
            let call_record = self.add_named_record(None, function_name, (0, frame_size, 0));
            self.trace_entry_items
                .push((return_label, ENTRANCE_KIND, call_record));
        }
        let assembler = &mut self.code_assembler;
        let failed_label = assembler.create_label();
        assembler.emit_move_stack(stack_size, true);
        assembler.emit_bytes(&[0x83, 0xFA, FAILED_CALL_TAG]); // cmp edx, imm8
        assembler.emit_jump_if(EQUAL_CONDITION, failed_label);
        assembler.emit_store_memory(RETURN_CELL_FIELD, RAX_REGISTER);
        assembler.emit_store_memory(RETURN_CELL_FIELD + CELL_TAG_OFFSET, RDX_REGISTER);
        assembler.emit_bytes(&[0x31, 0xC0]); // xor eax, eax
        assembler.place_label(failed_label);
        assembler.emit_return();
    }

    /// What a function that calls the script has on the stack for a stack
    /// trace (`runtime/extension_place.rs`), at the bottom of the stack: r8
    /// is its address.
    fn emit_call_trace(assembler: &mut CodeAssembler, return_label: CodeLabel) {
        assembler.emit_load_label_address(RAX_REGISTER, return_label);
        assembler.emit_stack_operation(MOV_OPCODE, RAX_REGISTER, 0);
        assembler.emit_stack_operation(MOV_OPCODE, RBP_REGISTER, 8);
        assembler.emit_bytes(&[0x49, 0x89, 0xE0]); // mov r8, rsp
    }

    /// The addresses of a call's values, where they are, in the first
    /// registers: those of `call_bits` that are temporary values, whose
    /// slots it gives, are let go of after the call.
    fn emit_call_operands(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        (argument_items, call_bits): (&[PartOperand], u8),
    ) -> Vec<u32> {
        const ARGUMENT_REGISTERS: [RegisterCode; SHORT_ARGUMENT_COUNT] =
            [RDI_REGISTER, RSI_REGISTER, RDX_REGISTER, RCX_REGISTER];
        let mut moved_slots = Vec::new();
        for (argument_index, part_operand) in argument_items.iter().enumerate() {
            let value_operand = part_operand
                .find_operand()
                .expect("a call has an operand for each value");
            if let ValueOperand::SlotValue(slot_index) = value_operand
                && call_bits & 1 << argument_index != 0
            {
                moved_slots.push(slot_index);
            }
            // One with no value was replaced before.
            self.emit_operand_address(
                bytecode_program,
                ARGUMENT_REGISTERS[argument_index],
                value_operand,
                block_index,
                0,
            );
        }
        moved_slots
    }

    /// A call of a function on arrays, whose values are looked at where
    /// they are, in the piece of the runtime for them.
    fn emit_array_call(
        &mut self,
        bytecode_program: &BytecodeProgram,
        (block_index, line_number): (usize, u32),
        (function_number, target_slot): (i64, u32),
        (argument_items, call_bits): (&[PartOperand], u8),
    ) {
        if is_text_function(function_number) {
            return self.emit_text_call(
                bytecode_program,
                (block_index, line_number),
                (function_number, target_slot),
                (argument_items, call_bits),
            );
        }
        debug_assert!(self.number_use.calls_array_functions);
        let key_way = if self.writes_ordinary_form {
            None
        } else {
            self.emit_key_test(bytecode_program, function_number, argument_items)
                .or_else(|| self.emit_end_look(function_number, argument_items))
        };
        if let Some((general_label, _)) = key_way {
            self.code_assembler.begin_cold_code();
            self.code_assembler.place_label(general_label);
        }
        let moved_slots =
            self.emit_call_operands(bytecode_program, block_index, (argument_items, call_bits));
        let mut call_facts = argument_items.len() as u64;
        if call_bits & STRICT_CALL_BIT != 0 {
            call_facts |= STRICT_CALL_FACT;
        }
        // The new array may take the block of the one in the target, when
        // the function does not look at that one.
        let own_count = argument_items
            .iter()
            .filter(|part_operand| {
                part_operand.find_operand() == Some(ValueOperand::SlotValue(target_slot))
            })
            .count();
        // A list may take the other's values in its own block.
        let joins_own =
            function_number == MERGE_FUNCTION && argument_items.len() == 2 && own_count == 1;
        if gives_new_array(function_number)
            && !self.holds_no_text(target_slot)
            && (own_count == 0 || joins_own)
        {
            let target_field = find_cell_field(self.slot_base, target_slot);
            self.code_assembler
                .emit_load_effective(RAX_REGISTER, target_field);
            self.code_assembler
                .emit_store_memory(SPARE_CELL_FIELD, RAX_REGISTER);
        }
        let assembler = &mut self.code_assembler;
        let has_fourth = argument_items.len() == SHORT_ARGUMENT_COUNT;
        if has_fourth {
            assembler.emit_bytes(&[0x49, 0x89, 0xC9]); // mov r9, rcx
        }
        assembler.emit_load_constant(RCX_REGISTER, call_facts as i64);
        let entry_address = if joins_own {
            Some(NPHP_JOIN_OWN_LIST_ADDRESS)
        } else {
            find_array_entry(function_number)
        };
        match entry_address {
            Some(entry_address) => assembler.emit_call_address(entry_address),
            None => {
                assembler.emit_bytes(&[0x49, 0xC7, 0xC0]); // mov r8, imm32
                assembler.emit_bytes(&(function_number as i32).to_le_bytes());
                assembler.emit_call_address(NPHP_CALL_ARRAY_ADDRESS);
            }
        }
        self.emit_result_checks(block_index, line_number);
        if let Some((_, given_label)) = key_way {
            self.code_assembler.emit_jump(given_label);
            self.code_assembler.end_cold_code();
            self.code_assembler.place_label(given_label);
        }
        self.emit_given_value(bytecode_program, block_index, target_slot, &moved_slots);
    }

    /// A call of a function that changes the array of a variable, in the
    /// piece of the runtime for arrays, which lets go of the values.
    fn emit_array_change(
        &mut self,
        (block_index, line_number): (usize, u32),
        (target_slot, changed_slot): (u32, u32),
        (argument_slot, argument_count): (u32, u32),
        (function_place, call_bits): (u8, u8),
    ) {
        let mut call_facts = u64::from(argument_count);
        for (is_so, call_fact) in [
            (call_bits & STRICT_CALL_BIT != 0, CHANGE_STRICT_FACT),
            (call_bits & SPREAD_CHANGE_BIT != 0, CHANGE_SPREAD_FACT),
            (target_slot != NO_RESULT_SLOT, CHANGE_RESULT_FACT),
        ] {
            if is_so {
                call_facts |= call_fact;
            }
        }
        let changed_field = find_cell_field(self.slot_base, changed_slot);
        let argument_field = find_cell_field(self.slot_base, argument_slot);
        let function_number = FIRST_ARRAY_FUNCTION - i64::from(function_place);
        let assembler = &mut self.code_assembler;
        assembler.emit_load_effective(RDI_REGISTER, changed_field);
        assembler.emit_load_effective(RSI_REGISTER, argument_field);
        if function_number == crate::value_rules::TAKE_INNER_FUNCTION {
            assembler.emit_load_constant(RDX_REGISTER, i64::from(call_bits >> INNER_PLACE_SHIFT));
            assembler.emit_call_address(NPHP_TAKE_INNER_ARRAY_ADDRESS);
            return;
        }
        if crate::value_rules::is_written_join(function_number) {
            call_facts = u64::from(argument_count) | u64::from(call_bits) << KEY_PARTS_SHIFT;
        }
        assembler.emit_load_constant(RDX_REGISTER, call_facts as i64);
        assembler.emit_load_constant(RCX_REGISTER, function_number);
        assembler.emit_call_address(match function_number {
            crate::value_rules::PUSH_VALUES_FUNCTION => NPHP_PUSH_ARRAY_VALUES_ADDRESS,
            crate::value_rules::POP_VALUE_FUNCTION => NPHP_POP_ARRAY_VALUE_ADDRESS,
            crate::value_rules::SHIFT_VALUE_FUNCTION => NPHP_SHIFT_ARRAY_VALUE_ADDRESS,
            crate::value_rules::UNSHIFT_VALUES_FUNCTION => NPHP_UNSHIFT_ARRAY_VALUES_ADDRESS,
            crate::value_rules::SPLICE_ARRAY_FUNCTION => NPHP_SPLICE_ARRAY_ADDRESS,
            _ => NPHP_JOIN_WRITTEN_ITEMS_ADDRESS,
        });
        self.emit_result_checks(block_index, line_number);
        if target_slot != NO_RESULT_SLOT {
            self.emit_pair_store(target_slot);
        }
    }

    /// A call of a function that prints or formats, in the piece of the
    /// runtime for them, with the addresses of its values.
    fn emit_text_call(
        &mut self,
        bytecode_program: &BytecodeProgram,
        (block_index, line_number): (usize, u32),
        (function_number, target_slot): (i64, u32),
        (argument_items, call_bits): (&[PartOperand], u8),
    ) {
        let length_way = if self.writes_ordinary_form {
            None
        } else {
            self.emit_length_look(function_number, argument_items)
        };
        if let Some((general_label, _)) = length_way {
            self.code_assembler.begin_cold_code();
            self.code_assembler.place_label(general_label);
        }
        let moved_slots =
            self.emit_call_operands(bytecode_program, block_index, (argument_items, call_bits));
        let mut call_facts = argument_items.len() as i32;
        if call_bits & STRICT_CALL_BIT != 0 {
            call_facts |= STRICT_CALL_FACT as i32;
        }
        // The string it may write over.
        let entry_address = find_text_entry(function_number);
        let has_spare = gives_new_text(function_number)
            && entry_address != NPHP_CALL_TEXT_ADDRESS
            && !self.holds_no_text(target_slot)
            && argument_items
                .iter()
                .all(|argument_operand| argument_operand.find_slot() != Some(target_slot));
        if has_spare {
            self.code_assembler
                .emit_load_effective(RAX_REGISTER, find_cell_field(self.slot_base, target_slot));
        }
        let assembler = &mut self.code_assembler;
        assembler.emit_bytes(&[0x49, 0xC7, 0xC0]); // mov r8, imm32
        assembler.emit_bytes(&(function_number as i32).to_le_bytes());
        assembler.emit_bytes(&[0x49, 0xC7, 0xC1]); // mov r9, imm32
        assembler.emit_bytes(&call_facts.to_le_bytes());
        if has_spare {
            assembler.emit_bytes(&[0x48, 0xC1, 0xE0, TARGET_CELL_SHIFT as u8]); // shl rax, imm8
            assembler.emit_bytes(&[0x49, 0x09, 0xC1]); // or r9, rax
        }
        assembler.emit_call_address(entry_address);
        self.emit_result_checks(block_index, line_number);
        if let Some((_, given_label)) = length_way {
            self.code_assembler.emit_jump(given_label);
            self.code_assembler.end_cold_code();
            self.code_assembler.place_label(given_label);
        }
        self.emit_given_value(bytecode_program, block_index, target_slot, &moved_slots);
    }

    /// A call of an extension's function whose values are looked at where
    /// they are: its short entry in the extension's piece, with the cells'
    /// addresses in the first registers.
    fn emit_extension_call(
        &mut self,
        bytecode_program: &BytecodeProgram,
        (block_index, line_number): (usize, u32),
        (function_index, target_slot): (FunctionIndex, u32),
        (argument_items, call_bits): (&[PartOperand], u8),
    ) {
        let moved_slots =
            self.emit_call_operands(bytecode_program, block_index, (argument_items, call_bits));
        let (carried_extension, _) = self.carried_extensions.find_function(function_index);
        let place_address = carried_extension.place_address;
        let entry_address = self.carried_extensions.find_short_entry(function_index);
        let assembler = &mut self.code_assembler;
        let argument_count = argument_items.len() as u32;
        if call_bits & STRICT_CALL_BIT != 0 {
            let call_facts = crate::extension_calls::STRICT_CALL_FLAG | u64::from(argument_count);
            assembler.emit_bytes(&[0x49, 0xB8]); // mov r8, imm64
            assembler.emit_bytes(&call_facts.to_le_bytes());
        } else {
            assembler.emit_load_extended_constant(0, argument_count);
        }
        assembler.emit_load_extended_constant(1, place_address as u32);
        assembler.emit_call_address(entry_address);
        self.emit_extension_value(
            bytecode_program,
            (block_index, line_number),
            target_slot,
            &moved_slots,
        );
    }

    /// A call of an extension's function with its values in slots of their
    /// own.
    fn emit_slots_call(
        &mut self,
        bytecode_program: &BytecodeProgram,
        (block_index, line_number): (usize, u32),
        (function_index, target_slot, is_strict): (FunctionIndex, u32, bool),
        (argument_slot, argument_count): (u32, u32),
    ) {
        let (carried_extension, function_entry) =
            self.carried_extensions.find_function(function_index);
        let function_facts = function_entry.function_facts;
        let place_address = carried_extension.place_address;
        let slots_address = carried_extension.compiled_piece.slots_address;
        let mut call_facts = u64::from(argument_count);
        if is_strict {
            call_facts |= crate::extension_calls::STRICT_CALL_FLAG;
        }
        let first_field = find_cell_field(self.slot_base, argument_slot);
        let assembler = &mut self.code_assembler;
        let return_label = assembler.create_label();
        if function_facts.calls_script {
            assembler.emit_move_stack(CALL_TRACE_SIZE, false);
            Self::emit_call_trace(assembler, return_label);
        } else {
            assembler.emit_bytes(&[0x45, 0x31, 0xC0]); // xor r8d, r8d
        }
        assembler.emit_load_constant(RDI_REGISTER, i64::from(function_entry.function_index));
        assembler.emit_load_effective(RSI_REGISTER, first_field);
        assembler.emit_load_constant(RDX_REGISTER, call_facts as i64);
        assembler.emit_load_constant(RCX_REGISTER, place_address as i64);
        assembler.emit_call_address(slots_address);
        assembler.place_return_label(return_label);
        if function_facts.calls_script {
            assembler.emit_move_stack(CALL_TRACE_SIZE, true);
            let place_offset = self.add_place_record(block_index, line_number);
            let call_record =
                self.add_named_record(Some(place_offset), function_facts.function_name, (0, 0, 0));
            self.trace_entry_items
                .push((return_label, CALL_KIND, call_record));
        }
        let moved_slots: Vec<u32> = (argument_slot..argument_slot + argument_count).collect();
        self.emit_extension_value(
            bytecode_program,
            (block_index, line_number),
            target_slot,
            &moved_slots,
        );
    }

    /// After a call of an extension's function: its warnings, its error, or
    /// its value (rax, with its tag in rdx) in `target_slot`; then the
    /// arrays among the temporary values it was given are let go of.
    fn emit_extension_value(
        &mut self,
        bytecode_program: &BytecodeProgram,
        (block_index, line_number): (usize, u32),
        target_slot: u32,
        moved_slots: &[u32],
    ) {
        self.emit_result_checks(block_index, line_number);
        self.emit_given_value(bytecode_program, block_index, target_slot, moved_slots);
    }

    /// The value in rax, whose type is in rdx, into the target; the
    /// temporary values the function was given are let go of.
    fn emit_given_value(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        target_slot: u32,
        moved_slots: &[u32],
    ) {
        let released_slots: Vec<u32> = moved_slots
            .iter()
            .copied()
            .filter(|&moved_slot| moved_slot != target_slot && !self.is_text_free(moved_slot))
            .collect();
        // Letting go of a value changes the registers.
        self.held_value = if released_slots.is_empty() {
            self.plan_held_value(
                bytecode_program,
                block_index,
                target_slot,
                Some(RDX_REGISTER),
            )
        } else {
            None
        };
        if self
            .held_value
            .is_some_and(|held_value| !held_value.is_stored)
        {
            return;
        }
        self.emit_pair_release(target_slot, (RAX_REGISTER, RDX_REGISTER));
        let assembler = &mut self.code_assembler;
        assembler.emit_store_memory(find_cell_field(self.slot_base, target_slot), RAX_REGISTER);
        assembler.emit_store_memory(find_tag_field(self.slot_base, target_slot), RDX_REGISTER);
        for released_slot in released_slots {
            self.emit_array_release((released_slot, 1), (RAX_REGISTER, RAX_REGISTER));
        }
    }

    /// The program's table of the extensions it carries
    /// (`runtime/extension_links.rs`), whose address the program writes
    /// when it starts.
    fn emit_extension_link(&mut self) {
        if self.carried_extensions.carried_items.is_empty() {
            return;
        }
        self.align_constants();
        // One with no setting and no constant is never asked for one.
        let asked_items: Vec<&CarriedExtension> = self
            .carried_extensions
            .carried_items
            .iter()
            .filter(|carried_extension| carried_extension.has_named_values())
            .collect();
        let mut table_words = vec![
            asked_items.len() as u64,
            self.script_program.function_items.len() as u64,
            0,
            0,
            0,
            0,
        ];
        for carried_extension in asked_items {
            if carried_extension.open_address.is_some() {
                let ask_label = self.code_assembler.create_label();
                let word_offset = 8 * table_words.len() as u32;
                self.late_ask_items.push((ask_label, word_offset));
            }
            table_words.push(carried_extension.compiled_piece.ask_address);
            table_words.push(carried_extension.place_address);
        }
        let table_bytes: Vec<u8> = table_words
            .iter()
            .flat_map(|table_word| table_word.to_le_bytes())
            .collect();
        self.extension_table_offset = self.add_constant(&table_bytes);
        let assembler = &mut self.code_assembler;
        assembler.emit_load_address(RAX_REGISTER, self.extension_table_offset);
        assembler.emit_store_memory(EXTENSION_TABLE_FIELD, RAX_REGISTER);
    }

    /// Adds to that table what a function that calls the script needs, in
    /// a program that finds functions by name.
    fn fill_extension_table(&mut self, bytecode_program: &BytecodeProgram) {
        if self.carried_extensions.carried_items.is_empty() || self.call_found_label.is_none() {
            return;
        }
        let table_start = self.extension_table_offset as usize;
        let function_table = self.find_function_table(bytecode_program);
        self.text_payload_offsets
            .push(self.extension_table_offset + 16);
        for (word_index, word_value) in [
            (2, u64::from(function_table)),
            (3, DATA_ADDRESS + u64::from(self.switch_field)),
            (4, NPHP_FIND_FUNCTION_ADDRESS),
            (5, NPHP_PRINT_NOTICES_ADDRESS),
        ] {
            self.constant_bytes[table_start + 8 * word_index..][..8]
                .copy_from_slice(&word_value.to_le_bytes());
        }
    }

    /// A function's entrance for a call by name (rsi = the first of the
    /// values' cells, rdx = how many; the stack as call_found found it):
    /// its frame below the stack, with its values, then its block. Gives
    /// rax 0, or the length of the message of why the call fails, as a
    /// call written in the script would stop.
    fn emit_function_entrance(
        &mut self,
        bytecode_program: &BytecodeProgram,
        function_index: u32,
        entrance_label: CodeLabel,
        block_labels: &[CodeLabel],
    ) {
        let frame_size = find_frame_size(bytecode_program, function_index)
            .expect("an entrance is made for a function with a body");
        let parameter_count =
            bytecode_program.find_parameter_count(self.script_program, function_index);
        let count_slot = bytecode_program
            .find_argument_list_slot(function_index)
            .unwrap_or(u32::MAX);
        let extra_room = self.extra_room_items[function_index as usize];
        let function_block = bytecode_program.function_block_items[function_index as usize]
            .expect("a function with a frame has a block");
        let function_name =
            &self.script_program.function_items[function_index as usize].function_name;
        let name_offset = self.add_constant(function_name.as_bytes());
        let required_count =
            bytecode_program.find_required_count(self.script_program, function_index);
        let table_offset = self.find_function_table(bytecode_program);
        let few_block = bytecode_program.few_block_items[function_index as usize];
        let assembler = &mut self.code_assembler;
        let few_label = assembler.create_label();
        let deep_label = assembler.create_label();
        let large_label = assembler.create_label();
        let unwind_label = assembler.create_label();
        let failure_label = assembler.create_label();
        assembler.place_label(entrance_label);
        // 8 bytes, so the stack is aligned for calls, as a call written in
        // the script has it.
        assembler.emit_move_stack(8, false);
        if few_block.is_none() {
            assembler.emit_compare_constant(RDX_REGISTER, required_count as i32);
            assembler.emit_jump_if(BELOW_CONDITION, few_label);
        }
        assembler.emit_step_memory(CALL_DEPTH_FIELD, false);
        assembler.emit_compare_memory_constant(CALL_DEPTH_FIELD, MAX_CALL_DEPTH as i32);
        assembler.emit_jump_if(GREATER_CONDITION, deep_label);
        assembler.emit_move_stack(frame_size, false);
        assembler.emit_compare_memory(RSP_REGISTER, STACK_LIMIT_FIELD);
        assembler.emit_jump_if(BELOW_CONDITION, large_label);
        // As a call written in the script.
        emit_unset_frame(assembler, frame_size);
        assembler.emit_bytes(&[0x48, 0x89, 0xE7]); // mov rdi, rsp
        assembler.emit_load_constant(RCX_REGISTER, i64::from(parameter_count));
        assembler.emit_load_extended_constant(0, count_slot);
        assembler.emit_load_extended_constant(1, extra_room);
        assembler.emit_call_address(NPHP_PASS_ARGUMENTS_ADDRESS);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, unwind_label);
        assembler.emit_push(RBP_REGISTER);
        assembler.emit_bytes(&[0x48, 0x8D, 0x6C, 0x24, 0x08]); // lea rbp, [rsp + 8]
        if let Some(few_block) = few_block {
            // The last value the call must give isn't there: the block
            // that stops.
            let given_label = assembler.create_label();
            assembler.emit_compare_byte(
                find_tag_field(FRAME_OFFSET_FLAG, required_count - 1),
                UNSET_TAG,
            );
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, given_label);
            assembler.emit_call(block_labels[few_block]);
            let call_record = self.add_call_record(
                None,
                function_index,
                (
                    parameter_count,
                    frame_size,
                    if count_slot == u32::MAX {
                        GIVEN_COUNT_SLOT
                    } else {
                        count_slot
                    },
                ),
            );
            self.add_trace_entry(ENTRANCE_KIND, call_record);
            self.code_assembler.place_label(given_label);
        }
        let gap_label = self.emit_gap_search(bytecode_program, function_index);
        let assembler = &mut self.code_assembler;
        assembler.emit_call(block_labels[function_block]);
        let call_record = self.add_call_record(
            None,
            function_index,
            (parameter_count, frame_size, count_slot),
        );
        if let Some((skipped_block, gap_label)) = gap_label {
            self.add_trace_entry(ENTRANCE_KIND, call_record);
            let assembler = &mut self.code_assembler;
            let entered_label = assembler.create_label();
            assembler.emit_jump(entered_label);
            assembler.place_label(gap_label);
            assembler.emit_call(block_labels[skipped_block]);
            assembler.place_label(entered_label);
        }
        self.add_trace_entry(ENTRANCE_KIND, call_record);
        let assembler = &mut self.code_assembler;
        assembler.emit_pop(RBP_REGISTER);
        assembler.emit_step_memory(CALL_DEPTH_FIELD, true);
        assembler.emit_move_stack(frame_size + 8, true);
        assembler.emit_bytes(&[0x31, 0xC0]); // xor eax, eax
        assembler.emit_return();
        // No memory for the values: the program stops.
        assembler.place_label(unwind_label);
        assembler.emit_move_stack(frame_size, true);
        assembler.emit_step_memory(CALL_DEPTH_FIELD, true);
        assembler.emit_move_stack(8, true);
        assembler.emit_return();
        assembler.place_label(large_label);
        assembler.emit_move_stack(frame_size, true);
        assembler.emit_step_memory(CALL_DEPTH_FIELD, true);
        assembler.emit_load_constant(RDI_REGISTER, CallFailure::FramesTooLarge as i64);
        assembler.emit_jump(failure_label);
        assembler.place_label(deep_label);
        assembler.emit_step_memory(CALL_DEPTH_FIELD, true);
        assembler.emit_load_constant(RDI_REGISTER, CallFailure::CallsTooDeep as i64);
        assembler.emit_jump(failure_label);
        // Too few values (rsi = their cells, rdx = how many): PHP's
        // ArgumentCountError, with the call's frame and the declaration's
        // place.
        assembler.place_label(few_label);
        assembler.emit_bytes(&[0x48, 0x89, 0xD1]); // mov rcx, rdx
        assembler.emit_bytes(&[0x48, 0x89, 0xF2]); // mov rdx, rsi
        assembler.emit_load_address(RDI_REGISTER, table_offset);
        assembler.emit_load_constant(RSI_REGISTER, i64::from(function_index));
        assembler.emit_call_address(NPHP_WRITE_FEW_ARGUMENTS_ADDRESS);
        assembler.emit_move_stack(8, true);
        assembler.emit_return();
        assembler.place_label(failure_label);
        assembler.emit_register_operation(MOV_OPCODE, RCX_REGISTER, RDX_REGISTER);
        assembler.emit_load_address(RSI_REGISTER, name_offset);
        assembler.emit_load_constant(RDX_REGISTER, function_name.len() as i64);
        assembler.emit_load_extended_constant(0, parameter_count);
        assembler.emit_call_address(NPHP_WRITE_CALL_FAILURE_ADDRESS);
        assembler.emit_move_stack(8, true);
        assembler.emit_return();
    }

    /// The call of a routine for a variable found by name, whose first
    /// two arguments are loaded: the frame's first slot and its table of
    /// names are added. A failure stops the program at `line_number`.
    /// `target = eval(code)` (`kind_number` 0) or `target = include path`
    /// with a worked-out path: the piece for `eval` runs it
    /// (`nphp_run_eval`).
    fn emit_arriving_code(
        &mut self,
        bytecode_program: &BytecodeProgram,
        (block_index, frame_index, line_number, read_line): (usize, u32, u32, u32),
        (target_slot, source_operand): (u32, ValueOperand),
        kind_number: u64,
    ) {
        let eval_labels = self.find_eval_labels();
        let site_part = &self.site_part_items[self.block_file_items[block_index]];
        let site_offset = self.add_constant(&create_eval_site(site_part, site_part, line_number));
        self.code_assembler.emit_call(eval_labels.write_links);
        self.emit_operand_address(
            bytecode_program,
            RSI_REGISTER,
            source_operand,
            block_index,
            read_line,
        );
        let assembler = &mut self.code_assembler;
        assembler.emit_load_effective(RDI_REGISTER, find_cell_field(self.slot_base, target_slot));
        assembler.emit_load_extended_address(0, site_offset);
        assembler.emit_load_extended_constant(1, kind_number as u32);
        self.emit_name_call(
            bytecode_program,
            (block_index, frame_index, line_number),
            NPHP_RUN_EVAL_ADDRESS,
        );
    }

    /// Where the mark of a file is ([`Self::include_field`]).
    fn find_mark_field(&self, file_index: u32) -> u32 {
        self.include_field + 8 * self.include_place_items[file_index as usize]
    }

    /// `target = include '<name>'`: the file's block runs (with
    /// `is_once`, not when its mark says it ran), and `target` gets what
    /// its `return` gave (in the return cell), or 1; `true` when it didn't
    /// run.
    fn emit_include_file(
        &mut self,
        (block_index, file_index, include_word): (usize, u32, &str),
        target_slot: u32,
        is_once: bool,
        block_labels: &[CodeLabel],
    ) {
        let mark_field = self.find_mark_field(file_index);
        let ran_label = self.code_assembler.create_label();
        let done_label = self.code_assembler.create_label();
        if is_once {
            self.code_assembler
                .emit_compare_memory_constant(mark_field, 0);
            self.code_assembler
                .emit_jump_if(NOT_EQUAL_CONDITION, ran_label);
        }
        let include_offset = self.add_include_record(block_index, file_index, include_word);
        let run_label = *self
            .run_file_label
            .get_or_insert_with(|| self.code_assembler.create_label());
        let assembler = &mut self.code_assembler;
        assembler.emit_load_address(RAX_REGISTER, include_offset);
        assembler.emit_load_effective(RCX_REGISTER, mark_field);
        assembler.emit_load_label_address(RDX_REGISTER, block_labels[file_index as usize]);
        assembler.emit_call(run_label);
        self.emit_take_return(target_slot);
        if is_once {
            self.code_assembler.emit_jump(done_label);
            self.code_assembler.place_label(ran_label);
            self.code_assembler.emit_load_constant(RAX_REGISTER, 0);
            self.emit_store_tagged(target_slot, RAX_REGISTER, TRUE_TAG);
        }
        self.code_assembler.place_label(done_label);
    }

    /// run_file(rax = the include's record, rcx = where the file's mark
    /// is, rdx = its block): runs the file for an `include`; what its
    /// `return` gave, or 1, is then in the return cell. Once in a program
    /// for all its includes: a site has hundreds.
    fn emit_run_file(&mut self) {
        let Some(run_label) = self.run_file_label else {
            return;
        };
        let assembler = &mut self.code_assembler;
        let marked_label = assembler.create_label();
        let given_label = assembler.create_label();
        assembler.place_label(run_label);
        assembler.emit_bytes(&[0x48, 0x83, 0x39, 0x00]); // cmp qword [rcx], 0
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, marked_label);
        assembler.emit_step_memory(INCLUDE_COUNT_FIELD, false);
        assembler.emit_load_memory(RSI_REGISTER, INCLUDE_COUNT_FIELD);
        assembler.emit_bytes(&[0x48, 0x89, 0x31]); // mov [rcx], rsi
        assembler.place_label(marked_label);
        // Unset until the file's `return` gives a value.
        assembler.emit_store_tag(RETURN_CELL_FIELD + CELL_TAG_OFFSET, UNSET_TAG);
        // The include, for a stack trace, on the stack while it runs: a
        // pad, its record, the frame and the include before. With the
        // address this returns to, the file's block finds the stack as any
        // block does.
        assembler.emit_move_stack(32, false);
        assembler.emit_stack_operation(MOV_OPCODE, RAX_REGISTER, 8);
        assembler.emit_stack_operation(MOV_OPCODE, RBP_REGISTER, 16);
        assembler.emit_load_memory(RAX_REGISTER, INCLUDE_TOP_FIELD);
        assembler.emit_stack_operation(MOV_OPCODE, RAX_REGISTER, 24);
        assembler.emit_bytes(&[0x48, 0x89, 0xE0]); // mov rax, rsp
        assembler.emit_store_memory(INCLUDE_TOP_FIELD, RAX_REGISTER);
        assembler.emit_call_register(RDX_REGISTER);
        assembler.emit_stack_operation(0x8B, RAX_REGISTER, 24);
        assembler.emit_store_memory(INCLUDE_TOP_FIELD, RAX_REGISTER);
        assembler.emit_move_stack(32, true);
        assembler.emit_compare_byte(RETURN_CELL_FIELD + CELL_TAG_OFFSET, UNSET_TAG);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, given_label);
        assembler.emit_store_constant(RETURN_CELL_FIELD, 1);
        assembler.emit_store_tag(RETURN_CELL_FIELD + CELL_TAG_OFFSET, INTEGER_TAG);
        assembler.place_label(given_label);
        assembler.emit_return();
    }

    /// The routines for the piece for `eval`, made once; the program then
    /// has the routine for calls by name too.
    fn find_eval_labels(&mut self) -> EvalLabels {
        if let Some(eval_labels) = self.eval_labels {
            return eval_labels;
        }
        let assembler = &mut self.code_assembler;
        let eval_labels = EvalLabels {
            write_links: assembler.create_label(),
            print_bytes: assembler.create_label(),
            report_failure: assembler.create_label(),
            call_function: assembler.create_label(),
            function_dispatch: assembler.create_label(),
        };
        self.call_found_label
            .get_or_insert_with(|| self.code_assembler.create_label());
        self.eval_labels = Some(eval_labels);
        eval_labels
    }

    /// The routines the piece for `eval` uses:
    /// - write_links(): the program's links for it, at `EVAL_LINKS_FIELD`
    ///   (`runtime/eval_glue.rs` reads them): the function table, the
    ///   switches, the cell for constants, then the three routines below;
    /// - print_bytes(rdi = bytes, rsi = length), a C function;
    /// - report_failure(rdi = message, rsi = length), a C function that
    ///   doesn't return;
    /// - call_function(rdi = a function's number, rsi = the first of the
    ///   values' cells, rdx = how many), a C function: what the function
    ///   gives is in the return cell.
    fn emit_eval_routines(&mut self, bytecode_program: &BytecodeProgram) {
        let eval_labels = self.eval_labels.expect("the code uses eval");
        let table_offset = self.find_function_table(bytecode_program);
        let write_label = self.find_label(self.runtime_labels.write_output);
        let report_label = self.find_label(self.runtime_labels.report_message);
        let assembler = &mut self.code_assembler;
        assembler.place_label(eval_labels.write_links);
        assembler.emit_load_address(RAX_REGISTER, table_offset);
        assembler.emit_store_memory(EVAL_LINKS_FIELD, RAX_REGISTER);
        assembler.emit_load_effective(RAX_REGISTER, self.switch_field);
        assembler.emit_store_memory(EVAL_LINKS_FIELD + 8, RAX_REGISTER);
        assembler.emit_load_effective(RAX_REGISTER, self.constant_field);
        assembler.emit_store_memory(EVAL_LINKS_FIELD + 16, RAX_REGISTER);
        for (link_index, routine_label) in [
            eval_labels.print_bytes,
            eval_labels.report_failure,
            eval_labels.call_function,
        ]
        .into_iter()
        .enumerate()
        {
            assembler.emit_load_label_address(RAX_REGISTER, routine_label);
            assembler
                .emit_store_memory(EVAL_LINKS_FIELD + 24 + 8 * link_index as u32, RAX_REGISTER);
        }
        let include_table = create_include_table(&self.site_part_items, &self.include_place_items);
        let include_offset = self.add_constant(&include_table);
        let assembler = &mut self.code_assembler;
        assembler.emit_load_address(RAX_REGISTER, include_offset);
        assembler.emit_store_memory(EVAL_LINKS_FIELD + 48, RAX_REGISTER);
        assembler.emit_load_effective(RAX_REGISTER, self.include_field);
        assembler.emit_store_memory(EVAL_LINKS_FIELD + 56, RAX_REGISTER);
        const _: () = assert!(EVAL_LINKS_SIZE == 64);
        assembler.emit_return();
        // The piece's code keeps rbx, but may use it: each routine sets it
        // again (and gives it back).
        assembler.place_label(eval_labels.print_bytes);
        assembler.emit_push(RBX_REGISTER);
        assembler.emit_load_constant(RBX_REGISTER, DATA_ADDRESS as i64);
        assembler.emit_register_operation(MOV_OPCODE, RDX_REGISTER, RSI_REGISTER);
        assembler.emit_register_operation(MOV_OPCODE, RSI_REGISTER, RDI_REGISTER);
        assembler.emit_call(write_label);
        assembler.emit_pop(RBX_REGISTER);
        assembler.emit_return();
        assembler.place_label(eval_labels.report_failure);
        // Aligned for calls, as the program's stubs have it.
        assembler.emit_move_stack(8, false);
        assembler.emit_load_constant(RBX_REGISTER, DATA_ADDRESS as i64);
        assembler.emit_load_windows(DATA_ADDRESS);
        assembler.emit_register_operation(MOV_OPCODE, RDX_REGISTER, RSI_REGISTER);
        assembler.emit_register_operation(MOV_OPCODE, RSI_REGISTER, RDI_REGISTER);
        assembler.emit_jump(report_label);
        assembler.place_label(eval_labels.call_function);
        assembler.emit_push(RBX_REGISTER);
        assembler.emit_push(RBP_REGISTER);
        assembler.emit_keep_windows(false);
        assembler.emit_load_constant(RBX_REGISTER, DATA_ADDRESS as i64);
        assembler.emit_load_windows(DATA_ADDRESS);
        assembler.emit_register_operation(MOV_OPCODE, RAX_REGISTER, RDI_REGISTER);
        // From here as from a block, whose stack the function's block
        // counts on (`CodeAssembler::begin_body`): 8 more bytes.
        assembler.emit_push(RDI_REGISTER);
        assembler.emit_call(eval_labels.function_dispatch);
        self.add_trace_entry(EVAL_KIND, 0);
        let assembler = &mut self.code_assembler;
        assembler.emit_move_stack(8, true);
        assembler.emit_keep_windows(true);
        assembler.emit_pop(RBP_REGISTER);
        assembler.emit_pop(RBX_REGISTER);
        assembler.emit_return();
    }

    fn emit_name_call(
        &mut self,
        bytecode_program: &BytecodeProgram,
        (block_index, frame_index, line_number): (usize, u32, u32),
        routine_address: u64,
    ) {
        // The script's own frame, for a name `$GLOBALS` is read with.
        let (frame_index, slot_base) = match frame_index {
            GLOBAL_FRAME => (0, SLOTS_FIELD),
            _ => (frame_index, self.slot_base),
        };
        let table_offset = self.find_name_table(bytecode_program, frame_index);
        let frame_field = find_cell_field(slot_base, 0);
        // What the place keeps, for the routines that read or write a
        // variable by name; `eval` and `include` pass their kind there.
        let keeps_place = matches!(
            routine_address,
            NPHP_READ_BY_NAME_ADDRESS
                | NPHP_WRITE_BY_NAME_ADDRESS
                | NPHP_LINK_BY_NAME_ADDRESS
                | NPHP_LINK_PLAIN_NAME_ADDRESS
        );
        if keeps_place {
            let site_address = self.find_name_site(block_index, self.instruction_index);
            self.code_assembler
                .emit_load_extended_constant(1, site_address);
        }
        let assembler = &mut self.code_assembler;
        assembler.emit_load_effective(RDX_REGISTER, frame_field);
        assembler.emit_load_address(RCX_REGISTER, table_offset);
        self.uses_names_runtime = true;
        if routine_address == NPHP_LINK_PLAIN_NAME_ADDRESS {
            // 1 is an answer.
            let stub_label = self.add_runtime_stub(block_index, line_number);
            self.emit_value_routine(routine_address, block_index);
            let assembler = &mut self.code_assembler;
            assembler.emit_compare_constant(RAX_REGISTER, 1);
            assembler.emit_jump_if(ABOVE_CONDITION, stub_label);
            return;
        }
        self.emit_stopping_routine(routine_address, block_index, line_number);
    }

    /// [`CodeInstruction::LinkByName`] with a slot that says whether the
    /// name is a plain one, the two cells loaded.
    fn emit_plain_link(
        &mut self,
        bytecode_program: &BytecodeProgram,
        (block_index, frame_index, line_number): (usize, u32, u32),
        [checked_slot, own_frame]: [u32; 2],
    ) {
        const _: () = assert!(TRUE_TAG == FALSE_TAG + 1);
        let table_offset = self.find_name_table(bytecode_program, own_frame);
        let assembler = &mut self.code_assembler;
        assembler.emit_load_address(RAX_REGISTER, table_offset);
        assembler.emit_bytes(&[0x49, 0x89, 0xC0]); // mov r8, rax
        self.emit_name_call(
            bytecode_program,
            (block_index, frame_index, line_number),
            NPHP_LINK_PLAIN_NAME_ADDRESS,
        );
        let assembler = &mut self.code_assembler;
        assembler.emit_add_small(RAX_REGISTER, FALSE_TAG as i8);
        assembler.emit_store_memory(find_tag_field(self.slot_base, checked_slot), RAX_REGISTER);
    }

    /// [`Self::find_name_site`] for a place that keeps only what is its
    /// own: `None` for one past the room, which would share the last.
    fn find_own_site(&mut self, block_index: usize, instruction_index: usize) -> Option<u32> {
        let last_site = self.name_site_count.checked_sub(1)?;
        let is_new = !self
            .name_site_map
            .contains_key(&(block_index, instruction_index));
        if is_new && self.name_site_map.len() as u32 >= last_site {
            return None;
        }
        let site_address = self.find_name_site(block_index, Some(instruction_index));
        let last_address = self.find_name_site(block_index, None);
        (site_address != last_address).then_some(site_address)
    }

    /// The address of what the place that reads or writes a variable by
    /// name at `instruction_index` of `block_index` keeps: places past the
    /// room, and one with no instruction, share the last.
    fn find_name_site(&mut self, block_index: usize, instruction_index: Option<usize>) -> u32 {
        let last_site = self.name_site_count.saturating_sub(1);
        let site_index = match instruction_index {
            Some(instruction_index) => {
                let next_site = (self.name_site_map.len() as u32).min(last_site);
                *self
                    .name_site_map
                    .entry((block_index, instruction_index))
                    .or_insert(next_site)
            }
            None => last_site,
        };
        let site_offset = u64::from(self.name_site_field)
            + u64::from(crate::native_layout::NAME_SITE_SIZE) * u64::from(site_index);
        (crate::native_layout::DATA_ADDRESS + site_offset) as u32
    }

    /// `${'<text>' . $right}` read, its name put together on the stack:
    /// on to `after_label` when the variable was found, past the join and
    /// the read; on to them, which run as written, otherwise.
    fn emit_joined_read(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        joined_read: JoinedRead,
        after_label: CodeLabel,
    ) {
        // The script's own frame, for a name `$GLOBALS` is read with.
        let (frame_index, frame_base) = match joined_read.frame_index {
            GLOBAL_FRAME => (0, SLOTS_FIELD),
            frame_index => (frame_index, self.slot_base),
        };
        let table_offset = self.find_name_table(bytecode_program, frame_index);
        // The left part's length, then its bytes.
        self.align_constants();
        let left_offset = self.add_constant(&(joined_read.left_bytes.len() as u64).to_le_bytes());
        self.add_constant(&joined_read.left_bytes);
        let site_address = self.find_name_site(
            block_index,
            self.instruction_index.map(|join_index| join_index + 1),
        );
        let frame_field = find_cell_field(frame_base, 0);
        let assembler = &mut self.code_assembler;
        assembler.emit_load_effective(
            RDI_REGISTER,
            find_cell_field(self.slot_base, joined_read.target_slot),
        );
        // The cell itself, with no check: one with no value is refused,
        // and the join written after gives PHP's warning.
        assembler.emit_load_effective(
            RSI_REGISTER,
            find_cell_field(self.slot_base, joined_read.right_slot),
        );
        assembler.emit_load_effective(RDX_REGISTER, frame_field);
        assembler.emit_load_address(RCX_REGISTER, table_offset);
        assembler.emit_load_extended_address(0, left_offset);
        assembler.emit_load_extended_constant(1, site_address);
        self.uses_names_runtime = true;
        self.emit_value_routine(NPHP_READ_BY_JOINED_NAME_ADDRESS, block_index);
        let assembler = &mut self.code_assembler;
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, after_label);
    }

    /// `extract(...)` the quick way ([`QuickExtract`]), the array read
    /// where its variable is: on to `after_label`, past the call's values,
    /// the call and their ends, when it was done; on to them, which run as
    /// written, otherwise.
    fn emit_quick_extract(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        quick_extract: QuickExtract,
        after_label: CodeLabel,
    ) {
        let (frame_index, frame_base) = match quick_extract.frame_index {
            GLOBAL_FRAME => (0, SLOTS_FIELD),
            frame_index => (frame_index, self.slot_base),
        };
        let table_offset = self.find_name_table(bytecode_program, frame_index);
        // The flags, and 256 with a prefix; the prefix's length; its
        // bytes.
        let prefix_bytes = quick_extract.prefix_bytes.as_deref();
        let flags_word =
            u64::from(quick_extract.extract_flags) | if prefix_bytes.is_some() { 256 } else { 0 };
        self.align_constants();
        let part_offset = self.add_constant(&flags_word.to_le_bytes());
        let prefix_bytes = prefix_bytes.unwrap_or_default();
        self.add_constant(&(prefix_bytes.len() as u64).to_le_bytes());
        self.add_constant(prefix_bytes);
        // What the place keeps; one that shares it with others keeps
        // nothing.
        let site_address = self
            .find_own_site(block_index, quick_extract.use_index)
            .unwrap_or(0);
        // The cells themselves, with no check: a variable with no array
        // is refused, and the steps written after give PHP's messages.
        let slot_base = self.slot_base;
        let assembler = &mut self.code_assembler;
        assembler.emit_load_effective(
            RDI_REGISTER,
            find_cell_field(slot_base, quick_extract.target_slot),
        );
        assembler.emit_load_effective(
            RSI_REGISTER,
            find_cell_field(slot_base, quick_extract.array_slot),
        );
        assembler.emit_load_effective(RDX_REGISTER, find_cell_field(frame_base, 0));
        assembler.emit_load_address(RCX_REGISTER, table_offset);
        assembler.emit_load_extended_address(0, part_offset);
        assembler.emit_load_extended_constant(1, site_address);
        self.uses_names_runtime = true;
        self.code_assembler
            .emit_call_address(NPHP_EXTRACT_SLOT_ADDRESS);
        let assembler = &mut self.code_assembler;
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, after_label);
    }

    /// `count(get_defined_vars())` with no array made: on to
    /// `after_label`, past the step and its number, when the frame has no
    /// variable made by name; on to them, which run as written, otherwise.
    fn emit_variable_count(
        &mut self,
        bytecode_program: &BytecodeProgram,
        (target_slot, frame_index): (u32, u32),
        after_label: CodeLabel,
    ) {
        let (frame_index, frame_base) = match frame_index {
            GLOBAL_FRAME => (0, SLOTS_FIELD),
            frame_index => (frame_index, self.slot_base),
        };
        let table_offset = self.find_name_table(bytecode_program, frame_index);
        let slot_base = self.slot_base;
        let assembler = &mut self.code_assembler;
        assembler.emit_load_effective(RDI_REGISTER, find_cell_field(slot_base, target_slot));
        assembler.emit_load_effective(RSI_REGISTER, find_cell_field(frame_base, 0));
        assembler.emit_load_address(RDX_REGISTER, table_offset);
        self.uses_names_runtime = true;
        self.code_assembler
            .emit_call_address(NPHP_COUNT_VARIABLES_ADDRESS);
        let assembler = &mut self.code_assembler;
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, after_label);
    }

    /// `${'<text>' . $right} += <added>`, the name put together on the
    /// stack and the sum written where the variable is: on to
    /// `after_label`, past the join, the read, the addition and the
    /// write, when it was; on to them, which run as written, otherwise.
    fn emit_joined_addition(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        joined_addition: JoinedAddition,
        after_label: CodeLabel,
    ) {
        // The script's own frame, for a name `$GLOBALS` is read with.
        let (frame_index, frame_base) = match joined_addition.frame_index {
            GLOBAL_FRAME => (0, SLOTS_FIELD),
            frame_index => (frame_index, self.slot_base),
        };
        let table_offset = self.find_name_table(bytecode_program, frame_index);
        // The left part's length, then its bytes.
        self.align_constants();
        let left_offset =
            self.add_constant(&(joined_addition.left_bytes.len() as u64).to_le_bytes());
        self.add_constant(&joined_addition.left_bytes);
        let site_address = self.find_name_site(
            block_index,
            self.instruction_index.map(|join_index| join_index + 1),
        );
        // The cells themselves, with no check: one with no value is
        // refused, and the steps written after give PHP's warning.
        self.emit_operand_address(
            bytecode_program,
            RDI_REGISTER,
            joined_addition.added_operand,
            block_index,
            0,
        );
        let assembler = &mut self.code_assembler;
        assembler.emit_load_effective(
            RSI_REGISTER,
            find_cell_field(self.slot_base, joined_addition.right_slot),
        );
        assembler.emit_load_effective(RDX_REGISTER, find_cell_field(frame_base, 0));
        assembler.emit_load_address(RCX_REGISTER, table_offset);
        assembler.emit_load_extended_address(0, left_offset);
        assembler.emit_load_extended_constant(1, site_address);
        self.uses_names_runtime = true;
        self.code_assembler
            .emit_call_address(NPHP_ADD_BY_JOINED_NAME_ADDRESS);
        let assembler = &mut self.code_assembler;
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, after_label);
    }

    /// `defined(<name>)` or `constant(<name>)` of a constant `define` made,
    /// read with no call ([`NamedConstantRead`]): on to `after_label` past
    /// the call with the value written; on to the code written for the
    /// call, which runs as written, when the runtime finds none.
    fn emit_named_constant_read(
        &mut self,
        block_index: usize,
        constant_read: NamedConstantRead,
        after_label: CodeLabel,
    ) {
        let left_offset = self.add_constant(&constant_read.left_bytes);
        let assembler = &mut self.code_assembler;
        assembler.emit_load_effective(
            RDI_REGISTER,
            find_cell_field(self.slot_base, constant_read.target_slot),
        );
        // The cell itself, with no check: one with no value is refused,
        // and the code written after gives PHP's warning.
        assembler.emit_load_effective(
            RSI_REGISTER,
            find_cell_field(self.slot_base, constant_read.right_slot),
        );
        assembler.emit_load_effective(RDX_REGISTER, self.constant_field);
        assembler.emit_load_address(RCX_REGISTER, left_offset);
        assembler.emit_load_extended_constant(0, constant_read.left_bytes.len() as u32);
        assembler.emit_load_extended_constant(1, u32::from(constant_read.is_reading));
        self.uses_names_runtime = true;
        self.emit_value_routine(NPHP_READ_CONSTANT_NAMED_ADDRESS, block_index);
        let assembler = &mut self.code_assembler;
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, after_label);
    }

    /// A path compared with a slot right after it is loaded, compared
    /// where it is, with no copy ([`PlaceCompare`]): on to `target_label`
    /// when the jump is taken, to `after_label` past both when not; on to
    /// the load and the comparison, which run as written, for a slot with
    /// no value, which they warn of.
    fn emit_place_compare(
        &mut self,
        place_compare: PlaceCompare,
        (target_label, after_label): (CodeLabel, CodeLabel),
    ) {
        let assembler = &mut self.code_assembler;
        let written_label = assembler.create_label();
        const _: () = assert!(UNSET_TAG == 0);
        assembler.emit_compare_byte_zero(find_tag_field(self.slot_base, place_compare.other_slot));
        assembler.emit_jump_if(EQUAL_CONDITION, written_label);
        assembler.emit_load_effective(
            RDI_REGISTER,
            find_cell_field(self.slot_base, place_compare.other_slot),
        );
        assembler.emit_load_effective(
            RSI_REGISTER,
            self.place_field + CELL_SIZE * place_compare.place_index,
        );
        // A comparison never warns.
        assembler.emit_call_address(NPHP_IS_IDENTICAL_ADDRESS);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(
            if place_compare.jumps_on_identical {
                NOT_EQUAL_CONDITION
            } else {
                EQUAL_CONDITION
            },
            target_label,
        );
        assembler.emit_jump(after_label);
        assembler.place_label(written_label);
    }

    /// A joined name that only a `function_exists` or `is_callable` right
    /// after reads, checked with no joined string ([`JoinedCheck`]): on to
    /// `after_label` past both with the answer written; on to the join and
    /// the check, which run as written, when the runtime can't tell.
    fn emit_joined_check(
        &mut self,
        bytecode_program: &BytecodeProgram,
        joined_check: JoinedCheck,
        after_label: CodeLabel,
    ) {
        let table_offset = self.find_function_table(bytecode_program);
        let left_offset = self.add_constant(&joined_check.left_bytes);
        let assembler = &mut self.code_assembler;
        let written_label = assembler.create_label();
        // The cell itself, with no check: one with no value is refused,
        // and the join written after gives PHP's warning.
        assembler.emit_load_effective(
            RDI_REGISTER,
            find_cell_field(self.slot_base, joined_check.right_slot),
        );
        assembler.emit_load_address(RSI_REGISTER, left_offset);
        assembler.emit_load_effective(RDX_REGISTER, self.switch_field);
        assembler.emit_load_address(RCX_REGISTER, table_offset);
        assembler.emit_load_extended_constant(0, joined_check.left_bytes.len() as u32);
        assembler.emit_load_extended_constant(1, u32::from(joined_check.find_kind));
        self.emit_names_routine(NPHP_CHECK_JOINED_NAME_ADDRESS);
        let assembler = &mut self.code_assembler;
        assembler.emit_compare_constant(RAX_REGISTER, 2);
        assembler.emit_jump_if(EQUAL_CONDITION, written_label);
        self.emit_store_boolean(joined_check.target_slot);
        let assembler = &mut self.code_assembler;
        assembler.emit_jump(after_label);
        assembler.place_label(written_label);
    }

    /// `target = '<text>' . $right` when the right side is a whole number:
    /// the runtime writes over the target's string if it can (one only it
    /// holds, in a block of the size the new one takes) or makes a new
    /// one, then on to `joined_label`; on to the join as written
    /// otherwise.
    fn emit_number_join(
        &mut self,
        target_slot: u32,
        right_slot: u32,
        left_bytes: &[u8],
        joined_label: CodeLabel,
    ) {
        // The left part's length, then its bytes.
        self.align_constants();
        let left_offset = self.add_constant(&(left_bytes.len() as u64).to_le_bytes());
        self.add_constant(left_bytes);
        let general_label = self.code_assembler.create_label();
        self.emit_integer_check(ValueOperand::SlotValue(right_slot), general_label);
        let assembler = &mut self.code_assembler;
        assembler.emit_load_effective(RDI_REGISTER, find_cell_field(self.slot_base, target_slot));
        assembler.emit_load_address(RSI_REGISTER, left_offset);
        assembler.emit_load_memory(RDX_REGISTER, find_cell_field(self.slot_base, right_slot));
        assembler.emit_call_address(NPHP_JOIN_NUMBER_ADDRESS);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, joined_label);
        assembler.place_label(general_label);
    }

    /// `target = func_get_arg(<position>)` of a parameter that holds no
    /// string, when the call gave more values than `position` (counted
    /// in `count_slot`): its 16 bytes, then on to `done_label`. On to the
    /// runtime's read otherwise: a string, a parameter the function took
    /// the value of away, or a position the call gave no value for.
    fn emit_parameter_read(
        &mut self,
        target_slot: u32,
        (count_slot, argument_position): (u32, u32),
        done_label: CodeLabel,
    ) {
        let general_label = self.code_assembler.create_label();
        let assembler = &mut self.code_assembler;
        assembler.emit_compare_memory_constant(
            find_cell_field(self.slot_base, count_slot),
            argument_position as i32,
        );
        assembler.emit_jump_if(BELOW_EQUAL_CONDITION, general_label);
        let position_tag = find_tag_field(self.slot_base, argument_position);
        assembler.emit_compare_byte(position_tag, TEXT_TAG);
        assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, general_label);
        assembler.emit_compare_byte(position_tag, UNSET_TAG);
        assembler.emit_jump_if(EQUAL_CONDITION, general_label);
        if target_slot != argument_position {
            self.emit_release_check(target_slot, RAX_REGISTER);
            let assembler = &mut self.code_assembler;
            assembler.emit_load_memory(
                RAX_REGISTER,
                find_cell_field(self.slot_base, argument_position),
            );
            assembler.emit_load_memory(RCX_REGISTER, position_tag);
            assembler.emit_store_memory(find_cell_field(self.slot_base, target_slot), RAX_REGISTER);
            assembler.emit_store_memory(find_tag_field(self.slot_base, target_slot), RCX_REGISTER);
        }
        let assembler = &mut self.code_assembler;
        assembler.emit_jump(done_label);
        assembler.place_label(general_label);
    }

    /// `find('<text>' . $right)` of a function to call, found with no
    /// joined string by the place's cache ([`find_joined_find`]): on to
    /// `after_label` past both with the function's number written; on to
    /// the join and the find, which run as written, when the runtime
    /// can't tell.
    fn emit_joined_find(
        &mut self,
        bytecode_program: &BytecodeProgram,
        (block_index, find_index): (usize, usize),
        joined_find: JoinedCheck,
        after_label: CodeLabel,
    ) {
        let table_offset = self.find_function_table(bytecode_program);
        // The left part's length, then its bytes.
        self.align_constants();
        let left_offset = self.add_constant(&(joined_find.left_bytes.len() as u64).to_le_bytes());
        self.add_constant(&joined_find.left_bytes);
        let site_address = self.find_name_site(block_index, Some(find_index));
        let assembler = &mut self.code_assembler;
        let written_label = assembler.create_label();
        // The cell itself, with no check: one with no value is refused,
        // and the join written after gives PHP's warning.
        assembler.emit_load_effective(
            RDI_REGISTER,
            find_cell_field(self.slot_base, joined_find.right_slot),
        );
        assembler.emit_load_address(RSI_REGISTER, left_offset);
        assembler.emit_load_address(RDX_REGISTER, table_offset);
        assembler.emit_load_effective(RCX_REGISTER, self.switch_field);
        assembler.emit_load_extended_constant(0, u32::from(joined_find.find_kind));
        assembler.emit_load_extended_constant(1, site_address);
        self.emit_names_routine(NPHP_FIND_JOINED_FUNCTION_ADDRESS);
        let assembler = &mut self.code_assembler;
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, written_label);
        self.emit_store_slot(joined_find.target_slot, RDX_REGISTER);
        let assembler = &mut self.code_assembler;
        assembler.emit_jump(after_label);
        assembler.place_label(written_label);
    }

    /// `(int)` of a string made from a whole number ([`WholeCast`]): on to
    /// `after_label` past both with the number written when the slot holds
    /// a whole number; on to the string and the cast, which run as
    /// written, when it holds anything else.
    fn emit_whole_cast(&mut self, whole_cast: WholeCast, after_label: CodeLabel) {
        let written_label = self.code_assembler.create_label();
        let whole_operand = ValueOperand::SlotValue(whole_cast.whole_slot);
        self.emit_integer_check(whole_operand, written_label);
        self.emit_load_integer(RAX_REGISTER, whole_operand);
        self.emit_store_slot(whole_cast.target_slot, RAX_REGISTER);
        self.held_slot = None;
        let assembler = &mut self.code_assembler;
        assembler.emit_jump(after_label);
        assembler.place_label(written_label);
    }

    /// A copy of an array that is changed at one key and moved to a
    /// variable ([`ChangedCopy`]): on to `after_label` past the three
    /// with the changed copy written over the array the variable holds,
    /// where the runtime can (`nphp_write_changed_copy`); on to the copy,
    /// the write and the move, which run as written, where it can't.
    fn emit_changed_copy(&mut self, changed_copy: ChangedCopy, after_label: CodeLabel) {
        let slot_base = self.slot_base;
        let written_label = self.code_assembler.create_label();
        let assembler = &mut self.code_assembler;
        // Two arrays, or the runtime is not asked.
        assembler.emit_compare_byte(find_tag_field(slot_base, changed_copy.kept_slot), ARRAY_TAG);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, written_label);
        assembler.emit_compare_byte(
            find_tag_field(slot_base, changed_copy.source_slot),
            ARRAY_TAG,
        );
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, written_label);
        assembler.emit_load_effective(
            RDI_REGISTER,
            find_cell_field(slot_base, changed_copy.kept_slot),
        );
        assembler.emit_load_effective(
            RSI_REGISTER,
            find_cell_field(slot_base, changed_copy.source_slot),
        );
        assembler.emit_load_effective(
            RDX_REGISTER,
            find_cell_field(slot_base, changed_copy.stored_slot),
        );
        match changed_copy.key_operand {
            ValueOperand::SlotValue(key_slot) => {
                assembler.emit_load_effective(RCX_REGISTER, find_cell_field(slot_base, key_slot));
                assembler.emit_call_address(NPHP_WRITE_CHANGED_COPY_ADDRESS);
            }
            ValueOperand::ConstantValue(key_number) => {
                assembler.emit_load_constant(RCX_REGISTER, key_number);
                assembler.emit_call_address(NPHP_WRITE_CHANGED_NUMBER_ADDRESS);
            }
            ValueOperand::ConstantItem(_) => unreachable!("a slot or a whole number"),
        }
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, written_label);
        // The slot of the copy, as the move leaves it: with no value.
        self.emit_release_check(changed_copy.own_slot, RAX_REGISTER);
        let assembler = &mut self.code_assembler;
        assembler.emit_store_tag(find_tag_field(slot_base, changed_copy.own_slot), UNSET_TAG);
        assembler.emit_jump(after_label);
        assembler.place_label(written_label);
        self.held_slot = None;
    }

    /// A join that only a comparison right after reads, compared with no
    /// joined string ([`JoinedCompare`]): on to `target_label` when the
    /// jump is taken, to `after_label` past both when not; on to the join
    /// and the comparison, which run as written, when the runtime can't
    /// tell.
    fn emit_joined_compare(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        joined_compare: JoinedCompare,
        (target_label, after_label): (CodeLabel, CodeLabel),
    ) {
        let record_offset = self.add_parts_record(bytecode_program, joined_compare.part_items);
        // The cell itself, with no check: one with no value is not
        // compared, and the code written after gives PHP's warning.
        let other_field = match joined_compare.other_operand {
            ValueOperand::SlotValue(slot_index) => {
                Some(find_cell_field(self.slot_base, slot_index))
            }
            _ => None,
        };
        let Some(other_field) = other_field else {
            self.emit_operand_address(
                bytecode_program,
                RDI_REGISTER,
                joined_compare.other_operand,
                block_index,
                0,
            );
            self.emit_compare_parts(joined_compare, record_offset, (target_label, after_label));
            return;
        };
        self.emit_number_compare(
            bytecode_program,
            joined_compare,
            Some(other_field),
            (target_label, after_label),
        );
        self.code_assembler
            .emit_load_effective(RDI_REGISTER, other_field);
        self.emit_compare_parts(joined_compare, record_offset, (target_label, after_label));
    }

    /// A cut string that only a cast or a comparison reads ([`UsedPart`]):
    /// on as [`Self::emit_joined_compare`], and to the two instructions as
    /// written when the runtime did nothing.
    fn emit_used_part(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        used_part: UsedPart,
        (target_label, after_label): (CodeLabel, CodeLabel),
    ) {
        let argument_items = &used_part.argument_items[..usize::from(used_part.argument_count)];
        let moved_slots = self.emit_call_operands(
            bytecode_program,
            block_index,
            (argument_items, used_part.call_bits),
        );
        let mut call_facts = u64::from(used_part.argument_count);
        match used_part.part_use {
            PartUse::CastInto(_) => call_facts |= CAST_PART_FACT,
            PartUse::ComparePart(part_compare) => {
                if matches!(
                    part_compare.comparison_operator,
                    ComparisonOperator::IsEqual | ComparisonOperator::NotEqual
                ) {
                    call_facts |= LOOSE_PART_FACT;
                }
                // One with no value is not compared, as in
                // emit_joined_compare.
                self.emit_operand_address(
                    bytecode_program,
                    RCX_REGISTER,
                    part_compare.other_operand,
                    block_index,
                    0,
                );
            }
        }
        let assembler = &mut self.code_assembler;
        let written_label = assembler.create_label();
        assembler.emit_bytes(&[0x49, 0xC7, 0xC0]); // mov r8, imm32
        assembler.emit_bytes(&(call_facts as i32).to_le_bytes());
        assembler.emit_call_address(find_use_entry(used_part.function_number));
        assembler.emit_bytes(&[0x83, 0xFA, FAILED_CALL_TAG]); // cmp edx, imm8
        assembler.emit_jump_if(EQUAL_CONDITION, written_label);
        for moved_slot in moved_slots {
            // The next string written there lets go of this one.
            if moved_slot != used_part.part_slot {
                self.emit_array_release((moved_slot, 1), (RAX_REGISTER, RAX_REGISTER));
            }
        }
        self.held_slot = None;
        match used_part.part_use {
            PartUse::CastInto(target_slot) => {
                self.emit_store_slot(target_slot, RAX_REGISTER);
                self.code_assembler.emit_jump(after_label);
            }
            PartUse::ComparePart(part_compare) => {
                if matches!(
                    part_compare.comparison_operator,
                    ComparisonOperator::NotEqual | ComparisonOperator::NotIdentical
                ) {
                    self.code_assembler.emit_bytes(&[0x48, 0x83, 0xF0, 0x01]); // xor rax, 1
                }
                self.emit_compare_end(part_compare, (target_label, after_label));
            }
        }
        self.code_assembler.place_label(written_label);
    }

    /// [`Self::emit_joined_compare`] for a string of a slot compared with
    /// a short string written in the script that no number begins with,
    /// joined with a whole number of a slot (`$label === 'label ' . $n`):
    /// the bytes and the digits are compared by `nphp_compare_number_join`.
    /// The string is in the cell at `other_field`, or in the element at
    /// rdx, which stays there. The code goes on here for any other parts
    /// and values.
    fn emit_number_compare(
        &mut self,
        bytecode_program: &BytecodeProgram,
        joined_compare: JoinedCompare,
        other_field: Option<u32>,
        (target_label, after_label): (CodeLabel, CodeLabel),
    ) {
        let [left_part, right_part, PartOperand::NO_PART, ..] = joined_compare.part_items else {
            return;
        };
        let (Some(ValueOperand::ConstantItem(constant_index)), Some(right_slot)) =
            (left_part.find_operand(), right_part.find_slot())
        else {
            return;
        };
        let Some(ScriptConstant::TextBytes(left_bytes)) =
            bytecode_program.constant_items.get(constant_index as usize)
        else {
            return;
        };
        // A string that begins so is no number, whatever follows: `==`
        // compares its bytes, as `===` does.
        if left_bytes.len() > MOST_COMPARED_TEXT
            || !left_bytes
                .first()
                .is_some_and(|first_byte| first_byte.is_ascii_alphabetic())
        {
            return;
        }
        // The left part's length, then its bytes in as many as the
        // runtime may read.
        self.align_constants();
        let left_offset = self.add_constant(&(left_bytes.len() as u64).to_le_bytes());
        let mut record_bytes = [0; MOST_COMPARED_TEXT];
        record_bytes[..left_bytes.len()].copy_from_slice(left_bytes);
        self.add_constant(&record_bytes);
        let is_negated = matches!(
            joined_compare.comparison_operator,
            ComparisonOperator::NotEqual | ComparisonOperator::NotIdentical
        );
        let slot_base = self.slot_base;
        let assembler = &mut self.code_assembler;
        let other_label = assembler.create_label();
        match other_field {
            Some(other_field) => {
                assembler.emit_compare_byte(other_field + CELL_TAG_OFFSET, TEXT_TAG);
            }
            None => native_arrays::emit_tag_compare(assembler, RDX_REGISTER, TEXT_TAG),
        }
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, other_label);
        self.emit_integer_check(ValueOperand::SlotValue(right_slot), other_label);
        let assembler = &mut self.code_assembler;
        match other_field {
            Some(other_field) => assembler.emit_load_memory(RDI_REGISTER, other_field),
            None => assembler.emit_base_operation(
                native_arrays::LOAD_WORD,
                RDI_REGISTER,
                RDX_REGISTER,
                0,
            ),
        }
        assembler.emit_load_address(RSI_REGISTER, left_offset);
        assembler.emit_load_memory(RDX_REGISTER, find_cell_field(slot_base, right_slot));
        assembler.emit_call_address(NPHP_COMPARE_NUMBER_JOIN_ADDRESS);
        if is_negated {
            assembler.emit_bytes(&[0x48, 0x83, 0xF0, 0x01]); // xor rax, 1
        }
        self.emit_compare_end(joined_compare, (target_label, after_label));
        self.code_assembler.place_label(other_label);
    }

    /// The element at rdx, read into a temporary value that only the
    /// comparison after the next instruction reads, compared where it is
    /// with what that instruction joins (`$items['name'] === 'n' . $n`):
    /// no use of the string is counted, and the code goes on past all
    /// three. It goes on here, with rdx as it was, for anything
    /// [`Self::emit_number_compare`] doesn't compare.
    pub(super) fn emit_element_compare(
        &mut self,
        bytecode_program: &BytecodeProgram,
        target_slot: u32,
    ) {
        let instruction_items = &bytecode_program.block_items[self.current_block].instruction_items;
        let Some(mut join_index) = self.instruction_index.map(|read_index| read_index + 1) else {
            return;
        };
        while matches!(
            instruction_items.get(join_index),
            Some(CodeInstruction::PathKey { .. })
        ) {
            join_index += 1;
        }
        let Some(joined_compare) = find_joined_compare(
            instruction_items,
            &bytecode_program.constant_items,
            join_index,
        ) else {
            return;
        };
        let Some(join_slot) = find_written_slot(instruction_items[join_index]) else {
            return;
        };
        let is_read_once = |slot_index: u32| {
            slot_index >= self.frame_variable_count
                && self.read_count_items.get(slot_index as usize) == Some(&1)
        };
        let read_index = self.instruction_index.unwrap_or_default();
        if joined_compare.other_operand != ValueOperand::SlotValue(target_slot)
            || !is_read_once(target_slot)
            || !is_read_once(join_slot)
            || !(read_index + 1..join_index + 2)
                .all(|passed_index| self.unjumped_items.get(passed_index) == Some(&true))
        {
            return;
        }
        let end_labels = (
            self.jump_labels.get(joined_compare.target_index as usize),
            self.jump_labels.get(join_index + 2),
        );
        if let (Some(&target_label), Some(&after_label)) = end_labels {
            self.emit_number_compare(
                bytecode_program,
                joined_compare,
                None,
                (target_label, after_label),
            );
        }
    }

    /// The call of `nphp_compare_parts`, with the other value's cell in rdi,
    /// and the jumps on what it gives.
    fn emit_compare_parts(
        &mut self,
        joined_compare: JoinedCompare,
        record_offset: u32,
        (target_label, after_label): (CodeLabel, CodeLabel),
    ) {
        let assembler = &mut self.code_assembler;
        let written_label = assembler.create_label();
        assembler.emit_load_effective(RSI_REGISTER, find_cell_field(self.slot_base, 0));
        assembler.emit_load_address(RDX_REGISTER, record_offset);
        assembler.emit_load_constant(RCX_REGISTER, joined_compare.comparison_operator as i64);
        assembler.emit_call_address(NPHP_COMPARE_PARTS_ADDRESS);
        assembler.emit_compare_constant(RAX_REGISTER, NOT_COMPARED as i32);
        assembler.emit_jump_if(EQUAL_CONDITION, written_label);
        self.emit_compare_end(joined_compare, (target_label, after_label));
        self.code_assembler.place_label(written_label);
    }

    /// What follows a comparison that left 1 or 0 in rax: the value
    /// written, or the jump taken, then on past the join and the
    /// comparison.
    fn emit_compare_end(
        &mut self,
        joined_compare: JoinedCompare,
        (target_label, after_label): (CodeLabel, CodeLabel),
    ) {
        if let Some(value_slot) = joined_compare.value_slot {
            self.emit_store_boolean(value_slot);
            self.code_assembler.emit_jump(after_label);
            return;
        }
        let assembler = &mut self.code_assembler;
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(
            if joined_compare.jump_when {
                NOT_EQUAL_CONDITION
            } else {
                EQUAL_CONDITION
            },
            target_label,
        );
        assembler.emit_jump(after_label);
    }

    /// The offset of the table of names of the frames laid out as
    /// `frame_index`, made the first time.
    fn find_name_table(&mut self, bytecode_program: &BytecodeProgram, frame_index: u32) -> u32 {
        match self.name_table_offsets.get(&frame_index) {
            Some(&table_offset) => table_offset,
            None => {
                let frame_layout = &bytecode_program.frame_items[frame_index as usize];
                let table_bytes = create_name_table(
                    bytecode_program.find_variable_names(self.script_program, frame_index as usize),
                    frame_layout
                        .name_store_slot
                        .expect("a frame that finds variables by name has a store"),
                );
                let table_offset = self.add_constant(&table_bytes);
                self.name_table_offsets.insert(frame_index, table_offset);
                table_offset
            }
        }
    }

    /// Stops the script when a function that isn't on from the start is
    /// off: its declaration hasn't run.
    fn emit_switch_check(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        function_index: u32,
        call_line: u32,
    ) {
        let stub_label = self.add_call_stub(
            bytecode_program,
            block_index,
            (CallFailure::UndefinedFunction, function_index, 0),
            call_line,
        );
        let switch_field = self.switch_field + function_index;
        self.code_assembler.emit_compare_byte_zero(switch_field);
        self.code_assembler
            .emit_jump_if(EQUAL_CONDITION, stub_label);
    }

    /// The start of a call: the function's frame, below the stack, with no
    /// values. A call of a function no file declares stops the program.
    fn emit_start_call(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        function_index: u32,
        call_line: u32,
    ) {
        let Some(frame_size) = find_frame_size(bytecode_program, function_index) else {
            let stub_label = self.add_call_stub(
                bytecode_program,
                block_index,
                (CallFailure::UndefinedFunction, function_index, 0),
                call_line,
            );
            self.code_assembler.emit_jump(stub_label);
            return;
        };
        if !bytecode_program.function_start_items[function_index as usize] {
            self.emit_switch_check(bytecode_program, block_index, function_index, call_line);
        }
        let large_label = self.add_frames_stub(
            block_index,
            (CallFailure::FramesTooLarge, function_index),
            call_line,
        );
        let assembler = &mut self.code_assembler;
        assembler.emit_move_stack(frame_size, false);
        // Calls that would take the stack too low stop.
        assembler.emit_compare_memory(RSP_REGISTER, STACK_LIMIT_FIELD);
        assembler.emit_jump_if(BELOW_CONDITION, large_label);
        emit_unset_frame(assembler, frame_size);
    }

    /// A value for the call started last, whose frame is at rsp: the
    /// parameter `argument_index` gets a copy, if there is one.
    fn emit_pass_argument(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        (function_index, argument_index, argument_operand): (u32, u32, ValueOperand),
        read_line: u32,
    ) {
        if let ValueOperand::SlotValue(slot_index) = argument_operand {
            self.emit_value_check(slot_index, block_index, read_line);
        }
        let parameter_count =
            bytecode_program.find_parameter_count(self.script_program, function_index);
        let extra_room = self.extra_room_items[function_index as usize];
        let cell_offset = match bytecode_program.find_argument_list_slot(function_index) {
            // A value past the parameters, in the frame's room: as a
            // parameter, after the count's and the list's slots.
            Some(count_slot)
                if argument_index >= parameter_count
                    && argument_index - parameter_count < extra_room =>
            {
                CELL_SIZE * (count_slot + 2 + argument_index - parameter_count)
            }
            _ => CELL_SIZE * argument_index,
        };
        if argument_index >= parameter_count && cell_offset == CELL_SIZE * argument_index {
            // Kept for func_get_arg(), when the function asks for it.
            if let Some(count_slot) = bytecode_program.find_argument_list_slot(function_index) {
                self.emit_operand_address(
                    bytecode_program,
                    RSI_REGISTER,
                    argument_operand,
                    block_index,
                    0,
                );
                self.code_assembler.emit_stack_operation(
                    0x8D,
                    RDI_REGISTER,
                    CELL_SIZE * (count_slot + 1),
                );
                self.emit_names_routine(NPHP_KEEP_ARGUMENT_ADDRESS);
                self.emit_names_check(block_index, read_line);
            }
            return;
        }
        let general_label = self.code_assembler.create_label();
        let done_label = self.code_assembler.create_label();
        match argument_operand {
            ValueOperand::ConstantValue(integer_value) => {
                let assembler = &mut self.code_assembler;
                assembler.emit_load_constant(RAX_REGISTER, integer_value);
                assembler.emit_stack_operation(MOV_OPCODE, RAX_REGISTER, cell_offset);
                assembler.emit_store_stack_tag(cell_offset + CELL_TAG_OFFSET, INTEGER_TAG);
                return;
            }
            ValueOperand::SlotValue(slot_index) => {
                if self.is_surely_whole(slot_index) {
                    self.emit_load_integer(RAX_REGISTER, argument_operand);
                    let assembler = &mut self.code_assembler;
                    assembler.emit_stack_operation(MOV_OPCODE, RAX_REGISTER, cell_offset);
                    assembler.emit_store_stack_tag(cell_offset + CELL_TAG_OFFSET, INTEGER_TAG);
                    return;
                }
                // A string or an array goes through the runtime, which
                // counts its uses.
                let is_text_free = self.is_text_free(slot_index);
                let assembler = &mut self.code_assembler;
                if !is_text_free {
                    assembler
                        .emit_compare_byte(find_tag_field(self.slot_base, slot_index), TEXT_TAG);
                    assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, general_label);
                }
                assembler
                    .emit_load_memory(RAX_REGISTER, find_cell_field(self.slot_base, slot_index));
                assembler
                    .emit_load_memory(RCX_REGISTER, find_tag_field(self.slot_base, slot_index));
                assembler.emit_stack_operation(MOV_OPCODE, RAX_REGISTER, cell_offset);
                assembler.emit_stack_operation(
                    MOV_OPCODE,
                    RCX_REGISTER,
                    cell_offset + CELL_TAG_OFFSET,
                );
                if is_text_free {
                    return;
                }
                assembler.emit_jump(done_label);
            }
            ValueOperand::ConstantItem(_) => {
                if let Some((value_tag, cell_payload)) =
                    Self::find_plain_constant(bytecode_program, argument_operand)
                {
                    let assembler = &mut self.code_assembler;
                    assembler.emit_load_constant(RAX_REGISTER, cell_payload as i64);
                    assembler.emit_stack_operation(MOV_OPCODE, RAX_REGISTER, cell_offset);
                    assembler.emit_store_stack_tag(cell_offset + CELL_TAG_OFFSET, value_tag);
                    return;
                }
            }
        }
        self.code_assembler.place_label(general_label);
        self.emit_operand_address(
            bytecode_program,
            RSI_REGISTER,
            argument_operand,
            block_index,
            0,
        );
        let assembler = &mut self.code_assembler;
        assembler.emit_stack_operation(0x8D, RDI_REGISTER, cell_offset);
        assembler.emit_call_address(NPHP_COPY_VALUE_ADDRESS);
        assembler.place_label(done_label);
    }

    /// In an entrance of a function with a block for calls that leave out
    /// parameters before their last value: goes to the label it gives, with
    /// that block, when a parameter with no value has one after it that has
    /// one.
    fn emit_gap_search(
        &mut self,
        bytecode_program: &BytecodeProgram,
        function_index: u32,
    ) -> Option<(usize, CodeLabel)> {
        let skipped_block = bytecode_program.skipped_block_items[function_index as usize]?;
        let parameter_count =
            bytecode_program.find_parameter_count(self.script_program, function_index);
        let first_index = bytecode_program.find_required_count(self.script_program, function_index);
        let assembler = &mut self.code_assembler;
        let gap_label = assembler.create_label();
        let whole_label = assembler.create_label();
        // One label for each parameter after the first that may be left
        // out: a search for a value goes on there.
        let search_labels: Vec<CodeLabel> = (first_index + 1..parameter_count)
            .map(|_| assembler.create_label())
            .collect();
        for (parameter_index, &search_label) in (first_index..).zip(&search_labels) {
            assembler.emit_compare_byte(
                find_tag_field(FRAME_OFFSET_FLAG, parameter_index),
                UNSET_TAG,
            );
            assembler.emit_jump_if(EQUAL_CONDITION, search_label);
        }
        assembler.emit_jump(whole_label);
        for (parameter_index, &search_label) in (first_index + 1..).zip(&search_labels) {
            assembler.place_label(search_label);
            assembler.emit_compare_byte(
                find_tag_field(FRAME_OFFSET_FLAG, parameter_index),
                UNSET_TAG,
            );
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, gap_label);
        }
        assembler.place_label(whole_label);
        Some((skipped_block, gap_label))
    }

    /// Runs the function of the call started last, with rbp at its frame,
    /// then takes what it gives into `target_slot`. Too few values, or
    /// calls nested too deep, stop the program.
    fn emit_finish_call(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        (function_index, argument_count, target_slot, leaves_gap): (u32, u32, u32, bool),
        call_line: u32,
        block_labels: &[CodeLabel],
    ) {
        let Some(frame_size) = find_frame_size(bytecode_program, function_index) else {
            // StartCall stopped the program already.
            return;
        };
        let parameter_count =
            bytecode_program.find_parameter_count(self.script_program, function_index);
        let is_few = argument_count
            < bytecode_program.find_required_count(self.script_program, function_index);
        let few_block = bytecode_program.few_block_items[function_index as usize];
        if is_few && few_block.is_none() {
            self.emit_missing_stop(
                bytecode_program,
                block_index,
                (function_index, argument_count, None),
                call_line,
            );
            return;
        }
        let call_place = self.add_place_record(block_index, call_line);
        let deep_label = self.add_frames_stub(
            block_index,
            (CallFailure::CallsTooDeep, function_index),
            call_line,
        );
        let function_block = few_block
            .filter(|_| is_few)
            .or(
                bytecode_program.skipped_block_items[function_index as usize]
                    .filter(|_| leaves_gap),
            )
            .or(bytecode_program.function_block_items[function_index as usize])
            .expect("a function with a frame has a block");
        let assembler = &mut self.code_assembler;
        assembler.emit_step_memory(CALL_DEPTH_FIELD, false);
        assembler.emit_compare_memory_constant(CALL_DEPTH_FIELD, MAX_CALL_DEPTH as i32);
        assembler.emit_jump_if(GREATER_CONDITION, deep_label);
        if let Some(count_slot) = bytecode_program.find_argument_list_slot(function_index) {
            // How many values the call gave, for func_num_args().
            let count_offset = CELL_SIZE * count_slot;
            assembler.emit_load_constant(RAX_REGISTER, i64::from(argument_count));
            assembler.emit_stack_operation(MOV_OPCODE, RAX_REGISTER, count_offset);
            assembler.emit_store_stack_tag(count_offset + CELL_TAG_OFFSET, INTEGER_TAG);
        }
        assembler.emit_push(RBP_REGISTER);
        assembler.emit_bytes(&[0x48, 0x8D, 0x6C, 0x24, 0x08]); // lea rbp, [rsp + 8]
        assembler.emit_call(block_labels[function_block]);
        let count_slot = bytecode_program
            .find_argument_list_slot(function_index)
            .unwrap_or(if is_few { GIVEN_COUNT_SLOT } else { u32::MAX });
        let call_record = self.add_call_record(
            Some(call_place),
            function_index,
            (parameter_count, frame_size, count_slot),
        );
        self.add_trace_entry(CALL_KIND, call_record);
        let assembler = &mut self.code_assembler;
        assembler.emit_pop(RBP_REGISTER);
        assembler.emit_step_memory(CALL_DEPTH_FIELD, true);
        if frame_size > 0 {
            assembler.emit_move_stack(frame_size, true);
        }
        // `return f(...)`: the value the function left is the one this
        // function gives, where it is. Anything else that reaches the
        // `return` takes the ordinary way.
        let returns_at_once = self.slot_base == FRAME_OFFSET_FLAG
            && target_slot >= self.frame_variable_count
            && self.instruction_index.is_some_and(|instruction_index| {
                matches!(
                    bytecode_program.block_items[block_index]
                        .instruction_items
                        .get(instruction_index + 1),
                    Some(CodeInstruction::ReturnValue {
                        return_operand: ValueOperand::SlotValue(return_slot),
                    }) if *return_slot == target_slot
                )
            });
        if returns_at_once {
            let function_end_label = self.function_end_label;
            self.code_assembler.emit_jump(function_end_label);
            return;
        }
        // The value the function left: moved, with its count of uses.
        self.emit_take_return(target_slot);
    }

    /// A call written in the script that gives no value to a parameter with
    /// no default value: `parameter_index`, which it left out before one
    /// it gave by name, or the one after its last value. PHP stops in the
    /// function, at that parameter: a call that reports, so the stack trace
    /// shows it.
    fn emit_missing_stop(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        (function_index, argument_count, parameter_index): (u32, u32, Option<u32>),
        call_line: u32,
    ) {
        if find_frame_size(bytecode_program, function_index).is_none() {
            // StartCall stopped the program already.
            return;
        }
        let script_function = &self.script_program.function_items[function_index as usize];
        let function_body = script_function
            .function_body
            .as_ref()
            .expect("a function with a frame has a body");
        let missing_index = parameter_index.unwrap_or(argument_count);
        let declared_line = function_body.parameter_items[missing_index as usize].line_number;
        let stub_label = match parameter_index {
            None => {
                let call_failure = CallFailure::find_few_failure(
                    function_body.count_required() as u32,
                    function_body.parameter_items.len() as u32,
                );
                self.add_call_stub(
                    bytecode_program,
                    block_index,
                    (call_failure, function_index, argument_count),
                    call_line,
                )
            }
            Some(parameter_index) => {
                let parameter_name = function_body
                    .list_parameter_names()
                    .nth(parameter_index as usize)
                    .expect("a parameter has a name");
                let mut error_message = String::new();
                let _ = write_missing_argument(
                    script_function.function_name.as_bytes(),
                    parameter_index + 1,
                    parameter_name.as_bytes(),
                    &mut error_message,
                );
                self.add_static_stub(
                    (block_index, call_line),
                    (ThrownClass::ArgumentCountError as u8, 0),
                    &error_message,
                    "",
                )
            }
        };
        let call_place = self.add_place_record(block_index, call_line);
        if let Some(declared_place) = self.add_declared_record(function_index, declared_line)
            && let Some(error_stub) = self
                .error_stub_items
                .iter_mut()
                .find(|error_stub| error_stub.stub_label == stub_label)
            && let StubKind::StopReport { place_offset, .. } = &mut error_stub.stub_kind
        {
            *place_offset = declared_place;
        }
        let call_record = self.add_call_record(
            Some(call_place),
            function_index,
            (argument_count, 0, u32::MAX),
        );
        let assembler = &mut self.code_assembler;
        assembler.emit_push(RBP_REGISTER);
        assembler.emit_bytes(&[0x48, 0x8D, 0x6C, 0x24, 0x08]); // lea rbp, [rsp + 8]
        assembler.emit_call(stub_label);
        assembler.drop_push();
        self.add_trace_entry(CALL_KIND, call_record);
    }

    /// `return`: the value goes into the return cell, a variable's or a
    /// temporary's moved, since the frame ends; then the function ends.
    fn emit_return_value(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        return_operand: ValueOperand,
        read_line: u32,
    ) {
        match return_operand {
            ValueOperand::ConstantValue(integer_value) => {
                let assembler = &mut self.code_assembler;
                assembler.emit_load_constant(RAX_REGISTER, integer_value);
                assembler.emit_store_memory(RETURN_CELL_FIELD, RAX_REGISTER);
                assembler.emit_store_tag(RETURN_CELL_FIELD + CELL_TAG_OFFSET, INTEGER_TAG);
            }
            ValueOperand::SlotValue(slot_index) => {
                self.emit_value_check(slot_index, block_index, read_line);
                let assembler = &mut self.code_assembler;
                assembler
                    .emit_load_memory(RAX_REGISTER, find_cell_field(self.slot_base, slot_index));
                assembler
                    .emit_load_memory(RCX_REGISTER, find_tag_field(self.slot_base, slot_index));
                assembler.emit_store_memory(RETURN_CELL_FIELD, RAX_REGISTER);
                assembler.emit_store_memory(RETURN_CELL_FIELD + CELL_TAG_OFFSET, RCX_REGISTER);
                // The frame ends: only a string must not stay there too.
                if !self.is_text_free(slot_index) {
                    self.code_assembler
                        .emit_store_tag(find_tag_field(self.slot_base, slot_index), UNSET_TAG);
                }
            }
            ValueOperand::ConstantItem(_) => {
                if let Some((value_tag, cell_payload)) =
                    Self::find_plain_constant(bytecode_program, return_operand)
                {
                    let assembler = &mut self.code_assembler;
                    assembler.emit_load_constant(RAX_REGISTER, cell_payload as i64);
                    assembler.emit_store_memory(RETURN_CELL_FIELD, RAX_REGISTER);
                    assembler.emit_store_tag(RETURN_CELL_FIELD + CELL_TAG_OFFSET, value_tag);
                } else {
                    self.emit_operand_address(
                        bytecode_program,
                        RSI_REGISTER,
                        return_operand,
                        block_index,
                        0,
                    );
                    let assembler = &mut self.code_assembler;
                    assembler.emit_load_effective(RDI_REGISTER, RETURN_CELL_FIELD);
                    assembler.emit_call_address(NPHP_COPY_VALUE_ADDRESS);
                }
            }
        }
        self.code_assembler.emit_jump(self.function_end_label);
    }

    /// The end of a function's block: lets go of the strings its frame
    /// holds, and of the variables it made by name.
    fn emit_function_end(&mut self, frame_layout: &FrameLayout) {
        if let Some(count_slot) = frame_layout.argument_list_slot {
            // Only a list made for the values past the parameters: those
            // in the frame's room are let go of as its other slots are.
            let kept_label = self.code_assembler.create_label();
            let assembler = &mut self.code_assembler;
            assembler
                .emit_compare_byte(find_tag_field(FRAME_OFFSET_FLAG, count_slot + 1), STORE_TAG);
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, kept_label);
            assembler.emit_load_effective(
                RDI_REGISTER,
                find_cell_field(FRAME_OFFSET_FLAG, count_slot + 1),
            );
            self.emit_names_routine(NPHP_RELEASE_ARGUMENTS_ADDRESS);
            self.code_assembler.place_label(kept_label);
        }
        let assembler = &mut self.code_assembler;
        if let Some(store_slot) = frame_layout.name_store_slot {
            // Only a call that made a variable by name has a store; a
            // program that carries no piece for names never has one.
            let kept_label = assembler.create_label();
            assembler.emit_compare_byte(find_tag_field(FRAME_OFFSET_FLAG, store_slot), STORE_TAG);
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, kept_label);
            assembler
                .emit_load_effective(RDI_REGISTER, find_cell_field(FRAME_OFFSET_FLAG, store_slot));
            assembler.emit_call_address(NPHP_RELEASE_STORE_ADDRESS);
            assembler.place_label(kept_label);
        }
        for slot_index in 0..frame_layout.slot_count {
            if self.is_text_free(slot_index) {
                continue;
            }
            let assembler = &mut self.code_assembler;
            let kept_label = assembler.create_label();
            assembler.emit_compare_byte(find_tag_field(FRAME_OFFSET_FLAG, slot_index), TEXT_TAG);
            assembler.emit_jump_if(BELOW_CONDITION, kept_label);
            assembler
                .emit_load_effective(RDI_REGISTER, find_cell_field(FRAME_OFFSET_FLAG, slot_index));
            assembler.emit_call_address(NPHP_RELEASE_CELL_ADDRESS);
            assembler.place_label(kept_label);
        }
    }

    /// Where a call that fails goes: a message with the function's name.
    fn add_call_stub(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        (call_failure, function_index, argument_count): (CallFailure, u32, u32),
        call_line: u32,
    ) -> CodeLabel {
        let function_name =
            &self.script_program.function_items[function_index as usize].function_name;
        let required_count =
            bytecode_program.find_required_count(self.script_program, function_index);
        let declared_place = self
            .script_program
            .find_declared_spot(function_index as usize);
        let marked_place = |file_index: usize, line_number: u32| {
            (
                format!("{PATH_START}{}{PATH_END}", self.site_part_items[file_index]),
                line_number,
            )
        };
        let other_place = match call_failure {
            CallFailure::TooFewArguments | CallFailure::FewerThanRequired => {
                Some(marked_place(self.block_file_items[block_index], call_line))
            }
            CallFailure::FunctionRedeclared => declared_place
                .map(|(declared_file, declared_line)| marked_place(declared_file, declared_line)),
            _ => None,
        };
        let error_message = call_failure.create_message(
            function_name,
            (argument_count, required_count),
            other_place
                .as_ref()
                .map(|(place_file, place_line)| (place_file.as_str(), *place_line)),
        );
        let stop_kind = match call_failure.find_stop_kind() {
            Some(Some(thrown_class)) => thrown_class as u8,
            Some(None) => FATAL_KIND,
            None => OWN_LIMIT_KIND,
        };
        let added_flags = match call_failure {
            CallFailure::FunctionRedeclared => self.find_declaration_flags(function_index),
            _ => 0,
        };
        self.add_static_stub(
            (block_index, call_line),
            (stop_kind, added_flags),
            &error_message,
            "",
        )
    }

    /// Where a call of `function_index` that nests too deep or would take
    /// the stack too low (`call_failure`) stops ([`StubKind::FramesStop`]).
    fn add_frames_stub(
        &mut self,
        block_index: usize,
        (call_failure, function_index): (CallFailure, u32),
        call_line: u32,
    ) -> CodeLabel {
        let function_name = self.script_program.function_items[function_index as usize]
            .function_name
            .clone();
        let name_offset = self.add_constant(function_name.as_bytes());
        let place_offset = self.add_place_record(block_index, call_line);
        self.add_error_stub(StubKind::FramesStop {
            call_failure,
            name_offset,
            name_length: function_name.len() as u32,
            place_offset,
        })
    }

    /// rax = 1 when `left <operator> right` holds, 0 when not: two whole
    /// numbers are compared here, other types in the runtime.
    fn emit_compare(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        (comparison_operator, left_operand, right_operand): (
            ComparisonOperator,
            ValueOperand,
            ValueOperand,
        ),
        operand_lines: [u32; 2],
    ) {
        let general_label = self.code_assembler.create_label();
        let done_label = self.code_assembler.create_label();
        let has_constant_item = matches!(left_operand, ValueOperand::ConstantItem(_))
            || matches!(right_operand, ValueOperand::ConstantItem(_));
        let is_short_text = self.emit_short_compare(
            bytecode_program,
            (comparison_operator, left_operand, right_operand),
            general_label,
        );
        if is_short_text {
            self.code_assembler.begin_cold_code();
        }
        if !has_constant_item {
            self.emit_integer_check(left_operand, general_label);
            self.emit_integer_check(right_operand, general_label);
            self.emit_load_integer(RAX_REGISTER, left_operand);
            self.emit_load_integer(RCX_REGISTER, right_operand);
            let assembler = &mut self.code_assembler;
            assembler.emit_register_operation(CMP_OPCODE, RAX_REGISTER, RCX_REGISTER);
            assembler.emit_set_if(find_condition_code(comparison_operator));
            // Any other type: out of the way.
            assembler.begin_cold_code();
        }
        self.code_assembler.place_label(general_label);
        let (routine_address, is_opposite) = find_compare_routine(comparison_operator);
        let takes_operator = routine_address == NPHP_COMPARE_WITH_ADDRESS;
        let (left_register, right_register) = if takes_operator {
            (RSI_REGISTER, RDX_REGISTER)
        } else {
            (RDI_REGISTER, RSI_REGISTER)
        };
        self.emit_operand_address(
            bytecode_program,
            left_register,
            left_operand,
            block_index,
            operand_lines[0],
        );
        self.emit_operand_address(
            bytecode_program,
            right_register,
            right_operand,
            block_index,
            operand_lines[1],
        );
        let assembler = &mut self.code_assembler;
        if takes_operator {
            assembler.emit_load_constant(RDI_REGISTER, comparison_operator as i64);
        }
        // A comparison never warns.
        assembler.emit_call_address(routine_address);
        if is_opposite {
            assembler.emit_bytes(&[0x48, 0x83, 0xF0, 0x01]); // xor rax, 1
        }
        if !has_constant_item || is_short_text {
            assembler.emit_jump(done_label);
            assembler.end_cold_code();
        }
        assembler.place_label(done_label);
    }

    /// `$slot === '<string>'` and `!==`, of [`Self::emit_compare`], for a
    /// string of up to 8 bytes: rax = 1 or 0 for a slot that holds a
    /// string, its bytes compared as one word; on to `general_label` for
    /// any other value. `false`, with nothing written, for any other
    /// comparison, and for code that runs once, where the call is shorter.
    fn emit_short_compare(
        &mut self,
        bytecode_program: &BytecodeProgram,
        (comparison_operator, left_operand, right_operand): (
            ComparisonOperator,
            ValueOperand,
            ValueOperand,
        ),
        general_label: CodeLabel,
    ) -> bool {
        let is_identical = match comparison_operator {
            ComparisonOperator::IsIdentical => true,
            ComparisonOperator::NotIdentical => false,
            _ => return false,
        };
        let ValueOperand::SlotValue(tested_slot) = left_operand else {
            return false;
        };
        let Some(text_bytes) = find_short_text(bytecode_program, right_operand) else {
            return false;
        };
        if !self.is_repeated() {
            return false;
        }
        let slot_base = self.slot_base;
        let assembler = &mut self.code_assembler;
        let ended_label = assembler.create_label();
        assembler.emit_compare_byte(find_tag_field(slot_base, tested_slot), TEXT_TAG);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
        assembler.emit_load_memory(RDX_REGISTER, find_cell_field(slot_base, tested_slot));
        // The answer for a string of another length.
        assembler.emit_load_constant(RAX_REGISTER, i64::from(!is_identical));
        emit_length_compare(assembler, text_bytes.len());
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, ended_label);
        emit_bytes_compare(assembler, text_bytes);
        assembler.emit_set_if(if is_identical {
            EQUAL_CONDITION
        } else {
            NOT_EQUAL_CONDITION
        });
        assembler.place_label(ended_label);
        true
    }

    /// Jumps to `target_label` when `left <operator> right` is
    /// `jump_when`: two whole numbers are compared and jump here, with no
    /// 1 or 0 in between; other types are compared in the runtime.
    fn emit_jump_if_compare(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        (comparison_operator, left_operand, right_operand): (
            ComparisonOperator,
            ValueOperand,
            ValueOperand,
        ),
        operand_lines: [u32; 2],
        (jump_when, target_label): (bool, CodeLabel),
    ) {
        let general_label = self.code_assembler.create_label();
        let done_label = self.code_assembler.create_label();
        let has_constant_item = matches!(left_operand, ValueOperand::ConstantItem(_))
            || matches!(right_operand, ValueOperand::ConstantItem(_));
        let text_label = self.emit_text_test(
            bytecode_program,
            (comparison_operator, left_operand, right_operand),
            (jump_when, target_label),
            done_label,
        );
        let is_text_test = text_label.is_some();
        if let Some(text_label) = text_label {
            // The strings of one length and the other types: out of the way.
            self.code_assembler.begin_cold_code();
            self.code_assembler.place_label(text_label);
        }
        if !has_constant_item {
            self.emit_integer_check(left_operand, general_label);
            self.emit_integer_check(right_operand, general_label);
            match (left_operand, right_operand) {
                (ValueOperand::SlotValue(left_slot), ValueOperand::ConstantValue(right_number))
                    if let Ok(right_number) = i32::try_from(right_number) =>
                {
                    self.code_assembler.emit_compare_memory_constant(
                        find_cell_field(self.slot_base, left_slot),
                        right_number,
                    );
                }
                _ => {
                    self.emit_load_integer(RAX_REGISTER, left_operand);
                    self.emit_load_integer(RCX_REGISTER, right_operand);
                    self.code_assembler.emit_register_operation(
                        CMP_OPCODE,
                        RAX_REGISTER,
                        RCX_REGISTER,
                    );
                }
            }
            // A condition code with its lowest bit flipped is its opposite.
            let condition_code = find_condition_code(comparison_operator);
            let assembler = &mut self.code_assembler;
            assembler.emit_jump_if(
                if jump_when {
                    condition_code
                } else {
                    condition_code ^ 1
                },
                target_label,
            );
            // Any other type: out of the way.
            assembler.begin_cold_code();
        }
        self.code_assembler.place_label(general_label);
        if let (
            ComparisonOperator::IsIdentical | ComparisonOperator::NotIdentical,
            ValueOperand::SlotValue(tested_slot),
            ValueOperand::ConstantValue(_),
        ) = (comparison_operator, left_operand, right_operand)
        {
            // No whole number, as the key of a `foreach` that is a string:
            // any other value there is is not identical to one.
            let is_identical = comparison_operator == ComparisonOperator::IsIdentical;
            let other_label = if jump_when == is_identical {
                done_label
            } else {
                target_label
            };
            let tag_field = find_tag_field(self.slot_base, tested_slot);
            let assembler = &mut self.code_assembler;
            let call_label = assembler.create_label();
            const _: () =
                assert!(UNSET_TAG == 0 && crate::native_layout::REFERENCE_TAG == ARRAY_TAG + 1);
            assembler.emit_compare_byte_zero(tag_field);
            assembler.emit_jump_if(EQUAL_CONDITION, call_label);
            assembler.emit_compare_byte(tag_field, ARRAY_TAG);
            assembler.emit_jump_if(BELOW_EQUAL_CONDITION, other_label);
            assembler.place_label(call_label);
        }
        if !has_constant_item {
            self.emit_float_jump(
                (comparison_operator, left_operand, right_operand),
                (jump_when, target_label),
                done_label,
            );
        }
        let (routine_address, is_opposite) = find_compare_routine(comparison_operator);
        let takes_operator = routine_address == NPHP_COMPARE_WITH_ADDRESS;
        let (left_register, right_register) = if takes_operator {
            (RSI_REGISTER, RDX_REGISTER)
        } else {
            (RDI_REGISTER, RSI_REGISTER)
        };
        self.emit_operand_address(
            bytecode_program,
            left_register,
            left_operand,
            block_index,
            operand_lines[0],
        );
        self.emit_operand_address(
            bytecode_program,
            right_register,
            right_operand,
            block_index,
            operand_lines[1],
        );
        let assembler = &mut self.code_assembler;
        if takes_operator {
            assembler.emit_load_constant(RDI_REGISTER, comparison_operator as i64);
        }
        // A comparison never warns.
        assembler.emit_call_address(routine_address);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(
            if jump_when != is_opposite {
                NOT_EQUAL_CONDITION
            } else {
                EQUAL_CONDITION
            },
            target_label,
        );
        if !has_constant_item || is_text_test {
            assembler.emit_jump(done_label);
            assembler.end_cold_code();
        }
        assembler.place_label(done_label);
    }

    /// `$slot === '<string>'` and `!==`, of [`Self::emit_jump_if_compare`],
    /// for what needs no look at the bytes: the same block is the same
    /// string, a string of another length is another, and a whole number
    /// is no string. On to `target_label` or `done_label` then, and to the
    /// label this gives for the others. `None`, with nothing written, for
    /// any other comparison.
    fn emit_text_test(
        &mut self,
        bytecode_program: &BytecodeProgram,
        (comparison_operator, left_operand, right_operand): (
            ComparisonOperator,
            ValueOperand,
            ValueOperand,
        ),
        (jump_when, target_label): (bool, CodeLabel),
        done_label: CodeLabel,
    ) -> Option<CodeLabel> {
        let is_identical = match comparison_operator {
            ComparisonOperator::IsIdentical => true,
            ComparisonOperator::NotIdentical => false,
            _ => return None,
        };
        let (ValueOperand::SlotValue(tested_slot), ValueOperand::ConstantItem(constant_index)) =
            (left_operand, right_operand)
        else {
            return None;
        };
        let Some(script_constant @ ScriptConstant::TextBytes(_)) =
            bytecode_program.constant_items.get(constant_index as usize)
        else {
            return None;
        };
        let cell_offset = self.find_constant_cell(script_constant);
        let short_text = find_short_text(bytecode_program, right_operand);
        let (same_label, other_label) = if jump_when == is_identical {
            (target_label, done_label)
        } else {
            (done_label, target_label)
        };
        let slot_base = self.slot_base;
        let assembler = &mut self.code_assembler;
        let text_label = assembler.create_label();
        let general_label = assembler.create_label();
        assembler.emit_compare_byte(find_tag_field(slot_base, tested_slot), TEXT_TAG);
        assembler.emit_jump_if(EQUAL_CONDITION, text_label);
        assembler.emit_compare_byte(find_tag_field(slot_base, tested_slot), INTEGER_TAG);
        assembler.emit_jump_if(EQUAL_CONDITION, other_label);
        assembler.emit_jump(general_label);
        assembler.place_label(text_label);
        if let Some(text_bytes) = short_text {
            // All its bytes are one word: nothing is left for the runtime.
            assembler.emit_load_memory(RDX_REGISTER, find_cell_field(slot_base, tested_slot));
            emit_length_compare(assembler, text_bytes.len());
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, other_label);
            emit_bytes_compare(assembler, text_bytes);
            assembler.emit_jump_if(EQUAL_CONDITION, same_label);
            assembler.emit_jump(other_label);
            return Some(general_label);
        }
        assembler.emit_load_memory(RAX_REGISTER, find_cell_field(slot_base, tested_slot));
        assembler.emit_load_address(RCX_REGISTER, cell_offset);
        assembler.emit_base_operation(native_arrays::LOAD_WORD, RCX_REGISTER, RCX_REGISTER, 0);
        assembler.emit_register_operation(CMP_OPCODE, RAX_REGISTER, RCX_REGISTER);
        assembler.emit_jump_if(EQUAL_CONDITION, same_label);
        const LENGTH_OFFSET: u8 = TEXT_LENGTH_OFFSET as u8;
        assembler.emit_base_operation(
            native_arrays::LOAD_HALF,
            RAX_REGISTER,
            RAX_REGISTER,
            LENGTH_OFFSET,
        );
        assembler.emit_base_operation(
            native_arrays::COMPARE_HALF,
            RAX_REGISTER,
            RCX_REGISTER,
            LENGTH_OFFSET,
        );
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, other_label);
        assembler.emit_jump(general_label);
        Some(general_label)
    }

    /// The jump of [`Self::emit_jump_if_compare`] for `<`, `<=`, `>` and `>=`
    /// with a float on one side or both and a float or a whole number on
    /// the other, as PHP compares them: both as floats, and never true
    /// with NAN. Goes on after itself for any other type, and to
    /// `done_label` when it doesn't jump.
    fn emit_float_jump(
        &mut self,
        (comparison_operator, left_operand, right_operand): (
            ComparisonOperator,
            ValueOperand,
            ValueOperand,
        ),
        (jump_when, target_label): (bool, CodeLabel),
        done_label: CodeLabel,
    ) {
        // `a < b` is `b > a`: "above" alone is false with NAN.
        let (upper_operand, lower_operand, true_condition) = match comparison_operator {
            ComparisonOperator::IsLess => (right_operand, left_operand, ABOVE_CONDITION),
            ComparisonOperator::IsLessOrEqual => {
                (right_operand, left_operand, ABOVE_EQUAL_CONDITION)
            }
            ComparisonOperator::IsGreater => (left_operand, right_operand, ABOVE_CONDITION),
            ComparisonOperator::IsGreaterOrEqual => {
                (left_operand, right_operand, ABOVE_EQUAL_CONDITION)
            }
            _ => return,
        };
        // A boolean is compared as one, not as a number.
        if self.is_boolean_operand(left_operand) || self.is_boolean_operand(right_operand) {
            return;
        }
        let other_label = self.code_assembler.create_label();
        self.emit_load_number(0, upper_operand, other_label);
        self.emit_load_number(1, lower_operand, other_label);
        let assembler = &mut self.code_assembler;
        assembler.emit_bytes(&[0x66, 0x0F, 0x2E, 0xC1]); // ucomisd xmm0, xmm1
        assembler.emit_jump_if(
            if jump_when {
                true_condition
            } else {
                true_condition ^ 1
            },
            target_label,
        );
        assembler.emit_jump(done_label);
        assembler.place_label(other_label);
    }

    /// Whether an operand is a slot that holds `true` or `false`, for
    /// certain.
    fn is_boolean_operand(&self, value_operand: ValueOperand) -> bool {
        matches!(value_operand, ValueOperand::SlotValue(_))
            && self.find_operand_fact(value_operand).is_boolean()
    }

    /// rax = 1 when the value at rdi counts as true, 0 when not; NAN stops
    /// the program, as in interpreter mode.
    fn emit_test_value(&mut self, block_index: usize, line_number: u32) {
        let stub_label = self.add_runtime_stub(block_index, line_number);
        let assembler = &mut self.code_assembler;
        let tested_label = assembler.create_label();
        let array_label = assembler.create_label();
        let other_label = assembler.create_label();
        // `true` and `false`, whose tags follow each other, and a whole
        // number, here: a routine that tells every type apart would take
        // a jump for each, which is hard to guess when the value is.
        const _: () = assert!(TRUE_TAG == FALSE_TAG + 1 && INTEGER_TAG == TRUE_TAG + 1);
        assembler.emit_bytes(&[0x0F, 0xB6, 0x47, CELL_TAG_OFFSET as u8]); // movzx eax, byte [rdi+8]
        assembler.emit_bytes(&[0x83, 0xE8, FALSE_TAG]); // sub eax, imm8
        assembler.emit_bytes(&[0x83, 0xF8, 1]); // cmp eax, 1
        assembler.emit_jump_if(BELOW_EQUAL_CONDITION, tested_label);
        assembler.emit_bytes(&[0x83, 0xF8, INTEGER_TAG - FALSE_TAG]); // cmp eax, imm8
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, array_label);
        assembler.emit_bytes(&[0x31, 0xC0]); // xor eax, eax
        assembler.emit_bytes(&[0x48, 0x83, 0x3F, 0x00]); // cmp qword [rdi], 0
        assembler.emit_bytes(&[0x0F, 0x95, 0xC0]); // setne al
        assembler.emit_jump(tested_label);
        // An array: true when it has an element.
        assembler.place_label(array_label);
        assembler.emit_bytes(&[0x83, 0xF8, ARRAY_TAG - FALSE_TAG]); // cmp eax, imm8
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, other_label);
        assembler.emit_bytes(&[0x48, 0x8B, 0x0F]); // mov rcx, [rdi]
        assembler.emit_bytes(&[0x31, 0xC0]); // xor eax, eax
        assembler.emit_bytes(&[0x83, 0x79, ELEMENT_COUNT_OFFSET as u8, 0x00]); // cmp dword [rcx+8], 0
        assembler.emit_bytes(&[0x0F, 0x95, 0xC0]); // setne al
        assembler.emit_jump(tested_label);
        assembler.place_label(other_label);
        self.emit_value_routine(NPHP_TEST_VALUE_ADDRESS, block_index);
        let assembler = &mut self.code_assembler;
        assembler.emit_compare_constant(RAX_REGISTER, 2);
        assembler.emit_jump_if(BELOW_CONDITION, tested_label);
        // The stub wants the message's length.
        assembler.emit_add_small(RAX_REGISTER, -2);
        assembler.emit_jump(stub_label);
        assembler.place_label(tested_label);
    }

    /// Stores `true` (rax = 1) or `false` (rax = 0) in a slot, letting go
    /// of a string it held.
    fn emit_store_boolean(&mut self, slot_index: u32) {
        // FALSE_TAG + 1 is TRUE_TAG.
        self.code_assembler
            .emit_add_small(RAX_REGISTER, FALSE_TAG as i8);
        self.emit_release_check(slot_index, RAX_REGISTER);
        self.code_assembler
            .emit_store_memory(find_tag_field(self.slot_base, slot_index), RAX_REGISTER);
    }

    /// Lets go of the string a slot holds, out of the way
    /// ([`StubKind::ReleaseString`]), keeping `kept_register`; the store
    /// that follows runs after it.
    fn emit_release_check(&mut self, slot_index: u32, kept_register: RegisterCode) {
        self.emit_pair_release(slot_index, (kept_register, kept_register));
    }

    /// Whether a slot's cell holds no string before it is written.
    fn holds_no_text(&self, slot_index: u32) -> bool {
        self.is_text_free(slot_index)
            || (self.slot_base == FRAME_OFFSET_FLAG
                && self.fresh_slot_items.get(slot_index as usize) == Some(&true))
    }

    /// [`Self::emit_release_check`], keeping two registers.
    fn emit_pair_release(&mut self, slot_index: u32, kept_registers: (RegisterCode, RegisterCode)) {
        if !self.holds_no_text(slot_index) {
            self.emit_held_release(slot_index, kept_registers);
        }
    }

    /// [`Self::emit_pair_release`] of a slot that may have been written: also
    /// one a call writes only once, which had nothing before that alone.
    fn emit_held_release(&mut self, slot_index: u32, kept_registers: (RegisterCode, RegisterCode)) {
        let store_label = self.code_assembler.create_label();
        let is_single = !self.is_repeated();
        let release_label = self.add_error_stub(StubKind::ReleaseString {
            cell_field: find_cell_field(self.slot_base, slot_index),
            kept_registers,
            return_label: store_label,
            is_single,
            is_array: false,
        });
        let assembler = &mut self.code_assembler;
        assembler.emit_compare_byte(find_tag_field(self.slot_base, slot_index), TEXT_TAG);
        assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, release_label);
        assembler.place_label(store_label);
    }

    /// `echo`: a whole number is written here; any other value's text
    /// comes from the runtime.
    fn emit_echo(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        echo_operand: ValueOperand,
        (read_line, echo_line): (u32, u32),
    ) {
        let echo_label = self.find_label(self.runtime_labels.echo_number);
        if let ValueOperand::ConstantValue(integer_value) = echo_operand {
            self.code_assembler
                .emit_load_constant(RDI_REGISTER, integer_value);
            self.code_assembler.emit_call(echo_label);
            return;
        }
        let general_label = self.code_assembler.create_label();
        let done_label = self.code_assembler.create_label();
        if let ValueOperand::SlotValue(slot_index) = echo_operand {
            self.emit_value_check(slot_index, block_index, read_line);
            self.emit_integer_check(echo_operand, general_label);
            self.code_assembler
                .emit_load_memory(RDI_REGISTER, find_cell_field(self.slot_base, slot_index));
            self.code_assembler.emit_call(echo_label);
            self.code_assembler.emit_jump(done_label);
        }
        self.code_assembler.place_label(general_label);
        self.emit_operand_address(bytecode_program, RDI_REGISTER, echo_operand, block_index, 0);
        let stub_label = self.add_runtime_stub(block_index, echo_line);
        let write_label = self.find_label(self.runtime_labels.write_output);
        let assembler = &mut self.code_assembler;
        let printable_label = assembler.create_label();
        self.emit_value_routine(NPHP_VIEW_TEXT_ADDRESS, block_index);
        let assembler = &mut self.code_assembler;
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, printable_label);
        assembler.emit_register_operation(MOV_OPCODE, RAX_REGISTER, RDX_REGISTER);
        assembler.emit_jump(stub_label);
        assembler.place_label(printable_label);
        assembler.emit_register_operation(MOV_OPCODE, RSI_REGISTER, RAX_REGISTER);
        assembler.emit_call(write_label);
        assembler.place_label(done_label);
    }

    /// `target = source`. A value that is not a string is copied here;
    /// a string goes through the runtime, which counts its uses.
    fn emit_copy(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        target_slot: u32,
        source_operand: ValueOperand,
        read_line: u32,
    ) {
        match source_operand {
            ValueOperand::ConstantValue(integer_value) => {
                self.code_assembler
                    .emit_load_constant(RAX_REGISTER, integer_value);
                self.emit_store_slot(target_slot, RAX_REGISTER);
            }
            ValueOperand::SlotValue(source_slot) => {
                self.emit_value_check(source_slot, block_index, read_line);
                let source_fact = self.find_operand_fact(source_operand);
                if source_fact.is_whole() || source_fact.is_float() {
                    self.code_assembler.emit_load_memory(
                        RAX_REGISTER,
                        find_cell_field(self.slot_base, source_slot),
                    );
                    let value_tag = if source_fact.is_whole() {
                        INTEGER_TAG
                    } else {
                        FLOAT_TAG
                    };
                    self.emit_store_tagged(target_slot, RAX_REGISTER, value_tag);
                    return;
                }
                let has_text_source = source_fact.type_set.may_be(SlotKinds::COUNTED_VALUE);
                let has_text_target = !self.holds_no_text(target_slot);
                let general_label = self.code_assembler.create_label();
                let done_label = self.code_assembler.create_label();
                let assembler = &mut self.code_assembler;
                for (value_slot, has_text) in [
                    (source_slot, has_text_source),
                    (target_slot, has_text_target),
                ] {
                    if has_text {
                        assembler.emit_compare_byte(
                            find_tag_field(self.slot_base, value_slot),
                            TEXT_TAG,
                        );
                        // A string or an array.
                        assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, general_label);
                    }
                }
                assembler
                    .emit_load_memory(RAX_REGISTER, find_cell_field(self.slot_base, source_slot));
                assembler
                    .emit_load_memory(RCX_REGISTER, find_tag_field(self.slot_base, source_slot));
                assembler
                    .emit_store_memory(find_cell_field(self.slot_base, target_slot), RAX_REGISTER);
                assembler
                    .emit_store_memory(find_tag_field(self.slot_base, target_slot), RCX_REGISTER);
                if !has_text_source && !has_text_target {
                    assembler.place_label(general_label);
                    assembler.place_label(done_label);
                    return;
                }
                assembler.emit_jump(done_label);
                assembler.place_label(general_label);
                self.emit_runtime_copy(bytecode_program, block_index, target_slot, source_operand);
                self.code_assembler.place_label(done_label);
            }
            ValueOperand::ConstantItem(_) => {
                if let Some((value_tag, cell_payload)) =
                    Self::find_plain_constant(bytecode_program, source_operand)
                {
                    self.code_assembler
                        .emit_load_constant(RAX_REGISTER, cell_payload as i64);
                    self.emit_release_check(target_slot, RAX_REGISTER);
                    let assembler = &mut self.code_assembler;
                    assembler.emit_store_memory(
                        find_cell_field(self.slot_base, target_slot),
                        RAX_REGISTER,
                    );
                    assembler
                        .emit_store_tag(find_tag_field(self.slot_base, target_slot), value_tag);
                    return;
                }
                // `$list = []` and `$list = [1, 2]`: a list of the
                // variable's own keeps its room.
                let done_label = self.code_assembler.create_label();
                if let ValueOperand::ConstantItem(constant_index) = source_operand
                    && let Some(script_constant @ ScriptConstant::ArrayItems(array_value)) =
                        bytecode_program.constant_items.get(constant_index as usize)
                    && array_value.find_view().is_plain_list()
                    && array_value.find_view().count_places() <= MOST_REFILLED_VALUES as usize
                    && !self.is_text_free(target_slot)
                {
                    let written_cell = self.find_constant_cell(script_constant);
                    self.emit_list_refill(
                        target_slot,
                        Some((array_value, written_cell)),
                        done_label,
                    );
                }
                // A string or an array the program never frees.
                self.emit_operand_address(
                    bytecode_program,
                    RCX_REGISTER,
                    source_operand,
                    block_index,
                    0,
                );
                let assembler = &mut self.code_assembler;
                assembler.emit_base_operation(&[0x48, 0x8B], RAX_REGISTER, RCX_REGISTER, 0);
                assembler.emit_base_operation(
                    &[0x48, 0x8B],
                    RCX_REGISTER,
                    RCX_REGISTER,
                    CELL_TAG_OFFSET as u8,
                );
                self.emit_pair_release(target_slot, (RAX_REGISTER, RCX_REGISTER));
                self.emit_array_refill(bytecode_program, block_index, source_operand);
                let assembler = &mut self.code_assembler;
                assembler
                    .emit_store_memory(find_cell_field(self.slot_base, target_slot), RAX_REGISTER);
                assembler
                    .emit_store_memory(find_tag_field(self.slot_base, target_slot), RCX_REGISTER);
                assembler.place_label(done_label);
            }
        }
    }

    /// The address in rcx of the variable an array with keys, made in
    /// `target_slot`, goes to, when its elements are added with no message
    /// and none is read from that variable ([`find_remade_array`]): the new
    /// array may then take the block of the one there. 0 otherwise.
    fn emit_remade_address(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        target_slot: u32,
        has_keys: bool,
    ) {
        self.code_assembler.emit_load_constant(RCX_REGISTER, 0);
        let Some(start_index) = self.instruction_index.filter(|_| has_keys) else {
            return;
        };
        let instruction_items = &bytecode_program.block_items[block_index].instruction_items;
        let Some((kept_slot, add_count)) =
            find_remade_array(&instruction_items[start_index + 1..], target_slot)
        else {
            return;
        };
        // A jump into the steps would find the variable with no value.
        let add_range = start_index + 1..start_index + 1 + add_count;
        if !(add_range.start..=add_range.end)
            .all(|inner_index| self.unjumped_items.get(inner_index) == Some(&true))
        {
            return;
        }
        let none_label = self.code_assembler.create_label();
        for add_step in &instruction_items[add_range] {
            let CodeInstruction::AddElement {
                source_operand,
                key_operand,
                ..
            } = *add_step
            else {
                return;
            };
            if let ValueOperand::SlotValue(source_slot) = source_operand {
                let source_tag = find_tag_field(self.slot_base, source_slot);
                self.code_assembler.emit_compare_byte(source_tag, UNSET_TAG);
                self.code_assembler
                    .emit_jump_if(EQUAL_CONDITION, none_label);
            }
            if let Some(ValueOperand::SlotValue(key_slot)) = key_operand {
                let key_tag = find_tag_field(self.slot_base, key_slot);
                let plain_label = self.code_assembler.create_label();
                let assembler = &mut self.code_assembler;
                assembler.emit_compare_byte(key_tag, INTEGER_TAG);
                assembler.emit_jump_if(EQUAL_CONDITION, plain_label);
                assembler.emit_compare_byte(key_tag, TEXT_TAG);
                assembler.emit_jump_if(NOT_EQUAL_CONDITION, none_label);
                assembler.place_label(plain_label);
            }
        }
        self.code_assembler
            .emit_load_effective(RCX_REGISTER, find_cell_field(self.slot_base, kept_slot));
        self.code_assembler.place_label(none_label);
    }

    /// Before the copy of an array written in the script (rax its block,
    /// rcx its type) is stored, when a variable keeps the array and its
    /// values that are worked out follow ([`find_array_refill`]): takes
    /// the array the variable holds in the place of the copy when it is
    /// the one an earlier turn made of the same array and nothing else
    /// uses it (`nphp_refill_array`). The values are then written where
    /// they are, and no array is made or freed. The variable has no value
    /// until the array is moved back to it; nothing reads it before.
    fn emit_array_refill(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        source_operand: ValueOperand,
    ) {
        let Some(copy_index) = self.instruction_index else {
            return;
        };
        let instruction_items = &bytecode_program.block_items[block_index].instruction_items;
        let Some(array_refill) = find_array_refill(instruction_items, copy_index) else {
            return;
        };
        // A jump into the steps would find the variable with no value.
        let move_index = copy_index + 1 + array_refill.fill_count;
        if !(copy_index + 1..=move_index)
            .all(|inner_index| self.unjumped_items.get(inner_index) == Some(&true))
        {
            return;
        }
        let kept_cell = find_cell_field(self.slot_base, array_refill.kept_slot);
        let kept_tag = find_tag_field(self.slot_base, array_refill.kept_slot);
        let store_label = self.code_assembler.create_label();
        let taken_label = self.code_assembler.create_label();
        // An array of a few places is looked at here.
        let written_shape = match source_operand {
            ValueOperand::ConstantItem(constant_index) => {
                match bytecode_program.constant_items.get(constant_index as usize) {
                    Some(ScriptConstant::ArrayItems(array_value)) => {
                        let array_view = array_value.find_view();
                        let place_count = array_view.count_elements() as u32;
                        (place_count <= MOST_LOOKED_PLACES && array_view.is_filled_whole())
                            .then_some((
                                place_count,
                                array_view.is_list().then(|| array_view.find_key_marks()),
                            ))
                    }
                    _ => None,
                }
            }
            _ => None,
        };
        // The places a string made for them is moved to: the string
        // such a place holds changes places with it there.
        let swapped_places = instruction_items[copy_index + 1..=move_index].iter().fold(
            0u64,
            |swapped_places, fill_step| match *fill_step {
                CodeInstruction::SetPlace {
                    source_operand: ValueOperand::SlotValue(_),
                    place_index,
                    is_moved: true,
                    ..
                } if place_index < 64 => swapped_places | 1 << place_index,
                _ => swapped_places,
            },
        );
        let call_label = self.code_assembler.create_label();
        let assembler = &mut self.code_assembler;
        assembler.emit_compare_byte(kept_tag, ARRAY_TAG);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, store_label);
        if let Some(written_shape) = written_shape {
            self.code_assembler
                .emit_load_memory(RDX_REGISTER, kept_cell);
            self.emit_refill_look(
                written_shape,
                (array_refill.filled_places, swapped_places),
                call_label,
            );
            let assembler = &mut self.code_assembler;
            assembler.emit_register_operation(MOV_OPCODE, RAX_REGISTER, RDX_REGISTER);
            assembler.emit_load_constant(RCX_REGISTER, i64::from(ARRAY_TAG));
            assembler.emit_store_tag(kept_tag, UNSET_TAG);
            assembler.begin_cold_code();
        }
        let assembler = &mut self.code_assembler;
        assembler.place_label(call_label);
        // The copy's block and type, kept over the call.
        assembler.emit_bytes(&[0x50, 0x51]); // push rax; push rcx
        assembler.emit_load_effective(RDI_REGISTER, kept_cell);
        assembler.emit_register_operation(MOV_OPCODE, RSI_REGISTER, RAX_REGISTER);
        assembler.emit_load_constant(RDX_REGISTER, array_refill.filled_places as i64);
        assembler.emit_call_address(NPHP_REFILL_ARRAY_ADDRESS);
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, taken_label);
        assembler.emit_bytes(&[0x59, 0x58]); // pop rcx; pop rax
        assembler.emit_jump(store_label);
        assembler.place_label(taken_label);
        // rax is the variable's array: its type with it, and the
        // variable left with no value.
        assembler.emit_bytes(&[0x59, 0x59]); // pop rcx; pop rcx
        assembler.emit_load_memory(RCX_REGISTER, kept_tag);
        assembler.emit_store_tag(kept_tag, UNSET_TAG);
        if written_shape.is_some() {
            // Back from the cold code, to the store.
            assembler.emit_jump(store_label);
            assembler.end_cold_code();
        }
        assembler.place_label(store_label);
    }

    /// `(int)` and the other casts. `(int)` of a whole number or of a float
    /// in their range is worked out here, as `(float)` and `(bool)` of a
    /// whole number are; the runtime does the rest.
    fn emit_cast(
        &mut self,
        bytecode_program: &BytecodeProgram,
        (block_index, instruction_line): (usize, u32),
        (cast_kind, target_slot, source_operand): (CastKind, u32, ValueOperand),
        read_line: u32,
    ) {
        let done_label = self.code_assembler.create_label();
        if let (CastKind::IntegerNumber, ValueOperand::SlotValue(source_slot)) =
            (cast_kind, source_operand)
        {
            self.emit_value_check(source_slot, block_index, read_line);
            let general_label = self.code_assembler.create_label();
            let float_label = self.code_assembler.create_label();
            let store_label = self.code_assembler.create_label();
            let source_field = find_cell_field(self.slot_base, source_slot);
            let tag_field = find_tag_field(self.slot_base, source_slot);
            let assembler = &mut self.code_assembler;
            // Which of `true` and `false` it is takes no jump.
            const _: () = assert!(TRUE_TAG == FALSE_TAG + 1);
            assembler.emit_load_byte(RAX_REGISTER, tag_field);
            assembler.emit_add_small(RAX_REGISTER, -(FALSE_TAG as i8));
            assembler.emit_compare_constant(RAX_REGISTER, 1);
            assembler.emit_jump_if(BELOW_EQUAL_CONDITION, store_label);
            assembler.emit_compare_byte(tag_field, FLOAT_TAG);
            assembler.emit_jump_if(EQUAL_CONDITION, float_label);
            assembler.emit_compare_byte(tag_field, INTEGER_TAG);
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
            assembler.emit_load_memory(RAX_REGISTER, source_field);
            assembler.emit_jump(store_label);
            assembler.place_label(float_label);
            assembler.emit_load_float(0, source_field);
            // cvttsd2si rax, xmm0: i64::MIN for what doesn't fit, which
            // `cmp rax, 1` alone makes overflow.
            assembler.emit_bytes(&[0xF2, 0x48, 0x0F, 0x2C, 0xC0]);
            assembler.emit_compare_constant(RAX_REGISTER, 1);
            assembler.emit_jump_if(OVERFLOW_CONDITION, general_label);
            assembler.place_label(store_label);
            self.emit_store_slot(target_slot, RAX_REGISTER);
            self.code_assembler.emit_jump(done_label);
            self.code_assembler.place_label(general_label);
        }
        // `(float)` and `(bool)` of a whole number.
        if let (
            CastKind::FloatNumber | CastKind::BooleanValue,
            ValueOperand::SlotValue(source_slot),
        ) = (cast_kind, source_operand)
        {
            self.emit_value_check(source_slot, block_index, read_line);
            let general_label = self.code_assembler.create_label();
            self.emit_integer_check(source_operand, general_label);
            let source_field = find_cell_field(self.slot_base, source_slot);
            let assembler = &mut self.code_assembler;
            if cast_kind == CastKind::FloatNumber {
                assembler.emit_float_from_memory(0, source_field);
                assembler.emit_float_bits(RAX_REGISTER);
                self.emit_store_tagged(target_slot, RAX_REGISTER, FLOAT_TAG);
            } else {
                assembler.emit_compare_memory_constant(source_field, 0);
                assembler.emit_set_if(NOT_EQUAL_CONDITION);
                self.emit_store_boolean(target_slot);
            }
            self.code_assembler.emit_jump(done_label);
            self.code_assembler.place_label(general_label);
        }
        if let (CastKind::TypeNumber, ValueOperand::SlotValue(source_slot)) =
            (cast_kind, source_operand)
        {
            self.emit_value_check(source_slot, block_index, read_line);
            self.code_assembler
                .emit_load_byte(RAX_REGISTER, find_tag_field(self.slot_base, source_slot));
            self.emit_store_slot(target_slot, RAX_REGISTER);
            return;
        }
        if let ValueOperand::SlotValue(source_slot) = source_operand
            && cast_kind.is_type_test()
        {
            self.emit_value_check(source_slot, block_index, read_line);
            let source_field = find_tag_field(self.slot_base, source_slot);
            if cast_kind == CastKind::NumericTest {
                // Only a string has to be read.
                let general_label = self.code_assembler.create_label();
                let assembler = &mut self.code_assembler;
                assembler.emit_load_byte(RCX_REGISTER, source_field);
                assembler.emit_bytes(&[0x83, 0xF9, TEXT_TAG]); // cmp ecx, imm8
                assembler.emit_jump_if(EQUAL_CONDITION, general_label);
                assembler.emit_bytes(&[0x83, 0xE9, INTEGER_TAG]); // sub ecx, imm8
                assembler.emit_bytes(&[0x83, 0xF9, FLOAT_TAG - INTEGER_TAG]); // cmp ecx, imm8
                assembler.emit_set_if(BELOW_EQUAL_CONDITION);
                self.emit_store_boolean(target_slot);
                self.code_assembler.emit_jump(done_label);
                self.code_assembler.place_label(general_label);
            }
            if let Some((first_tag, last_tag)) = find_tested_tags(cast_kind) {
                let assembler = &mut self.code_assembler;
                if first_tag == last_tag {
                    assembler.emit_compare_byte(source_field, first_tag);
                    assembler.emit_set_if(EQUAL_CONDITION);
                } else {
                    assembler.emit_load_byte(RCX_REGISTER, source_field);
                    assembler.emit_bytes(&[0x83, 0xE9, first_tag]); // sub ecx, imm8
                    assembler.emit_bytes(&[0x83, 0xF9, last_tag - first_tag]); // cmp ecx, imm8
                    assembler.emit_set_if(BELOW_EQUAL_CONDITION);
                }
                self.emit_store_boolean(target_slot);
                return;
            }
        }
        // `(array)` of a whole number, a float or a boolean where the
        // target holds a list of one such value that nothing else uses,
        // as a loop that casts on each turn leaves it: that list is
        // written again, with no block freed and none made.
        if let (CastKind::ArrayItems, ValueOperand::SlotValue(source_slot)) =
            (cast_kind, source_operand)
            && source_slot != target_slot
        {
            self.emit_value_check(source_slot, block_index, read_line);
            let general_label = self.code_assembler.create_label();
            let source_field = find_cell_field(self.slot_base, source_slot);
            let source_tag = find_tag_field(self.slot_base, source_slot);
            let target_field = find_cell_field(self.slot_base, target_slot);
            let assembler = &mut self.code_assembler;
            const _: () = assert!(FALSE_TAG + 3 == FLOAT_TAG && LIST_FORM == 0);
            assembler.emit_load_byte(RCX_REGISTER, source_tag);
            assembler.emit_bytes(&[0x8D, 0x51, 0u8.wrapping_sub(FALSE_TAG)]); // lea edx, [rcx - FALSE_TAG]
            assembler.emit_bytes(&[0x83, 0xFA, FLOAT_TAG - FALSE_TAG]); // cmp edx, imm8
            assembler.emit_jump_if(ABOVE_CONDITION, general_label);
            assembler.emit_compare_byte(target_field + CELL_TAG_OFFSET, ARRAY_TAG);
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
            assembler.emit_load_memory(RAX_REGISTER, target_field);
            // One user, an array (not an object's block), a list.
            let header_start = 1 | u32::from(ARRAY_KIND) << 8;
            assembler.emit_bytes(&[0x8B, 0x10]); // mov edx, [rax]
            assembler.emit_bytes(&[0x48, 0x8B, 0x30]); // mov rsi, [rax]
            assembler.emit_bytes(&[0x83, 0xFA, 0x01]); // cmp edx, 1
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
            assembler.emit_bytes(&[0x48, 0xC1, 0xEE, 0x20]); // shr rsi, 32
            assembler.emit_bytes(&[0x66, 0x81, 0xFE]); // cmp si, imm16
            assembler.emit_bytes(&((header_start >> 8) as u16).to_le_bytes());
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
            // One element, in the first place, and the next key 1.
            assembler.emit_bytes(&[0x83, 0x78, ELEMENT_COUNT_OFFSET as u8, 0x01]); // cmp dword [rax+8], 1
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
            assembler.emit_bytes(&[0x48, 0x83, 0x78, NEXT_KEY_OFFSET as u8, 0x01]); // cmp qword [rax+0x18], 1
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
            // Its element holds no string and no array to let go of.
            assembler.emit_bytes(&[
                0x8B,
                0x50,
                (ARRAY_HEADER_SIZE as u32 + CELL_TAG_OFFSET) as u8,
            ]); // mov edx, [rax+0x28]
            assembler.emit_bytes(&[0x83, 0xEA, FALSE_TAG]); // sub edx, imm8
            assembler.emit_bytes(&[0x83, 0xFA, FLOAT_TAG - FALSE_TAG]); // cmp edx, imm8
            assembler.emit_jump_if(ABOVE_CONDITION, general_label);
            assembler.emit_load_memory(RDX_REGISTER, source_field);
            // A new array's own pointer is at its first element.
            assembler.emit_bytes(&[0xC7, 0x40, POINTER_PLACE_OFFSET as u8, 0, 0, 0, 0]); // mov dword [rax+20], 0
            assembler.emit_bytes(&[0x48, 0x89, 0x50, ARRAY_HEADER_SIZE as u8]); // mov [rax+0x20], rdx
            assembler.emit_bytes(&[
                0x48,
                0x89,
                0x48,
                (ARRAY_HEADER_SIZE as u32 + CELL_TAG_OFFSET) as u8,
            ]); // mov [rax+0x28], rcx
            assembler.emit_jump(done_label);
            assembler.place_label(general_label);
        }
        // A part of a join that is a whole number or a string: itself.
        if cast_kind == CastKind::JoinedPart
            && source_operand == ValueOperand::SlotValue(target_slot)
        {
            let tag_field = find_tag_field(self.slot_base, target_slot);
            let assembler = &mut self.code_assembler;
            assembler.emit_load_memory(RCX_REGISTER, tag_field);
            assembler.emit_bytes(&[0x80, 0xF9, INTEGER_TAG]); // cmp cl, imm8
            assembler.emit_jump_if(EQUAL_CONDITION, done_label);
            assembler.emit_bytes(&[0x80, 0xF9, TEXT_TAG]); // cmp cl, imm8
            assembler.emit_jump_if(EQUAL_CONDITION, done_label);
        } else if let (CastKind::JoinedPart, ValueOperand::SlotValue(source_slot)) =
            (cast_kind, source_operand)
        {
            self.emit_value_check(source_slot, block_index, read_line);
            let general_label = self.code_assembler.create_label();
            let store_label = self.code_assembler.create_label();
            let source_field = find_cell_field(self.slot_base, source_slot);
            let tag_field = find_tag_field(self.slot_base, source_slot);
            let assembler = &mut self.code_assembler;
            assembler.emit_load_memory(RCX_REGISTER, tag_field);
            assembler.emit_load_memory(RAX_REGISTER, source_field);
            assembler.emit_bytes(&[0x80, 0xF9, INTEGER_TAG]); // cmp cl, imm8
            assembler.emit_jump_if(EQUAL_CONDITION, store_label);
            assembler.emit_bytes(&[0x80, 0xF9, TEXT_TAG]); // cmp cl, imm8
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
            // One use more of the string, unless the program never frees it.
            const _: () = assert!(STATIC_COUNT == u64::MAX);
            assembler.emit_bytes(&[0x48, 0x83, 0x38, 0xFF]); // cmp qword [rax], -1
            assembler.emit_jump_if(EQUAL_CONDITION, store_label);
            assembler.emit_bytes(&[0x48, 0xFF, 0x00]); // inc qword [rax]
            assembler.place_label(store_label);
            self.emit_pair_release(target_slot, (RAX_REGISTER, RCX_REGISTER));
            let slot_base = self.slot_base;
            let assembler = &mut self.code_assembler;
            assembler.emit_store_memory(find_cell_field(slot_base, target_slot), RAX_REGISTER);
            assembler.emit_store_memory(find_tag_field(slot_base, target_slot), RCX_REGISTER);
            assembler.emit_jump(done_label);
            assembler.place_label(general_label);
        }
        self.emit_operand_address(
            bytecode_program,
            RSI_REGISTER,
            source_operand,
            block_index,
            read_line,
        );
        let assembler = &mut self.code_assembler;
        assembler.emit_load_effective(RDI_REGISTER, find_cell_field(self.slot_base, target_slot));
        assembler.emit_load_constant(RDX_REGISTER, cast_kind as i64);
        self.emit_stopping_routine(NPHP_CAST_VALUE_ADDRESS, block_index, instruction_line);
        self.code_assembler.place_label(done_label);
    }

    fn emit_runtime_copy(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        target_slot: u32,
        source_operand: ValueOperand,
    ) {
        self.emit_operand_address(
            bytecode_program,
            RSI_REGISTER,
            source_operand,
            block_index,
            0,
        );
        let assembler = &mut self.code_assembler;
        assembler.emit_load_effective(RDI_REGISTER, find_cell_field(self.slot_base, target_slot));
        assembler.emit_call_address(NPHP_COPY_VALUE_ADDRESS);
    }

    /// An arithmetic operation by the rules for any types, in the runtime.
    fn emit_general_arithmetic(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        (arithmetic_operator, target_slot, left_operand, right_operand): (
            ArithmeticOperator,
            u32,
            ValueOperand,
            ValueOperand,
        ),
        instruction_place: InstructionPlace,
    ) {
        let operand_lines = instruction_place.operand_lines;
        self.emit_operand_address(
            bytecode_program,
            RDX_REGISTER,
            left_operand,
            block_index,
            operand_lines[0],
        );
        self.emit_operand_address(
            bytecode_program,
            RCX_REGISTER,
            right_operand,
            block_index,
            operand_lines[1],
        );
        let assembler = &mut self.code_assembler;
        assembler.emit_load_constant(RDI_REGISTER, arithmetic_operator as i64);
        assembler.emit_load_effective(RSI_REGISTER, find_cell_field(self.slot_base, target_slot));
        self.emit_stopping_routine(
            NPHP_COMPUTE_ARITHMETIC_ADDRESS,
            block_index,
            instruction_place.instruction_line,
        );
    }

    /// `+`, `-`, `*` or `/` with the float xmm0 holds on one side, and a
    /// number on the other; any other type, and `/` by 0, go to
    /// `general_label`. `false`, with nothing written, when there is no such
    /// float. With a number written in the script the result is one too.
    fn emit_held_float(
        &mut self,
        bytecode_program: &BytecodeProgram,
        (arithmetic_operator, target_slot, left_operand, right_operand): (
            ArithmeticOperator,
            u32,
            ValueOperand,
            ValueOperand,
        ),
        general_label: CodeLabel,
    ) -> Option<bool> {
        let held_operand = self.find_held_float().map(ValueOperand::SlotValue)?;
        let operation_opcode = match arithmetic_operator {
            ArithmeticOperator::AddOperator => FLOAT_ADD_OPCODE,
            ArithmeticOperator::SubtractOperator => FLOAT_SUBTRACT_OPCODE,
            ArithmeticOperator::MultiplyOperator => FLOAT_MULTIPLY_OPCODE,
            ArithmeticOperator::DivideOperator => FLOAT_DIVIDE_OPCODE,
            _ => return None,
        };
        let is_held_right = right_operand == held_operand;
        let other_operand = match (left_operand == held_operand, is_held_right) {
            (true, false) => right_operand,
            (false, true) => left_operand,
            _ => return None,
        };
        let written_float = match other_operand {
            ValueOperand::ConstantValue(_) => None,
            ValueOperand::ConstantItem(constant_index) => {
                match bytecode_program
                    .constant_items
                    .get(constant_index as usize)
                    .map(view_constant)
                {
                    Some(crate::value_rules::ValueView::FloatNumber(float_value)) => {
                        Some(float_value)
                    }
                    _ => return None,
                }
            }
            ValueOperand::SlotValue(_) if self.is_boolean_operand(other_operand) => return None,
            ValueOperand::SlotValue(_) => None,
        };
        let other_fact = self.find_operand_fact(other_operand);
        let is_exact = match arithmetic_operator {
            ArithmeticOperator::DivideOperator => {
                !is_held_right
                    && written_float
                        .or(other_fact.find_written_float())
                        .is_some_and(|divisor_float| {
                            divisor_float != 0.0 && !divisor_float.is_nan()
                        })
            }
            _ => written_float.is_some() || other_fact.is_number(),
        };
        self.take_held_float(match held_operand {
            ValueOperand::SlotValue(held_slot) => held_slot,
            _ => unreachable!("a slot"),
        });
        if is_held_right {
            self.code_assembler.emit_copy_float();
        }
        let other_register = u8::from(!is_held_right);
        let (operation_opcode, written_float) = if is_held_right {
            (operation_opcode, written_float)
        } else {
            self.choose_float_operation(operation_opcode, other_operand, written_float)
        };
        match written_float {
            Some(float_value) => {
                let assembler = &mut self.code_assembler;
                assembler.emit_load_constant(RAX_REGISTER, float_value.to_bits() as i64);
                assembler.emit_float_from_bits(other_register, RAX_REGISTER);
            }
            None => self.emit_load_number(other_register, other_operand, general_label),
        }
        if is_exact {
            self.code_assembler.emit_float_operation(operation_opcode);
            self.emit_store_float(bytecode_program, target_slot);
            return Some(true);
        }
        let assembler = &mut self.code_assembler;
        if arithmetic_operator == ArithmeticOperator::DivideOperator {
            assembler.emit_compare_float_zero();
            assembler.emit_jump_if(EQUAL_CONDITION, general_label);
        }
        assembler.emit_float_operation(operation_opcode);
        assembler.emit_float_bits(RAX_REGISTER);
        self.emit_store_tagged(target_slot, RAX_REGISTER, FLOAT_TAG);
        // Only `/` by 0 or by NAN goes the general way then: an error, or
        // a float that xmm0 doesn't hold.
        if !matches!(other_operand, ValueOperand::SlotValue(_))
            && arithmetic_operator != ArithmeticOperator::DivideOperator
        {
            self.hold_float(target_slot);
        }
        Some(false)
    }

    /// `target = left <operator> right`: `+`, `-` and `*` on two whole
    /// numbers that give one are worked out here; everything else (other
    /// types, a float to come, `/` and `%`) in the runtime.
    fn emit_arithmetic(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        (arithmetic_operator, target_slot, left_operand, right_operand): (
            ArithmeticOperator,
            u32,
            ValueOperand,
            ValueOperand,
        ),
        instruction_place: InstructionPlace,
    ) {
        // Values of unknown kinds, in code that runs once: the routine for
        // every kind alone takes less code.
        if self.reads_shared
            && !self.is_repeated()
            && [left_operand, right_operand]
                .into_iter()
                .any(|value_operand| !self.find_operand_fact(value_operand).is_number())
        {
            self.emit_general_arithmetic(
                bytecode_program,
                block_index,
                (
                    arithmetic_operator,
                    target_slot,
                    left_operand,
                    right_operand,
                ),
                instruction_place,
            );
            return;
        }
        let general_label = self.code_assembler.create_label();
        if self
            .instruction_index
            .is_some_and(|division_index| self.slot_types.is_float_division(division_index))
        {
            self.emit_float_pair(
                arithmetic_operator,
                (left_operand, None),
                (right_operand, None),
            );
            self.code_assembler.place_label(general_label);
            self.emit_store_float(bytecode_program, target_slot);
            return;
        }
        if let Some(is_exact) = self.emit_held_float(
            bytecode_program,
            (
                arithmetic_operator,
                target_slot,
                left_operand,
                right_operand,
            ),
            general_label,
        ) {
            if is_exact {
                self.code_assembler.place_label(general_label);
                return;
            }
            self.code_assembler.begin_cold_code();
            self.code_assembler.place_label(general_label);
            let next_label = self.code_assembler.create_label();
            self.emit_general_arithmetic(
                bytecode_program,
                block_index,
                (
                    arithmetic_operator,
                    target_slot,
                    left_operand,
                    right_operand,
                ),
                instruction_place,
            );
            self.code_assembler.emit_jump(next_label);
            self.code_assembler.end_cold_code();
            self.code_assembler.place_label(next_label);
            return;
        }
        // `+` or `-` of whole numbers whose result the next instruction takes
        // from rax: every other way goes to that instruction's ordinary
        // form, which reads the slot.
        let held_result = (matches!(
            arithmetic_operator,
            ArithmeticOperator::AddOperator
                | ArithmeticOperator::SubtractOperator
                | ArithmeticOperator::MultiplyOperator
        ) && !matches!(left_operand, ValueOperand::ConstantItem(_))
            && !matches!(right_operand, ValueOperand::ConstantItem(_)))
        .then(|| self.plan_held_value(bytecode_program, block_index, target_slot, None))
        .flatten();
        let holds_result = held_result.is_some();
        let done_label = if holds_result {
            self.next_label
        } else {
            self.code_assembler.create_label()
        };
        // A constant written in the script that PHP takes as a number with
        // no message (a float, `true`, `false`, `null`, a string that is a
        // number) is that number here; another (a string that is not)
        // goes the general way, which also gives every message with the
        // constant as it is written.
        let find_number = |value_operand| match value_operand {
            ValueOperand::ConstantItem(constant_index) => {
                let script_constant = bytecode_program
                    .constant_items
                    .get(constant_index as usize)?;
                match read_plain_number(view_constant(script_constant))? {
                    NumberValue::IntegerNumber(integer_value) => {
                        Some((ValueOperand::ConstantValue(integer_value), None))
                    }
                    NumberValue::FloatNumber(float_value) => {
                        Some((value_operand, Some(float_value)))
                    }
                }
            }
            _ => Some((value_operand, None)),
        };
        // `~` takes no `true`, `false` or `null`, which count as numbers
        // for the others; `<=>` compares by the rules of their own type.
        let find_constant_view = |value_operand: ValueOperand| match value_operand {
            ValueOperand::ConstantItem(constant_index) => bytecode_program
                .constant_items
                .get(constant_index as usize)
                .map(view_constant),
            _ => None,
        };
        let has_other_constant = |value_operand: ValueOperand| {
            matches!(value_operand, ValueOperand::ConstantItem(_))
                && !matches!(
                    find_constant_view(value_operand),
                    Some(
                        crate::value_rules::ValueView::IntegerNumber(_)
                            | crate::value_rules::ValueView::FloatNumber(_)
                    )
                )
        };
        let is_refused = match arithmetic_operator {
            ArithmeticOperator::BitNotOperator => {
                matches!(left_operand, ValueOperand::ConstantItem(_))
            }
            ArithmeticOperator::OrderOperator => {
                has_other_constant(left_operand) || has_other_constant(right_operand)
            }
            // Two strings (`'9' | '4'`, in the copy of a body) are worked
            // on byte by byte, numbers or not.
            _ => find_constant_view(left_operand)
                .zip(find_constant_view(right_operand))
                .is_some_and(|(left_view, right_view)| {
                    is_text_operation(arithmetic_operator, left_view, right_view)
                }),
        };
        let number_pair = find_number(left_operand)
            .zip(find_number(right_operand))
            .filter(|_| !is_refused)
            // `false / -6` is the whole number 0, not the float -0.
            .filter(|&((fast_left, _), (fast_right, _))| {
                arithmetic_operator != ArithmeticOperator::DivideOperator
                    || !(self.is_boolean_operand(fast_left) || self.is_boolean_operand(fast_right))
            })
            // Where it runs once, the general way, which gives the same, is
            // a third of the code, unless both are numbers for certain.
            .filter(|&((fast_left, left_float), (fast_right, right_float))| {
                self.is_repeated()
                    || [(fast_left, left_float), (fast_right, right_float)]
                        .into_iter()
                        .all(|(fast_operand, float_value)| {
                            float_value.is_some()
                                || self.find_operand_fact(fast_operand).is_number()
                        })
            });
        let mut has_boolean_first = false;
        // Whether both sides are numbers, for certain, and the operation is
        // done here whatever they are.
        let mut is_exact = false;
        if let Some(((fast_left, left_float), (fast_right, right_float))) = number_pair {
            let float_label = self.code_assembler.create_label();
            let (left_fact, right_fact) = (
                self.find_operand_fact(fast_left),
                self.find_operand_fact(fast_right),
            );
            is_exact = (left_float.is_some() || left_fact.is_number())
                && (right_float.is_some() || right_fact.is_number())
                && match arithmetic_operator {
                    ArithmeticOperator::AddOperator
                    | ArithmeticOperator::SubtractOperator
                    | ArithmeticOperator::MultiplyOperator => true,
                    ArithmeticOperator::DivideOperator => {
                        right_float.or(right_fact.find_written_float()).is_some_and(
                            |divisor_float| divisor_float != 0.0 && !divisor_float.is_nan(),
                        ) && (left_float.is_some() || left_fact.is_float())
                    }
                    _ => false,
                };
            let has_integer_path = left_float.is_none()
                && right_float.is_none()
                && !left_fact.is_float()
                && !right_fact.is_float();
            if is_exact && !has_integer_path {
                self.emit_float_pair(
                    arithmetic_operator,
                    (fast_left, left_float),
                    (fast_right, right_float),
                );
                self.emit_store_float(bytecode_program, target_slot);
                self.code_assembler.place_label(float_label);
                self.code_assembler.place_label(general_label);
                if !holds_result {
                    self.code_assembler.place_label(done_label);
                }
                return;
            }
            // A side that only ever holds `true` or `false` (`$count + ($a <
            // $b)`): booleans are looked at before floats. Other values
            // look at floats first, which booleans then follow.
            let has_boolean_path = has_integer_path
                && matches!(
                    arithmetic_operator,
                    ArithmeticOperator::AddOperator
                        | ArithmeticOperator::SubtractOperator
                        | ArithmeticOperator::MultiplyOperator
                )
                && (self.is_boolean_operand(fast_left) || self.is_boolean_operand(fast_right));
            has_boolean_first = has_boolean_path;
            let boolean_label = if has_boolean_path {
                self.code_assembler.create_label()
            } else {
                float_label
            };
            // Where it runs once, floats and booleans go the general way,
            // which gives the same.
            let is_short = has_integer_path && !is_exact && !self.is_repeated();
            // One side that only ever holds `true` or `false`, a
            // temporary value, and another that may be a whole number
            // (`$total += isset($items[$key])`): the sum is worked out
            // here, with the 0 or 1 that side's type gives.
            let boolean_side = if has_boolean_path {
                match (
                    self.is_boolean_operand(fast_left),
                    self.is_boolean_operand(fast_right),
                ) {
                    (true, false) => Some(true),
                    (false, true) => Some(false),
                    _ => None,
                }
            } else {
                None
            };
            if let Some(is_left_boolean) = boolean_side {
                let whole_operand = if is_left_boolean {
                    fast_right
                } else {
                    fast_left
                };
                self.emit_integer_check(whole_operand, boolean_label);
                for (register_code, value_operand, is_boolean) in [
                    (RAX_REGISTER, fast_left, is_left_boolean),
                    (RCX_REGISTER, fast_right, !is_left_boolean),
                ] {
                    match value_operand {
                        ValueOperand::SlotValue(slot_index) if is_boolean => {
                            // FALSE_TAG + 1 is TRUE_TAG: 0 or 1.
                            let assembler = &mut self.code_assembler;
                            assembler.emit_load_byte(
                                register_code,
                                find_tag_field(self.slot_base, slot_index),
                            );
                            assembler.emit_add_small(register_code, -(FALSE_TAG as i8));
                        }
                        _ => self.emit_load_integer(register_code, value_operand),
                    }
                }
                let assembler = &mut self.code_assembler;
                match arithmetic_operator {
                    ArithmeticOperator::AddOperator => {
                        assembler.emit_register_operation(ADD_OPCODE, RAX_REGISTER, RCX_REGISTER);
                    }
                    ArithmeticOperator::SubtractOperator => {
                        assembler.emit_register_operation(SUB_OPCODE, RAX_REGISTER, RCX_REGISTER);
                    }
                    _ => assembler.emit_bytes(&[0x48, 0x0F, 0xAF, 0xC1]), // imul rax, rcx
                }
                assembler.emit_jump_if(OVERFLOW_CONDITION, float_label);
                self.whole_operand_slots = [
                    match whole_operand {
                        ValueOperand::SlotValue(slot_index) => Some(slot_index),
                        _ => None,
                    },
                    None,
                ];
                self.unstored_slot = held_result
                    .filter(|held_value| !held_value.is_stored)
                    .map(|held_value| held_value.slot_index);
                self.emit_store_slot(target_slot, RAX_REGISTER);
                self.unstored_slot = None;
                self.whole_operand_slots = [None; 2];
                // A result the next instruction takes from rax goes on
                // to it; the slower ways, to its ordinary form.
                if !holds_result {
                    self.code_assembler.emit_jump(done_label);
                }
                // Any other type on the other side, and floats: out of
                // the way.
                self.code_assembler.begin_cold_code();
                self.code_assembler.place_label(boolean_label);
                if !is_short {
                    self.emit_boolean_arithmetic(
                        arithmetic_operator,
                        (target_slot, fast_left, fast_right),
                        (float_label, done_label),
                    );
                }
            } else if has_integer_path {
                self.emit_integer_check(fast_left, boolean_label);
                self.emit_integer_check(fast_right, boolean_label);
                let integer_done_label = if holds_result {
                    self.code_assembler.create_label()
                } else {
                    done_label
                };
                // A sum, difference or product past 64 bits is a float, as
                // PHP's `fast_long_add_function` and its kin give it: the
                // float code below turns both whole numbers into floats.
                let overflow_label = match arithmetic_operator {
                    ArithmeticOperator::AddOperator
                    | ArithmeticOperator::SubtractOperator
                    | ArithmeticOperator::MultiplyOperator => float_label,
                    _ => general_label,
                };
                self.whole_operand_slots =
                    [fast_left, fast_right].map(|fast_operand| match fast_operand {
                        ValueOperand::SlotValue(slot_index) => Some(slot_index),
                        _ => None,
                    });
                // A result only the next instruction reads stays in rax.
                self.unstored_slot = held_result
                    .filter(|held_value| !held_value.is_stored)
                    .map(|held_value| held_value.slot_index);
                self.emit_integer_arithmetic(
                    arithmetic_operator,
                    (target_slot, fast_left, fast_right),
                    (overflow_label, integer_done_label),
                );
                self.unstored_slot = None;
                self.whole_operand_slots = [None; 2];
                if holds_result {
                    self.code_assembler.place_label(integer_done_label);
                }
                // Floats, and any other type: out of the way of whole
                // numbers.
                self.code_assembler.begin_cold_code();
                if has_boolean_path {
                    self.code_assembler.place_label(boolean_label);
                    if !is_short {
                        self.emit_boolean_arithmetic(
                            arithmetic_operator,
                            (target_slot, fast_left, fast_right),
                            (float_label, done_label),
                        );
                    }
                }
            }
            self.code_assembler.place_label(float_label);
            // No way leads here when the slot only ever holds whole
            // numbers: a sum of two numbers always fits then.
            let is_always_whole = self.fixed_tag_items.get(target_slot as usize)
                == Some(&Some(INTEGER_TAG))
                && has_integer_path
                && is_exact;
            if !is_always_whole && !is_short {
                self.emit_float_arithmetic(
                    arithmetic_operator,
                    (target_slot, fast_left, fast_right),
                    (left_float, right_float),
                    general_label,
                );
            }
            if !is_short {
                self.code_assembler.emit_jump(done_label);
            }
            if !has_integer_path {
                // Any other type: out of the way.
                self.code_assembler.begin_cold_code();
            }
        }
        let has_fast_path = number_pair.is_some();
        self.code_assembler.place_label(general_label);
        if is_exact {
            // Every way was written above.
        } else if let Some(((fast_left, None), (fast_right, None))) = number_pair
            && matches!(
                arithmetic_operator,
                ArithmeticOperator::AddOperator
                    | ArithmeticOperator::SubtractOperator
                    | ArithmeticOperator::MultiplyOperator
            )
            && !has_boolean_first
            && self.is_repeated()
        {
            let runtime_label = self.code_assembler.create_label();
            self.emit_boolean_arithmetic(
                arithmetic_operator,
                (target_slot, fast_left, fast_right),
                (runtime_label, done_label),
            );
            self.code_assembler.place_label(runtime_label);
        }
        if !is_exact {
            self.emit_general_arithmetic(
                bytecode_program,
                block_index,
                (
                    arithmetic_operator,
                    target_slot,
                    left_operand,
                    right_operand,
                ),
                instruction_place,
            );
        }
        let assembler = &mut self.code_assembler;
        if has_fast_path {
            if !is_exact {
                assembler.emit_jump(done_label);
            }
            assembler.end_cold_code();
        }
        if holds_result && has_fast_path {
            self.held_value = held_result;
        } else {
            self.code_assembler.place_label(done_label);
        }
    }

    /// Whether the instruction being written may run many times
    /// (`repeated_items`).
    fn is_repeated(&self) -> bool {
        self.instruction_index
            .and_then(|instruction_index| self.repeated_items.get(instruction_index))
            .is_none_or(|&is_repeated| is_repeated)
    }

    /// The value the instruction being written leaves in rax (and its
    /// tag word in `tag_register`, unless it is a whole number) for the
    /// next one, past the keys of its own path, when that one has a form
    /// that takes it from there. A temporary value nothing else reads is
    /// not stored in its slot.
    pub(super) fn plan_held_value(
        &self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        target_slot: u32,
        tag_register: Option<RegisterCode>,
    ) -> Option<HeldValue> {
        if !self.allows_held {
            return None;
        }
        let instruction_items = &bytecode_program.block_items[block_index].instruction_items;
        let mut next_index = self.instruction_index? + 1;
        while matches!(
            instruction_items.get(next_index),
            Some(CodeInstruction::PathKey { .. })
        ) {
            if self.unjumped_items.get(next_index) != Some(&true) {
                return None;
            }
            next_index += 1;
        }
        let next_instruction = *instruction_items.get(next_index)?;
        let held_value = HeldValue {
            slot_index: target_slot,
            tag_register,
            is_stored: true,
            is_element: false,
        };
        if !self.has_held_form(next_instruction, held_value, next_index) {
            return None;
        }
        let is_read_once = target_slot >= self.frame_variable_count
            && self.read_count_items.get(target_slot as usize) == Some(&1)
            && find_written_slot(next_instruction) != Some(target_slot)
            && !self
                .whole_range_items
                .iter()
                .any(|&(start_index, end_index)| (start_index..=end_index).contains(&next_index));
        Some(HeldValue {
            is_stored: !is_read_once,
            ..held_value
        })
    }

    /// The element the instruction being written just stored a value in,
    /// whose address it leaves in rdx, when the next instruction, past
    /// the keys of its path, reads that very element (`$list[$key] =
    /// $value;` then `$list[$key]`): the same variable and the same
    /// keys, each a constant or a slot, which nothing changed in
    /// between. The read then looks for nothing.
    pub(super) fn plan_held_element(
        &mut self,
        bytecode_program: &BytecodeProgram,
        container_slot: u32,
        key_items: &[Option<ValueOperand>],
    ) -> Option<HeldValue> {
        if !self.allows_held {
            return None;
        }
        let instruction_items = &bytecode_program.block_items[self.current_block].instruction_items;
        let mut next_index = self.instruction_index? + 1;
        while matches!(
            instruction_items.get(next_index),
            Some(CodeInstruction::PathKey { .. })
        ) {
            if self.unjumped_items.get(next_index) != Some(&true) {
                return None;
            }
            next_index += 1;
        }
        if self.unjumped_items.get(next_index) != Some(&true) {
            return None;
        }
        let read_keys: Vec<Option<ValueOperand>> = match *instruction_items.get(next_index)? {
            CodeInstruction::ReadOffset {
                container_operand,
                key_operand,
                ..
            } if container_operand == ValueOperand::SlotValue(container_slot) => {
                vec![Some(key_operand)]
            }
            CodeInstruction::ReadPath {
                container_operand,
                key_count,
                ..
            } if container_operand == ValueOperand::SlotValue(container_slot) => instruction_items
                .get(next_index + 1..next_index + 1 + key_count as usize)?
                .iter()
                .map(|key_instruction| match key_instruction {
                    CodeInstruction::PathKey { key_operand } => *key_operand,
                    _ => None,
                })
                .collect(),
            _ => return None,
        };
        let is_same_path = read_keys.len() == key_items.len()
            && read_keys
                .iter()
                .zip(key_items)
                .all(|(read_key, written_key)| {
                    read_key.is_some()
                        && read_key == written_key
                        && *read_key != Some(ValueOperand::SlotValue(container_slot))
                });
        if !is_same_path {
            return None;
        }
        self.element_read_index = Some(next_index);
        Some(HeldValue {
            slot_index: container_slot,
            tag_register: None,
            is_stored: true,
            is_element: true,
        })
    }

    /// Whether `code_instruction`, at `instruction_index`, has a form that
    /// takes `held_value` from rax ([`Self::emit_held_form`]): the value
    /// passed to a function or returned, or one side of `+` or `-` with
    /// a whole number, when no jump leads there and nothing is looked at
    /// first.
    fn has_held_form(
        &self,
        code_instruction: CodeInstruction,
        held_value: HeldValue,
        instruction_index: usize,
    ) -> bool {
        if !self.allows_held || self.unjumped_items.get(instruction_index) != Some(&true) {
            return false;
        }
        // The read [`Self::plan_held_element`] found.
        if held_value.is_element {
            return self.element_read_index == Some(instruction_index)
                && matches!(
                    code_instruction,
                    CodeInstruction::ReadOffset { .. } | CodeInstruction::ReadPath { .. }
                );
        }
        let held_operand = ValueOperand::SlotValue(held_value.slot_index);
        let is_plain = |value_operand: ValueOperand| match value_operand {
            ValueOperand::ConstantValue(constant_value) => i32::try_from(constant_value).is_ok(),
            ValueOperand::SlotValue(slot_index) => {
                slot_index >= self.frame_variable_count
                    || self
                        .set_variable_map
                        .is_set_before(instruction_index, slot_index)
            }
            ValueOperand::ConstantItem(_) => false,
        };
        match code_instruction {
            CodeInstruction::PassArgument {
                function_index,
                argument_index,
                argument_operand,
                ..
            } => {
                argument_operand == held_operand
                    && held_value.tag_register.is_none()
                    && self.slot_base == FRAME_OFFSET_FLAG
                    && argument_index
                        < self.script_program.function_items[function_index as usize]
                            .function_body
                            .as_ref()
                            .map_or(0, |function_body| {
                                function_body.parameter_items.len() as u32
                            })
            }
            CodeInstruction::ReturnValue { return_operand } => {
                return_operand == held_operand && held_value.tag_register.is_none()
            }
            // What a function of an extension gives, `true` or `false`.
            CodeInstruction::JumpIfValue {
                condition_operand, ..
            } => {
                condition_operand == held_operand
                    && held_value.tag_register.is_some()
                    && self.is_boolean_operand(condition_operand)
            }
            // A part of a join, which is itself when it is a whole number
            // or a string.
            CodeInstruction::CastValue {
                cast_kind: CastKind::JoinedPart,
                target_slot,
                source_operand,
            } => {
                source_operand == held_operand
                    && held_value.tag_register.is_some()
                    && target_slot != held_value.slot_index
            }
            CodeInstruction::ArithmeticValue {
                arithmetic_operator:
                    ArithmeticOperator::AddOperator | ArithmeticOperator::SubtractOperator,
                left_operand,
                right_operand,
                ..
            } => {
                (left_operand == held_operand) != (right_operand == held_operand)
                    && is_plain(if left_operand == held_operand {
                        right_operand
                    } else {
                        left_operand
                    })
            }
            _ => false,
        }
    }

    /// The form of `code_instruction` that takes `held_value` from rax
    /// ([`Self::has_held_form`]). Anything else it meets goes to its
    /// ordinary form, at `ordinary_label`, which reads the slot.
    fn emit_held_form(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        code_instruction: CodeInstruction,
        held_value: HeldValue,
        (ordinary_label, instruction_labels): (CodeLabel, &[CodeLabel]),
    ) {
        match code_instruction {
            CodeInstruction::JumpIfValue {
                jump_when,
                target_index,
                ..
            } => {
                let tag_register = held_value
                    .tag_register
                    .unwrap_or_else(|| unreachable!("the value's tag is held"));
                let assembler = &mut self.code_assembler;
                // cmp <tag register's low byte>, imm8
                assembler.emit_bytes(&[0x80, 0xF8 | tag_register, TRUE_TAG]);
                assembler.emit_jump_if(
                    if jump_when {
                        EQUAL_CONDITION
                    } else {
                        NOT_EQUAL_CONDITION
                    },
                    instruction_labels[target_index as usize],
                );
            }
            CodeInstruction::ReadOffset {
                target_slot,
                read_kind,
                ..
            }
            | CodeInstruction::ReadPath {
                target_slot,
                read_kind,
                ..
            } => {
                self.emit_held_read(bytecode_program, target_slot, read_kind, ordinary_label);
            }
            CodeInstruction::PassArgument { argument_index, .. } => {
                let cell_offset = CELL_SIZE * argument_index;
                let assembler = &mut self.code_assembler;
                assembler.emit_stack_operation(MOV_OPCODE, RAX_REGISTER, cell_offset);
                assembler.emit_store_stack_tag(cell_offset + CELL_TAG_OFFSET, INTEGER_TAG);
            }
            CodeInstruction::ReturnValue { .. } => {
                let function_end_label = self.function_end_label;
                let assembler = &mut self.code_assembler;
                assembler.emit_store_memory(RETURN_CELL_FIELD, RAX_REGISTER);
                assembler.emit_store_tag(RETURN_CELL_FIELD + CELL_TAG_OFFSET, INTEGER_TAG);
                assembler.emit_jump(function_end_label);
            }
            CodeInstruction::CastValue { target_slot, .. } => {
                let tag_register = held_value
                    .tag_register
                    .unwrap_or_else(|| unreachable!("a part's tag is held"));
                let assembler = &mut self.code_assembler;
                let store_label = assembler.create_label();
                let other_label = if held_value.is_stored {
                    ordinary_label
                } else {
                    assembler.create_label()
                };
                // cmp <tag register's low byte>, imm8
                assembler.emit_bytes(&[0x80, 0xF8 | tag_register, INTEGER_TAG]);
                assembler.emit_jump_if(EQUAL_CONDITION, store_label);
                assembler.emit_bytes(&[0x80, 0xF8 | tag_register, TEXT_TAG]);
                assembler.emit_jump_if(NOT_EQUAL_CONDITION, other_label);
                if held_value.is_stored {
                    // The slot keeps its use of the string: one more,
                    // unless the program never frees it.
                    const _: () = assert!(STATIC_COUNT == u64::MAX);
                    assembler.emit_bytes(&[0x48, 0x83, 0x38, 0xFF]); // cmp qword [rax], -1
                    assembler.emit_jump_if(EQUAL_CONDITION, store_label);
                    assembler.emit_bytes(&[0x48, 0xFF, 0x00]); // inc qword [rax]
                }
                assembler.place_label(store_label);
                self.emit_pair_release(target_slot, (RAX_REGISTER, tag_register));
                let slot_base = self.slot_base;
                let assembler = &mut self.code_assembler;
                assembler.emit_store_memory(find_cell_field(slot_base, target_slot), RAX_REGISTER);
                assembler.emit_store_memory(find_tag_field(slot_base, target_slot), tag_register);
                if !held_value.is_stored {
                    // Any other type: in its slot, for the ordinary form.
                    assembler.begin_cold_code();
                    assembler.place_label(other_label);
                    self.emit_pair_release(held_value.slot_index, (RAX_REGISTER, tag_register));
                    let assembler = &mut self.code_assembler;
                    assembler.emit_store_memory(
                        find_cell_field(slot_base, held_value.slot_index),
                        RAX_REGISTER,
                    );
                    assembler.emit_store_memory(
                        find_tag_field(slot_base, held_value.slot_index),
                        tag_register,
                    );
                    assembler.emit_jump(ordinary_label);
                    assembler.end_cold_code();
                }
            }
            CodeInstruction::ArithmeticValue {
                arithmetic_operator,
                target_slot,
                left_operand,
                right_operand,
            } => {
                let held_operand = ValueOperand::SlotValue(held_value.slot_index);
                let is_held_left = left_operand == held_operand;
                let other_operand = if is_held_left {
                    right_operand
                } else {
                    left_operand
                };
                // A value its slot doesn't hold is stored there, out of
                // the way, before the ordinary form reads it: as it came,
                // or as the whole number it was found to be.
                let (tagged_label, whole_label, undone_label) = if held_value.is_stored {
                    (ordinary_label, ordinary_label, ordinary_label)
                } else {
                    let assembler = &mut self.code_assembler;
                    (
                        assembler.create_label(),
                        assembler.create_label(),
                        assembler.create_label(),
                    )
                };
                if let Some(tag_register) = held_value.tag_register {
                    // cmp <tag register's low byte>, INTEGER_TAG
                    self.code_assembler
                        .emit_bytes(&[0x80, 0xF8 | tag_register, INTEGER_TAG]);
                    self.code_assembler
                        .emit_jump_if(NOT_EQUAL_CONDITION, tagged_label);
                }
                self.emit_integer_check(other_operand, whole_label);
                let is_subtracting = arithmetic_operator == ArithmeticOperator::SubtractOperator;
                let is_turned = !is_held_left && is_subtracting;
                if is_turned {
                    // other - held: the held value moves aside.
                    self.code_assembler.emit_register_operation(
                        MOV_OPCODE,
                        RDX_REGISTER,
                        RAX_REGISTER,
                    );
                    self.emit_load_integer(RAX_REGISTER, other_operand);
                    self.code_assembler.emit_register_operation(
                        SUB_OPCODE,
                        RAX_REGISTER,
                        RDX_REGISTER,
                    );
                } else {
                    self.emit_held_step(other_operand, is_subtracting);
                }
                self.code_assembler
                    .emit_jump_if(OVERFLOW_CONDITION, undone_label);
                let next_index = self.instruction_index.map_or(usize::MAX, |index| index + 1);
                let held_result = self
                    .unjumped_items
                    .get(next_index)
                    .is_some_and(|&is_unjumped| is_unjumped)
                    .then(|| self.plan_held_value(bytecode_program, block_index, target_slot, None))
                    .flatten();
                self.unstored_slot = held_result
                    .filter(|held_result| !held_result.is_stored)
                    .map(|held_result| held_result.slot_index);
                if let ValueOperand::SlotValue(other_slot) = other_operand {
                    self.whole_operand_slots = [Some(other_slot), None];
                }
                self.emit_store_slot(target_slot, RAX_REGISTER);
                self.whole_operand_slots = [None; 2];
                self.unstored_slot = None;
                self.held_value = held_result;
                if !held_value.is_stored {
                    self.code_assembler.begin_cold_code();
                    // Past 64 bits: the held value as it was.
                    self.code_assembler.place_label(undone_label);
                    if is_turned {
                        self.code_assembler.emit_register_operation(
                            MOV_OPCODE,
                            RAX_REGISTER,
                            RDX_REGISTER,
                        );
                    } else {
                        self.emit_held_step(other_operand, !is_subtracting);
                    }
                    self.code_assembler.place_label(whole_label);
                    self.emit_store_slot(held_value.slot_index, RAX_REGISTER);
                    self.code_assembler.emit_jump(ordinary_label);
                    if let Some(tag_register) = held_value.tag_register {
                        self.code_assembler.place_label(tagged_label);
                        self.emit_pair_release(held_value.slot_index, (RAX_REGISTER, tag_register));
                        let slot_base = self.slot_base;
                        let assembler = &mut self.code_assembler;
                        assembler.emit_store_memory(
                            find_cell_field(slot_base, held_value.slot_index),
                            RAX_REGISTER,
                        );
                        assembler.emit_store_memory(
                            find_tag_field(slot_base, held_value.slot_index),
                            tag_register,
                        );
                        assembler.emit_jump(ordinary_label);
                    }
                    self.code_assembler.end_cold_code();
                }
            }
            _ => unreachable!("only instructions with a held form"),
        }
    }

    /// rax `+` or `-` a whole number written in the script or a slot's:
    /// the step of [`Self::emit_held_form`], and the one that undoes it.
    fn emit_held_step(&mut self, other_operand: ValueOperand, is_subtracting: bool) {
        match other_operand {
            ValueOperand::ConstantValue(constant_value) => {
                self.code_assembler.emit_add_constant(
                    RAX_REGISTER,
                    constant_value as i32,
                    is_subtracting,
                );
            }
            ValueOperand::SlotValue(slot_index) => {
                let operation_opcode = if is_subtracting { 0x2B } else { 0x03 };
                self.code_assembler.emit_operate_memory(
                    operation_opcode,
                    RAX_REGISTER,
                    find_cell_field(self.slot_base, slot_index),
                );
            }
            ValueOperand::ConstantItem(_) => unreachable!("a plain operand"),
        }
    }

    /// `+`, `-` and `*` with `true` or `false` on one side or both, and a
    /// whole number or a boolean on the other: as whole numbers, `false`
    /// 0 and `true` 1, as PHP works them out, with no message. Any other
    /// type, or an overflow (a float), goes to `other_label`.
    fn emit_boolean_arithmetic(
        &mut self,
        arithmetic_operator: ArithmeticOperator,
        (target_slot, left_operand, right_operand): (u32, ValueOperand, ValueOperand),
        (other_label, done_label): (CodeLabel, CodeLabel),
    ) {
        for (register_code, value_operand) in
            [(RAX_REGISTER, left_operand), (RCX_REGISTER, right_operand)]
        {
            if self.shares_variables
                && let ValueOperand::SlotValue(slot_index) = value_operand
            {
                // One routine for all of them: such a program has many
                // places where every kind of value may come.
                let load_labels = *self.whole_items.get_or_insert_with(|| {
                    [
                        self.code_assembler.create_label(),
                        self.code_assembler.create_label(),
                    ]
                });
                let load_label = load_labels[usize::from(register_code == RCX_REGISTER)];
                let assembler = &mut self.code_assembler;
                assembler
                    .emit_load_effective(RDX_REGISTER, find_cell_field(self.slot_base, slot_index));
                assembler.emit_call(load_label);
                assembler.emit_jump_if(ABOVE_CONDITION, other_label);
                continue;
            }
            let assembler = &mut self.code_assembler;
            match value_operand {
                ValueOperand::ConstantValue(constant_value) => {
                    assembler.emit_load_constant(register_code, constant_value);
                }
                ValueOperand::ConstantItem(_) => {
                    assembler.emit_jump(other_label);
                    return;
                }
                ValueOperand::SlotValue(slot_index) => {
                    let integer_label = assembler.create_label();
                    let loaded_label = assembler.create_label();
                    assembler
                        .emit_load_byte(register_code, find_tag_field(self.slot_base, slot_index));
                    assembler.emit_compare_constant(register_code, i32::from(INTEGER_TAG));
                    assembler.emit_jump_if(EQUAL_CONDITION, integer_label);
                    // FALSE_TAG + 1 is TRUE_TAG: 0 or 1, and any other type above.
                    assembler.emit_add_small(register_code, -(FALSE_TAG as i8));
                    assembler.emit_compare_constant(register_code, 1);
                    assembler.emit_jump_if(ABOVE_CONDITION, other_label);
                    assembler.emit_jump(loaded_label);
                    assembler.place_label(integer_label);
                    assembler.emit_load_memory(
                        register_code,
                        find_cell_field(self.slot_base, slot_index),
                    );
                    assembler.place_label(loaded_label);
                }
            }
        }
        let assembler = &mut self.code_assembler;
        match arithmetic_operator {
            ArithmeticOperator::AddOperator => {
                assembler.emit_register_operation(ADD_OPCODE, RAX_REGISTER, RCX_REGISTER);
            }
            ArithmeticOperator::SubtractOperator => {
                assembler.emit_register_operation(SUB_OPCODE, RAX_REGISTER, RCX_REGISTER);
            }
            _ => assembler.emit_bytes(&[0x48, 0x0F, 0xAF, 0xC1]), // imul rax, rcx
        }
        assembler.emit_jump_if(OVERFLOW_CONDITION, other_label);
        self.emit_store_slot(target_slot, RAX_REGISTER);
        self.code_assembler.emit_jump(done_label);
    }

    /// The arithmetic of two whole numbers, here: `+`, `-` and `*` that
    /// stay whole numbers, `%`, and `/` (a float when it does not come out
    /// even). Overflow, a division by 0 or by -1 go to `general_label`.
    fn emit_integer_arithmetic(
        &mut self,
        arithmetic_operator: ArithmeticOperator,
        (target_slot, left_operand, right_operand): (u32, ValueOperand, ValueOperand),
        (general_label, done_label): (CodeLabel, CodeLabel),
    ) {
        self.emit_load_integer(RAX_REGISTER, left_operand);
        let is_adding = matches!(
            arithmetic_operator,
            ArithmeticOperator::AddOperator | ArithmeticOperator::SubtractOperator
        );
        let is_subtracting = arithmetic_operator == ArithmeticOperator::SubtractOperator;
        // `+` and `-` take a number written in the script, or a slot, as
        // it is: one instruction.
        if is_adding {
            match right_operand {
                ValueOperand::ConstantValue(constant_value)
                    if let Ok(small_value) = i32::try_from(constant_value) =>
                {
                    self.code_assembler.emit_add_constant(
                        RAX_REGISTER,
                        small_value,
                        is_subtracting,
                    );
                }
                ValueOperand::SlotValue(slot_index) => {
                    let operation_opcode = if is_subtracting { 0x2B } else { 0x03 };
                    self.code_assembler.emit_operate_memory(
                        operation_opcode,
                        RAX_REGISTER,
                        find_cell_field(self.slot_base, slot_index),
                    );
                }
                _ => {
                    self.emit_load_integer(RCX_REGISTER, right_operand);
                    let operation_opcode = if is_subtracting {
                        SUB_OPCODE
                    } else {
                        ADD_OPCODE
                    };
                    self.code_assembler.emit_register_operation(
                        operation_opcode,
                        RAX_REGISTER,
                        RCX_REGISTER,
                    );
                }
            }
            self.code_assembler
                .emit_jump_if(OVERFLOW_CONDITION, general_label);
            self.emit_store_slot(target_slot, RAX_REGISTER);
            self.code_assembler.emit_jump(done_label);
            return;
        }
        if arithmetic_operator == ArithmeticOperator::MultiplyOperator
            && let ValueOperand::ConstantValue(constant_value) = right_operand
            && let Ok(small_value) = i32::try_from(constant_value)
        {
            self.code_assembler.emit_multiply_constant(small_value);
            self.code_assembler
                .emit_jump_if(OVERFLOW_CONDITION, general_label);
            self.emit_store_slot(target_slot, RAX_REGISTER);
            self.code_assembler.emit_jump(done_label);
            return;
        }
        self.emit_load_integer(RCX_REGISTER, right_operand);
        let assembler = &mut self.code_assembler;
        match arithmetic_operator {
            ArithmeticOperator::AddOperator | ArithmeticOperator::SubtractOperator => {
                let operation_opcode = if arithmetic_operator == ArithmeticOperator::AddOperator {
                    ADD_OPCODE
                } else {
                    SUB_OPCODE
                };
                assembler.emit_register_operation(operation_opcode, RAX_REGISTER, RCX_REGISTER);
                assembler.emit_jump_if(OVERFLOW_CONDITION, general_label);
                self.emit_store_slot(target_slot, RAX_REGISTER);
            }
            ArithmeticOperator::MultiplyOperator => {
                assembler.emit_bytes(&[0x48, 0x0F, 0xAF, 0xC1]); // imul rax, rcx
                assembler.emit_jump_if(OVERFLOW_CONDITION, general_label);
                self.emit_store_slot(target_slot, RAX_REGISTER);
            }
            ArithmeticOperator::BitAndOperator
            | ArithmeticOperator::BitOrOperator
            | ArithmeticOperator::BitXorOperator => {
                let operation_opcode = match arithmetic_operator {
                    ArithmeticOperator::BitAndOperator => AND_OPCODE,
                    ArithmeticOperator::BitOrOperator => OR_OPCODE,
                    _ => XOR_OPCODE,
                };
                assembler.emit_register_operation(operation_opcode, RAX_REGISTER, RCX_REGISTER);
                self.emit_store_slot(target_slot, RAX_REGISTER);
            }
            ArithmeticOperator::ShiftLeftOperator | ArithmeticOperator::ShiftRightOperator => {
                // A count from 0 to 63 here (unsigned, so below 0 is
                // above); any other, the runtime's.
                assembler.emit_compare_constant(RCX_REGISTER, 64);
                assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, general_label);
                assembler.emit_shift_by_count(
                    RAX_REGISTER,
                    arithmetic_operator == ArithmeticOperator::ShiftLeftOperator,
                );
                self.emit_store_slot(target_slot, RAX_REGISTER);
            }
            ArithmeticOperator::OrderOperator => {
                assembler.emit_bytes(&[
                    0x48, 0x39, 0xC8, // cmp rax, rcx
                    0x0F, 0x9F, 0xC0, // setg al
                    0x0F, 0x9C, 0xC1, // setl cl
                    0x28, 0xC8, // sub al, cl
                    0x48, 0x0F, 0xBE, 0xC0, // movsx rax, al
                ]);
                self.emit_store_slot(target_slot, RAX_REGISTER);
            }
            ArithmeticOperator::PowerOperator => {
                self.emit_integer_power(right_operand, general_label);
                self.emit_store_slot(target_slot, RAX_REGISTER);
            }
            ArithmeticOperator::BitNotOperator => {
                assembler.emit_bytes(&[0x48, 0xF7, 0xD0]); // not rax
                self.emit_store_slot(target_slot, RAX_REGISTER);
            }
            ArithmeticOperator::LogicXorOperator => {
                assembler.emit_jump(general_label);
            }
            ArithmeticOperator::ModuloOperator | ArithmeticOperator::DivideOperator
                if let ValueOperand::ConstantValue(divisor_number) = right_operand
                    && let Ok(divisor_number) = u32::try_from(divisor_number)
                    && (2..1 << 31).contains(&divisor_number)
                    && divisor_number.is_power_of_two() =>
            {
                // A power of two: the low bits are the remainder of a left
                // side from 0 up (below 0 goes the general way), and a
                // shift that keeps the sign gives a quotient that comes
                // out even, also below 0.
                let low_mask = divisor_number as i32 - 1;
                if arithmetic_operator == ArithmeticOperator::ModuloOperator {
                    assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
                    assembler.emit_jump_if(SIGN_CONDITION, general_label);
                    assembler.emit_and_constant(RAX_REGISTER, low_mask);
                    self.emit_store_slot(target_slot, RAX_REGISTER);
                } else {
                    // Both quotients, and the one that fits with no jump:
                    // nothing tells which it will be of a number a script
                    // halves. (The float as in `choose_float_operation`.)
                    const _: () = assert!(FLOAT_TAG == INTEGER_TAG + 1);
                    let float_factor = f64::from(divisor_number).recip();
                    assembler.emit_float_from_register(0, RAX_REGISTER);
                    assembler.emit_load_constant(RCX_REGISTER, float_factor.to_bits() as i64);
                    assembler.emit_float_from_bits(1, RCX_REGISTER);
                    assembler.emit_float_operation(FLOAT_MULTIPLY_OPCODE);
                    assembler.emit_float_bits(RCX_REGISTER);
                    assembler.emit_register_operation(MOV_OPCODE, RSI_REGISTER, RAX_REGISTER);
                    assembler.emit_shift_right_signed(
                        RAX_REGISTER,
                        divisor_number.trailing_zeros() as u8,
                    );
                    assembler.emit_bytes(&[0x31, 0xD2]); // xor edx, edx
                    assembler.emit_test_constant(RSI_REGISTER, low_mask);
                    assembler.emit_bytes(&[0x0F, 0x95, 0xC2]); // setne dl
                    assembler.emit_bytes(&[0x48, 0x0F, 0x45, 0xC1]); // cmovne rax, rcx
                    assembler.emit_add_small(RDX_REGISTER, INTEGER_TAG as i8);
                    self.emit_pair_release(target_slot, (RAX_REGISTER, RDX_REGISTER));
                    let assembler = &mut self.code_assembler;
                    assembler.emit_store_memory(
                        find_cell_field(self.slot_base, target_slot),
                        RAX_REGISTER,
                    );
                    assembler.emit_store_memory(
                        find_tag_field(self.slot_base, target_slot),
                        RDX_REGISTER,
                    );
                }
            }
            ArithmeticOperator::ModuloOperator | ArithmeticOperator::DivideOperator
                if let ValueOperand::ConstantValue(divisor_number) = right_operand
                    && let Ok(divisor_number) = u32::try_from(divisor_number)
                    && divisor_number >= 2 =>
            {
                // A left side from 0 to 2^32 - 1: no division (Lemire,
                // Kaser and Kurz, "Faster remainder by direct computation",
                // 2019); idiv is slow. Any other goes the general way.
                let divisor_magic = u64::MAX / u64::from(divisor_number) + 1;
                assembler.emit_register_operation(MOV_OPCODE, RSI_REGISTER, RAX_REGISTER);
                assembler.emit_register_operation(MOV_OPCODE, RDX_REGISTER, RAX_REGISTER);
                assembler.emit_shift_right(RDX_REGISTER, 32);
                assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
                // rdx = the quotient, rax = the fraction's bits.
                assembler.emit_load_constant(RAX_REGISTER, divisor_magic as i64);
                assembler.emit_multiply(RSI_REGISTER);
                assembler.emit_register_operation(MOV_OPCODE, RDI_REGISTER, RDX_REGISTER);
                // rdx = the remainder (rcx holds the divisor).
                assembler.emit_multiply(RCX_REGISTER);
                if arithmetic_operator == ArithmeticOperator::ModuloOperator {
                    self.emit_store_slot(target_slot, RDX_REGISTER);
                } else {
                    let uneven_label = assembler.create_label();
                    assembler.emit_register_operation(TEST_OPCODE, RDX_REGISTER, RDX_REGISTER);
                    assembler.emit_jump_if(NOT_EQUAL_CONDITION, uneven_label);
                    self.emit_store_slot(target_slot, RDI_REGISTER);
                    self.code_assembler.emit_jump(done_label);
                    let assembler = &mut self.code_assembler;
                    assembler.place_label(uneven_label);
                    assembler.emit_float_from_register(0, RSI_REGISTER);
                    assembler.emit_float_from_register(1, RCX_REGISTER);
                    assembler.emit_float_operation(FLOAT_DIVIDE_OPCODE);
                    assembler.emit_float_bits(RAX_REGISTER);
                    self.emit_store_tagged(target_slot, RAX_REGISTER, FLOAT_TAG);
                }
            }
            ArithmeticOperator::ModuloOperator | ArithmeticOperator::DivideOperator => {
                // 0 is an error, and -1 may overflow: the runtime's.
                let (left_fact, right_fact) = (
                    self.find_operand_fact(left_operand),
                    self.find_operand_fact(right_operand),
                );
                self.emit_divisor_check(right_fact, general_label);
                self.code_assembler
                    .emit_register_operation(MOV_OPCODE, RSI_REGISTER, RAX_REGISTER);
                self.emit_whole_division(left_fact, right_fact);
                let assembler = &mut self.code_assembler;
                if arithmetic_operator == ArithmeticOperator::ModuloOperator {
                    self.emit_store_slot(target_slot, RDX_REGISTER);
                } else {
                    let uneven_label = assembler.create_label();
                    assembler.emit_register_operation(TEST_OPCODE, RDX_REGISTER, RDX_REGISTER);
                    assembler.emit_jump_if(NOT_EQUAL_CONDITION, uneven_label);
                    self.emit_store_slot(target_slot, RAX_REGISTER);
                    self.code_assembler.emit_jump(done_label);
                    // As PHP: both as floats, then divided.
                    let assembler = &mut self.code_assembler;
                    assembler.place_label(uneven_label);
                    assembler.emit_float_from_register(0, RSI_REGISTER);
                    assembler.emit_float_from_register(1, RCX_REGISTER);
                    assembler.emit_float_operation(FLOAT_DIVIDE_OPCODE);
                    assembler.emit_float_bits(RAX_REGISTER);
                    self.emit_store_tagged(target_slot, RAX_REGISTER, FLOAT_TAG);
                }
            }
        }
        self.code_assembler.emit_jump(done_label);
    }

    /// rax = rax ** rcx, by squaring; a power below 0, and a product past
    /// 64 bits, which are floats, go to `general_label`. A small power
    /// written in the script is so many products, with no loop.
    fn emit_integer_power(&mut self, right_operand: ValueOperand, general_label: CodeLabel) {
        const MULTIPLY_BY_RDX: [u8; 4] = [0x48, 0x0F, 0xAF, 0xC2]; // imul rax, rdx
        let assembler = &mut self.code_assembler;
        if let ValueOperand::ConstantValue(power_number @ 1..=4) = right_operand {
            assembler.emit_register_operation(MOV_OPCODE, RDX_REGISTER, RAX_REGISTER);
            for _ in 1..power_number {
                assembler.emit_bytes(&MULTIPLY_BY_RDX);
                assembler.emit_jump_if(OVERFLOW_CONDITION, general_label);
            }
            return;
        }
        let turn_label = assembler.create_label();
        let square_label = assembler.create_label();
        let finished_label = assembler.create_label();
        // rdx is squared, rax is the product.
        assembler.emit_register_operation(MOV_OPCODE, RDX_REGISTER, RAX_REGISTER);
        assembler.emit_load_constant(RAX_REGISTER, 1);
        assembler.emit_register_operation(TEST_OPCODE, RCX_REGISTER, RCX_REGISTER);
        assembler.emit_jump_if(SIGN_CONDITION, general_label);
        assembler.emit_jump_if(EQUAL_CONDITION, finished_label);
        assembler.place_label(turn_label);
        assembler.emit_test_constant(RCX_REGISTER, 1);
        assembler.emit_jump_if(EQUAL_CONDITION, square_label);
        assembler.emit_bytes(&MULTIPLY_BY_RDX);
        assembler.emit_jump_if(OVERFLOW_CONDITION, general_label);
        assembler.place_label(square_label);
        assembler.emit_shift_right(RCX_REGISTER, 1);
        assembler.emit_jump_if(EQUAL_CONDITION, finished_label);
        assembler.emit_bytes(&[0x48, 0x0F, 0xAF, 0xD2]); // imul rdx, rdx
        assembler.emit_jump_if(OVERFLOW_CONDITION, general_label);
        assembler.emit_jump(turn_label);
        assembler.place_label(finished_label);
    }

    /// `+`, `-`, `*` and `/` with a float on one side or both and a float
    /// or a whole number on the other, here, as PHP works them out. Any
    /// other type, `%`, or `/` by 0 go to `general_label`.
    fn emit_float_arithmetic(
        &mut self,
        arithmetic_operator: ArithmeticOperator,
        (target_slot, left_operand, right_operand): (u32, ValueOperand, ValueOperand),
        (left_float, right_float): (Option<f64>, Option<f64>),
        general_label: CodeLabel,
    ) {
        let is_divisor_set = right_float.is_some_and(|right_float| right_float != 0.0)
            || self
                .find_operand_fact(right_operand)
                .find_written_float()
                .is_some_and(|right_float| right_float != 0.0);
        let operation_opcode = match arithmetic_operator {
            ArithmeticOperator::AddOperator => FLOAT_ADD_OPCODE,
            ArithmeticOperator::SubtractOperator => FLOAT_SUBTRACT_OPCODE,
            ArithmeticOperator::MultiplyOperator => FLOAT_MULTIPLY_OPCODE,
            ArithmeticOperator::DivideOperator => FLOAT_DIVIDE_OPCODE,
            _ => {
                self.code_assembler.emit_jump(general_label);
                return;
            }
        };
        let (operation_opcode, right_float) =
            self.choose_float_operation(operation_opcode, right_operand, right_float);
        for (float_register, value_operand, written_float) in [
            (0, left_operand, left_float),
            (1, right_operand, right_float),
        ] {
            match written_float {
                Some(float_value) => {
                    let assembler = &mut self.code_assembler;
                    assembler.emit_load_constant(RAX_REGISTER, float_value.to_bits() as i64);
                    assembler.emit_float_from_bits(float_register, RAX_REGISTER);
                }
                None => self.emit_load_number(float_register, value_operand, general_label),
            }
        }
        let assembler = &mut self.code_assembler;
        if arithmetic_operator == ArithmeticOperator::DivideOperator && !is_divisor_set {
            assembler.emit_compare_float_zero();
            assembler.emit_jump_if(EQUAL_CONDITION, general_label);
        }
        assembler.emit_float_operation(operation_opcode);
        assembler.emit_float_bits(RAX_REGISTER);
        self.emit_store_tagged(target_slot, RAX_REGISTER, FLOAT_TAG);
    }

    /// xmm0 = `left <operator> right` of two numbers, for certain, as
    /// floats: `+`, `-`, `*`, or `/` by another than 0.
    fn emit_float_pair(
        &mut self,
        arithmetic_operator: ArithmeticOperator,
        left_item: (ValueOperand, Option<f64>),
        right_item: (ValueOperand, Option<f64>),
    ) {
        let other_label = self.code_assembler.create_label();
        let (operation_opcode, right_float) = self.choose_float_operation(
            match arithmetic_operator {
                ArithmeticOperator::AddOperator => FLOAT_ADD_OPCODE,
                ArithmeticOperator::SubtractOperator => FLOAT_SUBTRACT_OPCODE,
                ArithmeticOperator::MultiplyOperator => FLOAT_MULTIPLY_OPCODE,
                _ => FLOAT_DIVIDE_OPCODE,
            },
            right_item.0,
            right_item.1,
        );
        for (float_register, (value_operand, written_float)) in
            [(0, left_item), (1, (right_item.0, right_float))]
        {
            if let Some(written_float) = written_float {
                let assembler = &mut self.code_assembler;
                assembler.emit_load_constant(RAX_REGISTER, written_float.to_bits() as i64);
                assembler.emit_float_from_bits(float_register, RAX_REGISTER);
            } else {
                self.emit_load_number(float_register, value_operand, other_label);
            }
        }
        self.code_assembler.place_label(other_label);
        self.code_assembler.emit_float_operation(operation_opcode);
    }

    /// The operation xmm0 and xmm1 go through, and what to load into xmm1
    /// when it is known: in place of a division by a power of two written in
    /// the script, a multiplication by one divided by it, which takes a
    /// third of the time. That number is exact, so the result is the same.
    fn choose_float_operation(
        &self,
        operation_opcode: u8,
        right_operand: ValueOperand,
        right_float: Option<f64>,
    ) -> (u8, Option<f64>) {
        const MANTISSA_BITS: u64 = (1 << 52) - 1;
        let written_float =
            right_float.or_else(|| self.find_operand_fact(right_operand).find_written_float());
        match written_float {
            Some(divisor_float)
                if operation_opcode == FLOAT_DIVIDE_OPCODE
                    && divisor_float.is_normal()
                    && divisor_float.to_bits() & MANTISSA_BITS == 0
                    && divisor_float.recip().is_normal() =>
            {
                (FLOAT_MULTIPLY_OPCODE, Some(divisor_float.recip()))
            }
            _ => (operation_opcode, right_float),
        }
    }

    /// xmm`float_register` = an operand that holds a float or a whole
    /// number, as a float; any other type goes to `other_label`.
    fn emit_load_number(
        &mut self,
        float_register: u8,
        value_operand: ValueOperand,
        other_label: CodeLabel,
    ) {
        let is_boolean = self.is_boolean_operand(value_operand);
        let operand_fact = self.find_operand_fact(value_operand);
        let assembler = &mut self.code_assembler;
        if let Some(written_float) = operand_fact.find_written_float() {
            assembler.emit_load_constant(RAX_REGISTER, written_float.to_bits() as i64);
            assembler.emit_float_from_bits(float_register, RAX_REGISTER);
            return;
        }
        match value_operand {
            ValueOperand::ConstantValue(_) => unreachable!("a number written in the script"),
            ValueOperand::ConstantItem(_) => assembler.emit_jump(other_label),
            // Only ever `true` or `false`: 1 or 0.
            ValueOperand::SlotValue(slot_index) if is_boolean => {
                assembler.emit_load_byte(RAX_REGISTER, find_tag_field(self.slot_base, slot_index));
                assembler.emit_add_small(RAX_REGISTER, -(FALSE_TAG as i8));
                assembler.emit_float_from_register(float_register, RAX_REGISTER);
            }
            ValueOperand::SlotValue(slot_index) if operand_fact.is_float() => assembler
                .emit_load_float(float_register, find_cell_field(self.slot_base, slot_index)),
            ValueOperand::SlotValue(slot_index) if operand_fact.is_whole() => assembler
                .emit_float_from_memory(
                    float_register,
                    find_cell_field(self.slot_base, slot_index),
                ),
            ValueOperand::SlotValue(slot_index) => {
                let integer_label = assembler.create_label();
                let loaded_label = assembler.create_label();
                assembler.emit_compare_byte(find_tag_field(self.slot_base, slot_index), FLOAT_TAG);
                assembler.emit_jump_if(NOT_EQUAL_CONDITION, integer_label);
                assembler
                    .emit_load_float(float_register, find_cell_field(self.slot_base, slot_index));
                assembler.emit_jump(loaded_label);
                assembler.place_label(integer_label);
                if !operand_fact.is_number() {
                    assembler
                        .emit_compare_byte(find_tag_field(self.slot_base, slot_index), INTEGER_TAG);
                    assembler.emit_jump_if(NOT_EQUAL_CONDITION, other_label);
                }
                assembler.emit_float_from_memory(
                    float_register,
                    find_cell_field(self.slot_base, slot_index),
                );
                assembler.place_label(loaded_label);
            }
        }
    }

    /// `$name++` or `$name--` (with the value before into `target_slot`,
    /// when there is one): a whole number that stays one is stepped here,
    /// anything else in the runtime.
    fn emit_step(
        &mut self,
        block_index: usize,
        variable_slot: u32,
        target_slot: Option<u32>,
        step_direction: StepDirection,
        line_number: u32,
    ) {
        self.emit_value_check(variable_slot, block_index, line_number);
        if self
            .find_operand_fact(ValueOperand::SlotValue(variable_slot))
            .is_float()
        {
            let variable_field = find_cell_field(self.slot_base, variable_slot);
            let assembler = &mut self.code_assembler;
            assembler.emit_load_float(0, variable_field);
            // The value before, for the target, which may be the variable.
            assembler.emit_float_bits(RCX_REGISTER);
            assembler.emit_load_constant(RAX_REGISTER, 1.0f64.to_bits() as i64);
            assembler.emit_float_from_bits(1, RAX_REGISTER);
            assembler.emit_float_operation(match step_direction {
                StepDirection::StepUp => FLOAT_ADD_OPCODE,
                StepDirection::StepDown => FLOAT_SUBTRACT_OPCODE,
            });
            assembler.emit_store_first_float(variable_field);
            if let Some(target_slot) = target_slot {
                self.emit_store_tagged(target_slot, RCX_REGISTER, FLOAT_TAG);
            }
            return;
        }
        let is_number = self
            .find_operand_fact(ValueOperand::SlotValue(variable_slot))
            .is_number();
        if (self.reads_shared || !is_number) && !self.is_repeated() {
            // Where it runs once, the runtime's way alone is a third of the
            // code.
            self.emit_runtime_step(
                block_index,
                (variable_slot, target_slot),
                step_direction,
                line_number,
            );
            return;
        }
        let general_label = self.code_assembler.create_label();
        let done_label = self.code_assembler.create_label();
        self.emit_integer_check(ValueOperand::SlotValue(variable_slot), general_label);
        let step_amount = match step_direction {
            StepDirection::StepUp => 1,
            StepDirection::StepDown => -1,
        };
        let assembler = &mut self.code_assembler;
        assembler.emit_load_memory(RAX_REGISTER, find_cell_field(self.slot_base, variable_slot));
        assembler.emit_register_operation(MOV_OPCODE, RCX_REGISTER, RAX_REGISTER);
        assembler.emit_add_small(RCX_REGISTER, step_amount);
        assembler.emit_jump_if(OVERFLOW_CONDITION, general_label);
        // The variable holds a whole number already: its type stays.
        assembler.emit_store_memory(find_cell_field(self.slot_base, variable_slot), RCX_REGISTER);
        if let Some(target_slot) = target_slot {
            self.emit_store_slot(target_slot, RAX_REGISTER);
        }
        // Any other type, or a float to come: out of the way. A float
        // is stepped here too.
        self.code_assembler.begin_cold_code();
        self.code_assembler.place_label(general_label);
        let runtime_label = self.code_assembler.create_label();
        let assembler = &mut self.code_assembler;
        assembler.emit_compare_byte(find_tag_field(self.slot_base, variable_slot), FLOAT_TAG);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, runtime_label);
        assembler.emit_load_float(0, find_cell_field(self.slot_base, variable_slot));
        // The value before, for the target, which may be the variable.
        assembler.emit_float_bits(RCX_REGISTER);
        assembler.emit_load_constant(RAX_REGISTER, 1.0f64.to_bits() as i64);
        assembler.emit_float_from_bits(1, RAX_REGISTER);
        assembler.emit_float_operation(match step_direction {
            StepDirection::StepUp => FLOAT_ADD_OPCODE,
            StepDirection::StepDown => FLOAT_SUBTRACT_OPCODE,
        });
        assembler.emit_float_bits(RAX_REGISTER);
        assembler.emit_store_memory(find_cell_field(self.slot_base, variable_slot), RAX_REGISTER);
        if let Some(target_slot) = target_slot {
            self.emit_store_tagged(target_slot, RCX_REGISTER, FLOAT_TAG);
        }
        let assembler = &mut self.code_assembler;
        assembler.emit_jump(done_label);
        assembler.place_label(runtime_label);
        self.emit_runtime_step(
            block_index,
            (variable_slot, target_slot),
            step_direction,
            line_number,
        );
        let assembler = &mut self.code_assembler;
        assembler.emit_jump(done_label);
        assembler.end_cold_code();
        assembler.place_label(done_label);
    }

    /// [`Self::emit_step`] of any value, in the runtime.
    fn emit_runtime_step(
        &mut self,
        block_index: usize,
        (variable_slot, target_slot): (u32, Option<u32>),
        step_direction: StepDirection,
        line_number: u32,
    ) {
        let assembler = &mut self.code_assembler;
        assembler.emit_load_constant(RDI_REGISTER, step_direction as i64);
        assembler.emit_load_effective(RSI_REGISTER, find_cell_field(self.slot_base, variable_slot));
        match target_slot {
            Some(target_slot) => {
                assembler.emit_load_effective(
                    RDX_REGISTER,
                    find_cell_field(self.slot_base, target_slot),
                );
            }
            None => assembler.emit_load_constant(RDX_REGISTER, 0),
        }
        self.emit_stopping_routine(NPHP_STEP_VALUE_ADDRESS, block_index, line_number);
    }

    /// Goes to `present_label` when the cell of `checked_slot` has a value
    /// that isn't `null`.
    fn emit_jump_if_present(
        &mut self,
        checked_slot: u32,
        jump_when: bool,
        target_label: CodeLabel,
    ) {
        const _: () = assert!(UNSET_TAG < NULL_TAG && NULL_TAG < FALSE_TAG);
        let tag_field = find_tag_field(self.slot_base, checked_slot);
        self.code_assembler.emit_compare_byte(tag_field, NULL_TAG);
        self.code_assembler.emit_jump_if(
            if jump_when {
                ABOVE_CONDITION
            } else {
                BELOW_EQUAL_CONDITION
            },
            target_label,
        );
    }

    /// rax = an argument of `rand()` as a whole number; another type goes
    /// through the runtime, which may stop the program.
    fn emit_load_argument(
        &mut self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        (value_operand, argument_number, argument_operands): (ValueOperand, i64, [ValueOperand; 2]),
        (read_line, call_line): (u32, u32),
    ) {
        if let ValueOperand::ConstantValue(integer_value) = value_operand {
            self.code_assembler
                .emit_load_constant(RAX_REGISTER, integer_value);
            return;
        }
        let general_label = self.code_assembler.create_label();
        let done_label = self.code_assembler.create_label();
        if let ValueOperand::SlotValue(slot_index) = value_operand {
            self.emit_value_check(slot_index, block_index, read_line);
            self.emit_integer_check(value_operand, general_label);
            self.code_assembler
                .emit_load_memory(RAX_REGISTER, find_cell_field(self.slot_base, slot_index));
            self.code_assembler.emit_jump(done_label);
        }
        self.code_assembler.place_label(general_label);
        self.emit_operand_address(
            bytecode_program,
            RDI_REGISTER,
            value_operand,
            block_index,
            0,
        );
        self.emit_operand_address(
            bytecode_program,
            RDX_REGISTER,
            argument_operands[0],
            block_index,
            0,
        );
        self.emit_operand_address(
            bytecode_program,
            RCX_REGISTER,
            argument_operands[1],
            block_index,
            0,
        );
        self.code_assembler
            .emit_load_constant(RSI_REGISTER, argument_number);
        self.emit_stopping_routine(NPHP_READ_ARGUMENT_ADDRESS, block_index, call_line);
        let assembler = &mut self.code_assembler;
        assembler.emit_register_operation(MOV_OPCODE, RAX_REGISTER, RDX_REGISTER);
        assembler.place_label(done_label);
    }

    /// Jumps to `other_label` unless the operand holds a whole number. A
    /// variable with no value goes there too, where it is checked.
    fn emit_integer_check(&mut self, value_operand: ValueOperand, other_label: CodeLabel) {
        match value_operand {
            ValueOperand::ConstantValue(_) => {}
            ValueOperand::ConstantItem(_) => self.code_assembler.emit_jump(other_label),
            ValueOperand::SlotValue(slot_index) if self.is_surely_whole(slot_index) => {}
            ValueOperand::SlotValue(slot_index) => {
                if self.find_operand_fact(value_operand).is_whole() {
                    return;
                }
                self.code_assembler
                    .emit_compare_byte(find_tag_field(self.slot_base, slot_index), INTEGER_TAG);
                self.code_assembler
                    .emit_jump_if(NOT_EQUAL_CONDITION, other_label);
            }
        }
    }

    /// Loads an operand known to hold a whole number.
    fn emit_load_integer(&mut self, register_code: RegisterCode, value_operand: ValueOperand) {
        match value_operand {
            ValueOperand::ConstantValue(constant_value) => {
                self.code_assembler
                    .emit_load_constant(register_code, constant_value);
            }
            ValueOperand::SlotValue(slot_index) => {
                let slot_fact = self.find_operand_fact(value_operand);
                if slot_fact.is_whole() && slot_fact.low_value == slot_fact.high_value {
                    self.code_assembler
                        .emit_load_constant(register_code, slot_fact.low_value);
                    return;
                }
                self.code_assembler
                    .emit_load_memory(register_code, find_cell_field(self.slot_base, slot_index));
            }
            ValueOperand::ConstantItem(_) => unreachable!("checked to be a whole number"),
        }
    }

    /// Loads the address of an operand's cell, for the runtime. A
    /// variable with no value stops the program with interpreter mode's
    /// message (`read_line` 0: it was checked already).
    fn emit_operand_address(
        &mut self,
        bytecode_program: &BytecodeProgram,
        register_code: RegisterCode,
        value_operand: ValueOperand,
        block_index: usize,
        read_line: u32,
    ) {
        match value_operand {
            ValueOperand::ConstantValue(integer_value) => {
                let cell_offset = self.add_constant_cell(INTEGER_TAG, integer_value as u64);
                self.code_assembler
                    .emit_load_address(register_code, cell_offset);
            }
            ValueOperand::ConstantItem(constant_index) => {
                let null_constant = ScriptConstant::NullValue;
                let script_constant = bytecode_program
                    .constant_items
                    .get(constant_index as usize)
                    .unwrap_or(&null_constant);
                let cell_offset = self.find_constant_cell(script_constant);
                self.code_assembler
                    .emit_load_address(register_code, cell_offset);
            }
            ValueOperand::SlotValue(slot_index) => {
                if read_line > 0 {
                    self.emit_value_check(slot_index, block_index, read_line);
                }
                self.code_assembler.emit_load_effective(
                    register_code,
                    find_cell_field(self.slot_base, slot_index),
                );
            }
        }
    }

    /// The type and payload of a constant written in the script that is
    /// not a string (`true`, `false`, `null`, a float): a copy of it is
    /// two stores, with no use to count.
    fn find_plain_constant(
        bytecode_program: &BytecodeProgram,
        value_operand: ValueOperand,
    ) -> Option<(u8, u64)> {
        let ValueOperand::ConstantItem(constant_index) = value_operand else {
            return None;
        };
        match bytecode_program
            .constant_items
            .get(constant_index as usize)?
        {
            ScriptConstant::NullValue => Some((NULL_TAG, 0)),
            ScriptConstant::BooleanValue(false) => Some((FALSE_TAG, 0)),
            ScriptConstant::BooleanValue(true) => Some((TRUE_TAG, 0)),
            ScriptConstant::IntegerNumber(integer_value) => {
                Some((INTEGER_TAG, *integer_value as u64))
            }
            ScriptConstant::FloatNumber(float_value) => Some((FLOAT_TAG, float_value.to_bits())),
            ScriptConstant::TextBytes(_) | ScriptConstant::ArrayItems(_) => None,
        }
    }

    /// The cell of one of the script's constants in the constant data.
    fn find_constant_cell(&mut self, script_constant: &ScriptConstant) -> u32 {
        let (cell_tag, cell_payload) = match script_constant {
            ScriptConstant::NullValue => (NULL_TAG, 0),
            ScriptConstant::BooleanValue(false) => (FALSE_TAG, 0),
            ScriptConstant::BooleanValue(true) => (TRUE_TAG, 0),
            ScriptConstant::IntegerNumber(integer_value) => (INTEGER_TAG, *integer_value as u64),
            ScriptConstant::FloatNumber(float_value) => (FLOAT_TAG, float_value.to_bits()),
            ScriptConstant::TextBytes(text_bytes) => {
                (TEXT_TAG, u64::from(self.add_static_text(text_bytes)))
            }
            ScriptConstant::ArrayItems(array_value) => (
                ARRAY_TAG,
                u64::from(self.add_static_array(array_value.find_view())),
            ),
        };
        self.add_constant_cell(cell_tag, cell_payload)
    }

    /// A 16-byte cell in the constant data; gives its offset. A string's or
    /// an array's payload is its block's offset in the constant data, made an
    /// address when the program is written.
    fn add_constant_cell(&mut self, cell_tag: u8, cell_payload: u64) -> u32 {
        let cell_key = (cell_tag, cell_payload);
        if let Some(&cell_offset) = self.constant_cell_map.get(&cell_key) {
            return cell_offset;
        }
        let cell_offset = self.add_constant(&cell_payload.to_le_bytes());
        self.add_constant(&u64::from(cell_tag).to_le_bytes());
        if cell_tag >= TEXT_TAG {
            self.text_payload_offsets.push(cell_offset);
        }
        self.constant_cell_map.insert(cell_key, cell_offset);
        cell_offset
    }

    /// A string written in the script, as a block the program never frees
    /// (its use count is STATIC_COUNT); gives its offset.
    fn add_static_text(&mut self, text_bytes: &[u8]) -> u32 {
        if let Some(&block_offset) = self.static_text_map.get(text_bytes) {
            return block_offset;
        }
        // On an even address, as every string's block: a table's key that is
        // odd is a short key itself (`key_texts.rs`).
        if !self.constant_bytes.len().is_multiple_of(2) {
            self.constant_bytes.push(0);
        }
        let block_offset = self.add_constant(&STATIC_COUNT.to_le_bytes());
        // The length in the low 4 bytes, and no size: it is never freed.
        self.add_constant(&(text_bytes.len() as u64).to_le_bytes());
        self.add_constant(text_bytes);
        // Its first 8 bytes can be read at once, also those it hasn't.
        self.add_constant(&[0; 8][text_bytes.len().min(8)..]);
        self.static_text_map
            .insert(text_bytes.to_vec(), block_offset);
        block_offset
    }

    /// An array written in the script, as a block the program never frees
    /// or changes (its use count is [`UNCOUNTED_USES`]); gives its offset.
    fn add_static_array(&mut self, array_view: ArrayView<'_>) -> u32 {
        let element_count = array_view.count_elements() as u32;
        // A list written with keys past its next place (`[2 => 'a']`)
        // has places with no element before them, as PHP's has.
        let place_count = array_view.count_places() as u32;
        // (tag, payload) of each value; those of a block are offsets.
        let mut cell_items: Vec<(u8, u64)> = Vec::new();
        let mut key_items: Vec<(u32, u64)> = Vec::new();
        for found_index in 0..place_count as usize {
            let Some(item_value) = array_view.find_place_value(found_index) else {
                cell_items.push((UNSET_TAG, 0));
                continue;
            };
            let item_value = item_value.view_value();
            cell_items.push(match item_value {
                ValueView::NullValue => (NULL_TAG, 0),
                ValueView::BooleanValue(false) => (FALSE_TAG, 0),
                ValueView::BooleanValue(true) => (TRUE_TAG, 0),
                ValueView::IntegerNumber(integer_value) => (INTEGER_TAG, integer_value as u64),
                ValueView::FloatNumber(float_value) => (FLOAT_TAG, float_value.to_bits()),
                ValueView::TextBytes(text_bytes) => {
                    (TEXT_TAG, u64::from(self.add_static_text(text_bytes)))
                }
                ValueView::ArrayItems(inner_view) => {
                    (ARRAY_TAG, u64::from(self.add_static_array(inner_view)))
                }
                ValueView::ClosureItem(_) => {
                    unreachable!("an array written in the script holds no closure")
                }
            });
            if !array_view.is_list() {
                let array_key = array_view.find_place_key(found_index);
                key_items.push((
                    hash_array_key(WRITTEN_SEED, array_key),
                    match array_key {
                        ArrayKey::WholeNumber(key_number) => key_number as u64,
                        ArrayKey::TextKey(key_bytes) => match pack_key_bytes(key_bytes) {
                            0 => {
                                let text_offset = u64::from(self.add_static_text(key_bytes));
                                debug_assert!(!is_packed_word(text_offset));
                                text_offset
                            }
                            key_word => key_word,
                        },
                    },
                ));
            }
        }
        self.align_constants();
        let block_offset = self.add_constant(&UNCOUNTED_USES.to_le_bytes());
        let block_form = if array_view.is_list() {
            LIST_FORM
        } else {
            WRITTEN_FORM
        };
        self.add_constant(&[ARRAY_KIND, block_form, array_view.find_key_marks(), 0]);
        for header_number in [element_count, place_count, place_count, 0] {
            self.add_constant(&header_number.to_le_bytes());
        }
        self.add_constant(&array_view.find_next_key().to_le_bytes());
        for (cell_tag, cell_payload) in cell_items {
            if cell_tag >= TEXT_TAG {
                self.add_constant_link(cell_payload as u32);
            } else {
                self.add_constant(&cell_payload.to_le_bytes());
            }
            self.add_constant(&u64::from(cell_tag).to_le_bytes());
        }
        if array_view.is_list() {
            return block_offset;
        }
        for &(key_hash, key_payload) in &key_items {
            // A short key is its own bytes; a longer one its string.
            if is_text_hash(key_hash) && !is_packed_word(key_payload) {
                self.add_constant_link(key_payload as u32);
            } else {
                self.add_constant(&key_payload.to_le_bytes());
            }
        }
        for &(key_hash, _) in &key_items {
            self.add_constant(&key_hash.to_le_bytes());
        }
        let index_bytes = create_table_index(
            key_items.iter().map(|&(key_hash, _)| key_hash),
            element_count,
        );
        self.add_constant(&index_bytes);
        block_offset
    }

    /// Whether the variable in `slot_index` surely has a value when the
    /// instruction being written starts.
    fn is_surely_set(&self, slot_index: u32) -> bool {
        self.instruction_index.is_some_and(|instruction_index| {
            self.set_variable_map
                .is_set_before(instruction_index, slot_index)
        })
    }

    /// Whether a slot surely holds a whole number when the instruction
    /// being written starts. Between instructions, where a loop's second
    /// copy is entered, a temporary value may not be written yet.
    fn is_surely_whole(&self, slot_index: u32) -> bool {
        self.instruction_index.is_some()
            && self
                .find_operand_fact(ValueOperand::SlotValue(slot_index))
                .is_whole()
    }

    /// Whether a slot surely holds a number, whole or not, when the
    /// instruction being written starts.
    pub(crate) fn is_surely_number(&self, slot_index: u32) -> bool {
        self.instruction_index.is_some()
            && self
                .find_operand_fact(ValueOperand::SlotValue(slot_index))
                .is_number()
    }

    /// Whether a slot of the block being written holds no string or array,
    /// ever or when the instruction being written starts: writing it lets
    /// go of nothing.
    fn is_text_free(&self, slot_index: u32) -> bool {
        !self
            .slot_types
            .find_slot_set(slot_index)
            .may_be(SlotKinds::COUNTED_VALUE)
            || self.instruction_index.is_some_and(|instruction_index| {
                self.slot_types
                    .is_plain_before(instruction_index, slot_index)
            })
    }

    /// What an operand of the instruction being written holds when it
    /// starts.
    fn find_operand_fact(&self, value_operand: ValueOperand) -> SlotFact {
        match value_operand {
            ValueOperand::ConstantValue(constant_value) => {
                SlotFact::create_range(constant_value, constant_value)
            }
            ValueOperand::ConstantItem(_) => SlotFact::ANY_VALUE,
            ValueOperand::SlotValue(slot_index)
                if let Some(&(_, value_fact)) = self
                    .handed_facts
                    .iter()
                    .find(|&&(handed_slot, _)| handed_slot == slot_index) =>
            {
                value_fact
            }
            ValueOperand::SlotValue(slot_index) => {
                let slot_fact = self
                    .slot_types
                    .find_slot_fact(self.instruction_index.unwrap_or(usize::MAX - 1), slot_index);
                if self.whole_slots.has_slot(slot_index) && !slot_fact.is_whole() {
                    SlotFact::create_range(i64::MIN, i64::MAX)
                } else {
                    slot_fact
                }
            }
        }
    }

    /// A variable with no value gives PHP's warning, then holds `null`
    /// (as `$i++` makes it); one its instruction checked first
    /// ([`Self::emit_instruction`]) is not checked again, and temporary
    /// values always have one.
    fn emit_value_check(&mut self, slot_index: u32, block_index: usize, line_number: u32) {
        if slot_index >= self.frame_variable_count
            || self.checked_slots.contains(&Some(slot_index))
            || self.is_surely_set(slot_index)
        {
            return;
        }
        let check_label = self.code_assembler.create_label();
        self.code_assembler.place_label(check_label);
        let null_label = self.code_assembler.create_label();
        let warning_label = self.add_warning_stub(block_index, slot_index, line_number, null_label);
        const _: () = assert!(UNSET_TAG == 0);
        let tag_field = find_tag_field(self.slot_base, slot_index);
        let assembler = &mut self.code_assembler;
        assembler.emit_compare_byte_zero(tag_field);
        assembler.emit_jump_if(EQUAL_CONDITION, warning_label);
        assembler.begin_cold_code();
        assembler.place_label(null_label);
        assembler.emit_store_tag(tag_field, NULL_TAG);
        assembler.emit_jump(check_label);
        assembler.end_cold_code();
    }

    /// The warning that the variable in `slot_index` has no value, read
    /// at `line_number`; then `return_label`.
    fn find_variable_name(&self, slot_index: u32) -> &str {
        self.variable_names
            .find_name(slot_index as usize)
            .unwrap_or("?")
    }

    fn add_warning_stub(
        &mut self,
        block_index: usize,
        slot_index: u32,
        line_number: u32,
        return_label: CodeLabel,
    ) -> CodeLabel {
        let warning_text = format!(
            "Undefined variable ${}",
            self.find_variable_name(slot_index)
        );
        let message_offset = self.add_shared_text(warning_text.as_bytes());
        let place_offset = self.add_place_record(block_index, line_number);
        self.add_error_stub(StubKind::PrintWarning {
            message_offset,
            message_length: warning_text.len() as u32,
            place_offset,
            return_label,
        })
    }

    /// Stores the whole number in `register_code` in a slot, which may
    /// hold a string: it lets go of it first.
    fn emit_store_slot(&mut self, slot_index: u32, register_code: RegisterCode) {
        self.emit_store_tagged(slot_index, register_code, INTEGER_TAG);
    }

    /// Stores a register's 8 bytes in a slot with the type `value_tag`
    /// (a whole number or a float), letting go of a string there first.
    fn emit_store_tagged(&mut self, slot_index: u32, register_code: RegisterCode, value_tag: u8) {
        if self.unstored_slot == Some(slot_index) {
            return;
        }
        if value_tag == INTEGER_TAG
            && (self.whole_slots.has_slot(slot_index)
                || (slot_index < self.frame_variable_count && self.is_surely_whole(slot_index))
                || self.whole_operand_slots.contains(&Some(slot_index)))
        {
            // It holds a whole number already: its type stays.
            self.code_assembler
                .emit_store_memory(find_cell_field(self.slot_base, slot_index), register_code);
            return;
        }
        self.emit_release_check(slot_index, register_code);
        self.code_assembler
            .emit_store_memory(find_cell_field(self.slot_base, slot_index), register_code);
        if !self.holds_tag(slot_index, value_tag) {
            self.code_assembler
                .emit_store_tag(find_tag_field(self.slot_base, slot_index), value_tag);
        }
    }

    /// Whether the memory of a slot has the type `value_tag` already,
    /// before the instruction being written writes the slot.
    fn holds_tag(&self, slot_index: u32, value_tag: u8) -> bool {
        if let Some(&Some(fixed_tag)) = self.fixed_tag_items.get(slot_index as usize) {
            debug_assert_eq!(fixed_tag, value_tag);
            return true;
        }
        // A variable's writes are never left out.
        slot_index < self.frame_variable_count && {
            let slot_fact = self.find_operand_fact(ValueOperand::SlotValue(slot_index));
            match value_tag {
                INTEGER_TAG => slot_fact.is_whole(),
                FLOAT_TAG => slot_fact.is_float(),
                _ => false,
            }
        }
    }

    /// The float of xmm0 into `target_slot`, for the next instruction to
    /// take from xmm0 too: only there when that one alone reads it
    /// ([`Self::is_float_handed`]).
    fn emit_store_float(&mut self, bytecode_program: &BytecodeProgram, target_slot: u32) {
        if self.is_float_handed(bytecode_program, target_slot) {
            self.unstored_float = Some(target_slot);
        } else if self.holds_no_text(target_slot) {
            self.code_assembler
                .emit_store_first_float(find_cell_field(self.slot_base, target_slot));
            if !self.holds_tag(target_slot, FLOAT_TAG) {
                self.code_assembler
                    .emit_store_tag(find_tag_field(self.slot_base, target_slot), FLOAT_TAG);
            }
        } else {
            self.code_assembler.emit_float_bits(RAX_REGISTER);
            self.emit_store_tagged(target_slot, RAX_REGISTER, FLOAT_TAG);
        }
        self.hold_float(target_slot);
    }

    /// An error nphp knows when it compiles, that ends the script at
    /// `line_number`: its kind ([`ThrownClass`]'s number, [`FATAL_KIND`]
    /// or [`OWN_LIMIT_KIND`]) and the message's flags beside
    /// [`MARKED_MESSAGE`], its message (which may mark paths), and the
    /// frame of PHP's function that failed, if any.
    fn add_static_stub(
        &mut self,
        (block_index, line_number): (usize, u32),
        (stop_kind, added_flags): (u8, u32),
        error_message: &str,
        frame_text: &str,
    ) -> CodeLabel {
        let message_bytes = create_stop_message(stop_kind, error_message, frame_text);
        let message_offset = self.add_constant(&message_bytes);
        let place_offset = self.add_place_record(block_index, line_number);
        self.add_error_stub(StubKind::StopReport {
            message_item: Some((message_offset, message_bytes.len() as u32)),
            message_flags: MARKED_MESSAGE | added_flags,
            place_offset,
        })
    }

    /// Where a runtime routine that failed goes: rax holds the length of
    /// the message it wrote.
    fn add_runtime_stub(&mut self, block_index: usize, line_number: u32) -> CodeLabel {
        let place_offset = self.add_place_record(block_index, line_number);
        self.add_error_stub(StubKind::StopReport {
            message_item: None,
            message_flags: 0,
            place_offset,
        })
    }

    /// After a routine of the runtime: the warnings it gave, printed at
    /// the instruction's line, out of the way.
    fn emit_notice_check(&mut self, block_index: usize) {
        let place_offset = self.add_place_record(block_index, self.current_line);
        if !self.is_repeated() {
            // The look is in a routine too: less code.
            let look_label = *self
                .look_item
                .get_or_insert_with(|| self.code_assembler.create_label());
            let assembler = &mut self.code_assembler;
            assembler.emit_load_address(RDI_REGISTER, place_offset);
            assembler.emit_call(look_label);
            return;
        }
        let return_label = self.code_assembler.create_label();
        let stub_label = self.add_error_stub(StubKind::PrintNotices {
            place_offset,
            return_label,
        });
        let assembler = &mut self.code_assembler;
        assembler.emit_compare_memory_constant(PENDING_FIELD, 0);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, stub_label);
        assembler.place_label(return_label);
    }

    /// `if ($text[<key>] === '<byte>')`, when there is a string that has the
    /// character: it is compared where it is, with no string made of it.
    /// Goes on to the instructions themselves otherwise.
    fn emit_character_jump(
        &mut self,
        code_instruction: CodeInstruction,
        text_byte: u8,
        (equal_label, other_label): (CodeLabel, CodeLabel),
    ) {
        let CodeInstruction::ReadOffset {
            container_operand: ValueOperand::SlotValue(container_slot),
            key_operand,
            ..
        } = code_instruction
        else {
            return;
        };
        const HEADER_SIZE: u32 = TEXT_HEADER_SIZE as u32;
        let slot_base = self.slot_base;
        let assembler = &mut self.code_assembler;
        let general_label = assembler.create_label();
        let emit_text_load = |assembler: &mut CodeAssembler| {
            assembler.emit_compare_byte(find_tag_field(slot_base, container_slot), TEXT_TAG);
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
            assembler.emit_load_memory(RAX_REGISTER, find_cell_field(slot_base, container_slot));
        };
        match key_operand {
            ValueOperand::ConstantValue(offset_value)
                if (0..i64::from(i32::MAX) / 2).contains(&offset_value) =>
            {
                emit_text_load(assembler);
                // cmp dword [rax+length], imm32
                assembler.emit_bytes(&[0x81, 0x78, TEXT_LENGTH_OFFSET as u8]);
                assembler.emit_bytes(&(offset_value as i32).to_le_bytes());
                assembler.emit_jump_if(BELOW_EQUAL_CONDITION, general_label);
                assembler.emit_bytes(&[0x80, 0xB8]); // cmp byte [rax+disp32], imm8
                assembler.emit_bytes(&(HEADER_SIZE + offset_value as u32).to_le_bytes());
                assembler.emit_bytes(&[text_byte]);
            }
            ValueOperand::SlotValue(key_slot) => {
                assembler.emit_compare_byte(find_tag_field(slot_base, key_slot), INTEGER_TAG);
                assembler.emit_jump_if(NOT_EQUAL_CONDITION, general_label);
                emit_text_load(assembler);
                assembler.emit_load_memory(RCX_REGISTER, find_cell_field(slot_base, key_slot));
                // The length's 4 bytes, as a whole number of 8; below 0
                // is above every length here.
                assembler.emit_base_operation(
                    native_arrays::LOAD_HALF,
                    RDX_REGISTER,
                    RAX_REGISTER,
                    TEXT_LENGTH_OFFSET as u8,
                );
                assembler.emit_register_operation(CMP_OPCODE, RCX_REGISTER, RDX_REGISTER);
                assembler.emit_jump_if(ABOVE_EQUAL_CONDITION, general_label);
                // cmp byte [rax+rcx+header], imm8
                assembler.emit_bytes(&[0x80, 0x7C, 0x08, HEADER_SIZE as u8, text_byte]);
            }
            _ => {
                assembler.place_label(general_label);
                return;
            }
        }
        assembler.emit_jump_if(EQUAL_CONDITION, equal_label);
        assembler.emit_jump(other_label);
        assembler.place_label(general_label);
    }

    /// The parts of a string with variables in it, for the runtime to join
    /// (its `JoinedPart`): how many, then for each 16 bytes: the address of
    /// its bytes and their length; or a slot's place after slot 0, where
    /// its variable's name is after the record's start, the name's length,
    /// and 1. The record is after every part's bytes, so the runtime may
    /// read 16 from the start of each.
    fn add_parts_record(
        &mut self,
        bytecode_program: &BytecodeProgram,
        part_items: [PartOperand; JOINED_PART_COUNT],
    ) -> u32 {
        let operand_items: Vec<ValueOperand> = part_items
            .into_iter()
            .map_while(PartOperand::find_operand)
            .collect();
        let mut name_offset = 8 + 16 * operand_items.len() as u32;
        let mut name_bytes = Vec::new();
        // (place, length, whether it is a slot).
        let record_items: Vec<(u64, u32, bool)> = operand_items
            .into_iter()
            .map(|value_operand| match value_operand {
                ValueOperand::SlotValue(slot_index) => {
                    let variable_name = if slot_index < self.frame_variable_count {
                        self.find_variable_name(slot_index).as_bytes()
                    } else {
                        b""
                    };
                    let name_place = u64::from(name_offset) << 32;
                    name_offset += variable_name.len() as u32;
                    name_bytes.extend_from_slice(variable_name);
                    (
                        name_place | u64::from(CELL_SIZE * slot_index),
                        variable_name.len() as u32,
                        true,
                    )
                }
                ValueOperand::ConstantItem(constant_index) => {
                    let mut value_buffer = ValueBuffer::default();
                    let text_bytes = format_value(
                        view_constant(&bytecode_program.constant_items[constant_index as usize]),
                        &mut value_buffer,
                        &crate::php_messages::NoticeList::default(),
                    );
                    let text_length = text_bytes.len() as u32;
                    (u64::from(self.add_constant(text_bytes)), text_length, false)
                }
                ValueOperand::ConstantValue(_) => unreachable!("a part is never a whole number"),
            })
            .collect();
        self.align_constants();
        let record_offset = self.add_constant(&(record_items.len() as u64).to_le_bytes());
        for (part_place, text_length, is_slot) in record_items {
            if is_slot {
                self.add_constant(&part_place.to_le_bytes());
            } else {
                self.add_constant_link(part_place as u32);
            }
            self.add_constant(&text_length.to_le_bytes());
            self.add_constant(&u32::from(is_slot).to_le_bytes());
        }
        self.add_constant(&name_bytes);
        record_offset
    }

    /// The names of a key's and a value's variables, for the runtime to
    /// warn that one has no value: r8 = the address of their two lengths
    /// (4 bytes each), then their bytes.
    fn emit_offset_names(&mut self, operand_items: [ValueOperand; 2]) {
        let [key_name, source_name] = operand_items.map(|value_operand| match value_operand {
            ValueOperand::SlotValue(slot_index) if slot_index < self.frame_variable_count => {
                self.find_variable_name(slot_index).as_bytes()
            }
            _ => b"",
        });
        let name_record = [
            &(key_name.len() as u32).to_le_bytes(),
            &(source_name.len() as u32).to_le_bytes(),
            key_name,
            source_name,
        ]
        .concat();
        let record_offset = self.add_constant(&name_record);
        self.code_assembler
            .emit_load_extended_address(0, record_offset);
    }

    /// The keys of a path: the instructions after the one being written.
    fn find_path_keys(
        &self,
        bytecode_program: &BytecodeProgram,
        block_index: usize,
        key_count: u32,
    ) -> Vec<Option<ValueOperand>> {
        let key_start = self.instruction_index.map_or(0, |index| index + 1);
        bytecode_program.block_items[block_index].instruction_items
            [key_start..key_start + key_count as usize]
            .iter()
            .map(|key_instruction| match key_instruction {
                CodeInstruction::PathKey { key_operand } => *key_operand,
                _ => unreachable!("a path's keys follow it"),
            })
            .collect()
    }

    /// Ends the general way of what the code does itself otherwise
    /// ([`native_arrays`]), if there is one.
    fn end_general_way(&mut self, general_label: Option<CodeLabel>) {
        if general_label.is_some() {
            // What the general way stored is not in the registers: on to
            // the next instruction's ordinary form when the quick way
            // left its value there.
            let done_label = if self.held_value.is_some() {
                self.next_label
            } else {
                self.code_assembler.create_label()
            };
            self.code_assembler.emit_jump(done_label);
            self.code_assembler.end_cold_code();
            if self.held_value.is_none() {
                self.code_assembler.place_label(done_label);
            }
        }
    }

    /// The record of a path (`nphp_change_path`) and slot 0, the last two
    /// values the runtime is given: rcx and r8. The keys are the
    /// instructions after the one being written.
    fn emit_path_record(
        &mut self,
        bytecode_program: &BytecodeProgram,
        (block_index, key_count): (usize, u32),
        source_operand: Option<ValueOperand>,
        container_operand: ValueOperand,
    ) {
        let mut operand_items = vec![source_operand];
        operand_items.extend(self.find_path_keys(bytecode_program, block_index, key_count));
        let find_operand_name = |native_compiler: &Self, value_operand| match value_operand {
            Some(ValueOperand::SlotValue(slot_index))
                if slot_index < native_compiler.frame_variable_count =>
            {
                native_compiler.find_variable_name(slot_index).to_string()
            }
            _ => String::new(),
        };
        let mut name_bytes = find_operand_name(self, Some(container_operand)).into_bytes();
        let root_length = name_bytes.len() as u32;
        let name_start = 8 + 16 * operand_items.len() as u32;
        // (place, the name's length, the kind).
        let record_items: Vec<(u64, u32, u32)> = operand_items
            .into_iter()
            .map(|value_operand| match value_operand {
                None => (0, 0, 0),
                Some(ValueOperand::SlotValue(slot_index)) => {
                    let variable_name = find_operand_name(self, value_operand);
                    let name_place = u64::from(name_start + name_bytes.len() as u32) << 32;
                    name_bytes.extend_from_slice(variable_name.as_bytes());
                    (
                        name_place | u64::from(CELL_SIZE * slot_index),
                        variable_name.len() as u32,
                        1,
                    )
                }
                Some(ValueOperand::ConstantValue(integer_value)) => (
                    u64::from(self.add_constant_cell(INTEGER_TAG, integer_value as u64)),
                    0,
                    2,
                ),
                Some(ValueOperand::ConstantItem(constant_index)) => {
                    let script_constant = bytecode_program
                        .constant_items
                        .get(constant_index as usize)
                        .unwrap_or(&ScriptConstant::NullValue);
                    (u64::from(self.find_constant_cell(script_constant)), 0, 2)
                }
            })
            .collect();
        self.align_constants();
        let record_offset = self.add_constant(&key_count.to_le_bytes());
        self.add_constant(&root_length.to_le_bytes());
        for (item_place, name_length, item_kind) in record_items {
            if item_kind == 2 {
                self.add_constant_link(item_place as u32);
            } else {
                self.add_constant(&item_place.to_le_bytes());
            }
            self.add_constant(&name_length.to_le_bytes());
            self.add_constant(&item_kind.to_le_bytes());
        }
        self.add_constant(&name_bytes);
        let first_field = find_cell_field(self.slot_base, 0);
        let assembler = &mut self.code_assembler;
        assembler.emit_load_address(RCX_REGISTER, record_offset);
        assembler.emit_load_extended_effective(0, first_field);
    }

    /// Lets go of a temporary value that was read for the last time, so
    /// that what it was put in has the only use of it.
    fn emit_moved_release(&mut self, value_operand: ValueOperand, is_moved: bool) {
        if let ValueOperand::SlotValue(slot_index) = value_operand
            && is_moved
            && !self.is_text_free(slot_index)
        {
            self.emit_held_release(slot_index, (RAX_REGISTER, RAX_REGISTER));
        }
    }

    /// `target = count(<source>)`: an array's count is read here; the
    /// runtime refuses any other value.
    fn emit_count(
        &mut self,
        bytecode_program: &BytecodeProgram,
        (block_index, line_number): (usize, u32),
        (target_slot, source_operand, is_moved): (u32, ValueOperand, bool),
        is_size_name: bool,
    ) {
        self.emit_operand_address(
            bytecode_program,
            RDI_REGISTER,
            source_operand,
            block_index,
            0,
        );
        let stub_label = self.add_runtime_stub(block_index, line_number);
        let assembler = &mut self.code_assembler;
        let refused_label = assembler.create_label();
        assembler.emit_bytes(&[0x80, 0x7F, CELL_TAG_OFFSET as u8, ARRAY_TAG]); // cmp byte [rdi+8], imm8
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, refused_label);
        assembler.emit_bytes(&[0x48, 0x8B, 0x07]); // mov rax, [rdi]
        assembler.emit_bytes(&[0x8B, 0x40, ELEMENT_COUNT_OFFSET as u8]); // mov eax, [rax+disp8]
        assembler.begin_cold_code();
        assembler.place_label(refused_label);
        assembler.emit_load_constant(RSI_REGISTER, i64::from(is_size_name));
        assembler.emit_call_address(NPHP_REFUSE_COUNT_ADDRESS);
        assembler.emit_jump(stub_label);
        assembler.end_cold_code();
        self.emit_moved_release(source_operand, is_moved);
        // The count stays in rax for an instruction that takes it from
        // there: no other way leads on from here.
        let held_value = self.plan_held_value(bytecode_program, block_index, target_slot, None);
        self.unstored_slot = held_value
            .filter(|held_value| !held_value.is_stored)
            .map(|held_value| held_value.slot_index);
        self.emit_store_slot(target_slot, RAX_REGISTER);
        self.unstored_slot = None;
        if held_value.is_some() {
            self.held_value = held_value;
        }
    }

    /// Calls a routine of the runtime that may give warnings, and gives 0,
    /// or the length of the message of why it stops the program.
    fn emit_stopping_routine(
        &mut self,
        routine_address: u64,
        block_index: usize,
        line_number: u32,
    ) {
        if !self.is_repeated() && line_number == self.current_line {
            // Where it runs once: a call of the code that looks at what the
            // routine gave, once in the program for each routine
            // ([`Self::emit_checked_routines`]).
            let place_offset = self.add_place_record(block_index, line_number);
            let assembler = &mut self.code_assembler;
            let checked_label = *self
                .checked_label_map
                .entry(routine_address)
                .or_insert_with(|| assembler.create_label());
            assembler.emit_load_extended_address(PLACE_EXTENDED_INDEX, place_offset);
            assembler.emit_call(checked_label);
            return;
        }
        let stub_label = self.add_runtime_stub(block_index, line_number);
        self.emit_value_routine(routine_address, block_index);
        let assembler = &mut self.code_assembler;
        assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
        assembler.emit_jump_if(NOT_EQUAL_CONDITION, stub_label);
    }

    /// Calls a routine of the runtime that may give warnings.
    fn emit_value_routine(&mut self, routine_address: u64, block_index: usize) {
        self.code_assembler.emit_call_address(routine_address);
        self.emit_notice_check(block_index);
    }

    /// Aligns the constant data on 8 bytes, for a record.
    fn align_constants(&mut self) {
        while !self.constant_bytes.len().is_multiple_of(8) {
            self.constant_bytes.push(0);
        }
    }

    /// Adds an 8-byte value that is an offset in the constant data, made
    /// its address when the program is written.
    fn add_constant_link(&mut self, constant_offset: u32) {
        let link_offset = self.add_constant(&u64::from(constant_offset).to_le_bytes());
        self.text_payload_offsets.push(link_offset);
    }

    /// The record of a place (`runtime/stop_reports.rs`): `line_number`
    /// in the file of the instruction being written, with the call copied
    /// there; gives its offset.
    fn add_place_record(&mut self, block_index: usize, line_number: u32) -> u32 {
        let inline_site = self.inline_site;
        let file_index = self.find_place_file(block_index);
        let mut place_flags = 0;
        if self.script_program.file_items[file_index].is_strict {
            place_flags |= STRICT_PLACE_FLAG;
        }
        if self.runs_own_function {
            place_flags |= INTERNAL_PLACE_FLAG;
        }
        let place_key = (file_index, line_number, inline_site, self.runs_own_function);
        if let Some(&place_offset) = self.place_record_map.get(&place_key) {
            return place_offset;
        }
        let inline_offset = match inline_site {
            0 => None,
            _ => Some(self.add_inline_record(block_index, inline_site)),
        };
        let site_part = self.site_part_items[file_index].clone();
        let path_offset = self.add_shared_text(site_part.as_bytes());
        self.align_constants();
        let place_offset = self.add_constant(&line_number.to_le_bytes());
        self.add_constant(&(site_part.len() as u32 | place_flags).to_le_bytes());
        match inline_offset {
            Some(inline_offset) => self.add_constant_link(inline_offset),
            None => {
                self.add_constant(&0u64.to_le_bytes());
            }
        }
        const _: () = assert!(PLACE_PATH_OFFSET == 16);
        self.add_constant_link(path_offset);
        self.place_record_map.insert(place_key, place_offset);
        place_offset
    }

    /// The record of a call copied into its caller (in the block
    /// `block_index`): its line, its function's name, where its
    /// parameters' values are.
    fn add_inline_record(&mut self, block_index: usize, inline_site: u32) -> u32 {
        let inline_call = self.inline_site_items[inline_site as usize - 1].clone();
        let function_name = self.script_program.function_items[inline_call.function_index as usize]
            .function_name
            .clone();
        // The file of the call: that of the body it is copied with, if any.
        let own_site = std::mem::replace(&mut self.inline_site, inline_call.outer_site);
        let caller_part = self.site_part_items[self.find_place_file(block_index)].clone();
        self.inline_site = own_site;
        let outer_offset = match inline_call.outer_site {
            0 => None,
            outer_site => Some(self.add_inline_record(block_index, outer_site)),
        };
        // (kind, value, whether the value is an offset in the constant
        // data, made an address).
        let null_constant = ScriptConstant::NullValue;
        let parameter_items: Vec<(u64, u64, bool)> = inline_call
            .parameter_operands
            .iter()
            .map(|&parameter_operand| match parameter_operand {
                ValueOperand::SlotValue(slot_index) => {
                    let (cell_kind, cell_value) = self.find_cell_place(slot_index);
                    (cell_kind, cell_value, false)
                }
                ValueOperand::ConstantValue(integer_value) => (2, integer_value as u64, false),
                ValueOperand::ConstantItem(constant_index) => {
                    let script_constant = self
                        .constant_item_copies
                        .get(constant_index as usize)
                        .unwrap_or(&null_constant)
                        .clone();
                    (
                        1,
                        u64::from(self.find_constant_cell(&script_constant)),
                        true,
                    )
                }
            })
            .collect();
        self.align_constants();
        let inline_offset = self.add_constant(&inline_call.call_line.to_le_bytes());
        self.add_constant(&(function_name.len() as u32).to_le_bytes());
        self.add_constant(&(parameter_items.len() as u32).to_le_bytes());
        self.add_constant(&(caller_part.len() as u32).to_le_bytes());
        // The call of call_user_func that made it: how many values it gave,
        // plus 1; 0 for none.
        let user_count = inline_call
            .user_call
            .as_ref()
            .map_or(0, |user_call| user_call.value_items.len() as u64 + 1);
        self.add_constant(&user_count.to_le_bytes());
        match outer_offset {
            Some(outer_offset) => self.add_constant_link(outer_offset),
            None => {
                self.add_constant(&0u64.to_le_bytes());
            }
        }
        for (parameter_kind, parameter_value, is_linked) in parameter_items {
            self.add_constant(&parameter_kind.to_le_bytes());
            if is_linked {
                self.add_constant_link(parameter_value as u32);
            } else {
                self.add_constant(&parameter_value.to_le_bytes());
            }
        }
        self.add_constant(function_name.as_bytes());
        self.add_constant(caller_part.as_bytes());
        if let Some(user_call) = &inline_call.user_call {
            self.add_constant(&(user_call.callback_name.len() as u32).to_le_bytes());
            self.add_constant(&user_call.callback_name);
            for (parameter_index, argument_name) in &user_call.value_items {
                self.add_constant(&parameter_index.to_le_bytes());
                self.add_constant(&(argument_name.len() as u32).to_le_bytes());
                self.add_constant(argument_name.as_bytes());
            }
        }
        inline_offset
    }

    /// The record of a call (`runtime/stop_reports.rs`): its place's
    /// record, its function's name, how many of its parameters a stack
    /// trace shows, its frame's size, and the slot of how many values the
    /// call gave (`u32::MAX`: the function keeps none, and only its
    /// parameters are shown).
    fn add_call_record(
        &mut self,
        place_offset: Option<u32>,
        function_index: u32,
        call_shape: (u32, u32, u32),
    ) -> u32 {
        let script_program = self.script_program;
        let function_name = &script_program.function_items[function_index as usize].function_name;
        self.add_named_record(place_offset, function_name, call_shape)
    }

    /// [`Self::add_call_record`] of a function of this name.
    fn add_named_record(
        &mut self,
        place_offset: Option<u32>,
        function_name: &str,
        (shown_count, frame_size, count_slot): (u32, u32, u32),
    ) -> u32 {
        self.align_constants();
        let record_offset = match place_offset {
            Some(place_offset) => {
                let record_offset = self.constant_bytes.len() as u32;
                self.add_constant_link(place_offset);
                record_offset
            }
            None => self.add_constant(&0u64.to_le_bytes()),
        };
        self.add_constant(&(function_name.len() as u32).to_le_bytes());
        self.add_constant(&shown_count.to_le_bytes());
        self.add_constant(&frame_size.to_le_bytes());
        self.add_constant(&count_slot.to_le_bytes());
        self.add_constant(function_name.as_bytes());
        record_offset
    }

    /// The record of an include: its place, its word, the file's path
    /// below the root.
    fn add_include_record(
        &mut self,
        block_index: usize,
        file_index: u32,
        include_word: &str,
    ) -> u32 {
        let place_offset = self.add_place_record(block_index, self.current_line);
        let included_part = self.site_part_items[file_index as usize].clone();
        self.align_constants();
        let record_offset = self.constant_bytes.len() as u32;
        self.add_constant_link(place_offset);
        self.add_constant(&(include_word.len() as u32).to_le_bytes());
        self.add_constant(&(included_part.len() as u32).to_le_bytes());
        self.add_constant(include_word.as_bytes());
        self.add_constant(included_part.as_bytes());
        record_offset
    }

    /// The record of `line_number` in the file that declares a function;
    /// `None` when no file of the program does.
    fn add_declared_record(&mut self, function_index: u32, line_number: u32) -> Option<u32> {
        let (file_index, _) = self
            .script_program
            .find_declared_spot(function_index as usize)?;
        let block_index = self
            .block_file_items
            .iter()
            .position(|&block_file| block_file == file_index)?;
        let saved_site = std::mem::replace(&mut self.inline_site, 0);
        let place_offset = self.add_place_record(block_index, line_number);
        self.inline_site = saved_site;
        Some(place_offset)
    }

    /// Marks the code right after a call as a place of the table of call
    /// places.
    fn add_trace_entry(&mut self, call_kind: u64, record_offset: u32) {
        let return_label = self.code_assembler.create_label();
        self.code_assembler.place_return_label(return_label);
        self.trace_entry_items
            .push((return_label, call_kind, record_offset));
    }

    fn add_error_stub(&mut self, stub_kind: StubKind) -> CodeLabel {
        let stub_label = self.code_assembler.create_label();
        self.error_stub_items.push(ErrorStub {
            stub_label,
            stub_kind,
        });
        stub_label
    }

    /// The code the stubs have in common, once in the program: a site of
    /// many files has thousands of stubs, and each held all of it.
    fn emit_shared_stubs(
        &mut self,
        error_stub_items: &[ErrorStub],
        stop_label: CodeLabel,
    ) -> SharedStubLabels {
        let assembler = &mut self.code_assembler;
        let shared_labels = SharedStubLabels {
            placed_stop: assembler.create_label(),
            print_notices: assembler.create_label(),
            print_warning: assembler.create_label(),
        };
        let has_checked = !self.checked_label_map.is_empty()
            || self.whole_items.is_some()
            || [
                self.missing_item,
                self.read_item,
                self.look_item,
                self.check_item,
            ]
            .iter()
            .any(Option::is_some);
        if error_stub_items.is_empty() && !has_checked {
            return shared_labels;
        }
        assembler.place_label(shared_labels.placed_stop);
        assembler.emit_register_operation(MOV_OPCODE, RSI_REGISTER, RAX_REGISTER);
        assembler.emit_load_memory(RDI_REGISTER, MESSAGE_FIELD);
        assembler.emit_load_extended_constant(0, 0);
        assembler.emit_register_operation(MOV_OPCODE, RCX_REGISTER, RBP_REGISTER);
        assembler.emit_jump(stop_label);
        let has_stub = |is_kind: fn(&StubKind) -> bool| {
            error_stub_items
                .iter()
                .any(|error_stub| is_kind(&error_stub.stub_kind))
        };
        if has_checked || has_stub(|stub_kind| matches!(stub_kind, StubKind::PrintNotices { .. })) {
            let stopped_label = assembler.create_label();
            assembler.place_label(shared_labels.print_notices);
            assembler.emit_push(RAX_REGISTER);
            assembler.emit_push(RDX_REGISTER);
            assembler.emit_push(RDI_REGISTER);
            assembler.emit_register_operation(MOV_OPCODE, RSI_REGISTER, RBP_REGISTER);
            assembler.emit_call_address(NPHP_PRINT_NOTICES_ADDRESS);
            assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
            assembler.emit_pop(RDI_REGISTER);
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, stopped_label);
            assembler.emit_pop(RDX_REGISTER);
            assembler.emit_pop(RAX_REGISTER);
            assembler.emit_return();
            assembler.place_label(stopped_label);
            assembler.emit_register_operation(MOV_OPCODE, RDX_REGISTER, RDI_REGISTER);
            assembler.emit_jump(shared_labels.placed_stop);
        }
        if has_stub(|stub_kind| matches!(stub_kind, StubKind::PrintWarning { .. })) {
            let stopped_label = assembler.create_label();
            assembler.place_label(shared_labels.print_warning);
            assembler.emit_push(RCX_REGISTER);
            assembler.emit_load_constant(RDX_REGISTER, E_WARNING);
            assembler.emit_bytes(&[0x49, 0x89, 0xE8]); // mov r8, rbp
            assembler.emit_call_address(NPHP_PRINT_WARNING_ADDRESS);
            assembler.emit_pop(RDX_REGISTER);
            assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, stopped_label);
            assembler.emit_return();
            assembler.place_label(stopped_label);
            assembler.emit_jump(shared_labels.placed_stop);
        }
        shared_labels
    }

    /// For each routine the code that runs once calls
    /// ([`Self::emit_stopping_routine`]): the call, then what each place
    /// does with what it gave: its warnings are printed, its error stops
    /// the script, both at the place r11 has the record of. The rest of
    /// what it gave stays in rdx.
    fn emit_checked_routines(&mut self, shared_labels: &SharedStubLabels) {
        for (routine_address, checked_label) in std::mem::take(&mut self.checked_label_map) {
            let assembler = &mut self.code_assembler;
            let noticed_label = assembler.create_label();
            let printed_label = assembler.create_label();
            let stopped_label = assembler.create_label();
            assembler.place_label(checked_label);
            assembler.emit_push_extended(PLACE_EXTENDED_INDEX);
            assembler.emit_call_address(routine_address);
            assembler.emit_compare_memory_constant(PENDING_FIELD, 0);
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, noticed_label);
            assembler.place_label(printed_label);
            assembler.emit_pop(RDI_REGISTER);
            assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
            assembler.emit_jump_if(NOT_EQUAL_CONDITION, stopped_label);
            assembler.emit_return();
            assembler.place_label(noticed_label);
            assembler.emit_stack_operation(0x8B, RDI_REGISTER, 0);
            assembler.emit_call(shared_labels.print_notices);
            assembler.emit_jump(printed_label);
            assembler.place_label(stopped_label);
            assembler.emit_register_operation(MOV_OPCODE, RDX_REGISTER, RDI_REGISTER);
            assembler.emit_jump(shared_labels.placed_stop);
        }
        let assembler = &mut self.code_assembler;
        if let Some(look_label) = self.look_item {
            emit_look_routine(assembler, look_label, shared_labels.print_notices);
        }
        if let Some(check_label) = self.check_item {
            emit_check_routine(
                assembler,
                check_label,
                shared_labels.print_notices,
                shared_labels.placed_stop,
            );
        }
        if self.missing_item.is_some() || self.read_item.is_some() {
            let missing_label = self
                .missing_item
                .unwrap_or_else(|| assembler.create_label());
            emit_missing_routine(assembler, missing_label, shared_labels.print_notices);
            if let Some(read_label) = self.read_item {
                emit_read_routine(assembler, read_label, missing_label);
            }
        }
        if let Some([left_label, right_label]) = self.whole_items {
            emit_whole_routine(assembler, left_label, RAX_REGISTER);
            emit_whole_routine(assembler, right_label, RCX_REGISTER);
        }
        if let Some(release_label) = self.release_item {
            emit_release_routine(assembler, release_label);
        }
    }

    /// The code of every error, after all the files' code, out of the way
    /// of the code that runs.
    fn emit_error_stubs(&mut self) {
        let stop_label = self.find_label(self.runtime_labels.report_stop);
        let mut error_stub_items = std::mem::take(&mut self.error_stub_items);
        let shared_labels = self.emit_shared_stubs(&error_stub_items, stop_label);
        self.emit_checked_routines(&shared_labels);
        // The errors routines wrote, by the place's record: a line of the
        // script has many jumps to its one.
        let mut placed_stop_items: Vec<(u32, CodeLabel)> = Vec::new();
        error_stub_items.retain(|error_stub| match error_stub.stub_kind {
            StubKind::StopReport {
                message_item: None,
                message_flags: 0,
                place_offset,
            } => {
                placed_stop_items.push((place_offset, error_stub.stub_label));
                false
            }
            _ => true,
        });
        placed_stop_items.sort_by_key(|&(place_offset, _)| place_offset);
        for same_place_items in placed_stop_items.chunk_by(|left, right| left.0 == right.0) {
            let assembler = &mut self.code_assembler;
            for &(_, stub_label) in same_place_items {
                assembler.place_label(stub_label);
            }
            emit_placed_stop(assembler, same_place_items[0].0, shared_labels.placed_stop);
        }
        // For the code that runs once: the routine that lets go of the value
        // in the cell rdi points to, by the registers it keeps.
        let mut release_label_map: BTreeMap<((RegisterCode, RegisterCode), bool), CodeLabel> =
            BTreeMap::new();
        for error_stub in error_stub_items {
            let assembler = &mut self.code_assembler;
            assembler.place_label(error_stub.stub_label);
            match error_stub.stub_kind {
                StubKind::StopReport {
                    message_item,
                    message_flags,
                    place_offset,
                } => {
                    match message_item {
                        Some((message_offset, message_length)) => {
                            assembler.emit_load_address(RDI_REGISTER, message_offset);
                            assembler.emit_load_constant(RSI_REGISTER, i64::from(message_length));
                        }
                        None => {
                            assembler.emit_register_operation(
                                MOV_OPCODE,
                                RSI_REGISTER,
                                RAX_REGISTER,
                            );
                            // The field holds where the message is.
                            assembler.emit_load_memory(RDI_REGISTER, MESSAGE_FIELD);
                        }
                    }
                    assembler.emit_load_extended_constant(0, message_flags);
                    assembler.emit_load_address(RDX_REGISTER, place_offset);
                    assembler.emit_register_operation(MOV_OPCODE, RCX_REGISTER, RBP_REGISTER);
                    assembler.emit_jump(stop_label);
                }
                StubKind::FramesStop {
                    call_failure,
                    name_offset,
                    name_length,
                    place_offset,
                } => {
                    // On a stack aligned for the call: the script stops.
                    assembler.emit_bytes(&[0x48, 0x83, 0xE4, 0xF0]); // and rsp, -16
                    assembler.emit_load_constant(RDI_REGISTER, call_failure as i64);
                    assembler.emit_load_address(RSI_REGISTER, name_offset);
                    assembler.emit_load_constant(RDX_REGISTER, i64::from(name_length));
                    assembler.emit_call_address(NPHP_WRITE_FRAMES_STOP_ADDRESS);
                    emit_placed_stop(assembler, place_offset, shared_labels.placed_stop);
                }
                StubKind::TimeStop {
                    place_offset,
                    return_label,
                } => {
                    // Not the time limit: the loop goes on.
                    assembler.emit_compare_byte_zero(TIME_PENDING_FIELD);
                    assembler.emit_jump_if(EQUAL_CONDITION, return_label);
                    // On a stack aligned for the call: the script stops.
                    assembler.emit_bytes(&[0x48, 0x83, 0xE4, 0xF0]); // and rsp, -16
                    assembler.emit_call_address(NPHP_WRITE_TIME_STOP_ADDRESS);
                    emit_placed_stop(assembler, place_offset, shared_labels.placed_stop);
                }
                StubKind::PrintNotices {
                    place_offset,
                    return_label,
                } => {
                    assembler.emit_load_address(RDI_REGISTER, place_offset);
                    assembler.emit_call(shared_labels.print_notices);
                    assembler.emit_jump(return_label);
                }
                StubKind::PrintWarning {
                    message_offset,
                    message_length,
                    place_offset,
                    return_label,
                } => {
                    assembler.emit_load_address(RDI_REGISTER, message_offset);
                    assembler.emit_load_constant(RSI_REGISTER, i64::from(message_length));
                    assembler.emit_load_address(RCX_REGISTER, place_offset);
                    assembler.emit_call(shared_labels.print_warning);
                    assembler.emit_jump(return_label);
                }
                StubKind::ReleaseString {
                    cell_field,
                    kept_registers,
                    return_label,
                    is_single,
                    is_array: _,
                } if (is_single || self.shares_variables)
                    && ![kept_registers.0, kept_registers.1].contains(&RDI_REGISTER) =>
                {
                    let release_label = *release_label_map
                        .entry((kept_registers, is_single))
                        .or_insert_with(|| assembler.create_label());
                    assembler.emit_load_effective(RDI_REGISTER, cell_field);
                    assembler.emit_call(release_label);
                    assembler.emit_jump(return_label);
                }
                StubKind::SettleReference {
                    cell_field,
                    shared_label,
                    return_label,
                } => {
                    const _: () = assert!(crate::reference_blocks::HELD_VALUE_OFFSET == 8);
                    assembler.emit_load_memory(RAX_REGISTER, cell_field);
                    assembler.emit_bytes(&[0x83, 0x38, 0x01]); // cmp dword [rax], 1
                    assembler.emit_jump_if(NOT_EQUAL_CONDITION, shared_label);
                    // The block is freed with `null` in it.
                    assembler.emit_bytes(&[0xFF, 0x70, 0x08]); // push qword [rax + 8]
                    assembler.emit_bytes(&[0xFF, 0x70, 0x10]); // push qword [rax + 16]
                    assembler.emit_bytes(&[0xC6, 0x40, 0x10, NULL_TAG]); // mov byte [rax + 16], NULL_TAG
                    assembler.emit_load_effective(RDI_REGISTER, cell_field);
                    assembler.emit_call_address(NPHP_RELEASE_CELL_ADDRESS);
                    assembler.emit_pop(RCX_REGISTER);
                    assembler.emit_pop(RAX_REGISTER);
                    assembler.emit_store_memory(cell_field, RAX_REGISTER);
                    assembler.emit_store_memory(cell_field + CELL_TAG_OFFSET, RCX_REGISTER);
                    assembler.emit_jump(return_label);
                }
                StubKind::ReleaseString {
                    cell_field,
                    kept_registers: (first_register, second_register),
                    return_label,
                    is_single: _,
                    is_array,
                } => {
                    // A string or an array that is never freed (one
                    // written in the script, a constant's) has no count
                    // to lower: the slot is emptied here, with no call.
                    let counted_label = assembler.create_label();
                    let emptied_label = assembler.create_label();
                    let other_label = assembler.create_label();
                    // The value to store may be in rdi (a quotient is).
                    let text_register = if [first_register, second_register].contains(&RDI_REGISTER)
                    {
                        RSI_REGISTER
                    } else {
                        RDI_REGISTER
                    };
                    debug_assert!(![first_register, second_register].contains(&text_register));
                    assembler.emit_load_memory(text_register, cell_field);
                    if is_array {
                        emit_shared_check(assembler, text_register, emptied_label);
                        assembler.emit_jump(counted_label);
                    } else {
                        assembler.emit_jump_if(NOT_EQUAL_CONDITION, other_label);
                        // A string something else holds too is counted once
                        // less here: only the last holder calls, to free it.
                        assembler.emit_bytes(&[0x48, 0x83, 0x38 | text_register, 0x01]); // cmp qword [text_register], 1
                        assembler.emit_jump_if(EQUAL_CONDITION, counted_label);
                        const _: () = assert!(STATIC_COUNT == u64::MAX);
                        assembler.emit_bytes(&[0x48, 0x83, 0x38 | text_register, 0xFF]); // cmp qword [text_register], -1
                        assembler.emit_jump_if(EQUAL_CONDITION, emptied_label);
                        assembler.emit_bytes(&[0x48, 0xFF, 0x08 | text_register]); // dec qword [text_register]
                    }
                    assembler.place_label(emptied_label);
                    assembler.emit_store_tag(cell_field + CELL_TAG_OFFSET, UNSET_TAG);
                    assembler.emit_jump(return_label);
                    if !is_array {
                        assembler.place_label(other_label);
                        let array_label = assembler.create_label();
                        assembler.emit_compare_byte(cell_field + CELL_TAG_OFFSET, ARRAY_TAG);
                        if self.shares_variables {
                            assembler.emit_jump_if(EQUAL_CONDITION, array_label);
                            // A reference something else holds too.
                            assembler.emit_compare_byte(
                                cell_field + CELL_TAG_OFFSET,
                                crate::native_layout::REFERENCE_TAG,
                            );
                            assembler.emit_jump_if(NOT_EQUAL_CONDITION, counted_label);
                            assembler.emit_bytes(&[0x83, 0x38 | text_register, 0x01]); // cmp dword [text_register], 1
                            assembler.emit_jump_if(EQUAL_CONDITION, counted_label);
                            assembler.emit_bytes(&[0xFF, 0x08 | text_register]); // dec dword [text_register]
                            assembler.emit_jump(emptied_label);
                            assembler.place_label(array_label);
                        } else {
                            assembler.emit_jump_if(ABOVE_CONDITION, counted_label);
                        }
                        emit_shared_check(assembler, text_register, emptied_label);
                    }
                    assembler.place_label(counted_label);
                    emit_cell_release(
                        assembler,
                        Some(cell_field),
                        (first_register, second_register),
                    );
                    assembler.emit_jump(return_label);
                }
            }
        }
        for ((kept_registers, is_single), release_label) in release_label_map {
            let assembler = &mut self.code_assembler;
            assembler.place_label(release_label);
            if !is_single {
                emit_quick_release(assembler);
            }
            emit_cell_release(assembler, None, kept_registers);
            assembler.emit_return();
        }
    }
}

/// On to `emptied_label` for an array the program never frees, whose block
/// is in a register: it has no count to lower.
fn emit_shared_check(
    assembler: &mut CodeAssembler,
    array_register: RegisterCode,
    emptied_label: CodeLabel,
) {
    assembler.emit_bytes(&[0x83, 0x38 | array_register, 0xFF]); // cmp dword [array_register], -1
    assembler.emit_jump_if(EQUAL_CONDITION, emptied_label);
}

/// The start of the routine that lets go of the value in the cell rdi points
/// to: a value with more holders, or one that is never freed, takes no call
/// of the runtime. It changes r11 alone.
fn emit_quick_release(assembler: &mut CodeAssembler) {
    let last_label = assembler.create_label();
    let emptied_label = assembler.create_label();
    let other_label = assembler.create_label();
    let array_label = assembler.create_label();
    assembler.emit_bytes(&[0x4C, 0x8B, 0x1F]); // mov r11, [rdi]
    assembler.emit_bytes(&[0x80, 0x7F, CELL_TAG_OFFSET as u8, TEXT_TAG]); // cmp byte [rdi+8], imm8
    assembler.emit_jump_if(NOT_EQUAL_CONDITION, other_label);
    assembler.emit_bytes(&[0x49, 0x83, 0x3B, 0x01]); // cmp qword [r11], 1
    assembler.emit_jump_if(EQUAL_CONDITION, last_label);
    const _: () = assert!(STATIC_COUNT == u64::MAX);
    assembler.emit_bytes(&[0x49, 0x83, 0x3B, 0xFF]); // cmp qword [r11], -1
    assembler.emit_jump_if(EQUAL_CONDITION, emptied_label);
    assembler.emit_bytes(&[0x49, 0xFF, 0x0B]); // dec qword [r11]
    assembler.place_label(emptied_label);
    assembler.emit_bytes(&[0x48, 0xC7, 0x47, CELL_TAG_OFFSET as u8]); // mov qword [rdi+8], imm32
    assembler.emit_bytes(&u32::from(UNSET_TAG).to_le_bytes());
    assembler.emit_return();
    assembler.place_label(other_label);
    assembler.emit_bytes(&[0x80, 0x7F, CELL_TAG_OFFSET as u8, ARRAY_TAG]); // cmp byte [rdi+8], imm8
    assembler.emit_jump_if(EQUAL_CONDITION, array_label);
    let reference_tag = crate::native_layout::REFERENCE_TAG;
    assembler.emit_bytes(&[0x80, 0x7F, CELL_TAG_OFFSET as u8, reference_tag]); // cmp byte [rdi+8], imm8
    assembler.emit_jump_if(NOT_EQUAL_CONDITION, last_label);
    assembler.emit_bytes(&[0x41, 0x83, 0x3B, 0x01]); // cmp dword [r11], 1
    assembler.emit_jump_if(EQUAL_CONDITION, last_label);
    assembler.emit_bytes(&[0x41, 0xFF, 0x0B]); // dec dword [r11]
    assembler.emit_jump(emptied_label);
    assembler.place_label(array_label);
    assembler.emit_bytes(&[0x41, 0x83, 0x3B, 0xFF]); // cmp dword [r11], -1
    assembler.emit_jump_if(EQUAL_CONDITION, emptied_label);
    assembler.place_label(last_label);
}

/// Lets go of the value in the cell at `cell_field`, or in the one rdi
/// points to, with a call that keeps two registers (one may be twice).
fn emit_cell_release(
    assembler: &mut CodeAssembler,
    cell_field: Option<u32>,
    (first_register, second_register): (RegisterCode, RegisterCode),
) {
    assembler.emit_push(first_register);
    assembler.emit_push(second_register);
    if let Some(cell_field) = cell_field {
        assembler.emit_load_effective(RDI_REGISTER, cell_field);
    }
    assembler.emit_call_address(NPHP_RELEASE_CELL_ADDRESS);
    assembler.emit_pop(second_register);
    assembler.emit_pop(first_register);
    if first_register == RAX_REGISTER {
        // A float's bits may be in xmm0 too, for the next instruction
        // (`held_float`).
        assembler.emit_float_from_bits(0, RAX_REGISTER);
    }
}

/// The warnings a routine of the runtime gave, if any, printed at the
/// place whose record is at rdi: a routine code that runs once calls, which
/// keeps rax and rdx.
fn emit_look_routine(
    assembler: &mut CodeAssembler,
    look_label: CodeLabel,
    notices_label: CodeLabel,
) {
    assembler.place_label(look_label);
    assembler.emit_compare_memory_constant(PENDING_FIELD, 0);
    assembler.emit_jump_if(NOT_EQUAL_CONDITION, notices_label);
    assembler.emit_return();
}

/// [`emit_look_routine`], then the script stops if rax, what the runtime's
/// routine gave, is the length of an error's message, not 0.
fn emit_check_routine(
    assembler: &mut CodeAssembler,
    check_label: CodeLabel,
    notices_label: CodeLabel,
    stopped_label: CodeLabel,
) {
    let pending_label = assembler.create_label();
    let printed_label = assembler.create_label();
    let failed_label = assembler.create_label();
    assembler.place_label(check_label);
    assembler.emit_compare_memory_constant(PENDING_FIELD, 0);
    assembler.emit_jump_if(NOT_EQUAL_CONDITION, pending_label);
    assembler.place_label(printed_label);
    assembler.emit_register_operation(TEST_OPCODE, RAX_REGISTER, RAX_REGISTER);
    assembler.emit_jump_if(NOT_EQUAL_CONDITION, failed_label);
    assembler.emit_return();
    assembler.place_label(pending_label);
    // With the address it goes back to, 16 bytes: the stack is aligned as
    // it is where a stub calls this.
    assembler.emit_push(RDI_REGISTER);
    assembler.emit_call(notices_label);
    assembler.emit_pop(RDI_REGISTER);
    assembler.emit_jump(printed_label);
    assembler.place_label(failed_label);
    assembler.emit_pop(RCX_REGISTER);
    assembler.emit_register_operation(MOV_OPCODE, RDX_REGISTER, RDI_REGISTER);
    assembler.emit_jump(stopped_label);
}

/// Loads the value of the cell at rdx: a whole number, or a boolean as 0 or
/// 1. The flags then say "above" for a value of any other type.
fn emit_whole_routine(
    assembler: &mut CodeAssembler,
    load_label: CodeLabel,
    register_code: RegisterCode,
) {
    const _: () = assert!(TRUE_TAG == FALSE_TAG + 1);
    let integer_label = assembler.create_label();
    assembler.place_label(load_label);
    // movzx <register>, byte [rdx + 8]
    assembler.emit_bytes(&[0x0F, 0xB6, 0x42 | register_code << 3, CELL_TAG_OFFSET as u8]);
    assembler.emit_compare_constant(register_code, i32::from(INTEGER_TAG));
    assembler.emit_jump_if(EQUAL_CONDITION, integer_label);
    assembler.emit_add_small(register_code, -(FALSE_TAG as i8));
    assembler.emit_compare_constant(register_code, 1);
    assembler.emit_return();
    // The flags are those of "equal".
    assembler.place_label(integer_label);
    assembler.emit_bytes(&[0x48, 0x8B, 0x02 | register_code << 3]); // mov <register>, [rdx]
    assembler.emit_return();
}

/// `$name` of a variable used with `&`, in code that runs once: from the
/// variable's slot at rsi into the slot at rdi. r11 has the address of the
/// record of [`NativeCompiler::add_read_record`].
fn emit_read_routine(
    assembler: &mut CodeAssembler,
    read_label: CodeLabel,
    missing_label: CodeLabel,
) {
    assembler.place_label(read_label);
    assembler.emit_bytes(&[0x80, 0x7E, CELL_TAG_OFFSET as u8, UNSET_TAG]); // cmp byte [rsi+8], imm8
    assembler.emit_jump_if(EQUAL_CONDITION, missing_label);
    assembler.emit_load_constant(RDX_REGISTER, 0);
    assembler.emit_call_address(NPHP_READ_SHARED_ADDRESS);
    assembler.emit_return();
}

/// The slot at rdi is `null`, for a variable that has no value: its warning
/// is given at the place, both of the record at r11
/// ([`NativeCompiler::add_read_record`]).
fn emit_missing_routine(
    assembler: &mut CodeAssembler,
    missing_label: CodeLabel,
    notices_label: CodeLabel,
) {
    let printed_label = assembler.create_label();
    assembler.place_label(missing_label);
    assembler.emit_push(RDI_REGISTER);
    // Both offsets are from the start of the constant data.
    assembler.emit_load_address(RCX_REGISTER, 0);
    assembler.emit_bytes(&[0x41, 0x8B, 0x33]); // mov esi, [r11]
    assembler.emit_bytes(&[0x41, 0x8B, 0x53, 0x04]); // mov edx, [r11 + 4]
    assembler.emit_bytes(&[0x41, 0x8B, 0x43, 0x08]); // mov eax, [r11 + 8]
    assembler.emit_bytes(&[0x48, 0x01, 0xCE]); // add rsi, rcx
    assembler.emit_bytes(&[0x48, 0x01, 0xC8]); // add rax, rcx
    assembler.emit_push(RAX_REGISTER);
    assembler.emit_load_constant(RDI_REGISTER, E_WARNING);
    assembler.emit_call_address(NPHP_GIVE_NOTICE_ADDRESS);
    assembler.emit_pop(RDI_REGISTER);
    assembler.emit_compare_memory_constant(PENDING_FIELD, 0);
    assembler.emit_jump_if(EQUAL_CONDITION, printed_label);
    // The stack is aligned as it is where a stub calls this.
    assembler.emit_call(notices_label);
    assembler.place_label(printed_label);
    // An error handler still finds what the slot held.
    assembler.emit_pop(RDI_REGISTER);
    assembler.emit_push(RDI_REGISTER);
    assembler.emit_call_address(NPHP_RELEASE_CELL_ADDRESS);
    assembler.emit_pop(RDI_REGISTER);
    assembler.emit_load_constant(RAX_REGISTER, i64::from(NULL_TAG));
    assembler.emit_base_operation(
        native_arrays::STORE_WORD,
        RAX_REGISTER,
        RDI_REGISTER,
        CELL_TAG_OFFSET as u8,
    );
    assembler.emit_return();
}

/// Lets go of what the slot at rdi holds: a routine the stubs of code that
/// runs once call ([`StubKind::ReleaseString`]). It keeps every register a
/// value to store may be in.
fn emit_release_routine(assembler: &mut CodeAssembler, release_label: CodeLabel) {
    const KEPT_REGISTERS: [RegisterCode; 4] =
        [RAX_REGISTER, RCX_REGISTER, RDX_REGISTER, RSI_REGISTER];
    assembler.place_label(release_label);
    for kept_register in KEPT_REGISTERS {
        assembler.emit_push(kept_register);
    }
    assembler.emit_call_address(NPHP_RELEASE_CELL_ADDRESS);
    for kept_register in KEPT_REGISTERS.into_iter().rev() {
        assembler.emit_pop(kept_register);
    }
    // A float's bits may be in xmm0 too, for the next instruction
    // (`held_float`).
    assembler.emit_float_from_bits(0, RAX_REGISTER);
    assembler.emit_return();
}

/// An error a routine of the runtime wrote (rax: its message's length),
/// reported at the place's record, in this frame, by the code at
/// `placed_label` ([`SharedStubLabels::placed_stop`]).
fn emit_placed_stop(assembler: &mut CodeAssembler, place_offset: u32, placed_label: CodeLabel) {
    assembler.emit_load_address(RDX_REGISTER, place_offset);
    assembler.emit_jump(placed_label);
}

/// A message for the runtime's report: the kind's byte, the message, then
/// a 0 byte and the frame of PHP's function that failed, if any.
fn create_stop_message(stop_kind: u8, error_message: &str, frame_text: &str) -> Vec<u8> {
    let mut message_bytes = vec![stop_kind];
    message_bytes.extend_from_slice(error_message.as_bytes());
    if !frame_text.is_empty() {
        message_bytes.push(0);
        message_bytes.extend_from_slice(frame_text.as_bytes());
    }
    message_bytes
}

/// For each file, by index, its mark among the program's marks of the
/// files that ran: one for each canonical path.
fn find_include_places(script_program: &ScriptProgram) -> Vec<u32> {
    let mut place_map: HashMap<&str, u32> = HashMap::new();
    script_program
        .file_items
        .iter()
        .map(|script_file| {
            let place_count = place_map.len() as u32;
            *place_map
                .entry(script_file.canonical_path.as_str())
                .or_insert(place_count)
        })
        .collect()
}

/// The table of the canonical paths of the files a program carries, by
/// their marks (`ProgramLinks` in `runtime/eval_glue.rs`): how many, 4
/// unused bytes, then for each where its bytes are from the table's start
/// and their length; the bytes follow.
fn create_include_table(site_part_items: &[String], include_place_items: &[u32]) -> Vec<u8> {
    let place_count = include_place_items.iter().copied().max().unwrap_or(0) as usize + 1;
    let mut place_paths: Vec<&str> = vec![""; place_count];
    for (site_part, &include_place) in site_part_items.iter().zip(include_place_items) {
        place_paths[include_place as usize] = site_part;
    }
    let mut table_bytes = Vec::new();
    table_bytes.extend_from_slice(&(place_count as u32).to_le_bytes());
    table_bytes.extend_from_slice(&0u32.to_le_bytes());
    let mut path_bytes = Vec::new();
    let paths_start = 8 + 8 * place_count;
    for place_path in place_paths {
        table_bytes.extend_from_slice(&((paths_start + path_bytes.len()) as u32).to_le_bytes());
        table_bytes.extend_from_slice(&(place_path.len() as u32).to_le_bytes());
        path_bytes.extend_from_slice(place_path.as_bytes());
    }
    table_bytes.extend_from_slice(&path_bytes);
    table_bytes
}

/// The part of a file's path (with every link followed) below the site's
/// root: `lib/part.php` for `/build/site/lib/part.php` and the root
/// `/build/site`, empty for the root itself, and the full path for a
/// file outside the root, which the program keeps as it is.
pub fn find_site_part(canonical_path: &str, site_root: &str) -> String {
    if canonical_path == site_root {
        return String::new();
    }
    let root_prefix = if site_root.ends_with('/') {
        site_root.to_string()
    } else {
        format!("{site_root}/")
    };
    match canonical_path.strip_prefix(&root_prefix) {
        Some(site_part) => site_part.to_string(),
        None => canonical_path.to_string(),
    }
}

/// Marks the path in the closures' names (`{closure:/site/file.php:3}`),
/// which a report writes with the root of the place the program runs in.
fn mark_closure_names(script_program: &mut ScriptProgram, site_root: &str) {
    for function_index in 0..script_program.function_items.len() {
        if !script_program.function_items[function_index].is_unnamed {
            continue;
        }
        let Some((file_index, _)) = script_program.find_declared_spot(function_index) else {
            continue;
        };
        let canonical_path = &script_program.file_items[file_index].canonical_path;
        let site_part = find_site_part(canonical_path, site_root);
        let written_head = format!("{{closure:{canonical_path}:");
        let marked_head = format!("{{closure:{PATH_START}{site_part}{PATH_END}:");
        let script_function = &mut script_program.function_items[function_index];
        script_function.function_name =
            script_function
                .function_name
                .replacen(&written_head, &marked_head, 1);
    }
}

/// The parts below the site's root of the texts `__FILE__` and
/// `__DIR__` give, for `nphp_make_place_texts` (`runtime/site_places.rs`):
/// how many, 4 unused bytes, then for each where its bytes are from the
/// table's start, their length, the length of the text joined to the
/// path (which follows its part) and 4 unused bytes; the bytes follow.
/// Empty when there are none.
fn create_place_table(place_path_items: &[PlaceItem], site_root: &str) -> Vec<u8> {
    if place_path_items.is_empty() {
        return Vec::new();
    }
    let mut table_bytes = Vec::new();
    table_bytes.extend_from_slice(&(place_path_items.len() as u32).to_le_bytes());
    table_bytes.extend_from_slice(&0u32.to_le_bytes());
    let parts_start = 8 + 16 * place_path_items.len();
    let mut part_bytes = Vec::new();
    for place_item in place_path_items {
        let site_part = find_site_part(&place_item.place_text, site_root);
        table_bytes.extend_from_slice(&((parts_start + part_bytes.len()) as u32).to_le_bytes());
        table_bytes.extend_from_slice(&(site_part.len() as u32).to_le_bytes());
        table_bytes.extend_from_slice(&(place_item.added_bytes.len() as u32).to_le_bytes());
        table_bytes.extend_from_slice(&0u32.to_le_bytes());
        part_bytes.extend_from_slice(site_part.as_bytes());
        part_bytes.extend_from_slice(&place_item.added_bytes);
    }
    table_bytes.extend_from_slice(&part_bytes);
    table_bytes
}

/// Where an `eval` is, for the piece for `eval` (`EvalSite` in
/// `runtime/eval_glue.rs`): the line, the lengths of the file's name and
/// path, 4 unused bytes, then their bytes.
fn create_eval_site(file_name: &str, file_path: &str, line_number: u32) -> Vec<u8> {
    let mut site_bytes = Vec::with_capacity(16 + file_name.len() + file_path.len());
    site_bytes.extend_from_slice(&line_number.to_le_bytes());
    site_bytes.extend_from_slice(&(file_name.len() as u32).to_le_bytes());
    site_bytes.extend_from_slice(&(file_path.len() as u32).to_le_bytes());
    site_bytes.extend_from_slice(&0u32.to_le_bytes());
    site_bytes.extend_from_slice(file_name.as_bytes());
    site_bytes.extend_from_slice(file_path.as_bytes());
    site_bytes
}

/// The table of the script's functions that have a body, for a
/// function found by name (`runtime/function_names.rs`): how many, how
/// many of them are the script's, the filter of the others' names
/// ([`crate::native_layout::FUNCTION_FILTER_SIZE`]), then for each where its name (in lower case) is
/// from the table's start, the name's length, the function's number (the
/// places are in its order), 1 when it is on from the start (and, above
/// that bit, the place of the function that is listed at this one's place:
/// they are listed in the order they are declared), and where its record
/// is; then the names' bytes; then a record for each: the line it is
/// declared at (for PHP's "previously declared in"), the lengths of its
/// file's part below the site's root and of its name, how many parameters
/// it has and how many have no default value; the part, the name as
/// written, and each parameter's line, its name's length and its name.
fn create_function_table(
    script_program: &ScriptProgram,
    bytecode_program: &BytecodeProgram,
    site_part_items: &[String],
    carried_extensions: &CarriedExtensions,
) -> Vec<u8> {
    let function_index_items: Vec<u32> = (0..bytecode_program.function_block_items.len() as u32)
        .filter(|&function_index| find_frame_size(bytecode_program, function_index).is_some())
        .filter(|&function_index| {
            // One whose name PHP has can't be declared: the name is PHP's.
            let script_function = &script_program.function_items[function_index as usize];
            !(script_function.is_contested && is_php_function(&script_function.function_name))
        })
        .collect();
    let mut table_bytes = Vec::new();
    let entry_count = function_index_items.len() + carried_extensions.count_functions();
    table_bytes.extend_from_slice(&(entry_count as u32).to_le_bytes());
    table_bytes.extend_from_slice(&(function_index_items.len() as u32).to_le_bytes());
    let mut name_filter = [0u8; FUNCTION_FILTER_SIZE];
    for (_, function_facts) in carried_extensions.list_functions() {
        let name_bit = NameFilter::find_name_bit(function_facts.function_name.as_bytes())
            % (8 * FUNCTION_FILTER_SIZE);
        name_filter[name_bit / 8] |= 1 << (name_bit % 8);
    }
    table_bytes.extend_from_slice(&name_filter);
    let mut name_bytes = Vec::new();
    let names_start = FUNCTION_ENTRIES_START + FUNCTION_ENTRY_SIZE * entry_count;
    for &function_index in &function_index_items {
        let lower_name = script_program.function_items[function_index as usize]
            .function_name
            .to_ascii_lowercase();
        table_bytes.extend_from_slice(&((names_start + name_bytes.len()) as u32).to_le_bytes());
        // No name finds a closure's function.
        let is_unnamed = script_program.function_items[function_index as usize].is_unnamed;
        let found_length = match is_unnamed {
            true => HIDDEN_NAME_LENGTH,
            false => lower_name.len() as u32,
        };
        table_bytes.extend_from_slice(&found_length.to_le_bytes());
        table_bytes.extend_from_slice(&function_index.to_le_bytes());
        let is_on = bytecode_program.function_start_items[function_index as usize];
        table_bytes.extend_from_slice(&u32::from(is_on).to_le_bytes());
        // Where its record is, written once the names are in.
        table_bytes.extend_from_slice(&0u32.to_le_bytes());
        name_bytes.extend_from_slice(lower_name.as_bytes());
    }
    // The order the functions are listed in: the place of the first one's
    // entry is above the first entry's flag, the second one's above the
    // second entry's, and so on.
    let mut is_listed_items = vec![false; function_index_items.len()];
    let mut listed_entries = Vec::with_capacity(function_index_items.len());
    for function_index in script_program.list_declared_order() {
        if let Ok(entry_index) = function_index_items.binary_search(&(function_index as u32))
            && !core::mem::replace(&mut is_listed_items[entry_index], true)
        {
            listed_entries.push(entry_index);
        }
    }
    // Each entry is listed once, whatever the order knows.
    listed_entries.extend(
        (0..function_index_items.len()).filter(|&entry_index| !is_listed_items[entry_index]),
    );
    for (listed_rank, entry_index) in listed_entries.into_iter().enumerate() {
        let flag_bytes = &mut table_bytes
            [FUNCTION_ENTRIES_START + FUNCTION_ENTRY_SIZE * listed_rank + 12..][..4];
        let entry_flag =
            u32::from_le_bytes([flag_bytes[0], flag_bytes[1], flag_bytes[2], flag_bytes[3]]);
        flag_bytes.copy_from_slice(&(entry_flag | (entry_index as u32) << 1).to_le_bytes());
    }
    // The extensions' functions, after the script's.
    for (function_number, function_facts) in carried_extensions.list_functions() {
        for entry_field in [
            (names_start + name_bytes.len()) as u32,
            function_facts.function_name.len() as u32,
            function_number,
            // On from the start, and with no place among the script's.
            u32::MAX,
            0,
        ] {
            table_bytes.extend_from_slice(&entry_field.to_le_bytes());
        }
        name_bytes.extend_from_slice(function_facts.function_name.as_bytes());
    }
    table_bytes.extend_from_slice(&name_bytes);
    for (entry_index, &function_index) in function_index_items.iter().enumerate() {
        let record_start = table_bytes.len() as u32;
        table_bytes[FUNCTION_ENTRIES_START + FUNCTION_ENTRY_SIZE * entry_index + 16..][..4]
            .copy_from_slice(&record_start.to_le_bytes());
        let (file_index, declared_line) = script_program
            .find_declared_spot(function_index as usize)
            .unwrap_or((0, 0));
        let site_part = &site_part_items[file_index];
        let script_function = &script_program.function_items[function_index as usize];
        let function_name = &script_function.function_name;
        let parameter_lines: Vec<u32> = script_function
            .function_body
            .iter()
            .flat_map(|function_body| &function_body.parameter_items)
            .map(|function_parameter| function_parameter.line_number)
            .collect();
        let sharing_flags = script_function
            .function_body
            .as_ref()
            .map_or(0, |function_body| {
                (u32::from(function_body.is_rest_reference) * SHARED_REST_FLAG)
                    | (u32::from(function_body.gives_reference) * SHARED_RESULT_FLAG)
            });
        let parameter_flags = script_function
            .function_body
            .iter()
            .flat_map(|function_body| &function_body.parameter_items)
            .map(|function_parameter| {
                u32::from(function_parameter.is_reference) * SHARED_PARAMETER_FLAG
            });
        let required_count = script_function
            .function_body
            .as_ref()
            .map_or(0, |function_body| function_body.count_required());
        for record_field in [
            declared_line,
            site_part.len() as u32,
            function_name.len() as u32,
            parameter_lines.len() as u32,
            required_count as u32 | sharing_flags,
        ] {
            table_bytes.extend_from_slice(&record_field.to_le_bytes());
        }
        table_bytes.extend_from_slice(site_part.as_bytes());
        table_bytes.extend_from_slice(function_name.as_bytes());
        let parameter_names = script_function
            .function_body
            .iter()
            .flat_map(|function_body| function_body.list_parameter_names());
        for ((parameter_name, parameter_line), parameter_flag) in
            parameter_names.zip(parameter_lines).zip(parameter_flags)
        {
            let name_length = parameter_name.len() as u32 | parameter_flag;
            table_bytes.extend_from_slice(&parameter_line.to_le_bytes());
            table_bytes.extend_from_slice(&name_length.to_le_bytes());
            table_bytes.extend_from_slice(parameter_name.as_bytes());
        }
    }
    for (extension_order, (_, function_facts)) in carried_extensions.list_functions().enumerate() {
        let entry_index = function_index_items.len() + extension_order;
        let record_start = table_bytes.len() as u32;
        table_bytes[FUNCTION_ENTRIES_START + FUNCTION_ENTRY_SIZE * entry_index + 16..][..4]
            .copy_from_slice(&record_start.to_le_bytes());
        let single_items = &function_facts.parameter_items[..function_facts.count_single()];
        for record_field in [
            EXTENSION_RECORD_LINE,
            0,
            function_facts.function_name.len() as u32,
            single_items.len() as u32,
            u32::from(function_facts.has_rest()),
        ] {
            table_bytes.extend_from_slice(&record_field.to_le_bytes());
        }
        table_bytes.extend_from_slice(function_facts.function_name.as_bytes());
        for parameter_item in single_items {
            let parameter_name = parameter_item.parameter_name;
            table_bytes.extend_from_slice(&0u32.to_le_bytes());
            table_bytes.extend_from_slice(&(parameter_name.len() as u32).to_le_bytes());
            table_bytes.extend_from_slice(parameter_name.as_bytes());
        }
    }
    table_bytes
}

/// Jumps to the label of the number in rax, among `function_index_items`
/// (sorted, each with its label): a search that halves them.
fn emit_number_search(
    code_assembler: &mut CodeAssembler,
    function_index_items: &[u32],
    entrance_labels: &[CodeLabel],
) {
    match function_index_items.len() {
        0 => code_assembler.emit_bytes(&[0x0F, 0x0B]), // ud2: found numbers have a body
        1 => code_assembler.emit_jump(entrance_labels[0]),
        index_count => {
            let middle_index = index_count / 2;
            let upper_label = code_assembler.create_label();
            code_assembler
                .emit_compare_constant(RAX_REGISTER, function_index_items[middle_index] as i32);
            code_assembler.emit_jump_if(GREATER_EQUAL_CONDITION, upper_label);
            emit_number_search(
                code_assembler,
                &function_index_items[..middle_index],
                &entrance_labels[..middle_index],
            );
            code_assembler.place_label(upper_label);
            emit_number_search(
                code_assembler,
                &function_index_items[middle_index..],
                &entrance_labels[middle_index..],
            );
        }
    }
}

/// A frame's table of names, for the runtime's piece for variables
/// found by name (`runtime/variable_names.rs`): a header
/// ([`NAME_TABLE_HEADER_SIZE`]), an entry for each name
/// ([`NAME_TABLE_ENTRY_SIZE`]), the index, then the names' bytes. The
/// index has at least twice as many places as there are names, each the
/// number of an entry counted from 1, or 0: a name's hash gives its place,
/// or the next free one after it.
fn create_name_table(variable_names: &ScopeNames, store_slot: u32) -> Vec<u8> {
    let name_items: Vec<(&[u8], u32)> = variable_names
        .list_names()
        .enumerate()
        .map(|(variable_slot, variable_name)| (variable_name.as_bytes(), variable_slot as u32))
        .collect();
    let index_size = (name_items.len() * 2).next_power_of_two().max(4);
    let index_shift = 64 - index_size.trailing_zeros();
    let index_offset = NAME_TABLE_HEADER_SIZE + NAME_TABLE_ENTRY_SIZE * name_items.len();
    let mut table_bytes = Vec::new();
    table_bytes.extend_from_slice(&(name_items.len() as u32).to_le_bytes());
    table_bytes.extend_from_slice(&store_slot.to_le_bytes());
    table_bytes.extend_from_slice(&(index_offset as u32).to_le_bytes());
    table_bytes.extend_from_slice(&index_shift.to_le_bytes());
    table_bytes.extend_from_slice(&(index_size as u32 - 1).to_le_bytes());
    table_bytes.extend_from_slice(&0u32.to_le_bytes());
    let mut index_items = vec![0u32; index_size];
    let mut name_offset = index_offset + 4 * index_size;
    for (entry_index, &(name_bytes, variable_slot)) in name_items.iter().enumerate() {
        let name_hash = crate::value_rules::hash_name_bytes(name_bytes);
        let special_flag = if crate::scope_rules::is_plain_name(name_bytes) {
            0
        } else {
            SPECIAL_NAME_FLAG
        };
        table_bytes.extend_from_slice(&(name_offset as u32).to_le_bytes());
        table_bytes.extend_from_slice(&(name_bytes.len() as u32 | special_flag).to_le_bytes());
        table_bytes.extend_from_slice(&variable_slot.to_le_bytes());
        table_bytes.extend_from_slice(&((name_hash >> 32) as u32).to_le_bytes());
        name_offset += name_bytes.len();
        let mut index_place =
            crate::value_rules::find_index_place(name_hash, index_shift) & (index_size - 1);
        while index_items[index_place] != 0 {
            index_place = (index_place + 1) & (index_size - 1);
        }
        index_items[index_place] = entry_index as u32 + 1;
    }
    for index_item in index_items {
        table_bytes.extend_from_slice(&index_item.to_le_bytes());
    }
    for &(name_bytes, _) in &name_items {
        table_bytes.extend_from_slice(name_bytes);
    }
    table_bytes
}

/// The bytes of a function's frame; `None` when no file declares it.
fn find_frame_size(bytecode_program: &BytecodeProgram, function_index: u32) -> Option<u32> {
    let function_block = bytecode_program.function_block_items[function_index as usize]?;
    let frame_index = bytecode_program.block_items[function_block].frame_index;
    Some(CELL_SIZE * bytecode_program.frame_items[frame_index].slot_count)
}

/// The bytes of a string written in the script that a register has room
/// for: 1 to 8.
fn find_short_text(
    bytecode_program: &BytecodeProgram,
    value_operand: ValueOperand,
) -> Option<&[u8]> {
    let ValueOperand::ConstantItem(constant_index) = value_operand else {
        return None;
    };
    match bytecode_program
        .constant_items
        .get(constant_index as usize)?
    {
        ScriptConstant::TextBytes(text_bytes) if matches!(text_bytes.len(), 1..=8) => {
            Some(text_bytes)
        }
        _ => None,
    }
}

/// Compares the length of the string whose block is at rdx.
fn emit_length_compare(assembler: &mut CodeAssembler, text_length: usize) {
    const LENGTH_OFFSET: u8 = TEXT_LENGTH_OFFSET as u8;
    // cmp dword [rdx + disp8], imm8
    assembler.emit_bytes(&[0x83, 0x7A, LENGTH_OFFSET, text_length as u8]);
}

/// Compares the bytes of the string whose block is at rdx with
/// `text_bytes`, as many, 1 to 8: a block has room for 8 when it has one.
/// What is past the string is shifted out. rcx is used, and rdx.
fn emit_bytes_compare(assembler: &mut CodeAssembler, text_bytes: &[u8]) {
    const BYTES_OFFSET: u8 = TEXT_HEADER_SIZE as u8;
    let mut word_bytes = [0; 8];
    word_bytes[8 - text_bytes.len()..].copy_from_slice(text_bytes);
    let shifted_word = u64::from_le_bytes(word_bytes);
    if text_bytes.len() <= 4 {
        assembler.emit_bytes(&[0x8B, 0x4A, BYTES_OFFSET]); // mov ecx, [rdx + disp8]
        if text_bytes.len() < 4 {
            let past_bits = 8 * (4 - text_bytes.len()) as u8;
            assembler.emit_bytes(&[0xC1, 0xE1, past_bits]); // shl ecx, imm8
        }
        assembler.emit_bytes(&[0x81, 0xF9]); // cmp ecx, imm32
        assembler.emit_bytes(&((shifted_word >> 32) as u32).to_le_bytes());
        return;
    }
    assembler.emit_bytes(&[0x48, 0x8B, 0x4A, BYTES_OFFSET]); // mov rcx, [rdx + disp8]
    if text_bytes.len() < 8 {
        let past_bits = 8 * (8 - text_bytes.len()) as u8;
        assembler.emit_bytes(&[0x48, 0xC1, 0xE1, past_bits]); // shl rcx, imm8
    }
    assembler.emit_load_constant(RDX_REGISTER, shifted_word as i64);
    assembler.emit_register_operation(CMP_OPCODE, RCX_REGISTER, RDX_REGISTER);
}

/// The runtime's routine for a comparison by the rules, and whether what
/// it gives is the opposite. The general one takes the operator first.
fn find_compare_routine(comparison_operator: ComparisonOperator) -> (u64, bool) {
    match comparison_operator {
        ComparisonOperator::IsEqual => (NPHP_IS_EQUAL_ADDRESS, false),
        ComparisonOperator::NotEqual => (NPHP_IS_EQUAL_ADDRESS, true),
        ComparisonOperator::IsIdentical => (NPHP_IS_IDENTICAL_ADDRESS, false),
        ComparisonOperator::NotIdentical => (NPHP_IS_IDENTICAL_ADDRESS, true),
        _ => (NPHP_COMPARE_WITH_ADDRESS, false),
    }
}

/// The condition code under which `cmp left, right` of two whole numbers
/// means `left <operator> right`.
fn find_condition_code(comparison_operator: ComparisonOperator) -> u8 {
    match comparison_operator {
        ComparisonOperator::IsEqual | ComparisonOperator::IsIdentical => EQUAL_CONDITION,
        ComparisonOperator::NotEqual | ComparisonOperator::NotIdentical => NOT_EQUAL_CONDITION,
        ComparisonOperator::IsLess => LESS_CONDITION,
        ComparisonOperator::IsLessOrEqual => LESS_EQUAL_CONDITION,
        ComparisonOperator::IsGreater => GREATER_CONDITION,
        ComparisonOperator::IsGreaterOrEqual => GREATER_EQUAL_CONDITION,
    }
}

/// The temporary slots a loop of the block writes that only ever hold
/// whole numbers, or only floats, in every block of the frame: the block
/// writes the type once, where it starts, and every instruction only the
/// value. (Another block of the frame writes the same type.)
fn find_fixed_tags(
    bytecode_program: &BytecodeProgram,
    block_index: usize,
    slot_types: &SlotTypes,
) -> Vec<Option<u8>> {
    let code_block = &bytecode_program.block_items[block_index];
    let frame_layout = &bytecode_program.frame_items[code_block.frame_index];
    let instruction_items = &code_block.instruction_items;
    let mut fixed_tag_items = vec![None; frame_layout.slot_count as usize];
    let mut loop_starts = vec![usize::MAX; instruction_items.len()];
    for (instruction_index, &code_instruction) in instruction_items.iter().enumerate() {
        if let Some(target_index) = find_jump_target(code_instruction)
            && target_index as usize <= instruction_index
        {
            loop_starts[instruction_index] = target_index as usize;
        }
    }
    // The first instruction a jump back from here on goes to.
    let mut first_start = usize::MAX;
    for (instruction_index, &code_instruction) in instruction_items.iter().enumerate().rev() {
        first_start = first_start.min(loop_starts[instruction_index]);
        if instruction_index < first_start {
            continue;
        }
        for slot_index in list_written_slots(bytecode_program, code_instruction).unwrap_or_default()
        {
            if slot_index < frame_layout.variable_count {
                continue;
            }
            let slot_set = slot_types.find_slot_set(slot_index);
            let value_tag = [
                (SlotKinds::WHOLE_NUMBER, INTEGER_TAG),
                (SlotKinds::FLOAT_NUMBER, FLOAT_TAG),
            ]
            .into_iter()
            .find(|&(type_set, _)| {
                slot_set.may_be(type_set)
                    && slot_set.is_only(type_set.join_set(SlotKinds::UNWRITTEN_SLOT))
            });
            if let Some((_, value_tag)) = value_tag {
                fixed_tag_items[slot_index as usize] = Some(value_tag);
            }
        }
    }
    fixed_tag_items
}

/// Whether the array the [`CodeInstruction::SetPlace`] at `set_index`
/// writes in is surely its slot's own: an earlier one of the same array
/// was just before, with nothing between them but instructions that work
/// out a value and touch no array, and no jump to any of them.
fn is_filled_before(
    bytecode_program: &BytecodeProgram,
    instruction_items: &[CodeInstruction],
    unjumped_items: &[bool],
    set_index: usize,
) -> bool {
    let Some(&CodeInstruction::SetPlace {
        target_slot: array_slot,
        ..
    }) = instruction_items.get(set_index)
    else {
        return false;
    };
    for instruction_index in (0..set_index).rev() {
        if unjumped_items.get(instruction_index + 1) != Some(&true) {
            return false;
        }
        match instruction_items[instruction_index] {
            CodeInstruction::SetPlace { target_slot, .. } if target_slot == array_slot => {
                return true;
            }
            earlier_instruction @ (CodeInstruction::SetPlace { .. }
            | CodeInstruction::ArithmeticValue { .. }
            | CodeInstruction::RandomInto { .. }
            | CodeInstruction::JoinValues { .. }
            | CodeInstruction::JoinParts { .. }
            | CodeInstruction::CompareValues { .. }
            | CodeInstruction::NotValue { .. }) => {
                let written_slots = list_written_slots(bytecode_program, earlier_instruction);
                if written_slots.is_none_or(|written_slots| written_slots.contains(&array_slot)) {
                    return false;
                }
            }
            _ => return false,
        }
    }
    false
}

/// How many instructions read each slot of a block's frame, in every
/// block of that frame, up to 255. A stack trace shows the values passed
/// to a call whose body is copied: each instruction it may show them at
/// reads them too ([`list_shown_slots`]).
fn count_slot_reads(bytecode_program: &BytecodeProgram, block_index: usize) -> Vec<u8> {
    let frame_index = bytecode_program.block_items[block_index].frame_index;
    let slot_count = bytecode_program.frame_items[frame_index].slot_count as usize;
    let mut read_count_items = vec![0u8; slot_count];
    for code_block in bytecode_program
        .block_items
        .iter()
        .filter(|code_block| code_block.frame_index == frame_index)
    {
        for (instruction_index, &code_instruction) in
            code_block.instruction_items.iter().enumerate()
        {
            let shown_slots = list_shown_slots(
                code_block,
                &bytecode_program.inline_site_items,
                instruction_index,
            );
            for read_slot in list_read_slots(bytecode_program, code_instruction)
                .into_iter()
                .chain(shown_slots)
            {
                if let Some(read_count) = read_count_items.get_mut(read_slot as usize) {
                    *read_count = read_count.saturating_add(1);
                }
            }
        }
    }
    read_count_items
}

/// `$name = condition ? 'one' : 'other'`, in four steps: a jump, a copy, a
/// jump and the other copy.
#[derive(Clone, Copy)]
struct ConstantChoice {
    target_slot: u32,
    /// The string for `true`, then for `false`.
    constant_items: [u32; 2],
    after_index: usize,
}

/// The choice whose condition is tested at `jump_index`.
fn find_constant_choice(
    instruction_items: &[CodeInstruction],
    constant_items: &[ScriptConstant],
    jump_index: usize,
) -> Option<ConstantChoice> {
    let &[
        CodeInstruction::JumpIfValue {
            jump_when,
            target_index: other_index,
            ..
        },
        CodeInstruction::CopyValue {
            target_slot,
            source_operand: ValueOperand::ConstantItem(next_item),
        },
        CodeInstruction::JumpTo {
            target_index: after_index,
        },
        CodeInstruction::CopyValue {
            target_slot: other_slot,
            source_operand: ValueOperand::ConstantItem(other_item),
        },
    ] = instruction_items.get(jump_index..jump_index + 4)?
    else {
        return None;
    };
    let is_text = |constant_index: u32| {
        matches!(
            constant_items.get(constant_index as usize),
            Some(ScriptConstant::TextBytes(_))
        )
    };
    (target_slot == other_slot
        && other_index as usize == jump_index + 3
        && after_index as usize == jump_index + 4
        && is_text(next_item)
        && is_text(other_item))
    .then_some(ConstantChoice {
        target_slot,
        constant_items: if jump_when {
            [other_item, next_item]
        } else {
            [next_item, other_item]
        },
        after_index: jump_index + 4,
    })
}

/// `$shared <operator>= right` of a variable used with `&`, in four steps:
/// a read, the change, the write and the end of the temporary value.
#[derive(Clone, Copy)]
struct SharedChange {
    arithmetic_operator: ArithmeticOperator,
    shared_slot: u32,
    right_operand: ValueOperand,
}

/// The change that starts at `read_index`.
fn find_shared_change(
    instruction_items: &[CodeInstruction],
    read_index: usize,
) -> Option<SharedChange> {
    let &[
        CodeInstruction::ReadShared {
            target_slot,
            variable_slot: shared_slot,
            ..
        },
        change_step,
        CodeInstruction::WriteShared {
            variable_slot: written_slot,
            source_operand: ValueOperand::SlotValue(source_slot),
        },
        CodeInstruction::UnsetSlot {
            variable_slot: ended_slot,
            ..
        },
    ] = instruction_items.get(read_index..read_index + 4)?
    else {
        return None;
    };
    let (arithmetic_operator, changed_slot, right_operand) = match change_step {
        CodeInstruction::ArithmeticValue {
            arithmetic_operator:
                arithmetic_operator @ (ArithmeticOperator::AddOperator
                | ArithmeticOperator::SubtractOperator
                | ArithmeticOperator::MultiplyOperator),
            target_slot: changed_slot,
            left_operand: ValueOperand::SlotValue(left_slot),
            right_operand:
                right_operand @ (ValueOperand::SlotValue(_) | ValueOperand::ConstantValue(_)),
        } if left_slot == changed_slot
            && right_operand != ValueOperand::SlotValue(changed_slot) =>
        {
            (arithmetic_operator, changed_slot, right_operand)
        }
        CodeInstruction::StepSlot {
            variable_slot,
            step_direction,
        } => (
            match step_direction {
                StepDirection::StepUp => ArithmeticOperator::AddOperator,
                StepDirection::StepDown => ArithmeticOperator::SubtractOperator,
            },
            variable_slot,
            ValueOperand::ConstantValue(1),
        ),
        _ => return None,
    };
    ([changed_slot, source_slot, ended_slot] == [target_slot; 3] && written_slot == shared_slot)
        .then_some(SharedChange {
            arithmetic_operator,
            shared_slot,
            right_operand,
        })
}

/// Every slot an instruction reads or changes in place, apart from the
/// variables it finds by their names. Each kind of instruction is
/// written out, so that a new one is looked at here.
pub(crate) fn list_read_slots(
    bytecode_program: &BytecodeProgram,
    code_instruction: CodeInstruction,
) -> Vec<u32> {
    let find_slot = |value_operand: ValueOperand| match value_operand {
        ValueOperand::SlotValue(slot_index) => Some(slot_index),
        _ => None,
    };
    let (first_slot, second_slot, third_slot) = match code_instruction {
        CodeInstruction::JumpIfShared {
            first_slot,
            slot_bits,
            ..
        } => return crate::script_bytecode::list_marked_slots(first_slot, slot_bits).collect(),
        CodeInstruction::UseClosure {
            target_slot,
            closure_step,
        } => {
            return match closure_step {
                ClosureStep::CreateClosure {
                    first_slot,
                    value_count,
                    ..
                } => (first_slot..first_slot.saturating_add(value_count)).collect(),
                ClosureStep::GiveFunction { callee_slot }
                | ClosureStep::ReadNumber { callee_slot } => vec![callee_slot],
                ClosureStep::CopyIfSet { source_slot } => vec![source_slot],
                ClosureStep::WrapValue => vec![target_slot],
                ClosureStep::TakeValue { .. } | ClosureStep::NameFunction { .. } => Vec::new(),
                ClosureStep::CopyTaken { closure_slot, .. } => vec![closure_slot],
            };
        }
        CodeInstruction::JoinParts { part_items, .. } => {
            return part_items
                .into_iter()
                .filter_map(|part_operand| part_operand.find_operand().and_then(find_slot))
                .collect();
        }
        CodeInstruction::CallExtension { argument_items, .. }
        | CodeInstruction::CallArray { argument_items, .. } => {
            return argument_items
                .into_iter()
                .filter_map(|part_operand| part_operand.find_operand().and_then(find_slot))
                .collect();
        }
        CodeInstruction::CallExtensionSlots {
            argument_slot,
            argument_count,
            ..
        } => {
            return (argument_slot..argument_slot.saturating_add(argument_count)).collect();
        }
        CodeInstruction::ChangeArray {
            changed_slot,
            argument_slot,
            argument_count,
            ..
        } => {
            return core::iter::once(changed_slot)
                .chain(argument_slot..argument_slot.saturating_add(argument_count))
                .collect();
        }
        // The function, then the values it is given, in the slots after
        // the first.
        CodeInstruction::CallFound {
            callee_slot,
            argument_slot,
            argument_count,
            ..
        } => {
            return core::iter::once(callee_slot)
                .chain(argument_slot..argument_slot.saturating_add(argument_count))
                .collect();
        }
        CodeInstruction::CallNamed {
            callee_slot,
            argument_slot,
            named_index,
            ..
        } => {
            let named_arguments = &bytecode_program.named_call_items[named_index as usize];
            let argument_count =
                named_arguments.positional_count + named_arguments.argument_names.len() as u32;
            return core::iter::once(callee_slot)
                .chain(argument_slot..argument_slot.saturating_add(argument_count))
                .collect();
        }
        CodeInstruction::CheckName { callee_slot, .. } => (Some(callee_slot), None, None),
        CodeInstruction::FillParameter {
            parameter_slot,
            default_operand,
        } => (Some(parameter_slot), find_slot(default_operand), None),
        CodeInstruction::StartDefault { parameter_slot, .. }
        | CodeInstruction::KeepDefault { parameter_slot, .. } => (Some(parameter_slot), None, None),
        CodeInstruction::PrintText { .. }
        | CodeInstruction::JumpUnlessDeclared { .. }
        | CodeInstruction::CheckDeclared { .. }
        | CodeInstruction::StopName { .. }
        | CodeInstruction::StopReturn { .. }
        | CodeInstruction::CheckGiven { .. }
        | CodeInstruction::EnterBody { .. }
        | CodeInstruction::StopMissing { .. }
        | CodeInstruction::StartArray { .. }
        | CodeInstruction::GiveNotice { .. }
        | CodeInstruction::IncludeFile { .. }
        | CodeInstruction::JumpTo { .. }
        | CodeInstruction::StartCall { .. }
        | CodeInstruction::FinishCall { .. }
        | CodeInstruction::DeclareFunction { .. }
        | CodeInstruction::SilenceStart { .. }
        | CodeInstruction::LoadPlacePath { .. }
        | CodeInstruction::RefuseReference { .. }
        | CodeInstruction::RefuseArgument { .. }
        | CodeInstruction::RefuseUnbuilt { .. }
        | CodeInstruction::ListArguments { .. }
        | CodeInstruction::CountArguments { .. } => (None, None, None),
        // The array a `foreach` goes over, and the place it is at.
        CodeInstruction::WalkNext { list_slot, .. }
        | CodeInstruction::EndSharedWalk { list_slot } => {
            (Some(list_slot), list_slot.checked_add(1), None)
        }
        CodeInstruction::StartSharedWalk {
            list_slot,
            walked_slot,
        } => (Some(list_slot), list_slot.checked_add(1), Some(walked_slot)),
        CodeInstruction::StartPlainWalk {
            list_slot,
            walked_slot,
            read_slots,
            ..
        } => {
            let mut slot_items = vec![list_slot + 1, walked_slot];
            slot_items.extend(
                read_slots
                    .into_iter()
                    .filter(|&slot| slot != NO_RESULT_SLOT),
            );
            return slot_items;
        }
        CodeInstruction::TurnPlainWalk {
            list_slot,
            walked_slot,
            value_slot,
            plain_slot,
            ..
        } => {
            return vec![
                list_slot,
                list_slot + 1,
                walked_slot,
                value_slot,
                plain_slot,
            ];
        }
        CodeInstruction::WalkShared {
            list_slot,
            walked_slot,
            value_slot,
            key_slot,
            ..
        } => {
            let mut slot_items = vec![list_slot, list_slot + 1, value_slot, walked_slot];
            if key_slot != NO_RESULT_SLOT {
                slot_items.push(key_slot);
            }
            return slot_items;
        }
        CodeInstruction::EchoValue {
            echo_operand: source_operand,
        }
        | CodeInstruction::CopyValue { source_operand, .. }
        | CodeInstruction::CheckType { source_operand, .. }
        | CodeInstruction::CountItems { source_operand, .. }
        | CodeInstruction::UsePointer { source_operand, .. }
        | CodeInstruction::StartWalk { source_operand, .. }
        | CodeInstruction::NotValue { source_operand, .. }
        | CodeInstruction::CastValue { source_operand, .. }
        | CodeInstruction::JumpIfValue {
            condition_operand: source_operand,
            ..
        }
        | CodeInstruction::PassArgument {
            argument_operand: source_operand,
            ..
        }
        | CodeInstruction::ReturnValue {
            return_operand: source_operand,
        }
        | CodeInstruction::StopUnmatched {
            subject_operand: source_operand,
        }
        | CodeInstruction::ReturnFromFile {
            return_operand: source_operand,
        }
        | CodeInstruction::EvalCode {
            code_operand: source_operand,
            ..
        }
        | CodeInstruction::IncludePath {
            path_operand: source_operand,
            ..
        }
        | CodeInstruction::UnsetByName {
            name_operand: source_operand,
            ..
        }
        | CodeInstruction::ReadByName {
            name_operand: source_operand,
            ..
        }
        | CodeInstruction::FindFunction {
            name_operand: source_operand,
            ..
        }
        | CodeInstruction::CheckFunction {
            checked_operand: source_operand,
            ..
        }
        | CodeInstruction::ReadConstant {
            name_operand: source_operand,
            ..
        }
        | CodeInstruction::ReadArgument {
            position_operand: source_operand,
            ..
        } => (find_slot(source_operand), None, None),
        CodeInstruction::ArithmeticValue {
            left_operand,
            right_operand,
            ..
        }
        | CodeInstruction::JoinValues {
            left_operand,
            right_operand,
            ..
        }
        | CodeInstruction::CompareValues {
            left_operand,
            right_operand,
            ..
        }
        | CodeInstruction::JumpIfCompare {
            left_operand,
            right_operand,
            ..
        }
        | CodeInstruction::JumpIfLess {
            left_operand,
            right_operand,
            ..
        }
        | CodeInstruction::RandomInto {
            minimum_operand: left_operand,
            maximum_operand: right_operand,
            ..
        }
        | CodeInstruction::ReadOffset {
            container_operand: left_operand,
            key_operand: right_operand,
            ..
        }
        | CodeInstruction::WriteByName {
            name_operand: left_operand,
            source_operand: right_operand,
            ..
        } => (find_slot(left_operand), find_slot(right_operand), None),
        CodeInstruction::ReadPath {
            container_operand, ..
        } => (find_slot(container_operand), None, None),
        CodeInstruction::PathKey { key_operand } => (key_operand.and_then(find_slot), None, None),
        CodeInstruction::ChangePath {
            container_slot,
            stored_operand,
            ..
        } => (
            Some(container_slot),
            (stored_operand != StoredOperand::NO_VALUE)
                .then(|| find_slot(stored_operand.find_operand()))
                .flatten(),
            None,
        ),
        CodeInstruction::WriteOffset {
            container_slot,
            key_operand,
            stored_operand,
            ..
        } => (
            Some(container_slot),
            find_slot(key_operand),
            (stored_operand != StoredOperand::NO_VALUE)
                .then(|| find_slot(stored_operand.find_operand()))
                .flatten(),
        ),
        CodeInstruction::AddElement {
            target_slot,
            source_operand,
            key_operand,
            ..
        } => (
            Some(target_slot),
            find_slot(source_operand),
            key_operand.and_then(find_slot),
        ),
        CodeInstruction::SetPlace {
            target_slot,
            source_operand,
            ..
        }
        | CodeInstruction::SpreadArray {
            target_slot,
            source_operand,
            ..
        } => (Some(target_slot), find_slot(source_operand), None),
        CodeInstruction::MoveValue { source_slot, .. } => (Some(source_slot), None, None),
        // The values it is given are in slots that follow each other.
        CodeInstruction::UseScope {
            argument_slot,
            argument_count,
            ..
        } => return (argument_slot..argument_slot.saturating_add(argument_count)).collect(),
        CodeInstruction::CompactSlot {
            target_slot,
            variable_slot,
            name_operand,
        } => (
            Some(target_slot),
            Some(variable_slot),
            find_slot(name_operand),
        ),
        // The slot is one of the script's own scope; in a function's
        // frame it counts for the slot of that number, which costs
        // nothing but a value kept in memory.
        CodeInstruction::WriteGlobal {
            global_slot,
            source_operand,
        } => (find_slot(source_operand), Some(global_slot), None),
        CodeInstruction::WriteShared {
            variable_slot,
            source_operand,
        } => (find_slot(source_operand), Some(variable_slot), None),
        CodeInstruction::ReadShared { variable_slot, .. } => (Some(variable_slot), None, None),
        CodeInstruction::ShareSlot {
            target_slot,
            source_slot,
        } => (Some(target_slot), Some(source_slot), None),
        CodeInstruction::LinkByName {
            linked_slot,
            name_operand,
            checked_slot,
            ..
        } => (
            find_slot(name_operand),
            Some(linked_slot),
            Some(checked_slot).filter(|&checked_slot| checked_slot != NO_RESULT_SLOT),
        ),
        CodeInstruction::BindResult {
            target_slot,
            source_slot,
            ..
        } => (
            Some(source_slot),
            Some(target_slot).filter(|&target_slot| target_slot != NO_RESULT_SLOT),
            None,
        ),
        CodeInstruction::ShareSpread {
            array_slot,
            source_slot,
            sharing_source,
        } => (
            Some(array_slot).filter(|&array_slot| array_slot != NO_RESULT_SLOT),
            Some(source_slot).filter(|&source_slot| source_slot != NO_RESULT_SLOT),
            match sharing_source {
                SharingSource::WrittenText(_) => None,
                SharingSource::FoundCallee { callee_slot, .. } => Some(callee_slot),
            },
        ),
        CodeInstruction::AskParameter {
            target_slot,
            callee_slot,
            ..
        } => (Some(callee_slot), Some(target_slot), None),
        CodeInstruction::ReadGlobal { global_slot, .. }
        | CodeInstruction::UnsetGlobal { global_slot }
        | CodeInstruction::FillGlobal { global_slot } => (Some(global_slot), None, None),
        CodeInstruction::ShareGlobal {
            target_slot,
            global_slot,
        } => (Some(target_slot), Some(global_slot), None),
        CodeInstruction::ListGlobals { .. } => (None, None, None),
        CodeInstruction::UnsetSlot { variable_slot, .. }
        | CodeInstruction::StepSlot { variable_slot, .. }
        | CodeInstruction::StepInto { variable_slot, .. }
        | CodeInstruction::JumpUnlessArray {
            checked_slot: variable_slot,
            ..
        }
        | CodeInstruction::JumpUnlessClosure {
            checked_slot: variable_slot,
            ..
        }
        | CodeInstruction::JumpIfPresent {
            checked_slot: variable_slot,
            ..
        }
        | CodeInstruction::SilenceEnd {
            saved_slot: variable_slot,
        } => (Some(variable_slot), None, None),
    };
    [first_slot, second_slot, third_slot]
        .into_iter()
        .flatten()
        .collect()
}

/// The temporary slots of a function's frame that one instruction of its
/// block writes, outside every loop, by index: each call writes them at
/// most once, so they hold nothing then and their release check can go.
/// Empty for the script's own frame, for a frame another block uses too,
/// and where an instruction may write any slot.
fn find_fresh_slots(bytecode_program: &BytecodeProgram, block_index: usize) -> Vec<bool> {
    let code_block = &bytecode_program.block_items[block_index];
    let frame_layout = &bytecode_program.frame_items[code_block.frame_index];
    let is_own_frame = bytecode_program
        .block_items
        .iter()
        .filter(|other_block| other_block.frame_index == code_block.frame_index)
        .count()
        == 1;
    if frame_layout.function_index.is_none() || !is_own_frame {
        return Vec::new();
    }
    let instruction_items = &code_block.instruction_items;
    let mut in_loop_items = vec![false; instruction_items.len()];
    for (instruction_index, &code_instruction) in instruction_items.iter().enumerate() {
        if let Some(target_index) = find_jump_target(code_instruction)
            && (target_index as usize) <= instruction_index
        {
            for in_loop in &mut in_loop_items[target_index as usize..=instruction_index] {
                *in_loop = true;
            }
        }
    }
    let mut writer_counts = vec![0u32; frame_layout.slot_count as usize];
    let mut fresh_slot_items: Vec<bool> = (0..frame_layout.slot_count)
        .map(|slot_index| slot_index >= frame_layout.variable_count)
        .collect();
    for (instruction_index, &code_instruction) in instruction_items.iter().enumerate() {
        let Some(written_slots) = list_written_slots(bytecode_program, code_instruction) else {
            return Vec::new();
        };
        for written_slot in written_slots {
            if let Some(writer_count) = writer_counts.get_mut(written_slot as usize) {
                *writer_count += 1;
                if *writer_count > 1 || in_loop_items[instruction_index] {
                    fresh_slot_items[written_slot as usize] = false;
                }
            }
        }
    }
    for kept_slot in [
        frame_layout.name_store_slot,
        frame_layout.argument_list_slot,
    ]
    .into_iter()
    .flatten()
    {
        for slot_index in kept_slot..frame_layout.slot_count {
            fresh_slot_items[slot_index as usize] = false;
        }
    }
    fresh_slot_items
}

/// The cells of a new frame of `frame_size` bytes at rsp, all with no
/// value: only their types are written, each read as a byte until a
/// value is written whole. A small frame gets them one by one; a larger
/// one in a loop of four, which uses rdi and rcx. Never `rep stosq`: for
/// the 300 bytes of a frame of 18 cells the processor takes about 150
/// cycles over it, as long as the rest of a call with its function.
fn emit_unset_frame(assembler: &mut CodeAssembler, frame_size: u32) {
    const _: () = assert!(UNSET_TAG == 0 && CELL_SIZE == 16 && CELL_TAG_OFFSET == 8);
    let slot_count = frame_size / CELL_SIZE;
    let alone_count = if slot_count <= 16 {
        slot_count
    } else {
        slot_count % 4
    };
    for slot_index in 0..alone_count {
        assembler.emit_store_stack_byte(CELL_SIZE * slot_index + CELL_TAG_OFFSET, UNSET_TAG);
    }
    if alone_count == slot_count {
        return;
    }
    assembler.emit_bytes(&[0x48, 0x8D, 0xBC, 0x24]); // lea rdi, [rsp + disp]
    assembler.emit_bytes(&(CELL_SIZE * alone_count).to_le_bytes());
    assembler.emit_load_constant(RCX_REGISTER, i64::from((slot_count - alone_count) / 4));
    assembler.emit_bytes(&[
        0xC6, 0x47, 0x08, 0x00, // mov byte [rdi + 0x08], 0
        0xC6, 0x47, 0x18, 0x00, // mov byte [rdi + 0x18], 0
        0xC6, 0x47, 0x28, 0x00, // mov byte [rdi + 0x28], 0
        0xC6, 0x47, 0x38, 0x00, // mov byte [rdi + 0x38], 0
        0x48, 0x83, 0xC7, 0x40, // add rdi, 64
        0xFF, 0xC9, // dec ecx
        0x75, 0xE8, // jnz the first of them
    ]);
}

/// Where a slot's 16-byte cell is: from `slot_base`, [`SLOTS_FIELD`] in
/// the program's memory for the script's own slots, or
/// [`FRAME_OFFSET_FLAG`] (rbp) for a function's.
fn find_cell_field(slot_base: u32, slot_index: u32) -> u32 {
    slot_base + CELL_SIZE * slot_index
}

/// Where the value of a reference, and its type, are in the block that a
/// variable's cell points to.
const HELD_VALUE_PLACE: u8 = crate::reference_blocks::HELD_VALUE_OFFSET as u8;
/// Where the type of the next element is, from an element.
const NEXT_TAG_PLACE: u8 = (CELL_SIZE + CELL_TAG_OFFSET) as u8;
const HELD_TAG_PLACE: u8 = HELD_VALUE_PLACE + CELL_TAG_OFFSET as u8;

/// The tags, from the first to the last, of the values a test of a type
/// finds; `None` when the tag alone doesn't say it.
fn find_tested_tags(cast_kind: CastKind) -> Option<(u8, u8)> {
    const _: () = assert!(
        TRUE_TAG == FALSE_TAG + 1
            && INTEGER_TAG == FALSE_TAG + 2
            && FLOAT_TAG == FALSE_TAG + 3
            && TEXT_TAG == FALSE_TAG + 4
    );
    /// No value has it.
    const NO_TAG: u8 = u8::MAX;
    Some(match cast_kind {
        CastKind::NullTest => (NULL_TAG, NULL_TAG),
        CastKind::BooleanTest => (FALSE_TAG, TRUE_TAG),
        CastKind::IntegerTest => (INTEGER_TAG, INTEGER_TAG),
        CastKind::FloatTest => (FLOAT_TAG, FLOAT_TAG),
        CastKind::TextTest => (TEXT_TAG, TEXT_TAG),
        CastKind::ArrayTest | CastKind::CountableTest => (ARRAY_TAG, ARRAY_TAG),
        CastKind::ObjectTest => (CLOSURE_TAG, CLOSURE_TAG),
        CastKind::ScalarTest => (FALSE_TAG, TEXT_TAG),
        CastKind::AnyTest => (0, NO_TAG),
        CastKind::ResourceTest => (NO_TAG, NO_TAG),
        _ => return None,
    })
}

/// Where a slot's type byte is.
fn find_tag_field(slot_base: u32, slot_index: u32) -> u32 {
    find_cell_field(slot_base, slot_index) + CELL_TAG_OFFSET
}

/// The ELF file: its header, five program headers (this header with the
/// runtime's constant data, only read; the runtime's code and the
/// program's, read and run; the program's constant data, only read; the
/// memory, read and write, all zeros; a stack that can't run code) and two
/// for each piece of the runtime it uses, the runtime, the code, the
/// constant data, the pieces.
fn write_elf_file(
    code_bytes: &[u8],
    constant_bytes: &[u8],
    data_size: u64,
    is_piece_used: [bool; RUNTIME_PIECE_COUNT],
    carried_extensions: &CarriedExtensions,
) -> Vec<u8> {
    const RUN_FLAG: u32 = 1;
    const WRITE_FLAG: u32 = 2;
    const READ_FLAG: u32 = 4;
    let code_file_offset = find_code_file_offset();
    let file_size = code_file_offset + code_bytes.len() as u64 + constant_bytes.len() as u64;
    // Each piece of the runtime it uses, on a page of its own after the
    // constant data: the piece's constant data, which can't be run, and
    // then its code.
    let mut piece_file_offset = file_size;
    let piece_items: Vec<(u64, &[u8], u64, u32)> = [
        (
            NAMES_RUNTIME_BYTES,
            NAMES_RUNTIME_ADDRESS,
            [NPHP_VALUES_END_NAMES_RUNTIME, NPHP_CODE_START_NAMES_RUNTIME],
        ),
        (
            TYPES_RUNTIME_BYTES,
            TYPES_RUNTIME_ADDRESS,
            [NPHP_VALUES_END_TYPES_RUNTIME, NPHP_CODE_START_TYPES_RUNTIME],
        ),
        (
            NUMBERS_RUNTIME_BYTES,
            NUMBERS_RUNTIME_ADDRESS,
            [
                NPHP_VALUES_END_NUMBERS_RUNTIME,
                NPHP_CODE_START_NUMBERS_RUNTIME,
            ],
        ),
        (
            ARRAYS_RUNTIME_BYTES,
            ARRAYS_RUNTIME_ADDRESS,
            [
                NPHP_VALUES_END_ARRAYS_RUNTIME,
                NPHP_CODE_START_ARRAYS_RUNTIME,
            ],
        ),
        (
            TEXTS_RUNTIME_BYTES,
            TEXTS_RUNTIME_ADDRESS,
            [NPHP_VALUES_END_TEXTS_RUNTIME, NPHP_CODE_START_TEXTS_RUNTIME],
        ),
        (
            EVAL_RUNTIME_BYTES,
            EVAL_RUNTIME_ADDRESS,
            [NPHP_VALUES_END_EVAL_RUNTIME, NPHP_CODE_START_EVAL_RUNTIME],
        ),
    ]
    .into_iter()
    .zip(is_piece_used)
    .filter(|&(_, is_used)| is_used)
    .flat_map(
        |((piece_bytes, piece_address, [values_end, code_start]), _)| {
            let code_offset = (code_start - piece_address) as usize;
            [
                (
                    &piece_bytes[..(values_end - piece_address) as usize],
                    piece_address,
                    READ_FLAG,
                ),
                (
                    &piece_bytes[code_offset..],
                    code_start,
                    READ_FLAG | RUN_FLAG,
                ),
            ]
        },
    )
    // Those of the extensions, each mapped apart in the same way.
    .chain(
        carried_extensions
            .carried_items
            .iter()
            .flat_map(|carried_extension| {
                let compiled_piece = carried_extension.compiled_piece;
                let (value_bytes, code_bytes) = compiled_piece.split_parts();
                [
                    (value_bytes, compiled_piece.piece_address, READ_FLAG),
                    (
                        code_bytes,
                        compiled_piece.code_address,
                        match carried_extension.open_address {
                            Some(_) => READ_FLAG,
                            None => READ_FLAG | RUN_FLAG,
                        },
                    ),
                ]
            }),
    )
    .map(|(piece_bytes, piece_address, segment_flags)| {
        let start_offset = piece_file_offset.next_multiple_of(PAGE_SIZE);
        piece_file_offset = start_offset + piece_bytes.len() as u64;
        (start_offset, piece_bytes, piece_address, segment_flags)
    })
    .collect();
    let program_header_count = FIRST_HEADER_COUNT + piece_items.len() as u32;
    let mut file_bytes = Vec::with_capacity(file_size as usize);
    // e_ident: magic, 64-bit, little-endian, version 1, System V.
    file_bytes.extend_from_slice(&[0x7F, b'E', b'L', b'F', 2, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    file_bytes.extend_from_slice(&2u16.to_le_bytes()); // e_type: an executable
    file_bytes.extend_from_slice(&0x3Eu16.to_le_bytes()); // e_machine: x86-64
    file_bytes.extend_from_slice(&1u32.to_le_bytes()); // e_version
    // The code starts with the entry point.
    let entry_address = CODE_ADDRESS + code_file_offset;
    file_bytes.extend_from_slice(&entry_address.to_le_bytes()); // e_entry
    file_bytes.extend_from_slice(&u64::from(ELF_HEADER_SIZE).to_le_bytes()); // e_phoff
    file_bytes.extend_from_slice(&0u64.to_le_bytes()); // e_shoff
    file_bytes.extend_from_slice(&0u32.to_le_bytes()); // e_flags
    file_bytes.extend_from_slice(&(ELF_HEADER_SIZE as u16).to_le_bytes()); // e_ehsize
    file_bytes.extend_from_slice(&(PROGRAM_HEADER_SIZE as u16).to_le_bytes()); // e_phentsize
    file_bytes.extend_from_slice(&(program_header_count as u16).to_le_bytes()); // e_phnum
    file_bytes.extend_from_slice(&[0; 6]); // e_shentsize, e_shnum, e_shstrndx
    let mut write_program_header = |segment_type: u32,
                                    segment_flags: u32,
                                    (file_offset, segment_address): (u64, u64),
                                    file_length: u64,
                                    memory_length: u64| {
        file_bytes.extend_from_slice(&segment_type.to_le_bytes());
        file_bytes.extend_from_slice(&segment_flags.to_le_bytes());
        file_bytes.extend_from_slice(&file_offset.to_le_bytes()); // p_offset
        file_bytes.extend_from_slice(&segment_address.to_le_bytes()); // p_vaddr
        file_bytes.extend_from_slice(&segment_address.to_le_bytes()); // p_paddr
        file_bytes.extend_from_slice(&file_length.to_le_bytes());
        file_bytes.extend_from_slice(&memory_length.to_le_bytes());
        file_bytes.extend_from_slice(&PAGE_SIZE.to_le_bytes()); // p_align
    };
    const LOAD_SEGMENT: u32 = 1;
    const STACK_SEGMENT: u32 = 0x6474_E551;
    let runtime_code_offset = NPHP_CODE_START_NATIVE_RUNTIME - CODE_ADDRESS;
    let constant_offset = code_file_offset + code_bytes.len() as u64;
    for (segment_flags, start_offset, end_offset) in [
        (READ_FLAG, 0, NPHP_VALUES_END_NATIVE_RUNTIME - CODE_ADDRESS),
        (READ_FLAG | RUN_FLAG, runtime_code_offset, constant_offset),
        (READ_FLAG, constant_offset, file_size),
    ] {
        write_program_header(
            LOAD_SEGMENT,
            segment_flags,
            (start_offset, CODE_ADDRESS + start_offset),
            end_offset - start_offset,
            end_offset - start_offset,
        );
    }
    write_program_header(
        LOAD_SEGMENT,
        READ_FLAG | WRITE_FLAG,
        (0, DATA_ADDRESS),
        0,
        data_size,
    );
    write_program_header(STACK_SEGMENT, READ_FLAG | WRITE_FLAG, (0, 0), 0, 0);
    for &(start_offset, piece_bytes, piece_address, segment_flags) in &piece_items {
        let piece_length = piece_bytes.len() as u64;
        write_program_header(
            LOAD_SEGMENT,
            segment_flags,
            (start_offset, piece_address),
            piece_length,
            piece_length,
        );
    }
    debug_assert_eq!(
        file_bytes.len() as u32,
        ELF_HEADER_SIZE + PROGRAM_HEADER_SIZE * program_header_count
    );
    file_bytes.resize(RUNTIME_FILE_OFFSET as usize, 0);
    file_bytes.extend_from_slice(RUNTIME_BYTES);
    file_bytes.resize(code_file_offset as usize, 0);
    file_bytes.extend_from_slice(code_bytes);
    file_bytes.extend_from_slice(constant_bytes);
    for (start_offset, piece_bytes, ..) in piece_items {
        file_bytes.resize(start_offset as usize, 0);
        file_bytes.extend_from_slice(piece_bytes);
    }
    file_bytes
}

/// The entry a function on strings has in the runtime's piece for them
/// (`runtime/texts_runtime.rs`).
fn find_text_entry(function_number: i64) -> u64 {
    match find_part_number(function_number) {
        TEXT_LENGTH_FUNCTION => NPHP_TEXT_LENGTH_PART_ADDRESS,
        CUT_TEXT_FUNCTION => NPHP_CUT_TEXT_PART_ADDRESS,
        FIND_TEXT_FUNCTION => NPHP_FIND_TEXT_PART_ADDRESS,
        HOLDS_TEXT_FUNCTION => NPHP_HOLDS_TEXT_PART_ADDRESS,
        STARTS_TEXT_FUNCTION => NPHP_STARTS_TEXT_PART_ADDRESS,
        CUT_FOUND_FUNCTION => NPHP_CUT_FOUND_PART_ADDRESS,
        ENDS_TEXT_FUNCTION => NPHP_ENDS_TEXT_PART_ADDRESS,
        FIND_ANY_CASE_FUNCTION => NPHP_FIND_ANY_CASE_PART_ADDRESS,
        FIND_LAST_FUNCTION => NPHP_FIND_LAST_PART_ADDRESS,
        FIND_LAST_ANY_CASE_FUNCTION => NPHP_FIND_LAST_ANY_CASE_PART_ADDRESS,
        CUT_FOUND_ALIAS_FUNCTION => NPHP_CUT_FOUND_ALIAS_PART_ADDRESS,
        CUT_ANY_CASE_FUNCTION => NPHP_CUT_ANY_CASE_PART_ADDRESS,
        CUT_LAST_FUNCTION => NPHP_CUT_LAST_PART_ADDRESS,
        COMPARE_TEXTS_FUNCTION => NPHP_COMPARE_TEXTS_PART_ADDRESS,
        COMPARE_STARTS_FUNCTION => NPHP_COMPARE_STARTS_PART_ADDRESS,
        COMPARE_ANY_CASE_FUNCTION => NPHP_COMPARE_ANY_CASE_PART_ADDRESS,
        COMPARE_STARTS_ANY_CASE_FUNCTION => NPHP_COMPARE_STARTS_ANY_CASE_PART_ADDRESS,
        COLLATE_FUNCTION => NPHP_COLLATE_PART_ADDRESS,
        COMPARE_NATURALLY_FUNCTION => NPHP_COMPARE_NATURALLY_PART_ADDRESS,
        COMPARE_NATURALLY_ANY_CASE_FUNCTION => NPHP_COMPARE_NATURALLY_ANY_CASE_PART_ADDRESS,
        COMPARE_PART_FUNCTION => NPHP_COMPARE_PART_PART_ADDRESS,
        COUNT_FOUND_FUNCTION => NPHP_COUNT_FOUND_PART_ADDRESS,
        REPLACE_PART_FUNCTION => NPHP_REPLACE_PART_PART_ADDRESS,
        COUNT_START_IN_FUNCTION => NPHP_COUNT_START_IN_PART_ADDRESS,
        COUNT_START_OUT_FUNCTION => NPHP_COUNT_START_OUT_PART_ADDRESS,
        CUT_AT_ANY_FUNCTION => NPHP_CUT_AT_ANY_PART_ADDRESS,
        READ_TOKEN_FUNCTION => NPHP_READ_TOKEN_PART_ADDRESS,
        COUNT_WORDS_FUNCTION => NPHP_COUNT_WORDS_PART_ADDRESS,
        COUNT_BYTES_FUNCTION => NPHP_COUNT_BYTES_PART_ADDRESS,
        READ_BYTE_FUNCTION => NPHP_READ_BYTE_PART_ADDRESS,
        CREATE_BYTE_FUNCTION => NPHP_CREATE_BYTE_PART_ADDRESS,
        COMPARE_VERSIONS_FUNCTION => NPHP_COMPARE_VERSIONS_PART_ADDRESS,
        TRIM_BOTH_FUNCTION => NPHP_TRIM_BOTH_PART_ADDRESS,
        JOIN_ITEMS_FUNCTION => NPHP_JOIN_ITEMS_PART_ADDRESS,
        TRANSLATE_TEXT_FUNCTION => NPHP_TRANSLATE_TEXT_PART_ADDRESS,
        REPLACE_TEXTS_FUNCTION => NPHP_REPLACE_TEXTS_PART_ADDRESS,
        TRIM_START_FUNCTION => NPHP_TRIM_START_PART_ADDRESS,
        TRIM_END_FUNCTION => NPHP_TRIM_END_PART_ADDRESS,
        TRIM_END_ALIAS_FUNCTION => NPHP_TRIM_END_ALIAS_PART_ADDRESS,
        REPLACE_ANY_CASE_FUNCTION => NPHP_REPLACE_ANY_CASE_PART_ADDRESS,
        PAD_TEXT_FUNCTION => NPHP_PAD_TEXT_PART_ADDRESS,
        REPEAT_TEXT_FUNCTION => NPHP_REPEAT_TEXT_PART_ADDRESS,
        REVERSE_TEXT_FUNCTION => NPHP_REVERSE_TEXT_PART_ADDRESS,
        LOWER_TEXT_FUNCTION => NPHP_LOWER_TEXT_PART_ADDRESS,
        UPPER_TEXT_FUNCTION => NPHP_UPPER_TEXT_PART_ADDRESS,
        UPPER_FIRST_FUNCTION => NPHP_UPPER_FIRST_PART_ADDRESS,
        LOWER_FIRST_FUNCTION => NPHP_LOWER_FIRST_PART_ADDRESS,
        UPPER_WORDS_FUNCTION => NPHP_UPPER_WORDS_PART_ADDRESS,
        WRAP_WORDS_FUNCTION => NPHP_WRAP_WORDS_PART_ADDRESS,
        BREAK_LINES_FUNCTION => NPHP_BREAK_LINES_PART_ADDRESS,
        SPLIT_CHUNKS_FUNCTION => NPHP_SPLIT_CHUNKS_PART_ADDRESS,
        JOIN_ITEMS_ALIAS_FUNCTION => NPHP_JOIN_ITEMS_ALIAS_PART_ADDRESS,
        SPLIT_TEXT_FUNCTION => NPHP_SPLIT_TEXT_PART_ADDRESS,
        LIST_PIECES_FUNCTION => NPHP_LIST_PIECES_PART_ADDRESS,
        INCREMENT_TEXT_FUNCTION => NPHP_INCREMENT_TEXT_PART_ADDRESS,
        DECREMENT_TEXT_FUNCTION => NPHP_DECREMENT_TEXT_PART_ADDRESS,
        COUNT_ALIKE_FUNCTION => NPHP_COUNT_ALIKE_PART_ADDRESS,
        MEASURE_DISTANCE_FUNCTION => NPHP_MEASURE_DISTANCE_PART_ADDRESS,
        SOUND_CODE_FUNCTION => NPHP_SOUND_CODE_PART_ADDRESS,
        PHONE_CODE_FUNCTION => NPHP_PHONE_CODE_PART_ADDRESS,
        ROTATE_LETTERS_FUNCTION => NPHP_ROTATE_LETTERS_PART_ADDRESS,
        SHUFFLE_TEXT_FUNCTION => NPHP_SHUFFLE_TEXT_PART_ADDRESS,
        STRIP_TAGS_FUNCTION => NPHP_STRIP_TAGS_PART_ADDRESS,
        REORDER_HEBREW_FUNCTION => NPHP_REORDER_HEBREW_PART_ADDRESS,
        READ_FIELDS_FUNCTION => NPHP_READ_FIELDS_PART_ADDRESS,
        COUNT_REPLACED_FUNCTION => NPHP_COUNT_REPLACED_PART_ADDRESS,
        COUNT_REPLACED_ANY_CASE_FUNCTION => NPHP_COUNT_REPLACED_ANY_CASE_PART_ADDRESS,
        MEASURE_ALIKE_FUNCTION => NPHP_MEASURE_ALIKE_PART_ADDRESS,
        _ => NPHP_CALL_TEXT_ADDRESS,
    }
}

/// The entry of its own a function on arrays has in the runtime's piece for
/// them (`runtime/arrays_runtime.rs`), if it has one.
fn find_array_entry(function_number: i64) -> Option<u64> {
    Some(match function_number {
        NAMED_SEARCH_FUNCTION => NPHP_SEARCH_ARRAY_ADDRESS,
        SEARCH_FUNCTION => NPHP_FIND_ARRAY_KEY_ADDRESS,
        NAMED_KEY_FUNCTION => NPHP_HAS_ARRAY_KEY_ADDRESS,
        KEY_EXISTS_FUNCTION => NPHP_HAS_NAMED_KEY_ADDRESS,
        LIST_KEYS_FUNCTION => NPHP_LIST_ARRAY_KEYS_ADDRESS,
        LIST_VALUES_FUNCTION => NPHP_LIST_ARRAY_VALUES_ADDRESS,
        FIRST_KEY_FUNCTION => NPHP_FIND_FIRST_KEY_ADDRESS,
        LAST_KEY_FUNCTION => NPHP_FIND_LAST_KEY_ADDRESS,
        FIRST_VALUE_FUNCTION => NPHP_FIND_FIRST_VALUE_ADDRESS,
        LAST_VALUE_FUNCTION => NPHP_FIND_LAST_VALUE_ADDRESS,
        IS_LIST_FUNCTION => NPHP_CHECK_ARRAY_LIST_ADDRESS,
        COUNT_VALUES_FUNCTION => NPHP_COUNT_ARRAY_VALUES_ADDRESS,
        SUM_FUNCTION => NPHP_ADD_ARRAY_VALUES_ADDRESS,
        PRODUCT_FUNCTION => NPHP_MULTIPLY_ARRAY_VALUES_ADDRESS,
        COLUMN_FUNCTION => NPHP_COLLECT_ARRAY_COLUMN_ADDRESS,
        PICK_KEYS_FUNCTION => NPHP_PICK_ARRAY_KEYS_ADDRESS,
        RANGE_FUNCTION => NPHP_CREATE_NUMBER_RANGE_ADDRESS,
        MERGE_FUNCTION => NPHP_MERGE_ARRAYS_ADDRESS,
        REPLACE_ITEMS_FUNCTION => NPHP_REPLACE_ARRAY_ITEMS_ADDRESS,
        MERGE_DEEP_FUNCTION => NPHP_MERGE_DEEP_ARRAYS_ADDRESS,
        REPLACE_DEEP_FUNCTION => NPHP_REPLACE_DEEP_ITEMS_ADDRESS,
        COMBINE_FUNCTION => NPHP_COMBINE_ARRAYS_ADDRESS,
        FILL_LIST_FUNCTION => NPHP_FILL_NEW_ARRAY_ADDRESS,
        FILL_KEYS_FUNCTION => NPHP_FILL_ARRAY_KEYS_ADDRESS,
        PAD_ARRAY_FUNCTION => NPHP_PAD_ARRAY_ADDRESS,
        FLIP_ARRAY_FUNCTION => NPHP_FLIP_ARRAY_ADDRESS,
        SLICE_ARRAY_FUNCTION => NPHP_SLICE_ARRAY_ADDRESS,
        CHUNK_ARRAY_FUNCTION => NPHP_SPLIT_ARRAY_ADDRESS,
        REVERSE_ARRAY_FUNCTION => NPHP_REVERSE_ARRAY_ADDRESS,
        UNIQUE_VALUES_FUNCTION => NPHP_FIND_UNIQUE_VALUES_ADDRESS,
        CHANGE_CASE_FUNCTION => NPHP_CHANGE_KEY_CASE_ADDRESS,
        PLAN_KEYS_LOOK => NPHP_PLAN_LISTED_KEYS_ADDRESS,
        PLAN_VALUES_LOOK => NPHP_PLAN_LISTED_VALUES_ADDRESS,
        PLAN_COUNTS_LOOK => NPHP_PLAN_VALUE_COUNTS_ADDRESS,
        PLAN_MATCHES_LOOK => NPHP_COUNT_MATCHING_KEYS_ADDRESS,
        PLAN_COLUMN_LOOK => NPHP_PLAN_ROW_COLUMN_ADDRESS,
        PLAN_ROWS_LOOK => NPHP_PLAN_INDEXED_ROWS_ADDRESS,
        PLAN_RANGE_LOOK => NPHP_PLAN_NUMBER_RANGE_ADDRESS,
        PLAN_FLOATS_LOOK => NPHP_PLAN_FLOAT_RANGE_ADDRESS,
        READ_KEYS_LOOK => NPHP_READ_LISTED_KEY_ADDRESS,
        READ_VALUES_LOOK => NPHP_READ_LISTED_VALUE_ADDRESS,
        READ_COUNTS_LOOK => NPHP_READ_VALUE_COUNT_ADDRESS,
        READ_COLUMN_LOOK => NPHP_READ_ROW_COLUMN_ADDRESS,
        READ_ROWS_LOOK => NPHP_READ_INDEXED_ROW_ADDRESS,
        READ_RANGE_LOOK => NPHP_READ_RANGE_NUMBER_ADDRESS,
        READ_FLOATS_LOOK => NPHP_READ_RANGE_FLOAT_ADDRESS,
        COUNT_RESULT_LOOK => NPHP_COUNT_RESULT_ITEMS_ADDRESS,
        COUNT_RANGE_LOOK => NPHP_COUNT_RANGE_ITEMS_ADDRESS,
        SUM_COUNTS_LOOK => NPHP_ADD_VALUE_COUNTS_ADDRESS,
        KEEP_ARRAY_LOOK => NPHP_KEEP_MADE_ARRAY_ADDRESS,
        JOINED_KEY_LOOK => NPHP_HAS_JOINED_KEY_ADDRESS,
        _ => return None,
    })
}

#[cfg(test)]
mod native_compiler_tests {
    use std::cell::Cell;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    thread_local! {
        /// How many bytes of code the program compiled last on this
        /// thread has: its constant data follows them.
        static CODE_SIZE: Cell<usize> = const { Cell::new(0) };
    }

    pub(super) fn keep_code_size(code_size: usize) {
        CODE_SIZE.set(code_size);
    }

    /// The instructions of machine code that hold the processor's lock,
    /// but for those named here (none: a request has one thread). `xchg`
    /// with memory holds it with no prefix.
    const NAMED_LOCKS: [&str; 0] = [];

    fn list_locks(objdump_arguments: &[&str], code_path: &Path) -> Vec<String> {
        let dump_output = Command::new("objdump")
            .args(objdump_arguments)
            .arg("--no-show-raw-insn")
            .arg(code_path)
            .output()
            .expect("objdump, of the tools nphp is built with");
        assert!(dump_output.status.success(), "{}", code_path.display());
        let dump_text = String::from_utf8_lossy(&dump_output.stdout);
        let instruction_lines: Vec<&str> = dump_text
            .lines()
            .filter_map(|dump_line| Some(dump_line.split_once(":\t")?.1.trim()))
            .collect();
        assert!(instruction_lines.len() > 50, "{}", code_path.display());
        instruction_lines
            .into_iter()
            .filter(|instruction_text| {
                instruction_text
                    .split_whitespace()
                    .any(|instruction_word| instruction_word == "lock")
                    || (instruction_text.starts_with("xchg") && instruction_text.contains('('))
            })
            .filter(|instruction_text| !NAMED_LOCKS.contains(instruction_text))
            .map(str::to_owned)
            .collect()
    }

    fn list_comparison_scripts() -> Vec<PathBuf> {
        let comparison_folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../comparison");
        let mut folder_items = vec![
            comparison_folder.clone(),
            comparison_folder.join("same_output"),
        ];
        for folder_entry in std::fs::read_dir(&comparison_folder).expect("the comparison's folder")
        {
            let folder_path = folder_entry.expect("an entry").path();
            if folder_path.is_dir() && folder_path.to_string_lossy().contains("parts-epic-") {
                folder_items.push(folder_path);
            }
        }
        let mut script_items: Vec<PathBuf> = folder_items
            .iter()
            .flat_map(|folder_path| std::fs::read_dir(folder_path).expect("a folder"))
            .map(|folder_entry| folder_entry.expect("an entry").path())
            .filter(|file_path| {
                file_path
                    .extension()
                    .is_some_and(|extension| extension == "php")
            })
            .collect();
        script_items.sort();
        script_items
    }

    /// How many times the code of a script calls a routine of the runtime.
    fn count_routine_calls(source_text: &str, routine_address: u64) -> usize {
        let mut script_program =
            crate::script_reader::read_script_source(source_text.as_bytes(), "calls.php")
                .expect("valid");
        let program_bytes =
            super::compile_native_program(&mut script_program, "/", crate::find_start_settings())
                .expect("compiled")
                .program_bytes;
        let code_offset = super::find_code_file_offset() as usize;
        (code_offset..code_offset + CODE_SIZE.get() - 4)
            .filter(|&call_offset| {
                let distance_bytes = program_bytes[call_offset + 1..call_offset + 5]
                    .try_into()
                    .expect("four bytes");
                let next_address = super::CODE_ADDRESS + call_offset as u64 + 5;
                program_bytes[call_offset] == 0xE8
                    && next_address.wrapping_add_signed(i32::from_le_bytes(distance_bytes).into())
                        == routine_address
            })
            .count()
    }

    /// `constant` and `defined` of a name in a variable are read with no
    /// call in both copies of a loop: the ordinary one and the one for
    /// whole numbers.
    #[test]
    fn read_named_constants_in_both_copies() {
        for (call_text, call_count) in [
            ("$sum = $sum + constant($name);", 2),
            ("if (defined($name)) { $sum++; }", 2),
            ("$sum++;", 0),
        ] {
            let source_text = format!(
                "<?php\ndefine('LIMIT', 3);\n$name = 'LIMIT';\n$sum = 0;\nfor ($i = 0; $i < 9; $i++) {{ {call_text} }}\necho $sum;\n"
            );
            assert_eq!(
                count_routine_calls(&source_text, super::NPHP_READ_CONSTANT_NAMED_ADDRESS),
                call_count,
                "{call_text}"
            );
        }
    }

    /// The count of uses of a block is changed by a plain addition, in
    /// the runtime and in the code of every script of the comparison
    /// (dev-docs/06-memory-design.md).
    #[test]
    fn use_no_locked_instruction() {
        let piece_folder = Path::new(env!("OUT_DIR"));
        let is_extension_piece = |file_name: &str| {
            file_name.starts_with("extension_runtime_") && file_name.ends_with(".elf")
        };
        let extension_pieces: Vec<String> = std::fs::read_dir(piece_folder)
            .expect("the pieces")
            .filter_map(|folder_entry| folder_entry.ok()?.file_name().into_string().ok())
            .filter(|file_name| is_extension_piece(file_name))
            .collect();
        assert!(!extension_pieces.is_empty());
        let own_pieces = [
            "native_runtime.elf",
            "names_runtime.elf",
            "numbers_runtime.elf",
            "arrays_runtime.elf",
            "texts_runtime.elf",
            "eval_runtime.elf",
        ];
        let extension_pieces = extension_pieces.iter().map(String::as_str);
        for piece_name in own_pieces.into_iter().chain(extension_pieces) {
            let piece_path = piece_folder.join(piece_name);
            assert_eq!(
                list_locks(&["-d"], &piece_path),
                Vec::<String>::new(),
                "{piece_name}"
            );
        }
        let script_items = list_comparison_scripts();
        assert!(script_items.len() > 100);
        let code_path = std::env::temp_dir().join(format!("nphp-locks-{}", std::process::id()));
        for script_path in script_items {
            let path_text = script_path.to_str().expect("utf-8");
            let mut script_program =
                crate::read_script_program(&script_path, path_text, crate::FileReading::ReadOnce)
                    .unwrap_or_else(|script_error| panic!("{path_text}: {script_error:?}"));
            let program_bytes = super::compile_native_program(
                &mut script_program,
                "/",
                crate::find_start_settings(),
            )
            .unwrap_or_else(|script_error| panic!("{path_text}: {script_error:?}"))
            .program_bytes;
            let code_offset = super::find_code_file_offset() as usize;
            std::fs::write(
                &code_path,
                &program_bytes[code_offset..code_offset + CODE_SIZE.get()],
            )
            .expect("a file for the code");
            assert_eq!(
                list_locks(&["-D", "-b", "binary", "-m", "i386:x86-64"], &code_path),
                Vec::<String>::new(),
                "{path_text}"
            );
        }
        let _ = std::fs::remove_file(&code_path);
    }
}
