//! PHP's `standard` extension: strings, arrays, math, files, variables.
//!
//! The declarations are in `standard.stub.php`, generated from PHP 8.5's
//! reflection (see `tools/generate_extension_stub.php`). Each function
//! listed in [`STANDARD_EXTENSION`] has a Rust handler; the others aren't
//! declared yet. A few functions PHP puts in this extension (`var_dump`,
//! `count`, `ini_get`, `call_user_func`, ...) are run by the engine itself.

use nphp_ext_api::{ExtensionModule, NativeContext, NativeHandler, NativeResult};

// What SPL's `SplFileObject` shares with the stream functions (php-src's
// SPL calls the same functions of `ext/standard`).
pub use binary_function::{read_csv_escape, read_single_character, scan_formatted};
pub use file_function::{build_stat_array, run_sys_get_temp_dir};
pub use stream_function::{
    apply_stream_lock, read_csv_fields, run_fclose, run_feof, run_fgetc, run_fgets, run_fpassthru,
    run_fread, run_fseek, run_ftell, run_fwrite, run_rewind, write_csv_fields,
};

mod array_function;
mod assert_function;
mod avif_info;
mod binary_function;
mod dns_function;
mod dns_record;
mod file_function;
mod filter_function;
mod format_function;
pub mod ftp_wrapper;
mod getopt_function;
mod header_function;
mod html_function;
mod html_table;
pub mod http_wrapper;
mod image_function;
pub mod image_size;
mod info_function;
mod ini_function;
mod iptc_function;
mod mail_function;
mod math_function;
mod misc_function;
mod password_function;
mod process_function;
mod random_source;
mod request_body_function;
mod socket_function;
mod sort_algorithm;
mod stream_function;
mod string_function;
mod type_function;
mod url_function;
mod var_function;

/// `strip_tags()` as other extensions use it (the filter extension).
pub use html_function::strip_tag_bytes;
pub use misc_function::prepare_ctype_locale;
pub use url_function::{decode_base64_bytes, encode_base64_bytes};
/// The serializer state the session extension's serializers share across
/// the variables they write and read.
pub use var_function::{SharedValueSerializer, SharedValueUnserializer};

/// The constants a stub can't spell: `NAN` is C's `NAN`, the positive
/// quiet NaN. Every NaN that arithmetic makes on x86 (`INF - INF`) is the
/// negative one, which ICU's `NumberFormatter` prints as `-NaN`.
fn add_standard_constants(constant_items: &mut Vec<(String, nphp_ext_api::PhpValue)>) {
    constant_items.push(("NAN".to_string(), nphp_ext_api::PhpValue::Float(f64::NAN)));
}

/// The `standard` extension.
pub static STANDARD_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "standard",
    extension_version: "8.5.13",
    stub_source: include_str!("standard.stub.php"),
    function_items: STANDARD_FUNCTION_ITEMS,
    method_items: &[
        ("Directory", "read", stream_function::run_directory_read),
        ("Directory", "rewind", stream_function::run_directory_rewind),
        ("Directory", "close", stream_function::run_directory_close),
        (
            "php_user_filter",
            "filter",
            filter_function::run_user_filter_filter,
        ),
        (
            "php_user_filter",
            "onCreate",
            filter_function::run_user_filter_on_create,
        ),
        (
            "php_user_filter",
            "onClose",
            filter_function::run_user_filter_on_close,
        ),
    ],
    class_items: &[],
    constant_items: Some(add_standard_constants),
    ini_items: ini_function::STANDARD_INI_ITEMS,
    stream_wrapper_items: STANDARD_WRAPPER_ITEMS,
    stream_filter_items: &[],
    socket_transport_items: &[],
};

/// The wrappers php-src's standard extension registers past the core's:
/// `http://` and `ftp://`.
const STANDARD_WRAPPER_ITEMS: &[nphp_ext_api::php_stream::NativeWrapperEntry] = &[
    http_wrapper::HTTP_WRAPPER_ENTRY,
    ftp_wrapper::FTP_WRAPPER_ENTRY,
];

