/*
 * The PHP API of php.h for libmagic (see there), and the entry points
 * nphp's fileinfo extension calls.
 */

#include "php.h"
#include "php_libmagic.h"
#include "magic.h"

#include <ctype.h>
#include <errno.h>
#include <pthread.h>
#include <setjmp.h>

/* What nphp provides: streams and file status (see magic_host.h). */
struct nphp_magic_host_callbacks {
	void *(*open_stream)(const char *path);
	ssize_t (*read_stream)(void *host_stream, char *buffer, size_t byte_count);
	int (*stat_stream)(void *host_stream, zend_stat_t *status);
	int64_t (*seek_stream)(void *host_stream, int64_t offset, int whence);
	int (*has_descriptor)(void *host_stream);
	void (*close_stream)(void *host_stream);
	int (*stat_path)(const char *path, zend_stat_t *status);
	void *(*open_directory)(const char *path);
	int (*read_directory)(void *host_directory, char *name_buffer, size_t buffer_size);
	void (*close_directory)(void *host_directory);
	void (*report_warning)(const char *message, size_t message_length);
};

static struct nphp_magic_host_callbacks host_callbacks;

void nphp_magic_set_host_callbacks(const struct nphp_magic_host_callbacks *callbacks)
{
	host_callbacks = *callbacks;
}

/* Memory */

/* Each worker thread of a server runs its own libmagic calls, so the
 * state of one call is the calling thread's own. */
static _Thread_local jmp_buf *fatal_jump_target;

void nphp_magic_fatal_error(const char *message)
{
	(void) message;
	if (fatal_jump_target != NULL) {
		longjmp(*fatal_jump_target, 1);
	}
	_Exit(255);
}

void *nphp_magic_allocate(size_t byte_count)
{
	void *memory_pointer = malloc(byte_count ? byte_count : 1);
	if (memory_pointer == NULL) {
		nphp_magic_fatal_error("out of memory");
	}
	return memory_pointer;
}

void *nphp_magic_allocate_zeroed(size_t item_count, size_t item_size)
{
	void *memory_pointer = calloc(item_count ? item_count : 1, item_size ? item_size : 1);
	if (memory_pointer == NULL) {
		nphp_magic_fatal_error("out of memory");
	}
	return memory_pointer;
}

void *nphp_magic_reallocate(void *memory_pointer, size_t byte_count)
{
	void *new_pointer = realloc(memory_pointer, byte_count ? byte_count : 1);
	if (new_pointer == NULL) {
		nphp_magic_fatal_error("out of memory");
	}
	return new_pointer;
}

/* item_count * item_size + offset, or 0 with is_overflow set. */
static size_t compute_safe_size(size_t item_count, size_t item_size, size_t offset, int *is_overflow)
{
	size_t product_size;

	*is_overflow = 0;
	if (__builtin_mul_overflow(item_count, item_size, &product_size)
			|| __builtin_add_overflow(product_size, offset, &product_size)) {
		*is_overflow = 1;
		return 0;
	}
	return product_size;
}

void *femalloc(size_t byte_count, int is_fallible)
{
	void *memory_pointer = malloc(byte_count ? byte_count : 1);
	if (memory_pointer == NULL && !is_fallible) {
		nphp_magic_fatal_error("out of memory");
	}
	return memory_pointer;
}

void *safe_femalloc(size_t item_count, size_t item_size, size_t offset, int is_fallible)
{
	int is_overflow;
	size_t byte_count = compute_safe_size(item_count, item_size, offset, &is_overflow);

	if (is_overflow) {
		if (is_fallible) {
			return NULL;
		}
		nphp_magic_fatal_error("allocation overflow");
	}
	return femalloc(byte_count, is_fallible);
}

void *safe_ferealloc(void *memory_pointer, size_t item_count, size_t item_size, size_t offset, int is_fallible)
{
	int is_overflow;
	size_t byte_count = compute_safe_size(item_count, item_size, offset, &is_overflow);
	void *new_pointer;

	if (is_overflow) {
		if (is_fallible) {
			return NULL;
		}
		nphp_magic_fatal_error("allocation overflow");
	}
	new_pointer = realloc(memory_pointer, byte_count ? byte_count : 1);
	if (new_pointer == NULL && !is_fallible) {
		nphp_magic_fatal_error("out of memory");
	}
	return new_pointer;
}

