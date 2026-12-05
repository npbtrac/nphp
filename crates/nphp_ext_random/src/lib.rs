//! PHP's `random` extension: `mt_rand()` and friends on the request's
//! default Mt19937, `random_int()` and `random_bytes()`, and the
//! `Random\Randomizer` class with its engines. The algorithms are
//! php-src's, so a seeded generator gives PHP's exact numbers.
//!
//! The standard extension's `shuffle()`, `str_shuffle()` and
//! `array_rand()` use the default engine through
//! [`pick_default_range`].

use std::cell::RefCell;
use std::rc::Rc;

use nphp_ext_api::{
    ArrayKey, DiagnosticLevel, ExtensionModule, NativeClass, NativeContext, NativeContextShortcut,
    NativeError, NativeHandler, NativeResult, ObjectHandle, ObjectPayload, PhpArray, PhpString,
    PhpValue, make_string_value,
};

mod random_engine;

pub use random_engine::{MtMode, MtState, PcgState, XoshiroState};

/// `PHP_RANDOM_RANGE_ATTEMPTS`
const RANGE_ATTEMPT_LIMIT: u32 = 50;
/// `PHP_MT_RAND_MAX`
const MT_RAND_MAX: i64 = 0x7FFF_FFFF;

/// The `random` extension.
pub static RANDOM_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "random",
    extension_version: "8.5.13",
    stub_source: include_str!("random.stub.php"),
    function_items: RANDOM_FUNCTION_ITEMS,
    method_items: RANDOM_METHOD_ITEMS,
    class_items: RANDOM_CLASS_ITEMS,
    constant_items: None,
    ini_items: &[],
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

const RANDOM_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("mt_rand", run_mt_rand),
    ("mt_srand", run_mt_srand),
    ("mt_getrandmax", run_mt_getrandmax),
    ("rand", run_rand),
    ("srand", run_mt_srand),
    ("getrandmax", run_mt_getrandmax),
    ("random_int", run_random_int),
    ("random_bytes", run_random_bytes),
    ("lcg_value", run_lcg_value),
];

const RANDOM_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    ("Random\\Engine\\Mt19937", "__construct", run_mt_construct),
    ("Random\\Engine\\Mt19937", "generate", run_engine_generate),
    (
        "Random\\Engine\\PcgOneseq128XslRr64",
        "__construct",
        run_pcg_construct,
    ),
    (
        "Random\\Engine\\PcgOneseq128XslRr64",
        "generate",
        run_engine_generate,
    ),
    ("Random\\Engine\\PcgOneseq128XslRr64", "jump", run_pcg_jump),
    (
        "Random\\Engine\\Xoshiro256StarStar",
        "__construct",
        run_xoshiro_construct,
    ),
    (
        "Random\\Engine\\Xoshiro256StarStar",
        "generate",
        run_engine_generate,
    ),
    (
        "Random\\Engine\\Xoshiro256StarStar",
        "jump",
        run_xoshiro_jump,
    ),
    (
        "Random\\Engine\\Xoshiro256StarStar",
        "jumpLong",
        run_xoshiro_jump_long,
    ),
    ("Random\\Engine\\Secure", "generate", run_engine_generate),
    (
        "Random\\Randomizer",
        "__construct",
        run_randomizer_construct,
    ),
    ("Random\\Randomizer", "nextInt", run_randomizer_next_int),
    ("Random\\Randomizer", "getInt", run_randomizer_get_int),
    ("Random\\Randomizer", "nextFloat", run_randomizer_next_float),
    ("Random\\Randomizer", "getFloat", run_randomizer_get_float),
    ("Random\\Randomizer", "getBytes", run_randomizer_get_bytes),
    (
        "Random\\Randomizer",
        "getBytesFromString",
        run_randomizer_get_bytes_from_string,
    ),
    (
        "Random\\Randomizer",
        "shuffleArray",
        run_randomizer_shuffle_array,
    ),
    (
        "Random\\Randomizer",
        "shuffleBytes",
        run_randomizer_shuffle_bytes,
    ),
    (
        "Random\\Randomizer",
        "pickArrayKeys",
        run_randomizer_pick_array_keys,
    ),
];

const RANDOM_CLASS_ITEMS: &[NativeClass] = &[
    NativeClass {
        class_name: "Random\\Engine\\Mt19937",
        create_payload: Some(create_mt_payload),
    },
    NativeClass {
        class_name: "Random\\Engine\\PcgOneseq128XslRr64",
        create_payload: Some(create_pcg_payload),
    },
    NativeClass {
        class_name: "Random\\Engine\\Xoshiro256StarStar",
        create_payload: Some(create_xoshiro_payload),
    },
    NativeClass {
        class_name: "Random\\Engine\\Secure",
        create_payload: Some(create_secure_payload),
    },
];

/// A native engine's state.
#[derive(Clone)]
enum EngineState {
    Mt(Box<MtState>),
    Pcg(PcgState),
    Xoshiro(XoshiroState),
    Secure,
}

