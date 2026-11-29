int __stdio_fp_peek(int offset, int limit) {
  if (offset >= limit)
    return -1;
  return __stdio___wasmcc_input_peek(offset);
}

int __stdio_fp_is_digit(int byte) { return byte >= '0' && byte <= '9'; }

int __stdio_float_length(int width) {
  int limit = width > 0 ? width : 2147483647;
  int i = 0;
  int byte = __stdio_fp_peek(i, limit);
  if (byte == '+' || byte == '-') {
    ++i;
    byte = __stdio_fp_peek(i, limit);
  }
  int digits = 0;
  while (__stdio_fp_is_digit(byte)) {
    ++digits;
    ++i;
    byte = __stdio_fp_peek(i, limit);
  }
  if (byte == '.') {
    ++i;
    byte = __stdio_fp_peek(i, limit);
    while (__stdio_fp_is_digit(byte)) {
      ++digits;
      ++i;
      byte = __stdio_fp_peek(i, limit);
    }
  }
  if (digits == 0)
    return 0;
  int accepted = i;
  if (byte == 'e' || byte == 'E') {
    ++i;
    byte = __stdio_fp_peek(i, limit);
    if (byte == '+' || byte == '-') {
      ++i;
      byte = __stdio_fp_peek(i, limit);
    }
    int start = i;
    while (__stdio_fp_is_digit(byte)) {
      ++i;
      byte = __stdio_fp_peek(i, limit);
    }
    if (i != start)
      accepted = i;
  }
  return accepted;
}

