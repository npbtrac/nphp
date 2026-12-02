/*
 * nphp's timelib_config.h: what php-src's ext/date/config0.m4 writes into
 * lib/timelib_config.h (with HAVE_TIMELIB_CONFIG_H), without the Zend
 * parts. php_config.h's HAVE_* settings timelib reads are defined here
 * for the systems nphp builds on, and timelib allocates with the C
 * library where PHP uses its request allocator (emalloc, ...).
 */
#ifndef NPHP_TIMELIB_CONFIG_H
#define NPHP_TIMELIB_CONFIG_H

#include <inttypes.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#ifndef _WIN32
# define HAVE_SYS_TIME_H 1
# define HAVE_UNISTD_H 1
# define HAVE_DIRENT_H 1
#endif
#define HAVE_SYS_TYPES_H 1
#define HAVE_STDINT_H 1
#define HAVE_INT32_T 1
#define HAVE_UINT32_T 1
#define HAVE_STRTOLL 1
#define HAVE_ATOLL 1

#define timelib_malloc  malloc
#define timelib_realloc realloc
#define timelib_calloc  calloc
#define timelib_strdup  strdup
#define timelib_strndup strndup
#define timelib_free    free

#endif
