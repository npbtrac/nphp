//! Where things are in a compiled program, shared by nphp's compiler
//! (`native_compiler.rs`) and the runtime every compiled program carries
//! (`runtime/native_runtime.rs`), so the two agree.
//!
//! A compiled program is one static ELF file: its headers, then the
//! runtime at [`RUNTIME_ADDRESS`], then the code nphp writes for the
//! script, then the script's constant data. Its memory (the variables,
//! the output buffer, the strings' heap state) starts at
//! [`DATA_ADDRESS`] and is pointed to by rbx while the program runs.
//!
//! The runtime's other pieces are far from the program's code, and no two
//! that a loop runs in turn are a multiple of 4 MiB apart: a processor
//! that keeps what it learned of a jump by the low 22 bits of its address
//! takes one for the other then, and guesses wrong (`space-strings.php`,
//! epic 34, took 15 ms or 32 ms by where the linker had put a function).
//! So each has its own place in those 4 MiB: the runtime every program
//! has and the program's code are at 0, the piece for arrays at 1 MiB,
//! those of extensions from 1.25 MiB on, then those for numbers, for names
//! and for types at 2, 3 and 3.75 MiB, and the one for `eval` from 2 MiB on.

/// Where the program's file is loaded.
pub const CODE_ADDRESS: u64 = 0x0040_0000;
/// Where the runtime is loaded: the first page after the headers.
pub const RUNTIME_ADDRESS: u64 = CODE_ADDRESS + 0x1000;
/// Where the program's memory starts.
pub const DATA_ADDRESS: u64 = 0x4000_0000;
/// Where the runtime's piece for variables found by name
/// (`runtime/names_runtime.rs`) is loaded, in a program that has one:
/// 1 MiB below the program's memory, but for 16 KiB: of its 88 KiB of
/// constant data, what most programs read is in the last 40 (`build.rs`),
/// and Linux maps 64 KiB at a time, from a multiple of 64 KiB on.
pub const NAMES_RUNTIME_ADDRESS: u64 = DATA_ADDRESS - 0x10_0000 + 0x4000;
/// Where the runtime's piece for PHP's functions on numbers
/// (`runtime/numbers_runtime.rs`) is loaded, in a program that can call
/// one: the 1 MiB below the piece for names.
pub const NUMBERS_RUNTIME_ADDRESS: u64 = DATA_ADDRESS - 0x20_0000;
/// Where the runtime's piece for PHP's functions on arrays
/// (`runtime/arrays_runtime.rs`) is loaded, in a program that can call one:
/// the 1 MiB below the piece for numbers.
pub const ARRAYS_RUNTIME_ADDRESS: u64 = NUMBERS_RUNTIME_ADDRESS - 0x10_0000;
/// Where the runtime's piece for PHP's functions that print a value or
/// make a string from a format (`runtime/texts_runtime.rs`, epic 20, story
/// 2) is loaded, in a program that can call one: the 2 MiB below the piece
/// for arrays (it takes more than 1 while it counts for the profile).
pub const TEXTS_RUNTIME_ADDRESS: u64 = ARRAYS_RUNTIME_ADDRESS - 0x20_0000;
/// With the count of a call's values the piece for arrays gets: the call's
/// file has `strict_types`.
#[allow(dead_code)]
pub const STRICT_CALL_FACT: u64 = 1 << 8;
/// What `nphp_change_array` is told of a call, above the count of its
/// values: that its file has `strict_types`, that the values are those of
/// an array, and that something looks at what the function gives.
pub const CHANGE_STRICT_FACT: u64 = 1 << 32;
/// Where the facts of a join with elements written in the call have the bits
/// of its keys in two parts.
#[allow(dead_code)]
pub const KEY_PARTS_SHIFT: u32 = 16;
pub const CHANGE_SPREAD_FACT: u64 = 1 << 33;
pub const CHANGE_RESULT_FACT: u64 = 1 << 34;
/// Where the facts of a call that gives a string hold the address of its
/// target's cell, whose string it may write over; 0 for none.
#[allow(dead_code)]
pub const TARGET_CELL_SHIFT: u32 = 16;
/// Where the runtime's piece for types (`runtime/types_runtime.rs`) is
/// loaded, in a program that has one: the last 256 KiB there.
pub const TYPES_RUNTIME_ADDRESS: u64 = DATA_ADDRESS - 0x4_0000;
/// Where the runtime's piece for `eval` (`runtime/eval_runtime.rs`: nphp's
/// reader and interpreter) is loaded, in a program that uses `eval`.
pub const EVAL_RUNTIME_ADDRESS: u64 = DATA_ADDRESS - 0x1000_0000 + 0x20_0000;
/// Where the program's own code and constant data may end.
pub const CODE_END_ADDRESS: u64 = EVAL_RUNTIME_ADDRESS;

