/*
 * The few PHP definitions php-src's adapted lexbor selector engine
 * (lexbor/selectors-adapted/selectors.c, kept unchanged) uses, given by
 * nphp's dom extension (nphp_css_shim.c) instead of the Zend engine.
 */

#ifndef NPHP_COMPAT_PHP_H
#define NPHP_COMPAT_PHP_H

#include <stdbool.h>
#include <stddef.h>
#include <string.h>

#include <libxml/tree.h>

#define ZEND_STRL(text) (text), (sizeof(text) - 1)
#define zend_always_inline inline
#define ZEND_ASSERT(condition) ((void) 0)
#define EMPTY_SWITCH_DEFAULT_CASE() default: break;
#define EXPECTED(condition) (condition)
#define UNEXPECTED(condition) (condition)

static inline char zend_tolower_ascii(char input_char)
{
    return (input_char >= 'A' && input_char <= 'Z') ? (char) (input_char + ('a' - 'A')) : input_char;
}

/* EG(exception): whether a DOMException is waiting (set by
 * php_dom_throw_error_with_message()). */
typedef struct nphp_css_executor_globals {
    const char *exception;
} nphp_css_executor_globals;

extern _Thread_local nphp_css_executor_globals nphp_css_globals;
#define EG(field_name) (nphp_css_globals.field_name)

xmlChar *php_libxml_attr_value(const xmlAttr *attribute, bool *should_free);

#endif