impl EngineState {
    /// One output: the value and its size in bytes.
    fn generate_output(&mut self) -> (u64, usize) {
        match self {
            EngineState::Mt(mt_state) => (u64::from(mt_state.generate_value()), 4),
            EngineState::Pcg(pcg_state) => (pcg_state.generate_value(), 8),
            EngineState::Xoshiro(xoshiro_state) => (xoshiro_state.generate_value(), 8),
            EngineState::Secure => (random_engine::generate_secure_value(), 8),
        }
    }
}

/// The Rust data of an engine object.
struct EnginePayload {
    engine_state: RefCell<EngineState>,
}

impl ObjectPayload for EnginePayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        Vec::new()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn clone_payload(&self) -> Option<Rc<dyn ObjectPayload>> {
        Some(Rc::new(EnginePayload {
            engine_state: RefCell::new(self.engine_state.borrow().clone()),
        }))
    }
}

fn create_mt_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(EnginePayload {
        engine_state: RefCell::new(EngineState::Mt(Box::new(MtState::create_seeded(
            0,
            MtMode::Standard,
        )))),
    })
}

fn create_pcg_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(EnginePayload {
        engine_state: RefCell::new(EngineState::Pcg(PcgState::create_seeded(0))),
    })
}

fn create_xoshiro_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(EnginePayload {
        engine_state: RefCell::new(EngineState::Xoshiro(XoshiroState::create_from_seed(0))),
    })
}

fn create_secure_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(EnginePayload {
        engine_state: RefCell::new(EngineState::Secure),
    })
}

/// The request's default Mt19937 (`mt_rand()`, `shuffle()`, ...),
/// seeded the first time it is used.
#[derive(Default)]
struct DefaultEngine {
    mt_state: Option<MtState>,
}

fn generate_default_value(native_context: &mut dyn NativeContext) -> u32 {
    let default_engine = native_context
        .get_extension_state()
        .get_state::<DefaultEngine>();
    let mt_state = default_engine.mt_state.get_or_insert_with(|| {
        MtState::create_seeded(
            random_engine::generate_secure_value() as u32,
            MtMode::Standard,
        )
    });
    mt_state.generate_value()
}

fn read_default_mode(native_context: &mut dyn NativeContext) -> MtMode {
    let default_engine = native_context
        .get_extension_state()
        .get_state::<DefaultEngine>();
    default_engine
        .mt_state
        .as_ref()
        .map_or(MtMode::Standard, |mt_state| mt_state.mt_mode)
}

/// Where an engine's numbers come from: a native engine, or a PHP class
/// implementing `Random\Engine` (its `generate()`).
enum EngineSource {
    Native(Rc<dyn ObjectPayload>),
    Default,
    User(ObjectHandle),
}

impl EngineSource {
    fn generate_output(
        &self,
        native_context: &mut dyn NativeContext,
    ) -> Result<(u64, usize), NativeError> {
        match self {
            EngineSource::Native(native_payload) => {
                let engine_payload = native_payload
                    .as_any()
                    .downcast_ref::<EnginePayload>()
                    .expect("an engine payload");
                Ok(engine_payload.engine_state.borrow_mut().generate_output())
            }
            EngineSource::Default => Ok((u64::from(generate_default_value(native_context)), 4)),
            EngineSource::User(engine_object) => {
                let generated_value =
                    native_context.call_method(engine_object, "generate", Vec::new())?;
                let generated_bytes = match generated_value {
                    PhpValue::String(generated_text) => generated_text.get_byte_slice().to_vec(),
                    _ => Vec::new(),
                };
                if generated_bytes.is_empty() {
                    return Err(NativeError::create_throw(
                        "Random\\BrokenRandomEngineError",
                        "A random engine must return a non-empty string",
                    ));
                }
                let output_size = generated_bytes.len().min(8);
                let mut output_value = 0u64;
                for (byte_index, generated_byte) in
                    generated_bytes[..output_size].iter().enumerate()
                {
                    output_value |= u64::from(*generated_byte) << (byte_index * 8);
                }
                Ok((output_value, output_size))
            }
        }
    }

    fn is_legacy_mt(&self) -> bool {
        match self {
            EngineSource::Native(native_payload) => native_payload
                .as_any()
                .downcast_ref::<EnginePayload>()
                .is_some_and(|engine_payload| matches!(&*engine_payload.engine_state.borrow(), EngineState::Mt(mt_state) if mt_state.mt_mode == MtMode::Legacy)),
            _ => false,
        }
    }
}

/// Outputs combined up to `wanted_size` bytes.
fn collect_output(
    engine_source: &EngineSource,
    native_context: &mut dyn NativeContext,
    wanted_size: usize,
) -> Result<u64, NativeError> {
    let mut combined_value = 0u64;
    let mut total_size = 0usize;
    while total_size < wanted_size {
        let (output_value, output_size) = engine_source.generate_output(native_context)?;
        if total_size < 8 {
            combined_value |= output_value << (total_size * 8);
        }
        total_size += output_size;
    }
    if wanted_size == 4 {
        combined_value &= 0xFFFF_FFFF;
    }
    Ok(combined_value)
}

fn make_attempt_error() -> NativeError {
    NativeError::create_throw(
        "Random\\BrokenRandomEngineError",
        format!("Failed to generate an acceptable random number in {RANGE_ATTEMPT_LIMIT} attempts"),
    )
}

