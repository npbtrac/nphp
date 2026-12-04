//! The interface between PDO and its drivers, from php-src's
//! `php_pdo_driver.h`: a driver opens a [`PdoConnection`] (php-src's
//! `pdo_dbh_methods`), which prepares [`PdoStatementDriver`]s
//! (`pdo_stmt_methods`).
//!
//! Driver methods take `&self` and keep their own state in cells, so a
//! callback into PHP while one runs (a SQLite user function) can use the
//! same connection again, as it can in php-src.

use std::any::Any;

use nphp_ext_api::{NativeContext, NativeError, PhpArray, PhpString, PhpValue};

/// `PDO::PARAM_NULL` and the other parameter types.
pub const PARAM_NULL: i64 = 0;
pub const PARAM_INT: i64 = 1;
pub const PARAM_STR: i64 = 2;
pub const PARAM_LOB: i64 = 3;
pub const PARAM_STMT: i64 = 4;
pub const PARAM_BOOL: i64 = 5;
/// The bits of a parameter type that are flags (`PDO::PARAM_INPUT_OUTPUT`,
/// `PDO::PARAM_STR_NATL`, ...), php-src's `PDO_PARAM_FLAGS`.
pub const PARAM_FLAG_MASK: i64 = 0xFFFF_0000;
#[allow(dead_code, reason = "for the mysql and pgsql drivers")]
pub const PARAM_STR_NATL: i64 = 0x4000_0000;
#[allow(dead_code, reason = "for the mysql and pgsql drivers")]
pub const PARAM_STR_CHAR: i64 = 0x2000_0000;

/// `PDO::ATTR_*`, the attributes every driver shares.
pub const ATTR_AUTOCOMMIT: i64 = 0;
#[allow(dead_code, reason = "for the mysql and pgsql drivers")]
pub const ATTR_PREFETCH: i64 = 1;
pub const ATTR_TIMEOUT: i64 = 2;
pub const ATTR_ERRMODE: i64 = 3;
pub const ATTR_SERVER_VERSION: i64 = 4;
pub const ATTR_CLIENT_VERSION: i64 = 5;
#[allow(dead_code, reason = "for the mysql and pgsql drivers")]
pub const ATTR_SERVER_INFO: i64 = 6;
#[allow(dead_code, reason = "for the mysql and pgsql drivers")]
pub const ATTR_CONNECTION_STATUS: i64 = 7;
pub const ATTR_CASE: i64 = 8;
#[allow(dead_code, reason = "for the mysql and pgsql drivers")]
pub const ATTR_CURSOR_NAME: i64 = 9;
pub const ATTR_CURSOR: i64 = 10;
pub const ATTR_ORACLE_NULLS: i64 = 11;
pub const ATTR_PERSISTENT: i64 = 12;
pub const ATTR_STATEMENT_CLASS: i64 = 13;
#[allow(dead_code, reason = "for the mysql and pgsql drivers")]
pub const ATTR_FETCH_TABLE_NAMES: i64 = 14;
#[allow(dead_code, reason = "for the mysql and pgsql drivers")]
pub const ATTR_FETCH_CATALOG_NAMES: i64 = 15;
pub const ATTR_DRIVER_NAME: i64 = 16;
pub const ATTR_STRINGIFY_FETCHES: i64 = 17;
#[allow(dead_code, reason = "for the mysql and pgsql drivers")]
pub const ATTR_MAX_COLUMN_LEN: i64 = 18;
pub const ATTR_DEFAULT_FETCH_MODE: i64 = 19;
pub const ATTR_EMULATE_PREPARES: i64 = 20;
#[allow(dead_code, reason = "for the mysql and pgsql drivers")]
pub const ATTR_DEFAULT_STR_PARAM: i64 = 21;

/// `PDO::ERRMODE_*`.
pub const ERRMODE_SILENT: i64 = 0;
pub const ERRMODE_WARNING: i64 = 1;
pub const ERRMODE_EXCEPTION: i64 = 2;

