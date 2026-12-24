#!/usr/bin/env python3
"""Writes php_name_catalogue.txt: every function, class, constant and
setting of PHP 8.5.13's core and of every extension php-src bundles, with
the extension it belongs to, which `nphp check` looks names up in
(dev-docs/09-site-check.md).

    python3 -I crates/nphp/write_php_names.py [php-src folder]

The names come from php-src at the tag of PHP 8.5.13: functions, classes
and constants from its stub files, settings from the tables of its C
files. With no folder, the tag's archive is fetched from GitHub and must
have the pinned checksum. Nothing of php-src is run.
"""

import hashlib
import io
import pathlib
import re
import sys
import tarfile
import urllib.request

PHP_TAG_NAME = "php-8.5.13"
ARCHIVE_URL = f"https://codeload.github.com/php/php-src/tar.gz/refs/tags/{PHP_TAG_NAME}"
# Of the archive's stub and C files: a SHA-256 of each file's SHA-256 and
# path, in byte order (GitHub may pack the same files in other bytes).
SOURCE_CHECKSUM = "cd3f61875bce9d9bcf819807007957f115d09674ae507ec83c98b8fbbf1b7c0f"

CATALOGUE_PATH = pathlib.Path(__file__).resolve().parent / "src" / "php_name_catalogue.txt"

# Extensions made for php-src's own tests, or to copy from.
LEFT_OUT_FOLDERS = ("ext/zend_test", "ext/dl_test", "ext/skeleton")
# Where the names of PHP's core and of the programs that run it are, with
# the extension PHP's reflection gives them. phpdbg is a debugger, embed a
# library: a site runs in neither.
OTHER_FOLDER_MAP = {
    "Zend": "Core",
    "main": "Core",
    "main/streams": "standard",
    "sapi/cli": "cli",
    "sapi/apache2handler": "apache2handler",
    "sapi/cgi": "cgi-fcgi",
    "sapi/fpm": "fpm",
    "sapi/litespeed": "litespeed",
}
# Constants no stub file has: C code makes them while PHP starts.
EXTRA_CONSTANT_MAP = {
    "Core": ["PHP_CLI_PROCESS_TITLE", "STDERR", "STDIN", "STDOUT"],
    "standard": ["IMAGETYPE_SVG"],
}
# A name for C code alone: PHP adds its methods to PDO.
LEFT_OUT_CLASSES = ("PDO_SQLite_Ext",)
KIND_NAMES = ("functions", "classes", "constants", "settings")

FUNCTION_PATTERN = re.compile(r"^\s*function\s+&?(\w+)\s*\(")
CLASS_PATTERN = re.compile(
    r"^\s*(?:(?:abstract|final|readonly)\s+)*(?:class|interface|trait|enum)\s+(\w+)"
)
CONSTANT_PATTERN = re.compile(r"^\s*const\s+(?:[\w|?]+\s+)?(\w+)\s*=")
NAMESPACE_PATTERN = re.compile(r"^\s*namespace\b\s*([\w\\]*)\s*([;{]|$)")
ALIAS_PATTERN = re.compile(r"@alias\s+([\w\\]+)\s*\*/\s*(?:(?:abstract|final|readonly)\s+)*class\s")
MODULE_PATTERN = re.compile(
    r"STANDARD_MODULE_HEADER(?:_EX\s*,\s*NULL\s*,\s*\w+)?\s*,\s*\"([^\"]+)\""
)
# The algorithms of mhash, each of them a constant.
HASH_TABLE_PATTERN = re.compile(r"mhash_to_hash\[\w+\] = \{(.*?)\};", re.DOTALL)
SETTING_PATTERN = re.compile(
    r"\b(?:STD_)?(?:PHP|ZEND)_INI_(?:ENTRY|BOOLEAN)\w*\s*\(\s*\"([^\"]+)\""
)


def fail_writing(message_text):
    sys.exit(f"write_php_names.py: {message_text}")


def is_source_path(source_path):
    """Whether names are read from this file of php-src."""
    return (
        source_path.endswith((".stub.php", ".c", ".cpp", ".re"))
        and source_path.startswith(("ext/", *(f"{name}/" for name in OTHER_FOLDER_MAP)))
        and "/tests/" not in source_path
        and not source_path.startswith(tuple(f"{name}/" for name in LEFT_OUT_FOLDERS))
    )


def read_source_folder(source_folder):
    """The files names are read from, by their path in php-src."""
    return {
        file_path.relative_to(source_folder).as_posix(): file_path.read_bytes()
        for file_path in source_folder.rglob("*")
        if is_source_path(file_path.relative_to(source_folder).as_posix())
        and file_path.is_file()
    }


def fetch_source_files():
    """The same files, from the tag's archive."""
    with urllib.request.urlopen(ARCHIVE_URL) as archive_response:
        archive_bytes = archive_response.read()
    file_map = {}
    with tarfile.open(fileobj=io.BytesIO(archive_bytes), mode="r:gz") as source_archive:
        for archive_item in source_archive:
            source_path = archive_item.name.partition("/")[2]
            if archive_item.isfile() and is_source_path(source_path):
                file_map[source_path] = source_archive.extractfile(archive_item).read()
    return file_map


def count_checksum(file_map):
    total_hash = hashlib.sha256()
    for source_path in sorted(file_map):
        file_hash = hashlib.sha256(file_map[source_path]).hexdigest()
        total_hash.update(f"{file_hash}  {source_path}\n".encode())
    return total_hash.hexdigest()


