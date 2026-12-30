# CDX7 and the C search API

The [C reader](direct.c) is shared by the native program and [search.wasm](search.wasm). The browser and native program both read [domains.cdx](domains.cdx) as-is. The same reader accepts the Fast index built by `make fast` at `.tmp/fast.cdx`. The compiled module has no imports. The included reader is specialized for this Google CrUX snapshot. In particular, `origins()` reports the source count of 1,000,000 as a constant. The distinct name count comes from the file.

## Calling WebAssembly

Create one module instance per database. Call one query at a time. Pointers on wasm32 are unsigned byte offsets into the exported `memory`. Other arguments and return values are 32-bit integers. The following pseudocode shows the order of operations.

```text
module = instantiate(search.wasm)
index = read_bytes(domains.cdx)
p = module.allocate(index.length)
require p != 0
copy index to module.memory at p
rows = module.open_index()
require rows == 986818
release host copy of index

term = utf8("facebook.com")
require term.length <= 8192
copy term to module.memory at module.query_buffer()
n = module.query(term.length, 1, 0, 0, 10)
reply = read_utf8(module.memory, module.response_buffer(), n)
```

Obtain fresh views of linear memory after `allocate` and `open_index`. Either call can grow memory and invalidate an earlier view. The index must stay unchanged after opening. A zero allocation or a zero row count indicates failure. Discard that instance. The checked reader validates the entire file before enabling the fast query path. The checksum detects accidental changes. Verify the [expected hashes](SHA256SUMS) from a trusted copy before using external files.

| Export | Meaning |
| --- | --- |
| `allocate(bytes)` | Reserve the index once. Copy exactly this many bytes into the returned location. |
| `open_index()` | Validate the format and build the in-memory directory. Return the number of distinct names. |
| `directory_size()` | Return the additional table and anchor bytes, excluding the database, stack and I/O buffers. |
| `origins()` | Return the number of original CrUX origins after a successful open. |
| `query_buffer()` | Start of an 8,192-byte input area. Write only the UTF-8 query bytes. |
| `query(length, mode, descending, offset, limit)` | Return the response length in bytes. Use 0 or 1 for the direction, offset 0 through the row count and limit 1 through 100. |
| `response_buffer()` | Start of the 56,000-byte response area. Read only the returned length, before the next call. |

Mode `0` searches prefixes, `1` matches exactly, `2` searches for a substring and `3` matches endings. An empty query browses all names. URL input selects exact search. Leading and trailing `*` shortcuts select the same modes as the original CrUX page. Input names use their stored ASCII spelling, including Punycode.

The response is UTF-8, with tabs between fields and a newline after each successful row. The first line gives total matches, effective mode, normalized query and optional suggested names. The next lines give matching names and their chosen URLs. There is no required NUL terminator. For the example above the bytes are as follows, with escapes shown explicitly.

```text
1\t1\tfacebook.com\n
facebook.com\thttps://www.facebook.com\n
```

An error starts with `error\t` followed by an explanation. Display results as text. The module performs no network access. Opening a returned URL is a separate user action.

Three exports support the standalone page. `accept_block(units)` decodes a block of the HTML transport. Skip this for raw CDX7 bytes. `sample_hits(nonzero_seed)` prepares a batch of up to 1,024 queries using the current index. `time_hits()` runs them, returning the number of hits. The host supplies the timer. These calls share the normal query buffers. Call them consecutively without other queries in between.

For native C, see the pointer-based declarations in [search.h](search.h) and the short file-loading and request routines in [runner.c](runner.c). This program owns one immutable index for its lifetime. Use separate instances or serialize operations when integrating it into a service.

## On-disk layout

The first nine bytes contain the ASCII signature `CDX7`, a little-endian 32-bit row count and an 8-bit stride. [books.h](books.h) uses adaptive binary arithmetic coding for the dictionaries that follow. Its counters start at zero for each build and each open. They are released on return from `open_index`. The record stream uses little-endian bit packing. The writer reverses canonical Huffman codes so that the reader can index a table with the low bits of a word.