/// `PDO::CASE_*`.
pub const CASE_NATURAL: i64 = 0;
pub const CASE_UPPER: i64 = 1;
pub const CASE_LOWER: i64 = 2;

/// `PDO::CURSOR_*`.
pub const CURSOR_FWDONLY: i64 = 0;
#[allow(dead_code, reason = "for the mysql and pgsql drivers")]
pub const CURSOR_SCROLL: i64 = 1;

/// php-src's `pdo_placeholder_support`: what placeholders a statement
/// takes natively.
pub const PLACEHOLDER_NONE: u8 = 0;
pub const PLACEHOLDER_NAMED: u8 = 1;
pub const PLACEHOLDER_POSITIONAL: u8 = 2;

/// php-src's `pdo_param_event`: when PDO calls a statement's
/// [`PdoStatementDriver::run_param_hook`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamEvent {
    Alloc = 0,
    Free = 1,
    ExecPre = 2,
    ExecPost = 3,
    FetchPre = 4,
    FetchPost = 5,
    Normalize = 6,
}

/// php-src's `pdo_fetch_orientation`.
pub const FETCH_ORI_NEXT: i64 = 0;

/// Why a driver call failed.
pub enum PdoFailure {
    /// The driver set this SQLSTATE (and keeps its own error details for
    /// [`PdoConnection::collect_error_items`]): PDO reports it in the
    /// connection's error mode.
    SqlState(String),
    /// An exception (or other error) to throw as it is.
    Native(NativeError),
    /// A failure with no new error: the call returns false.
    Quiet,
}

impl From<NativeError> for PdoFailure {
    fn from(native_error: NativeError) -> Self {
        PdoFailure::Native(native_error)
    }
}

/// What a driver's connection asks of PDO's handle (fields of php-src's
/// `pdo_dbh_t` that the factory sets).
#[derive(Debug, Clone, Copy)]
pub struct ConnectionSetting {
    /// `alloc_own_columns`: PDO describes the columns right after the
    /// first execution.
    pub alloc_own_columns: bool,
    /// `skip_param_evt`: the parameter events (bit `1 << event`) the
    /// driver doesn't want.
    pub skipped_param_events: u8,
    /// `native_case`: the case of the column names the database returns.
    pub native_case: i64,
    /// `max_escaped_char_length`.
    #[allow(dead_code, reason = "for the mysql and pgsql drivers")]
    pub max_escaped_char_length: u8,
}

impl Default for ConnectionSetting {
    fn default() -> Self {
        Self {
            alloc_own_columns: false,
            skipped_param_events: 0,
            native_case: CASE_NATURAL,
            max_escaped_char_length: 0,
        }
    }
}

/// How a driver's SQL is scanned for placeholders (php-src's `scanner`
/// handler).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScannerKind {
    /// php-src's `default_scanner`.
    Standard,
    /// pdo_sqlite's scanner: also skips backquoted and bracketed names.
    Sqlite,
    /// pdo_mysql's scanner: backquoted names and `\` escapes in quotes.
    #[allow(dead_code, reason = "for the mysql and pgsql drivers")]
    Mysql,
    /// pdo_pgsql's scanner: dollar quotes, `??` escapes and `E''`.
    Pgsql,
}

/// What PDO's handle tells a driver call about itself.
#[derive(Debug, Clone, Copy)]
pub struct HandleView {
    /// `PDO::ATTR_ERRMODE`.
    #[allow(dead_code, reason = "for the mysql and pgsql drivers")]
    pub error_mode: i64,
    /// `PDO::ATTR_AUTOCOMMIT`.
    #[allow(dead_code, reason = "for the mysql and pgsql drivers")]
    pub is_auto_commit: bool,
    /// `PDO::ATTR_STRINGIFY_FETCHES`.
    #[allow(dead_code, reason = "for the mysql and pgsql drivers")]
    pub is_stringify: bool,
    #[allow(dead_code, reason = "for the mysql and pgsql drivers")]
    pub is_persistent: bool,
}

