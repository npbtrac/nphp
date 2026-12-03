/*
 * The small C API nphp's date extension uses to reach timelib, so the
 * Rust side never depends on timelib's struct layouts: a timelib_time,
 * timelib_rel_time, timelib_tzinfo or timelib_error_container is an
 * opaque pointer, and their fields travel in the flat structs below,
 * which only this file and the Rust bindings define.
 *
 * Where php-src's ext/date/php_date.c reads timelib's internals itself
 * (timezone_transitions_get(), the time zone cache, timezone_initialize()),
 * this file follows it.
 */

#define _GNU_SOURCE 1

#include <pthread.h>
#include <stdlib.h>
#include <string.h>
#include <strings.h>
#include <time.h>

#include "timelib.h"
#include "timelib_private.h"

/* The fields of a timelib_time, except its relative part, its time zone
 * and its abbreviation. */
typedef struct nphp_time_fields {
    int64_t year_number;
    int64_t month_number;
    int64_t day_number;
    int64_t hour_number;
    int64_t minute_number;
    int64_t second_number;
    int64_t microsecond_number;
    int64_t epoch_second;
    int32_t utc_offset;
    int32_t dst_flag;
    uint32_t zone_type;
    uint32_t have_time;
    uint32_t have_date;
    uint32_t have_zone;
    uint32_t have_relative;
    uint32_t have_weeknr_day;
    uint32_t sse_uptodate;
    uint32_t tim_uptodate;
    uint32_t is_localtime;
} nphp_time_fields;

/* The fields of a timelib_rel_time. */
typedef struct nphp_interval_fields {
    int64_t year_number;
    int64_t month_number;
    int64_t day_number;
    int64_t hour_number;
    int64_t minute_number;
    int64_t second_number;
    int64_t microsecond_number;
    int32_t weekday_number;
    int32_t weekday_behavior;
    int32_t first_last_day_of;
    int32_t invert_flag;
    int64_t day_total;
    uint32_t special_type;
    int64_t special_amount;
    uint32_t have_weekday_relative;
    uint32_t have_special_relative;
} nphp_interval_fields;

/* Receives one time zone transition: the context, the timestamp, the
 * offset, whether it is DST and the abbreviation. */
typedef void (*nphp_transition_fn)(void *transition_context, int64_t transition_time,
                                   int32_t utc_offset, int is_dst, const char *zone_abbr);

static void copy_abbr_text(const char *source_text, char *abbr_buffer, size_t buffer_size)
{
    if (buffer_size == 0) {
        return;
    }
    if (source_text == NULL) {
        abbr_buffer[0] = '\0';
        return;
    }
    size_t text_length = strlen(source_text);
    if (text_length >= buffer_size) {
        text_length = buffer_size - 1;
    }
    memcpy(abbr_buffer, source_text, text_length);
    abbr_buffer[text_length] = '\0';
}

/* ---- The time zone cache (php-src's DATEG(tzcache)) ----
 * A parsed time zone is kept for the life of the process, so the
 * pointers handed out never dangle; timelib_time only borrows them.
 * php-src keys the cache by the name as given, and so does this. */

typedef struct nphp_tzinfo_entry {
    char *zone_name;
    timelib_tzinfo *zone_info;
    struct nphp_tzinfo_entry *next_entry;
} nphp_tzinfo_entry;

#define NPHP_TZINFO_BUCKET_COUNT 256

static nphp_tzinfo_entry *tzinfo_bucket_items[NPHP_TZINFO_BUCKET_COUNT];
static pthread_mutex_t tzinfo_cache_lock = PTHREAD_MUTEX_INITIALIZER;

static unsigned int hash_zone_name(const char *zone_name)
{
    unsigned int hash_value = 5381;
    for (const unsigned char *name_byte = (const unsigned char *) zone_name; *name_byte != '\0';
         name_byte++) {
        hash_value = hash_value * 33 + *name_byte;
    }
    return hash_value % NPHP_TZINFO_BUCKET_COUNT;
}

