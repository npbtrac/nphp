/*
 * nphp's small C API over libxml2: what Rust can't do by itself (C
 * variadic callbacks, the thread-local "globals" that are macros) and the
 * fields of libxml2's parser structs, so the Rust side never depends on
 * their layout. The error callbacks follow php-src's ext/libxml/libxml.c
 * (php_libxml_ctx_error(), php_libxml_ctx_warning(),
 * php_libxml_error_handler()): they format the message and hand it to
 * the receiver the libxml extension registered.
 */

#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <libxml/parser.h>
#include <libxml/parserInternals.h>
#include <libxml/tree.h>
#include <libxml/xmlerror.h>
#include <libxml/xmlsave.h>
#include <libxml/globals.h>
#include <libxml/HTMLparser.h>
#include <libxml/valid.h>
#include <libxml/xmlschemas.h>
#include <libxml/relaxng.h>
#include <libxml/xpath.h>
#include <libxml/xpathInternals.h>
#include <libxml/uri.h>

/* What the receiver is told about where a message comes from. */
typedef struct {
    /* php-src's php_libxml_error_level: 0 generic, 1 context error, 2
     * context warning. */
    int message_kind;
    /* Whether the message came with a parser context that has an input. */
    int has_input;
    const char *input_filename;
    int input_line;
    int input_column;
} nphp_message_origin;

typedef void (*nphp_message_receiver)(const nphp_message_origin *origin,
                                      const char *message_text,
                                      size_t message_length);

static _Thread_local nphp_message_receiver nphp_active_receiver = NULL;

void nphp_libxml_set_message_receiver(nphp_message_receiver receiver)
{
    nphp_active_receiver = receiver;
}

static void nphp_report_message(int message_kind, void *ctx, const char *msg, va_list ap)
{
    nphp_message_origin origin;
    char stack_buffer[1024];
    char *text_buffer = stack_buffer;
    va_list ap_copy;
    int text_length;

    memset(&origin, 0, sizeof(origin));
    origin.message_kind = message_kind;
    /* The context isn't a parser context for generic messages. */
    if (message_kind != 0 && ctx != NULL) {
        xmlParserCtxtPtr parser = (xmlParserCtxtPtr) ctx;
        if (parser->input != NULL) {
            origin.has_input = 1;
            origin.input_filename = parser->input->filename;
            origin.input_line = parser->input->line;
            origin.input_column = parser->input->col;
        }
    }

    va_copy(ap_copy, ap);
    text_length = vsnprintf(stack_buffer, sizeof(stack_buffer), msg, ap_copy);
    va_end(ap_copy);
    if (text_length < 0) {
        return;
    }
    if ((size_t) text_length >= sizeof(stack_buffer)) {
        text_buffer = malloc((size_t) text_length + 1);
        if (text_buffer == NULL) {
            return;
        }
        va_copy(ap_copy, ap);
        vsnprintf(text_buffer, (size_t) text_length + 1, msg, ap_copy);
        va_end(ap_copy);
    }
    if (nphp_active_receiver != NULL) {
        nphp_active_receiver(&origin, text_buffer, (size_t) text_length);
    }
    if (text_buffer != stack_buffer) {
        free(text_buffer);
    }
}

void nphp_libxml_ctx_error(void *ctx, const char *msg, ...)
{
    va_list ap;
    va_start(ap, msg);
    nphp_report_message(1, ctx, msg, ap);
    va_end(ap);
}

void nphp_libxml_ctx_warning(void *ctx, const char *msg, ...)
{
    va_list ap;
    va_start(ap, msg);
    nphp_report_message(2, ctx, msg, ap);
    va_end(ap);
}

void nphp_libxml_generic_error(void *ctx, const char *msg, ...)
{
    va_list ap;
    va_start(ap, msg);
    nphp_report_message(0, ctx, msg, ap);
    va_end(ap);
}

