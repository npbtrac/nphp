/*
 * php-src's ext/fileinfo/php_libmagic.h (PHP 8.5.13) for nphp: the same
 * definitions for a Unix build, with libmagic's reads of a file's end
 * (FINFO_LSEEK_FUNC, FINFO_READ_FUNC) going to the stream nphp opened.
 */

#ifndef PHP_LIBMAGIC_H
#define PHP_LIBMAGIC_H

#include "php.h"

#define FINFO_LSEEK_FUNC nphp_magic_seek_descriptor
#define FINFO_READ_FUNC nphp_magic_read_descriptor

#ifndef offsetof
#define offsetof(STRUCTURE,FIELD) ((int)((char*)&((STRUCTURE*)0)->FIELD))
#endif

#ifndef UINT32_MAX
# define UINT32_MAX (0xffffffff)
#endif

#ifndef PREG_OFFSET_CAPTURE
# define PREG_OFFSET_CAPTURE                 (1<<8)
#endif

#define abort()	zend_error_noreturn(E_ERROR, "fatal libmagic error")

zend_string* convert_libmagic_pattern(const char *val, size_t len, uint32_t options);

#endif	/* PHP_LIBMAGIC_H */
