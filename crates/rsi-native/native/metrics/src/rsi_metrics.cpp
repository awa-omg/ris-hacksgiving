#include "rsi_metrics.h"

#include <algorithm>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <random>
#include <utility>
#include <vector>

namespace {

double clamp_unit(double value) {
    return std::min(1.0, std::max(0.0, value));
}

double percentile(const std::vector<double>& sorted, double quantile) {
    const double position = quantile * static_cast<double>(sorted.size() - 1);
    const auto index = static_cast<std::size_t>(std::llround(position));
    return sorted[std::min(index, sorted.size() - 1)];
}

}

extern "C" int rsi_wilson_interval(std::uint64_t successes, std::uint64_t trials, double z, double* lower, double* upper) {
    if (trials == 0 || successes > trials || !std::isfinite(z) || z <= 0.0 || lower == nullptr || upper == nullptr) {
        return -1;
    }
    const double n = static_cast<double>(trials);
    const double p = static_cast<double>(successes) / n;
    const double z2 = z * z;
    const double denominator = 1.0 + z2 / n;
    const double center = (p + z2 / (2.0 * n)) / denominator;
    const double half = z * std::sqrt(p * (1.0 - p) / n + z2 / (4.0 * n * n)) / denominator;
    *lower = clamp_unit(center - half);
    *upper = clamp_unit(center + half);
    return 0;
}

extern "C" int rsi_bootstrap_mean_ci(const double* values, std::size_t count, std::uint32_t iterations, std::uint64_t seed, double alpha, double* mean, double* lower, double* upper) {
    if (values == nullptr || count == 0 || iterations == 0 || !(alpha > 0.0 && alpha < 1.0) || mean == nullptr || lower == nullptr || upper == nullptr) {
        return -1;
    }
    std::mt19937_64 engine(seed);
    std::uniform_int_distribution<std::size_t> pick(0, count - 1);
    std::vector<double> resampled(iterations);
    for (std::uint32_t round = 0; round < iterations; ++round) {
        double total = 0.0;
        for (std::size_t draw = 0; draw < count; ++draw) {
            total += values[pick(engine)];
        }
        resampled[round] = total / static_cast<double>(count);
    }
    std::sort(resampled.begin(), resampled.end());
    double sum = 0.0;
    for (std::size_t i = 0; i < count; ++i) {
        sum += values[i];
    }
    *mean = sum / static_cast<double>(count);
    *lower = percentile(resampled, alpha / 2.0);
    *upper = percentile(resampled, 1.0 - alpha / 2.0);
    return 0;
}

extern "C" std::size_t rsi_levenshtein(const unsigned char* a, std::size_t a_len, const unsigned char* b, std::size_t b_len) {
    if (a_len == 0) {
        return b_len;
    }
    if (b_len == 0) {
        return a_len;
    }
    std::vector<std::size_t> previous(b_len + 1);
    std::vector<std::size_t> current(b_len + 1);
    for (std::size_t j = 0; j <= b_len; ++j) {
        previous[j] = j;
    }
    for (std::size_t i = 1; i <= a_len; ++i) {
        current[0] = i;
        for (std::size_t j = 1; j <= b_len; ++j) {
            const std::size_t substitution = previous[j - 1] + (a[i - 1] == b[j - 1] ? 0U : 1U);
            current[j] = std::min({previous[j] + 1U, current[j - 1] + 1U, substitution});
        }
        std::swap(previous, current);
    }
    return previous[b_len];
}

extern "C" double rsi_similarity(const unsigned char* a, std::size_t a_len, const unsigned char* b, std::size_t b_len) {
    const std::size_t longest = std::max(a_len, b_len);
    if (longest == 0) {
        return 1.0;
    }
    const std::size_t distance = rsi_levenshtein(a, a_len, b, b_len);
    return 1.0 - static_cast<double>(distance) / static_cast<double>(longest);
}

extern "C" std::size_t rsi_pareto_front(const double* accuracy, const double* cost, std::size_t count, std::size_t* out_indices) {
    if (count == 0 || accuracy == nullptr || cost == nullptr || out_indices == nullptr) {
        return 0;
    }
    std::size_t written = 0;
    for (std::size_t i = 0; i < count; ++i) {
        bool dominated = false;
        for (std::size_t j = 0; j < count && !dominated; ++j) {
            if (j == i) {
                continue;
            }
            const bool no_worse = accuracy[j] >= accuracy[i] && cost[j] <= cost[i];
            const bool strictly_better = accuracy[j] > accuracy[i] || cost[j] < cost[i];
            dominated = no_worse && strictly_better;
        }
        if (!dominated) {
            out_indices[written] = i;
            ++written;
        }
    }
    return written;
}
