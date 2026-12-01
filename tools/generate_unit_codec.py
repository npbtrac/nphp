#!/usr/bin/env python3
"""Writes crates/nphp_compiler/src/unit_file/bytecode_codec.rs.

The file holds a `UnitCodec` implementation for every struct and enum in
crates/nphp_compiler/src/bytecode.rs, so a compiled unit can be saved to a
file and loaded back. Run this script after changing bytecode.rs:

    python3 -I tools/generate_unit_codec.py && cargo fmt --all

The generated code destructures every struct and matches every enum
variant in full, so a new field or variant that this script hasn't seen
is a compile error until the file is generated again.
"""

import os
import re
import sys

ROOT_DIR = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BYTECODE_PATH = os.path.join(ROOT_DIR, "crates", "nphp_compiler", "src", "bytecode.rs")
OUTPUT_PATH = os.path.join(
    ROOT_DIR, "crates", "nphp_compiler", "src", "unit_file", "bytecode_codec.rs"
)

ORDINAL_WORDS = ["first", "second", "third", "fourth", "fifth", "sixth"]


def read_item_bodies(source_text):
    """(kind, name, body) for each `pub struct` and `pub enum` with braces."""
    item_items = []
    for item_match in re.finditer(r"^pub (struct|enum) (\w+) \{\n(.*?)^\}", source_text, re.M | re.S):
        item_items.append((item_match.group(1), item_match.group(2), item_match.group(3)))
    return item_items


def strip_comment_lines(body_text):
    kept_items = []
    for body_line in body_text.split("\n"):
        stripped_line = body_line.strip()
        if stripped_line.startswith("//") or stripped_line.startswith("#[") or not stripped_line:
            continue
        kept_items.append(body_line)
    return kept_items


def read_struct_fields(body_text):
    field_items = []
    for body_line in strip_comment_lines(body_text):
        field_match = re.match(r"\s*pub (\w+): (.+?),?\s*$", body_line)
        if field_match:
            field_items.append(field_match.group(1))
    return field_items


def read_enum_variants(body_text):
    """(name, shape, fields): shape is 'unit', 'tuple' or 'named'."""
    variant_items = []
    line_items = strip_comment_lines(body_text)
    line_index = 0
    while line_index < len(line_items):
        body_line = line_items[line_index].strip()
        unit_match = re.match(r"^(\w+),$", body_line)
        tuple_match = re.match(r"^(\w+)\((.+)\),$", body_line)
        named_match = re.match(r"^(\w+) \{$", body_line)
        if unit_match:
            variant_items.append((unit_match.group(1), "unit", []))
        elif tuple_match:
            field_count = len(split_type_list(tuple_match.group(2)))
            variant_items.append((tuple_match.group(1), "tuple", list(range(field_count))))
        elif named_match:
            field_items = []
            line_index += 1
            while line_items[line_index].strip() != "},":
                field_match = re.match(r"\s*(\w+): (.+?),?\s*$", line_items[line_index])
                if field_match:
                    field_items.append(field_match.group(1))
                line_index += 1
            variant_items.append((named_match.group(1), "named", field_items))
        else:
            sys.exit(f"generate_unit_codec: can't read enum line: {body_line!r}")
        line_index += 1
    return variant_items


def split_type_list(type_text):
    """Splits `A, Vec<B, C>, D` at its top-level commas."""
    part_items = []
    depth = 0
    current_text = ""
    for type_char in type_text:
        if type_char in "<([":
            depth += 1
        elif type_char in ">)]":
            depth -= 1
        if type_char == "," and depth == 0:
            part_items.append(current_text.strip())
            current_text = ""
        else:
            current_text += type_char
    if current_text.strip():
        part_items.append(current_text.strip())
    return part_items