/// php-src's `php_random_range32()`.
fn compute_range32(
    engine_source: &EngineSource,
    native_context: &mut dyn NativeContext,
    unsigned_max: u32,
) -> Result<u32, NativeError> {
    let mut result_value = collect_output(engine_source, native_context, 4)? as u32;
    if unsigned_max == u32::MAX {
        return Ok(result_value);
    }
    let range_size = unsigned_max + 1;
    if range_size & (range_size - 1) == 0 {
        return Ok(result_value & (range_size - 1));
    }
    let limit_value = u32::MAX - (u32::MAX % range_size) - 1;
    let mut attempt_count = 0;
    while result_value > limit_value {
        attempt_count += 1;
        if attempt_count > RANGE_ATTEMPT_LIMIT {
            return Err(make_attempt_error());
        }
        result_value = collect_output(engine_source, native_context, 4)? as u32;
    }
    Ok(result_value % range_size)
}

/// php-src's `php_random_range64()`.
fn compute_range64(
    engine_source: &EngineSource,
    native_context: &mut dyn NativeContext,
    unsigned_max: u64,
) -> Result<u64, NativeError> {
    let mut result_value = collect_output(engine_source, native_context, 8)?;
    if unsigned_max == u64::MAX {
        return Ok(result_value);
    }
    let range_size = unsigned_max + 1;
    if range_size & (range_size - 1) == 0 {
        return Ok(result_value & (range_size - 1));
    }
    let limit_value = u64::MAX - (u64::MAX % range_size) - 1;
    let mut attempt_count = 0;
    while result_value > limit_value {
        attempt_count += 1;
        if attempt_count > RANGE_ATTEMPT_LIMIT {
            return Err(make_attempt_error());
        }
        result_value = collect_output(engine_source, native_context, 8)?;
    }
    Ok(result_value % range_size)
}

/// php-src's `php_random_range()`: an int from `min_value` to
/// `max_value`.
fn compute_range(
    engine_source: &EngineSource,
    native_context: &mut dyn NativeContext,
    min_value: i64,
    max_value: i64,
) -> Result<i64, NativeError> {
    let unsigned_max = (max_value as u64).wrapping_sub(min_value as u64);
    if unsigned_max > u64::from(u32::MAX) {
        return Ok(
            compute_range64(engine_source, native_context, unsigned_max)?
                .wrapping_add(min_value as u64) as i64,
        );
    }
    Ok(u64::from(compute_range32(
        engine_source,
        native_context,
        unsigned_max as u32,
    )?)
    .wrapping_add(min_value as u64) as i64)
}

/// A random int from `min_value` to `max_value` on the default engine
/// (php-src's `php_mt_rand_range()`), for the standard extension.
pub fn pick_default_range(
    native_context: &mut dyn NativeContext,
    min_value: i64,
    max_value: i64,
) -> Result<i64, NativeError> {
    compute_range(&EngineSource::Default, native_context, min_value, max_value)
}

/// `RAND_RANGE_BADSCALING`: the legacy `MT_RAND_PHP` scaling.
fn scale_legacy_value(random_value: u64, min_value: i64, max_value: i64) -> i64 {
    let offset_value = ((max_value as f64 - min_value as f64 + 1.0)
        * (random_value as f64 / (MT_RAND_MAX as f64 + 1.0))) as u64;
    offset_value.wrapping_add(min_value as u64) as i64
}

/// php-src's `php_mt_rand_common()`.
fn compute_mt_common(
    native_context: &mut dyn NativeContext,
    min_value: i64,
    max_value: i64,
) -> Result<i64, NativeError> {
    if read_default_mode(native_context) == MtMode::Standard {
        return pick_default_range(native_context, min_value, max_value);
    }
    let random_value = u64::from(generate_default_value(native_context) >> 1);
    Ok(scale_legacy_value(random_value, min_value, max_value))
}

fn run_mt_rand(native_context: &mut dyn NativeContext) -> NativeResult {
    if native_context.get_argument_count() == 0 {
        return Ok(PhpValue::Int(i64::from(
            generate_default_value(native_context) >> 1,
        )));
    }
    if native_context.get_argument_count() == 1 {
        return Err(NativeError::create_throw(
            "ArgumentCountError",
            "mt_rand() expects exactly 2 arguments, 1 given",
        ));
    }
    let min_value = native_context.read_int_argument(0);
    let max_value = native_context.read_int_argument(1);
    if max_value < min_value {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "max",
            "must be greater than or equal to argument #1 ($min)",
        ));
    }
    Ok(PhpValue::Int(compute_mt_common(
        native_context,
        min_value,
        max_value,
    )?))
}

fn run_rand(native_context: &mut dyn NativeContext) -> NativeResult {
    if native_context.get_argument_count() == 0 {
        return Ok(PhpValue::Int(i64::from(
            generate_default_value(native_context) >> 1,
        )));
    }
    if native_context.get_argument_count() == 1 {
        return Err(NativeError::create_throw(
            "ArgumentCountError",
            "rand() expects exactly 2 arguments, 1 given",
        ));
    }
    let min_value = native_context.read_int_argument(0);
    let max_value = native_context.read_int_argument(1);
    if max_value < min_value {
        return Ok(PhpValue::Int(compute_mt_common(
            native_context,
            max_value,
            min_value,
        )?));
    }
    Ok(PhpValue::Int(compute_mt_common(
        native_context,
        min_value,
        max_value,
    )?))
}

