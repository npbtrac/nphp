//! Saving a compiled unit to bytes and loading it back.
//!
//! This is the plain save and load the tests use (the bundle format of
//! #20 builds on it later). A saved unit starts with a header that records
//! what it was compiled with: the format version, the nphp version and the
//! PHP version the source was parsed as. [`load_compiled_script`] refuses
//! a unit whose header doesn't match, so a unit is never run by an nphp
//! that compiled it differently.
//!
//! The bytecode holds no file paths (`__FILE__`, closure names and
//! anonymous class names are filled in when the code runs), so a loaded
//! unit runs from any path.

mod bytecode_codec;

use crate::bytecode::CompiledScript;

/// The first bytes of a saved unit.
const UNIT_MAGIC: &[u8] = b"NPHPUNIT";
/// The version of the saved format; raise it when the bytecode changes.
pub const UNIT_FORMAT_VERSION: u32 = 10;

/// What a unit was compiled with: a saved unit is only loaded by an
/// nphp that compiles the same way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitSetting {
    pub nphp_version: String,
    /// The PHP version the source was parsed as (`8.5`).
    pub php_version: String,
}

impl UnitSetting {
    /// This nphp's settings, for the given PHP version.
    pub fn create_current(php_version: &str) -> Self {
        Self {
            nphp_version: env!("CARGO_PKG_VERSION").to_string(),
            php_version: php_version.to_string(),
        }
    }
}

/// Why a saved unit couldn't be loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitFormatError {
    pub error_message: String,
}

impl UnitFormatError {
    pub fn create_error(error_message: impl Into<String>) -> Self {
        Self {
            error_message: error_message.into(),
        }
    }
}

/// The bytes of a saved unit.
pub fn save_compiled_script(
    compiled_script: &CompiledScript,
    unit_setting: &UnitSetting,
) -> Vec<u8> {
    let mut unit_writer = UnitWriter {
        output_bytes: UNIT_MAGIC.to_vec(),
    };
    UNIT_FORMAT_VERSION.write_unit(&mut unit_writer);
    unit_setting.nphp_version.write_unit(&mut unit_writer);
    unit_setting.php_version.write_unit(&mut unit_writer);
    compiled_script.write_unit(&mut unit_writer);
    unit_writer.output_bytes
}

/// A saved unit, if it was saved by this format with these settings.
pub fn load_compiled_script(
    unit_bytes: &[u8],
    unit_setting: &UnitSetting,
) -> Result<CompiledScript, UnitFormatError> {
    let Some(payload_bytes) = unit_bytes.strip_prefix(UNIT_MAGIC) else {
        return Err(UnitFormatError::create_error("not a compiled nphp unit"));
    };
    let mut unit_reader = UnitReader {
        input_bytes: payload_bytes,
        read_position: 0,
    };
    let format_version = u32::read_unit(&mut unit_reader)?;
    if format_version != UNIT_FORMAT_VERSION {
        return Err(UnitFormatError::create_error(format!(
            "unit format {format_version}, expected {UNIT_FORMAT_VERSION}"
        )));
    }
    let saved_setting = UnitSetting {
        nphp_version: String::read_unit(&mut unit_reader)?,
        php_version: String::read_unit(&mut unit_reader)?,
    };
    if saved_setting != *unit_setting {
        return Err(UnitFormatError::create_error(format!(
            "unit compiled by nphp {} for PHP {}, not by nphp {} for PHP {}",
            saved_setting.nphp_version,
            saved_setting.php_version,
            unit_setting.nphp_version,
            unit_setting.php_version
        )));
    }
    let compiled_script = CompiledScript::read_unit(&mut unit_reader)?;
    if unit_reader.read_position != unit_reader.input_bytes.len() {
        return Err(UnitFormatError::create_error("bytes left after the unit"));
    }
    Ok(compiled_script)
}

/// Writes values in the saved format: little-endian numbers, lengths
/// before byte strings and lists, a tag before each enum variant.
pub struct UnitWriter {
    output_bytes: Vec<u8>,
}

impl UnitWriter {
    pub fn write_tag(&mut self, variant_tag: u16) {
        self.output_bytes
            .extend_from_slice(&variant_tag.to_le_bytes());
    }

    fn write_length(&mut self, item_count: usize) {
        self.output_bytes
            .extend_from_slice(&(item_count as u64).to_le_bytes());
    }
}