const STANDARD_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    (
        "http_get_last_response_headers",
        http_wrapper::run_http_get_last_response_headers,
    ),
    (
        "http_clear_last_response_headers",
        http_wrapper::run_http_clear_last_response_headers,
    ),
    // Types.
    ("is_array", type_function::run_is_array),
    ("is_string", type_function::run_is_string),
    ("is_int", type_function::run_is_int),
    ("is_integer", type_function::run_is_int),
    ("is_long", type_function::run_is_int),
    ("is_float", type_function::run_is_float),
    ("is_double", type_function::run_is_float),
    ("is_bool", type_function::run_is_bool),
    ("is_null", type_function::run_is_null),
    ("is_object", type_function::run_is_object),
    ("is_scalar", type_function::run_is_scalar),
    ("is_resource", stream_function::run_is_resource),
    ("is_numeric", type_function::run_is_numeric),
    ("is_iterable", type_function::run_is_iterable),
    ("is_countable", type_function::run_is_countable),
    ("intval", type_function::run_intval),
    ("floatval", type_function::run_floatval),
    ("doubleval", type_function::run_floatval),
    ("boolval", type_function::run_boolval),
    ("strval", type_function::run_strval),
    ("settype", type_function::run_settype),
    // Strings.
    ("strtoupper", string_function::run_strtoupper),
    ("strtolower", string_function::run_strtolower),
    ("str_repeat", string_function::run_str_repeat),
    ("str_contains", string_function::run_str_contains),
    ("str_starts_with", string_function::run_str_starts_with),
    ("str_ends_with", string_function::run_str_ends_with),
    ("substr", string_function::run_substr),
    ("trim", string_function::run_trim),
    ("ltrim", string_function::run_ltrim),
    ("rtrim", string_function::run_rtrim),
    ("chop", string_function::run_rtrim),
    ("implode", string_function::run_implode),
    ("join", string_function::run_implode),
    ("explode", string_function::run_explode),
    ("strpos", string_function::run_strpos),
    ("stripos", string_function::run_stripos),
    ("strrpos", string_function::run_strrpos),
    ("strripos", string_function::run_strripos),
    ("ord", string_function::run_ord),
    ("chr", string_function::run_chr),
    ("str_pad", string_function::run_str_pad),
    ("ucfirst", string_function::run_ucfirst),
    ("lcfirst", string_function::run_lcfirst),
    ("ucwords", string_function::run_ucwords),
    ("strrev", string_function::run_strrev),
    ("str_split", string_function::run_str_split),
    ("chunk_split", string_function::run_chunk_split),
    ("wordwrap", string_function::run_wordwrap),
    ("nl2br", string_function::run_nl2br),
    ("strtr", string_function::run_strtr),
    ("substr_count", string_function::run_substr_count),
    ("substr_replace", string_function::run_substr_replace),
    ("substr_compare", string_function::run_substr_compare),
    ("strspn", string_function::run_strspn),
    ("strcspn", string_function::run_strcspn),
    ("strstr", string_function::run_strstr),
    ("strchr", string_function::run_strstr),
    ("stristr", string_function::run_stristr),
    ("strrchr", string_function::run_strrchr),
    ("strpbrk", string_function::run_strpbrk),
    ("strtok", string_function::run_strtok),
    ("str_replace", string_function::run_str_replace),
    ("str_ireplace", string_function::run_str_ireplace),
    ("addslashes", string_function::run_addslashes),
    ("stripslashes", string_function::run_stripslashes),
    ("addcslashes", string_function::run_addcslashes),
    ("stripcslashes", string_function::run_stripcslashes),
    ("bin2hex", string_function::run_bin2hex),
    ("hex2bin", string_function::run_hex2bin),
    ("str_word_count", string_function::run_str_word_count),
    ("similar_text", string_function::run_similar_text),
    ("levenshtein", string_function::run_levenshtein),
    ("soundex", string_function::run_soundex),
    ("count_chars", string_function::run_count_chars),
    ("strnatcmp", string_function::run_strnatcmp),
    ("strnatcasecmp", string_function::run_strnatcasecmp),
    ("strcoll", string_function::run_strcoll),
    ("quotemeta", string_function::run_quotemeta),
    ("str_shuffle", string_function::run_str_shuffle),
    ("utf8_encode", string_function::run_utf8_encode),
    ("utf8_decode", string_function::run_utf8_decode),
    // Formatting.
    ("sprintf", format_function::run_sprintf),
    ("printf", format_function::run_printf),
    ("vsprintf", format_function::run_vsprintf),
    ("vprintf", format_function::run_vprintf),
    ("number_format", format_function::run_number_format),
    // Math.
    ("round", math_function::run_round),
    ("floor", math_function::run_floor),
    ("ceil", math_function::run_ceil),
    ("abs", math_function::run_abs),
    ("max", math_function::run_max),
    ("min", math_function::run_min),
    ("pow", math_function::run_pow),
    ("intdiv", math_function::run_intdiv),
    ("fmod", math_function::run_fmod),
    ("fdiv", math_function::run_fdiv),
    ("sqrt", math_function::run_sqrt),
    ("exp", math_function::run_exp),
    ("expm1", math_function::run_expm1),
    ("log", math_function::run_log),
    ("log10", math_function::run_log10),
    ("log2", math_function::run_log2),
    ("log1p", math_function::run_log1p),
    ("sin", math_function::run_sin),
    ("cos", math_function::run_cos),
    ("tan", math_function::run_tan),
    ("asin", math_function::run_asin),
    ("acos", math_function::run_acos),
    ("atan", math_function::run_atan),
    ("atan2", math_function::run_atan2),
    ("sinh", math_function::run_sinh),
    ("cosh", math_function::run_cosh),
    ("tanh", math_function::run_tanh),
    ("asinh", math_function::run_asinh),
    ("acosh", math_function::run_acosh),
    ("atanh", math_function::run_atanh),
    ("hypot", math_function::run_hypot),
    ("pi", math_function::run_pi),
    ("deg2rad", math_function::run_deg2rad),
    ("rad2deg", math_function::run_rad2deg),
    ("is_nan", math_function::run_is_nan),
    ("is_finite", math_function::run_is_finite),
    ("is_infinite", math_function::run_is_infinite),
    ("bindec", math_function::run_bindec),
    ("hexdec", math_function::run_hexdec),
    ("octdec", math_function::run_octdec),
    ("decbin", math_function::run_decbin),
    ("dechex", math_function::run_dechex),
    ("decoct", math_function::run_decoct),
    ("base_convert", math_function::run_base_convert),
    // Arrays.
    ("sort", array_function::run_sort),
    ("rsort", array_function::run_rsort),
    ("asort", array_function::run_asort),
    ("arsort", array_function::run_arsort),
    ("ksort", array_function::run_ksort),
    ("krsort", array_function::run_krsort),
    ("usort", array_function::run_usort),
    ("uasort", array_function::run_uasort),
    ("uksort", array_function::run_uksort),
    ("natsort", array_function::run_natsort),
    ("natcasesort", array_function::run_natcasesort),
    ("in_array", array_function::run_in_array),
    ("array_search", array_function::run_array_search),
    ("array_merge", array_function::run_array_merge),
    (
        "array_merge_recursive",
        array_function::run_array_merge_recursive,
    ),
    ("array_replace", array_function::run_array_replace),
    (
        "array_replace_recursive",
        array_function::run_array_replace_recursive,
    ),
    ("array_keys", array_function::run_array_keys),
    ("array_values", array_function::run_array_values),
    ("array_key_exists", array_function::run_array_key_exists),
    ("array_map", array_function::run_array_map),
    ("array_filter", array_function::run_array_filter),
    ("array_reduce", array_function::run_array_reduce),
    ("array_walk", array_function::run_array_walk),
    (
        "array_walk_recursive",
        array_function::run_array_walk_recursive,
    ),
    ("array_unique", array_function::run_array_unique),
    ("array_pop", array_function::run_array_pop),
    ("array_shift", array_function::run_array_shift),
    ("array_unshift", array_function::run_array_unshift),
    ("array_push", array_function::run_array_push),
    ("array_slice", array_function::run_array_slice),
    ("array_splice", array_function::run_array_splice),
    ("array_reverse", array_function::run_array_reverse),
    ("array_flip", array_function::run_array_flip),
    ("array_fill", array_function::run_array_fill),
    ("array_fill_keys", array_function::run_array_fill_keys),
    ("array_combine", array_function::run_array_combine),
    ("array_is_list", array_function::run_array_is_list),
    ("array_key_first", array_function::run_array_key_first),
    ("array_key_last", array_function::run_array_key_last),
    ("array_first", array_function::run_array_first),
    ("array_last", array_function::run_array_last),
    ("array_find", array_function::run_array_find),
    ("array_find_key", array_function::run_array_find_key),
    ("array_any", array_function::run_array_any),
    ("array_all", array_function::run_array_all),
    ("array_diff", array_function::run_array_diff),
    ("array_diff_key", array_function::run_array_diff_key),
    ("array_diff_assoc", array_function::run_array_diff_assoc),
    ("array_intersect", array_function::run_array_intersect),
    (
        "array_intersect_key",
        array_function::run_array_intersect_key,
    ),
    (
        "array_intersect_assoc",
        array_function::run_array_intersect_assoc,
    ),
    ("array_udiff", array_function::run_array_udiff),
    ("array_diff_ukey", array_function::run_array_diff_ukey),
    ("array_diff_uassoc", array_function::run_array_diff_uassoc),
    ("array_udiff_assoc", array_function::run_array_udiff_assoc),
    ("array_udiff_uassoc", array_function::run_array_udiff_uassoc),
    ("array_uintersect", array_function::run_array_uintersect),
    (
        "array_intersect_ukey",
        array_function::run_array_intersect_ukey,
    ),
    (
        "array_intersect_uassoc",
        array_function::run_array_intersect_uassoc,
    ),
    (
        "array_uintersect_assoc",
        array_function::run_array_uintersect_assoc,
    ),
    (
        "array_uintersect_uassoc",
        array_function::run_array_uintersect_uassoc,
    ),
    ("array_sum", array_function::run_array_sum),
    ("array_product", array_function::run_array_product),
    ("array_column", array_function::run_array_column),
    ("array_chunk", array_function::run_array_chunk),
    ("array_pad", array_function::run_array_pad),
    ("array_count_values", array_function::run_array_count_values),
    (
        "array_change_key_case",
        array_function::run_array_change_key_case,
    ),
    ("range", array_function::run_range),
    ("array_rand", array_function::run_array_rand),
    ("shuffle", array_function::run_shuffle),
    ("current", array_function::run_current),
    ("key", array_function::run_key),
    ("next", array_function::run_next),
    ("prev", array_function::run_prev),
    ("reset", array_function::run_reset),
    ("end", array_function::run_end),
    ("array_multisort", array_function::run_array_multisort),
    ("key_exists", array_function::run_array_key_exists),
    ("pos", array_function::run_current),
    // HTML.
    ("htmlspecialchars", html_function::run_htmlspecialchars),
    (
        "htmlspecialchars_decode",
        html_function::run_htmlspecialchars_decode,
    ),
    ("htmlentities", html_function::run_htmlentities),
    ("html_entity_decode", html_function::run_html_entity_decode),
    (
        "get_html_translation_table",
        html_function::run_get_html_translation_table,
    ),
    ("strip_tags", html_function::run_strip_tags),
    // URLs and encodings.
    ("urlencode", url_function::run_urlencode),
    ("rawurlencode", url_function::run_rawurlencode),
    ("urldecode", url_function::run_urldecode),
    ("rawurldecode", url_function::run_rawurldecode),
    ("base64_encode", url_function::run_base64_encode),
    ("base64_decode", url_function::run_base64_decode),
    ("parse_url", url_function::run_parse_url),
    ("http_build_query", url_function::run_http_build_query),
    ("parse_str", url_function::run_parse_str),
    ("md5", url_function::run_md5),
    ("sha1", url_function::run_sha1),
    ("md5_file", url_function::run_md5_file),
    ("sha1_file", url_function::run_sha1_file),
    ("crc32", url_function::run_crc32),
    ("str_rot13", url_function::run_str_rot13),
    (
        "quoted_printable_encode",
        url_function::run_quoted_printable_encode,
    ),
    (
        "quoted_printable_decode",
        url_function::run_quoted_printable_decode,
    ),
    // Files.
    ("file_exists", file_function::run_file_exists),
    ("is_file", file_function::run_is_file),
    ("is_dir", file_function::run_is_dir),
    ("is_link", file_function::run_is_link),
    ("is_readable", file_function::run_is_readable),
    ("is_writable", file_function::run_is_writable),
    ("is_executable", file_function::run_is_executable),
    ("filesize", file_function::run_filesize),
    ("filemtime", file_function::run_filemtime),
    ("fileatime", file_function::run_fileatime),
    ("filectime", file_function::run_filectime),
    ("fileinode", file_function::run_fileinode),
    ("fileperms", file_function::run_fileperms),
    ("fileowner", file_function::run_fileowner),
    ("filegroup", file_function::run_filegroup),
    ("filetype", file_function::run_filetype),
    ("stat", file_function::run_stat),
    ("lstat", file_function::run_lstat),
    ("file_get_contents", file_function::run_file_get_contents),
    ("file_put_contents", file_function::run_file_put_contents),
    ("file", file_function::run_file),
    ("readfile", file_function::run_readfile),
    ("fopen", stream_function::run_fopen),
    ("fclose", stream_function::run_fclose),
    ("feof", stream_function::run_feof),
    ("fgets", stream_function::run_fgets),
    ("fgetc", stream_function::run_fgetc),
    ("fread", stream_function::run_fread),
    ("fwrite", stream_function::run_fwrite),
    ("fputs", stream_function::run_fwrite),
    ("fflush", stream_function::run_fflush),
    ("rewind", stream_function::run_rewind),
    ("ftell", stream_function::run_ftell),
    ("fseek", stream_function::run_fseek),
    ("fpassthru", stream_function::run_fpassthru),
    ("ftruncate", stream_function::run_ftruncate),
    ("fstat", stream_function::run_fstat),
    ("fsync", stream_function::run_fsync),
    ("fdatasync", stream_function::run_fdatasync),
    ("flock", stream_function::run_flock),
    ("tmpfile", stream_function::run_tmpfile),
    ("fprintf", stream_function::run_fprintf),
    ("fgetcsv", stream_function::run_fgetcsv),
    ("fputcsv", stream_function::run_fputcsv),
    ("fscanf", stream_function::run_fscanf),
    ("vfprintf", stream_function::run_vfprintf),
    (
        "stream_get_contents",
        stream_function::run_stream_get_contents,
    ),
    (
        "stream_copy_to_stream",
        stream_function::run_stream_copy_to_stream,
    ),
    (
        "stream_get_meta_data",
        stream_function::run_stream_get_meta_data,
    ),
    (
        "socket_get_status",
        stream_function::run_stream_get_meta_data,
    ),
    ("stream_get_line", stream_function::run_stream_get_line),
    ("stream_select", stream_function::run_stream_select),
    // Sockets.
    ("fsockopen", socket_function::run_fsockopen),
    (
        "stream_socket_pair",
        socket_function::run_stream_socket_pair,
    ),
    ("get_headers", http_wrapper::run_get_headers),
    (
        "stream_socket_recvfrom",
        socket_function::run_stream_socket_recvfrom,
    ),
    (
        "stream_socket_sendto",
        socket_function::run_stream_socket_sendto,
    ),
    ("pfsockopen", socket_function::run_fsockopen),
    (
        "stream_socket_client",
        socket_function::run_stream_socket_client,
    ),
    (
        "stream_socket_server",
        socket_function::run_stream_socket_server,
    ),
    (
        "stream_socket_accept",
        socket_function::run_stream_socket_accept,
    ),
    (
        "stream_socket_get_name",
        socket_function::run_stream_socket_get_name,
    ),
    (
        "stream_socket_shutdown",
        socket_function::run_stream_socket_shutdown,
    ),
    (
        "stream_socket_enable_crypto",
        socket_function::run_stream_socket_enable_crypto,
    ),
    (
        "stream_get_transports",
        socket_function::run_stream_get_transports,
    ),
    (
        "stream_set_blocking",
        stream_function::run_stream_set_blocking,
    ),
    (
        "socket_set_blocking",
        stream_function::run_stream_set_blocking,
    ),
    (
        "stream_set_timeout",
        stream_function::run_stream_set_timeout,
    ),
    (
        "socket_set_timeout",
        stream_function::run_stream_set_timeout,
    ),
    (
        "stream_set_write_buffer",
        stream_function::run_stream_set_write_buffer,
    ),
    (
        "set_file_buffer",
        stream_function::run_stream_set_write_buffer,
    ),
    (
        "stream_set_read_buffer",
        stream_function::run_stream_set_read_buffer,
    ),
    (
        "stream_set_chunk_size",
        stream_function::run_stream_set_chunk_size,
    ),
    ("stream_is_local", stream_function::run_stream_is_local),
    ("stream_isatty", stream_function::run_stream_isatty),
    (
        "stream_supports_lock",
        stream_function::run_stream_supports_lock,
    ),
    (
        "stream_get_wrappers",
        stream_function::run_stream_get_wrappers,
    ),
    (
        "stream_filter_append",
        filter_function::run_stream_filter_append,
    ),
    (
        "stream_filter_prepend",
        filter_function::run_stream_filter_prepend,
    ),
    (
        "stream_filter_remove",
        filter_function::run_stream_filter_remove,
    ),
    (
        "stream_filter_register",
        filter_function::run_stream_filter_register,
    ),
    (
        "stream_get_filters",
        filter_function::run_stream_get_filters,
    ),
    (
        "stream_bucket_make_writeable",
        filter_function::run_stream_bucket_make_writeable,
    ),
    (
        "stream_bucket_append",
        filter_function::run_stream_bucket_append,
    ),
    (
        "stream_bucket_prepend",
        filter_function::run_stream_bucket_prepend,
    ),
    ("stream_bucket_new", filter_function::run_stream_bucket_new),
    (
        "stream_wrapper_register",
        stream_function::run_stream_wrapper_register,
    ),
    (
        "stream_register_wrapper",
        stream_function::run_stream_wrapper_register,
    ),
    (
        "stream_wrapper_unregister",
        stream_function::run_stream_wrapper_unregister,
    ),
    (
        "stream_wrapper_restore",
        stream_function::run_stream_wrapper_restore,
    ),
    (
        "stream_resolve_include_path",
        stream_function::run_stream_resolve_include_path,
    ),
    (
        "stream_context_create",
        stream_function::run_stream_context_create,
    ),
    (
        "stream_context_get_options",
        stream_function::run_stream_context_get_options,
    ),
    (
        "stream_context_set_option",
        stream_function::run_stream_context_set_option,
    ),
    (
        "stream_context_set_options",
        stream_function::run_stream_context_set_options,
    ),
    (
        "stream_context_get_params",
        stream_function::run_stream_context_get_params,
    ),
    (
        "stream_context_set_params",
        stream_function::run_stream_context_set_params,
    ),
    (
        "stream_context_get_default",
        stream_function::run_stream_context_get_default,
    ),
    (
        "stream_context_set_default",
        stream_function::run_stream_context_set_default,
    ),
    ("opendir", stream_function::run_opendir),
    ("dir", stream_function::run_dir),
    ("readdir", stream_function::run_readdir),
    ("rewinddir", stream_function::run_rewinddir),
    ("closedir", stream_function::run_closedir),
    ("unlink", file_function::run_unlink),
    ("mkdir", file_function::run_mkdir),
    ("rmdir", file_function::run_rmdir),
    ("rename", file_function::run_rename),
    ("copy", file_function::run_copy),
    ("touch", file_function::run_touch),
    ("chmod", file_function::run_chmod),
    ("chown", file_function::run_chown),
    ("chgrp", file_function::run_chgrp),
    ("lchown", file_function::run_lchown),
    ("lchgrp", file_function::run_lchgrp),
    ("symlink", file_function::run_symlink),
    ("link", file_function::run_link),
    ("readlink", file_function::run_readlink),
    ("linkinfo", file_function::run_linkinfo),
    ("realpath", file_function::run_realpath),
    ("getcwd", file_function::run_getcwd),
    ("chdir", file_function::run_chdir),
    ("umask", file_function::run_umask),
    ("sys_get_temp_dir", file_function::run_sys_get_temp_dir),
    ("tempnam", file_function::run_tempnam),
    ("basename", file_function::run_basename),
    ("dirname", file_function::run_dirname),
    ("pathinfo", file_function::run_pathinfo),
    ("fnmatch", file_function::run_fnmatch),
    ("glob", file_function::run_glob),
    ("scandir", file_function::run_scandir),
    ("disk_free_space", file_function::run_disk_free_space),
    ("disk_total_space", file_function::run_disk_total_space),
    ("clearstatcache", file_function::run_clearstatcache),
    ("is_uploaded_file", file_function::run_is_uploaded_file),
    ("move_uploaded_file", file_function::run_move_uploaded_file),
    (
        "request_parse_body",
        request_body_function::run_request_parse_body,
    ),
    (
        "realpath_cache_size",
        file_function::run_realpath_cache_size,
    ),
    ("realpath_cache_get", file_function::run_realpath_cache_get),
    ("is_writeable", file_function::run_is_writable),
    ("diskfreespace", file_function::run_disk_free_space),
    // Time, environment and the request.
    ("microtime", misc_function::run_microtime),
    ("gettimeofday", misc_function::run_gettimeofday),
    ("getrusage", misc_function::run_getrusage),
    ("hrtime", misc_function::run_hrtime),
    ("sleep", misc_function::run_sleep),
    ("usleep", misc_function::run_usleep),
    ("time_nanosleep", misc_function::run_time_nanosleep),
    ("uniqid", misc_function::run_uniqid),
    ("getenv", misc_function::run_getenv),
    ("putenv", misc_function::run_putenv),
    ("php_uname", misc_function::run_php_uname),
    ("gethostname", misc_function::run_gethostname),
    ("memory_get_usage", misc_function::run_memory_get_usage),
    (
        "memory_get_peak_usage",
        misc_function::run_memory_get_peak_usage,
    ),
    (
        "memory_reset_peak_usage",
        misc_function::run_memory_reset_peak_usage,
    ),
    ("getmypid", misc_function::run_getmypid),
    ("getopt", getopt_function::run_getopt),
    ("getmyuid", misc_function::run_getmyuid),
    ("getmygid", misc_function::run_getmygid),
    ("get_current_user", misc_function::run_get_current_user),
    ("php_sapi_name", misc_function::run_php_sapi_name),
    (
        "php_strip_whitespace",
        misc_function::run_php_strip_whitespace,
    ),
    ("highlight_string", misc_function::run_highlight_string),
    ("highlight_file", misc_function::run_highlight_file),
    ("show_source", misc_function::run_highlight_file),
    ("set_time_limit", misc_function::run_set_time_limit),
    ("ignore_user_abort", misc_function::run_ignore_user_abort),
    ("connection_aborted", misc_function::run_connection_aborted),
    ("connection_status", misc_function::run_connection_status),
    ("headers_sent", misc_function::run_headers_sent),
    ("header", header_function::run_header),
    ("header_remove", header_function::run_header_remove),
    ("headers_list", header_function::run_headers_list),
    ("setcookie", run_setcookie),
    (
        "http_response_code",
        header_function::run_http_response_code,
    ),
    ("error_log", misc_function::run_error_log),
    ("version_compare", misc_function::run_version_compare),
    ("sys_getloadavg", misc_function::run_sys_getloadavg),
    ("get_cfg_var", ini_function::run_get_cfg_var),
    ("php_ini_loaded_file", ini_function::run_php_ini_loaded_file),
    (
        "php_ini_scanned_files",
        ini_function::run_php_ini_scanned_files,
    ),
    ("get_include_path", misc_function::run_get_include_path),
    ("ini_get_all", ini_function::run_ini_get_all),
    ("ini_restore", ini_function::run_ini_restore),
    ("ini_parse_quantity", ini_function::run_ini_parse_quantity),
    ("parse_ini_string", ini_function::run_parse_ini_string),
    ("parse_ini_file", ini_function::run_parse_ini_file),
    ("phpversion", ini_function::run_phpversion),
    ("assert", assert_function::run_assert),
    ("phpinfo", info_function::run_phpinfo),
    ("set_include_path", misc_function::run_set_include_path),
    ("setlocale", misc_function::run_setlocale),
    ("localeconv", misc_function::run_localeconv),
    ("mail", mail_function::run_mail),
    ("setrawcookie", run_setrawcookie),
    // Programs and processes.
    ("exec", process_function::run_exec),
    ("system", process_function::run_system),
    ("passthru", process_function::run_passthru),
    ("shell_exec", process_function::run_shell_exec),
    ("escapeshellcmd", process_function::run_escapeshellcmd),
    ("escapeshellarg", process_function::run_escapeshellarg),
    ("proc_nice", process_function::run_proc_nice),
    ("popen", process_function::run_popen),
    ("pclose", process_function::run_pclose),
    ("proc_open", process_function::run_proc_open),
    ("proc_close", process_function::run_proc_close),
    ("proc_get_status", process_function::run_proc_get_status),
    ("proc_terminate", process_function::run_proc_terminate),
    // Binary data and parsing.
    ("pack", binary_function::run_pack),
    ("unpack", binary_function::run_unpack),
    ("str_getcsv", binary_function::run_str_getcsv),
    ("sscanf", binary_function::run_sscanf),
    // Passwords.
    ("crypt", password_function::run_crypt),
    ("password_hash", password_function::run_password_hash),
    ("password_verify", password_function::run_password_verify),
    (
        "password_get_info",
        password_function::run_password_get_info,
    ),
    (
        "password_needs_rehash",
        password_function::run_password_needs_rehash,
    ),
    ("password_algos", password_function::run_password_algos),
    // Images and network addresses.
    ("getimagesize", image_size::run_getimagesize),
    (
        "getimagesizefromstring",
        image_size::run_getimagesizefromstring,
    ),
    (
        "image_type_to_mime_type",
        image_size::run_image_type_to_mime_type,
    ),
    (
        "image_type_to_extension",
        image_size::run_image_type_to_extension,
    ),
    ("iptcparse", iptc_function::run_iptcparse),
    ("iptcembed", iptc_function::run_iptcembed),
    ("ip2long", image_function::run_ip2long),
    ("long2ip", image_function::run_long2ip),
    ("inet_pton", image_function::run_inet_pton),
    ("inet_ntop", image_function::run_inet_ntop),
    ("gethostbyname", image_function::run_gethostbyname),
    ("gethostbynamel", image_function::run_gethostbynamel),
    ("gethostbyaddr", image_function::run_gethostbyaddr),
    ("getprotobyname", image_function::run_getprotobyname),
    ("getprotobynumber", image_function::run_getprotobynumber),
    ("getservbyname", image_function::run_getservbyname),
    ("getservbyport", image_function::run_getservbyport),
    ("dns_check_record", dns_function::run_dns_check_record),
    ("checkdnsrr", dns_function::run_dns_check_record),
    ("dns_get_record", dns_function::run_dns_get_record),
    ("dns_get_mx", dns_function::run_dns_get_mx),
    ("getmxrr", dns_function::run_dns_get_mx),
    // Variables.
    ("var_export", var_function::run_var_export),
    ("print_r", var_function::run_print_r),
    ("serialize", var_function::run_serialize),
    ("unserialize", var_function::run_unserialize),
];

fn run_setcookie(native_context: &mut dyn NativeContext) -> NativeResult {
    header_function::run_set_cookie(native_context, false)
}

fn run_setrawcookie(native_context: &mut dyn NativeContext) -> NativeResult {
    header_function::run_set_cookie(native_context, true)
}