def write_struct_codec(struct_name, field_items):
    destructure_text = ", ".join(field_items)
    write_lines = "".join(f"        {field_name}.write_unit(unit_writer);\n" for field_name in field_items)
    read_lines = "".join(
        f"            {field_name}: UnitCodec::read_unit(unit_reader)?,\n" for field_name in field_items
    )
    return (
        f"impl UnitCodec for {struct_name} {{\n"
        f"    fn write_unit(&self, unit_writer: &mut UnitWriter) {{\n"
        f"        let Self {{ {destructure_text} }} = self;\n"
        f"{write_lines}"
        f"    }}\n\n"
        f"    fn read_unit(unit_reader: &mut UnitReader<'_>) -> Result<Self, UnitFormatError> {{\n"
        f"        Ok(Self {{\n"
        f"{read_lines}"
        f"        }})\n"
        f"    }}\n"
        f"}}\n"
    )


def name_tuple_item(item_index):
    return f"{ORDINAL_WORDS[item_index]}_item"


def write_enum_codec(enum_name, variant_items):
    write_arms = ""
    read_arms = ""
    for variant_tag, (variant_name, variant_shape, field_items) in enumerate(variant_items):
        if variant_shape == "unit":
            write_arms += (
                f"            Self::{variant_name} => unit_writer.write_tag({variant_tag}),\n"
            )
            read_arms += f"            {variant_tag} => Self::{variant_name},\n"
        elif variant_shape == "tuple":
            item_names = [name_tuple_item(item_index) for item_index in field_items]
            write_arms += (
                f"            Self::{variant_name}({', '.join(item_names)}) => {{\n"
                f"                unit_writer.write_tag({variant_tag});\n"
                + "".join(f"                {item_name}.write_unit(unit_writer);\n" for item_name in item_names)
                + "            }\n"
            )
            read_arms += (
                f"            {variant_tag} => Self::{variant_name}("
                + ", ".join("UnitCodec::read_unit(unit_reader)?" for _ in item_names)
                + "),\n"
            )
        else:
            write_arms += (
                f"            Self::{variant_name} {{ {', '.join(field_items)} }} => {{\n"
                f"                unit_writer.write_tag({variant_tag});\n"
                + "".join(f"                {field_name}.write_unit(unit_writer);\n" for field_name in field_items)
                + "            }\n"
            )
            read_arms += (
                f"            {variant_tag} => Self::{variant_name} {{\n"
                + "".join(
                    f"                {field_name}: UnitCodec::read_unit(unit_reader)?,\n"
                    for field_name in field_items
                )
                + "            },\n"
            )
    return (
        f"impl UnitCodec for {enum_name} {{\n"
        f"    fn write_unit(&self, unit_writer: &mut UnitWriter) {{\n"
        f"        match self {{\n"
        f"{write_arms}"
        f"        }}\n"
        f"    }}\n\n"
        f"    fn read_unit(unit_reader: &mut UnitReader<'_>) -> Result<Self, UnitFormatError> {{\n"
        f"        Ok(match unit_reader.read_tag()? {{\n"
        f"{read_arms}"
        f"            other_tag => return Err(UnitFormatError::create_error(format!(\"bad {enum_name} tag {{other_tag}}\"))),\n"
        f"        }})\n"
        f"    }}\n"
        f"}}\n"
    )


def main():
    source_text = open(BYTECODE_PATH).read()
    output_parts = [
        "//! Saving and loading of every bytecode type (see `unit_file`).\n",
        "//!\n",
        "//! Generated by `tools/generate_unit_codec.py` from `bytecode.rs`: run the\n",
        "//! script (then `cargo fmt --all`) after changing the bytecode, rather than\n",
        "//! editing this file.\n\n",
        "use super::{UnitCodec, UnitFormatError, UnitReader, UnitWriter};\n",
        "use crate::bytecode::*;\n",
    ]
    for item_kind, item_name, body_text in read_item_bodies(source_text):
        output_parts.append("\n")
        if item_kind == "struct":
            output_parts.append(write_struct_codec(item_name, read_struct_fields(body_text)))
        else:
            output_parts.append(write_enum_codec(item_name, read_enum_variants(body_text)))
    os.makedirs(os.path.dirname(OUTPUT_PATH), exist_ok=True)
    with open(OUTPUT_PATH, "w") as output_file:
        output_file.write("".join(output_parts))


if __name__ == "__main__":
    main()