/// `mt_srand(?int $seed = null, int $mode = MT_RAND_MT19937): void`
fn run_mt_srand(native_context: &mut dyn NativeContext) -> NativeResult {
    let seed_value = native_context.read_optional_int_argument(0);
    let mt_mode = if native_context.read_int_argument(1) == 1 {
        native_context.report_diagnostic(
            DiagnosticLevel::Deprecated,
            "The MT_RAND_PHP variant of Mt19937 is deprecated".to_string(),
        );
        MtMode::Legacy
    } else {
        MtMode::Standard
    };
    let seed_value = seed_value.map_or_else(
        || random_engine::generate_secure_value() as u32,
        |seed_value| seed_value as u32,
    );
    native_context
        .get_extension_state()
        .get_state::<DefaultEngine>()
        .mt_state = Some(MtState::create_seeded(seed_value, mt_mode));
    Ok(PhpValue::Null)
}

fn run_mt_getrandmax(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Int(MT_RAND_MAX))
}

/// `random_int(int $min, int $max): int`, from the CSPRNG.
fn run_random_int(native_context: &mut dyn NativeContext) -> NativeResult {
    let min_value = native_context.read_int_argument(0);
    let max_value = native_context.read_int_argument(1);
    if min_value > max_value {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "min",
            "must be less than or equal to argument #2 ($max)",
        ));
    }
    if min_value == max_value {
        return Ok(PhpValue::Int(min_value));
    }
    let unsigned_max = (max_value as u64).wrapping_sub(min_value as u64);
    let mut trial_value = random_engine::generate_secure_value();
    if unsigned_max == u64::MAX {
        return Ok(PhpValue::Int(trial_value as i64));
    }
    let range_size = unsigned_max + 1;
    if range_size & (range_size - 1) != 0 {
        let limit_value = u64::MAX - (u64::MAX % range_size) - 1;
        while trial_value > limit_value {
            trial_value = random_engine::generate_secure_value();
        }
    }
    Ok(PhpValue::Int(
        ((trial_value % range_size).wrapping_add(min_value as u64)) as i64,
    ))
}

fn run_random_bytes(native_context: &mut dyn NativeContext) -> NativeResult {
    let byte_count = native_context.read_int_argument(0);
    if byte_count < 1 {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "length",
            "must be greater than 0",
        ));
    }
    let mut random_bytes = vec![0u8; byte_count as usize];
    if !random_engine::fill_secure_bytes(&mut random_bytes) {
        return Err(NativeError::create_throw(
            "Random\\RandomException",
            "Failed to generate random bytes",
        ));
    }
    Ok(make_string_value(&random_bytes))
}

fn run_lcg_value(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Float(
        (random_engine::generate_secure_value() >> 11) as f64 / (1u64 << 53) as f64,
    ))
}

/// The engine payload of `$this`.
fn read_this_payload(native_context: &mut dyn NativeContext) -> Option<Rc<dyn ObjectPayload>> {
    native_context
        .get_this_object()
        .and_then(|this_object| this_object.get_native_payload())
}

fn update_this_engine(
    native_context: &mut dyn NativeContext,
    update_state: impl FnOnce(&mut EngineState),
) {
    if let Some(native_payload) = read_this_payload(native_context)
        && let Some(engine_payload) = native_payload.as_any().downcast_ref::<EnginePayload>()
    {
        update_state(&mut engine_payload.engine_state.borrow_mut());
    }
}

/// `Mt19937::__construct(?int $seed = null, int $mode = MT_RAND_MT19937)`
fn run_mt_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let seed_value = native_context.read_optional_int_argument(0);
    let mt_mode = match native_context.read_int_argument(1) {
        0 => MtMode::Standard,
        1 => {
            native_context.report_diagnostic(
                DiagnosticLevel::Deprecated,
                "The MT_RAND_PHP variant of Mt19937 is deprecated".to_string(),
            );
            MtMode::Legacy
        }
        _ => {
            return Err(native_context.create_argument_error(
                "ValueError",
                2,
                "mode",
                "must be either MT_RAND_MT19937 or MT_RAND_PHP",
            ));
        }
    };
    let seed_value = seed_value.map_or_else(
        || random_engine::generate_secure_value() as u32,
        |seed_value| seed_value as u32,
    );
    update_this_engine(native_context, |engine_state| {
        *engine_state = EngineState::Mt(Box::new(MtState::create_seeded(seed_value, mt_mode)))
    });
    Ok(PhpValue::Null)
}

/// A string seed's bytes as little-endian 64-bit words.
fn read_seed_words(seed_bytes: &[u8]) -> Vec<u64> {
    seed_bytes
        .chunks(8)
        .map(|word_bytes| {
            word_bytes
                .iter()
                .enumerate()
                .fold(0u64, |word_value, (byte_index, seed_byte)| {
                    word_value | (u64::from(*seed_byte) << (byte_index * 8))
                })
        })
        .collect()
}