/// What opening a connection needs (php-src's `pdo_dbh_t` as a factory
/// sees it).
pub struct ConnectRequest<'request> {
    /// The data source name after `driver:`.
    pub data_source: Vec<u8>,
    #[allow(dead_code, reason = "for the mysql and pgsql drivers")]
    pub user_name: Option<Vec<u8>>,
    #[allow(dead_code, reason = "for the mysql and pgsql drivers")]
    pub password_text: Option<Vec<u8>>,
    /// The constructor's `$options`.
    pub driver_option_map: Option<&'request PhpArray>,
    /// `PDO::ATTR_AUTOCOMMIT` from the options.
    #[allow(dead_code, reason = "for the mysql and pgsql drivers")]
    pub is_auto_commit: bool,
    /// `PDO::ATTR_ERRMODE` from the options.
    #[allow(dead_code, reason = "for the mysql and pgsql drivers")]
    pub error_mode: i64,
    #[allow(dead_code, reason = "for the mysql and pgsql drivers")]
    pub is_persistent: bool,
}

/// A driver (php-src's `pdo_driver_t`).
pub struct PdoDriverEntry {
    /// The name in data source names (`sqlite`, `mysql`, `pgsql`).
    pub driver_name: &'static str,
    /// The class `PDO::connect()` makes (`Pdo\Sqlite`), php-src's
    /// driver-specific class.
    pub specific_class_name: &'static str,
    /// php-src's `db_handle_factory`: opens the connection, or the
    /// exception the constructor throws.
    pub open_connection: OpenConnectionHandler,
    /// The methods the driver adds to a PDO object it connected (php-src's
    /// `get_driver_methods`, `PDO::sqliteCreateFunction()`): a module
    /// whose stub declares them in `class PDO`.
    pub legacy_method_module: Option<&'static nphp_ext_api::ExtensionModule>,
}

/// A driver's `db_handle_factory`.
pub type OpenConnectionHandler =
    fn(&mut dyn NativeContext, &ConnectRequest<'_>) -> Result<Box<dyn PdoConnection>, NativeError>;

/// A column's description (php-src's `pdo_column_data`).
#[derive(Debug, Clone)]
pub struct ColumnInfo {
    pub column_name: PhpString,
    /// `maxlen`; `None` for php-src's `SIZE_MAX` (unknown).
    pub max_length: Option<u64>,
    pub precision_value: i64,
}

/// The key of a bound parameter or column in its table: its name, or
/// its zero-based position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParamKey {
    Name(PhpString),
    Position(i64),
}

/// A bound parameter or column (php-src's `pdo_bound_param_data`).
pub struct BoundParam {
    /// The key in the statement's table.
    pub param_key: ParamKey,
    /// The variable (a reference, for `bindParam()`/`bindColumn()`) or
    /// the value.
    pub param_value: PhpValue,
    /// The optional driver options of `bindParam()`.
    pub driver_option: Option<PhpValue>,
    /// The zero-based position, -1 while only the name is known.
    pub param_number: i64,
    /// The name, with its `:` for a parameter.
    pub param_name: Option<PhpString>,
    pub max_value_length: i64,
    pub param_type: i64,
    /// A parameter (rather than a column).
    pub is_param: bool,
    /// Whatever the driver keeps with the parameter.
    #[allow(dead_code, reason = "for the mysql and pgsql drivers")]
    pub driver_data: Option<Box<dyn Any>>,
}

impl BoundParam {
    /// The value, through the reference of a bound variable.
    pub fn read_param_value(&self) -> PhpValue {
        self.param_value.resolve_reference()
    }