def find_source_owner(source_path, extension_name_map):
    """The extension a file's names belong to."""
    folder_names = source_path.split("/")
    folder_path = "/".join(folder_names[:2])
    return (
        OTHER_FOLDER_MAP.get(folder_path)
        or OTHER_FOLDER_MAP.get(folder_names[0])
        or extension_name_map.get(folder_path, folder_names[1])
    )


def find_extension_names(file_map):
    """What PHP calls the extension of each folder of ext/ (`ext/spl`:
    `SPL`)."""
    extension_name_map = {}
    for source_path, source_bytes in sorted(file_map.items()):
        module_match = MODULE_PATTERN.search(source_bytes.decode("latin-1"))
        if source_path.startswith("ext/") and module_match:
            folder_path = "/".join(source_path.split("/")[:2])
            extension_name_map[folder_path] = module_match[1]
    # One is an extension of the engine, the other is found as `mhash`, a
    # second extension in the same folder.
    extension_name_map["ext/opcache"] = "Zend OPcache"
    extension_name_map["ext/hash"] = "hash"
    return extension_name_map


def read_stub_names(stub_text):
    """(kind, name) of each declaration of a stub file, comments and the
    members of classes left out."""
    for alias_name in ALIAS_PATTERN.findall(stub_text):
        yield "classes", alias_name
    stub_text = re.sub(r"/\*.*?\*/", "", stub_text, flags=re.DOTALL)
    namespace_prefix = ""
    brace_depth = 0
    # The depth declarations are at: 1 inside `namespace X {`.
    outer_depth = 0
    for stub_line in stub_text.splitlines():
        stub_line = re.sub(r"//.*|^\s*#.*", "", stub_line)
        if brace_depth == outer_depth or (outer_depth == 1 and brace_depth == 0):
            namespace_match = NAMESPACE_PATTERN.match(stub_line)
            if namespace_match:
                namespace_prefix = f"{namespace_match[1]}\\" if namespace_match[1] else ""
                outer_depth = 0 if namespace_match[2] == ";" else 1
            else:
                for kind_name, name_pattern in (
                    ("functions", FUNCTION_PATTERN),
                    ("classes", CLASS_PATTERN),
                    ("constants", CONSTANT_PATTERN),
                ):
                    name_match = name_pattern.match(stub_line)
                    if name_match:
                        yield kind_name, namespace_prefix + name_match[1]
        brace_depth += stub_line.count("{") - stub_line.count("}")


def collect_php_names(file_map):
    """{(extension, kind): names}."""
    extension_name_map = find_extension_names(file_map)
    name_map = {}
    for source_path, source_bytes in file_map.items():
        source_text = source_bytes.decode("latin-1")
        source_owner = find_source_owner(source_path, extension_name_map)
        if source_path.endswith(".stub.php"):
            for kind_name, php_name in read_stub_names(source_text):
                if php_name in LEFT_OUT_CLASSES:
                    continue
                name_map.setdefault((source_owner, kind_name), set()).add(php_name)
        else:
            for setting_name in SETTING_PATTERN.findall(source_text):
                name_map.setdefault((source_owner, "settings"), set()).add(setting_name)
            hash_table = HASH_TABLE_PATTERN.search(source_text)
            for hash_name in re.findall(r'\{"(\w+)"', hash_table[1]) if hash_table else ():
                name_map.setdefault((source_owner, "constants"), set()).add(f"MHASH_{hash_name}")
    for source_owner, constant_names in EXTRA_CONSTANT_MAP.items():
        name_map.setdefault((source_owner, "constants"), set()).update(constant_names)
    return name_map


def write_catalogue(name_map):
    line_items = [
        "# The names of PHP 8.5.13, written by crates/nphp/write_php_names.py from",
        f"# php-src at the tag {PHP_TAG_NAME}: not changed by hand.",
    ]
    # A name two of them have (`getallheaders`) stays with the first: the
    # core, the extensions, then the programs that run PHP.
    core_names = ("Core", "standard")
    program_names = [name for path, name in OTHER_FOLDER_MAP.items() if "sapi/" in path]
    owner_names = sorted(
        {source_owner for source_owner, _ in name_map},
        key=lambda owner_name: (
            owner_name not in core_names,
            owner_name in program_names,
            owner_name.lower(),
        ),
    )
    seen_names = {kind_name: set() for kind_name in KIND_NAMES}
    for owner_name in owner_names:
        for kind_name in KIND_NAMES:
            new_names = sorted(
                php_name
                for php_name in name_map.get((owner_name, kind_name), ())
                if php_name not in seen_names[kind_name]
            )
            if new_names:
                seen_names[kind_name].update(new_names)
                line_items.append(f"[{owner_name}: {kind_name}]")
                line_items.extend(new_names)
    CATALOGUE_PATH.write_text("\n".join(line_items) + "\n", encoding="ascii")
    for kind_name in KIND_NAMES:
        print(f"{len(seen_names[kind_name])} {kind_name}")


def run_writer():
    if len(sys.argv) > 1:
        file_map = read_source_folder(pathlib.Path(sys.argv[1]))
    else:
        file_map = fetch_source_files()
    source_checksum = count_checksum(file_map)
    if source_checksum != SOURCE_CHECKSUM:
        fail_writing(f"the files' checksum is {source_checksum}, not {SOURCE_CHECKSUM}")
    write_catalogue(collect_php_names(file_map))


if __name__ == "__main__":
    run_writer()