fn run_pcg_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let seed_state = match native_context.read_argument(0) {
        PhpValue::Null => {
            let mut seed_bytes = [0u8; 16];
            random_engine::fill_secure_bytes(&mut seed_bytes);
            PcgState::create_seeded(u128::from_le_bytes(seed_bytes))
        }
        PhpValue::String(seed_text) => {
            if seed_text.get_length() != 16 {
                return Err(native_context.create_argument_error(
                    "ValueError",
                    1,
                    "seed",
                    "must be a 16 byte (128 bit) string",
                ));
            }
            let seed_words = read_seed_words(seed_text.get_byte_slice());
            PcgState::create_seeded((u128::from(seed_words[0]) << 64) | u128::from(seed_words[1]))
        }
        PhpValue::Int(seed_value) => PcgState::create_seeded(u128::from(seed_value as u64)),
        _ => PcgState::create_seeded(0),
    };
    update_this_engine(native_context, |engine_state| {
        *engine_state = EngineState::Pcg(seed_state)
    });
    Ok(PhpValue::Null)
}

fn run_pcg_jump(native_context: &mut dyn NativeContext) -> NativeResult {
    let advance_count = native_context.read_int_argument(0);
    if advance_count < 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "advance",
            "must be greater than or equal to 0",
        ));
    }
    update_this_engine(native_context, |engine_state| {
        if let EngineState::Pcg(pcg_state) = engine_state {
            pcg_state.advance_state(advance_count as u64);
        }
    });
    Ok(PhpValue::Null)
}

fn run_xoshiro_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let seed_state = match native_context.read_argument(0) {
        PhpValue::Null => loop {
            let mut seed_bytes = [0u8; 32];
            random_engine::fill_secure_bytes(&mut seed_bytes);
            let seed_words = read_seed_words(&seed_bytes);
            if seed_words.iter().any(|seed_word| *seed_word != 0) {
                break XoshiroState {
                    state_items: [seed_words[0], seed_words[1], seed_words[2], seed_words[3]],
                };
            }
        },
        PhpValue::String(seed_text) => {
            if seed_text.get_length() != 32 {
                return Err(native_context.create_argument_error(
                    "ValueError",
                    1,
                    "seed",
                    "must be a 32 byte (256 bit) string",
                ));
            }
            let seed_words = read_seed_words(seed_text.get_byte_slice());
            if seed_words.iter().all(|seed_word| *seed_word == 0) {
                return Err(native_context.create_argument_error(
                    "ValueError",
                    1,
                    "seed",
                    "must not consist entirely of NUL bytes",
                ));
            }
            XoshiroState {
                state_items: [seed_words[0], seed_words[1], seed_words[2], seed_words[3]],
            }
        }
        PhpValue::Int(seed_value) => XoshiroState::create_from_seed(seed_value as u64),
        _ => XoshiroState::create_from_seed(0),
    };
    update_this_engine(native_context, |engine_state| {
        *engine_state = EngineState::Xoshiro(seed_state)
    });
    Ok(PhpValue::Null)
}

fn run_xoshiro_jump(native_context: &mut dyn NativeContext) -> NativeResult {
    update_this_engine(native_context, |engine_state| {
        if let EngineState::Xoshiro(xoshiro_state) = engine_state {
            xoshiro_state.jump_state(false);
        }
    });
    Ok(PhpValue::Null)
}

fn run_xoshiro_jump_long(native_context: &mut dyn NativeContext) -> NativeResult {
    update_this_engine(native_context, |engine_state| {
        if let EngineState::Xoshiro(xoshiro_state) = engine_state {
            xoshiro_state.jump_state(true);
        }
    });
    Ok(PhpValue::Null)
}

/// `generate(): string`: one output, as little-endian bytes.
fn run_engine_generate(native_context: &mut dyn NativeContext) -> NativeResult {
    let mut generated_output = (0u64, 8usize);
    update_this_engine(native_context, |engine_state| {
        generated_output = engine_state.generate_output()
    });
    let (output_value, output_size) = generated_output;
    Ok(make_string_value(
        &output_value.to_le_bytes()[..output_size],
    ))
}

/// The engine of `$this` (a `Randomizer`).
fn read_randomizer_engine(
    native_context: &mut dyn NativeContext,
) -> Result<EngineSource, NativeError> {
    let Some(this_object) = native_context.get_this_object() else {
        return Ok(EngineSource::Default);
    };
    match this_object.read_property(&PhpString::from("engine")) {
        Some(PhpValue::Object(engine_object)) => Ok(match engine_object.get_native_payload() {
            Some(native_payload) if native_payload.as_any().is::<EnginePayload>() => {
                EngineSource::Native(native_payload)
            }
            _ => EngineSource::User(engine_object),
        }),
        _ => Err(NativeError::create_throw(
            "Error",
            "Typed property Random\\Randomizer::$engine must not be accessed before initialization",
        )),
    }
}