    /// Replaces the value (in the bound variable, for a reference), as
    /// php-src's drivers convert a parameter in place.
    pub fn write_param_value(&mut self, new_value: PhpValue) {
        match &self.param_value {
            PhpValue::Reference(param_reference) => param_reference.set_value(new_value),
            _ => self.param_value = new_value,
        }
    }
}

/// A database connection (php-src's `pdo_dbh_methods` with the driver's
/// data). Dropping it closes the connection.
pub trait PdoConnection {
    fn get_connection_setting(&self) -> ConnectionSetting;

    /// The placeholder scanner for emulated prepares.
    fn get_scanner_kind(&self) -> ScannerKind {
        ScannerKind::Standard
    }

    /// `preparer`.
    fn prepare_statement(
        &self,
        native_context: &mut dyn NativeContext,
        handle_view: HandleView,
        query_text: &PhpString,
        driver_option_map: Option<&PhpArray>,
    ) -> Result<Box<dyn PdoStatementDriver>, PdoFailure>;

    /// `doer`: the number of affected rows.
    fn execute_direct(
        &self,
        native_context: &mut dyn NativeContext,
        handle_view: HandleView,
        query_text: &PhpString,
    ) -> Result<i64, PdoFailure>;

    /// `quoter`; `None` when the driver doesn't quote.
    fn quote_string(
        &self,
        native_context: &mut dyn NativeContext,
        handle_view: HandleView,
        unquoted_bytes: &[u8],
        param_type: i64,
    ) -> Option<Result<Vec<u8>, PdoFailure>>;

    /// `begin`; `None` when the driver has no transactions.
    fn begin_transaction(
        &self,
        native_context: &mut dyn NativeContext,
        handle_view: HandleView,
    ) -> Option<Result<(), PdoFailure>>;

    fn commit_transaction(
        &self,
        native_context: &mut dyn NativeContext,
        handle_view: HandleView,
    ) -> Result<(), PdoFailure>;

    fn roll_back_transaction(
        &self,
        native_context: &mut dyn NativeContext,
        handle_view: HandleView,
    ) -> Result<(), PdoFailure>;

    /// `in_transaction`; `None` to use PDO's own flag.
    fn check_in_transaction(&self) -> Option<bool> {
        None
    }

    /// `set_attribute`: `Ok(true)` when set, `Ok(false)` for an attribute
    /// the driver doesn't take; `None` when the driver has no handler.
    fn set_attribute(
        &self,
        native_context: &mut dyn NativeContext,
        handle_view: HandleView,
        attribute_id: i64,
        attribute_value: &PhpValue,
    ) -> Option<Result<bool, PdoFailure>>;

    /// `get_attribute`: `Ok(None)` for an attribute the driver doesn't
    /// know; `None` when it has no handler.
    fn get_attribute(
        &self,
        native_context: &mut dyn NativeContext,
        handle_view: HandleView,
        attribute_id: i64,
    ) -> Option<Result<Option<PhpValue>, PdoFailure>>;

    /// `last_id`; `None` when the driver has none.
    fn read_last_insert_id(
        &self,
        native_context: &mut dyn NativeContext,
        handle_view: HandleView,
        sequence_name: Option<&PhpString>,
    ) -> Option<Result<PhpString, PdoFailure>>;

    /// `fetch_err`: the driver's error details after the SQLSTATE (the
    /// native code and message), for the connection or a statement.
    fn collect_error_items(
        &self,
        statement_driver: Option<&dyn PdoStatementDriver>,
    ) -> Vec<PhpValue>;

    /// `check_liveness`, for a persistent connection taken again.
    fn check_liveness(&self) -> bool {
        true
    }

    /// The connection as `Any`, for the driver's own methods
    /// (`Pdo\Sqlite::createFunction()`).
    #[allow(dead_code, reason = "for the mysql and pgsql drivers")]
    fn as_any(&self) -> &dyn Any;

    /// The PHP values the driver holds (callbacks), for the request's
    /// end.
    fn take_owned_values(&self) -> Vec<PhpValue> {
        Vec::new()
    }
}