/* Sends a message as one of the callbacks above would, for messages
 * the Rust side makes itself (php_libxml_ctx_error() called by PHP). */
void nphp_libxml_report_text(int message_kind, void *ctx, const char *text)
{
    switch (message_kind) {
        case 1:
            nphp_libxml_ctx_error(ctx, "%s", text);
            break;
        case 2:
            nphp_libxml_ctx_warning(ctx, "%s", text);
            break;
        default:
            nphp_libxml_generic_error(ctx, "%s", text);
            break;
    }
}

/* Routes libxml2's generic messages to the receiver (php-src's
 * xmlSetGenericErrorFunc(NULL, php_libxml_error_handler)). */
void nphp_libxml_install_generic_handler(int is_installed)
{
    xmlSetGenericErrorFunc(NULL, is_installed ? nphp_libxml_generic_error : NULL);
}

void nphp_xml_free(void *pointer)
{
    if (pointer != NULL) {
        xmlFree(pointer);
    }
}

void *nphp_xml_malloc(size_t byte_count)
{
    return xmlMalloc(byte_count);
}

/* The thread's xmlSaveNoEmptyTags; returns the old value. */
int nphp_set_save_no_empty_tags(int new_value)
{
    int old_value = xmlSaveNoEmptyTags;
    xmlSaveNoEmptyTags = new_value;
    return old_value;
}

/* The thread's xmlIndentTreeOutput; returns the old value. */
int nphp_set_indent_tree_output(int new_value)
{
    int old_value = xmlIndentTreeOutput;
    xmlIndentTreeOutput = new_value;
    return old_value;
}

/* php-src's PHP_LIBXML_SANITIZE_GLOBALS / RESTORE_GLOBALS: the six
 * defaults, saved into (and restored from) an array of six ints. */
void nphp_sanitize_parser_globals(int *saved_values)
{
    saved_values[0] = xmlLoadExtDtdDefaultValue;
    xmlLoadExtDtdDefaultValue = 0;
    saved_values[1] = xmlDoValidityCheckingDefaultValue;
    xmlDoValidityCheckingDefaultValue = 0;
    saved_values[2] = xmlPedanticParserDefault(0);
    saved_values[3] = xmlSubstituteEntitiesDefault(0);
    saved_values[4] = xmlLineNumbersDefault(0);
    saved_values[5] = xmlKeepBlanksDefault(1);
}

void nphp_restore_parser_globals(const int *saved_values)
{
    xmlLoadExtDtdDefaultValue = saved_values[0];
    xmlDoValidityCheckingDefaultValue = saved_values[1];
    (void) xmlPedanticParserDefault(saved_values[2]);
    (void) xmlSubstituteEntitiesDefault(saved_values[3]);
    (void) xmlLineNumbersDefault(saved_values[4]);
    (void) xmlKeepBlanksDefault(saved_values[5]);
}

/* ---- parser contexts ---- */

/* php-src's php_libxml_sanitize_parse_ctxt_options(). */
void nphp_parser_sanitize_options(xmlParserCtxtPtr ctxt)
{
    ctxt->loadsubset = 0;
    ctxt->validate = 0;
    ctxt->pedantic = 0;
    ctxt->replaceEntities = 0;
    ctxt->linenumbers = 0;
    ctxt->keepBlanks = 1;
    ctxt->options = 0;
}

/* The error callbacks PHP's DOM sets on a parser context. */
void nphp_parser_use_php_handlers(xmlParserCtxtPtr ctxt)
{
    ctxt->vctxt.error = nphp_libxml_ctx_error;
    ctxt->vctxt.warning = nphp_libxml_ctx_warning;
    if (ctxt->sax != NULL) {
        ctxt->sax->error = nphp_libxml_ctx_error;
        ctxt->sax->warning = nphp_libxml_ctx_warning;
    }
}