timelib_tzinfo *nphp_find_tzinfo(const char *zone_name)
{
    unsigned int bucket_index = hash_zone_name(zone_name);
    pthread_mutex_lock(&tzinfo_cache_lock);
    for (nphp_tzinfo_entry *cache_entry = tzinfo_bucket_items[bucket_index]; cache_entry != NULL;
         cache_entry = cache_entry->next_entry) {
        if (strcmp(cache_entry->zone_name, zone_name) == 0) {
            timelib_tzinfo *zone_info = cache_entry->zone_info;
            pthread_mutex_unlock(&tzinfo_cache_lock);
            return zone_info;
        }
    }
    int error_code = 0;
    timelib_tzinfo *zone_info = timelib_parse_tzfile(zone_name, timelib_builtin_db(), &error_code);
    if (zone_info != NULL) {
        nphp_tzinfo_entry *new_entry = malloc(sizeof(*new_entry));
        char *name_copy = strdup(zone_name);
        if (new_entry != NULL && name_copy != NULL) {
            new_entry->zone_name = name_copy;
            new_entry->zone_info = zone_info;
            new_entry->next_entry = tzinfo_bucket_items[bucket_index];
            tzinfo_bucket_items[bucket_index] = new_entry;
        } else {
            free(new_entry);
            free(name_copy);
        }
    }
    pthread_mutex_unlock(&tzinfo_cache_lock);
    return zone_info;
}

/* php-src's php_date_parse_tzfile_wrapper(). */
static timelib_tzinfo *find_tzinfo_wrapper(const char *zone_name, const timelib_tzdb *tz_database,
                                           int *error_code)
{
    (void) tz_database;
    (void) error_code;
    return nphp_find_tzinfo(zone_name);
}

/* ---- timelib_time ---- */

void nphp_read_time_fields(const timelib_time *source_time, nphp_time_fields *field_output)
{
    field_output->year_number = source_time->y;
    field_output->month_number = source_time->m;
    field_output->day_number = source_time->d;
    field_output->hour_number = source_time->h;
    field_output->minute_number = source_time->i;
    field_output->second_number = source_time->s;
    field_output->microsecond_number = source_time->us;
    field_output->epoch_second = source_time->sse;
    field_output->utc_offset = source_time->z;
    field_output->dst_flag = source_time->dst;
    field_output->zone_type = source_time->zone_type;
    field_output->have_time = source_time->have_time;
    field_output->have_date = source_time->have_date;
    field_output->have_zone = source_time->have_zone;
    field_output->have_relative = source_time->have_relative;
    field_output->have_weeknr_day = source_time->have_weeknr_day;
    field_output->sse_uptodate = source_time->sse_uptodate;
    field_output->tim_uptodate = source_time->tim_uptodate;
    field_output->is_localtime = source_time->is_localtime;
}

void nphp_write_time_fields(timelib_time *target_time, const nphp_time_fields *field_input)
{
    target_time->y = field_input->year_number;
    target_time->m = field_input->month_number;
    target_time->d = field_input->day_number;
    target_time->h = field_input->hour_number;
    target_time->i = field_input->minute_number;
    target_time->s = field_input->second_number;
    target_time->us = field_input->microsecond_number;
    target_time->sse = field_input->epoch_second;
    target_time->z = field_input->utc_offset;
    target_time->dst = field_input->dst_flag;
    target_time->zone_type = field_input->zone_type;
    target_time->have_time = field_input->have_time;
    target_time->have_date = field_input->have_date;
    target_time->have_zone = field_input->have_zone;
    target_time->have_relative = field_input->have_relative;
    target_time->have_weeknr_day = field_input->have_weeknr_day;
    target_time->sse_uptodate = field_input->sse_uptodate;
    target_time->tim_uptodate = field_input->tim_uptodate;
    target_time->is_localtime = field_input->is_localtime;
}

static void read_rel_fields(const timelib_rel_time *source_rel, nphp_interval_fields *field_output)
{
    field_output->year_number = source_rel->y;
    field_output->month_number = source_rel->m;
    field_output->day_number = source_rel->d;
    field_output->hour_number = source_rel->h;
    field_output->minute_number = source_rel->i;
    field_output->second_number = source_rel->s;
    field_output->microsecond_number = source_rel->us;
    field_output->weekday_number = source_rel->weekday;
    field_output->weekday_behavior = source_rel->weekday_behavior;
    field_output->first_last_day_of = source_rel->first_last_day_of;
    field_output->invert_flag = source_rel->invert;
    field_output->day_total = source_rel->days;
    field_output->special_type = source_rel->special.type;
    field_output->special_amount = source_rel->special.amount;
    field_output->have_weekday_relative = source_rel->have_weekday_relative;
    field_output->have_special_relative = source_rel->have_special_relative;
}