/// What a statement driver may change on PDO's statement.
pub struct StatementCore {
    /// `column_count`; set through [`Self::set_column_count`].
    pub column_count: i64,
    /// Whether the columns were described; reset when the count changes.
    pub has_columns: bool,
    /// `row_count`.
    pub row_count: i64,
    /// `executed`: run at least once.
    pub is_executed: bool,
    /// The statement's SQLSTATE.
    pub error_code: String,
    /// The parameters bound to the statement.
    pub bound_param_items: Vec<BoundParam>,
}

impl StatementCore {
    /// php-src's `php_pdo_stmt_set_column_count()`.
    pub fn set_column_count(&mut self, new_count: i64) {
        if !self.has_columns || new_count != self.column_count {
            self.has_columns = false;
        }
        self.column_count = new_count;
    }
}

/// A prepared statement (php-src's `pdo_stmt_methods` with the driver's
/// data). Dropping it frees it.
pub trait PdoStatementDriver {
    /// `supports_placeholders`.
    fn get_placeholder_support(&self) -> u8;

    /// `named_rewrite_template` (`$%d` for pgsql).
    fn get_named_rewrite_template(&self) -> Option<&'static str> {
        None
    }

    /// `executer`, with the query to send when PDO emulated the prepare.
    fn execute_statement(
        &self,
        native_context: &mut dyn NativeContext,
        statement_core: &mut StatementCore,
        active_query: Option<&PhpString>,
    ) -> Result<(), PdoFailure>;

    /// `fetcher`: false when there is no more row (or on an error, set in
    /// `statement_core.error_code`).
    fn fetch_row(
        &self,
        native_context: &mut dyn NativeContext,
        statement_core: &mut StatementCore,
        fetch_orientation: i64,
        fetch_offset: i64,
    ) -> Result<bool, PdoFailure>;

    /// `describer`.
    fn describe_column(
        &self,
        statement_core: &mut StatementCore,
        column_number: i64,
    ) -> Result<ColumnInfo, PdoFailure>;

    /// `get_col`: the value of a column of the current row.
    fn read_column(
        &self,
        native_context: &mut dyn NativeContext,
        statement_core: &mut StatementCore,
        column_number: i64,
        requested_type: Option<i64>,
    ) -> Result<PhpValue, PdoFailure>;

    /// `param_hook`, for the parameter at `param_index` of
    /// `statement_core.bound_param_items` (or of the bound columns, when
    /// `bound_param` is given instead).
    fn run_param_hook(
        &self,
        _native_context: &mut dyn NativeContext,
        _statement_core: &mut StatementCore,
        _bound_param: &mut BoundParam,
        _param_event: ParamEvent,
    ) -> Result<(), PdoFailure> {
        Ok(())
    }

    /// Whether the driver has a `param_hook` at all.
    fn has_param_hook(&self) -> bool {
        false
    }

    /// `set_attribute`; `None` when the driver has no handler.
    fn set_attribute(
        &self,
        _native_context: &mut dyn NativeContext,
        _statement_core: &mut StatementCore,
        _attribute_id: i64,
        _attribute_value: &PhpValue,
    ) -> Option<Result<bool, PdoFailure>> {
        None
    }

    /// `get_attribute`: `Ok(None)` for an unknown attribute; `None` when
    /// the driver has no handler.
    fn get_attribute(
        &self,
        _native_context: &mut dyn NativeContext,
        _statement_core: &mut StatementCore,
        _attribute_id: i64,
    ) -> Option<Result<Option<PhpValue>, PdoFailure>> {
        None
    }

    /// `get_column_meta`; `None` when the driver has none.
    fn read_column_meta(
        &self,
        _native_context: &mut dyn NativeContext,
        _statement_core: &mut StatementCore,
        _column_number: i64,
    ) -> Option<Result<PhpArray, PdoFailure>> {
        None
    }

    /// Whether the driver has `next_rowset`.
    fn has_rowsets(&self) -> bool {
        false
    }

    /// `next_rowset`; `None` when the driver has none.
    fn move_next_rowset(
        &self,
        _native_context: &mut dyn NativeContext,
        _statement_core: &mut StatementCore,
    ) -> Option<Result<bool, PdoFailure>> {
        None
    }

    /// `cursor_closer`; `None` when the driver has none.
    fn close_cursor(
        &self,
        _native_context: &mut dyn NativeContext,
        _statement_core: &mut StatementCore,
    ) -> Option<Result<(), PdoFailure>> {
        None
    }

    /// The `bound_param_map` the driver's preparer made when it parsed the
    /// query itself (pdo_mysql's native prepares rewrite `:name` to `?`).
    fn take_param_map_items(&self) -> Option<crate::sql_parser::ParamMapItems> {
        None
    }

    #[allow(dead_code, reason = "for the mysql and pgsql drivers")]
    fn as_any(&self) -> &dyn Any;
}

