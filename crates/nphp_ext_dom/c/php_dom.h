/* See compat/php.h. */
#ifndef NPHP_COMPAT_PHP_DOM_H
#define NPHP_COMPAT_PHP_DOM_H

#include <php.h>

bool dom_compare_value(const xmlAttr *attribute, const xmlChar *compared_value);

#endif