char *nphp_magic_duplicate_text(const char *text)
{
	return nphp_magic_duplicate_bytes(text, strlen(text));
}

char *nphp_magic_duplicate_bytes(const char *text, size_t text_length)
{
	char *copy_pointer = nphp_magic_allocate(text_length + 1);
	memcpy(copy_pointer, text, text_length);
	copy_pointer[text_length] = '\0';
	return copy_pointer;
}

size_t vspprintf(char **output, size_t max_length, const char *format, va_list arguments)
{
	va_list argument_copy;
	int text_length;

	va_copy(argument_copy, arguments);
	text_length = vsnprintf(NULL, 0, format, argument_copy);
	va_end(argument_copy);
	if (text_length < 0) {
		text_length = 0;
	}
	if (max_length && (size_t) text_length > max_length) {
		text_length = (int) max_length;
	}
	*output = nphp_magic_allocate((size_t) text_length + 1);
	vsnprintf(*output, (size_t) text_length + 1, format, arguments);
	return (size_t) text_length;
}

size_t spprintf(char **output, size_t max_length, const char *format, ...)
{
	va_list arguments;
	size_t text_length;

	va_start(arguments, format);
	text_length = vspprintf(output, max_length, format, arguments);
	va_end(arguments);
	return text_length;
}

/* zend_string */

zend_string *zend_string_alloc(size_t length, int persistent)
{
	zend_string *string = nphp_magic_allocate(offsetof(zend_string, val) + length + 1);
	(void) persistent;
	string->len = length;
	return string;
}

zend_string *zend_string_init(const char *text, size_t length, int persistent)
{
	zend_string *string = zend_string_alloc(length, persistent);
	memcpy(string->val, text, length);
	string->val[length] = '\0';
	return string;
}

void zend_string_release(zend_string *string)
{
	free(string);
}

char *zend_str_tolower_dup(const char *text, size_t length)
{
	char *lower_text = nphp_magic_duplicate_bytes(text, length);
	size_t byte_index;

	for (byte_index = 0; byte_index < length; byte_index++) {
		lower_text[byte_index] = (char) tolower((unsigned char) lower_text[byte_index]);
	}
	return lower_text;
}

const char *php_memnstr(const char *haystack, const char *needle, size_t needle_length, const char *end)
{
	const char *position = haystack;

	if (needle_length == 0) {
		return haystack;
	}
	if (needle_length > (size_t) (end - haystack)) {
		return NULL;
	}
	end -= needle_length;
	while (position <= end) {
		const char *found = memchr(position, *needle, (size_t) (end - position + 1));
		if (found == NULL) {
			return NULL;
		}
		if (memcmp(found, needle, needle_length) == 0) {
			return found;
		}
		position = found + 1;
	}
	return NULL;
}

/* php-src's convert_libmagic_pattern() (ext/fileinfo/php_libmagic.c). */
zend_string* convert_libmagic_pattern(const char *val, size_t len, uint32_t options)
{
	size_t i, j;
	zend_string *t;

	for (i = j = 0; i < len; i++) {
		switch (val[i]) {
			case '~':
				j += 2;
				break;
			case '\0':
				j += 4;
				break;
			default:
				j++;
				break;
		}
	}
	t = zend_string_alloc(j + 4, 0);

	j = 0;
	ZSTR_VAL(t)[j++] = '~';

	for (i = 0; i < len; i++, j++) {
		switch (val[i]) {
			case '~':
				ZSTR_VAL(t)[j++] = '\\';
				ZSTR_VAL(t)[j] = '~';
				break;
			case '\0':
				ZSTR_VAL(t)[j++] = '\\';
				ZSTR_VAL(t)[j++] = 'x';
				ZSTR_VAL(t)[j++] = '0';
				ZSTR_VAL(t)[j] = '0';
				break;
			default:
				ZSTR_VAL(t)[j] = val[i];
				break;
		}
	}
	ZSTR_VAL(t)[j++] = '~';

	if (options & PCRE2_CASELESS)
		ZSTR_VAL(t)[j++] = 'i';

	if (options & PCRE2_MULTILINE)
		ZSTR_VAL(t)[j++] = 'm';

	ZSTR_VAL(t)[j]='\0';
	ZSTR_LEN(t) = j;

	return t;
}

