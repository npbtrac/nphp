/* See compat/php.h. */
#ifndef NPHP_COMPAT_NAMESPACE_COMPAT_H
#define NPHP_COMPAT_NAMESPACE_COMPAT_H

#include <php.h>

typedef struct php_dom_ns_magic_token php_dom_ns_magic_token;

extern const php_dom_ns_magic_token *php_dom_ns_is_html_magic_token;

bool php_dom_ns_is_fast(const xmlNode *node, const php_dom_ns_magic_token *magic_token);
bool php_dom_ns_is_html_and_document_is_html(const xmlNode *node);

#endif