/* The HTML parser's: errors and warnings, no validity callbacks. */
void nphp_parser_use_php_html_handlers(xmlParserCtxtPtr ctxt)
{
    if (ctxt->sax != NULL) {
        ctxt->sax->error = nphp_libxml_ctx_error;
        ctxt->sax->warning = nphp_libxml_ctx_warning;
    }
}

void nphp_parser_set_directory(xmlParserCtxtPtr ctxt, const char *directory_path)
{
    if (ctxt->directory != NULL) {
        xmlFree((char *) ctxt->directory);
    }
    ctxt->directory = (char *) xmlCanonicPath((const xmlChar *) directory_path);
}

const char *nphp_parser_get_directory(xmlParserCtxtPtr ctxt)
{
    return ctxt->directory;
}

int nphp_parser_is_well_formed(xmlParserCtxtPtr ctxt)
{
    return ctxt->wellFormed;
}

int nphp_parser_is_valid(xmlParserCtxtPtr ctxt)
{
    return ctxt->valid;
}

xmlDocPtr nphp_parser_take_document(xmlParserCtxtPtr ctxt)
{
    xmlDocPtr document = ctxt->myDoc;
    ctxt->myDoc = NULL;
    return document;
}

void nphp_parser_set_validity_handlers(xmlParserCtxtPtr ctxt, int is_enabled)
{
    if (is_enabled) {
        ctxt->vctxt.error = nphp_libxml_ctx_error;
        ctxt->vctxt.warning = nphp_libxml_ctx_warning;
    } else {
        ctxt->vctxt.error = NULL;
        ctxt->vctxt.warning = NULL;
    }
}

/* The parser context fields the user entity loader passes to PHP code. */
const char *nphp_parser_get_field(xmlParserCtxtPtr ctxt, int field_index)
{
    if (ctxt == NULL) {
        return NULL;
    }
    switch (field_index) {
        case 0:
            return ctxt->directory;
        case 1:
            return (const char *) ctxt->intSubName;
        case 2:
            return (const char *) ctxt->extSubURI;
        case 3:
            return (const char *) ctxt->extSubSystem;
        default:
            return NULL;
    }
}

void nphp_parser_stop(xmlParserCtxtPtr ctxt)
{
    xmlStopParser(ctxt);
}

/* ---- validation contexts (DOMDocument::validate()) ---- */

xmlValidCtxtPtr nphp_new_php_valid_ctxt(void)
{
    xmlValidCtxtPtr cvp = xmlNewValidCtxt();
    if (cvp == NULL) {
        return NULL;
    }
    cvp->userData = NULL;
    cvp->error = (xmlValidityErrorFunc) nphp_libxml_generic_error;
    cvp->warning = (xmlValidityErrorFunc) nphp_libxml_generic_error;
    return cvp;
}

void nphp_schema_use_php_handlers(xmlSchemaValidCtxtPtr vptr)
{
    xmlSchemaSetValidErrors(vptr, nphp_libxml_generic_error, nphp_libxml_generic_error, vptr);
}

void nphp_schema_parser_use_php_handlers(xmlSchemaParserCtxtPtr parser)
{
    xmlSchemaSetParserErrors(parser, nphp_libxml_generic_error, nphp_libxml_generic_error, parser);
}

void nphp_relaxng_use_php_handlers(xmlRelaxNGValidCtxtPtr vptr)
{
    xmlRelaxNGSetValidErrors(vptr, nphp_libxml_generic_error, nphp_libxml_generic_error, vptr);
}

void nphp_relaxng_parser_use_php_handlers(xmlRelaxNGParserCtxtPtr parser)
{
    xmlRelaxNGSetParserErrors(parser, nphp_libxml_generic_error, nphp_libxml_generic_error, parser);
}

/* ---- XPath contexts ---- */

xmlDocPtr nphp_xpath_get_document(xmlXPathContextPtr ctx)
{
    return ctx->doc;
}

