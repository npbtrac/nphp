/*
 * The small C API nphp's uri extension uses to reach lexbor's URL parser,
 * so the Rust side never depends on lexbor's struct layouts.
 *
 * It follows php-src's ext/uri/uri_parser_whatwg.c: one parser, memory
 * pool and IDNA state per thread (PHP has one per request), cleaned before
 * each use. A URL made here belongs to the thread that made it.
 */

#include <stdint.h>
#include <string.h>

#include "lexbor/core/plog.h"
#include "lexbor/unicode/idna.h"
#include "lexbor/url/url.h"

typedef void (*nphp_append_byte_fn)(void *append_context, const unsigned char *byte_data,
                                    size_t byte_length);

static _Thread_local lexbor_mraw_t url_mraw;
static _Thread_local lxb_url_parser_t url_parser;
static _Thread_local lxb_unicode_idna_t url_idna;
static _Thread_local int is_state_ready;

/* PHP's lexbor_mraw_byte_size. */
static const size_t URL_MRAW_BYTE_SIZE = 8192;

static int prepare_url_state(void)
{
    if (is_state_ready) {
        return 1;
    }
    if (lexbor_mraw_init(&url_mraw, URL_MRAW_BYTE_SIZE) != LXB_STATUS_OK
        || lxb_url_parser_init(&url_parser, &url_mraw) != LXB_STATUS_OK
        || lxb_unicode_idna_init(&url_idna) != LXB_STATUS_OK) {
        lxb_unicode_idna_destroy(&url_idna, false);
        memset(&url_idna, 0, sizeof(url_idna));
        lxb_url_parser_destroy(&url_parser, false);
        memset(&url_parser, 0, sizeof(url_parser));
        lexbor_mraw_destroy(&url_mraw, false);
        memset(&url_mraw, 0, sizeof(url_mraw));
        return 0;
    }
    is_state_ready = 1;
    return 1;
}

static lxb_status_t append_serialized_byte(const lxb_char_t *byte_data, size_t byte_length,
                                           void *callback_context)
{
    void **callback_pair = callback_context;
    nphp_append_byte_fn append_byte = (nphp_append_byte_fn) callback_pair[0];
    if (byte_data != NULL && byte_length > 0) {
        append_byte(callback_pair[1], byte_data, byte_length);
    }
    return LXB_STATUS_OK;
}

/* Parses `input_data` (which must end with a NUL byte after
 * `input_length`, as a zend_string does: the error contexts are read up
 * to it) against `base_url` (may be NULL). Returns the URL, or NULL when
 * it is invalid; the validation errors stay readable with
 * nphp_pop_url_error() until the next call. */
lxb_url_t *nphp_parse_whatwg_url(const unsigned char *input_data, size_t input_length,
                                 const lxb_url_t *base_url)
{
    if (!prepare_url_state()) {
        return NULL;
    }
    lxb_url_parser_clean(&url_parser);
    return lxb_url_parse(&url_parser, base_url, input_data, input_length);
}

/* Takes the last validation error of the last parse or change: its type
 * (lxb_url_error_type_t, the order of Uri\WhatWg\UrlValidationErrorType)
 * and its context, the input from where it was found. Returns 0 when there
 * is none left. */
int nphp_pop_url_error(unsigned *error_type, const unsigned char **context_data,
                       size_t *context_length)
{
    if (!is_state_ready || url_parser.log == NULL || lexbor_plog_length(url_parser.log) == 0) {
        return 0;
    }
    lexbor_plog_entry_t *log_entry = lexbor_array_obj_pop(&url_parser.log->list);
    if (log_entry == NULL) {
        return 0;
    }
    *error_type = log_entry->id;
    *context_data = log_entry->data;
    *context_length = log_entry->data == NULL ? 0 : strlen((const char *) log_entry->data);
    return 1;
}

lxb_url_t *nphp_clone_whatwg_url(const lxb_url_t *source_url)
{
    if (!prepare_url_state()) {
        return NULL;
    }
    return lxb_url_clone(url_parser.mraw, source_url);
}

void nphp_destroy_whatwg_url(lxb_url_t *target_url)
{
    if (target_url != NULL) {
        lxb_url_destroy(target_url);
    }
}

/* The components, in the order of php_uri_property_name. */
enum {
    URL_PART_SCHEME = 0,
    URL_PART_USERNAME,
    URL_PART_PASSWORD,
    URL_PART_HOST,
    URL_PART_PORT,
    URL_PART_PATH,
    URL_PART_QUERY,
    URL_PART_FRAGMENT
};

static void append_string_part(const lexbor_str_t *part_string, nphp_append_byte_fn append_byte,
                               void *append_context)
{
    if (part_string->data != NULL && part_string->length > 0) {
        append_byte(append_context, part_string->data, part_string->length);
    }
}

/* Reads a string component as php-src's read handlers do. Returns 1 and
 * appends the value, or 0 for null. With `is_unicode`, a domain host is
 * shown in Unicode. */
