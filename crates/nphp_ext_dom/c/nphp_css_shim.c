/*
 * nphp's C API over php-src's adapted lexbor selector engine
 * (lexbor/selectors-adapted/selectors.c, which matches CSS selectors on
 * libxml2 nodes), following php-src's ext/dom/parentnode/css_selectors.c,
 * plus the PHP helpers the engine calls (see compat/php.h).
 */

#include <stdio.h>

#include <libxml/parser.h>

#include "lexbor/css/parser.h"
#include "lexbor/selectors-adapted/selectors.h"
#include "namespace_compat.h"
#include "domexception.h"
#include "php_dom.h"

_Thread_local nphp_css_executor_globals nphp_css_globals;

static const char XHTML_NAMESPACE_URI[] = "http://www.w3.org/1999/xhtml";
const php_dom_ns_magic_token *php_dom_ns_is_html_magic_token =
    (const php_dom_ns_magic_token *) XHTML_NAMESPACE_URI;

bool php_dom_ns_is_fast(const xmlNode *node, const php_dom_ns_magic_token *magic_token)
{
    return node->ns != NULL && node->ns->href != NULL
           && xmlStrEqual(node->ns->href, (const xmlChar *) magic_token);
}

bool php_dom_ns_is_html_and_document_is_html(const xmlNode *node)
{
    return node->doc != NULL && node->doc->type == XML_HTML_DOCUMENT_NODE
           && php_dom_ns_is_fast(node, php_dom_ns_is_html_magic_token);
}

void php_dom_throw_error_with_message(int error_code, const char *error_message, bool is_strict)
{
    (void) error_code;
    (void) is_strict;
    nphp_css_globals.exception = error_message;
}

/* php-src's php_libxml_attr_value(). */
xmlChar *php_libxml_attr_value(const xmlAttr *attribute, bool *should_free)
{
    *should_free = false;
    if (attribute->children == NULL) {
        return (xmlChar *) "";
    }
    if (attribute->children->type == XML_TEXT_NODE && attribute->children->next == NULL) {
        return attribute->children->content == NULL ? (xmlChar *) "" : attribute->children->content;
    }
    xmlChar *value_text = xmlNodeGetContent((const xmlNode *) attribute);
    if (value_text == NULL) {
        return (xmlChar *) "";
    }
    *should_free = true;
    return value_text;
}

bool dom_compare_value(const xmlAttr *attribute, const xmlChar *compared_value)
{
    bool should_free;
    xmlChar *attribute_value = php_libxml_attr_value(attribute, &should_free);
    bool is_equal = xmlStrEqual(attribute_value, compared_value);
    if (should_free) {
        xmlFree(attribute_value);
    }
    return is_equal;
}

/* Receives a matching node. */
typedef void (*nphp_css_found_fn)(void *found_context, const xmlNode *found_node);

typedef struct found_relay {
    nphp_css_found_fn found_callback;
    void *found_context;
    int stops_at_first;
    const xmlNode *reference_node;
    int is_matched;
} found_relay;

static lxb_status_t relay_found_node(const xmlNode *found_node, lxb_css_selector_specificity_t spec,
                                     void *relay_context)
{
    (void) spec;
    found_relay *relay = relay_context;
    if (relay->reference_node != NULL) {
        if (found_node == relay->reference_node) {
            relay->is_matched = 1;
            return LXB_STATUS_STOP;
        }
        return LXB_STATUS_OK;
    }
    relay->found_callback(relay->found_context, found_node);
    return relay->stops_at_first ? LXB_STATUS_STOP : LXB_STATUS_OK;
}

/* The outcomes of nphp_css_run(). */
enum {
    NPHP_CSS_OK = 0,
    /* An invalid selector: a "SyntaxError" DOMException with the message. */
    NPHP_CSS_SYNTAX_ERROR = 1,
    /* "contains an unsupported selector" (a ValueError). */
    NPHP_CSS_UNSUPPORTED = 2,
    /* A "NotSupportedError" DOMException with the message. */
    NPHP_CSS_NOT_SUPPORTED = 3,
    /* Out of memory: an "InvalidStateError". */
    NPHP_CSS_FAILURE = 4,
};

/* The kinds of query. */
enum {
    NPHP_CSS_QUERY_FIRST = 0,
    NPHP_CSS_QUERY_ALL = 1,
    NPHP_CSS_MATCHES = 2,
    NPHP_CSS_CLOSEST = 3,
};

static int check_execution_status(lxb_status_t lexbor_status)
{
    if (nphp_css_globals.exception != NULL) {
        return NPHP_CSS_NOT_SUPPORTED;
    }
    if (lexbor_status != LXB_STATUS_OK && lexbor_status != LXB_STATUS_STOP) {
        return NPHP_CSS_UNSUPPORTED;
    }
    return NPHP_CSS_OK;
}