/// The fields of the program's memory for `eval`, from the first one
/// that runs: the routine that finds a function code from `eval`
/// declared ([`EVAL_FIND_FIELD`]), the one that calls it
/// ([`EVAL_CALL_FIELD`]), and the piece's state ([`EVAL_STATE_FIELD`]).
/// 0 until then.
pub const EVAL_FIND_FIELD: u32 = 368;
pub const EVAL_CALL_FIELD: u32 = 376;
pub const EVAL_STATE_FIELD: u32 = 384;
/// What the compiled code gives the piece for `eval` (its tables, and
/// its routines for output, errors and calls): 8 addresses.
pub const EVAL_LINKS_FIELD: u32 = 392;
pub const EVAL_LINKS_SIZE: u32 = 64;
pub const EVAL_FIND_ADDRESS: u64 = DATA_ADDRESS + EVAL_FIND_FIELD as u64;
pub const EVAL_CALL_ADDRESS: u64 = DATA_ADDRESS + EVAL_CALL_FIELD as u64;
pub const EVAL_STATE_ADDRESS: u64 = DATA_ADDRESS + EVAL_STATE_FIELD as u64;
pub const EVAL_LINKS_ADDRESS: u64 = DATA_ADDRESS + EVAL_LINKS_FIELD as u64;
/// Where the site's root is when the program runs (epic 16, story 1):
/// the address of its bytes and their length, found once when the
/// program starts (`nphp_find_site_root`): the folder the program file is
/// in, with every link followed, or the folder given with `--root`.
pub const ROOT_ADDRESS_FIELD: u32 = 456;
pub const ROOT_LENGTH_FIELD: u32 = 464;
/// The room for the root's bytes, as Linux's longest path.
pub const ROOT_BUFFER_SIZE: u32 = 4096;
/// The level of errors reported (`error_reporting`), kept as its bits
/// xor `E_ALL`, so that the memory's zeros say `E_ALL` (epic 16, story 2).
pub const ERROR_LEVEL_FIELD: u32 = 472;
/// The address of the block where the runtime keeps the messages of
/// warnings until the compiled code prints them with their place; 0
/// until the first one.
pub const PENDING_FIELD: u32 = 480;
/// How many bytes that block has.
pub const PENDING_SIZE: u64 = 8192;
/// The address of the record of the innermost include that runs, which
/// the code keeps on the stack while the included file runs (0 when
/// none): for the stack traces of PHP's errors.
pub const INCLUDE_TOP_FIELD: u32 = 488;
/// The address of the program's routine that prints bytes, a C function
/// (bytes, length), set when it starts.
pub const OUTPUT_LINK_FIELD: u32 = 496;
/// The address of the table of the places the code calls functions and
/// includes files from, for stack traces (`runtime/stop_reports.rs`).
pub const TRACE_TABLE_FIELD: u32 = 504;
const _: () = assert!(TRACE_TABLE_FIELD + 8 <= 512);
/// Where the stack the script runs on ends (its top), and how low calls
/// may take it (1 MiB above its bottom).
pub const STACK_TOP_FIELD: u32 = 344;
pub const STACK_LIMIT_FIELD: u32 = 352;
pub const ERROR_LEVEL_ADDRESS: u64 = DATA_ADDRESS + ERROR_LEVEL_FIELD as u64;
pub const PENDING_ADDRESS: u64 = DATA_ADDRESS + PENDING_FIELD as u64;
pub const ROOT_ADDRESS_ADDRESS: u64 = DATA_ADDRESS + ROOT_ADDRESS_FIELD as u64;
pub const ROOT_LENGTH_ADDRESS: u64 = DATA_ADDRESS + ROOT_LENGTH_FIELD as u64;
/// A 16-byte cell, where a function puts what it gives for its caller
/// to take: the caller leaves it with no value.
pub const RETURN_CELL_FIELD: u32 = 104;
pub const RETURN_CELL_ADDRESS: u64 = DATA_ADDRESS + RETURN_CELL_FIELD as u64;

/// The strings' heap state ([`crate::text_heap::HeapState`]), at this
/// offset of the program's memory, and what the runtime keeps after it.
pub const HEAP_STATE_FIELD: u32 = 1024;
pub const HEAP_STATE_SIZE: u32 = HEAP_LISTS_SIZE + 6160 + ASKED_SHARING_SIZE;
/// The state itself: the lists of freed blocks, and three numbers. Other
/// fields of the program follow it.
pub const HEAP_LISTS_SIZE: u32 = 568;
/// The heap state's address, which the runtime uses directly.
pub const HEAP_STATE_ADDRESS: u64 = DATA_ADDRESS + HEAP_STATE_FIELD as u64;
/// The address of the block of the settings the script changed
/// (`runtime/program_settings.rs`), 0 until `ini_set` changes one (epic
/// 16, story 4); after the heap's state.
pub const SETTINGS_STATE_FIELD: u32 = HEAP_STATE_FIELD + HEAP_LISTS_SIZE;
pub const SETTINGS_STATE_ADDRESS: u64 = DATA_ADDRESS + SETTINGS_STATE_FIELD as u64;
/// The address of the block of the error handler and the functions for
/// the end of the script (`runtime/error_handlers.rs`), 0 until a
/// function sets one (epic 16, story 3); after the
/// heap's state.
pub const HANDLER_STATE_FIELD: u32 = HEAP_STATE_FIELD + HEAP_LISTS_SIZE + 8;
pub const HANDLER_STATE_ADDRESS: u64 = DATA_ADDRESS + HANDLER_STATE_FIELD as u64;
/// The address of the program's routine that calls a function by its
/// number for the runtime, a C function (number, the first of the
/// values' cells, how many, the record of the place the call shows, the
/// frame it is made from): 0 in a program that calls nothing by name.
pub const HANDLER_CALL_FIELD: u32 = HEAP_STATE_FIELD + HEAP_LISTS_SIZE + 16;
pub const HANDLER_CALL_ADDRESS: u64 = DATA_ADDRESS + HANDLER_CALL_FIELD as u64;
const _: () = assert!(HANDLER_CALL_FIELD + 8 <= SCRATCH_FIELD);
/// How PHP's messages are shown (`display_errors`, `log_errors`), as
/// [`crate::php_messages::ShowRule::create_field_value`] keeps it: zeros
/// say PHP's built-in rule.
pub const SHOW_RULE_FIELD: u32 = HEAP_STATE_FIELD + HEAP_LISTS_SIZE + 24;
pub const SHOW_RULE_ADDRESS: u64 = DATA_ADDRESS + SHOW_RULE_FIELD as u64;
/// The address of the settings the program was compiled with, in its
/// constant data: their length (8 bytes), then their records
/// ([`crate::php_settings::SettingsBlock`]); 0 for PHP's built-in ones.
pub const SETTINGS_BLOCK_FIELD: u32 = HEAP_STATE_FIELD + HEAP_LISTS_SIZE + 32;
pub const SETTINGS_BLOCK_ADDRESS: u64 = DATA_ADDRESS + SETTINGS_BLOCK_FIELD as u64;
const _: () = assert!(SETTINGS_BLOCK_FIELD + 8 <= SCRATCH_FIELD);