/// php-src's `pdo_attr_lval()`: an integer option of the constructor's
/// or `prepare()`'s options.
pub fn read_option_int(
    native_context: &mut dyn NativeContext,
    option_map: Option<&PhpArray>,
    option_id: i64,
    default_value: i64,
) -> i64 {
    use nphp_ext_api::{ArrayKey, NativeContextShortcut};
    match option_map.and_then(|option_array| option_array.get_value(&ArrayKey::Int(option_id))) {
        Some(option_value) => native_context.convert_to_int(&option_value.resolve_reference()),
        None => default_value,
    }
}

/// php-src's `pdo_attr_strval()`: a string option, `None` when absent.
#[allow(dead_code, reason = "for the mysql and pgsql drivers")]
pub fn read_option_string(
    native_context: &mut dyn NativeContext,
    option_map: Option<&PhpArray>,
    option_id: i64,
) -> Result<Option<PhpString>, NativeError> {
    use nphp_ext_api::ArrayKey;
    match option_map.and_then(|option_array| option_array.get_value(&ArrayKey::Int(option_id))) {
        Some(option_value) => Ok(Some(
            native_context.convert_to_string(&option_value.resolve_reference())?,
        )),
        None => Ok(None),
    }
}

/// php-src's `pdo_get_long_param()`: an attribute value that must be an
/// int (a bool, or an integer string).
pub fn read_long_param(attribute_value: &PhpValue) -> Result<i64, NativeError> {
    match attribute_value.resolve_reference() {
        PhpValue::Int(int_value) => Ok(int_value),
        PhpValue::Bool(bool_value) => Ok(i64::from(bool_value)),
        PhpValue::String(string_value) => {
            use nphp_ext_api::nphp_runtime::numeric_string::{NumericValue, parse_numeric_string};
            match parse_numeric_string(string_value.get_byte_slice(), false) {
                Some(numeric_parse) => match numeric_parse.numeric_value {
                    NumericValue::Int(int_value) => Ok(int_value),
                    NumericValue::Float(_) => Err(create_attribute_type_error(
                        "int",
                        &PhpValue::String(string_value),
                    )),
                },
                None => Err(create_attribute_type_error(
                    "int",
                    &PhpValue::String(string_value),
                )),
            }
        }
        other_value => Err(create_attribute_type_error("int", &other_value)),
    }
}

/// php-src's `pdo_get_bool_param()`.
pub fn read_bool_param(attribute_value: &PhpValue) -> Result<bool, NativeError> {
    match attribute_value.resolve_reference() {
        PhpValue::Bool(bool_value) => Ok(bool_value),
        PhpValue::Int(int_value) => Ok(int_value != 0),
        other_value => Err(create_attribute_type_error("bool", &other_value)),
    }
}