/* Warnings */

void php_error_docref(const char *docref, int error_type, const char *format, ...)
{
	va_list arguments;
	char *message;
	size_t message_length;

	(void) docref;
	(void) error_type;
	va_start(arguments, format);
	message_length = vspprintf(&message, 0, format, arguments);
	va_end(arguments);
	if (host_callbacks.report_warning != NULL) {
		host_callbacks.report_warning(message, message_length);
	}
	free(message);
}

/* PCRE, as php-src's ext/pcre gives it: compiled patterns are cached by
 * their text, and matches run with pcre.backtrack_limit (1000000) and
 * pcre.recursion_limit (100000). */

struct _pcre_cache_entry {
	char *pattern_text;
	size_t pattern_length;
	pcre2_code *compiled_code;
	uint32_t capture_count;
	struct _pcre_cache_entry *next_entry;
};

#define PATTERN_BUCKET_COUNT 1024
/* The cache is shared by every thread: a compiled pattern is read-only
 * once it is in the cache (pcre2_match() may share it), and the buckets
 * change only with pattern_lock held. */
static pcre_cache_entry *pattern_buckets[PATTERN_BUCKET_COUNT];
static pthread_mutex_t pattern_lock = PTHREAD_MUTEX_INITIALIZER;
static pcre2_match_context *match_context;
static pthread_once_t match_context_once = PTHREAD_ONCE_INIT;

static pcre_cache_entry *find_cached_pattern(size_t bucket_index, const char *pattern_text, size_t pattern_length)
{
	pcre_cache_entry *cache_entry;

	for (cache_entry = pattern_buckets[bucket_index]; cache_entry != NULL; cache_entry = cache_entry->next_entry) {
		if (cache_entry->pattern_length == pattern_length
				&& memcmp(cache_entry->pattern_text, pattern_text, pattern_length) == 0) {
			return cache_entry;
		}
	}
	return NULL;
}

static void create_match_context(void)
{
	match_context = pcre2_match_context_create(NULL);
	if (match_context != NULL) {
		pcre2_set_match_limit(match_context, 1000000);
		pcre2_set_depth_limit(match_context, 100000);
	}
}

static size_t hash_pattern(const char *pattern_text, size_t pattern_length)
{
	size_t hash_value = 5381;
	size_t byte_index;

	for (byte_index = 0; byte_index < pattern_length; byte_index++) {
		hash_value = hash_value * 33 + (unsigned char) pattern_text[byte_index];
	}
	return hash_value % PATTERN_BUCKET_COUNT;
}

