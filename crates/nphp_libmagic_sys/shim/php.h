/*
 * The parts of PHP's API that php-src's bundled libmagic
 * (ext/fileinfo/libmagic, PHP 8.5.13) uses, written for nphp: memory
 * (emalloc and friends, on malloc), zend_string, the PCRE functions of
 * ext/pcre (on the bundled PCRE2, with php-src's backtrack and recursion
 * limits and a compiled-pattern cache), and streams and file status
 * through callbacks nphp's fileinfo extension sets
 * (nphp_magic_set_host_callbacks()), so files are read through nphp's
 * streams and file access. php_config.h's Linux answers are below.
 */

#ifndef NPHP_MAGIC_PHP_H
#define NPHP_MAGIC_PHP_H

#define HAVE_STDINT_H 1
#define HAVE_INTTYPES_H 1
#define HAVE_UNISTD_H 1
#define HAVE_SYS_TIME_H 1
#define HAVE_UTIME_H 1
#define HAVE_UTIMES 1
#define HAVE_STRNDUP 1
#define HAVE_STRCASESTR 1
#define HAVE_SYS_SYSMACROS_H 1
#define HAVE_STRUCT_TM_TM_GMTOFF 1
#define HAVE_STRUCT_TM_TM_ZONE 1
#define HAVE_DIRENT_H 1
#define HAVE_SYS_WAIT_H 1
#define HAVE_SYS_IOCTL_H 1
#define HAVE_WCHAR_H 1
#define HAVE_WCTYPE_H 1
#define HAVE_MBRTOWC 1
#define HAVE_WCWIDTH 1
#define HAVE_FUNC_ATTRIBUTE_VISIBILITY 1
#define HAVE_GETLINE 1
#define HAVE_STRTOF 1
#define HAVE_MKSTEMP 1
#define HAVE_BYTESWAP_H 1

#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <time.h>
#include <unistd.h>

#ifndef MAXPATHLEN
#define MAXPATHLEN 4096
#endif

#define PHPAPI
#define SUCCESS 0
#define FAILURE -1
#define E_WARNING (1 << 1L)
#define REPORT_ERRORS 8
#define IS_NULL 1
#define IS_LONG 4
#define IS_STRING 6
#define IS_ARRAY 7

#define EXPECTED(condition) __builtin_expect(!!(condition), 1)
#define UNEXPECTED(condition) __builtin_expect(!!(condition), 0)
#define ZEND_ASSERT(condition) ((void) 0)
#define ZEND_SET_ALIGNED(alignment, declaration) declaration __attribute__((__aligned__(alignment)))
#define ZEND_NONSTRING __attribute__((nonstring))
#define ZEND_FALLTHROUGH __attribute__((__fallthrough__))
#define EMPTY_SWITCH_DEFAULT_CASE() default: break;

typedef int64_t zend_long;
typedef uint64_t zend_ulong;
typedef off_t zend_off_t;
typedef struct stat zend_stat_t;

/* Memory: malloc, and a fatal stop when it runs out (as emalloc()). */
void *nphp_magic_allocate(size_t byte_count);
void *nphp_magic_reallocate(void *memory_pointer, size_t byte_count);
#define emalloc(size) nphp_magic_allocate(size)
#define ecalloc(count, size) nphp_magic_allocate_zeroed((count), (size))
#define erealloc(pointer, size) nphp_magic_reallocate((pointer), (size))
#define efree(pointer) free(pointer)
#define estrdup(text) nphp_magic_duplicate_text(text)
#define estrndup(text, length) nphp_magic_duplicate_bytes((text), (length))
#define safe_emalloc(count, size, offset) nphp_magic_allocate((count) * (size) + (offset))
void *nphp_magic_allocate_zeroed(size_t item_count, size_t item_size);
/* The fallible ones return NULL (cdf.c checks), the others stop. */
void *femalloc(size_t byte_count, int is_fallible);
void *safe_femalloc(size_t item_count, size_t item_size, size_t offset, int is_fallible);
void *safe_ferealloc(void *memory_pointer, size_t item_count, size_t item_size, size_t offset, int is_fallible);
char *nphp_magic_duplicate_text(const char *text);
char *nphp_magic_duplicate_bytes(const char *text, size_t text_length);
size_t spprintf(char **output, size_t max_length, const char *format, ...);
size_t vspprintf(char **output, size_t max_length, const char *format, va_list arguments);