/* Runs a selector query on `root_node` (php-src's
 * dom_parent_node_query_selector(), dom_parent_node_query_selector_all(),
 * dom_element_matches() and dom_element_closest()). The matching nodes go
 * to `found_callback`. The message of an error is copied into
 * `message_out`. */
int nphp_css_run(const xmlNode *root_node, const unsigned char *selector_text,
                 size_t selector_length, int is_quirks_mode, int query_kind,
                 nphp_css_found_fn found_callback, void *found_context, char *message_out,
                 size_t message_capacity)
{
    nphp_css_globals.exception = NULL;
    if (message_capacity > 0) {
        message_out[0] = '\0';
    }
    lxb_css_parser_t css_parser;
    lxb_selectors_t css_selectors;
    memset(&css_parser, 0, sizeof(css_parser));
    memset(&css_selectors, 0, sizeof(css_selectors));
    if (lxb_css_parser_init(&css_parser, NULL) != LXB_STATUS_OK) {
        (void) lxb_css_parser_destroy(&css_parser, false);
        return NPHP_CSS_FAILURE;
    }
    if (lxb_selectors_init(&css_selectors) != LXB_STATUS_OK) {
        lxb_selectors_destroy(&css_selectors);
        (void) lxb_css_parser_destroy(&css_parser, false);
        return NPHP_CSS_FAILURE;
    }
    lxb_selectors_opt_t selector_options = LXB_SELECTORS_OPT_MATCH_FIRST;
    if (is_quirks_mode) {
        selector_options |= LXB_SELECTORS_OPT_QUIRKS_MODE;
    }
    lxb_selectors_opt_set(&css_selectors, selector_options);

    lxb_css_selector_list_t *selector_list =
        lxb_css_selectors_parse(&css_parser, (const lxb_char_t *) selector_text, selector_length);
    int outcome = NPHP_CSS_OK;
    if (selector_list == NULL) {
        size_t message_count = lexbor_array_obj_length(&css_parser.log->messages);
        if (message_count > 0) {
            lxb_css_log_message_t *log_message = lexbor_array_obj_get(&css_parser.log->messages, 0);
            snprintf(message_out, message_capacity, "Invalid selector (%.*s)",
                     (int) log_message->text.length, (const char *) log_message->text.data);
        } else {
            snprintf(message_out, message_capacity, "Invalid selector");
        }
        outcome = NPHP_CSS_SYNTAX_ERROR;
    } else {
        found_relay relay;
        relay.found_callback = found_callback;
        relay.found_context = found_context;
        relay.stops_at_first = query_kind == NPHP_CSS_QUERY_FIRST;
        relay.reference_node = NULL;
        relay.is_matched = 0;
        if (query_kind == NPHP_CSS_QUERY_FIRST || query_kind == NPHP_CSS_QUERY_ALL) {
            lxb_status_t lexbor_status = lxb_selectors_find(&css_selectors, root_node,
                                                            selector_list, relay_found_node, &relay);
            outcome = check_execution_status(lexbor_status);
        } else if (query_kind == NPHP_CSS_MATCHES) {
            relay.reference_node = root_node;
            lxb_status_t lexbor_status = lxb_selectors_match_node(
                &css_selectors, root_node, selector_list, relay_found_node, &relay);
            outcome = check_execution_status(lexbor_status);
            if (outcome == NPHP_CSS_OK && relay.is_matched) {
                found_callback(found_context, root_node);
            }
        } else {
            const xmlNode *current_node = root_node;
            while (current_node != NULL) {
                relay.reference_node = current_node;
                relay.is_matched = 0;
                lxb_status_t lexbor_status = lxb_selectors_match_node(
                    &css_selectors, current_node, selector_list, relay_found_node, &relay);
                outcome = check_execution_status(lexbor_status);
                if (outcome != NPHP_CSS_OK) {
                    break;
                }
                if (relay.is_matched) {
                    found_callback(found_context, current_node);
                    break;
                }
                current_node = current_node->parent;
            }
        }
        if (outcome == NPHP_CSS_NOT_SUPPORTED) {
            snprintf(message_out, message_capacity, "%s", nphp_css_globals.exception);
        }
    }
    lxb_css_selector_list_destroy_memory(selector_list);
    lxb_selectors_destroy(&css_selectors);
    (void) lxb_css_parser_destroy(&css_parser, false);
    nphp_css_globals.exception = NULL;
    return outcome;
}

/* Whether a parse was well-formed for namespaces too (php-src reads
 * parser->wellFormed and parser->nsWellFormed). */
int nphp_dom_parser_is_ns_well_formed(xmlParserCtxtPtr parser_context)
{
    return parser_context->wellFormed && parser_context->nsWellFormed;
}