pcre_cache_entry *pcre_get_compiled_regex_cache_ex(zend_string *regex, int locale_aware)
{
	size_t bucket_index = hash_pattern(ZSTR_VAL(regex), ZSTR_LEN(regex));
	pcre_cache_entry *cache_entry;
	const char *pattern_start, *pattern_end, *modifier;
	uint32_t compile_options = 0;
	int error_number;
	PCRE2_SIZE error_offset;
	pcre2_code *compiled_code;

	(void) locale_aware;
	pthread_mutex_lock(&pattern_lock);
	cache_entry = find_cached_pattern(bucket_index, ZSTR_VAL(regex), ZSTR_LEN(regex));
	pthread_mutex_unlock(&pattern_lock);
	if (cache_entry != NULL) {
		return cache_entry;
	}

	/* "~pattern~flags", as convert_libmagic_pattern() writes it. */
	if (ZSTR_LEN(regex) < 2 || ZSTR_VAL(regex)[0] != '~') {
		php_error_docref(NULL, E_WARNING, "No ending delimiter '~' found");
		return NULL;
	}
	pattern_start = ZSTR_VAL(regex) + 1;
	pattern_end = pattern_start;
	while (pattern_end < ZSTR_VAL(regex) + ZSTR_LEN(regex) && *pattern_end != '~') {
		if (*pattern_end == '\\' && pattern_end + 1 < ZSTR_VAL(regex) + ZSTR_LEN(regex)) {
			pattern_end++;
		}
		pattern_end++;
	}
	if (pattern_end >= ZSTR_VAL(regex) + ZSTR_LEN(regex)) {
		php_error_docref(NULL, E_WARNING, "No ending delimiter '~' found");
		return NULL;
	}
	for (modifier = pattern_end + 1; modifier < ZSTR_VAL(regex) + ZSTR_LEN(regex); modifier++) {
		switch (*modifier) {
			case 'i':
				compile_options |= PCRE2_CASELESS;
				break;
			case 'm':
				compile_options |= PCRE2_MULTILINE;
				break;
			default:
				break;
		}
	}
	compiled_code = pcre2_compile((PCRE2_SPTR) pattern_start, (PCRE2_SIZE) (pattern_end - pattern_start),
		compile_options, &error_number, &error_offset, NULL);
	if (compiled_code == NULL) {
		PCRE2_UCHAR error_text[256];
		pcre2_get_error_message(error_number, error_text, sizeof(error_text));
		php_error_docref(NULL, E_WARNING, "Compilation failed: %s at offset %zu", error_text, (size_t) error_offset);
		return NULL;
	}
	cache_entry = nphp_magic_allocate(sizeof(pcre_cache_entry));
	cache_entry->pattern_text = nphp_magic_duplicate_bytes(ZSTR_VAL(regex), ZSTR_LEN(regex));
	cache_entry->pattern_length = ZSTR_LEN(regex);
	cache_entry->compiled_code = compiled_code;
	pcre2_pattern_info(compiled_code, PCRE2_INFO_CAPTURECOUNT, &cache_entry->capture_count);
	/* Nothing in here can end the call (no allocation), so the lock is
	 * always released. Another thread may have cached the same pattern
	 * meanwhile: its entry is kept and this one is dropped. */
	pthread_mutex_lock(&pattern_lock);
	pcre_cache_entry *cached_entry = find_cached_pattern(bucket_index, ZSTR_VAL(regex), ZSTR_LEN(regex));
	if (cached_entry == NULL) {
		cache_entry->next_entry = pattern_buckets[bucket_index];
		pattern_buckets[bucket_index] = cache_entry;
	}
	pthread_mutex_unlock(&pattern_lock);
	if (cached_entry != NULL) {
		pcre2_code_free(cache_entry->compiled_code);
		free(cache_entry->pattern_text);
		free(cache_entry);
		return cached_entry;
	}
	return cache_entry;
}

pcre_cache_entry *pcre_get_compiled_regex_cache(zend_string *regex)
{
	return pcre_get_compiled_regex_cache_ex(regex, 1);
}

pcre2_code *php_pcre_pce_re(pcre_cache_entry *cache_entry)
{
	return cache_entry->compiled_code;
}

pcre2_match_data *php_pcre_create_match_data(uint32_t capture_count, pcre2_code *compiled_code)
{
	(void) capture_count;
	return pcre2_match_data_create_from_pattern(compiled_code, NULL);
}

void php_pcre_free_match_data(pcre2_match_data *match_data)
{
	pcre2_match_data_free(match_data);
}

pcre2_match_context *php_pcre_mctx(void)
{
	pthread_once(&match_context_once, create_match_context);
	return match_context;
}