unsigned long long __stdio_parse_float_bits(int length, int single) {
  int fraction_bits = single ? 23 : 52;
  int max_exponent = single ? 127 : 1023;
  int min_normal = 1 - max_exponent;
  int min_subnormal = min_normal - fraction_bits;
  unsigned long long infinity = (unsigned long long)(2 * max_exponent + 1) << fraction_bits;
  int i = 0;
  unsigned long long sign = 0;
  int byte = __stdio___wasmcc_input_peek(i);
  if (byte == '+' || byte == '-') {
    if (byte == '-')
      sign = 1ULL << (single ? 31 : 63);
    ++i;
  }
  // All binary64 rounding midpoints are integer multiples of 2^-1075,
  // hence have terminating decimals with at most 1075 fractional places.
  // In the only relevant scientific-exponent range [-324, 308], retaining
  // 1400 significant digits puts a truncated token's last retained place
  // at 308 - 1399 = -1091 or below. Thus every midpoint is on the retained
  // decimal grid: a discarded suffix cannot cross a midpoint, and only
  // changes equality into greater-than. One sticky bit is consequently
  // sufficient, even for arbitrarily long tokens and cancelling exponents.
  // The largest scaled operand below has fewer than 1741 decimal digits;
  // 256 base-1e9 limbs provide 2304 digits without input-sized allocation.
  // Binary32 midpoints have at most 150 fractional places and a maximum
  // scientific exponent of 38. Retaining 200 digits rounds them directly.
  int digit_limit = single ? 200 : 1400;
  int numerator[256];
  int denominator[256];
  int trial[256];
  numerator[0] = 0;
  int nn = 1;
  int significant = 0;
  int kept = 0;
  int fractional = 0;
  int after_point = 0;
  int sticky = 0;
  int group = 0;
  int group_length = 0;
  while (i < length) {
    int byte = __stdio___wasmcc_input_peek(i);
    if (byte == 'e' || byte == 'E')
      break;
    if (byte == '.') {
      after_point = 1;
    } else {
      int digit = byte - '0';
      if (after_point)
        ++fractional;
      if (digit != 0 || significant != 0) {
        ++significant;
        if (kept < digit_limit) {
          group = group * 10 + digit;
          ++group_length;
          ++kept;
          if (group_length == 9) {
            nn = __stdio_fp_mul(numerator, nn, 1000000000U);
            numerator[0] += group;
            group = 0;
            group_length = 0;
          }
        } else if (digit != 0) {
          sticky = 1;
        }
      }
    }
    ++i;
  }
  if (significant == 0)
    return sign;
  if (group_length != 0) {
    unsigned int factor = 1;
    for (int j = 0; j < group_length; ++j)
      factor *= 10;
    nn = __stdio_fp_mul(numerator, nn, factor);
    numerator[0] += group;
  }
  long long explicit_exponent = 0;
  int exponent_negative = 0;
  if (i < length) {
    ++i;
    if (i < length) {
      int byte = __stdio___wasmcc_input_peek(i);
      if (byte == '+' || byte == '-') {
        exponent_negative = byte == '-';
        ++i;
      }
    }
    // Token lengths are i32. Saturation beyond 2^32 cannot be cancelled
    // back into the finite range by any mantissa/fraction of such a token.
    while (i < length) {
      int digit = __stdio___wasmcc_input_peek(i) - '0';
      if (explicit_exponent < 4294967296LL) {
        explicit_exponent = explicit_exponent * 10 + digit;
        if (explicit_exponent > 4294967296LL)
          explicit_exponent = 4294967296LL;
      }
      ++i;
    }
  }
  if (exponent_negative)
    explicit_exponent = -explicit_exponent;
  long long decimal_exponent =
      explicit_exponent + (long long)significant - fractional - 1;
  if (decimal_exponent > (single ? 38 : 308))
    return sign | infinity;
  if (decimal_exponent < (single ? -46 : -324))
    return sign;
  int decimal_power = (int)decimal_exponent - kept + 1;
  denominator[0] = 1;
  int dn = 1;
  if (decimal_power >= 0)
    nn = __stdio_fp_pow10(numerator, nn, decimal_power);
  else
    dn = __stdio_fp_pow10(denominator, dn, -decimal_power);

  // An integer estimate only shortens the exact bracketing loops. The
  // comparisons, not this estimate, determine the final binary exponent.
  int exponent = (int)decimal_exponent * 3322 / 1000;
  if (exponent >= 0)
    dn = __stdio_fp_pow2(denominator, dn, exponent);
  else
    nn = __stdio_fp_pow2(numerator, nn, -exponent);
  while (__stdio_fp_compare(numerator, nn, denominator, dn) < 0) {
    nn = __stdio_fp_mul(numerator, nn, 2U);
    --exponent;
  }
  dn = __stdio_fp_mul(denominator, dn, 2U);
  while (__stdio_fp_compare(numerator, nn, denominator, dn) >= 0) {
    dn = __stdio_fp_mul(denominator, dn, 2U);
    ++exponent;
  }
  dn = __stdio_fp_half(denominator, dn);
  if (exponent > max_exponent)
    return sign | infinity;
  if (exponent < min_subnormal - 1)
    return sign;
  int shift = exponent >= min_normal ? fraction_bits : exponent - min_subnormal;
  if (shift >= 0)
    nn = __stdio_fp_pow2(numerator, nn, shift);
  else
    dn = __stdio_fp_pow2(denominator, dn, -shift);
  for (int j = 0; j < dn; ++j)
    trial[j] = denominator[j];
  int tn = __stdio_fp_pow2(trial, dn, fraction_bits);
  unsigned long long mantissa = 0;
  for (int bit = fraction_bits; bit >= 0; --bit) {
    if (__stdio_fp_compare(numerator, nn, trial, tn) >= 0) {
      nn = __stdio_fp_subtract(numerator, nn, trial, tn);
      mantissa |= 1ULL << bit;
    }
    if (bit != 0)
      tn = __stdio_fp_half(trial, tn);
  }
  nn = __stdio_fp_mul(numerator, nn, 2U);
  int halfway = __stdio_fp_compare(numerator, nn, denominator, dn);
  if (halfway > 0 || (halfway == 0 && (sticky || (mantissa & 1ULL) != 0)))
    ++mantissa;
  if (exponent < min_normal)
    return sign | mantissa;
  unsigned long long hidden_bit = 1ULL << fraction_bits;
  if (mantissa == (hidden_bit << 1)) {
    mantissa >>= 1;
    ++exponent;
  }
  if (exponent > max_exponent)
    return sign | infinity;
  unsigned long long encoding = ((unsigned long long)(exponent + max_exponent) << fraction_bits) |
                                (mantissa - hidden_bit);
  return sign | encoding;
}
