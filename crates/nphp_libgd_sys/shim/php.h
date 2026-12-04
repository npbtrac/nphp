/*
 * nphp's stand-in for php-src's "php.h", for the copy of libgd that
 * php-src bundles (ext/gd/libgd). That copy uses only a few things from
 * PHP: the request allocator (emalloc() and friends, which count towards
 * memory_limit), php_error_docref() for one message, and a few macros.
 * nphp's own allocator functions (glue/nphp_gd_glue.c, on nphp's
 * memory accounting) take their place.
 */
#ifndef NPHP_GD_PHP_H
#define NPHP_GD_PHP_H 1

#include <stddef.h>
#include <stdlib.h>
#include <string.h>
#include <stdbool.h>
#include <limits.h>
#include <stdint.h>
#include <stdio.h>
#include <math.h>
#include <ctype.h>
#include <stdarg.h>
#include <strings.h>

/* Allocation that can't fail: past memory_limit the error is pending
 * (nphp reports PHP's fatal error once the gd function returns), as
 * php-src's delayed out-of-memory error; past the hard limit the process
 * ends, as in php-src. */
void *nphp_gd_allocate(size_t byte_count);
/* php-src's fallible allocation (femalloc): NULL past memory_limit. */
void *nphp_gd_allocate_fallible(size_t byte_count);
void *nphp_gd_reallocate(void *old_pointer, size_t byte_count);
void nphp_gd_release(void *old_pointer);
/* php-src's _safe_emalloc(): nmemb * size + offset, checked for
 * overflow (an overflow ends the process, as php-src's fatal error does). */
void *nphp_gd_allocate_safely(size_t item_count, size_t item_size, size_t extra_size);
void *nphp_gd_allocate_safely_fallible(size_t item_count, size_t item_size, size_t extra_size);
void *nphp_gd_allocate_zeroed(size_t item_count, size_t item_size, int is_fallible);
char *nphp_gd_duplicate_text(const char *source_text);
char *nphp_gd_duplicate_bytes(const char *source_bytes, size_t byte_count);
void nphp_gd_report_warning(const char *message_text);

#define emalloc(size) nphp_gd_allocate(size)
#define ecalloc(nmemb, size) nphp_gd_allocate_zeroed((nmemb), (size), 0)
#define erealloc(ptr, size) nphp_gd_reallocate((ptr), (size))
#define efree(ptr) nphp_gd_release(ptr)
#define estrdup(text) nphp_gd_duplicate_text(text)
#define estrndup(text, length) nphp_gd_duplicate_bytes((text), (length))
#define safe_emalloc(nmemb, size, offset) nphp_gd_allocate_safely((nmemb), (size), (offset))
#define safe_femalloc(nmemb, size, offset, fallible) ((fallible) ? nphp_gd_allocate_safely_fallible((nmemb), (size), (offset)) : nphp_gd_allocate_safely((nmemb), (size), (offset)))
#define femalloc(size, fallible) ((fallible) ? nphp_gd_allocate_fallible(size) : nphp_gd_allocate(size))
#define fecalloc(nmemb, size, fallible) nphp_gd_allocate_zeroed((nmemb), (size), (fallible))
/* Persistent allocations (outside the request) aren't counted. */
#define pemalloc(size, persistent) malloc(size)
#define pefree(ptr, persistent) free(ptr)
#define pestrdup(text, persistent) strdup(text)

/* php-src's vspprintf(): formats into a new emalloc()ed string. */
static inline size_t vspprintf(char **result_pointer, size_t max_length, const char *format_text, va_list argument_list)
{
	va_list copied_list;
	int text_length;

	(void) max_length;
	va_copy(copied_list, argument_list);
	text_length = vsnprintf(NULL, 0, format_text, copied_list);
	va_end(copied_list);
	if (text_length < 0) {
		text_length = 0;
	}
	*result_pointer = nphp_gd_allocate((size_t) text_length + 1);
	vsnprintf(*result_pointer, (size_t) text_length + 1, format_text, argument_list);
	return (size_t) text_length;
}

#define E_ERROR 1
#define E_WARNING 2
#define E_NOTICE 8

/* Only gdkanji.c calls it, which nphp doesn't build. */
#define php_error_docref(docref, type, ...) nphp_gd_report_warning("")

#define ZEND_IGNORE_VALUE(x) ((void) (x))
#if defined(__has_attribute)
# if __has_attribute(fallthrough)
#  define ZEND_FALLTHROUGH __attribute__((fallthrough))
# else
#  define ZEND_FALLTHROUGH ((void) 0)
# endif
#else
# define ZEND_FALLTHROUGH ((void) 0)
#endif

#ifndef MIN
# define MIN(a, b) (((a) < (b)) ? (a) : (b))
#endif
#ifndef MAX
# define MAX(a, b) (((a) > (b)) ? (a) : (b))
#endif

#endif
