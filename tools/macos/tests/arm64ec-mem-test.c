#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <time.h>

void *ours_memcpy(void *, const void *, size_t);
void *ours_memmove(void *, const void *, size_t);
void *ours_memset(void *, int, size_t);
int ours_memcmp(const void *, const void *, size_t);

/* Wine 12's memmove, the forward half, as its ucrtbase.dll has it on ARM64. */
__attribute__((noinline)) static void *wine_copy(void *dst, const void *src, size_t n)
{
    unsigned char *d = dst;
    const unsigned char *s = src;
    for (; (size_t)d % 8 && n; n--) *d++ = *s++;
    int sh1 = 8 * ((size_t)s % 8);
    if (!sh1) {
        while (n >= 8) {
            *(volatile size_t *)d = *(size_t *)s;
            s += 8, d += 8, n -= 8;
        }
    } else if (n >= 16) {
        int sh2 = 64 - sh1;
        s -= sh1 / 8;
        size_t x = *(size_t *)s, y;
        do {
            s += 8, y = *(size_t *)s;
            *(size_t *)d = (x >> sh1) | (y << sh2), d += 8;
            s += 8, x = *(size_t *)s;
            *(size_t *)d = (y >> sh1) | (x << sh2), d += 8;
            n -= 16;
        } while (n >= 16);
        s += sh1 / 8;
    }
    while (n--) *d++ = *s++;
    return dst;
}

static int sign(int v) { return (v > 0) - (v < 0); }
#define CHECK(ok, ...) do { if (!(ok)) { printf(__VA_ARGS__); exit(1); } } while (0)

static double now(void)
{
    struct timespec t;
    clock_gettime(CLOCK_UPTIME_RAW, &t);
    return t.tv_sec + t.tv_nsec * 1e-9;
}

