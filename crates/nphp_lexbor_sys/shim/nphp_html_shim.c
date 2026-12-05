/*
 * The small C API nphp's dom extension uses to reach lexbor's HTML5
 * parser and its encodings, so the Rust side never depends on lexbor's
 * struct layouts.
 *
 * The parsing loop follows php-src's ext/dom/html_document.c (PHP 8.5):
 * the input is sniffed for its encoding, decoded and fed to the parser as
 * UTF-8 in chunks of at most 4096 bytes, and the parse errors are
 * reported with the line and column php-src computes for them. The tree
 * is then read node by node (nphp builds libxml2 nodes from it, as
 * php-src's ext/dom/html5_parser.c does).
 */

#include <stdint.h>
#include <stdio.h>
#include <string.h>

#include "lexbor/core/swar.h"
#include "lexbor/dom/dom.h"
#include "lexbor/encoding/encoding.h"
#include "lexbor/html/encoding.h"
#include "lexbor/html/interfaces/document.h"
#include "lexbor/html/interfaces/template_element.h"
#include "lexbor/html/parser.h"
#include "lexbor/html/tree.h"
#include "lexbor/ns/ns.h"
#include "lexbor/tag/tag.h"

/* Receives one parse error: the message (php-src's text without the file
 * part), its line and its column. */
typedef void (*nphp_html_error_fn)(void *error_context, const char *message_text,
                                   size_t line_number, size_t column_number);

typedef void (*nphp_html_append_fn)(void *append_context, const unsigned char *byte_data,
                                    size_t byte_length);

/* What a parse gives back. */
typedef struct nphp_html_parse_result {
    lxb_html_document_t *html_document;
    const char *encoding_name;
    int has_explicit_html_tag;
    int has_explicit_head_tag;
    int has_explicit_body_tag;
    /* 0: no quirks, 1: limited quirks, 2: quirks (php-src's
     * php_libxml_quirks_mode). */
    int quirks_mode;
} nphp_html_parse_result;

#define NPHP_CHUNK_SIZE 4096

typedef struct line_column_cache {
    size_t last_line;
    size_t last_column;
    size_t last_offset;
} line_column_cache;

typedef struct parse_application_data {
    const char *input_name;
    const lxb_codepoint_t *current_input_codepoints;
    const char *current_input_characters;
    size_t current_input_length;
    size_t current_total_offset;
    line_column_cache cache_tokenizer;
    int html_no_implied;
    int reports_errors;
    nphp_html_error_fn report_error;
    void *error_context;
} parse_application_data;

typedef struct decoding_encoding_context {
    int fast_path;
    lxb_encoding_encode_t encode;
    lxb_encoding_decode_t decode;
    const lxb_encoding_data_t *encode_data;
    const lxb_encoding_data_t *decode_data;
    lxb_char_t encoding_output[NPHP_CHUNK_SIZE];
    lxb_codepoint_t codepoints[NPHP_CHUNK_SIZE];
} decoding_encoding_context;

