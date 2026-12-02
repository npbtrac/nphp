/*
 * The small C API nphp's uri extension uses to reach uriparser, so the
 * Rust side never depends on uriparser's struct layouts.
 *
 * It follows php-src's ext/uri/uri_parser_rfc3986.c: a URI keeps its
 * parsed form and, once asked for, its normalized form.
 */

#include <limits.h>
#include <stdlib.h>
#include <string.h>

#include <uriparser/Uri.h>

typedef void (*nphp_append_byte_fn)(void *append_context, const unsigned char *byte_data,
                                    size_t byte_length);

typedef struct nphp_rfc3986_uri {
    UriUriA raw_uri;
    UriUriA normalized_uri;
    int is_normalized_ready;
} nphp_rfc3986_uri;

/* Parse results besides uriparser's own codes. */
#define NPHP_URI_ERROR_OTHER (-1)

static int has_text_range(const UriTextRangeA *text_range)
{
    return text_range->first != NULL && text_range->afterLast != NULL;
}

static size_t read_range_length(const UriTextRangeA *text_range)
{
    return (size_t) (text_range->afterLast - text_range->first);
}

static void append_text_range(const UriTextRangeA *text_range, nphp_append_byte_fn append_byte,
                              void *append_context)
{
    size_t range_length = read_range_length(text_range);
    if (range_length > 0) {
        append_byte(append_context, (const unsigned char *) text_range->first, range_length);
    }
}

/* Parses `input_data`, resolved against `base_uri` when it isn't NULL.
 * Returns the URI, or NULL with uriparser's error code in `error_code`
 * (URI_ERROR_SYNTAX, URI_ERROR_ADDBASE_REL_BASE, ...). */
nphp_rfc3986_uri *nphp_parse_rfc3986_uri(const char *input_data, size_t input_length,
                                         const nphp_rfc3986_uri *base_uri, int *error_code)
{
    UriUriA parsed_uri;
    memset(&parsed_uri, 0, sizeof(parsed_uri));
    int parse_result =
        uriParseSingleUriExMmA(&parsed_uri, input_data, input_data + input_length, NULL, NULL);
    if (parse_result != URI_SUCCESS) {
        *error_code = parse_result;
        uriFreeUriMembersMmA(&parsed_uri, NULL);
        return NULL;
    }
    if (base_uri != NULL) {
        UriUriA resolved_uri;
        memset(&resolved_uri, 0, sizeof(resolved_uri));
        int resolve_result = uriAddBaseUriExMmA(&resolved_uri, &parsed_uri, &base_uri->raw_uri,
                                                URI_RESOLVE_STRICTLY, NULL);
        if (resolve_result != URI_SUCCESS) {
            *error_code = resolve_result;
            uriFreeUriMembersMmA(&parsed_uri, NULL);
            return NULL;
        }
        uriFreeUriMembersMmA(&parsed_uri, NULL);
        parsed_uri = resolved_uri;
    }
    if (uriMakeOwnerMmA(&parsed_uri, NULL) != URI_SUCCESS) {
        *error_code = NPHP_URI_ERROR_OTHER;
        uriFreeUriMembersMmA(&parsed_uri, NULL);
        return NULL;
    }
    nphp_rfc3986_uri *new_uri = calloc(1, sizeof(*new_uri));
    if (new_uri == NULL) {
        *error_code = URI_ERROR_MALLOC;
        uriFreeUriMembersMmA(&parsed_uri, NULL);
        return NULL;
    }
    new_uri->raw_uri = parsed_uri;
    *error_code = URI_SUCCESS;
    return new_uri;
}

/* A copy of the parsed form (the normalized form is made again when
 * needed, since a copy is made to be changed). */
nphp_rfc3986_uri *nphp_clone_rfc3986_uri(const nphp_rfc3986_uri *source_uri)
{
    nphp_rfc3986_uri *new_uri = calloc(1, sizeof(*new_uri));
    if (new_uri == NULL) {
        return NULL;
    }
    if (uriCopyUriMmA(&new_uri->raw_uri, &source_uri->raw_uri, NULL) != URI_SUCCESS) {
        free(new_uri);
        return NULL;
    }
    return new_uri;
}

