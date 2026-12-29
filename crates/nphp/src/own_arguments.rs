//! How nphp's own functions that check their values themselves read them,
//! written once for both modes: how many a function takes, and PHP's
//! conversions for its parameters, with their warnings and errors.
//! (`number_functions.rs`, `array_functions.rs`.)

use crate::array_blocks::ArrayView;
use crate::php_messages::{NoticeList, ValueNotice};
use crate::value_rules::*;

/// Any number of values, for [`OwnFunction::most_count`].
pub const ANY_COUNT: u8 = u8::MAX;

/// The name and the parameters of one of nphp's own functions that checks
/// how many values it gets itself.
pub struct OwnFunction {
    pub function_name: &'static str,
    /// How many values it needs, and how many it takes.
    pub needed_count: u8,
    pub most_count: u8,
    pub parameter_names: &'static [&'static str],
}

impl OwnFunction {
    pub const fn create_item(
        function_name: &'static str,
        needed_count: u8,
        most_count: u8,
        parameter_names: &'static [&'static str],
    ) -> OwnFunction {
        OwnFunction {
            function_name,
            needed_count,
            most_count,
            parameter_names,
        }
    }

    /// PHP's ArgumentCountError for `given_count` values, when the
    /// function doesn't take as many.
    #[inline(always)]
    pub fn check_count(&self, given_count: u32) -> Result<(), FunctionFailure<'static>> {
        let expected_text = if given_count < u32::from(self.needed_count) {
            match (self.needed_count, self.needed_count == self.most_count) {
                // Its two forms are counted apart.
                (2, false) if self.function_name == "strtr" => "exactly 2 arguments",
                (1, true) => "exactly 1 argument",
                (2, true) => "exactly 2 arguments",
                (3, true) => "exactly 3 arguments",
                (2, false) => "at least 2 arguments",
                (3, false) => "at least 3 arguments",
                _ => "at least 1 argument",
            }
        } else if self.most_count != ANY_COUNT && given_count > u32::from(self.most_count) {
            match (self.most_count, self.needed_count == self.most_count) {
                (0, _) => "exactly 0 arguments",
                (3, false) if self.function_name == "strtr" => "exactly 3 arguments",
                (1, _) => "exactly 1 argument",
                (2, true) => "exactly 2 arguments",
                (3, true) => "exactly 3 arguments",
                (2, false) => "at most 2 arguments",
                (3, false) => "at most 3 arguments",
                (4, false) => "at most 4 arguments",
                _ => "at most 5 arguments",
            }
        } else {
            return Ok(());
        };
        Err(FunctionFailure::WrongCount(
            self.function_name,
            expected_text,
            given_count,
        ))
    }
}

/// A call of one of those functions.
#[derive(Clone, Copy)]
pub struct OwnCall {
    pub function_number: i64,
    pub argument_count: u32,
    /// Whether the call is in code with `declare(strict_types=1)`.
    pub is_strict: bool,
}

/// Reads a call's values, as PHP converts them for its parameters.
pub struct ArgumentReader<'call, ReadArgument> {
    pub own_function: &'static OwnFunction,
    pub argument_count: u32,
    pub is_strict: bool,
    pub read_argument: ReadArgument,
    pub notice_list: &'call NoticeList,
}

