/* Reuse the Google CrUX interface, replacing its data, engine and the
 * browser upload step. This file is only needed when rebuilding the HTML. */
#include "rows.h"
#include "transport.h"
#include <iconv.h>

static void emit_block(FILE *out, const uint8_t *payload, size_t n) {
    uint8_t map[RADIX], *p;
    uint8_t buf[CHUNK * 2 + 3];
    unsigned used = 0;
    for (unsigned c = 0; c < 256; c++)
        if (allowed(c))
            map[used++] = c;
    require(used == RADIX, "bad transport alphabet");
    p = buf + sizeof(buf);
    /* Change radix one byte at a time. Between steps the state is in
     * [BASE, BASE*248). Store three leading digits so each block stands alone. */
    unsigned state = BASE;
    while (n) {
        while (state >= (BASE >> 8) * RADIX) {
            *--p = map[state % RADIX];
            state /= RADIX;
        }
        state = (state << 8) | payload[--n];
    }
    for (unsigned j = 0; j < 3; j++) {
        *--p = map[state % RADIX];
        state /= RADIX;
    }
    size_t len = (buf + sizeof(buf)) - p;
    require(len <= UNITS && !state, "transport length");
    fputs("<script type=\"application/octet-stream\" class=\"block\">", out);
    require(fwrite(p, 1, len, out) == len, "write data block");
    fputs("</script>\n", out);
}
static void blocks(FILE *out, FILE *fp) {
    uint8_t data[CHUNK];
    size_t n;
    while ((n = fread(data, 1, CHUNK, fp)) != 0)
        emit_block(out, data, n);
    require(!ferror(fp), "read database");
}
static void base64(FILE *out, FILE *wasm, size_t limit) {
    static const char set[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    uint8_t b[3];
    while (limit) {
        b[1] = b[2] = 0;
        size_t n = fread(b, 1, limit >= 3 ? 3 : limit, wasm);
        limit -= n;
        if (!n)
            break;
        fputc(set[b[0] >> 2], out);
        fputc(set[((b[0] & 3) << 4) | (b[1] >> 4)], out);
        fputc(n > 1 ? set[((b[1] & 15) << 2) | (b[2] >> 6)] : '=', out);
        fputc(n > 2 ? set[b[2] & 63] : '=', out);
    }
    require(!ferror(wasm), "read base64 input");
}
static void markup(FILE *out, iconv_t codec, char *text) {
    char buf[8192], *dest = buf;
    size_t n = strlen(text), room = sizeof(buf);
    require(iconv(codec, &text, &n, &dest, &room) != (size_t)-1 && !n, "convert HTML template");
    size_t used = sizeof(buf) - room;
    require(fwrite(buf, 1, used, out) == used, "write markup");
}
static long checked(FILE *in, const char *magic) {
    char h[4];
    require(fread(h, 1, 4, in) == 4 && !memcmp(h, magic, 4) && !fseek(in, 0, SEEK_END),
            "wrong file type");
    long size = ftell(in);
    require(size > 0, "file size");
    rewind(in);
    return size;
}
int main(int argc, char **argv) {
    int utf8 = argc == 6 && !strcmp(argv[5], "--utf8");
    require(argc == 5 || utf8, "bundle TEMPLATE WASM INDEX OUTPUT.html [--utf8]");
    FILE *page = open_file(argv[1], "r"), *wasm = open_file(argv[2], "rb");
    FILE *idx = open_file(argv[3], "rb");
    long bytes = checked(idx, CDX_NAME);
    require(!fseek(idx, 8, SEEK_SET), "locate stride");
    int stride = fgetc(idx);
    require(stride > 0 && stride <= BLOCK_LIMIT, "invalid stride");
    int fast = stride == 8;
    rewind(idx);
    checked(wasm, "\0asm");
    FILE *out = open_file(argv[4], "wb");
    iconv_t codec = iconv_open(utf8 ? "UTF-8" : "WINDOWS-1252", "UTF-8");
    require(codec != (iconv_t)-1, "HTML converter unavailable");
    char *line = NULL;
    size_t cap = 0;
    int matches = 0;
    while (getline(&line, &cap, page) >= 0) {
        if (strstr(line, "@@DATA@@")) {
            if (utf8) {
                for (long left = bytes; left > 0; left -= 98304) {
                    fputs("<script type=\"application/octet-stream\" class=\"block\">", out);
                    base64(out, idx, 98304);
                    fputs("</script>\n", out);
                }
            } else
                blocks(out, idx);
            matches++;
        } else if (strstr(line, "<p>The browser uses extra memory.")) {
            fputs(" <button type=\"button\" class=\"primary\" id=\"benchmark\" disabled"
                  " style=\"height:auto;padding:11px 15px;font-size:14px\">Test exact "
                  "search</button>\n"
                  " <p id=\"benchmarkResult\" role=\"status\" style=\"margin:8px 0 14px\">"
                  "Time 32,768 exact lookups on this device.</p>\n"
                  " <p>The browser uses additional memory. Timings include result formatting"
                  " in the C engine and exclude rendering.</p>\n",
                  out);
            const char *description =
                fast ? "Fast uses more memory for quicker exact and prefix searches."
                     : "Compact uses less memory and has the smallest database.";
            fprintf(out, " <p style=\"margin-top:12px\"><strong>%s</strong> ", description);
            if (!utf8)
                fprintf(out,
                        "With both files in this folder, <a id=\"variant\" href=\"%s\">try %s</a>.",
                        fast ? "domains.html" : "domains-fast.html", fast ? "Compact" : "Fast");
            fputs("</p>\n", out);
            matches++;
        } else if (strstr(line, "} else if (message.kind === 'search')")) {
            fputs("   } else if (message.kind === 'measure') {\n"
                  "    let elapsed=0, count=0, valid=true;\n"
                  "    for(let i=0;i<=32;i++){\n"
                  "     const prepared=engine.sample_hits(0x7ac12efa+i*54877);\n"
                  "     const start=performance.now();\n"
                  "     const hits=engine.time_hits();\n"
                  "     const took=performance.now()-start;\n"
                  "     if(!prepared || hits!==prepared){valid=false;break;}\n"
                  "     if(i){elapsed+=took;count+=hits;}\n"
                  "    }\n"
                  "    send({kind:'measured',valid,count,elapsed});\n",
                  out);
            markup(out, codec, line);
            matches++;
        } else if (strstr(line, "function receive(message)")) {
            markup(out, codec, line);
            fputs(" if(message.kind==='measured'){\n"
                  "  el('benchmark').disabled=false;\n"
                  "  const average=message.elapsed*1000/message.count;\n"
                  "  el('benchmarkResult').textContent=message.valid&&average>0?\n"
                  "   average.toFixed(2)+' \\u00b5s per lookup across '+number(message.count)+' "
                  "exact matches.':\n"
                  "   'Timing unavailable. Try again with this tab active.';\n"
                  "  return;\n"
                  " }\n",
                  out);
            matches++;
        } else if (strstr(line, "el('submit').disabled=false;")) {
            markup(out, codec, line);
            fputs("  el('benchmark').disabled=false;\n", out);
            matches++;
        } else if (strstr(line, "el('details').onclick=")) {
            markup(out, codec, line);
            fputs("el('benchmark').onclick=()=>{\n"
                  " el('benchmark').disabled=true;\n"
                  " el('benchmarkResult').textContent='Running exact lookups...';\n"
                  " channel({kind:'measure'});\n"
                  "};\n",
                  out);
            matches++;
        } else if (strstr(line, "cursor += decode(message.text")) {
            if (utf8)
                markup(out, codec, line);
            else
                fputs("    if (message.text.length > 28000) throw new Error('Oversized block');\n"
                      "    const dst = new "
                      "Uint16Array(engine.memory.buffer,engine.response_buffer(),message.text."
                      "length);\n"
                      "    for(let i=0;i<dst.length;i++) dst[i]=message.text.charCodeAt(i);\n"
                      "    cursor = engine.accept_block(dst.length);\n"
                      "    if (!cursor) throw new Error('Invalid data block');\n",
                      out);
            matches++;
        } else {
            const char *const swap[][2] = {
                {"@@WASM@@", NULL},
                {"@@BYTES@@", NULL},
                {"charset=\"utf-8\"", "charset=\"windows-1252\""},
                {"<title>Domain Atlas",
                 fast ? "<title>Domain Atlas / Fast" : "<title>Domain Atlas / Compact"},
                {"<span class=\"tag\">Google CrUX",
                 fast ? "<span class=\"tag\">Fast / C" : "<span class=\"tag\">Compact / C"},
                {"../preview/domains.html", "../../preview/domains.html"},
                {"Rust", "C"}};
            int replaced = 0;
            for (unsigned i = 0; i < sizeof(swap) / sizeof(swap[0]); i++) {
                char *p = strstr(line, swap[i][0]);
                if (!p)
                    continue;
                *p = 0;
                markup(out, codec, line);
                if (!i)
                    base64(out, wasm, SIZE_MAX);
                else if (i == 1)
                    fprintf(out, "%ld", bytes);
                else if (utf8 && i == 2)
                    fputs(swap[i][0], out);
                else
                    fputs(swap[i][1], out);
                markup(out, codec, p + strlen(swap[i][0]));
                replaced = 1;
                matches++;
                break;
            }
            if (!replaced)
                markup(out, codec, line);
        }
    }
    free(line);
    require(!ferror(page) && matches == 15, "unexpected template");
    require(!ferror(out) && !fclose(out), "writing page");
    fclose(page);
    fclose(idx);
    fclose(wasm);
    iconv_close(codec);
    return 0;
}