static void forget_normalized_uri(nphp_rfc3986_uri *target_uri)
{
    if (target_uri->is_normalized_ready) {
        uriFreeUriMembersMmA(&target_uri->normalized_uri, NULL);
        memset(&target_uri->normalized_uri, 0, sizeof(target_uri->normalized_uri));
        target_uri->is_normalized_ready = 0;
    }
}

void nphp_destroy_rfc3986_uri(nphp_rfc3986_uri *target_uri)
{
    if (target_uri == NULL) {
        return;
    }
    uriFreeUriMembersMmA(&target_uri->raw_uri, NULL);
    forget_normalized_uri(target_uri);
    free(target_uri);
}

/* The normalized form, made the first time; NULL when it can't be made. */
static const UriUriA *read_normalized_uri(nphp_rfc3986_uri *source_uri)
{
    if (!source_uri->is_normalized_ready) {
        if (uriCopyUriMmA(&source_uri->normalized_uri, &source_uri->raw_uri, NULL)
            != URI_SUCCESS) {
            memset(&source_uri->normalized_uri, 0, sizeof(source_uri->normalized_uri));
            return NULL;
        }
        if (uriNormalizeSyntaxExMmA(&source_uri->normalized_uri, (unsigned int) -1, NULL)
            != URI_SUCCESS) {
            uriFreeUriMembersMmA(&source_uri->normalized_uri, NULL);
            memset(&source_uri->normalized_uri, 0, sizeof(source_uri->normalized_uri));
            return NULL;
        }
        source_uri->is_normalized_ready = 1;
    }
    return &source_uri->normalized_uri;
}

/* The components, in the order of php_uri_property_name, plus userinfo. */
enum {
    URI_PART_SCHEME = 0,
    URI_PART_USERNAME,
    URI_PART_PASSWORD,
    URI_PART_HOST,
    URI_PART_PORT,
    URI_PART_PATH,
    URI_PART_QUERY,
    URI_PART_FRAGMENT,
    URI_PART_USERINFO
};

/* Reads a component of the parsed form or (with `is_normalized`) the
 * normalized form, as php-src's read handlers do: returns 1 and appends
 * the text, 0 for null, -1 when the normalized form can't be made. The
 * port is appended as its digits. */
int nphp_read_uri_part(nphp_rfc3986_uri *source_uri, int part_kind, int is_normalized,
                       nphp_append_byte_fn append_byte, void *append_context)
{
    const UriUriA *read_uri =
        is_normalized ? read_normalized_uri(source_uri) : &source_uri->raw_uri;
    if (read_uri == NULL) {
        return -1;
    }
    switch (part_kind) {
    case URI_PART_SCHEME:
        if (!has_text_range(&read_uri->scheme)) {
            return 0;
        }
        append_text_range(&read_uri->scheme, append_byte, append_context);
        return 1;
    case URI_PART_USERINFO:
        if (!has_text_range(&read_uri->userInfo)) {
            return 0;
        }
        append_text_range(&read_uri->userInfo, append_byte, append_context);
        return 1;
    case URI_PART_USERNAME:
    case URI_PART_PASSWORD: {
        if (!has_text_range(&read_uri->userInfo)) {
            return 0;
        }
        const char *info_start = read_uri->userInfo.first;
        size_t info_length = read_range_length(&read_uri->userInfo);
        const char *colon_position = memchr(info_start, ':', info_length);
        if (part_kind == URI_PART_USERNAME) {
            size_t name_length =
                colon_position == NULL ? info_length : (size_t) (colon_position - info_start);
            if (name_length > 0) {
                append_byte(append_context, (const unsigned char *) info_start, name_length);
            }
        } else if (colon_position != NULL) {
            size_t password_length = (size_t) (read_uri->userInfo.afterLast - colon_position - 1);
            if (password_length > 0) {
                append_byte(append_context, (const unsigned char *) colon_position + 1,
                            password_length);
            }
        }
        return 1;
    }
    case URI_PART_HOST:
        if (!has_text_range(&read_uri->hostText)) {
            return 0;
        }
        if (read_uri->hostData.ip6 != NULL || read_uri->hostData.ipFuture.first != NULL) {
            append_byte(append_context, (const unsigned char *) "[", 1);
            append_text_range(&read_uri->hostText, append_byte, append_context);
            append_byte(append_context, (const unsigned char *) "]", 1);
        } else {
            append_text_range(&read_uri->hostText, append_byte, append_context);
        }
        return 1;
    case URI_PART_PORT:
        if (!has_text_range(&read_uri->portText) || read_range_length(&read_uri->portText) == 0) {
            return 0;
        }
        append_text_range(&read_uri->portText, append_byte, append_context);
        return 1;
    case URI_PART_PATH:
        if (read_uri->pathHead != NULL) {
            if (read_uri->absolutePath || uriHasHostA(read_uri)) {
                append_byte(append_context, (const unsigned char *) "/", 1);
            }
            for (const UriPathSegmentA *path_segment = read_uri->pathHead; path_segment != NULL;
                 path_segment = path_segment->next) {
                append_text_range(&path_segment->text, append_byte, append_context);
                if (path_segment->next != NULL) {
                    append_byte(append_context, (const unsigned char *) "/", 1);
                }
            }
        } else if (read_uri->absolutePath) {
            append_byte(append_context, (const unsigned char *) "/", 1);
        }
        return 1;
    case URI_PART_QUERY:
        if (!has_text_range(&read_uri->query)) {
            return 0;
        }
        append_text_range(&read_uri->query, append_byte, append_context);
        return 1;
    case URI_PART_FRAGMENT:
        if (!has_text_range(&read_uri->fragment)) {
            return 0;
        }
        append_text_range(&read_uri->fragment, append_byte, append_context);
        return 1;
    default:
        return 0;
    }
}