/// Room for a number's text, which the runtime writes when a number is
/// printed (after the heap's state).
pub const SCRATCH_FIELD: u32 = HEAP_STATE_FIELD + HEAP_LISTS_SIZE + 40;
pub const SCRATCH_SIZE: u32 = 64;
pub const SCRATCH_ADDRESS: u64 = DATA_ADDRESS + SCRATCH_FIELD as u64;
/// Where the runtime writes the message of an operation that fails.
pub const MESSAGE_FIELD: u32 = HEAP_STATE_FIELD + HEAP_LISTS_SIZE + 104;
pub const MESSAGE_SIZE: u32 = 224;
pub const MESSAGE_ADDRESS: u64 = DATA_ADDRESS + MESSAGE_FIELD as u64;
/// The memory limit (epic 16, story 5), in bytes, kept xor
/// [`BUILT_IN_MEMORY_LIMIT`] so that the memory's zeros say PHP's 128 MiB;
/// `u64::MAX` for none. The compiled code stores it when the program
/// starts with another, and `ini_set` changes it.
pub const MEMORY_LIMIT_FIELD: u32 = MESSAGE_FIELD + MESSAGE_SIZE;
/// The most memory the script held, as the memory limit counts it.
pub const MEMORY_PEAK_FIELD: u32 = MEMORY_LIMIT_FIELD + 8;
/// How many bytes the script asked for when it passed the memory limit,
/// for the error's message; 0 when it didn't.
pub const MEMORY_SHORTAGE_FIELD: u32 = MEMORY_LIMIT_FIELD + 16;
/// The bytes of the frames of the calls code from `eval` runs.
pub const EVAL_FRAMES_FIELD: u32 = MEMORY_LIMIT_FIELD + 24;
/// Not 0 when the script passed its time limit (epic 16, story 6) and
/// hasn't stopped yet: the timer's signal sets it.
pub const TIME_PENDING_FIELD: u32 = MEMORY_LIMIT_FIELD + 32;
/// `max_execution_time` as the script set it last, in seconds.
pub const TIME_LIMIT_FIELD: u32 = MEMORY_LIMIT_FIELD + 40;
/// The number of the program's timer plus 1; 0 until a limit is set.
pub const TIMER_FIELD: u32 = MEMORY_LIMIT_FIELD + 48;
/// Which build of glibc's `pow` the processor takes, found the first
/// time `**` works on a float (`src/float_power.rs`): 0 until then.
pub const POWER_PATH_FIELD: u32 = MEMORY_LIMIT_FIELD + 56;
/// The exit status the program ends with: 0, 255 after an error of
/// PHP's, or what `exit` gave last (epic 17, story 7).
pub const EXIT_STATUS_FIELD: u32 = MEMORY_LIMIT_FIELD + 64;
/// Where the lists of small pieces of memory of the interpreter for code
/// from `eval` are (`src/small_blocks.rs`); 0 until it asks for one.
pub const SMALL_BLOCKS_FIELD: u32 = MEMORY_LIMIT_FIELD + 72;
pub const SMALL_BLOCKS_ADDRESS: u64 = DATA_ADDRESS + SMALL_BLOCKS_FIELD as u64;
/// When the program's timer was set last, as the processor's counter
/// says (`src/script_clock.rs`); 0 when it isn't running.
pub const TIMER_START_FIELD: u32 = MEMORY_LIMIT_FIELD + 80;
pub const TIMER_START_ADDRESS: u64 = DATA_ADDRESS + TIMER_START_FIELD as u64;
/// How many seconds of the time limit passed, counted by the timer's
/// signal.
pub const TIME_PASSED_FIELD: u32 = MEMORY_LIMIT_FIELD + 88;
pub const TIME_PASSED_ADDRESS: u64 = DATA_ADDRESS + TIME_PASSED_FIELD as u64;
/// The shape of the tables of variables made by name: a count each
/// grow or release of one adds 1 to, so that the cells places that read
/// or write a variable by name kept are not used again
/// (`runtime/variable_names.rs`, since improvement 15.2).
pub const NAME_SHAPE_FIELD: u32 = MEMORY_LIMIT_FIELD + 96;
pub const NAME_SHAPE_ADDRESS: u64 = DATA_ADDRESS + NAME_SHAPE_FIELD as u64;
/// The bytes of what one place that reads or writes a variable by name
/// keeps: the cells its last 4 names found.
pub const NAME_SITE_SIZE: u32 = 208;
/// The two numbers the hashes of the program's arrays start from (epic
/// 18), 8 bytes each: 0 until the first table of a run picks them.
pub const HASH_SEED_FIELD: u32 = MEMORY_LIMIT_FIELD + 104;
pub const HASH_SEED_ADDRESS: u64 = DATA_ADDRESS + HASH_SEED_FIELD as u64;
/// The places whole-number keys of tables were last found at
/// (`array_blocks.rs`, since improvement 18.1), 2 bytes each (4 bytes
/// each, and 256 of them, until improvement 18.2).
pub const NUMBER_HINTS_FIELD: u32 = HASH_SEED_FIELD + 16;
pub const NUMBER_HINT_COUNT: usize = 2048;
pub const NUMBER_HINTS_ADDRESS: u64 = DATA_ADDRESS + NUMBER_HINTS_FIELD as u64;
const _: () = assert!(
    NUMBER_HINTS_FIELD + 2 * NUMBER_HINT_COUNT as u32 <= HEAP_STATE_FIELD + HEAP_STATE_SIZE
);
const _: () = assert!(NUMBER_HINTS_FIELD.is_multiple_of(4));
/// In the shape of a `foreach` whose turns the runtime runs at once
/// (`nphp_walk_turns`): its body adds the key, not the value.
pub const WALK_ADDS_KEY: u64 = 1 << 16;
/// In that shape: its counter is stepped down, not up.
pub const WALK_STEPS_DOWN: u64 = 1 << 17;
/// Up to how many bytes of strings and arrays the memory limit and the
/// stack's limit were last looked at for (`script_memory.rs`, since
/// improvement 18.2): 0 when each block is to be looked at.
pub const CHECKED_BYTES_FIELD: u32 = NUMBER_HINTS_FIELD + 2 * NUMBER_HINT_COUNT as u32;
pub const CHECKED_BYTES_ADDRESS: u64 = DATA_ADDRESS + CHECKED_BYTES_FIELD as u64;
const _: () = assert!(CHECKED_BYTES_FIELD + 8 <= HEAP_STATE_FIELD + HEAP_STATE_SIZE);
/// The freed arrays of one element the program keeps for the next ones
/// made (`array_blocks.rs`, since improvement 18.2): the address of a
/// block each, 0 for none.
pub const KEPT_BLOCKS_FIELD: u32 = CHECKED_BYTES_FIELD + 8;
pub const KEPT_BLOCK_COUNT: usize = 9;
pub const KEPT_BLOCKS_ADDRESS: u64 = DATA_ADDRESS + KEPT_BLOCKS_FIELD as u64;
/// The places the keys of large tables were last found at
/// (`array_blocks.rs`, since improvement 18.3), 8 bytes each: the place,
/// under a number worked out of the table's address and the key.
pub const RECENT_PLACES_FIELD: u32 = KEPT_BLOCKS_FIELD + 8 * KEPT_BLOCK_COUNT as u32;
pub const RECENT_PLACE_COUNT: usize = 32;
pub const RECENT_PLACES_ADDRESS: u64 = DATA_ADDRESS + RECENT_PLACES_FIELD as u64;
const _: () = assert!(
    RECENT_PLACES_FIELD + 8 * RECENT_PLACE_COUNT as u32 <= HEAP_STATE_FIELD + HEAP_STATE_SIZE
);
const _: () = assert!(RECENT_PLACES_FIELD.is_multiple_of(8));
const _: () =
    assert!(KEPT_BLOCKS_FIELD + 8 * KEPT_BLOCK_COUNT as u32 <= HEAP_STATE_FIELD + HEAP_STATE_SIZE);
