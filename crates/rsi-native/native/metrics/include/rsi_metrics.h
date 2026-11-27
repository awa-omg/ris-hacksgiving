#ifndef RSI_METRICS_H
#define RSI_METRICS_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

int rsi_wilson_interval(uint64_t successes, uint64_t trials, double z, double *lower, double *upper);

int rsi_bootstrap_mean_ci(const double *values, size_t count, uint32_t iterations, uint64_t seed, double alpha, double *mean, double *lower, double *upper);

size_t rsi_levenshtein(const unsigned char *a, size_t a_len, const unsigned char *b, size_t b_len);

double rsi_similarity(const unsigned char *a, size_t a_len, const unsigned char *b, size_t b_len);

size_t rsi_pareto_front(const double *accuracy, const double *cost, size_t count, size_t *out_indices);

#ifdef __cplusplus
}
#endif

#endif
