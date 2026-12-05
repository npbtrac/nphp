/* See compat/php.h. */
#ifndef NPHP_COMPAT_DOMEXCEPTION_H
#define NPHP_COMPAT_DOMEXCEPTION_H

#define NOT_SUPPORTED_ERR 9

void php_dom_throw_error_with_message(int error_code, const char *error_message, bool is_strict);

#endif