impl<'value, ReadArgument: Fn(u32) -> ValueView<'value>> ArgumentReader<'_, ReadArgument> {
    #[cfg_attr(nphp_borrows_lists, inline(never))]
    pub fn find_spot(&self, argument_index: u32) -> ArgumentSpot {
        ArgumentSpot {
            function_name: self.own_function.function_name,
            argument_number: argument_index as u8 + 1,
            // One of `...$arrays` has none.
            parameter_name: self
                .own_function
                .parameter_names
                .get(argument_index as usize)
                .copied()
                .unwrap_or_default(),
        }
    }

    #[cold]
    pub fn refuse_value(
        &self,
        argument_index: u32,
        rule_text: &'static str,
    ) -> FunctionFailure<'static> {
        FunctionFailure::RefusedValue(self.find_spot(argument_index), rule_text)
    }

    /// PHP's TypeError for a value of another type than `type_name`.
    #[cold]
    pub fn refuse_type(
        &self,
        argument_index: u32,
        type_name: &'static str,
        value_view: ValueView<'_>,
    ) -> FunctionFailure<'static> {
        FunctionFailure::WrongType(
            self.find_spot(argument_index),
            type_name,
            find_given_name(value_view),
        )
    }

    #[cold]
    pub(crate) fn add_null_notice(&self, argument_index: u32, type_name: &'static str) {
        self.notice_list.add_notice(ValueNotice::NullArgument(
            self.find_spot(argument_index),
            type_name,
        ));
    }

    /// A value for a parameter of type `int|float`.
    pub fn find_number(
        &self,
        argument_index: u32,
    ) -> Result<NumberValue, FunctionFailure<'static>> {
        self.convert_number(argument_index, "int|float")
    }

    /// A value for a parameter of type `float`.
    pub fn find_float(&self, argument_index: u32) -> Result<f64, FunctionFailure<'static>> {
        self.convert_number(argument_index, "float")
            .map(NumberValue::convert_to_float)
    }

    /// A value for a parameter that takes a number, by its types' names.
    pub fn convert_number(
        &self,
        argument_index: u32,
        type_name: &'static str,
    ) -> Result<NumberValue, FunctionFailure<'static>> {
        let value_view = (self.read_argument)(argument_index);
        Ok(match value_view {
            ValueView::IntegerNumber(integer_value) => NumberValue::IntegerNumber(integer_value),
            ValueView::FloatNumber(float_value) => NumberValue::FloatNumber(float_value),
            _ if self.is_strict => {
                return Err(self.refuse_type(argument_index, type_name, value_view));
            }
            ValueView::BooleanValue(boolean_value) => {
                NumberValue::IntegerNumber(boolean_value.into())
            }
            ValueView::NullValue => {
                self.add_null_notice(argument_index, type_name);
                NumberValue::IntegerNumber(0)
            }
            ValueView::TextBytes(text_bytes) => match parse_numeric_text(text_bytes) {
                TextNumber::WholeText(number_value) => number_value,
                _ => return Err(self.refuse_type(argument_index, type_name, value_view)),
            },
            ValueView::ArrayItems(_) | ValueView::ClosureItem(_) => {
                return Err(self.refuse_type(argument_index, type_name, value_view));
            }
        })
    }

    /// A value for a parameter of type `int`, or one that takes `int`
    /// beside other types: `type_name`.
    pub fn find_integer(
        &self,
        argument_index: u32,
        type_name: &'static str,
    ) -> Result<i64, FunctionFailure<'static>> {
        let value_view = (self.read_argument)(argument_index);
        if let ValueView::IntegerNumber(integer_value) = value_view {
            return Ok(integer_value);
        }
        if self.is_strict {
            return Err(self.refuse_type(argument_index, type_name, value_view));
        }
        if value_view == ValueView::NullValue {
            self.add_null_notice(argument_index, type_name);
            return Ok(0);
        }
        let argument_spot = self.find_spot(argument_index);
        convert_to_integer_argument(argument_spot, value_view, self.notice_list)
            .map_err(|_| self.refuse_type(argument_index, type_name, value_view))
    }

    /// A value for a parameter of type `?int`.
    #[allow(dead_code)]
    pub fn find_optional_integer(
        &self,
        argument_index: u32,
    ) -> Result<Option<i64>, FunctionFailure<'static>> {
        if (self.read_argument)(argument_index) == ValueView::NullValue {
            return Ok(None);
        }
        self.find_integer(argument_index, "?int").map(Some)
    }

    /// A value for a parameter of type `string`.
    pub fn find_text<'text>(
        &self,
        argument_index: u32,
        value_buffer: &'text mut ValueBuffer,
    ) -> Result<&'text [u8], FunctionFailure<'static>>
    where
        'value: 'text,
    {
        self.convert_text(argument_index, "string", value_buffer)
    }

    /// A value for a parameter that takes a string, by its types' names.
    pub fn convert_text<'text>(
        &self,
        argument_index: u32,
        type_name: &'static str,
        value_buffer: &'text mut ValueBuffer,
    ) -> Result<&'text [u8], FunctionFailure<'static>>
    where
        'value: 'text,
    {
        let value_view = (self.read_argument)(argument_index);
        let argument_spot = self.find_spot(argument_index);
        let is_refused = match value_view {
            ValueView::TextBytes(_) => false,
            ValueView::ArrayItems(_) | ValueView::ClosureItem(_) => true,
            _ => self.is_strict,
        };
        if is_refused {
            return Err(self.refuse_type(argument_index, type_name, value_view));
        }
        Ok(convert_to_text_argument(
            argument_spot,
            value_view,
            value_buffer,
            self.notice_list,
        ))
    }

    /// A value for a parameter of type `bool`.
    pub fn find_boolean(&self, argument_index: u32) -> Result<bool, FunctionFailure<'static>> {
        match (self.read_argument)(argument_index) {
            ValueView::BooleanValue(boolean_value) => Ok(boolean_value),
            value_view
                if self.is_strict
                    || matches!(
                        value_view,
                        ValueView::ArrayItems(_) | ValueView::ClosureItem(_)
                    ) =>
            {
                Err(self.refuse_type(argument_index, "bool", value_view))
            }
            ValueView::NullValue => {
                self.add_null_notice(argument_index, "bool");
                Ok(false)
            }
            value_view => Ok(test_condition(value_view, self.notice_list)),
        }
    }

    /// A value for a parameter of type `array`.
    #[cfg_attr(nphp_borrows_lists, inline(never))]
    #[cfg_attr(not(nphp_borrows_lists), inline(always))]
    pub fn find_array(
        &self,
        argument_index: u32,
    ) -> Result<ArrayView<'value>, FunctionFailure<'static>> {
        match (self.read_argument)(argument_index) {
            ValueView::ArrayItems(array_view) => Ok(array_view),
            value_view => Err(self.refuse_type(argument_index, "array", value_view)),
        }
    }
}
