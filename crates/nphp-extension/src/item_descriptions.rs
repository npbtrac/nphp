//! What an extension says about itself.

use crate::function_call::FunctionCall;
use crate::given_values::FunctionResult;

/// An extension: its crate has one type named `ExtensionEntry` with this
/// trait.
pub trait Extension: 'static {
    /// What the extension keeps for a request: made the first time a
    /// function asks for it ([`FunctionCall::open_state`]), let go of when
    /// the request ends. `()` for nothing.
    type RequestState: Default + 'static;
    /// Its name as PHP writes it (`ctype`).
    const EXTENSION_NAME: &'static str;
    /// Its functions, in PHP's order (`get_extension_funcs` gives them so).
    const FUNCTION_ITEMS: &'static [FunctionDescription<Self::RequestState>];
    /// Its constants.
    const CONSTANT_ITEMS: &'static [ConstantDescription] = &[];
    /// Its settings.
    const SETTING_ITEMS: &'static [SettingDescription] = &[];
}

/// What a function does: called only with values its description allows.
pub type FunctionBody<RequestState> = fn(FunctionCall<'_, RequestState>) -> FunctionResult;

/// A function of PHP.
pub struct FunctionDescription<RequestState: 'static> {
    /// Its name in lower case (PHP finds it in any case).
    pub function_name: &'static str,
    /// Its parameters, at most [`FunctionCall::MOST_PARAMETERS`].
    pub parameter_items: &'static [ParameterDescription],
    /// The type of what it gives.
    pub returned_type: ValueType,
    /// Whether it calls functions of the script
    /// ([`FunctionCall::call_function`]): it then keeps its own uses of
    /// its values, which the script may change meanwhile.
    pub calls_script: bool,
    /// What it does.
    pub function_body: FunctionBody<RequestState>,
}

/// A parameter of a function.
#[derive(Clone, Copy)]
pub struct ParameterDescription {
    /// Its name with no `$`, as PHP's manual has it: a call may give its
    /// value by this name.
    pub parameter_name: &'static str,
    /// The types it takes: a value of another is converted as PHP does,
    /// or refused with PHP's `TypeError`.
    pub parameter_type: ValueType,
    /// What it is when a call leaves it out.
    pub default_value: DefaultValue,
}

/// What a parameter is when a call leaves it out.
#[derive(Clone, Copy)]
pub enum DefaultValue {
    /// Every call gives it.
    RequiredArgument,
    /// `null`, whatever the type says.
    NullValue,
    /// `true` or `false`.
    BooleanValue(bool),
    /// A whole number.
    IntegerNumber(i64),
    /// A float.
    FloatNumber(f64),
    /// A string.
    TextBytes(&'static [u8]),
    /// `[]`.
    EmptyArray,
    /// It may be left out, and the function sees it as `null` with
    /// [`FunctionCall::count_given`] below its place; PHP has no value
    /// for it, so a call by name can't pass over it.
    UnknownDefault,
    /// `...$values`: the last parameter, for any number of values
    /// ([`FunctionCall::count_rest`]).
    RestValues,
}

/// A set of types, as `int|string|null`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ValueType(u16);

impl ValueType {
    /// `null`, or the `?` of `?int`.
    pub const NULL_TYPE: ValueType = ValueType(1);
    /// `false` alone, as in `string|false`.
    pub const FALSE_TYPE: ValueType = ValueType(1 << 1);
    /// `true` alone.
    pub const TRUE_TYPE: ValueType = ValueType(1 << 2);
    /// `bool`.
    pub const BOOLEAN_TYPE: ValueType = ValueType(1 << 1 | 1 << 2);
    /// `int`.
    pub const INTEGER_TYPE: ValueType = ValueType(1 << 3);
    /// `float`.
    pub const FLOAT_TYPE: ValueType = ValueType(1 << 4);
    /// `string`.
    pub const TEXT_TYPE: ValueType = ValueType(1 << 5);
    /// `array`.
    pub const ARRAY_TYPE: ValueType = ValueType(1 << 6);
    /// `Closure`.
    pub const CLOSURE_TYPE: ValueType = ValueType(1 << 8);
    /// `callable`: the name of a function the script can call
    /// ([`FunctionCall::call_function`]). Not beside another type but
    /// `null`.
    pub const CALLABLE_TYPE: ValueType = ValueType(1 << 9);
    /// `void`, for what a function gives: it gives `null`.
    pub const VOID_TYPE: ValueType = ValueType(1 << 11);
    /// `mixed`: any value, as it is.
    pub const MIXED_TYPE: ValueType = ValueType(((1 << 7) - 1) | (1 << 8) | (1 << 13));

