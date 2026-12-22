/* What a request holds when it ends, for dev-docs/06-memory-design.md:
 * every string, array, object, closure and reference PHP 8.5 can still
 * reach, each once, with the bytes PHP's own allocator gave it. One line
 * each: its kind, PHP's bytes, then
 *   text      length, whether it is written in the code
 *   list      elements, room, whether written in the code, value kinds
 *   table     elements, room, whether written in the code, text keys
 *   object    declared properties, whether it has a table of others
 *   closure   variables it took
 *   reference
 * How to build and run it is in the design. It changes nothing it reads. */
#include "php.h"
#include "zend_closures.h"
#include "zend_enum.h"

static HashTable seen_blocks;
static FILE *page_file;

static void visit_value(zval *read_value);

static int mark_block(void *block_address) {
	return zend_hash_index_add_empty_element(&seen_blocks, (zend_ulong) block_address >> 3) != NULL;
}

/* PHP's own memory only: what the engine kept from before the request is
 * not the page's. */
static size_t find_block_size(zend_refcounted *block_header, void *block_start) {
	return (GC_FLAGS(block_header) & GC_PERSISTENT) ? 0 : zend_mem_block_size(block_start);
}

static void visit_text(zend_string *read_text) {
	if (!mark_block(read_text)) return;
	int is_written = ZSTR_IS_INTERNED(read_text) != 0;
	size_t block_size = 0;
	if (is_written) {
		/* Kept with the code: counted by its length, not by the allocator. */
		block_size = ZEND_MM_ALIGNED_SIZE(_ZSTR_STRUCT_SIZE(ZSTR_LEN(read_text)));
	} else {
		block_size = find_block_size((zend_refcounted *) read_text, read_text);
	}
	fprintf(page_file, "text %zu %zu %d\n", block_size, ZSTR_LEN(read_text), is_written);
}

static void visit_table(HashTable *read_table) {
	if (!read_table || !mark_block(read_table)) return;
	int is_written = (GC_FLAGS(read_table) & (GC_IMMUTABLE | GC_PERSISTENT)) != 0;
	int is_list = HT_IS_PACKED(read_table) != 0;
	int has_block = !(HT_FLAGS(read_table) & HASH_FLAG_UNINITIALIZED);
	size_t block_size = sizeof(HashTable);
	uint32_t text_keys = 0, integer_values = 0, float_values = 0, room_count = has_block ? read_table->nTableSize : 0;
	if (has_block) block_size += is_list ? HT_PACKED_SIZE(read_table) : HT_SIZE(read_table);
	zend_string *read_key;
	zval *read_value;
	ZEND_HASH_FOREACH_STR_KEY_VAL(read_table, read_key, read_value) {
		if (read_key) text_keys++;
		if (Z_TYPE_P(read_value) == IS_LONG) integer_values++;
		if (Z_TYPE_P(read_value) == IS_DOUBLE) float_values++;
	} ZEND_HASH_FOREACH_END();
	fprintf(page_file, "%s %zu %u %u %d %u %u %u\n", is_list ? "list" : "table", block_size,
		zend_hash_num_elements(read_table), room_count, is_written, text_keys, integer_values, float_values);
	ZEND_HASH_FOREACH_STR_KEY_VAL(read_table, read_key, read_value) {
		if (read_key) visit_text(read_key);
		visit_value(read_value);
	} ZEND_HASH_FOREACH_END();
}

static void visit_object(zend_object *read_object) {
	if (!mark_block(read_object)) return;
	size_t block_size = find_block_size((zend_refcounted *) read_object, (char *) read_object - read_object->handlers->offset);
	int value_count = 0;
	zval *value_items = NULL;
	HashTable *value_table = read_object->handlers->get_gc
		? read_object->handlers->get_gc(read_object, &value_items, &value_count) : NULL;
	if (read_object->ce == zend_ce_closure) {
		const zend_function *closure_function = zend_get_closure_method_def(read_object);
		int taken_count = 0;
		if (closure_function->type == ZEND_USER_FUNCTION && closure_function->op_array.static_variables) {
			taken_count = zend_hash_num_elements(closure_function->op_array.static_variables);
		}
		fprintf(page_file, "closure %zu %d\n", block_size, taken_count);
	} else {
		fprintf(page_file, "object %zu %d %d\n", block_size, read_object->ce->default_properties_count, read_object->properties != NULL);
	}
	if (read_object->properties) visit_table(read_object->properties);
	if (value_table && value_table != read_object->properties) visit_table(value_table);
	for (int value_index = 0; value_index < value_count; value_index++) {
		visit_value(&value_items[value_index]);
	}
}

static void visit_value(zval *read_value) {
	while (Z_TYPE_P(read_value) == IS_INDIRECT) read_value = Z_INDIRECT_P(read_value);
	switch (Z_TYPE_P(read_value)) {
		case IS_STRING: visit_text(Z_STR_P(read_value)); break;
		case IS_ARRAY: visit_table(Z_ARR_P(read_value)); break;
		case IS_OBJECT: visit_object(Z_OBJ_P(read_value)); break;
		case IS_REFERENCE:
			if (mark_block(Z_REF_P(read_value))) {
				fprintf(page_file, "reference %zu\n", find_block_size((zend_refcounted *) Z_REF_P(read_value), Z_REF_P(read_value)));
			}
			visit_value(Z_REFVAL_P(read_value));
			break;
	}
}

static void visit_function(zend_function *read_function) {
	if (read_function->type != ZEND_USER_FUNCTION || !read_function->op_array.static_variables) return;
	HashTable *static_table = ZEND_MAP_PTR_GET(read_function->op_array.static_variables_ptr);
	if (static_table) visit_table(static_table);
}

void count_page_values(const char *page_path) {
	page_file = fopen(page_path, "w");
	if (!page_file) return;
	fprintf(page_file, "memory %zu %zu\n", zend_memory_usage(false), zend_memory_peak_usage(false));
	zend_hash_init(&seen_blocks, 1 << 16, NULL, NULL, 1);
	visit_table(&EG(symbol_table));
	zend_function *read_function;
	ZEND_HASH_FOREACH_PTR(EG(function_table), read_function) {
		visit_function(read_function);
	} ZEND_HASH_FOREACH_END();
	zend_class_entry *read_class;
	ZEND_HASH_FOREACH_PTR(EG(class_table), read_class) {
		if (read_class->type != ZEND_USER_CLASS) continue;
		ZEND_HASH_FOREACH_PTR(&read_class->function_table, read_function) {
			visit_function(read_function);
		} ZEND_HASH_FOREACH_END();
		zval *static_items = CE_STATIC_MEMBERS(read_class);
		for (int static_index = 0; static_items && static_index < read_class->default_static_members_count; static_index++) {
			visit_value(&static_items[static_index]);
		}
	} ZEND_HASH_FOREACH_END();
	zend_constant *read_constant;
	ZEND_HASH_FOREACH_PTR(EG(zend_constants), read_constant) {
		if (!(ZEND_CONSTANT_FLAGS(read_constant) & CONST_PERSISTENT)) visit_value(&read_constant->value);
	} ZEND_HASH_FOREACH_END();
	for (uint32_t object_index = 1; object_index < EG(objects_store).top; object_index++) {
		zend_object *read_object = EG(objects_store).object_buckets[object_index];
		if (IS_OBJ_VALID(read_object) && !(OBJ_FLAGS(read_object) & IS_OBJ_FREE_CALLED)) visit_object(read_object);
	}
	zend_hash_destroy(&seen_blocks);
	fclose(page_file);
}