int nphp_read_url_part(const lxb_url_t *source_url, int part_kind, int is_unicode,
                       nphp_append_byte_fn append_byte, void *append_context)
{
    void *callback_pair[2] = {(void *) append_byte, append_context};
    switch (part_kind) {
    case URL_PART_SCHEME:
        append_string_part(&source_url->scheme.name, append_byte, append_context);
        return 1;
    case URL_PART_USERNAME:
    case URL_PART_PASSWORD:
        /* A URL includes credentials if its username or password is not
         * the empty string. */
        if (source_url->username.length == 0 && source_url->password.length == 0) {
            return 0;
        }
        append_string_part(part_kind == URL_PART_USERNAME ? &source_url->username
                                                         : &source_url->password,
                           append_byte, append_context);
        return 1;
    case URL_PART_HOST:
        switch (source_url->host.type) {
        case LXB_URL_HOST_TYPE_IPV4:
            lxb_url_serialize_host_ipv4(source_url->host.u.ipv4, append_serialized_byte,
                                        callback_pair);
            return 1;
        case LXB_URL_HOST_TYPE_IPV6:
            append_byte(append_context, (const unsigned char *) "[", 1);
            lxb_url_serialize_host_ipv6(source_url->host.u.ipv6, append_serialized_byte,
                                        callback_pair);
            append_byte(append_context, (const unsigned char *) "]", 1);
            return 1;
        case LXB_URL_HOST_TYPE_EMPTY:
            return 1;
        case LXB_URL_HOST_TYPE__UNDEF:
            return 0;
        default:
            if (is_unicode && prepare_url_state()) {
                lxb_url_serialize_host_unicode(&url_idna, &source_url->host,
                                               append_serialized_byte, callback_pair);
                lxb_unicode_idna_clean(&url_idna);
            } else {
                append_string_part(&source_url->host.u.domain, append_byte, append_context);
            }
            return 1;
        }
    case URL_PART_PATH:
        append_string_part(&source_url->path.str, append_byte, append_context);
        return 1;
    case URL_PART_QUERY:
        if (source_url->query.data == NULL) {
            return 0;
        }
        append_string_part(&source_url->query, append_byte, append_context);
        return 1;
    case URL_PART_FRAGMENT:
        if (source_url->fragment.data == NULL) {
            return 0;
        }
        append_string_part(&source_url->fragment, append_byte, append_context);
        return 1;
    default:
        return 0;
    }
}

/* The port: 1 and `*port_number`, or 0 when there is none. */
int nphp_read_url_port(const lxb_url_t *source_url, int64_t *port_number)
{
    if (!source_url->has_port) {
        return 0;
    }
    *port_number = source_url->port;
    return 1;
}

/* Changes a component with lexbor's setters (the URL API's
 * `protocol`, `username`, `password`, `hostname`, `port`, `pathname`,
 * `search` and `hash`). `input_data` must end with a NUL byte after
 * `input_length`. Returns 1 on success; on failure the validation errors
 * are readable with nphp_pop_url_error(). */
int nphp_write_url_part(lxb_url_t *target_url, int part_kind, const unsigned char *input_data,
                        size_t input_length)
{
    if (!prepare_url_state()) {
        return 0;
    }
    lxb_url_parser_clean(&url_parser);
    lxb_status_t write_status;
    switch (part_kind) {
    case URL_PART_SCHEME:
        write_status = lxb_url_api_protocol_set(target_url, &url_parser, input_data, input_length);
        break;
    case URL_PART_USERNAME:
        write_status = lxb_url_api_username_set(target_url, input_data, input_length);
        break;
    case URL_PART_PASSWORD:
        write_status = lxb_url_api_password_set(target_url, input_data, input_length);
        break;
    case URL_PART_HOST:
        write_status = lxb_url_api_hostname_set(target_url, &url_parser, input_data, input_length);
        break;
    case URL_PART_PORT:
        write_status = lxb_url_api_port_set(target_url, &url_parser, input_data, input_length);
        break;
    case URL_PART_PATH:
        write_status = lxb_url_api_pathname_set(target_url, &url_parser, input_data, input_length);
        break;
    case URL_PART_QUERY:
        write_status = lxb_url_api_search_set(target_url, &url_parser, input_data, input_length);
        break;
    case URL_PART_FRAGMENT:
        write_status = lxb_url_api_hash_set(target_url, &url_parser, input_data, input_length);
        break;
    default:
        return 0;
    }
    return write_status == LXB_STATUS_OK;
}

/* Serializes the URL; with `is_unicode`, the host is shown in Unicode. */
void nphp_serialize_whatwg_url(const lxb_url_t *source_url, int is_unicode, int exclude_fragment,
                               nphp_append_byte_fn append_byte, void *append_context)
{
    void *callback_pair[2] = {(void *) append_byte, append_context};
    if (is_unicode && prepare_url_state()) {
        lxb_url_serialize_idna(&url_idna, source_url, append_serialized_byte, callback_pair,
                               exclude_fragment != 0);
        lxb_unicode_idna_clean(&url_idna);
    } else {
        lxb_url_serialize(source_url, append_serialized_byte, callback_pair,
                          exclude_fragment != 0);
    }
}