    /// The types of both: `ValueType::INTEGER_TYPE.join_type(ValueType::TEXT_TYPE)`
    /// is `string|int`.
    pub const fn join_type(self, other_type: ValueType) -> ValueType {
        ValueType(self.0 | other_type.0)
    }

    /// This one or `null`: `?int`.
    pub const fn allow_null(self) -> ValueType {
        self.join_type(ValueType::NULL_TYPE)
    }

    /// Whether every type of `other_type` is one of these.
    pub const fn has_type(self, other_type: ValueType) -> bool {
        other_type.0 & !self.0 == 0
    }

    /// The set as a number, one bit a type.
    pub const fn find_number(self) -> u16 {
        self.0
    }
}

/// A constant of PHP. nphp puts its value in the script when it reads it.
#[derive(Clone, Copy)]
pub struct ConstantDescription {
    /// Its name, whose case counts.
    pub constant_name: &'static str,
    /// Its value.
    pub constant_value: ConstantValue,
}

/// The value of a constant.
#[derive(Clone, Copy)]
pub enum ConstantValue {
    /// `null`.
    NullValue,
    /// `true` or `false`.
    BooleanValue(bool),
    /// A whole number.
    IntegerNumber(i64),
    /// A float.
    FloatNumber(f64),
    /// A string.
    TextBytes(&'static [u8]),
}

/// A setting of PHP (`-d name=value`, an ini file, `ini_set`).
#[derive(Clone, Copy)]
pub struct SettingDescription {
    /// Its name, whose case counts (`mbstring.language`).
    pub setting_name: &'static str,
    /// Its value when nothing sets it, as `php -n` has it; `None` for
    /// none (`ini_get` gives `""`).
    pub default_value: Option<&'static [u8]>,
    /// Who may change it.
    pub setting_access: SettingAccess,
    /// When its value is known.
    pub setting_rule: SettingRule,
    /// Whether it takes a value `ini_set` gives, or a setting's file:
    /// `ini_set` gives `false` for one it refuses, and the setting keeps
    /// the value it has. `None` takes any.
    pub check_value: Option<fn(&[u8]) -> bool>,
}

impl SettingDescription {
    /// Whether it takes this value from who may change it.
    #[doc(hidden)]
    pub fn takes_value(&self, value_bytes: &[u8]) -> bool {
        self.check_value
            .is_none_or(|check_value| check_value(value_bytes))
    }

    /// Whether `ini_set` may give it this value.
    #[doc(hidden)]
    pub fn takes_script_value(&self, value_bytes: &[u8]) -> bool {
        self.setting_access == SettingAccess::ScriptToo && self.takes_value(value_bytes)
    }
}

/// Who may change a setting, as PHP's manual says (`INI_ALL` ...).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SettingAccess {
    /// `INI_SYSTEM`: an ini file or `-d`.
    SystemOnly = 4,
    /// `INI_PERDIR`: a folder's file too.
    FolderToo = 6,
    /// `INI_ALL`: the script too, with `ini_set`.
    ScriptToo = 7,
}

/// When a setting's value is known: the rule nphp's own settings follow.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SettingRule {
    /// A compiled program has the value it was compiled with. For the
    /// settings a script can't change.
    FixedWhenCompiling,
    /// Looked at while the script runs. For those `ini_set` changes.
    ReadWhileRunning,
}
