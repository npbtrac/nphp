/*
 * nphp's stand-in for php-src's main/php_compat.h. php-src renames the
 * bundled libgd's symbols (php_gd_gdImageCreate, ...) so they can't clash
 * with a system libgd loaded into the same process; nphp links no other
 * libgd, so the names stay as they are.
 */
#ifndef NPHP_GD_PHP_COMPAT_H
#define NPHP_GD_PHP_COMPAT_H 1

/* php-src's headers bring in <stdint.h> (gd_tga.h relies on it). */
#include <stdint.h>
#endif
