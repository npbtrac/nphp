/*
 * nphp's small C API over libxslt: what Rust can't do by itself (the C
 * variadic error callback, libxml2's thread-local parser "globals", a
 * FILE for the profiler) and the fields of libxslt's structs, so the Rust
 * side never depends on their layout. The error callback follows php-src's
 * xsl_libxslt_error_handler() (ext/xsl/php_xsl.c).
 */

#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <libxml/parser.h>
#include <libxml/tree.h>
#include <libxml/xpathInternals.h>
#include <libxslt/xslt.h>
#include <libxslt/xsltInternals.h>
#include <libxslt/xsltutils.h>
#include <libxslt/transform.h>
#include <libxslt/extensions.h>
#include <libxslt/imports.h>
#include <libexslt/exslt.h>

/* From nphp_libxml2_sys's shim: hands a message to the libxml extension
 * as php_libxml_ctx_error() (1), php_libxml_ctx_warning() (2) or
 * php_libxml_error_handler() (0) does. */
void nphp_libxml_report_text(int message_kind, void *ctx, const char *text);
void nphp_sanitize_parser_globals(int *saved_values);
void nphp_restore_parser_globals(const int *saved_values);

/* php_libxml_ctx_error() with a formatted message. The context is never a
 * parser context here (libxslt's generic error context is NULL), so none
 * is passed on. */
static void nphp_xslt_report_formatted(const char *msg, va_list ap)
{
    char stack_buffer[1024];
    char *text_buffer = stack_buffer;
    va_list ap_copy;
    int text_length;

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
    nphp_libxml_report_text(1, NULL, text_buffer);
    if (text_buffer != stack_buffer) {
        free(text_buffer);
    }
}

/* Reports `msg` with `search` replaced by `replace`, when it holds it. */
static int nphp_xslt_report_replaced(const char *msg, const char *search, const char *replace)
{
    const char *found_at = strstr(msg, search);
    size_t prefix_length, replace_length, rest_length;
    char *text_buffer;

    if (found_at == NULL) {
        return 0;
    }
    prefix_length = (size_t) (found_at - msg);
    replace_length = strlen(replace);
    rest_length = strlen(found_at + strlen(search));
    text_buffer = malloc(prefix_length + replace_length + rest_length + 1);
    if (text_buffer == NULL) {
        return 1;
    }
    memcpy(text_buffer, msg, prefix_length);
    memcpy(text_buffer + prefix_length, replace, replace_length);
    memcpy(text_buffer + prefix_length + replace_length, found_at + strlen(search), rest_length + 1);
    nphp_libxml_report_text(1, NULL, text_buffer);
    free(text_buffer);
    return 1;
}

/* php-src's xsl_libxslt_error_handler(): libxslt's own limits are named
 * after the PHP properties that set them. */
static void nphp_xslt_error_handler(void *ctx, const char *msg, ...)
{
    va_list args;
    (void) ctx;

    va_start(args, msg);
    if (strcmp(msg, "%s") == 0) {
        const char *msg_arg = va_arg(args, const char *);
        if (msg_arg == NULL) {
            msg_arg = "(null)";
        }
        if (!nphp_xslt_report_replaced(msg_arg, "xsltMaxDepth (--maxdepth)", "$maxTemplateDepth")
            && !nphp_xslt_report_replaced(msg_arg, "maxTemplateVars (--maxvars)", "$maxTemplateVars")) {
            nphp_libxml_report_text(1, NULL, msg_arg);
        }
    } else {
        nphp_xslt_report_formatted(msg, args);
    }
    va_end(args);
}

/* php-src's PHP_MINIT_FUNCTION(xsl): EXSLT, the php:function() and
 * php:functionString() extension functions and the error callback. */
void nphp_xslt_initialize(xmlXPathFunction string_function, xmlXPathFunction object_function)
{
    exsltRegisterAll();
    xsltRegisterExtModuleFunction((const xmlChar *) "functionString",
                                  (const xmlChar *) "http://php.net/xsl", string_function);
    xsltRegisterExtModuleFunction((const xmlChar *) "function",
                                  (const xmlChar *) "http://php.net/xsl", object_function);
    xsltSetGenericErrorFunc(NULL, nphp_xslt_error_handler);
}

/* xsltParseStylesheetDoc() with the parser defaults importStylesheet()
 * sets (PHP_LIBXML_SANITIZE_GLOBALS, entities substituted, external DTD
 * attributes and IDs). */
xsltStylesheetPtr nphp_xslt_parse_stylesheet(xmlDocPtr doc)
{
    int saved_values[6];
    xsltStylesheetPtr style;

    nphp_sanitize_parser_globals(saved_values);
    (void) xmlSubstituteEntitiesDefault(1);
    xmlLoadExtDtdDefaultValue = XML_DETECT_IDS | XML_COMPLETE_ATTRS;
    style = xsltParseStylesheetDoc(doc);
    nphp_restore_parser_globals(saved_values);
    return style;
}

xmlDocPtr nphp_xslt_stylesheet_get_document(xsltStylesheetPtr style)
{
    return style == NULL ? NULL : style->doc;
}

void nphp_xslt_context_set_private(xsltTransformContextPtr ctxt, void *private_data)
{
    ctxt->_private = private_data;
}

void nphp_xslt_context_set_options(xsltTransformContextPtr ctxt, int is_xinclude,
                                   long max_template_depth, long max_template_vars)
{
    ctxt->xinclude = is_xinclude;
    ctxt->maxTemplateDepth = (int) max_template_depth;
    ctxt->maxTemplateVars = (int) max_template_vars;
}

/* The user data and main document of the transformation an XPath
 * evaluation runs in (php-src's xsl_ext_fetch_intern() and the check of
 * xsl_proxy_factory()); NULL outside one. */
void *nphp_xslt_parser_get_private(xmlXPathParserContextPtr ctxt)
{
    xsltTransformContextPtr transform_ctxt = xsltXPathGetTransformContext(ctxt);
    return transform_ctxt == NULL ? NULL : transform_ctxt->_private;
}

xmlDocPtr nphp_xslt_parser_get_main_document(xmlXPathParserContextPtr ctxt)
{
    xsltTransformContextPtr transform_ctxt = xsltXPathGetTransformContext(ctxt);
    if (transform_ctxt == NULL || transform_ctxt->document == NULL) {
        return NULL;
    }
    return transform_ctxt->document->doc;
}

/* The document an XPath evaluation's context belongs to. */
xmlDocPtr nphp_xslt_parser_get_context_document(xmlXPathParserContextPtr ctxt)
{
    if (ctxt == NULL || ctxt->context == NULL) {
        return NULL;
    }
    return ctxt->context->doc;
}

/* xsltApplyStylesheetUser() with the profile written to `profile_path`
 * (opened as php-src does with fopen(..., "w")) when it isn't NULL. */
xmlDocPtr nphp_xslt_apply_stylesheet(xsltStylesheetPtr style, xmlDocPtr doc,
                                     xsltTransformContextPtr ctxt, const char *profile_path)
{
    FILE *profile_file = NULL;
    xmlDocPtr result;

    if (profile_path != NULL) {
        profile_file = fopen(profile_path, "w");
    }
    result = xsltApplyStylesheetUser(style, doc, NULL, NULL, profile_file, ctxt);
    if (profile_file != NULL) {
        fclose(profile_file);
    }
    return result;
}