static void write_rel_fields(timelib_rel_time *target_rel, const nphp_interval_fields *field_input)
{
    target_rel->y = field_input->year_number;
    target_rel->m = field_input->month_number;
    target_rel->d = field_input->day_number;
    target_rel->h = field_input->hour_number;
    target_rel->i = field_input->minute_number;
    target_rel->s = field_input->second_number;
    target_rel->us = field_input->microsecond_number;
    target_rel->weekday = field_input->weekday_number;
    target_rel->weekday_behavior = field_input->weekday_behavior;
    target_rel->first_last_day_of = field_input->first_last_day_of;
    target_rel->invert = field_input->invert_flag;
    target_rel->days = field_input->day_total;
    target_rel->special.type = field_input->special_type;
    target_rel->special.amount = field_input->special_amount;
    target_rel->have_weekday_relative = field_input->have_weekday_relative;
    target_rel->have_special_relative = field_input->have_special_relative;
}

void nphp_read_time_relative(const timelib_time *source_time, nphp_interval_fields *field_output)
{
    read_rel_fields(&source_time->relative, field_output);
}

void nphp_write_time_relative(timelib_time *target_time, const nphp_interval_fields *field_input)
{
    write_rel_fields(&target_time->relative, field_input);
}

/* The time's abbreviation (display only), NULL when it has none. */
const char *nphp_read_time_abbr(const timelib_time *source_time)
{
    return source_time->tz_abbr;
}

/* Replaces the abbreviation with a copy of `zone_abbr` (NULL removes it). */
void nphp_write_time_abbr(timelib_time *target_time, const char *zone_abbr)
{
    if (target_time->tz_abbr != NULL) {
        timelib_free(target_time->tz_abbr);
    }
    target_time->tz_abbr = zone_abbr != NULL ? timelib_strdup(zone_abbr) : NULL;
}

timelib_tzinfo *nphp_read_time_zone(const timelib_time *source_time)
{
    return source_time->tz_info;
}

void nphp_write_time_zone(timelib_time *target_time, timelib_tzinfo *zone_info)
{
    target_time->tz_info = zone_info;
}

/* timelib_set_timezone_from_abbr() with the parts of a timelib_abbr_info. */
void nphp_set_timezone_from_abbr(timelib_time *target_time, int64_t utc_offset, int dst_flag,
                                 const char *zone_abbr)
{
    timelib_abbr_info abbr_info;
    abbr_info.utc_offset = utc_offset;
    abbr_info.dst = dst_flag;
    abbr_info.abbr = (char *) zone_abbr;
    timelib_set_timezone_from_abbr(target_time, abbr_info);
}

/* ---- timelib_rel_time ---- */

timelib_rel_time *nphp_create_rel_time(const nphp_interval_fields *field_input)
{
    timelib_rel_time *new_rel = timelib_rel_time_ctor();
    write_rel_fields(new_rel, field_input);
    return new_rel;
}

void nphp_read_rel_time(const timelib_rel_time *source_rel, nphp_interval_fields *field_output)
{
    read_rel_fields(source_rel, field_output);
}

/* ---- Parsing ---- */

/* timelib_strtotime(), or timelib_parse_from_format() when `format_text`
 * (NUL-terminated) isn't NULL, with php-src's time zone lookup. */
timelib_time *nphp_parse_time_text(const char *input_text, size_t input_length,
                                   const char *format_text, timelib_error_container **error_output)
{
    if (format_text != NULL) {
        return timelib_parse_from_format(format_text, input_text, input_length, error_output,
                                         timelib_builtin_db(), find_tzinfo_wrapper);
    }
    return timelib_strtotime(input_text, input_length, error_output, timelib_builtin_db(),
                             find_tzinfo_wrapper);
}

int nphp_count_parse_messages(const timelib_error_container *error_container, int is_warning)
{
    if (error_container == NULL) {
        return 0;
    }
    return is_warning ? error_container->warning_count : error_container->error_count;
}

