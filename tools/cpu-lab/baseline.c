/* Handwritten native control for bench/fixtures/numeric.viz.
 * Build one function per object and link to the identical AOT runner.
 * Status = 17 + 2 * failed instruction, plus 1 for division by zero. */
#include <math.h>
#include <stdint.h>

uint32_t viz_entry(const double *input, double *output) {
    const double a = input[0], b = input[1], c = input[2];
    if (!isfinite(a)) return 1;
    if (!isfinite(b)) return 2;
    if (!isfinite(c)) return 3;

#if defined(VIZ_AFFINE)
    const double product = a * b;
    if (!isfinite(product)) return 21;
    const double result = product + c;
    if (!isfinite(result)) return 25;
#elif defined(VIZ_WINDOW)
    const double lower = a >= b ? a : b;
    const double result = lower <= c ? lower : c;
#elif defined(VIZ_CONTRAST)
    const double difference = a - b;
    if (!isfinite(difference)) return 21;
    const double sum = a + b;
    if (!isfinite(sum)) return 27;
    if (sum == 0.0) return 30;
    const double ratio = difference / sum;
    if (!isfinite(ratio)) return 29;
    const double result = ratio * c;
    if (!isfinite(result)) return 33;
#elif defined(VIZ_GUARDED)
    if (!(b > 0.0)) return 21;
    const double quotient = a / b;
    if (!isfinite(quotient)) return 27;
    const double result = quotient + c;
    if (!isfinite(result)) return 31;
    if (!(result >= 0.0)) return 37;
#else
#error "Select a frozen numeric kernel"
#endif
    *output = result;
    return 0;
}