static const char *describe_tokenizer_error(lxb_html_tokenizer_error_id_t error_id)
{
    switch (error_id) {
        case LXB_HTML_TOKENIZER_ERROR_ABCLOFEMCO: return "abrupt-closing-of-empty-comment";
        case LXB_HTML_TOKENIZER_ERROR_ABDOPUID: return "abrupt-doctype-public-identifier";
        case LXB_HTML_TOKENIZER_ERROR_ABDOSYID: return "abrupt-doctype-system-identifier";
        case LXB_HTML_TOKENIZER_ERROR_ABOFDIINNUCHRE: return "absence-of-digits-in-numeric-character-reference";
        case LXB_HTML_TOKENIZER_ERROR_CDINHTCO: return "cdata-in-html-content";
        case LXB_HTML_TOKENIZER_ERROR_CHREOUUNRA: return "character-reference-outside-unicode-range";
        case LXB_HTML_TOKENIZER_ERROR_COCHININST: return "control-character-in-input-stream";
        case LXB_HTML_TOKENIZER_ERROR_COCHRE: return "control-character-reference";
        case LXB_HTML_TOKENIZER_ERROR_ENTAWIAT: return "end-tag-with-attributes";
        case LXB_HTML_TOKENIZER_ERROR_DUAT: return "duplicate-attribute";
        case LXB_HTML_TOKENIZER_ERROR_ENTAWITRSO: return "end-tag-with-trailing-solidus";
        case LXB_HTML_TOKENIZER_ERROR_EOBETANA: return "eof-before-tag-name";
        case LXB_HTML_TOKENIZER_ERROR_EOINCD: return "eof-in-cdata";
        case LXB_HTML_TOKENIZER_ERROR_EOINCO: return "eof-in-comment";
        case LXB_HTML_TOKENIZER_ERROR_EOINDO: return "eof-in-doctype";
        case LXB_HTML_TOKENIZER_ERROR_EOINSCHTCOLITE: return "eof-in-script-html-comment-like-text";
        case LXB_HTML_TOKENIZER_ERROR_EOINTA: return "eof-in-tag";
        case LXB_HTML_TOKENIZER_ERROR_INCLCO: return "incorrectly-closed-comment";
        case LXB_HTML_TOKENIZER_ERROR_INOPCO: return "incorrectly-opened-comment";
        case LXB_HTML_TOKENIZER_ERROR_INCHSEAFDONA: return "invalid-character-sequence-after-doctype-name";
        case LXB_HTML_TOKENIZER_ERROR_INFICHOFTANA: return "invalid-first-character-of-tag-name";
        case LXB_HTML_TOKENIZER_ERROR_MIATVA: return "missing-attribute-value";
        case LXB_HTML_TOKENIZER_ERROR_MIDONA: return "missing-doctype-name";
        case LXB_HTML_TOKENIZER_ERROR_MIDOPUID: return "missing-doctype-public-identifier";
        case LXB_HTML_TOKENIZER_ERROR_MIDOSYID: return "missing-doctype-system-identifier";
        case LXB_HTML_TOKENIZER_ERROR_MIENTANA: return "missing-end-tag-name";
        case LXB_HTML_TOKENIZER_ERROR_MIQUBEDOPUID: return "missing-quote-before-doctype-public-identifier";
        case LXB_HTML_TOKENIZER_ERROR_MIQUBEDOSYID: return "missing-quote-before-doctype-system-identifier";
        case LXB_HTML_TOKENIZER_ERROR_MISEAFCHRE: return "missing-semicolon-after-character-reference";
        case LXB_HTML_TOKENIZER_ERROR_MIWHAFDOPUKE: return "missing-whitespace-after-doctype-public-keyword";
        case LXB_HTML_TOKENIZER_ERROR_MIWHAFDOSYKE: return "missing-whitespace-after-doctype-system-keyword";
        case LXB_HTML_TOKENIZER_ERROR_MIWHBEDONA: return "missing-whitespace-before-doctype-name";
        case LXB_HTML_TOKENIZER_ERROR_MIWHBEAT: return "missing-whitespace-between-attributes";
        case LXB_HTML_TOKENIZER_ERROR_MIWHBEDOPUANSYID: return "missing-whitespace-between-doctype-public-and-system-identifiers";
        case LXB_HTML_TOKENIZER_ERROR_NECO: return "nested-comment";
        case LXB_HTML_TOKENIZER_ERROR_NOCHRE: return "noncharacter-character-reference";
        case LXB_HTML_TOKENIZER_ERROR_NOININST: return "noncharacter-in-input-stream";
        case LXB_HTML_TOKENIZER_ERROR_NOVOHTELSTTAWITRSO: return "non-void-html-element-start-tag-with-trailing-solidus";
        case LXB_HTML_TOKENIZER_ERROR_NUCHRE: return "null-character-reference";
        case LXB_HTML_TOKENIZER_ERROR_SUCHRE: return "surrogate-character-reference";
        case LXB_HTML_TOKENIZER_ERROR_SUININST: return "surrogate-in-input-stream";
        case LXB_HTML_TOKENIZER_ERROR_UNCHAFDOSYID: return "unexpected-character-after-doctype-system-identifier";
        case LXB_HTML_TOKENIZER_ERROR_UNCHINATNA: return "unexpected-character-in-attribute-name";
        case LXB_HTML_TOKENIZER_ERROR_UNCHINUNATVA: return "unexpected-character-in-unquoted-attribute-value";
        case LXB_HTML_TOKENIZER_ERROR_UNEQSIBEATNA: return "unexpected-equals-sign-before-attribute-name";
        case LXB_HTML_TOKENIZER_ERROR_UNNUCH: return "unexpected-null-character";
        case LXB_HTML_TOKENIZER_ERROR_UNQUMAINOFTANA: return "unexpected-question-mark-instead-of-tag-name";
        case LXB_HTML_TOKENIZER_ERROR_UNSOINTA: return "unexpected-solidus-in-tag";
        case LXB_HTML_TOKENIZER_ERROR_UNNACHRE: return "unknown-named-character-reference";
        default: return "unknown error";
    }
}

static const char *describe_tree_error(lxb_html_tree_error_id_t error_id)
{
    switch (error_id) {
        case LXB_HTML_RULES_ERROR_UNTO: return "unexpected-token";
        case LXB_HTML_RULES_ERROR_UNCLTO: return "unexpected-closed-token";
        case LXB_HTML_RULES_ERROR_NUCH: return "null-character";
        case LXB_HTML_RULES_ERROR_UNCHTO: return "unexpected-character-token";
        case LXB_HTML_RULES_ERROR_UNTOININMO: return "unexpected-token-in-initial-mode";
        case LXB_HTML_RULES_ERROR_BADOTOININMO: return "bad-doctype-token-in-initial-mode";
        case LXB_HTML_RULES_ERROR_DOTOINBEHTMO: return "doctype-token-in-before-html-mode";
        case LXB_HTML_RULES_ERROR_UNCLTOINBEHTMO: return "unexpected-closed-token-in-before-html-mode";
        case LXB_HTML_RULES_ERROR_DOTOINBEHEMO: return "doctype-token-in-before-head-mode";
        case LXB_HTML_RULES_ERROR_UNCLTOINBEHEMO: return "unexpected-closed_token-in-before-head-mode";
        case LXB_HTML_RULES_ERROR_DOTOINHEMO: return "doctype-token-in-head-mode";
        case LXB_HTML_RULES_ERROR_NOVOHTELSTTAWITRSO: return "non-void-html-element-start-tag-with-trailing-solidus";
        case LXB_HTML_RULES_ERROR_HETOINHEMO: return "head-token-in-head-mode";
        case LXB_HTML_RULES_ERROR_UNCLTOINHEMO: return "unexpected-closed-token-in-head-mode";
        case LXB_HTML_RULES_ERROR_TECLTOWIOPINHEMO: return "template-closed-token-without-opening-in-head-mode";
        case LXB_HTML_RULES_ERROR_TEELISNOCUINHEMO: return "template-element-is-not-current-in-head-mode";
        case LXB_HTML_RULES_ERROR_DOTOINHENOMO: return "doctype-token-in-head-noscript-mode";
        case LXB_HTML_RULES_ERROR_DOTOAFHEMO: return "doctype-token-after-head-mode";
        case LXB_HTML_RULES_ERROR_HETOAFHEMO: return "head-token-after-head-mode";
        case LXB_HTML_RULES_ERROR_DOTOINBOMO: return "doctype-token-in-body-mode";
        case LXB_HTML_RULES_ERROR_BAENOPELISWR: return "bad-ending-open-elements-is-wrong";
        case LXB_HTML_RULES_ERROR_OPELISWR: return "open-elements-is-wrong";
        case LXB_HTML_RULES_ERROR_UNELINOPELST: return "unexpected-element-in-open-elements-stack";
        case LXB_HTML_RULES_ERROR_MIELINOPELST: return "missing-element-in-open-elements-stack";
        case LXB_HTML_RULES_ERROR_NOBOELINSC: return "no-body-element-in-scope";
        case LXB_HTML_RULES_ERROR_MIELINSC: return "missing-element-in-scope";
        case LXB_HTML_RULES_ERROR_UNELINSC: return "unexpected-element-in-scope";
        case LXB_HTML_RULES_ERROR_UNELINACFOST: return "unexpected-element-in-active-formatting-stack";
        case LXB_HTML_RULES_ERROR_UNENOFFI: return "unexpected-end-of-file";
        case LXB_HTML_RULES_ERROR_CHINTATE: return "characters-in-table-text";
        case LXB_HTML_RULES_ERROR_DOTOINTAMO: return "doctype-token-in-table-mode";
        case LXB_HTML_RULES_ERROR_DOTOINSEMO: return "doctype-token-in-select-mode";
        case LXB_HTML_RULES_ERROR_DOTOAFBOMO: return "doctype-token-after-body-mode";
        case LXB_HTML_RULES_ERROR_DOTOINFRMO: return "doctype-token-in-frameset-mode";
        case LXB_HTML_RULES_ERROR_DOTOAFFRMO: return "doctype-token-after-frameset-mode";
        case LXB_HTML_RULES_ERROR_DOTOFOCOMO: return "doctype-token-foreign-content-mode";
        default: return "unknown error";
    }
}