/* One warning or error: its position and character, and its message. */
const char *nphp_read_parse_message(const timelib_error_container *error_container,
                                    int is_warning, int message_index, int *message_position,
                                    char *message_character)
{
    const timelib_error_message *message_items =
        is_warning ? error_container->warning_messages : error_container->error_messages;
    const timelib_error_message *chosen_message = &message_items[message_index];
    *message_position = chosen_message->position;
    *message_character = chosen_message->character;
    return chosen_message->message;
}

/* php-src's timezone_initialize(): parses a time zone name, abbreviation
 * or offset. Returns 0 on success with the zone's kind and data, 1 when
 * the offset is out of range, 2 for an unknown or bad time zone. */
int nphp_parse_zone_text(const char *zone_text, uint32_t *zone_type, int64_t *utc_offset,
                         int *dst_flag, timelib_tzinfo **zone_info, char *abbr_buffer,
                         size_t buffer_size)
{
    timelib_time dummy_time;
    int parsed_dst = 0;
    int is_not_found = 0;
    const char *text_cursor = zone_text;

    memset(&dummy_time, 0, sizeof(dummy_time));
    dummy_time.z = timelib_parse_zone(&text_cursor, &parsed_dst, &dummy_time, &is_not_found,
                                      timelib_builtin_db(), find_tzinfo_wrapper);
    if ((dummy_time.z >= (100 * 60 * 60)) || (dummy_time.z <= (-100 * 60 * 60))) {
        timelib_free(dummy_time.tz_abbr);
        return 1;
    }
    dummy_time.dst = parsed_dst;
    if (!is_not_found && (*text_cursor != '\0')) {
        timelib_free(dummy_time.tz_abbr);
        return 2;
    }
    if (is_not_found) {
        return 2;
    }
    *zone_type = dummy_time.zone_type;
    *utc_offset = dummy_time.z;
    *dst_flag = dummy_time.dst;
    *zone_info = dummy_time.tz_info;
    copy_abbr_text(dummy_time.tz_abbr, abbr_buffer, buffer_size);
    timelib_free(dummy_time.tz_abbr);
    return 0;
}

/* timelib_strtointerval(): the start, end and period (each may be NULL)
 * and the recurrence count. Returns the error container. */
timelib_error_container *nphp_parse_interval_text(const char *input_text, size_t input_length,
                                                  timelib_time **begin_time,
                                                  timelib_time **end_time, int *has_period,
                                                  nphp_interval_fields *period_fields,
                                                  int *recurrence_count)
{
    timelib_rel_time *period_rel = NULL;
    timelib_error_container *error_container = NULL;
    *begin_time = NULL;
    *end_time = NULL;
    *recurrence_count = 0;
    timelib_strtointerval(input_text, input_length, begin_time, end_time, &period_rel,
                          recurrence_count, &error_container);
    *has_period = period_rel != NULL;
    if (period_rel != NULL) {
        read_rel_fields(period_rel, period_fields);
        timelib_rel_time_dtor(period_rel);
    }
    return error_container;
}

/* ---- Time zones ---- */

const char *nphp_read_tzinfo_name(const timelib_tzinfo *zone_info)
{
    return zone_info->name;
}

/* The zone's location; the comments stay owned by the zone. */
const char *nphp_read_tzinfo_location(const timelib_tzinfo *zone_info, char *country_code,
                                      double *latitude_value, double *longitude_value)
{
    memcpy(country_code, zone_info->location.country_code, 3);
    *latitude_value = zone_info->location.latitude;
    *longitude_value = zone_info->location.longitude;
    return zone_info->location.comments;
}

/* timelib_get_time_zone_info(): the offset at `timestamp_value`. */
void nphp_read_zone_offset(int64_t timestamp_value, timelib_tzinfo *zone_info,
                           int32_t *utc_offset, int *is_dst, int64_t *transition_time,
                           char *abbr_buffer, size_t buffer_size)
{
    timelib_time_offset *zone_offset = timelib_get_time_zone_info(timestamp_value, zone_info);
    *utc_offset = zone_offset->offset;
    *is_dst = (int) zone_offset->is_dst;
    *transition_time = zone_offset->transition_time;
    copy_abbr_text(zone_offset->abbr, abbr_buffer, buffer_size);
    timelib_time_offset_dtor(zone_offset);
}

int nphp_check_timezone_id(const char *zone_name)
{
    return timelib_timezone_id_is_valid(zone_name, timelib_builtin_db());
}