/* Changes a component of the parsed form with uriparser's setters; a NULL
 * `input_data` removes it. Returns uriparser's result code. */
int nphp_write_uri_part(nphp_rfc3986_uri *target_uri, int part_kind, const char *input_data,
                        size_t input_length)
{
    const char *input_end = input_data == NULL ? NULL : input_data + input_length;
    UriUriA *write_uri = &target_uri->raw_uri;
    forget_normalized_uri(target_uri);
    switch (part_kind) {
    case URI_PART_SCHEME:
        return uriSetSchemeMmA(write_uri, input_data, input_end, NULL);
    case URI_PART_USERINFO:
        return uriSetUserInfoMmA(write_uri, input_data, input_end, NULL);
    case URI_PART_HOST:
        return uriSetHostAutoMmA(write_uri, input_data, input_end, NULL);
    case URI_PART_PORT:
        return uriSetPortTextMmA(write_uri, input_data, input_end, NULL);
    case URI_PART_PATH:
        return uriSetPathMmA(write_uri, input_data, input_end, NULL);
    case URI_PART_QUERY:
        return uriSetQueryMmA(write_uri, input_data, input_end, NULL);
    case URI_PART_FRAGMENT:
        return uriSetFragmentMmA(write_uri, input_data, input_end, NULL);
    default:
        return URI_ERROR_NOT_IMPLEMENTED;
    }
}

/* Recomposes the parsed form or (with `is_normalized`) the normalized
 * form. Returns 1, or 0 when it can't be recomposed. */
int nphp_recompose_rfc3986_uri(nphp_rfc3986_uri *source_uri, int is_normalized,
                               nphp_append_byte_fn append_byte, void *append_context)
{
    const UriUriA *read_uri =
        is_normalized ? read_normalized_uri(source_uri) : &source_uri->raw_uri;
    if (read_uri == NULL) {
        return 0;
    }
    int output_length = 0;
    if (uriToStringCharsRequiredA(read_uri, &output_length) != URI_SUCCESS
        || output_length == INT_MAX) {
        return 0;
    }
    char *output_buffer = malloc((size_t) output_length + 1);
    if (output_buffer == NULL) {
        return 0;
    }
    if (uriToStringA(output_buffer, read_uri, output_length + 1, NULL) != URI_SUCCESS) {
        free(output_buffer);
        return 0;
    }
    append_byte(append_context, (const unsigned char *) output_buffer, (size_t) output_length);
    free(output_buffer);
    return 1;
}