static void reset_line_column_cache(line_column_cache *cache)
{
    cache->last_line = 1;
    cache->last_column = 1;
    cache->last_offset = 0;
}

static void find_line_and_column(const parse_application_data *application_data,
                                 line_column_cache *cache, size_t input_offset)
{
    input_offset -= application_data->current_total_offset;
    if (input_offset > application_data->current_input_length) {
        input_offset = application_data->current_input_length;
    }
    size_t last_column = cache->last_column;
    size_t last_line = cache->last_line;
    size_t last_offset = cache->last_offset;
    if (application_data->current_input_codepoints != NULL) {
        while (last_offset < input_offset) {
            if (application_data->current_input_codepoints[last_offset] == 0x000A) {
                last_line++;
                last_column = 1;
            } else {
                last_column++;
            }
            last_offset++;
        }
    } else {
        while (last_offset < input_offset) {
            const lxb_char_t current_byte =
                (lxb_char_t) application_data->current_input_characters[last_offset];
            if (current_byte == '\n') {
                last_line++;
                last_column = 1;
                last_offset++;
            } else {
                if ((current_byte & 0xC0) != 0x80) {
                    last_column++;
                }
                last_offset++;
            }
        }
    }
    cache->last_column = last_column;
    cache->last_line = last_line;
    cache->last_offset = last_offset;
}

static void report_tokenizer_error(parse_application_data *application_data,
                                   lxb_html_tokenizer_error_t *token_error, size_t input_offset)
{
    find_line_and_column(application_data, &application_data->cache_tokenizer, input_offset);
    char message_text[512];
    snprintf(message_text, sizeof(message_text), "tokenizer error %s in %s, line: %zu, column: %zu",
             describe_tokenizer_error(token_error->id), application_data->input_name,
             application_data->cache_tokenizer.last_line,
             application_data->cache_tokenizer.last_column);
    application_data->report_error(application_data->error_context, message_text,
                                   application_data->cache_tokenizer.last_line,
                                   application_data->cache_tokenizer.last_column);
}

static void report_tree_error(parse_application_data *application_data,
                              lxb_html_tree_error_t *tree_error, size_t line_number,
                              size_t column_number, size_t error_length)
{
    if (line_number == 1 && application_data->html_no_implied
        && tree_error->id == LXB_HTML_RULES_ERROR_UNTOININMO) {
        return;
    }
    char message_text[512];
    if (error_length <= 1) {
        snprintf(message_text, sizeof(message_text), "tree error %s in %s, line: %zu, column: %zu",
                 describe_tree_error(tree_error->id), application_data->input_name, line_number,
                 column_number);
    } else {
        snprintf(message_text, sizeof(message_text),
                 "tree error %s in %s, line: %zu, column: %zu-%zu",
                 describe_tree_error(tree_error->id), application_data->input_name, line_number,
                 column_number, column_number + error_length - 1);
    }
    application_data->report_error(application_data->error_context, message_text, line_number,
                                   column_number);
}

static void report_parse_errors(parse_application_data *application_data,
                                lxb_html_parser_t *html_parser, const lxb_char_t *input_html,
                                size_t chunk_offset, size_t *tokenizer_error_index,
                                size_t *tree_error_index)
{
    void *error_entry;
    lexbor_array_obj_t *parse_errors = lxb_html_parser_tokenizer(html_parser)->parse_errors;
    size_t error_index = *tokenizer_error_index;
    while ((error_entry = lexbor_array_obj_get(parse_errors, error_index)) != NULL) {
        lxb_html_tokenizer_error_t *token_error = error_entry;
        report_tokenizer_error(application_data, token_error,
                               (size_t) (token_error->pos - input_html) + chunk_offset);
        error_index++;
    }
    *tokenizer_error_index = error_index;

    parse_errors = lxb_html_parser_tree(html_parser)->parse_errors;
    error_index = *tree_error_index;
    while ((error_entry = lexbor_array_obj_get(parse_errors, error_index)) != NULL) {
        lxb_html_tree_error_t *tree_error = error_entry;
        report_tree_error(application_data, tree_error, tree_error->line + 1,
                          tree_error->column + 1, tree_error->length);
        error_index++;
    }
    *tree_error_index = error_index;
}

