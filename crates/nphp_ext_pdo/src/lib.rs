//! PHP's `PDO` extension, ported from php-src's `ext/pdo`: the classes,
//! their constants and `pdo_drivers()`.
//!
//! nphp has no PDO driver yet (`pdo_sqlite`, `pdo_mysql`), so it behaves as
//! PHP does with the extension loaded and no driver: the driver list is
//! empty and connecting throws "could not find driver". Code that only
//! reads `PDO`'s constants (Laravel's database layer, while booting) works.

use nphp_ext_api::{
    ExtensionModule, NativeContext, NativeError, NativeHandler, NativeResult, PhpArray, PhpValue,
};

/// The `PDO` extension.
pub static PDO_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "PDO",
    extension_version: "8.5.13",
    stub_source: include_str!("pdo.stub.php"),
    function_items: PDO_FUNCTION_ITEMS,
    method_items: PDO_METHOD_ITEMS,
    class_items: &[],
    constant_items: None,
    ini_items: &[],
    stream_wrapper_items: &[],
    stream_filter_items: &[],
};

const PDO_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[("pdo_drivers", run_pdo_drivers)];

const PDO_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    ("PDO", "__construct", run_pdo_construct),
    ("PDO", "connect", run_pdo_construct),
    ("PDO", "getAvailableDrivers", run_pdo_drivers),
];

/// `pdo_drivers()` and `PDO::getAvailableDrivers()`: no driver.
fn run_pdo_drivers(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Array(PhpArray::create_empty()))
}

/// `new PDO($dsn, ...)` and `PDO::connect()`: the data source name is
/// checked as php-src's `php_pdo_internal_construct_driver()` does, then no
/// driver is found.
fn run_pdo_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_name = match native_context.read_argument(0).resolve_reference() {
        PhpValue::String(source_name) => source_name.get_byte_slice().to_vec(),
        _ => Vec::new(),
    };
    if !source_name.contains(&b':') {
        // A name without a driver prefix is looked up as `pdo.dsn.<name>` in
        // php.ini, which nphp doesn't read for PDO.
        let error_message = format!(
            "{}(): Argument #1 ($dsn) must be a valid data source name",
            native_context.get_function_name()
        );
        return Err(create_pdo_exception(native_context, &error_message));
    }
    // php-src leaves the data source name out: it may hold a password.
    Err(create_pdo_exception(
        native_context,
        "could not find driver",
    ))
}

/// A `PDOException` made with `new`, so its declared properties
/// (`errorInfo`) have their defaults.
fn create_pdo_exception(
    native_context: &mut dyn NativeContext,
    error_message: &str,
) -> NativeError {
    match native_context.create_object("PDOException", vec![PhpValue::from(error_message)]) {
        Ok(exception_object) => NativeError::ThrowObject(exception_object),
        Err(native_error) => native_error,
    }
}