/// The routine of the piece for `eval` that finds a parameter of a
/// function code from `eval` declared, by its name (epic 19): 0 until
/// that piece starts.
pub const EVAL_PARAMETER_FIELD: u32 = RECENT_PLACES_FIELD + 8 * RECENT_PLACE_COUNT as u32;
pub const EVAL_PARAMETER_ADDRESS: u64 = DATA_ADDRESS + EVAL_PARAMETER_FIELD as u64;
const _: () = assert!(EVAL_PARAMETER_FIELD + 8 <= HEAP_STATE_FIELD + HEAP_STATE_SIZE);
/// The routine of the piece for `eval` that says where a function code
/// from `eval` declared is declared; 0 until the first `eval`.
pub const EVAL_PLACE_FIELD: u32 = EVAL_PARAMETER_FIELD + 8;
pub const EVAL_PLACE_ADDRESS: u64 = DATA_ADDRESS + EVAL_PLACE_FIELD as u64;
const _: () = assert!(EVAL_PLACE_FIELD + 8 <= HEAP_STATE_FIELD + HEAP_STATE_SIZE);
/// Who made the last call by name ([`crate::value_types::CallRule`]'s
/// number), for the functions of code from `eval` and nphp's own (epic
/// 19): a program none of whose code can have `declare(strict_types=1)`
/// leaves it 0.
pub const CALL_RULE_FIELD: u32 = EVAL_PLACE_FIELD + 8;
pub const CALL_RULE_ADDRESS: u64 = DATA_ADDRESS + CALL_RULE_FIELD as u64;
const _: () = assert!(CALL_RULE_FIELD + 8 <= HEAP_STATE_FIELD + HEAP_STATE_SIZE);
const _: () = assert!(HASH_SEED_FIELD + 16 <= HEAP_STATE_FIELD + HEAP_STATE_SIZE);
/// Added to the number of a use of a scope (`nphp_use_scope`) in a file
/// with `declare(strict_types=1)`.
pub const STRICT_SCOPE_USE: u64 = 0x100;
/// The script's own scope (epic 18, story 6): the address of its first
/// variable and of its table of names, 0 in a program that finds none of
/// its variables by name; then what the runtime's piece for `eval` has to
/// know of the program ([`REACHES_GLOBALS_USE`] and the two after it).
pub const GLOBAL_BASE_FIELD: u32 = CALL_RULE_FIELD + 8;
pub const GLOBAL_TABLE_FIELD: u32 = CALL_RULE_FIELD + 16;
pub const GLOBAL_USE_FIELD: u32 = CALL_RULE_FIELD + 24;
/// A function of the program can reach the script's variables through
/// `$GLOBALS`, or run code that arrives, which can.
pub const REACHES_GLOBALS_USE: u64 = 1;
/// One may give one of those a reference (`ScriptProgram::links_globals`).
pub const LINKS_GLOBALS_USE: u64 = 2;
/// The program makes references at all.
pub const MAKES_REFERENCES_USE: u64 = 4;
pub const GLOBAL_BASE_ADDRESS: u64 = DATA_ADDRESS + GLOBAL_BASE_FIELD as u64;
pub const GLOBAL_TABLE_ADDRESS: u64 = DATA_ADDRESS + GLOBAL_TABLE_FIELD as u64;
pub const GLOBAL_USE_ADDRESS: u64 = DATA_ADDRESS + GLOBAL_USE_FIELD as u64;
/// How many files were included: each file's mark is the number it was,
/// for `get_included_files`.
pub const INCLUDE_COUNT_FIELD: u32 = CALL_RULE_FIELD + 32;
pub const INCLUDE_COUNT_ADDRESS: u64 = DATA_ADDRESS + INCLUDE_COUNT_FIELD as u64;
/// The addresses of the table of the files the program carries and of
/// their marks, 8 bytes each (`runtime/included_files.rs`).
pub const INCLUDE_TABLE_FIELD: u32 = CALL_RULE_FIELD + 40;
pub const INCLUDE_MARKS_FIELD: u32 = CALL_RULE_FIELD + 48;
pub const INCLUDE_TABLE_ADDRESS: u64 = DATA_ADDRESS + INCLUDE_TABLE_FIELD as u64;
pub const INCLUDE_MARKS_ADDRESS: u64 = DATA_ADDRESS + INCLUDE_MARKS_FIELD as u64;
/// The routine of the piece for `eval` that adds the functions code that
/// arrived declared, or the files it included, to a list; 0 until the
/// first `eval`.
pub const EVAL_LIST_FIELD: u32 = CALL_RULE_FIELD + 56;
pub const EVAL_LIST_ADDRESS: u64 = DATA_ADDRESS + EVAL_LIST_FIELD as u64;
const _: () = assert!(EVAL_LIST_FIELD + 8 <= HEAP_STATE_FIELD + HEAP_STATE_SIZE);
/// The list `get_included_files` gave last (`runtime/included_files.rs`):
/// the address of its array, 0 for none, then how many files were
/// included when it was made, 8 bytes each.
pub const FILE_LIST_FIELD: u32 = CALL_RULE_FIELD + 64;
pub const FILE_LIST_ADDRESS: u64 = DATA_ADDRESS + FILE_LIST_FIELD as u64;
/// The strings of the short keys read last (`key_texts.rs`, `KeptKey`,
/// since improvement 18.3), 16 bytes for each.
pub const KEPT_KEYS_FIELD: u32 = FILE_LIST_FIELD + 16;
pub const KEPT_KEYS_SIZE: u32 = 1024;
pub const KEPT_KEYS_ADDRESS: u64 = DATA_ADDRESS + KEPT_KEYS_FIELD as u64;
/// The last string key a table was found not to have (`array_blocks.rs`,
/// `LastMiss`, since improvement 18.3).
pub const LAST_MISS_FIELD: u32 = KEPT_KEYS_FIELD + KEPT_KEYS_SIZE;
pub const LAST_MISS_SIZE: u32 = 32;
pub const LAST_MISS_ADDRESS: u64 = DATA_ADDRESS + LAST_MISS_FIELD as u64;
/// The address of the block that keeps the generator of `rand` and
/// `mt_rand` once the script gave a seed (`src/seeded_source.rs`); 0 when
/// it gave none.
pub const SEEDED_STATE_FIELD: u32 = LAST_MISS_FIELD + LAST_MISS_SIZE;
pub const SEEDED_STATE_ADDRESS: u64 = DATA_ADDRESS + SEEDED_STATE_FIELD as u64;
/// The address of the routine that calls a number function found by its
/// name (`runtime/numbers_runtime.rs`), in a program that carries it.
pub const NUMBER_CALL_FIELD: u32 = SEEDED_STATE_FIELD + 8;
pub const NUMBER_CALL_ADDRESS: u64 = DATA_ADDRESS + NUMBER_CALL_FIELD as u64;
/// The same for a function on arrays (`runtime/arrays_runtime.rs`).
pub const ARRAY_CALL_FIELD: u32 = NUMBER_CALL_FIELD + 8;
pub const ARRAY_CALL_ADDRESS: u64 = DATA_ADDRESS + ARRAY_CALL_FIELD as u64;
/// The same for a function that prints or formats
/// (`runtime/texts_runtime.rs`).
pub const TEXT_CALL_FIELD: u32 = ARRAY_CALL_FIELD + 8;
pub const TEXT_CALL_ADDRESS: u64 = DATA_ADDRESS + TEXT_CALL_FIELD as u64;
/// The address of the table of the extensions the program carries (epic
/// 34, story 1; `runtime/extension_links.rs`), in its constant data; 0 for
/// none.
pub const EXTENSION_TABLE_FIELD: u32 = TEXT_CALL_FIELD + 8;
pub const EXTENSION_TABLE_ADDRESS: u64 = DATA_ADDRESS + EXTENSION_TABLE_FIELD as u64;
/// How many calls the extensions' functions make of the script's run
/// inside each other (`MAX_CALLBACK_DEPTH`).
pub const CALLBACK_DEPTH_FIELD: u32 = EXTENSION_TABLE_FIELD + 8;
pub const CALLBACK_DEPTH_ADDRESS: u64 = DATA_ADDRESS + CALLBACK_DEPTH_FIELD as u64;
/// The record of the place (`runtime/stop_reports.rs`) where code from
/// `eval` calls a function of an extension; 0 when no such call runs.
pub const EVAL_SPOT_FIELD: u32 = CALLBACK_DEPTH_FIELD + 8;
pub const EVAL_SPOT_ADDRESS: u64 = DATA_ADDRESS + EVAL_SPOT_FIELD as u64;
/// The address of the cell a function on arrays gives its value to, for the
/// one call that is run: when that is an array nothing else uses, the new
/// one may take its block. 0 for none; an entry of
/// `runtime/arrays_runtime.rs` leaves 0.
pub const SPARE_CELL_FIELD: u32 = EVAL_SPOT_FIELD + 8;
pub const SPARE_CELL_ADDRESS: u64 = DATA_ADDRESS + SPARE_CELL_FIELD as u64;
/// The address of the record of the last loop by reference started, of
/// those that run (`src/walk_records.rs`); 0 for none.
pub const WALK_RECORD_FIELD: u32 = SPARE_CELL_FIELD + 8;
#[allow(dead_code)]
pub const WALK_RECORD_ADDRESS: u64 = DATA_ADDRESS + WALK_RECORD_FIELD as u64;
/// What `strtok` keeps between calls (`TokenState` in
/// `runtime/array_items.rs`): a cell with its string, no value for none,
/// then where in it the next call goes on.
pub const TOKEN_STATE_FIELD: u32 = WALK_RECORD_FIELD + 8;
#[allow(dead_code)]
pub const TOKEN_STATE_ADDRESS: u64 = DATA_ADDRESS + TOKEN_STATE_FIELD as u64;
#[allow(dead_code)]
pub const TOKEN_PLACE_ADDRESS: u64 = TOKEN_STATE_ADDRESS + 16;
/// Whether the code of the functions on strings in the piece for `eval` can
/// be run yet (`runtime/late_code.rs`): 0 until one is called.
pub const LATE_CODE_FIELD: u32 = TOKEN_STATE_FIELD + 24;
#[allow(dead_code)]
pub const LATE_CODE_ADDRESS: u64 = DATA_ADDRESS + LATE_CODE_FIELD as u64;
/// The call that calls a function of an extension with [`USER_CALL_FLAG`]
/// (`UserCall` in `runtime/value_cells.rs`): right only until something
/// else is called, so the extension's piece reads it first.
pub const USER_CALL_FIELD: u32 = LATE_CODE_FIELD + 8;
/// In place of the length of a name in the table of the script's
/// functions: that of a closure, which no name finds.
pub const HIDDEN_NAME_LENGTH: u32 = u32::MAX;
/// In the table of the script's functions: with the length of a
/// parameter's name, that it is `&$name`; with the count of the parameters
/// a call must give, that the function has `&...$rest`, and that it gives a
/// reference.
pub const SHARED_PARAMETER_FLAG: u32 = 1 << 31;
pub const SHARED_REST_FLAG: u32 = 1 << 30;
pub const SHARED_RESULT_FLAG: u32 = 1 << 31;
/// The address of the closure called last, whose values its function
/// takes when it starts (epic 19, story 5).
pub const CALLED_CLOSURE_FIELD: u32 = USER_CALL_FIELD + 8;
pub const CALLED_CLOSURE_ADDRESS: u64 = DATA_ADDRESS + CALLED_CLOSURE_FIELD as u64;
/// The routine of the piece for `eval` that finds the functions of the
/// closures of code from `eval`; 0 until that piece starts.
pub const EVAL_CLOSURE_FIELD: u32 = CALLED_CLOSURE_FIELD + 8;
pub const EVAL_CLOSURE_ADDRESS: u64 = DATA_ADDRESS + EVAL_CLOSURE_FIELD as u64;
/// The functions of code from `eval` whose parameters calls asked about
/// last, each in the entry the lowest bits of its number say: its number (0
/// for none), then where what it takes by reference is (`FoundSharing` in
/// `runtime/closure_calls.rs`; 0 when it takes nothing so). A call asks
/// about each of its values.
pub const ASKED_SHARING_FIELD: u32 = EVAL_CLOSURE_FIELD + 8;
#[allow(dead_code)]
pub const ASKED_SHARING_ADDRESS: u64 = DATA_ADDRESS + ASKED_SHARING_FIELD as u64;
pub const ASKED_SHARING_COUNT: usize = 4;
const ASKED_SHARING_SIZE: u32 = 16 * ASKED_SHARING_COUNT as u32;
#[allow(dead_code)]
pub const USER_CALL_ADDRESS: u64 = DATA_ADDRESS + USER_CALL_FIELD as u64;
/// The fields of the heap, of arrays, of scopes, of the piece for
/// `eval` and of extensions, each with its size, in the order they are in: none may be where
/// another is, and the last ends where the fields here do.
const LAST_FIELD_ITEMS: [(u32, u32); 32] = [
    (HEAP_STATE_FIELD, HEAP_LISTS_SIZE),
    (SETTINGS_STATE_FIELD, 8),
    (NAME_SHAPE_FIELD, 8),
    (HASH_SEED_FIELD, 16),
    (NUMBER_HINTS_FIELD, 2 * NUMBER_HINT_COUNT as u32),
    (CHECKED_BYTES_FIELD, 8),
    (KEPT_BLOCKS_FIELD, 8 * KEPT_BLOCK_COUNT as u32),
    (RECENT_PLACES_FIELD, 8 * RECENT_PLACE_COUNT as u32),
    (EVAL_PARAMETER_FIELD, 8),
    (EVAL_PLACE_FIELD, 8),
    (CALL_RULE_FIELD, 8),
    (GLOBAL_BASE_FIELD, 8),
    (GLOBAL_TABLE_FIELD, 8),
    (GLOBAL_USE_FIELD, 8),
    (INCLUDE_COUNT_FIELD, 8),
    (INCLUDE_TABLE_FIELD, 8),
    (INCLUDE_MARKS_FIELD, 8),
    (EVAL_LIST_FIELD, 8),
    (FILE_LIST_FIELD, 16),
    (KEPT_KEYS_FIELD, KEPT_KEYS_SIZE),
    (LAST_MISS_FIELD, LAST_MISS_SIZE),
    (SEEDED_STATE_FIELD, 8),
    (NUMBER_CALL_FIELD, 8),
    (ARRAY_CALL_FIELD, 8),
    (TEXT_CALL_FIELD, 8),
    (EXTENSION_TABLE_FIELD, 8),
    (CALLBACK_DEPTH_FIELD, 8),
    (EVAL_SPOT_FIELD, 8),
    (SPARE_CELL_FIELD, 8),
    (WALK_RECORD_FIELD, 8),
    (TOKEN_STATE_FIELD, 24),
    (LATE_CODE_FIELD, 8),
];
const _: () = {
    let mut field_index = 1;
    while field_index < LAST_FIELD_ITEMS.len() {
        let (last_field, last_size) = LAST_FIELD_ITEMS[field_index - 1];
        assert!(last_field + last_size <= LAST_FIELD_ITEMS[field_index].0);
        field_index += 1;
    }
    let (last_field, last_size) = LAST_FIELD_ITEMS[LAST_FIELD_ITEMS.len() - 1];
    assert!(last_field + last_size <= USER_CALL_FIELD);
    assert!(USER_CALL_FIELD + 24 + ASKED_SHARING_SIZE == HEAP_STATE_FIELD + HEAP_STATE_SIZE);
    assert!(ASKED_SHARING_FIELD + ASKED_SHARING_SIZE == HEAP_STATE_FIELD + HEAP_STATE_SIZE);
};
const _: () = assert!(NAME_SHAPE_FIELD + 8 <= HEAP_STATE_FIELD + HEAP_STATE_SIZE);
const _: () = assert!(TIME_PASSED_FIELD + 8 <= HEAP_STATE_FIELD + HEAP_STATE_SIZE);
pub const EXIT_STATUS_ADDRESS: u64 = DATA_ADDRESS + EXIT_STATUS_FIELD as u64;
pub const POWER_PATH_ADDRESS: u64 = DATA_ADDRESS + POWER_PATH_FIELD as u64;
pub const TIME_PENDING_ADDRESS: u64 = DATA_ADDRESS + TIME_PENDING_FIELD as u64;
pub const TIME_LIMIT_ADDRESS: u64 = DATA_ADDRESS + TIME_LIMIT_FIELD as u64;
pub const TIMER_ADDRESS: u64 = DATA_ADDRESS + TIMER_FIELD as u64;
pub const MEMORY_LIMIT_ADDRESS: u64 = DATA_ADDRESS + MEMORY_LIMIT_FIELD as u64;
pub const MEMORY_PEAK_ADDRESS: u64 = DATA_ADDRESS + MEMORY_PEAK_FIELD as u64;
pub const MEMORY_SHORTAGE_ADDRESS: u64 = DATA_ADDRESS + MEMORY_SHORTAGE_FIELD as u64;
pub const EVAL_FRAMES_ADDRESS: u64 = DATA_ADDRESS + EVAL_FRAMES_FIELD as u64;
/// PHP's memory limit when nothing sets it: 128 MiB.
pub const BUILT_IN_MEMORY_LIMIT: u64 = 128 * 1024 * 1024;
/// What is kept free at the bottom of a compiled program's stack, for
/// the runtime's own routines: calls stop before they take it.
pub const STACK_MARGIN_SIZE: u64 = 1024 * 1024;

