/* One executable per object. Generate cases.h from the frozen numeric suite
 * with exact binary64 words and NumericPlan status values. */
#define _POSIX_C_SOURCE 200809L
#include <inttypes.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

extern uint32_t viz_entry(const double *input, double *output);

struct oracle_case {
    const char *name;
    uint64_t input[3];
    uint64_t output;
    uint32_t status;
};

#include "cases.h"

enum { BATCH = 4096, WARMUPS = 8, MAX_SAMPLES = 10000 };
enum kernel { AFFINE, WINDOW, CONTRAST, GUARDED };
static const char *const names[] = {"affine", "window", "contrast", "guarded"};
static const unsigned case_counts[] = {6, 7, 6, 6};
static const uint64_t sentinel = UINT64_C(0x3fbcdef123456789);

static uint64_t bits(double value) {
    uint64_t result;
    memcpy(&result, &value, sizeof result);
    return result;
}

static double number(uint64_t word) {
    double result;
    memcpy(&result, &word, sizeof result);
    return result;
}

static void fail(const char *message) {
    fprintf(stderr, "%s\n", message);
    exit(EXIT_FAILURE);
}

static uint64_t monotonic_ns(void) {
    struct timespec now;
    if (clock_gettime(CLOCK_MONOTONIC, &now) != 0)
        fail("clock_gettime failed");
    return (uint64_t)now.tv_sec * UINT64_C(1000000000) + (uint64_t)now.tv_nsec;
}

/* wait4 can include the launching Python process before exec. Also sample the
 * high-water mark of the runner's own address space after the timed work. */
static uint64_t peak_rss_bytes(void) {
    FILE *status = fopen("/proc/self/status", "r");
    if (!status) return 0;
    char line[256];
    uint64_t kib = 0;
    while (fgets(line, sizeof line, status))
        if (sscanf(line, "VmHWM: %" SCNu64 " kB", &kib) == 1) break;
    fclose(status);
    return kib * 1024;
}

static double reference(enum kernel kernel, const double *row) {
    const double a = row[0], b = row[1], c = row[2];
    switch (kernel) {
    case AFFINE:
        return a * b + c;
    case WINDOW: {
        const double x = a >= b ? a : b;
        return x <= c ? x : c;
    }
    case CONTRAST:
        return (a - b) / (a + b) * c;
    case GUARDED:
        return a / b + c;
    }
    fail("unknown kernel");
    return 0.0;
}

static void check_call(const double *input, uint32_t status, uint64_t expected) {
    double value = number(sentinel);
    const uint32_t actual = viz_entry(input, &value);
    if (actual != status || bits(value) != (status ? sentinel : expected))
        fail("oracle status or output mismatch");
}

static unsigned check_oracle(const char *name) {
    unsigned checked = 0;
    for (size_t i = 0; i < sizeof cases / sizeof cases[0]; i++) {
        const struct oracle_case *test = &cases[i];
        if (strcmp(name, test->name) != 0)
            continue;
        double input[3];
        for (size_t j = 0; j < 3; j++)
            input[j] = number(test->input[j]);
        check_call(input, test->status, test->output);
        checked++;
    }
    const uint64_t nonfinite[] = {UINT64_C(0x7ff8000000000000),
                                  UINT64_C(0x7ff0000000000000),
                                  UINT64_C(0xfff0000000000000)};
    for (size_t n = 0; n < sizeof nonfinite / sizeof nonfinite[0]; n++) {
        for (uint32_t j = 0; j < 3; j++) {
            double input[3] = {1.0, 1.0, 1.0};
            input[j] = number(nonfinite[n]);
            check_call(input, j + 1, 0);
        }
    }
    return checked;
}

int main(int argc, char **argv) {
    if (argc != 3 || !argv[2][0] || argv[2][strspn(argv[2], "0123456789")])
        fail("usage: runner NAME SAMPLES");
    const unsigned long samples = strtoul(argv[2], NULL, 10);
    if (samples < 1 || samples > MAX_SAMPLES)
        fail("samples must be in 1..10000");
    size_t kernel = 0;
    while (kernel < sizeof names / sizeof names[0] && strcmp(argv[1], names[kernel]))
        kernel++;
    if (kernel == sizeof names / sizeof names[0])
        fail("expected affine, window, contrast or guarded");

    static double input[BATCH][3];
    static uint64_t times[MAX_SAMPLES];
    for (size_t i = 0; i < BATCH; i++) {
        input[i][0] = (double)(i % 257) / 32.0;
        input[i][1] = 1.0 + (double)(i % 16) / 16.0;
        input[i][2] = 2.0 + (double)(i % 7) / 8.0;
    }

    double value = number(sentinel);
    uint64_t start = monotonic_ns();
    const uint32_t status = viz_entry(input[0], &value);
    const uint64_t first_call = monotonic_ns() - start;
    if (status || bits(value) != bits(reference(kernel, input[0])))
        fail("first call mismatch");

    const unsigned checked = check_oracle(names[kernel]);
    if (checked != case_counts[kernel])
        fail("incomplete frozen oracle cases");

    double checksum = 0.0;
    for (size_t i = 0; i < BATCH; i++) {
        const double expected = reference(kernel, input[i]);
        check_call(input[i], 0, bits(expected));
        checksum += expected;
    }

    for (size_t i = 0; i < samples + WARMUPS; i++) {
        double sum = 0.0;
        uint32_t failures = 0;
        start = monotonic_ns();
        for (size_t j = 0; j < BATCH; j++) {
            double result = 0.0;
            failures |= viz_entry(input[j], &result);
            sum += result;
        }
        const uint64_t elapsed = monotonic_ns() - start;
        if (failures || bits(sum) != bits(checksum))
            fail("batch status or checksum mismatch");
        if (i >= WARMUPS)
            times[i - WARMUPS] = elapsed;
    }

    printf("{\"name\":\"%s\",\"first_call_ns\":%" PRIu64 ",\"samples_ns\":[",
           names[kernel], first_call);
    for (size_t i = 0; i < samples; i++)
        printf("%s%" PRIu64, i ? "," : "", times[i]);
    printf("],\"checksum\":%.17g,\"batch\":%d,\"warmups\":%d,\"checked_cases\":%u,"
           "\"runner_peak_rss_bytes\":%" PRIu64 "}\n",
           checksum, BATCH, WARMUPS, checked, peak_rss_bytes());
    return ferror(stdout) ? EXIT_FAILURE : EXIT_SUCCESS;
}