/* zend_string */
typedef struct _zend_string {
	size_t len;
	char val[1];
} zend_string;
#define ZSTR_VAL(string) ((string)->val)
#define ZSTR_LEN(string) ((string)->len)
zend_string *zend_string_alloc(size_t length, int persistent);
zend_string *zend_string_init(const char *text, size_t length, int persistent);
void zend_string_release(zend_string *string);
#define zend_string_release_ex(string, persistent) zend_string_release(string)
#define ZSTR_INIT_LITERAL(text, persistent) zend_string_init((text), sizeof(text) - 1, (persistent))
char *zend_str_tolower_dup(const char *text, size_t length);
const char *php_memnstr(const char *haystack, const char *needle, size_t needle_length, const char *end);

/* Warnings: kept for nphp to report after the call. */
void php_error_docref(const char *docref, int error_type, const char *format, ...);
#define zend_error_noreturn(error_type, message) nphp_magic_fatal_error(message)
void nphp_magic_fatal_error(const char *message) __attribute__((noreturn));

/* Times. */
#define php_localtime_r localtime_r
#define php_gmtime_r gmtime_r
#define php_asctime_r asctime_r

/* Streams. */
typedef struct _php_stream php_stream;
typedef struct _php_stream_context php_stream_context;
typedef struct {
	zend_stat_t sb;
} php_stream_statbuf;
typedef struct {
	char d_name[MAXPATHLEN];
	unsigned char d_type;
} php_stream_dirent;
typedef int php_socket_t;
#define PHP_STREAM_AS_FD 1

php_stream *php_stream_open_wrapper(const char *path, const char *mode, int options, char **opened_path);
int php_stream_close(php_stream *stream);
ssize_t php_stream_read(php_stream *stream, char *buffer, size_t byte_count);
ssize_t php_stream_write(php_stream *stream, const char *buffer, size_t byte_count);
char *php_stream_get_line(php_stream *stream, char *buffer, size_t max_length, size_t *returned_length);
int php_stream_stat(php_stream *stream, php_stream_statbuf *status);
int php_stream_stat_path_ex(const char *path, int flags, php_stream_statbuf *status, php_stream_context *context);
int php_stream_cast(php_stream *stream, int cast_kind, void **result, int show_error);
php_stream *php_stream_opendir(const char *path, int options, php_stream_context *context);
php_stream_dirent *php_stream_readdir(php_stream *directory, php_stream_dirent *entry);
int php_stream_closedir(php_stream *directory);
int php_sys_stat(const char *path, zend_stat_t *status);
#define zend_stat(path, status) php_sys_stat((path), (status))
int zend_fstat(int file_descriptor, zend_stat_t *status);
#define VCWD_ACCESS(path, mode) nphp_magic_access_path((path), (mode))
int nphp_magic_access_path(const char *path, int access_mode);

/* The file descriptor libmagic reads a file's end from. */
zend_off_t nphp_magic_seek_descriptor(int file_descriptor, zend_off_t offset, int whence);
ssize_t nphp_magic_read_descriptor(int file_descriptor, void *buffer, size_t byte_count);

/* PCRE (php-src's ext/pcre/php_pcre.h). */
#define PCRE2_CODE_UNIT_WIDTH 8
#include "pcre2.h"
typedef struct _pcre_cache_entry pcre_cache_entry;
pcre_cache_entry *pcre_get_compiled_regex_cache(zend_string *regex);
pcre_cache_entry *pcre_get_compiled_regex_cache_ex(zend_string *regex, int locale_aware);
pcre2_code *php_pcre_pce_re(pcre_cache_entry *cache_entry);
pcre2_match_data *php_pcre_create_match_data(uint32_t capture_count, pcre2_code *compiled_code);
void php_pcre_free_match_data(pcre2_match_data *match_data);
pcre2_match_context *php_pcre_mctx(void);
zend_string *php_pcre_replace_impl(pcre_cache_entry *cache_entry, zend_string *subject_string,
	const char *subject, size_t subject_length, zend_string *replacement, size_t limit, size_t *replace_count);
/* What softmagic.c's FILE_REGEX test needs of php_pcre_match_impl(): the
 * first match's offset and length; 1 for a match, 0 for none, -1 for an
 * error. */
int nphp_pcre_match_first(pcre_cache_entry *cache_entry, const char *subject, size_t subject_length,
	size_t *match_offset, size_t *match_length);

#endif
