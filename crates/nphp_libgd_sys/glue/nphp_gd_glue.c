/*
 * nphp's C glue around the bundled libgd: what php-src's ext/gd does in
 * C and Rust can't do directly.
 *
 * - libgd reports problems through an error method that takes a printf
 *   format and a va_list (php-src's php_gd_error_method()); this one
 *   formats the message and hands it to Rust (nphp_gd_report_message()),
 *   which keeps it until the gd function reports it.
 * - imagecreatefromxbm() reads with gdImageCreateFromXbm(), which takes a
 *   FILE*: the file's bytes are read through nphp's streams and given to
 *   it as an in-memory FILE*.
 */
#define _GNU_SOURCE
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>

#include "gd.h"

/* Implemented in Rust (src/lib.rs). */
void nphp_gd_report_message(int priority, const char *message_text);

static void nphp_gd_error_method(int priority, const char *format_text, va_list argument_list)
{
	char fixed_buffer[1024];
	va_list copied_list;
	int message_length;

	va_copy(copied_list, argument_list);
	message_length = vsnprintf(fixed_buffer, sizeof(fixed_buffer), format_text, copied_list);
	va_end(copied_list);
	if (message_length < 0) {
		return;
	}
	if ((size_t) message_length < sizeof(fixed_buffer)) {
		nphp_gd_report_message(priority, fixed_buffer);
		return;
	}
	char *long_buffer = malloc((size_t) message_length + 1);
	if (long_buffer == NULL) {
		return;
	}
	vsnprintf(long_buffer, (size_t) message_length + 1, format_text, argument_list);
	nphp_gd_report_message(priority, long_buffer);
	free(long_buffer);
}

void nphp_gd_install_error_method(void)
{
	gdSetErrorMethod(nphp_gd_error_method);
}

gdImagePtr nphp_gd_create_from_xbm_bytes(const void *file_bytes, size_t byte_count)
{
	FILE *memory_file;
	gdImagePtr new_image;

	if (byte_count == 0) {
		/* fmemopen() refuses an empty buffer; an empty file is no XBM. */
		static char empty_byte = 0;
		memory_file = fmemopen(&empty_byte, 0 + 1, "rb");
		if (memory_file == NULL) {
			return NULL;
		}
		/* Skip the one byte so the file reads as empty. */
		fgetc(memory_file);
	} else {
		memory_file = fmemopen((void *) file_bytes, byte_count, "rb");
		if (memory_file == NULL) {
			return NULL;
		}
	}
	new_image = gdImageCreateFromXbm(memory_file);
	fclose(memory_file);
	return new_image;
}