static void init_decoding_encoding(decoding_encoding_context *coding_context)
{
    coding_context->decode_data = coding_context->encode_data =
        lxb_encoding_data(LXB_ENCODING_UTF_8);
    coding_context->fast_path = 1;
    (void) lxb_encoding_encode_init(&coding_context->encode, coding_context->encode_data,
                                    coding_context->encoding_output, NPHP_CHUNK_SIZE);
    (void) lxb_encoding_encode_replace_set(&coding_context->encode, LXB_ENCODING_REPLACEMENT_BYTES,
                                           LXB_ENCODING_REPLACEMENT_SIZE);
    (void) lxb_encoding_decode_init(&coding_context->decode, coding_context->decode_data,
                                    coding_context->codepoints, NPHP_CHUNK_SIZE);
    (void) lxb_encoding_decode_replace_set(&coding_context->decode, LXB_ENCODING_REPLACEMENT_BUFFER,
                                           LXB_ENCODING_REPLACEMENT_BUFFER_LEN);
}

/* php-src's dom_determine_encoding(). */
static const lxb_encoding_data_t *determine_encoding(const char *source_data, size_t source_length,
                                                     size_t *bom_shift)
{
    *bom_shift = 0;
    if (source_length >= 3 && source_data[0] == '\xEF' && source_data[1] == '\xBB'
        && source_data[2] == '\xBF') {
        *bom_shift = 3;
        return lxb_encoding_data(LXB_ENCODING_UTF_8);
    } else if (source_length >= 2) {
        if (source_data[0] == '\xFE' && source_data[1] == '\xFF') {
            *bom_shift = 2;
            return lxb_encoding_data(LXB_ENCODING_UTF_16BE);
        } else if (source_data[0] == '\xFF' && source_data[1] == '\xFE') {
            *bom_shift = 2;
            return lxb_encoding_data(LXB_ENCODING_UTF_16LE);
        }
    }
    lxb_html_encoding_t html_encoding;
    lxb_status_t lexbor_status = lxb_html_encoding_init(&html_encoding);
    if (lexbor_status != LXB_STATUS_OK) {
        return lxb_encoding_data(LXB_ENCODING_UTF_8);
    }
    if (source_length > 1024) {
        source_length = 1024;
    }
    const lxb_encoding_data_t *encoding_data = NULL;
    lexbor_status = lxb_html_encoding_determine(&html_encoding, (const lxb_char_t *) source_data,
                                                (const lxb_char_t *) source_data + source_length);
    if (lexbor_status == LXB_STATUS_OK) {
        lxb_html_encoding_entry_t *meta_entry = lxb_html_encoding_meta_entry(&html_encoding, 0);
        if (meta_entry != NULL) {
            encoding_data = lxb_encoding_data_by_pre_name(meta_entry->name,
                                                          meta_entry->end - meta_entry->name);
        }
    }
    lxb_html_encoding_destroy(&html_encoding, false);
    if (encoding_data == NULL) {
        encoding_data = lxb_encoding_data(LXB_ENCODING_UTF_8);
    }
    return encoding_data;
}

static void setup_encoding_manually(const lxb_char_t *buffer_start,
                                    const lxb_encoding_data_t *encoding_data,
                                    decoding_encoding_context *coding_context,
                                    parse_application_data *application_data)
{
    static const lxb_codepoint_t replacement_codepoint = LXB_ENCODING_REPLACEMENT_CODEPOINT;
    coding_context->decode_data = encoding_data;
    (void) lxb_encoding_decode_init(&coding_context->decode, coding_context->decode_data,
                                    coding_context->codepoints, NPHP_CHUNK_SIZE);
    (void) lxb_encoding_decode_replace_set(&coding_context->decode, &replacement_codepoint,
                                           LXB_ENCODING_REPLACEMENT_BUFFER_LEN);
    coding_context->fast_path = coding_context->decode_data == coding_context->encode_data;
    if (coding_context->fast_path) {
        application_data->current_input_codepoints = NULL;
        application_data->current_input_characters = (const char *) buffer_start;
    } else {
        application_data->current_input_codepoints = coding_context->codepoints;
        application_data->current_input_characters = NULL;
    }
}

typedef struct chunk_parse_state {
    parse_application_data *application_data;
    lxb_html_document_t *html_document;
    lxb_html_parser_t *html_parser;
    size_t tokenizer_error_index;
    size_t tree_error_index;
} chunk_parse_state;

static int process_parse_chunk(chunk_parse_state *parse_state, size_t encoded_length,
                               const lxb_char_t *encoding_output, size_t input_buffer_length)
{
    parse_application_data *application_data = parse_state->application_data;
    application_data->current_input_length = input_buffer_length;
    lxb_status_t lexbor_status =
        lxb_html_document_parse_chunk(parse_state->html_document, encoding_output, encoded_length);
    if (lexbor_status != LXB_STATUS_OK) {
        return 0;
    }
    if (application_data->reports_errors) {
        report_parse_errors(application_data, parse_state->html_parser, encoding_output,
                            application_data->current_total_offset,
                            &parse_state->tokenizer_error_index, &parse_state->tree_error_index);
        find_line_and_column(application_data, &application_data->cache_tokenizer,
                             application_data->current_total_offset + input_buffer_length);
    }
    application_data->current_total_offset += input_buffer_length;
    application_data->cache_tokenizer.last_offset = 0;
    return 1;
}

static int seek_utf8_non_ascii(const lxb_char_t **data_pointer, const lxb_char_t *data_end)
{
    while (*data_pointer + sizeof(size_t) <= data_end) {
        size_t word_bytes;
        memcpy(&word_bytes, *data_pointer, sizeof(word_bytes));
        if ((word_bytes & LEXBOR_SWAR_REPEAT(0x80)) != 0) {
            return 0;
        }
        *data_pointer += sizeof(size_t);
    }
    while (*data_pointer < data_end) {
        if (**data_pointer & 0x80) {
            return 0;
        }
        (*data_pointer)++;
    }
    return 1;
}