/// `Randomizer::__construct(?Random\Engine $engine = null)`
fn run_randomizer_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let engine_value = match native_context.read_argument(0) {
        PhpValue::Null => {
            PhpValue::Object(native_context.create_object("Random\\Engine\\Secure", Vec::new())?)
        }
        engine_value => engine_value,
    };
    if let Some(this_object) = native_context.get_this_object() {
        this_object.write_property(PhpString::from("engine"), engine_value);
    }
    Ok(PhpValue::Null)
}

fn run_randomizer_next_int(native_context: &mut dyn NativeContext) -> NativeResult {
    let engine_source = read_randomizer_engine(native_context)?;
    let (output_value, output_size) = engine_source.generate_output(native_context)?;
    if output_size > 8 {
        return Err(NativeError::create_throw(
            "Random\\RandomException",
            "Generated value exceeds size of int",
        ));
    }
    Ok(PhpValue::Int((output_value >> 1) as i64))
}

fn run_randomizer_get_int(native_context: &mut dyn NativeContext) -> NativeResult {
    let min_value = native_context.read_int_argument(0);
    let max_value = native_context.read_int_argument(1);
    if max_value < min_value {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "max",
            "must be greater than or equal to argument #1 ($min)",
        ));
    }
    let engine_source = read_randomizer_engine(native_context)?;
    if engine_source.is_legacy_mt() {
        let (output_value, _) = engine_source.generate_output(native_context)?;
        return Ok(PhpValue::Int(scale_legacy_value(
            output_value >> 1,
            min_value,
            max_value,
        )));
    }
    Ok(PhpValue::Int(compute_range(
        &engine_source,
        native_context,
        min_value,
        max_value,
    )?))
}

fn run_randomizer_next_float(native_context: &mut dyn NativeContext) -> NativeResult {
    let engine_source = read_randomizer_engine(native_context)?;
    let output_value = collect_output(&engine_source, native_context, 8)?;
    Ok(PhpValue::Float(
        (output_value >> 11) as f64 * (1.0 / (1u64 << 53) as f64),
    ))
}

fn find_float_step_down(float_value: f64) -> f64 {
    float_value - next_float_toward(float_value, f64::MIN)
}

fn find_float_step_up(float_value: f64) -> f64 {
    next_float_toward(float_value, f64::MAX) - float_value
}

/// C's `nextafter()`.
fn next_float_toward(float_value: f64, target_value: f64) -> f64 {
    if float_value.is_nan() || target_value.is_nan() {
        return f64::NAN;
    }
    if float_value == target_value {
        return target_value;
    }
    if float_value == 0.0 {
        return if target_value > 0.0 {
            f64::from_bits(1)
        } else {
            -f64::from_bits(1)
        };
    }
    let value_bits = float_value.to_bits();
    let moving_up = (target_value > float_value) == (float_value > 0.0);
    f64::from_bits(if moving_up {
        value_bits + 1
    } else {
        value_bits - 1
    })
}

/// php-src's gamma-section helpers (`gammasection.c`).
fn compute_gamma(min_value: f64, max_value: f64) -> f64 {
    if min_value.abs() > max_value.abs() {
        find_float_step_up(min_value)
    } else {
        find_float_step_down(max_value)
    }
}

fn compute_ceiling_count(min_value: f64, max_value: f64, gamma_value: f64) -> u64 {
    let span_value = max_value / gamma_value - min_value / gamma_value;
    let error_value = if min_value.abs() <= max_value.abs() {
        -min_value / gamma_value - (span_value - max_value / gamma_value)
    } else {
        max_value / gamma_value - (span_value + min_value / gamma_value)
    };
    let span_ceiling = span_value.ceil();
    if span_value != span_ceiling {
        span_ceiling as u64
    } else {
        span_ceiling as u64 + u64::from(error_value > 0.0)
    }
}

fn split_count(count_value: u64) -> (f64, f64) {
    ((count_value >> 2) as f64, (count_value & 3) as f64)
}

fn step_from_max(max_value: f64, count_value: u64, gamma_value: f64) -> f64 {
    let (high_part, low_part) = split_count(count_value);
    4.0 * (max_value * 0.25 - high_part * gamma_value) - low_part * gamma_value
}

fn step_from_min(min_value: f64, count_value: u64, gamma_value: f64) -> f64 {
    let (high_part, low_part) = split_count(count_value);
    4.0 * (min_value * 0.25 + high_part * gamma_value) + low_part * gamma_value
}

