//! An extension only nphp's tests have, never a released nphp
//! (`crates/nphp/extensions.txt`): two functions, a constant, a setting
//! and what it keeps for the request. The checks of every extension
//! (`crates/nphp/extension_checks.rs`) are shown to fail on copies of this
//! one, each made to break one of them.

#![no_std]
#![forbid(unsafe_code)]

use nphp_extension::{
    ConstantDescription, ConstantValue, DefaultValue, Extension, FunctionCall, FunctionDescription,
    FunctionResult, OwnedArray, ParameterDescription, SettingAccess, SettingDescription,
    SettingRule, StopKind, ValueType,
};

/// What nphp finds here.
pub struct ExtensionEntry;

/// The texts `probe_repeat` was given in this request.
#[derive(Default)]
pub struct ProbeState {
    given_texts: Option<OwnedArray>,
}

/// The most times `probe_repeat` repeats.
const MOST_TIMES: i64 = 1_000_000;

/// `probe.separator`, by its index.
const SEPARATOR_SETTING: usize = 0;

impl Extension for ExtensionEntry {
    type RequestState = ProbeState;
    const EXTENSION_NAME: &'static str = "probe";
    const FUNCTION_ITEMS: &'static [FunctionDescription<ProbeState>] = &[
        FunctionDescription {
            function_name: "probe_repeat",
            parameter_items: &[
                ParameterDescription {
                    parameter_name: "text",
                    parameter_type: ValueType::TEXT_TYPE,
                    default_value: DefaultValue::RequiredArgument,
                },
                ParameterDescription {
                    parameter_name: "times",
                    parameter_type: ValueType::INTEGER_TYPE,
                    default_value: DefaultValue::IntegerNumber(2),
                },
            ],
            returned_type: ValueType::TEXT_TYPE,
            calls_script: false,
            function_body: repeat_text,
        },
        FunctionDescription {
            function_name: "probe_history",
            parameter_items: &[],
            returned_type: ValueType::ARRAY_TYPE,
            calls_script: false,
            function_body: list_given_texts,
        },
    ];
    const CONSTANT_ITEMS: &'static [ConstantDescription] = &[ConstantDescription {
        constant_name: "PROBE_MOST_TIMES",
        constant_value: ConstantValue::IntegerNumber(MOST_TIMES),
    }];
    const SETTING_ITEMS: &'static [SettingDescription] = &[SettingDescription {
        setting_name: "probe.separator",
        default_value: Some(b"-"),
        setting_access: SettingAccess::ScriptToo,
        setting_rule: SettingRule::ReadWhileRunning,
        check_value: Some(is_short_separator),
    }];
}

fn is_short_separator(value_bytes: &[u8]) -> bool {
    value_bytes.len() <= 8
}

/// `probe_repeat($text, $times)`: `implode(ini_get('probe.separator'),
/// array_fill(0, $times, $text))`.
fn repeat_text(mut function_call: FunctionCall<'_, ProbeState>) -> FunctionResult {
    let text_bytes = function_call.read_text(0);
    let times_count = function_call.read_integer(1);
    if !(0..=MOST_TIMES).contains(&times_count) {
        return Err(function_call.refuse_argument(
            StopKind::ValueError,
            1,
            format_args!("must be between 0 and {MOST_TIMES}"),
        ));
    }
    keep_given_text(&mut function_call)?;
    let mut separator_bytes = [0; 8];
    let separator_length = match function_call.read_setting(SEPARATOR_SETTING) {
        Some(value_bytes) => {
            separator_bytes[..value_bytes.len()].copy_from_slice(value_bytes);
            value_bytes.len()
        }
        None => 0,
    };
    let separator_bytes = &separator_bytes[..separator_length];
    let times_count = times_count as usize;
    let whole_length = (text_bytes.len() + separator_length)
        .saturating_mul(times_count)
        .saturating_sub(separator_length);
    let repeated_text = function_call.create_filled_text(whole_length, |new_bytes| {
        let mut left_bytes = new_bytes;
        for time_index in 0..times_count {
            if time_index > 0 {
                let (separator_place, rest_bytes) = left_bytes.split_at_mut(separator_length);
                separator_place.copy_from_slice(separator_bytes);
                left_bytes = rest_bytes;
            }
            let (text_place, rest_bytes) = left_bytes.split_at_mut(text_bytes.len());
            text_place.copy_from_slice(text_bytes);
            left_bytes = rest_bytes;
        }
        whole_length
    })?;
    Ok(repeated_text.into())
}

/// Adds the text of the call to those the extension keeps.
fn keep_given_text(
    function_call: &mut FunctionCall<'_, ProbeState>,
) -> Result<(), nphp_extension::CallStop> {
    let given_text = function_call.share_argument(0);
    let mut given_texts = match function_call.open_state()?.given_texts.take() {
        Some(given_texts) => given_texts,
        None => function_call.create_array(0)?,
    };
    function_call.append_item(&mut given_texts, given_text)?;
    function_call.open_state()?.given_texts = Some(given_texts);
    Ok(())
}

/// `probe_history()`: the texts given to `probe_repeat` in this request.
fn list_given_texts(mut function_call: FunctionCall<'_, ProbeState>) -> FunctionResult {
    match &function_call.open_state()?.given_texts {
        Some(given_texts) => Ok(given_texts.clone().into()),
        None => Ok(function_call.create_array(0)?.into()),
    }
}
