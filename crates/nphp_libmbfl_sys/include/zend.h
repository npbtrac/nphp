/*
 * nphp's stand-in for the small part of php-src's Zend headers that
 * libmbfl and php_unicode.c use: zend_string, the request allocator,
 * and a few macros. libmbfl's code is compiled unchanged on top of it.
 *
 * Strings are plain malloc'd blocks with php-src's zend_string layout;
 * `nphp_mb_release_string()` frees them. Allocation failure aborts,
 * like php-src's emalloc() bailing out, except where libmbfl asks for a
 * fallible reallocation (safe_ferealloc(..., true)), which returns NULL.
 */
#ifndef NPHP_ZEND_H
#define NPHP_ZEND_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <limits.h>
#include <sys/types.h>
#include <stdarg.h>

typedef unsigned long zend_ulong;
typedef long zend_long;
typedef unsigned char zend_uchar;

typedef enum {
	SUCCESS = 0,
	FAILURE = -1
} zend_result;

typedef struct _zend_string {
	uint32_t refcount;
	uint32_t type_info;
	zend_ulong h;
	size_t len;
	char val[1];
} zend_string;

#define ZSTR_VAL(zstr) ((zstr)->val)
#define ZSTR_LEN(zstr) ((zstr)->len)
#define ZSTR_H(zstr) ((zstr)->h)
#define _ZSTR_HEADER_SIZE offsetof(zend_string, val)
#define _ZSTR_STRUCT_SIZE(len) (_ZSTR_HEADER_SIZE + (len) + 1)

#define GC_ADD_FLAGS(p, flags) ((void) 0)
#define GC_SET_REFCOUNT(p, count) ((p)->refcount = (count))
#define GC_TYPE_INFO(p) ((p)->type_info)
#define GC_STRING 0
#define IS_STR_VALID_UTF8 0

#define EXPECTED(condition) __builtin_expect(!!(condition), 1)
#define UNEXPECTED(condition) __builtin_expect(!!(condition), 0)
#define ZEND_ASSERT(condition) ((void) 0)
#define ZEND_UNREACHABLE() __builtin_unreachable()
#define EMPTY_SWITCH_DEFAULT_CASE() default: ZEND_UNREACHABLE(); break;
#define ZEND_FALLTHROUGH __attribute__((fallthrough))
#define ZEND_NONSTRING __attribute__((nonstring))
#define ZEND_ATTRIBUTE_UNUSED __attribute__((unused))
#define ZEND_NO_SANITIZE_ADDRESS
#define ZEND_DEBUG 0
#define zend_always_inline inline __attribute__((always_inline))
#define ZEND_EXTERN_MODULE_GLOBALS(module_name)

#ifndef MIN
# define MIN(a, b) (((a) < (b)) ? (a) : (b))
#endif
#ifndef MAX
# define MAX(a, b) (((a) > (b)) ? (a) : (b))
#endif

/* The request allocator: abort when memory runs out, as emalloc() does. */
void *nphp_mb_allocate(size_t size);
void *nphp_mb_reallocate(void *pointer, size_t size);
void *nphp_mb_try_reallocate(void *pointer, size_t nmemb, size_t size, size_t offset);
void nphp_mb_free(void *pointer);

#define ALLOCA_FLAG(name) bool name = true;
#define do_alloca(size, use_heap) ((void) (use_heap), nphp_mb_allocate(size))
#define free_alloca(pointer, use_heap) nphp_mb_free(pointer)

static inline char *estrndup(const char *source, size_t length)
{
	char *copy = (char *) nphp_mb_allocate(length + 1);
	memcpy(copy, source, length);
	copy[length] = '\0';
	return copy;
}

#define emalloc(size) nphp_mb_allocate(size)
#define ecalloc(nmemb, size) memset(nphp_mb_allocate((nmemb) * (size)), 0, (nmemb) * (size))
#define erealloc(pointer, size) nphp_mb_reallocate((pointer), (size))
#define efree(pointer) nphp_mb_free(pointer)
#define safe_emalloc(nmemb, size, offset) nphp_mb_allocate((nmemb) * (size) + (offset))
#define safe_erealloc(pointer, nmemb, size, offset) nphp_mb_reallocate((pointer), (nmemb) * (size) + (offset))
/* php-src's safe_ferealloc(ptr, nmemb, size, offset, fallible). */
#define safe_ferealloc(pointer, nmemb, size, offset, fallible) \
	nphp_mb_try_reallocate((pointer), (nmemb), (size), (offset))

/* php-src's zend_safe_address_guarded(): nmemb * size + offset, aborting
 * on overflow. */
static inline size_t zend_safe_address_guarded(size_t nmemb, size_t size, size_t offset)
{
	size_t product;
	if (__builtin_mul_overflow(nmemb, size, &product) || product + offset < product) {
		abort();
	}
	return product + offset;
}

static inline int zend_ulong_ntz(zend_ulong number)
{
	return number ? __builtin_ctzl(number) : (int) (sizeof(zend_ulong) * 8);
}

/* The one shared empty string; nphp_mb_release_string() never frees it. */
extern zend_string *zend_empty_string;

static inline zend_string *zend_string_alloc(size_t len, bool persistent)
{
	(void) persistent;
	zend_string *ret = (zend_string *) nphp_mb_allocate(_ZSTR_STRUCT_SIZE(len));
	ret->refcount = 1;
	ret->type_info = 0;
	ret->h = 0;
	ret->len = len;
	return ret;
}

static inline zend_string *zend_string_init(const char *str, size_t len, bool persistent)
{
	zend_string *ret = zend_string_alloc(len, persistent);
	memcpy(ZSTR_VAL(ret), str, len);
	ZSTR_VAL(ret)[len] = '\0';
	return ret;
}

#define zend_string_init_fast(str, len) zend_string_init((str), (len), false)
#define ZSTR_EMPTY_ALLOC() zend_empty_string
#define ZSTR_INIT_LITERAL(s, persistent) zend_string_init((s), sizeof(s) - 1, (persistent))

static inline zend_string *zend_string_truncate(zend_string *s, size_t len, bool persistent)
{
	(void) persistent;
	zend_string *ret = (zend_string *) nphp_mb_reallocate(s, _ZSTR_STRUCT_SIZE(len));
	ret->len = len;
	return ret;
}

void nphp_mb_release_string(zend_string *string);
#define zend_string_release(s) nphp_mb_release_string(s)
#define zend_string_release_ex(s, persistent) nphp_mb_release_string(s)
#define zend_string_efree(s) nphp_mb_release_string(s)

#endif /* NPHP_ZEND_H */