static int decode_encode_fast_path(chunk_parse_state *parse_state, const lxb_char_t **buffer_ref,
                                   const lxb_char_t *buffer_end,
                                   decoding_encoding_context *coding_context)
{
    const lxb_char_t *buffer_position = *buffer_ref;
    if (coding_context->decode.status == LXB_STATUS_CONTINUE) {
        lxb_char_t small_buffer[4];
        lxb_char_t *small_pointer = small_buffer;
        lxb_codepoint_t codepoint = lxb_encoding_decode_utf_8_single(&coding_context->decode,
                                                                     &buffer_position, buffer_end);
        if ((size_t) lxb_encoding_encode_utf_8_single(&coding_context->encode, &small_pointer,
                                                      small_buffer + sizeof(small_buffer),
                                                      codepoint)
            > sizeof(small_buffer)) {
            memcpy(small_buffer, LXB_ENCODING_REPLACEMENT_BYTES, LXB_ENCODING_REPLACEMENT_SIZE);
            small_pointer = small_buffer + LXB_ENCODING_REPLACEMENT_SIZE;
        }
        coding_context->decode.status = LXB_STATUS_OK;
        if (!process_parse_chunk(parse_state, (size_t) (small_pointer - small_buffer),
                                 small_buffer, (size_t) (buffer_position - *buffer_ref))) {
            *buffer_ref = buffer_position;
            return 0;
        }
    }
    const lxb_char_t *last_output = buffer_position;
    while (buffer_position != buffer_end) {
        if (coding_context->decode.u.utf_8.need == 0) {
            if (seek_utf8_non_ascii(&buffer_position, buffer_end)) {
                break;
            }
        }
        const lxb_char_t *position_backup = buffer_position;
        lxb_codepoint_t codepoint = lxb_encoding_decode_utf_8_single(&coding_context->decode,
                                                                     &buffer_position, buffer_end);
        if (codepoint > LXB_ENCODING_MAX_CODEPOINT) {
            if (!process_parse_chunk(parse_state, (size_t) (position_backup - last_output),
                                     last_output, (size_t) (buffer_position - last_output))) {
                *buffer_ref = buffer_position;
                return 0;
            }
            if (codepoint == LXB_ENCODING_DECODE_CONTINUE) {
                *buffer_ref = buffer_position;
                coding_context->decode.status = LXB_STATUS_CONTINUE;
                return 1;
            }
            if (!process_parse_chunk(parse_state, LXB_ENCODING_REPLACEMENT_SIZE,
                                     LXB_ENCODING_REPLACEMENT_BYTES, 0)) {
                *buffer_ref = buffer_position;
                return 0;
            }
            last_output = buffer_position;
        }
    }
    if (buffer_position != last_output
        && !process_parse_chunk(parse_state, (size_t) (buffer_position - last_output), last_output,
                                (size_t) (buffer_position - last_output))) {
        *buffer_ref = buffer_position;
        return 0;
    }
    *buffer_ref = buffer_position;
    return 1;
}

static int decode_encode_slow_path(chunk_parse_state *parse_state, const lxb_char_t **buffer_ref,
                                   const lxb_char_t *buffer_end,
                                   decoding_encoding_context *coding_context)
{
    const lxb_char_t *buffer_position = *buffer_ref;
    lxb_status_t decode_status, encode_status;
    do {
        decode_status = coding_context->decode_data->decode(&coding_context->decode,
                                                            &buffer_position, buffer_end);
        const lxb_codepoint_t *codepoints_ref = (const lxb_codepoint_t *) coding_context->codepoints;
        size_t decoding_buffer_used = lxb_encoding_decode_buf_used(&coding_context->decode);
        const lxb_codepoint_t *codepoints_end = coding_context->codepoints + decoding_buffer_used;
        do {
            encode_status = coding_context->encode_data->encode(&coding_context->encode,
                                                                &codepoints_ref, codepoints_end);
            if (!process_parse_chunk(parse_state,
                                     lxb_encoding_encode_buf_used(&coding_context->encode),
                                     coding_context->encoding_output, decoding_buffer_used)) {
                *buffer_ref = buffer_position;
                return 0;
            }
            lxb_encoding_encode_buf_used_set(&coding_context->encode, 0);
        } while (encode_status == LXB_STATUS_SMALL_BUFFER);
        lxb_encoding_decode_buf_used_set(&coding_context->decode, 0);
    } while (decode_status == LXB_STATUS_SMALL_BUFFER);
    *buffer_ref = buffer_position;
    return 1;
}

static int finish_decode_encode(chunk_parse_state *parse_state,
                                decoding_encoding_context *coding_context)
{
    (void) lxb_encoding_decode_finish(&coding_context->decode);
    size_t decoding_buffer_size = lxb_encoding_decode_buf_used(&coding_context->decode);
    if (decoding_buffer_size > 0) {
        const lxb_codepoint_t *codepoints_ref = (const lxb_codepoint_t *) coding_context->codepoints;
        const lxb_codepoint_t *codepoints_end = codepoints_ref + decoding_buffer_size;
        (void) coding_context->encode_data->encode(&coding_context->encode, &codepoints_ref,
                                                   codepoints_end);
    }
    (void) lxb_encoding_encode_finish(&coding_context->encode);
    if (lxb_encoding_encode_buf_used(&coding_context->encode)
        && !process_parse_chunk(parse_state, lxb_encoding_encode_buf_used(&coding_context->encode),
                                coding_context->encoding_output,
                                lxb_encoding_decode_buf_used(&coding_context->decode))) {
        return 0;
    }
    return 1;
}

static int translate_quirks_mode(lxb_dom_document_cmode_t compat_mode)
{
    switch (compat_mode) {
        case LXB_DOM_DOCUMENT_CMODE_LIMITED_QUIRKS: return 1;
        case LXB_DOM_DOCUMENT_CMODE_QUIRKS: return 2;
        default: return 0;
    }
}

/* Whether `encoding_name` names an encoding lexbor knows; its canonical
 * name, or NULL. */
const char *nphp_html_find_encoding(const unsigned char *encoding_name, size_t name_length)
{
    const lxb_encoding_data_t *encoding_data =
        lxb_encoding_data_by_name((const lxb_char_t *) encoding_name, name_length);
    return encoding_data == NULL ? NULL : (const char *) encoding_data->name;
}