const char *nphp_read_tzdb_version(void)
{
    return timelib_builtin_db()->version;
}

int nphp_count_timezone_ids(void)
{
    int id_count = 0;
    timelib_timezone_identifiers_list(timelib_builtin_db(), &id_count);
    return id_count;
}

/* One identifier of the database, with whether it is in the current
 * list (not only kept for backward compatibility) and its country. */
const char *nphp_read_timezone_id(int id_index, int *is_current, char *country_code)
{
    const timelib_tzdb *tz_database = timelib_builtin_db();
    int id_count = 0;
    const timelib_tzdb_index_entry *index_table =
        timelib_timezone_identifiers_list(tz_database, &id_count);
    unsigned int data_position = index_table[id_index].pos;
    *is_current = tz_database->data[data_position + 4] == '\1';
    country_code[0] = (char) tz_database->data[data_position + 5];
    country_code[1] = (char) tz_database->data[data_position + 6];
    return index_table[id_index].id;
}

/* How many entries timelib's abbreviation table has. */
int nphp_count_abbreviations(void)
{
    const timelib_tz_lookup_table *lookup_table = timelib_timezone_abbreviations_list();
    int entry_count = 0;
    while (lookup_table[entry_count].name != NULL) {
        entry_count++;
    }
    return entry_count;
}

/* One entry of timelib's abbreviation table (the index is below
 * nphp_count_abbreviations()). */
void nphp_read_abbreviation(int entry_index, const char **abbr_name, int *dst_type,
                            double *gmt_offset, const char **full_name)
{
    const timelib_tz_lookup_table *chosen_entry =
        &timelib_timezone_abbreviations_list()[entry_index];
    *abbr_name = chosen_entry->name;
    *dst_type = chosen_entry->type;
    *gmt_offset = chosen_entry->gmtoffset;
    *full_name = chosen_entry->full_tz_name;
}

/* How many years of a zone's POSIX rule timezone_transitions_get() lists
 * at most (two transitions a year). */
#define NPHP_TRANSITION_YEAR_LIMIT 100000

/* php-src's timezone_transitions_get() for a zone given by name: every
 * transition between the two timestamps, through `add_transition`. The
 * "time" of each is formatted by the caller. */