/// Reads what [`UnitWriter`] wrote, failing on truncated or corrupt input
/// (never panicking).
pub struct UnitReader<'unit> {
    input_bytes: &'unit [u8],
    read_position: usize,
}

impl UnitReader<'_> {
    pub fn read_tag(&mut self) -> Result<u16, UnitFormatError> {
        Ok(u16::from_le_bytes(self.read_array()?))
    }

    fn read_length(&mut self) -> Result<usize, UnitFormatError> {
        let item_count = u64::from_le_bytes(self.read_array()?);
        // A length can't be more than the bytes left (each item takes at
        // least one): corrupt input fails here instead of allocating.
        let byte_count = (self.input_bytes.len() - self.read_position) as u64;
        if item_count > byte_count {
            return Err(UnitFormatError::create_error(
                "length past the end of the unit",
            ));
        }
        Ok(item_count as usize)
    }

    fn read_array<const BYTE_COUNT: usize>(&mut self) -> Result<[u8; BYTE_COUNT], UnitFormatError> {
        let byte_slice = self.read_byte_slice(BYTE_COUNT)?;
        Ok(byte_slice
            .try_into()
            .expect("the slice has BYTE_COUNT bytes"))
    }

    fn read_byte_slice(&mut self, byte_count: usize) -> Result<&[u8], UnitFormatError> {
        let end_position = self
            .read_position
            .checked_add(byte_count)
            .filter(|end_position| *end_position <= self.input_bytes.len())
            .ok_or_else(|| UnitFormatError::create_error("unexpected end of the unit"))?;
        let byte_slice = &self.input_bytes[self.read_position..end_position];
        self.read_position = end_position;
        Ok(byte_slice)
    }
}

/// A value that can be saved in a unit.
pub trait UnitCodec: Sized {
    fn write_unit(&self, unit_writer: &mut UnitWriter);
    fn read_unit(unit_reader: &mut UnitReader<'_>) -> Result<Self, UnitFormatError>;
}

impl UnitCodec for u32 {
    fn write_unit(&self, unit_writer: &mut UnitWriter) {
        unit_writer
            .output_bytes
            .extend_from_slice(&self.to_le_bytes());
    }

    fn read_unit(unit_reader: &mut UnitReader<'_>) -> Result<Self, UnitFormatError> {
        Ok(u32::from_le_bytes(unit_reader.read_array()?))
    }
}

impl UnitCodec for i64 {
    fn write_unit(&self, unit_writer: &mut UnitWriter) {
        unit_writer
            .output_bytes
            .extend_from_slice(&self.to_le_bytes());
    }

    fn read_unit(unit_reader: &mut UnitReader<'_>) -> Result<Self, UnitFormatError> {
        Ok(i64::from_le_bytes(unit_reader.read_array()?))
    }
}

impl UnitCodec for f64 {
    fn write_unit(&self, unit_writer: &mut UnitWriter) {
        unit_writer
            .output_bytes
            .extend_from_slice(&self.to_bits().to_le_bytes());
    }

    fn read_unit(unit_reader: &mut UnitReader<'_>) -> Result<Self, UnitFormatError> {
        Ok(f64::from_bits(u64::from_le_bytes(
            unit_reader.read_array()?,
        )))
    }
}

impl UnitCodec for bool {
    fn write_unit(&self, unit_writer: &mut UnitWriter) {
        unit_writer.output_bytes.push(u8::from(*self));
    }

    fn read_unit(unit_reader: &mut UnitReader<'_>) -> Result<Self, UnitFormatError> {
        match unit_reader.read_array::<1>()? {
            [0] => Ok(false),
            [1] => Ok(true),
            _ => Err(UnitFormatError::create_error("bad bool")),
        }
    }
}

impl UnitCodec for Box<[u8]> {
    fn write_unit(&self, unit_writer: &mut UnitWriter) {
        unit_writer.write_length(self.len());
        unit_writer.output_bytes.extend_from_slice(self);
    }

    fn read_unit(unit_reader: &mut UnitReader<'_>) -> Result<Self, UnitFormatError> {
        let byte_count = unit_reader.read_length()?;
        Ok(unit_reader.read_byte_slice(byte_count)?.into())
    }
}

impl UnitCodec for String {
    fn write_unit(&self, unit_writer: &mut UnitWriter) {
        unit_writer.write_length(self.len());
        unit_writer.output_bytes.extend_from_slice(self.as_bytes());
    }