/// Just before a compiled program's switches of its functions: the
/// functions the last calls by name found (`runtime/function_names.rs`),
/// the index of the next one to replace (8 bytes), then
/// [`FOUND_NAME_COUNT`] entries of [`FOUND_ENTRY_SIZE`] bytes: the name's
/// length and the kind of lookup (a byte each), the function's number at
/// 8, and the name's bytes at 16, at most [`MAX_FOUND_NAME_LENGTH`].
pub const FOUND_NAME_COUNT: usize = 8;
pub const FOUND_ENTRY_SIZE: usize = 48;
pub const MAX_FOUND_NAME_LENGTH: usize = FOUND_ENTRY_SIZE - 16;
pub const FOUND_NAMES_SIZE: u32 = 8 + (FOUND_NAME_COUNT * FOUND_ENTRY_SIZE) as u32;

/// A value (a variable, or a temporary value) takes 16 bytes: its
/// payload (a whole number, a float's bits, or a string's block) at
/// offset 0, and the byte that says its type at [`CELL_TAG_OFFSET`].
pub const CELL_SIZE: u32 = 16;
pub const CELL_TAG_OFFSET: u32 = 8;

/// The types a value can have. Memory starts as zeros, so a variable
/// starts with no value.
pub const UNSET_TAG: u8 = 0;
pub const NULL_TAG: u8 = 1;
pub const FALSE_TAG: u8 = 2;
pub const TRUE_TAG: u8 = 3;
pub const INTEGER_TAG: u8 = 4;
pub const FLOAT_TAG: u8 = 5;
pub const TEXT_TAG: u8 = 6;
/// An array (epic 18): its payload is its block ([`crate::array_blocks`]).
/// The types whose payload is a counted block are those from [`TEXT_TAG`]
/// to [`CLOSURE_TAG`], so one comparison finds them.
pub const ARRAY_TAG: u8 = 7;
/// A reference (`&`, epic 19): its payload is its block
/// ([`crate::reference_blocks`]). Only a variable used with `&` has it.
pub const REFERENCE_TAG: u8 = ARRAY_TAG + 1;
/// A closure (epic 19): its payload is its block
/// ([`crate::closure_blocks`]).
pub const CLOSURE_TAG: u8 = REFERENCE_TAG + 1;
/// The first tag past those of values.
pub const FIRST_OTHER_TAG: u8 = CLOSURE_TAG + 1;
/// Not a value: the hidden cell of a scope that has made variables by
/// name (`$$name = ...`), whose payload is where they are kept.
pub const STORE_TAG: u8 = 0x40;
/// Not a value's tag: what a direct call of one of nphp's own functions
/// gives with the length of the message of why it fails.
#[allow(dead_code)]
pub const FAILED_CALL_TAG: u8 = 0x7F;

