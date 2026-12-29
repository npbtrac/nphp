#!/usr/bin/env python3
"""Writes src/entity_tables.rs: the names PHP 8.5.13 has for characters in a
page (`&eacute;`), of HTML 4.01 and of HTML 5, and the characters of its
character sets of one byte.

    python3 crates/nphp/write_entity_tables.py [php]

All of it is asked of PHP itself: `get_html_translation_table` gives the name
it writes for each character. Several names can stand for one character, so
each name of the HTML 5 standard (as Python has them) is given to PHP to read
too.
"""

import html.entities
import json
import pathlib
import subprocess
import sys

SOURCE_PATH = pathlib.Path(__file__).resolve().parent / "src" / "entity_tables.rs"
CHARSET_NAMES = [
    "cp866", "cp1251", "cp1252", "KOI8-R", "ISO-8859-5", "ISO-8859-15", "MacRoman",
]
ASKING_SCRIPT = r"""
$asked = json_decode(stream_get_contents(STDIN), true);
$given = [];
foreach (['4' => ENT_HTML401, '5' => ENT_HTML5] as $version => $document) {
    $flags = ENT_QUOTES | $document;
    foreach (get_html_translation_table(HTML_ENTITIES, $flags, 'UTF-8') as $text => $name) {
        $given["written$version"][] = [bin2hex((string) $text), $name];
    }
    foreach ($asked['names'] as $name) {
        $text = html_entity_decode("&$name;", $flags, 'UTF-8');
        if ($text !== "&$name;") { $given["read$version"][] = [$name, bin2hex($text)]; }
    }
}
foreach ($asked['charsets'] as $charset) {
    $codes = array_fill(0, 256, 0);
    for ($code = 0; $code < 0x10000; $code++) {
        // As a number, a character is read into the set when the set has it
        // (in XHTML the control characters from 0x80 on too).
        $text = html_entity_decode("&#$code;", ENT_QUOTES | ENT_XHTML, $charset);
        if (strlen($text) === 1) { $codes[ord($text)] = $code; }
    }
    $given['charsets'][$charset] = $codes;
}
echo json_encode($given);
"""


def find_codes(hex_text):
    return [ord(character) for character in bytes.fromhex(hex_text).decode("utf-8")]


def ask_php(php_command):
    asked_facts = {
        "names": sorted({name.rstrip(";") for name in html.entities.html5}),
        "charsets": CHARSET_NAMES,
    }
    given_text = subprocess.run(
        [php_command, "-n", "-d", "memory_limit=1G", "-r", ASKING_SCRIPT],
        input=json.dumps(asked_facts), capture_output=True, text=True, check=True,
    ).stdout
    return json.loads(given_text)


def write_lines(texts):
    """The texts with commas between, on lines of 100 characters."""
    lines, line = [], "   "
    for text in texts:
        if len(line) + len(text) + 2 > 100:
            lines.append(line)
            line = "   "
        line += f" {text},"
    return "\n".join([*lines, line])


def write_version(version, title, read, written):
    """The names of one version, by name and by character."""
    read = sorted(read)
    places, joined_names = {}, ""
    items = []
    for name, hex_text in read:
        first_code, *second_codes = find_codes(hex_text)
        places[name] = len(items)
        items.append(
            f"({len(joined_names)}, {len(name)}, {first_code:#x}, {(second_codes or [0])[0]:#x})"
        )
        joined_names += name
    # `'` in HTML 4.01 is written as a number, which is no name.
    codes = [
        (find_codes(hex_text), places[name.strip("&;")])
        for hex_text, name in written
        if not name.startswith("&#")
    ]
    codes.sort(key=lambda item: item[0][0])
    code_items = [
        f"({codes[0]:#x}, {(codes[1:] or [0])[0]:#x}, {place})" for codes, place in codes
    ]
    names = "\\\n     ".join(
        joined_names[start : start + 90] for start in range(0, len(joined_names), 90)
    )
    return f"""
/// The names of {title}, one after the other.
pub(crate) static NAMES_OF_{version}: &str = "\\
     {names}";

/// Each name of {title}, in the order of their bytes.
#[rustfmt::skip]
pub(crate) static READ_NAMES_OF_{version}: [EntityName; {len(items)}] = [
{write_lines(items)}
];

/// The name PHP writes for a character of {title}, by character.
#[rustfmt::skip]
pub(crate) static WRITTEN_NAMES_OF_{version}: [WrittenName; {len(code_items)}] = [
{write_lines(code_items)}
];
"""


def write_charset(charset, codes):
    # The control characters stand for themselves; PHP reads none as a number.
    codes = [code or (place if place < 0x80 else 0) for place, code in enumerate(codes)]
    if codes[:0x80] != list(range(0x80)):
        raise SystemExit(f"{charset} has other characters below 0x80")
    constant_name = charset.upper().replace("-", "_") + "_CODES"
    return f"""
/// The characters from 0x80 on of {charset}; 0 where it has none.
#[rustfmt::skip]
pub(crate) static {constant_name}: [u16; 128] = [
{write_lines(f"{code:#x}" for code in codes[0x80:])}
];
"""


def write_tables(given):
    return "".join([
        """//! The names PHP has for the characters of a page, and the characters of its
//! character sets of one byte (epic 20, story 5), for `page_texts.rs`.
//! `write_entity_tables.py` writes this file from what PHP gives: change
//! nothing here.

/// Where a name is among the names and how long it is, then the one or two
/// characters it stands for (0 for no second one).
pub(crate) type EntityName = (u16, u8, u32, u16);

/// A character, the one after it (0 for none), and which name PHP writes for
/// them.
pub(crate) type WrittenName = (u32, u16, u16);
""",
        write_version("HTML4", "HTML 4.01", given["read4"], given["written4"]),
        write_version("HTML5", "HTML 5", given["read5"], given["written5"]),
        *(write_charset(charset, codes) for charset, codes in given["charsets"].items()),
    ])


if __name__ == "__main__":
    SOURCE_PATH.write_text(write_tables(ask_php(sys.argv[1] if len(sys.argv) > 1 else "php")))
    print(f"{SOURCE_PATH.name} is written")
