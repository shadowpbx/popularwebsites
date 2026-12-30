/* Shared limits for the CDX7 encoder and its C/WebAssembly decoder.
 * A change to the wire format requires a new magic value. */
#ifndef DOMAIN_FORMAT_H
#define DOMAIN_FORMAT_H
#define CDX_NAME "CDX7"
#define CDX_MAGIC 0x37584443u
#define ALPH "-.0123456789_abcdefghijklmnopqrstuvwxyz"
#define MAX_NAME 253u
enum {
    MAX_BITS = 18,
    TOKEN_ROOT = 13,
    SHAPE_BITS = 17,
    END_BITS = 21,
    SHAPE_ROOT = 8,
    END_ROOT = 10,
    EXTRA_SLOTS = 30720,
    GROUPS = 16,
    KEY_LEN = 6,
    BLOCK_LIMIT = 32,
    CHARS = sizeof(ALPH),
    GAP_BITS = 7,
    LEAD_EXTRA = 1,
    LEADS = 21504,
    WORDS = 8192,
    TAIL_BYTES = 116736,
    MAX_INPUT = 8192,
    MAX_PAGE = 100
};
#endif