/// In the record of a call (`runtime/stop_reports.rs`), for the slot that
/// counts the values it gave: none does, and the parameters from the first
/// with no value on got none.
pub const GIVEN_COUNT_SLOT: u32 = u32::MAX - 1;

/// In the length of the path of a place's record
/// (`runtime/stop_reports.rs`): whether its file has
/// `declare(strict_types=1)`, and whether what runs there is one of PHP's
/// functions, which calls an error handler itself.
pub const STRICT_PLACE_FLAG: u32 = 1 << 31;
pub const INTERNAL_PLACE_FLAG: u32 = 1 << 30;
pub const PLACE_LENGTH_MASK: u32 = INTERNAL_PLACE_FLAG - 1;

/// Where a place's record has the address of its file's path.
pub const PLACE_PATH_OFFSET: usize = 16;

/// What a call of `runtime/texts_runtime.rs` that uses a cut string has in
/// its facts, past the count of values: it is cast to a whole number.
pub const CAST_PART_FACT: u64 = 1 << 8;
/// It is compared as `==` does, not as `===` does.
pub const LOOSE_PART_FACT: u64 = 1 << 9;

/// The use count of a string that is never freed: one written in the
/// script, kept in the program's constant data.
pub const STATIC_COUNT: u64 = u64::MAX;
/// How many bytes are before a string's own in its block.
pub const TEXT_HEADER_SIZE: u64 = 16;
/// Where a string's block keeps its length, in 4 bytes: all strings
/// together are at most [`MAX_TEXT_TOTAL`] bytes.
pub const TEXT_LENGTH_OFFSET: u64 = 8;
/// Where a string's block keeps its own size, header included, in 4
/// bytes.
pub const TEXT_SIZE_OFFSET: u64 = 12;