| Component | Compact bytes | Fast bytes | Contents |
| --- | ---: | ---: | --- |
| Header and dictionaries | 72,220 | 71,929 | Signature, count, stride, code lengths and spellings |
| Row descriptions | 707,596 | 702,152 | Shared prefix length, fragment count and link flags |
| Name endings | 781,321 | 782,455 | One dictionary ending per row, including an empty option |
| Other name fragments | 2,389,710 | 2,432,334 | First-letter transitions and the rest of the hostname |
| Explicit ports | 2,986 | 2,986 | 1,493 positive 16-bit port numbers |
| Trailer | 12 | 12 | Eight zero bytes for lookahead and a little-endian 32-bit FNV-1a checksum of all preceding bytes |
| **Total** | **3,953,845** | **3,991,868** | The middle four components are interleaved by row and rounded to whole bytes here. |

The compressed header begins with 16 codebooks for row descriptions. Group zero starts each block. Otherwise the group is the previous row's shared length plus one, capped at 15. Primary ending and fragment codebooks follow. Alternative code lengths reuse those spellings for links with `www.` and for final fragments. Two more sets describe the first fragment, one for a single-fragment body and one for longer bodies. Each uses a transition from the previous name's character at the split point, followed by a code specific to the new first letter.

[pack.c](pack.c) gathers common dot endings and fragments up to eight bytes long. It prunes candidate fragments, estimates the bit costs of each spelling and uses dynamic programming to choose the split. [codes.h](codes.h) constructs length-limited canonical Huffman codes. The maximum code lengths are 17 bits for descriptions, 21 for endings, 18 for body fragments and 7 for first-letter transitions. The first lookup uses 8, 10 and 13 bits respectively for descriptions, endings and fragments. Longer codes perform a second lookup in a shared table. This trades an occasional extra read for much smaller tables. The codebooks contain the dictionary strings. Searching needs no training set, downloaded model or external dictionary.

A description decodes to the following integer. The low three bits record the chosen link without repeating a scheme or `www.` string in every row.

```text
(kept_prefix_length << 11) | (fragment_count << 3)
    | (has_port << 2) | (is_http << 1) | uses_www
```

The stream then stores the ending code, optional port, and any fragments. Reconstruct the name by retaining the indicated prefix from the previous name, appending the fragments, then appending the ending. The default scheme is HTTPS. The normalized reference TSV uses bits 0–15 for the port, bit 16 for `www.` and bit 17 for HTTP.

## Seeking and scanning

Compact uses 30,839 anchors, one every 32 names. Fast uses 123,353 anchors, one every 8 names. The anchor tables take 246,712 and 986,824 bytes respectively. The reader builds them while checking spelling, label lengths, order, offsets and stream bounds. Each anchor stores the first six characters of its block's first name as a zero-padded base-40 number in 32 bits, the previous character needed for its first transition in 6 bits, and the bit offset in 26 bits. Block-start rows may keep up to six characters. The anchor provides those bytes without decoding the preceding block.

A two-character directory narrows the binary search over anchors. Exact search checks the candidate block and its boundary. Prefix search looks up both boundaries. Its lower-bound cursor supplies the start of the first page and serves as the starting point for the three alphabetical suggestions. The engine can then advance to nearby names without decoding the same rows again. The full list of names never lives in the reader's memory.

For substring and suffix searches the reader decodes pairs of independent blocks, keeps a bit mask of matches and revisits blocks that contain visible results. During validation it records exact totals for individual characters and up to 2,048 dictionary endings starting with a dot and at most 12 bytes long. For these queries, the reader starts at the end closest to the requested page and stops once it has enough rows. It places the matches in the requested order as it decodes them. Other searches can still visit every name. No approximate membership filter replaces an exact comparison.

## Standalone HTML

[bundle.c](bundle.c) reuses the original page template and embeds the module and database. Both supplied pages convert chunks of up to 24,576 bytes to base 248, excluding NUL, carriage return, the less-than sign and five undefined Windows-1252 byte values. [transport.h](transport.h) restores each block directly into the index allocation. Preserve the file bytes and declared encoding. `make utf8` produces conventional UTF-8 and Base64 versions for environments that transcode HTML.