/* Parses a whole HTML document (php-src's Dom\HTMLDocument::createFromString()
 * and createFromFile(), which read the file in chunks of the same size).
 * Returns 1 and fills `parse_result`, or 0 when lexbor ran out of memory.
 * `override_name` may be NULL; it must name a known encoding. */
int nphp_html_parse_document(const unsigned char *source_data, size_t source_length,
                             const unsigned char *override_name, size_t override_length,
                             const char *input_name, int html_no_implied, int reports_errors,
                             nphp_html_error_fn report_error, void *error_context,
                             nphp_html_parse_result *parse_result)
{
    memset(parse_result, 0, sizeof(*parse_result));
    parse_application_data application_data;
    memset(&application_data, 0, sizeof(application_data));
    application_data.input_name = input_name;
    application_data.html_no_implied = html_no_implied;
    application_data.reports_errors = reports_errors && report_error != NULL;
    application_data.report_error = report_error;
    application_data.error_context = error_context;
    reset_line_column_cache(&application_data.cache_tokenizer);

    decoding_encoding_context *coding_context = lexbor_malloc(sizeof(*coding_context));
    if (coding_context == NULL) {
        return 0;
    }
    init_decoding_encoding(coding_context);
    const lxb_char_t *buffer_ref = (const lxb_char_t *) source_data;
    if (override_name != NULL) {
        const lxb_encoding_data_t *encoding_data =
            lxb_encoding_data_by_name((const lxb_char_t *) override_name, override_length);
        if (encoding_data == NULL) {
            lexbor_free(coding_context);
            return 0;
        }
        setup_encoding_manually(buffer_ref, encoding_data, coding_context, &application_data);
    } else {
        size_t bom_shift;
        const lxb_encoding_data_t *encoding_data =
            determine_encoding((const char *) source_data, source_length, &bom_shift);
        buffer_ref += bom_shift;
        source_length -= bom_shift;
        setup_encoding_manually(source_data, encoding_data, coding_context, &application_data);
    }

    lxb_html_document_t *html_document = lxb_html_document_create();
    if (html_document == NULL) {
        lexbor_free(coding_context);
        return 0;
    }
    if (lxb_html_document_parse_chunk_begin(html_document) != LXB_STATUS_OK) {
        lxb_html_document_destroy(html_document);
        lexbor_free(coding_context);
        return 0;
    }
    chunk_parse_state parse_state;
    parse_state.application_data = &application_data;
    parse_state.html_document = html_document;
    parse_state.html_parser = html_document->dom_document.parser;
    parse_state.tokenizer_error_index = 0;
    parse_state.tree_error_index = 0;

    while (source_length > 0) {
        size_t chunk_size = source_length;
        if (chunk_size > NPHP_CHUNK_SIZE) {
            chunk_size = NPHP_CHUNK_SIZE;
        }
        source_length -= chunk_size;
        const lxb_char_t *buffer_end = buffer_ref + chunk_size;
        int step_result = coding_context->fast_path
                              ? decode_encode_fast_path(&parse_state, &buffer_ref, buffer_end,
                                                        coding_context)
                              : decode_encode_slow_path(&parse_state, &buffer_ref, buffer_end,
                                                        coding_context);
        if (!step_result) {
            lxb_html_document_destroy(html_document);
            lexbor_free(coding_context);
            return 0;
        }
        if (application_data.current_input_characters) {
            application_data.current_input_characters += chunk_size;
        }
    }
    if (!finish_decode_encode(&parse_state, coding_context)
        || lxb_html_document_parse_chunk_end(html_document) != LXB_STATUS_OK) {
        lxb_html_document_destroy(html_document);
        lexbor_free(coding_context);
        return 0;
    }
    lxb_html_tree_t *html_tree = parse_state.html_parser->tree;
    parse_result->html_document = html_document;
    parse_result->encoding_name = coding_context->decode_data != NULL
                                      ? (const char *) coding_context->decode_data->name
                                      : "UTF-8";
    parse_result->has_explicit_html_tag = html_tree->has_explicit_html_tag;
    parse_result->has_explicit_head_tag = html_tree->has_explicit_head_tag;
    parse_result->has_explicit_body_tag = html_tree->has_explicit_body_tag;
    parse_result->quirks_mode =
        translate_quirks_mode(lxb_dom_interface_document(html_tree->document)->compat_mode);
    lexbor_free(coding_context);
    return 1;
}

void nphp_html_destroy_document(lxb_html_document_t *html_document)
{
    if (html_document != NULL) {
        lxb_html_document_destroy(html_document);
    }
}

/* The document node of a parsed document. */
lxb_dom_node_t *nphp_html_document_node(lxb_html_document_t *html_document)
{
    return lxb_dom_interface_node(html_document);
}

/* Parses `input_data` (UTF-8, invalid sequences replaced) as the children
 * of an element named `context_name` in the namespace `context_namespace`
 * (php-src's dom_html_fragment_parsing_algorithm()). Returns the node
 * whose children are the result and puts the document to destroy in
 * `document_out`; NULL on failure. */