    fn read_unit(unit_reader: &mut UnitReader<'_>) -> Result<Self, UnitFormatError> {
        let byte_count = unit_reader.read_length()?;
        String::from_utf8(unit_reader.read_byte_slice(byte_count)?.to_vec())
            .map_err(|_| UnitFormatError::create_error("bad UTF-8 text"))
    }
}

impl UnitCodec for Box<str> {
    fn write_unit(&self, unit_writer: &mut UnitWriter) {
        unit_writer.write_length(self.len());
        unit_writer.output_bytes.extend_from_slice(self.as_bytes());
    }

    fn read_unit(unit_reader: &mut UnitReader<'_>) -> Result<Self, UnitFormatError> {
        Ok(String::read_unit(unit_reader)?.into_boxed_str())
    }
}

impl<FirstType: UnitCodec, SecondType: UnitCodec> UnitCodec for (FirstType, SecondType) {
    fn write_unit(&self, unit_writer: &mut UnitWriter) {
        self.0.write_unit(unit_writer);
        self.1.write_unit(unit_writer);
    }

    fn read_unit(unit_reader: &mut UnitReader<'_>) -> Result<Self, UnitFormatError> {
        Ok((
            UnitCodec::read_unit(unit_reader)?,
            UnitCodec::read_unit(unit_reader)?,
        ))
    }
}

impl<T: UnitCodec> UnitCodec for Option<T> {
    fn write_unit(&self, unit_writer: &mut UnitWriter) {
        match self {
            None => unit_writer.write_tag(0),
            Some(inner_value) => {
                unit_writer.write_tag(1);
                inner_value.write_unit(unit_writer);
            }
        }
    }

    fn read_unit(unit_reader: &mut UnitReader<'_>) -> Result<Self, UnitFormatError> {
        match unit_reader.read_tag()? {
            0 => Ok(None),
            1 => Ok(Some(T::read_unit(unit_reader)?)),
            other_tag => Err(UnitFormatError::create_error(format!(
                "bad option tag {other_tag}"
            ))),
        }
    }
}

impl<T: UnitCodec> UnitCodec for Vec<T> {
    fn write_unit(&self, unit_writer: &mut UnitWriter) {
        unit_writer.write_length(self.len());
        for list_item in self {
            list_item.write_unit(unit_writer);
        }
    }

    fn read_unit(unit_reader: &mut UnitReader<'_>) -> Result<Self, UnitFormatError> {
        let item_count = unit_reader.read_length()?;
        let mut list_items = Vec::with_capacity(item_count);
        for _ in 0..item_count {
            list_items.push(T::read_unit(unit_reader)?);
        }
        Ok(list_items)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compile_source(source_code: &str) -> CompiledScript {
        let parse_result = nphp_syntax::parse_source(source_code.as_bytes());
        crate::compile_script(
            &parse_result.source_file,
            source_code.as_bytes(),
            "/a/test.php",
        )
        .expect("compiles")
    }

    #[test]
    fn test_unit_round_trip() {
        let compiled_script = compile_source(
            "<?php function f(int $a = 1): ?string { try { return \"x\" . $a; } finally {} }\n\
             class A extends B implements I { use T; const int X = 2; public readonly array $p; }\n\
             $g = fn($x) => yield $x; echo 1.5, f(...) |> 'g';",
        );
        let unit_setting = UnitSetting::create_current("8.5");
        let unit_bytes = save_compiled_script(&compiled_script, &unit_setting);
        assert_eq!(
            load_compiled_script(&unit_bytes, &unit_setting),
            Ok(compiled_script)
        );
    }

    #[test]
    fn test_unit_refuses_other_setting() {
        let compiled_script = compile_source("<?php echo 1;");
        let unit_bytes =
            save_compiled_script(&compiled_script, &UnitSetting::create_current("8.5"));
        assert!(load_compiled_script(&unit_bytes, &UnitSetting::create_current("8.4")).is_err());
        assert!(load_compiled_script(b"garbage", &UnitSetting::create_current("8.5")).is_err());
        // A truncated or corrupt unit fails, never panics.
        for cut_length in 0..unit_bytes.len() {
            let _ = load_compiled_script(
                &unit_bytes[..cut_length],
                &UnitSetting::create_current("8.5"),
            );
        }
    }
}
