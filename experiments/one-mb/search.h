/* The native tester and browser call the same entry points as the original
 * CrUX page. One instance owns one immutable index and serves one query at
 * a time. Lengths are in bytes, never including a terminator. */
#ifndef CDX_SEARCH_H
#define CDX_SEARCH_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
uint8_t *allocate(size_t size);
size_t open_index(void);
size_t directory_size(void);
size_t origins(void);
uint8_t *query_buffer(void);
const uint8_t *response_buffer(void);
size_t query(size_t len, uint32_t mode, bool descending, size_t offset, size_t limit);
#endif