lxb_dom_node_t *nphp_html_parse_fragment(const unsigned char *context_name, size_t name_length,
                                         const unsigned char *context_namespace,
                                         size_t namespace_length, int quirks_mode,
                                         const unsigned char *input_data, size_t input_length,
                                         lxb_html_document_t **document_out)
{
    *document_out = NULL;
    lxb_html_document_t *html_document = lxb_html_document_create();
    if (html_document == NULL) {
        return NULL;
    }
    *document_out = html_document;
    switch (quirks_mode) {
        case 1: html_document->dom_document.compat_mode = LXB_DOM_DOCUMENT_CMODE_LIMITED_QUIRKS; break;
        case 2: html_document->dom_document.compat_mode = LXB_DOM_DOCUMENT_CMODE_QUIRKS; break;
        default: html_document->dom_document.compat_mode = LXB_DOM_DOCUMENT_CMODE_NO_QUIRKS; break;
    }
    lxb_dom_element_t *context_element =
        lxb_dom_element_interface_create(&html_document->dom_document);
    if (context_element == NULL) {
        return NULL;
    }
    const lxb_tag_data_t *tag_data = lxb_tag_data_by_name(
        html_document->dom_document.tags, (const lxb_char_t *) context_name, name_length);
    context_element->node.local_name = tag_data == NULL ? LXB_TAG__UNDEF : tag_data->tag_id;
    const lxb_ns_data_t *ns_data = lxb_ns_data_by_link(
        html_document->dom_document.ns, (const lxb_char_t *) context_namespace, namespace_length);
    context_element->node.ns = ns_data == NULL ? LXB_NS__UNDEF : ns_data->ns_id;

    if (lxb_html_document_parse_fragment_chunk_begin(html_document, context_element)
        != LXB_STATUS_OK) {
        return NULL;
    }
    lxb_encoding_decode_t utf8_decode;
    lxb_encoding_decode_init_single(&utf8_decode, lxb_encoding_data(LXB_ENCODING_UTF_8));
    const lxb_char_t *buffer_position = (const lxb_char_t *) input_data;
    const lxb_char_t *buffer_end = buffer_position + input_length;
    const lxb_char_t *last_output = buffer_position;
    while (buffer_position < buffer_end) {
        if (utf8_decode.u.utf_8.need == 0 && *buffer_position < 0x80) {
            buffer_position++;
            continue;
        }
        const lxb_char_t *position_backup = buffer_position;
        lxb_codepoint_t codepoint =
            lxb_encoding_decode_utf_8_single(&utf8_decode, &buffer_position, buffer_end);
        if (codepoint > LXB_ENCODING_MAX_CODEPOINT) {
            if (lxb_html_document_parse_fragment_chunk(html_document, last_output,
                                                       (size_t) (position_backup - last_output))
                    != LXB_STATUS_OK
                || lxb_html_document_parse_fragment_chunk(html_document,
                                                          LXB_ENCODING_REPLACEMENT_BYTES,
                                                          LXB_ENCODING_REPLACEMENT_SIZE)
                       != LXB_STATUS_OK) {
                return NULL;
            }
            last_output = buffer_position;
        }
    }
    if (buffer_position != last_output
        && lxb_html_document_parse_fragment_chunk(html_document, last_output,
                                                  (size_t) (buffer_position - last_output))
               != LXB_STATUS_OK) {
        return NULL;
    }
    return lxb_html_document_parse_fragment_chunk_end(html_document);
}

/* ---- reading the tree ---- */

int nphp_html_node_type(const lxb_dom_node_t *html_node) { return (int) html_node->type; }

lxb_dom_node_t *nphp_html_node_last_child(const lxb_dom_node_t *html_node)
{
    return html_node->last_child;
}

lxb_dom_node_t *nphp_html_node_previous(const lxb_dom_node_t *html_node)
{
    return html_node->prev;
}

size_t nphp_html_node_line(const lxb_dom_node_t *html_node) { return html_node->line; }

/* The namespace of a node: 0 none or other, 1 HTML, 2 SVG, 3 MathML,
 * 4 XLink, 5 XML, 6 XMLNS. */
int nphp_html_node_namespace(const lxb_dom_node_t *html_node)
{
    switch (html_node->ns) {
        case LXB_NS_HTML: return 1;
        case LXB_NS_SVG: return 2;
        case LXB_NS_MATH: return 3;
        case LXB_NS_XLINK: return 4;
        case LXB_NS_XML: return 5;
        case LXB_NS_XMLNS: return 6;
        default: return 0;
    }
}

int nphp_html_node_has_prefix(const lxb_dom_node_t *html_node)
{
    return html_node->prefix != 0;
}

const unsigned char *nphp_html_element_name(lxb_dom_node_t *html_node, size_t *name_length)
{
    return lxb_dom_element_qualified_name(lxb_dom_interface_element(html_node), name_length);
}

/* The last child of a template's contents when `html_node` is a template
 * element: 1 and the child (maybe NULL), else 0. */
int nphp_html_template_last_child(lxb_dom_node_t *html_node, lxb_dom_node_t **last_child)
{
    if (!lxb_html_tree_node_is(html_node, LXB_TAG_TEMPLATE)) {
        return 0;
    }
    lxb_html_template_element_t *template_element = lxb_html_interface_template(html_node);
    *last_child = template_element->content != NULL
                      ? template_element->content->node.last_child
                      : html_node->last_child;
    return 1;
}

lxb_dom_attr_t *nphp_html_element_first_attribute(lxb_dom_node_t *html_node)
{
    return lxb_dom_interface_element(html_node)->first_attr;
}

lxb_dom_attr_t *nphp_html_attribute_next(lxb_dom_attr_t *html_attribute)
{
    return html_attribute->next;
}

lxb_dom_node_t *nphp_html_attribute_node(lxb_dom_attr_t *html_attribute)
{
    return lxb_dom_interface_node(html_attribute);
}

const unsigned char *nphp_html_attribute_name(lxb_dom_attr_t *html_attribute, size_t *name_length)
{
    return lxb_dom_attr_qualified_name(html_attribute, name_length);
}

const unsigned char *nphp_html_attribute_value(lxb_dom_attr_t *html_attribute,
                                               size_t *value_length)
{
    const unsigned char *value_data = lxb_dom_attr_value(html_attribute, value_length);
    if (value_data == NULL) {
        *value_length = 0;
        return (const unsigned char *) "";
    }
    return value_data;
}

/* The data of a text or comment node. */
const unsigned char *nphp_html_character_data(lxb_dom_node_t *html_node, size_t *data_length)
{
    lxb_dom_character_data_t *character_data = lxb_dom_interface_character_data(html_node);
    *data_length = character_data->data.length;
    return character_data->data.data != NULL ? character_data->data.data
                                             : (const unsigned char *) "";
}