int nphp_pcre_match_first(pcre_cache_entry *cache_entry, const char *subject, size_t subject_length,
	size_t *match_offset, size_t *match_length)
{
	pcre2_match_data *match_data = pcre2_match_data_create_from_pattern(cache_entry->compiled_code, NULL);
	int match_count;

	if (match_data == NULL) {
		return -1;
	}
	match_count = pcre2_match(cache_entry->compiled_code, (PCRE2_SPTR) subject, subject_length, 0, 0,
		match_data, php_pcre_mctx());
	if (match_count >= 0) {
		PCRE2_SIZE *offset_vector = pcre2_get_ovector_pointer(match_data);
		*match_offset = offset_vector[0];
		*match_length = offset_vector[1] - offset_vector[0];
		pcre2_match_data_free(match_data);
		return 1;
	}
	pcre2_match_data_free(match_data);
	if (match_count == PCRE2_ERROR_NOMATCH) {
		return 0;
	}
	/* php_pcre_match_impl() warns through pcre_handle_exec_error() only
	 * with preg_last_error(); it returns false (-1 here). */
	return -1;
}

zend_string *php_pcre_replace_impl(pcre_cache_entry *cache_entry, zend_string *subject_string,
	const char *subject, size_t subject_length, zend_string *replacement, size_t limit, size_t *replace_count)
{
	pcre2_match_data *match_data = pcre2_match_data_create_from_pattern(cache_entry->compiled_code, NULL);
	size_t result_capacity = subject_length + 1;
	size_t result_length = 0;
	size_t start_offset = 0;
	char *result_bytes;
	zend_string *result;

	(void) subject_string;
	(void) limit;
	if (match_data == NULL) {
		return NULL;
	}
	result_bytes = nphp_magic_allocate(result_capacity);
	while (start_offset <= subject_length) {
		int match_count = pcre2_match(cache_entry->compiled_code, (PCRE2_SPTR) subject, subject_length,
			start_offset, 0, match_data, php_pcre_mctx());
		PCRE2_SIZE *offset_vector;
		size_t needed_length;

		if (match_count == PCRE2_ERROR_NOMATCH) {
			break;
		}
		if (match_count < 0) {
			free(result_bytes);
			pcre2_match_data_free(match_data);
			return NULL;
		}
		offset_vector = pcre2_get_ovector_pointer(match_data);
		needed_length = result_length + (offset_vector[0] - start_offset) + ZSTR_LEN(replacement) + 1;
		if (needed_length > result_capacity) {
			result_capacity = needed_length + subject_length;
			result_bytes = nphp_magic_reallocate(result_bytes, result_capacity);
		}
		memcpy(result_bytes + result_length, subject + start_offset, offset_vector[0] - start_offset);
		result_length += offset_vector[0] - start_offset;
		memcpy(result_bytes + result_length, ZSTR_VAL(replacement), ZSTR_LEN(replacement));
		result_length += ZSTR_LEN(replacement);
		(*replace_count)++;
		if (offset_vector[1] == offset_vector[0]) {
			if (offset_vector[1] >= subject_length) {
				start_offset = subject_length + 1;
				break;
			}
			if (result_length + 2 > result_capacity) {
				result_capacity = result_length + 2 + subject_length;
				result_bytes = nphp_magic_reallocate(result_bytes, result_capacity);
			}
			result_bytes[result_length++] = subject[offset_vector[1]];
			start_offset = offset_vector[1] + 1;
		} else {
			start_offset = offset_vector[1];
		}
	}
	if (start_offset < subject_length) {
		if (result_length + (subject_length - start_offset) + 1 > result_capacity) {
			result_capacity = result_length + (subject_length - start_offset) + 1;
			result_bytes = nphp_magic_reallocate(result_bytes, result_capacity);
		}
		memcpy(result_bytes + result_length, subject + start_offset, subject_length - start_offset);
		result_length += subject_length - start_offset;
	}
	result = zend_string_init(result_bytes, result_length, 0);
	free(result_bytes);
	pcre2_match_data_free(match_data);
	return result;
}

/* Streams, through nphp's callbacks. */

struct _php_stream {
	void *host_stream;
	int is_directory;
	char *line_buffer;
	size_t line_length;
	size_t line_start;
	int is_line_end;
};

/* The descriptor libmagic gets for a stream that has one: the stream
 * itself is read for it. */