/// `Randomizer::getFloat(float $min, float $max, IntervalBoundary $boundary = IntervalBoundary::ClosedOpen): float`
fn run_randomizer_get_float(native_context: &mut dyn NativeContext) -> NativeResult {
    let min_value = native_context.read_float_argument(0);
    let max_value = native_context.read_float_argument(1);
    let boundary_name = match native_context.read_argument(2) {
        PhpValue::Object(case_object) => {
            match case_object.read_property(&PhpString::from("name")) {
                Some(PhpValue::String(case_name)) => case_name.convert_to_lossy_text(),
                _ => "ClosedOpen".to_string(),
            }
        }
        _ => "ClosedOpen".to_string(),
    };
    if !min_value.is_finite() {
        return Err(native_context.create_argument_error("ValueError", 1, "min", "must be finite"));
    }
    if !max_value.is_finite() {
        return Err(native_context.create_argument_error("ValueError", 2, "max", "must be finite"));
    }
    let engine_source = read_randomizer_engine(native_context)?;
    let gamma_value = compute_gamma(min_value, max_value);
    let ceiling_count = compute_ceiling_count(min_value, max_value, gamma_value);
    let is_min_smaller = min_value.abs() <= max_value.abs();
    let result_value = match boundary_name.as_str() {
        "ClosedClosed" => {
            if max_value < min_value {
                return Err(native_context.create_argument_error(
                    "ValueError",
                    2,
                    "max",
                    "must be greater than or equal to argument #1 ($min)",
                ));
            }
            let count_value = compute_range64(&engine_source, native_context, ceiling_count)?;
            if count_value == ceiling_count {
                if is_min_smaller { min_value } else { max_value }
            } else if is_min_smaller {
                step_from_max(max_value, count_value, gamma_value)
            } else {
                step_from_min(min_value, count_value, gamma_value)
            }
        }
        "OpenClosed" => {
            if max_value <= min_value {
                return Err(native_context.create_argument_error(
                    "ValueError",
                    2,
                    "max",
                    "must be greater than argument #1 ($min)",
                ));
            }
            let count_value = compute_range64(
                &engine_source,
                native_context,
                ceiling_count.saturating_sub(1),
            )?;
            if is_min_smaller {
                step_from_max(max_value, count_value, gamma_value)
            } else if count_value == ceiling_count - 1 {
                max_value
            } else {
                step_from_min(min_value, count_value + 1, gamma_value)
            }
        }
        "OpenOpen" => {
            if max_value <= min_value {
                return Err(native_context.create_argument_error(
                    "ValueError",
                    2,
                    "max",
                    "must be greater than argument #1 ($min)",
                ));
            }
            if ceiling_count < 2 {
                return Err(NativeError::create_value_error(
                    "The given interval is empty, there are no floats between argument #1 ($min) and argument #2 ($max)",
                ));
            }
            let count_value =
                1 + compute_range64(&engine_source, native_context, ceiling_count - 2)?;
            if is_min_smaller {
                step_from_max(max_value, count_value, gamma_value)
            } else {
                step_from_min(min_value, count_value, gamma_value)
            }
        }
        _ => {
            if max_value <= min_value {
                return Err(native_context.create_argument_error(
                    "ValueError",
                    2,
                    "max",
                    "must be greater than argument #1 ($min)",
                ));
            }
            let count_value = 1 + compute_range64(
                &engine_source,
                native_context,
                ceiling_count.saturating_sub(1),
            )?;
            if is_min_smaller {
                if count_value == ceiling_count {
                    min_value
                } else {
                    step_from_max(max_value, count_value, gamma_value)
                }
            } else {
                step_from_min(min_value, count_value - 1, gamma_value)
            }
        }
    };
    Ok(PhpValue::Float(result_value))
}

fn run_randomizer_get_bytes(native_context: &mut dyn NativeContext) -> NativeResult {
    let wanted_length = native_context.read_int_argument(0);
    if wanted_length < 1 {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "length",
            "must be greater than 0",
        ));
    }
    let engine_source = read_randomizer_engine(native_context)?;
    let mut result_bytes = Vec::with_capacity(wanted_length as usize);
    while (result_bytes.len() as i64) < wanted_length {
        let (output_value, output_size) = engine_source.generate_output(native_context)?;
        for byte_index in 0..output_size {
            result_bytes.push((output_value >> (byte_index * 8)) as u8);
            if result_bytes.len() as i64 >= wanted_length {
                break;
            }
        }
    }
    Ok(make_string_value(&result_bytes))
}

fn run_randomizer_get_bytes_from_string(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let wanted_length = native_context.read_int_argument(1);
    if source_text.is_empty() {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "string",
            "must not be empty",
        ));
    }
    if wanted_length < 1 {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "length",
            "must be greater than 0",
        ));
    }
    let engine_source = read_randomizer_engine(native_context)?;
    let source_bytes = source_text.get_byte_slice();
    let max_offset = (source_bytes.len() - 1) as u64;
    let mut result_bytes = Vec::with_capacity(wanted_length as usize);
    if max_offset > 0xff {
        while (result_bytes.len() as i64) < wanted_length {
            let picked_offset =
                compute_range(&engine_source, native_context, 0, max_offset as i64)?;
            result_bytes.push(source_bytes[picked_offset as usize]);
        }
        return Ok(make_string_value(&result_bytes));
    }
    let mut offset_mask = max_offset;
    offset_mask |= offset_mask >> 1;
    offset_mask |= offset_mask >> 2;
    offset_mask |= offset_mask >> 4;
    offset_mask = offset_mask.wrapping_mul(0x0101_0101_0101_0101);
    let mut failure_count = 0;
    while (result_bytes.len() as i64) < wanted_length {
        let (output_value, output_size) = engine_source.generate_output(native_context)?;
        let mut offset_bits = output_value & offset_mask;
        for _ in 0..output_size {
            let picked_offset = offset_bits & 0xff;
            offset_bits >>= 8;
            if picked_offset > max_offset {
                failure_count += 1;
                if failure_count > RANGE_ATTEMPT_LIMIT {
                    return Err(make_attempt_error());
                }
                continue;
            }
            failure_count = 0;
            result_bytes.push(source_bytes[picked_offset as usize]);
            if result_bytes.len() as i64 >= wanted_length {
                break;
            }
        }
    }
    Ok(make_string_value(&result_bytes))
}