int main(int argc, char **argv)
{
    enum { PAGE = 16384, SPAN = 4 * PAGE };
    /* Two readable spans with an unreadable page before and behind each. */
    uint8_t *spans[2];
    for (int i = 0; i < 2; i++) {
        uint8_t *all = mmap(0, SPAN + 2 * PAGE, PROT_NONE, MAP_PRIVATE | MAP_ANON, -1, 0);
        mprotect(all + PAGE, SPAN, PROT_READ | PROT_WRITE);
        spans[i] = all + PAGE;
    }
    static uint8_t want[SPAN], had[SPAN];
    for (int i = 0; i < SPAN; i++) had[i] = (uint8_t)(rand() >> 7);
    uint8_t *a = spans[0], *b = spans[1];
    long checks = 0;
    for (size_t n = 0; n <= 400; n++)
        for (int off = 0; off < 32; off++)
            for (int to = 0; to < 32; to += n > 200 ? 5 : 1)
                for (int end = 0; end < 2; end++) {
                    size_t from = end ? SPAN - n - off : off, at = end ? SPAN - n - to : to;
                    memcpy(a, had, SPAN > 1024 ? 1024 : SPAN);
                    memcpy(a + SPAN - 1024, had, 1024);
                    memset(b, 0xa5, 1024), memset(b + SPAN - 1024, 0xa5, 1024);
                    CHECK(ours_memcpy(b + at, a + from, n) == b + at, "result\n");
                    CHECK(!memcmp(b + at, a + from, n), "copy %zu from %d to %d\n", n, off, to);
                    for (int k = 1; k <= 64; k++) {
                        CHECK(at < (size_t)k || b[at - k] == 0xa5, "before %zu\n", n);
                        CHECK(at + n + k > SPAN || b[at + n + k - 1] == 0xa5, "behind %zu\n", n);
                    }
                    checks++;
                }
    size_t lengths[] = { 0, 1, 3, 7, 8, 15, 16, 17, 31, 33, 63, 64, 65, 80, 100, 127, 128, 129, 130, 191, 192, 193, 255, 257, 300, 1000, 5000 };
    for (size_t k = 0; k < sizeof lengths / sizeof *lengths; k++)
        for (int from = 0; from < 20; from++)
            for (int by = -200; by <= 200; by++) {
                size_t n = lengths[k], s = 300 + from;
                memcpy(want, had, 8192), memcpy(a, had, 8192);
                memmove(want + s + by, want + s, n);
                ours_memmove(a + s + by, a + s, n);
                CHECK(!memcmp(want, a, 8192), "move %zu by %d\n", n, by);
                checks++;
            }
    /* The path for large copies: up to the unreadable pages on both sides, and moves that just touch or just overlap. */
    for (size_t n = 16200; n <= 16700; n += n % 64 > 60 || n % 64 < 4 ? 1 : 11)
        for (int off = 0; off < 32; off += 3)
            for (int to = 0; to < 32; to += 5)
                for (int end = 0; end < 2; end++) {
                    size_t from = end ? SPAN - n - off : off, at = end ? SPAN - n - to : to;
                    memcpy(a + from, had + 77, n), memset(b, 0xa5, SPAN);
                    ours_memcpy(b + at, a + from, n);
                    CHECK(!memcmp(b + at, had + 77, n), "copy %zu from %d to %d\n", n, off, to);
                    for (size_t i = 0; i < SPAN; i++) if (i < at || i >= at + n) CHECK(b[i] == 0xa5, "outside %zu\n", n);
                    checks++;
                }
    for (size_t n = 16384; n <= 20000; n += 1205)
        for (int from = 0; from < 16; from += 5)
            for (int k = 0; k < 3; k++)
                for (int near = -70; near <= 70; near++) {
                    long by = (long[]){ (long)n, 0, -(long)n }[k] + near, start = 22000 + from;
                    memcpy(want, had, SPAN), memcpy(a, had, SPAN);
                    memmove(want + start + by, want + start, n), ours_memmove(a + start + by, a + start, n);
                    CHECK(!memcmp(want, a, SPAN), "move %zu by %ld\n", n, by);
                    checks++;
                }
    for (size_t n = 0; n <= 400; n++)
        for (int off = 0; off < 32; off++) {
            memcpy(want, had, 1024), memcpy(a, had, 1024);
            memset(want + off, (int)n * 7, n), ours_memset(a + off, (int)n * 7, n);
            CHECK(!memcmp(want, a, 1024), "set %zu at %d\n", n, off);
            memset(a + SPAN - n, 0, n), ours_memset(a + SPAN - n, 3, n);
            memcpy(a + SPAN - n, had + off, n), memcpy(b + SPAN - n, had + off, n);
            CHECK(!ours_memcmp(a + SPAN - n, b + SPAN - n, n), "equal %zu\n", n);
            for (size_t at = 0; at < n; at++) {
                b[SPAN - n + at] ^= 0x81;
                if (at + 3 < n) b[SPAN - n + at + 3] ^= 0x18;
                CHECK(sign(ours_memcmp(a + SPAN - n, b + SPAN - n, n)) == sign(memcmp(a + SPAN - n, b + SPAN - n, n)), "compare %zu at %zu\n", n, at);
                if (at + 3 < n) b[SPAN - n + at + 3] ^= 0x18;
                b[SPAN - n + at] ^= 0x81;
                checks++;
            }
        }
    printf("%ld checks passed\n", checks);
    if (argc < 2 || strcmp(argv[1], "time")) return 0;
    size_t big = 64 << 20;
    uint8_t *x = malloc(big + 64), *y = malloc(big + 64);
    memset(x, 1, big + 64), memset(y, 2, big + 64);
    for (size_t n = 16; n <= 16 << 20; n *= 4)
        for (int off = 0; off < 8; off += 5) {
            double best[3] = { 1e9, 1e9, 1e9 };
            size_t turns = (64 << 20) / n, room = big / n;
            if (turns > 200000) turns = 200000;
            if (n < 65536) room = room > 64 ? 64 : room;
            for (int round = 0; round < 15; round++) {
                void *(*by[3])(void *, const void *, size_t) = { wine_copy, ours_memcpy, memcpy };
                int k = round % 3;
                double t = now();
                for (size_t i = 0; i < turns; i++) by[k](y + i % room * n, x + i % room * n + off, n);
                t = (now() - t) / turns;
                if (t < best[k]) best[k] = t;
            }
            printf("%9zu bytes%s: Wine's loop %7.2f GB/s, these %7.2f, macOS's %7.2f\n", n, off ? ", unaligned" : "           ", n / best[0] / 1e9, n / best[1] / 1e9, n / best[2] / 1e9);
        }
    return 0;
}
