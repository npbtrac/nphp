/*
 * The system resolver's DNS query, as php-src's ext/standard/php_dns.h
 * runs it on Linux: res_nsearch() on a fresh resolver state with glibc
 * (HAVE_RES_NSEARCH), res_search() where the C library has no
 * res_nsearch() (musl, HAVE_RES_SEARCH). The answer is parsed in Rust
 * (src/dns_record.rs); only the search goes through C, because
 * struct __res_state's layout is the C library's.
 */

#include <string.h>
#include <netdb.h>
#include <netinet/in.h>
#include <arpa/nameser.h>
#include <resolv.h>

/*
 * Searches `host_name` for records of `record_type` in `record_class` and
 * writes the answer to `answer_buffer`. Returns the answer's length, -1
 * when the search failed (with the resolver's h_errno in `*error_number`)
 * or -2 when the resolver state couldn't be initialized.
 */
int nphp_search_dns_answer(const char *host_name, int record_class, int record_type,
                           unsigned char *answer_buffer, int buffer_length,
                           int *error_number)
{
    int answer_length;

    *error_number = 0;
#if defined(__GLIBC__)
    struct __res_state resolver_state;

    memset(&resolver_state, 0, sizeof(resolver_state));
    if (res_ninit(&resolver_state)) {
        return -2;
    }
    answer_length = res_nsearch(&resolver_state, host_name, record_class, record_type,
                                answer_buffer, buffer_length);
    if (answer_length < 0) {
        *error_number = resolver_state.res_h_errno;
    }
    /* Modern glibc's res_nclose() also frees what php-src's
       php_dns_free_res() frees by hand. */
    res_nclose(&resolver_state);
#else
    answer_length = res_search(host_name, record_class, record_type, answer_buffer,
                               buffer_length);
    if (answer_length < 0) {
        *error_number = h_errno;
    }
#endif
    return answer_length;
}