fn create_attribute_type_error(type_name: &str, attribute_value: &PhpValue) -> NativeError {
    NativeError::create_type_error(format!(
        "Attribute value must be of type {type_name} for selected attribute, {} given",
        describe_value_name(attribute_value)
    ))
}

/// php-src's `zend_zval_value_name()`: the type name of a value in error
/// messages (`int`, `string`, the class of an object).
pub fn describe_value_name(php_value: &PhpValue) -> String {
    match php_value.resolve_reference() {
        PhpValue::Null => "null".to_string(),
        PhpValue::Bool(true) => "true".to_string(),
        PhpValue::Bool(false) => "false".to_string(),
        PhpValue::Int(_) => "int".to_string(),
        PhpValue::Float(_) => "float".to_string(),
        PhpValue::String(_) => "string".to_string(),
        PhpValue::Array(_) => "array".to_string(),
        PhpValue::Object(object_handle) => object_handle.get_display_class_name(),
        other_value => other_value.get_type_name().to_string(),
    }
}

/// php-src's `php_pdo_parse_data_source()`: the values of the `name=value`
/// pairs of a data source name (`;;` is a literal `;`) for the names
/// asked, in their order; `None` for a name that isn't there.
#[allow(dead_code, reason = "for the mysql and pgsql drivers")]
pub fn parse_data_source(data_source: &[u8], option_name_items: &[&str]) -> Vec<Option<Vec<u8>>> {
    let mut option_value_items: Vec<Option<Vec<u8>>> = vec![None; option_name_items.len()];
    let source_length = data_source.len();
    let mut byte_index = 0;
    let mut option_start = 0;
    while byte_index < source_length {
        if data_source[byte_index] == 0 {
            break;
        }
        if data_source[byte_index] != b'=' {
            byte_index += 1;
            continue;
        }
        byte_index += 1;
        let value_start = byte_index;
        let mut semicolon_index: Option<usize> = None;
        let mut doubled_semicolon_count = 0;
        while byte_index < source_length {
            if data_source[byte_index] == 0 {
                semicolon_index = Some(byte_index);
                byte_index += 1;
                break;
            }
            if data_source[byte_index] == b';' {
                if byte_index + 1 >= source_length || data_source[byte_index + 1] != b';' {
                    semicolon_index = Some(byte_index);
                    byte_index += 1;
                    break;
                }
                doubled_semicolon_count += 1;
                byte_index += 2;
                continue;
            }
            byte_index += 1;
        }
        let value_end = semicolon_index.unwrap_or(byte_index);
        let option_name = &data_source[option_start..value_start - 1];
        if let Some(name_index) = option_name_items
            .iter()
            .position(|known_name| known_name.as_bytes() == option_name)
        {
            let raw_value = &data_source[value_start..value_end.max(value_start)];
            let option_value = if doubled_semicolon_count == 0 {
                raw_value.to_vec()
            } else {
                let mut unescaped_value = Vec::with_capacity(raw_value.len());
                let mut value_index = 0;
                while value_index < raw_value.len() && raw_value[value_index] != 0 {
                    unescaped_value.push(raw_value[value_index]);
                    value_index += if raw_value[value_index] == b';' { 2 } else { 1 };
                }
                unescaped_value
            };
            option_value_items[name_index] = Some(option_value);
        }
        while byte_index < source_length && data_source[byte_index].is_ascii_whitespace() {
            byte_index += 1;
        }
        option_start = byte_index;
    }
    option_value_items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_data_source_reads_pairs() {
        let value_items = parse_data_source(
            b"host=localhost;dbname=a;;b; port=3306",
            &["host", "port", "dbname", "unix_socket"],
        );
        assert_eq!(value_items[0].as_deref(), Some(&b"localhost"[..]));
        assert_eq!(value_items[1].as_deref(), Some(&b"3306"[..]));
        assert_eq!(value_items[2].as_deref(), Some(&b"a;b"[..]));
        assert_eq!(value_items[3], None);
    }
}