void nphp_xpath_set_node(xmlXPathContextPtr ctx, xmlNodePtr node)
{
    ctx->node = node;
}

void nphp_xpath_set_namespaces(xmlXPathContextPtr ctx, xmlNsPtr *ns_list, int ns_count)
{
    ctx->namespaces = ns_list;
    ctx->nsNr = ns_count;
}

void nphp_xpath_set_user_data(xmlXPathContextPtr ctx, void *user_data)
{
    ctx->userData = user_data;
}

void *nphp_xpath_get_user_data(xmlXPathContextPtr ctx)
{
    return ctx->userData;
}

void nphp_xpath_use_php_handlers(xmlXPathContextPtr ctx)
{
    xmlSetGenericErrorFunc(ctx, nphp_libxml_generic_error);
}

void *nphp_xpath_parser_get_user_data(xmlXPathParserContextPtr ctxt)
{
    return ctxt->context->userData;
}

xmlXPathContextPtr nphp_xpath_parser_get_context(xmlXPathParserContextPtr ctxt)
{
    return ctxt->context;
}

/* valuePop()/valuePush() on an XPath parser context. */
xmlXPathObjectPtr nphp_xpath_pop_value(xmlXPathParserContextPtr ctxt)
{
    return valuePop(ctxt);
}

int nphp_xpath_push_value(xmlXPathParserContextPtr ctxt, xmlXPathObjectPtr value)
{
    return valuePush(ctxt, value);
}

void nphp_xpath_set_error(xmlXPathParserContextPtr ctxt, int error_code)
{
    xmlXPathErr(ctxt, error_code);
}

int nphp_xpath_get_error(xmlXPathParserContextPtr ctxt)
{
    return ctxt->error;
}

int nphp_xpath_get_value_count(xmlXPathParserContextPtr ctxt)
{
    return ctxt->valueNr;
}

/* The parts of an XPath result object. */
int nphp_xpath_object_type(xmlXPathObjectPtr obj)
{
    return obj->type;
}

xmlNodeSetPtr nphp_xpath_object_nodeset(xmlXPathObjectPtr obj)
{
    return obj->nodesetval;
}

int nphp_xpath_object_bool(xmlXPathObjectPtr obj)
{
    return obj->boolval;
}

double nphp_xpath_object_float(xmlXPathObjectPtr obj)
{
    return obj->floatval;
}

const xmlChar *nphp_xpath_object_string(xmlXPathObjectPtr obj)
{
    return obj->stringval;
}

int nphp_nodeset_count(xmlNodeSetPtr set)
{
    return set == NULL ? 0 : set->nodeNr;
}

xmlNodePtr nphp_nodeset_item(xmlNodeSetPtr set, int item_index)
{
    if (set == NULL || item_index < 0 || item_index >= set->nodeNr) {
        return NULL;
    }
    return set->nodeTab[item_index];
}

/* ---- HTML ---- */

htmlParserCtxtPtr nphp_html_create_memory_parser(const char *buffer, int size)
{
    return htmlCreateMemoryParserCtxt(buffer, size);
}

/* ---- the documents' own fields that are bit-fields or macros ---- */

int nphp_get_xml_parse_huge(void)
{
    return XML_PARSE_HUGE;
}

/* ---- dom xpath ---- */

xmlNodePtr nphp_xpath_get_node(xmlXPathContextPtr ctx)
{
    return ctx->node;
}

xmlNsPtr *nphp_xpath_get_namespaces(xmlXPathContextPtr ctx, int *ns_count)
{
    *ns_count = ctx->nsNr;
    return ctx->namespaces;
}

const xmlChar *nphp_xpath_parser_get_function_name(xmlXPathParserContextPtr ctxt)
{
    return ctxt->context->function;
}

const xmlChar *nphp_xpath_parser_get_function_uri(xmlXPathParserContextPtr ctxt)
{
    return ctxt->context->functionURI;
}