#define STREAM_DESCRIPTOR 0x5f4d4147
static _Thread_local php_stream *descriptor_stream;

php_stream *php_stream_open_wrapper(const char *path, const char *mode, int options, char **opened_path)
{
	void *host_stream;
	php_stream *stream;

	(void) options;
	(void) opened_path;
	if (strchr(mode, 'w') != NULL || host_callbacks.open_stream == NULL) {
		return NULL;
	}
	host_stream = host_callbacks.open_stream(path);
	if (host_stream == NULL) {
		return NULL;
	}
	stream = nphp_magic_allocate_zeroed(1, sizeof(php_stream));
	stream->host_stream = host_stream;
	return stream;
}

/* A stream nphp opened itself (finfo_file(), mime_content_type()). */
php_stream *nphp_magic_wrap_stream(void *host_stream)
{
	php_stream *stream = nphp_magic_allocate_zeroed(1, sizeof(php_stream));
	stream->host_stream = host_stream;
	return stream;
}

void nphp_magic_release_stream(php_stream *stream)
{
	if (descriptor_stream == stream) {
		descriptor_stream = NULL;
	}
	free(stream->line_buffer);
	free(stream);
}

int php_stream_close(php_stream *stream)
{
	if (stream == NULL) {
		return 0;
	}
	if (host_callbacks.close_stream != NULL) {
		host_callbacks.close_stream(stream->host_stream);
	}
	nphp_magic_release_stream(stream);
	return 0;
}

ssize_t php_stream_read(php_stream *stream, char *buffer, size_t byte_count)
{
	size_t read_total = 0;

	while (read_total < byte_count) {
		ssize_t read_count = host_callbacks.read_stream(stream->host_stream, buffer + read_total, byte_count - read_total);
		if (read_count < 0) {
			return read_total ? (ssize_t) read_total : -1;
		}
		if (read_count == 0) {
			break;
		}
		read_total += (size_t) read_count;
	}
	return (ssize_t) read_total;
}

ssize_t php_stream_write(php_stream *stream, const char *buffer, size_t byte_count)
{
	(void) stream;
	(void) buffer;
	(void) byte_count;
	return -1;
}

char *php_stream_get_line(php_stream *stream, char *buffer, size_t max_length, size_t *returned_length)
{
	size_t copied_length = 0;

	if (max_length == 0) {
		return NULL;
	}
	while (copied_length + 1 < max_length) {
		char next_byte;
		ssize_t read_count = host_callbacks.read_stream(stream->host_stream, &next_byte, 1);
		if (read_count <= 0) {
			break;
		}
		buffer[copied_length++] = next_byte;
		if (next_byte == '\n') {
			break;
		}
	}
	if (copied_length == 0) {
		return NULL;
	}
	buffer[copied_length] = '\0';
	if (returned_length != NULL) {
		*returned_length = copied_length;
	}
	return buffer;
}

int php_stream_stat(php_stream *stream, php_stream_statbuf *status)
{
	memset(status, 0, sizeof(*status));
	return host_callbacks.stat_stream(stream->host_stream, &status->sb);
}

int php_stream_stat_path_ex(const char *path, int flags, php_stream_statbuf *status, php_stream_context *context)
{
	(void) flags;
	(void) context;
	memset(status, 0, sizeof(*status));
	return php_sys_stat(path, &status->sb) == 0 ? SUCCESS : FAILURE;
}

int php_stream_cast(php_stream *stream, int cast_kind, void **result, int show_error)
{
	(void) cast_kind;
	(void) show_error;
	if (host_callbacks.has_descriptor == NULL || !host_callbacks.has_descriptor(stream->host_stream)) {
		return FAILURE;
	}
	descriptor_stream = stream;
	*(int *) result = STREAM_DESCRIPTOR;
	return SUCCESS;
}

zend_off_t nphp_magic_seek_descriptor(int file_descriptor, zend_off_t offset, int whence)
{
	if (file_descriptor != STREAM_DESCRIPTOR || descriptor_stream == NULL) {
		errno = EBADF;
		return (zend_off_t) -1;
	}
	return (zend_off_t) host_callbacks.seek_stream(descriptor_stream->host_stream, (int64_t) offset, whence);
}