/// The most bytes the strings of one run may hold together: past it, the
/// script stops with an error instead of running out of memory.
pub const MAX_TEXT_TOTAL: u64 = 1 << 30;

/// Where the runtime's pieces for extensions (`runtime/extension_runtime.rs`,
/// epic 34, story 1) are loaded, one after the other, in a program that
/// carries some: between the piece for `eval` and the one for names.
pub const EXTENSION_PIECES_ADDRESS: u64 = DATA_ADDRESS - 0x0800_0000 + 0x14_0000;
/// The room each has: 4 MiB, and 128 KiB so that they too are at places
/// of their own in those.
pub const EXTENSION_PIECE_SIZE: u64 = 0x0042_0000;
/// What each has in the program's memory (`runtime/extension_place.rs`).
pub const EXTENSION_PLACE_SIZE: u32 = 16;
/// What the program's code leaves on the stack around a call of a function
/// of an extension that calls the script (`CallTrace` there).
#[allow(dead_code)]
pub const CALL_TRACE_SIZE: u32 = 48;

/// The number of a declared function whose name an extension of nphp has:
/// its declaration fails.
pub const EXTENSION_NAME_INDEX: u32 = u32::MAX;

/// With the count of a call's values that an extension's piece gets:
/// `call_user_func` or `call_user_func_array`, found by its name, makes the
/// call: [`USER_CALL_FIELD`] says which, and with what.
pub const USER_CALL_FLAG: u64 = 1 << 33;
/// In a function table (`runtime/function_names.rs`), the line a function
/// of an extension is declared at: it has no place in the script. Its
/// record's count of parameters with no default value is 1 when it takes
/// `...$values`, else 0 (the extension's piece counts them itself).
pub const EXTENSION_RECORD_LINE: u32 = u32::MAX;
/// How many there can be: a program's headers, two for each, are in the
/// page before the runtime every program carries.
pub const MOST_EXTENSIONS: u64 = 27;
const _: () = assert!(
    EXTENSION_PIECES_ADDRESS + MOST_EXTENSIONS * EXTENSION_PIECE_SIZE <= TEXTS_RUNTIME_ADDRESS
);

/// The table of the functions a compiled program can find by name starts
/// with how many it has and how many of them are the script's own, which
/// come first, then a filter of the extensions' names.
pub const FUNCTION_FILTER_START: usize = 8;
/// The bytes of that filter: a bit for each name, the one
/// [`crate::value_rules::NameFilter::find_name_bit`] gives, wrapped to it.
/// A name with no bit there is no extension's, however many they have.
pub const FUNCTION_FILTER_SIZE: usize = 64;
/// Where the entries of the table start, and the bytes of each: the
/// name's offset and length, the function's number, its flags, its
/// record's offset.
pub const FUNCTION_ENTRIES_START: usize = FUNCTION_FILTER_START + FUNCTION_FILTER_SIZE;
pub const FUNCTION_ENTRY_SIZE: usize = 20;