const unsigned char *nphp_html_doctype_part(lxb_dom_node_t *html_node, int part_kind,
                                            size_t *part_length)
{
    lxb_dom_document_type_t *document_type = lxb_dom_interface_document_type(html_node);
    const unsigned char *part_data;
    if (part_kind == 0) {
        part_data = lxb_dom_document_type_name(document_type, part_length);
    } else if (part_kind == 1) {
        part_data = lxb_dom_document_type_public_id(document_type, part_length);
    } else {
        part_data = lxb_dom_document_type_system_id(document_type, part_length);
    }
    if (part_data == NULL) {
        *part_length = 0;
        return (const unsigned char *) "";
    }
    return part_data;
}

/* ---- output in a document's encoding ---- */

/* Converts UTF-8 `input_data` (invalid sequences replaced) into the
 * encoding named `encoding_name`, appending the bytes; characters the
 * encoding lacks become "?" (php-src's dom_common_save()). Returns 0 when
 * the encoding is unknown. */
int nphp_html_encode_output(const unsigned char *encoding_name, size_t name_length,
                            const unsigned char *input_data, size_t input_length,
                            nphp_html_append_fn append_bytes, void *append_context)
{
    const lxb_encoding_data_t *encoding_data =
        lxb_encoding_data_by_name((const lxb_char_t *) encoding_name, name_length);
    if (encoding_data == NULL) {
        return 0;
    }
    const lxb_encoding_data_t *decoding_data = lxb_encoding_data(LXB_ENCODING_UTF_8);
    lxb_encoding_decode_t utf8_decode;
    if (encoding_data->encoding == LXB_ENCODING_UTF_8) {
        lxb_encoding_decode_init_single(&utf8_decode, decoding_data);
        const lxb_char_t *buffer_position = input_data;
        const lxb_char_t *buffer_end = input_data + input_length;
        const lxb_char_t *last_output = buffer_position;
        while (buffer_position != buffer_end) {
            const lxb_char_t *position_backup = buffer_position;
            lxb_codepoint_t codepoint =
                lxb_encoding_decode_utf_8_single(&utf8_decode, &buffer_position, buffer_end);
            if (codepoint > LXB_ENCODING_MAX_CODEPOINT) {
                append_bytes(append_context, last_output, (size_t) (position_backup - last_output));
                if (codepoint == LXB_ENCODING_DECODE_CONTINUE) {
                    /* An unfinished sequence at the end: php-src's finish
                     * step gives one replacement character. */
                    append_bytes(append_context, LXB_ENCODING_REPLACEMENT_BYTES,
                                 LXB_ENCODING_REPLACEMENT_SIZE);
                    return 1;
                }
                append_bytes(append_context, LXB_ENCODING_REPLACEMENT_BYTES,
                             LXB_ENCODING_REPLACEMENT_SIZE);
                last_output = buffer_position;
            }
        }
        if (buffer_position != last_output) {
            append_bytes(append_context, last_output, (size_t) (buffer_position - last_output));
        }
        return 1;
    }
    lxb_encoding_encode_t encode;
    lxb_char_t *encoding_output = lexbor_malloc(NPHP_CHUNK_SIZE);
    lxb_codepoint_t *codepoints = lexbor_malloc(NPHP_CHUNK_SIZE * sizeof(lxb_codepoint_t));
    if (encoding_output == NULL || codepoints == NULL) {
        lexbor_free(encoding_output);
        lexbor_free(codepoints);
        return 0;
    }
    (void) lxb_encoding_encode_init(&encode, encoding_data, encoding_output, NPHP_CHUNK_SIZE);
    (void) lxb_encoding_decode_init(&utf8_decode, decoding_data, codepoints, NPHP_CHUNK_SIZE);
    lxb_encoding_encode_replace_set(&encode, (const lxb_char_t *) "?", 1);
    lxb_encoding_decode_replace_set(&utf8_decode, LXB_ENCODING_REPLACEMENT_BUFFER,
                                    LXB_ENCODING_REPLACEMENT_BUFFER_LEN);
    const lxb_char_t *buffer_position = input_data;
    const lxb_char_t *buffer_end = input_data + input_length;
    lxb_status_t decode_status, encode_status;
    do {
        decode_status = lxb_encoding_decode_utf_8(&utf8_decode, &buffer_position, buffer_end);
        const lxb_codepoint_t *codepoints_ref = codepoints;
        const lxb_codepoint_t *codepoints_end =
            codepoints_ref + lxb_encoding_decode_buf_used(&utf8_decode);
        do {
            encode_status = encoding_data->encode(&encode, &codepoints_ref, codepoints_end);
            append_bytes(append_context, encoding_output, lxb_encoding_encode_buf_used(&encode));
            lxb_encoding_encode_buf_used_set(&encode, 0);
        } while (encode_status == LXB_STATUS_SMALL_BUFFER);
        lxb_encoding_decode_buf_used_set(&utf8_decode, 0);
    } while (decode_status == LXB_STATUS_SMALL_BUFFER);
    (void) lxb_encoding_decode_finish(&utf8_decode);
    if (lxb_encoding_decode_buf_used(&utf8_decode)) {
        const lxb_codepoint_t *codepoints_ref = codepoints;
        (void) encoding_data->encode(&encode, &codepoints_ref,
                                     codepoints_ref + lxb_encoding_decode_buf_used(&utf8_decode));
        append_bytes(append_context, encoding_output, lxb_encoding_encode_buf_used(&encode));
        lxb_encoding_encode_buf_used_set(&encode, 0);
    }
    (void) lxb_encoding_encode_finish(&encode);
    if (lxb_encoding_encode_buf_used(&encode)) {
        append_bytes(append_context, encoding_output, lxb_encoding_encode_buf_used(&encode));
    }
    lexbor_free(encoding_output);
    lexbor_free(codepoints);
    return 1;
}