ssize_t nphp_magic_read_descriptor(int file_descriptor, void *buffer, size_t byte_count)
{
	if (file_descriptor != STREAM_DESCRIPTOR || descriptor_stream == NULL) {
		errno = EBADF;
		return -1;
	}
	return php_stream_read(descriptor_stream, buffer, byte_count);
}

int zend_fstat(int file_descriptor, zend_stat_t *status)
{
	if (file_descriptor != STREAM_DESCRIPTOR || descriptor_stream == NULL) {
		errno = EBADF;
		return -1;
	}
	return host_callbacks.stat_stream(descriptor_stream->host_stream, status) == SUCCESS ? 0 : -1;
}

int php_sys_stat(const char *path, zend_stat_t *status)
{
	if (host_callbacks.stat_path == NULL) {
		return -1;
	}
	memset(status, 0, sizeof(*status));
	return host_callbacks.stat_path(path, status);
}

int nphp_magic_access_path(const char *path, int access_mode)
{
	zend_stat_t status;

	(void) access_mode;
	return php_sys_stat(path, &status);
}

php_stream *php_stream_opendir(const char *path, int options, php_stream_context *context)
{
	void *host_directory;
	php_stream *directory;

	(void) options;
	(void) context;
	if (host_callbacks.open_directory == NULL) {
		return NULL;
	}
	host_directory = host_callbacks.open_directory(path);
	if (host_directory == NULL) {
		return NULL;
	}
	directory = nphp_magic_allocate_zeroed(1, sizeof(php_stream));
	directory->host_stream = host_directory;
	directory->is_directory = 1;
	return directory;
}

php_stream_dirent *php_stream_readdir(php_stream *directory, php_stream_dirent *entry)
{
	if (!host_callbacks.read_directory(directory->host_stream, entry->d_name, sizeof(entry->d_name))) {
		return NULL;
	}
	entry->d_type = 0;
	return entry;
}

int php_stream_closedir(php_stream *directory)
{
	host_callbacks.close_directory(directory->host_stream);
	nphp_magic_release_stream(directory);
	return 0;
}

/* Entry points: libmagic's calls, with a fatal libmagic error ending the
 * call (as php-src's zend_error_noreturn() ends the request) instead of
 * the process. */

#define GUARDED_CALL(failure_value, call_expression) \
	do { \
		jmp_buf jump_target; \
		jmp_buf *previous_target = fatal_jump_target; \
		if (setjmp(jump_target) != 0) { \
			fatal_jump_target = previous_target; \
			return failure_value; \
		} \
		fatal_jump_target = &jump_target; \
		__typeof__(call_expression) call_result = (call_expression); \
		fatal_jump_target = previous_target; \
		return call_result; \
	} while (0)

struct magic_set *nphp_magic_open(int flags)
{
	GUARDED_CALL(NULL, magic_open(flags));
}

/* libmagic's loading keeps state in statics (the type tables filled on
 * the first load, the continuation level of the magic file being parsed),
 * so one thread loads at a time. */
static pthread_mutex_t load_lock = PTHREAD_MUTEX_INITIALIZER;

static int load_magic_guarded(struct magic_set *magic, const char *file_name)
{
	GUARDED_CALL(-1, magic_load(magic, file_name));
}

int nphp_magic_load(struct magic_set *magic, const char *file_name)
{
	int load_result;

	pthread_mutex_lock(&load_lock);
	load_result = load_magic_guarded(magic, file_name);
	pthread_mutex_unlock(&load_lock);
	return load_result;
}

const char *nphp_magic_buffer(struct magic_set *magic, const void *buffer, size_t byte_count)
{
	GUARDED_CALL(NULL, magic_buffer(magic, buffer, byte_count));
}

const char *nphp_magic_stream(struct magic_set *magic, php_stream *stream)
{
	GUARDED_CALL(NULL, magic_stream(magic, stream));
}