void nphp_collect_transitions(timelib_tzinfo *zone_info, int64_t timestamp_begin,
                              int64_t timestamp_end, int is_begin_minimum,
                              nphp_transition_fn add_transition, void *transition_context)
{
    uint64_t begin_index = 0;
    int is_found = 0;

#define NPHP_ADD_NOMINAL(transition_ts)                                                          \
    add_transition(transition_context, transition_ts, zone_info->type[0].offset,               \
                   zone_info->type[0].isdst,                                                   \
                   &zone_info->timezone_abbr[zone_info->type[0].abbr_idx])
#define NPHP_ADD_INDEXED(trans_index, transition_ts)                                             \
    add_transition(transition_context, transition_ts,                                          \
                   zone_info->type[zone_info->trans_idx[trans_index]].offset,                  \
                   zone_info->type[zone_info->trans_idx[trans_index]].isdst,                   \
                   &zone_info->timezone_abbr[zone_info->type[zone_info->trans_idx[trans_index]] \
                                                 .abbr_idx])
#define NPHP_ADD_BY_TYPE(type_index, transition_ts)                                              \
    add_transition(transition_context, transition_ts, zone_info->type[type_index].offset,      \
                   zone_info->type[type_index].isdst,                                          \
                   &zone_info->timezone_abbr[zone_info->type[type_index].abbr_idx])

    if (is_begin_minimum) {
        NPHP_ADD_NOMINAL(timestamp_begin);
        begin_index = 0;
        is_found = 1;
    } else {
        begin_index = 0;
        is_found = 0;
        if (zone_info->bit64.timecnt > 0) {
            do {
                if (zone_info->trans[begin_index] > timestamp_begin) {
                    if (begin_index > 0) {
                        NPHP_ADD_INDEXED(begin_index - 1, timestamp_begin);
                    } else {
                        NPHP_ADD_NOMINAL(timestamp_begin);
                    }
                    is_found = 1;
                    break;
                }
                begin_index++;
            } while (begin_index < zone_info->bit64.timecnt);
        }
    }

    if (!is_found) {
        if (zone_info->bit64.timecnt > 0) {
            if (zone_info->posix_info && zone_info->posix_info->dst_end) {
                timelib_time_offset *time_offset =
                    timelib_get_time_zone_info(timestamp_begin, zone_info);
                add_transition(transition_context, timestamp_begin, time_offset->offset,
                               (int) time_offset->is_dst, time_offset->abbr);
                timelib_time_offset_dtor(time_offset);
            } else {
                NPHP_ADD_INDEXED(zone_info->bit64.timecnt - 1, timestamp_begin);
            }
        } else {
            NPHP_ADD_NOMINAL(timestamp_begin);
        }
    } else {
        for (uint64_t trans_index = begin_index; trans_index < zone_info->bit64.timecnt;
             ++trans_index) {
            if (zone_info->trans[trans_index] < timestamp_end) {
                NPHP_ADD_INDEXED(trans_index, zone_info->trans[trans_index]);
            } else {
                return;
            }
        }
    }
    if (zone_info->posix_info && zone_info->posix_info->dst_end) {
        timelib_sll start_year, end_year, dummy_month, dummy_day;
        timelib_sll last_transition_ts = zone_info->trans[zone_info->bit64.timecnt - 1];

        timelib_unixtime2date(last_transition_ts, &start_year, &dummy_month, &dummy_day);
        timelib_unixtime2date(timestamp_end, &end_year, &dummy_month, &dummy_day);
        /* PHP walks every year up to the end, which for an end near
         * PHP_INT_MAX runs until memory runs out; nphp stops after
         * NPHP_TRANSITION_YEAR_LIMIT years of rule-based transitions. */
        if (end_year - start_year > NPHP_TRANSITION_YEAR_LIMIT) {
            end_year = start_year + NPHP_TRANSITION_YEAR_LIMIT;
        }

        for (timelib_sll year_number = start_year; year_number <= end_year; year_number++) {
            timelib_posix_transitions year_transitions = {0};

            timelib_get_transitions_for_year(zone_info, year_number, &year_transitions);

            for (size_t transition_index = 0; transition_index < year_transitions.count;
                 transition_index++) {
                if (year_transitions.times[transition_index] <= last_transition_ts) {
                    continue;
                }
                if (year_transitions.times[transition_index] < timestamp_begin) {
                    continue;
                }
                if (year_transitions.times[transition_index] > timestamp_end) {
                    return;
                }
                NPHP_ADD_BY_TYPE(year_transitions.types[transition_index],
                                 year_transitions.times[transition_index]);
            }
        }
    }
#undef NPHP_ADD_NOMINAL
#undef NPHP_ADD_INDEXED
#undef NPHP_ADD_BY_TYPE
}

/* ---- strftime() ---- */

/* php-src's php_strftime(): the C library's strftime() on a struct tm
 * filled from timelib's fields. Returns the length written, 0 when the
 * result is empty or doesn't fit. */
size_t nphp_format_strftime(const char *format_text, const int64_t *tm_field_items,
                            long gmt_offset, const char *zone_abbr, char *output_buffer,
                            size_t buffer_size)
{
    struct tm time_parts;
    memset(&time_parts, 0, sizeof(time_parts));
    time_parts.tm_sec = (int) tm_field_items[0];
    time_parts.tm_min = (int) tm_field_items[1];
    time_parts.tm_hour = (int) tm_field_items[2];
    time_parts.tm_mday = (int) tm_field_items[3];
    time_parts.tm_mon = (int) tm_field_items[4];
    time_parts.tm_year = (int) tm_field_items[5];
    time_parts.tm_wday = (int) tm_field_items[6];
    time_parts.tm_yday = (int) tm_field_items[7];
    time_parts.tm_isdst = (int) tm_field_items[8];
    /* php-src's HAVE_STRUCT_TM_TM_GMTOFF and HAVE_STRUCT_TM_TM_ZONE: glibc
     * and the BSDs have the fields; musl names them through macros under
     * _GNU_SOURCE. */
#if defined(__GLIBC__) || defined(__APPLE__) || defined(__FreeBSD__) || defined(tm_gmtoff)
    time_parts.tm_gmtoff = gmt_offset;
    time_parts.tm_zone = zone_abbr;
#else
    (void) gmt_offset;
    (void) zone_abbr;
#endif
    return strftime(output_buffer, buffer_size, format_text, &time_parts);
}