/// php-src's `php_array_data_shuffle()` over values; returns the
/// shuffled values.
pub fn shuffle_value_items(
    native_context: &mut dyn NativeContext,
    mut value_items: Vec<PhpValue>,
    use_default: bool,
) -> Result<Vec<PhpValue>, NativeError> {
    let engine_source = if use_default {
        EngineSource::Default
    } else {
        read_randomizer_engine(native_context)?
    };
    let mut left_count = value_items.len() as i64;
    if left_count <= 1 {
        return Ok(value_items);
    }
    loop {
        left_count -= 1;
        if left_count == 0 {
            break;
        }
        let random_index = compute_range(&engine_source, native_context, 0, left_count)?;
        if random_index != left_count {
            value_items.swap(left_count as usize, random_index as usize);
        }
    }
    Ok(value_items)
}

fn run_randomizer_shuffle_array(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    let value_items = source_array
        .iterate_entry_items()
        .map(|(_, element_value)| element_value.clone())
        .collect();
    Ok(PhpValue::Array(PhpArray::create_list(shuffle_value_items(
        native_context,
        value_items,
        false,
    )?)))
}

/// php-src's `php_binary_string_shuffle()`.
pub fn shuffle_byte_items(
    native_context: &mut dyn NativeContext,
    mut byte_items: Vec<u8>,
    use_default: bool,
) -> Result<Vec<u8>, NativeError> {
    let engine_source = if use_default {
        EngineSource::Default
    } else {
        read_randomizer_engine(native_context)?
    };
    let mut left_count = byte_items.len() as i64;
    if left_count <= 1 {
        return Ok(byte_items);
    }
    loop {
        left_count -= 1;
        if left_count == 0 {
            break;
        }
        let random_index = compute_range(&engine_source, native_context, 0, left_count)?;
        if random_index != left_count {
            byte_items.swap(left_count as usize, random_index as usize);
        }
    }
    Ok(byte_items)
}

fn run_randomizer_shuffle_bytes(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    Ok(make_string_value(&shuffle_byte_items(
        native_context,
        source_text.get_byte_slice().to_vec(),
        false,
    )?))
}

/// php-src's `php_array_pick_keys()`: one key, or an array of keys in
/// the array's order.
pub fn pick_array_keys(
    native_context: &mut dyn NativeContext,
    source_array: &PhpArray,
    wanted_count: i64,
    use_default: bool,
) -> NativeResult {
    let engine_source = if use_default {
        EngineSource::Default
    } else {
        read_randomizer_engine(native_context)?
    };
    let key_items: Vec<ArrayKey> = source_array
        .iterate_entry_items()
        .map(|(array_key, _)| array_key)
        .collect();
    let available_count = key_items.len() as i64;
    if available_count == 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "array",
            "must not be empty",
        ));
    }
    let make_key_value = |array_key: &ArrayKey| match array_key {
        ArrayKey::Int(int_key) => PhpValue::Int(*int_key),
        ArrayKey::String(string_key) => PhpValue::String(string_key.clone()),
    };
    if wanted_count == 1 {
        let picked_index = compute_range(&engine_source, native_context, 0, available_count - 1)?;
        return Ok(make_key_value(&key_items[picked_index as usize]));
    }
    if wanted_count <= 0 || wanted_count > available_count {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "num",
            "must be between 1 and the number of elements in argument #1 ($array)",
        ));
    }
    let mut chosen_count = wanted_count;
    let is_negative = wanted_count > (available_count >> 1);
    if is_negative {
        chosen_count = available_count - wanted_count;
    }
    let mut chosen_flags = vec![false; key_items.len()];
    let mut failure_count = 0;
    while chosen_count > 0 {
        let picked_index =
            compute_range(&engine_source, native_context, 0, available_count - 1)? as usize;
        if chosen_flags[picked_index] {
            failure_count += 1;
            if failure_count > RANGE_ATTEMPT_LIMIT {
                return Err(make_attempt_error());
            }
        } else {
            chosen_flags[picked_index] = true;
            chosen_count -= 1;
            failure_count = 0;
        }
    }
    Ok(PhpValue::Array(PhpArray::create_list(
        key_items
            .iter()
            .zip(chosen_flags)
            .filter(|(_, is_chosen)| *is_chosen != is_negative)
            .map(|(array_key, _)| make_key_value(array_key))
            .collect(),
    )))
}

fn run_randomizer_pick_array_keys(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    let wanted_count = native_context.read_int_argument(1);
    let picked_value = pick_array_keys(native_context, &source_array, wanted_count, false)?;
    Ok(match picked_value {
        PhpValue::Array(picked_array) => PhpValue::Array(picked_array),
        single_value => PhpValue::Array(PhpArray::create_list(vec![single_value])),
    })
}
