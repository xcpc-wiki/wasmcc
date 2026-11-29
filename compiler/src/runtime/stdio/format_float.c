// Emit all digits without leading zeroes; only the top limb is unpadded.
int __stdio_fp_digits(const int *a, int n, char *digits) {
  int length = 0;
  int divisor = 100000000;
  while (divisor > 1 && a[n - 1] < divisor)
    divisor /= 10;
  for (int i = n - 1; i >= 0; --i) {
    int value = a[i];
    while (divisor != 0) {
      digits[length] = (char)('0' + value / divisor);
      ++length;
      value %= divisor;
      divisor /= 10;
    }
    divisor = 100000000;
  }
  return length;
}

// Round the exact digit sequence to an integer after retaining `keep`
// decimal positions. A carry may add one position. No floating operations.
int __stdio_fp_round(char *digits, int length, int keep) {
  if (keep >= length)
    return length;
  if (keep < 0) {
    digits[0] = '0';
    return 1;
  }
  int n = keep;
  int up = 0;
  if (digits[keep] > '5') {
    up = 1;
  } else if (digits[keep] == '5') {
    up = keep > 0 && (digits[keep - 1] - '0') % 2 != 0;
    for (int i = keep + 1; i < length && !up; ++i)
      up = digits[i] != '0';
  }
  if (keep == 0) {
    digits[0] = up ? '1' : '0';
    return 1;
  }
  if (up) {
    int i = n - 1;
    while (i >= 0 && digits[i] == '9') {
      digits[i] = '0';
      --i;
    }
    if (i >= 0) {
      digits[i] = (char)(digits[i] + 1);
    } else {
      for (int j = n; j > 0; --j)
        digits[j] = digits[j - 1];
      digits[0] = '1';
      ++n;
    }
  }
  return n;
}

// Return the bounded binary64 representation, with additional zeroes to
// insert separately if the requested precision exceeds the exact digits.
int __stdio_format_float(double value, int spec, int precision, char *output,
                         int *zero_at, int *zeroes) {
  unsigned long long bits = __builtin_f64_bits(value);
  unsigned long long mantissa = bits & 4503599627370495ULL;
  int binary = (int)((bits >> 52) & 2047ULL);
  int negative = (int)(bits >> 63);
  int out = 0;
  if (binary == 2047 && mantissa != 0) {
    output[0] = 'n';
    output[1] = 'a';
    output[2] = 'n';
    return 3;
  }
  if (negative) {
    output[out] = '-';
    ++out;
  }
  if (binary == 2047) {
    output[out] = 'i';
    output[out + 1] = 'n';
    output[out + 2] = 'f';
    return out + 3;
  }
  int shift = -1074;
  if (binary != 0) {
    mantissa |= 4503599627370496ULL;
    shift = binary - 1075;
  }
  // M * 2^E = (M * 5^-E) / 10^-E for negative E.
  // At most 767 decimal digits (86 limbs) are needed for any binary64.
  int coefficient[96];
  coefficient[0] = (int)(mantissa % 1000000000ULL);
  coefficient[1] = (int)(mantissa / 1000000000ULL);
  int limbs = coefficient[1] == 0 ? 1 : 2;
  int scale = 0;
  if (mantissa != 0) {
    if (shift < 0) {
      scale = -shift;
      limbs = __stdio_fp_pow5(coefficient, limbs, scale);
    } else {
      limbs = __stdio_fp_pow2(coefficient, limbs, shift);
    }
  }
  char exact[800];
  int length = __stdio_fp_digits(coefficient, limbs, exact);
  int exponent = mantissa == 0 ? 0 : length - scale - 1;
  if (spec == 'f') {
    int places = precision < scale ? precision : scale;
    int n = __stdio_fp_round(exact, length, length - scale + places);
    int integer = n - places;
    if (integer <= 0) {
      output[out] = '0';
      ++out;
    } else {
      for (int i = 0; i < integer; ++i) {
        output[out] = exact[i];
        ++out;
      }
    }
    if (precision != 0) {
      output[out] = '.';
      ++out;
      for (int i = integer; i < n; ++i) {
        output[out] = i < 0 ? '0' : exact[i];
        ++out;
      }
    }
    *zero_at = out;
    *zeroes = precision - places;
    return out;
  }
  int significant;
  if (spec == 'g') {
    significant = precision == 0 ? 1 : precision;
  } else {
    significant = precision < length ? precision + 1 : length;
    *zeroes = precision - (significant - 1);
  }
  int n = __stdio_fp_round(exact, length, significant);
  if (n > significant) {
    --n;
    ++exponent;
  }
  if (spec == 'g') {
    while (n > 1 && exact[n - 1] == '0')
      --n;
  }
  if (spec == 'e' || exponent < -4 || exponent >= significant) {
    output[out] = exact[0];
    ++out;
    if (n > 1 || (spec == 'e' && precision > 0)) {
      output[out] = '.';
      ++out;
      for (int i = 1; i < n; ++i) {
        output[out] = exact[i];
        ++out;
      }
    }
    *zero_at = out;
    output[out] = 'e';
    output[out + 1] = exponent < 0 ? '-' : '+';
    out += 2;
    if (exponent < 0)
      exponent = -exponent;
    if (exponent >= 100) {
      output[out] = (char)('0' + exponent / 100);
      ++out;
    }
    output[out] = (char)('0' + (exponent / 10) % 10);
    output[out + 1] = (char)('0' + exponent % 10);
    return out + 2;
  }
  int point = exponent + 1;
  if (point <= 0) {
    output[out] = '0';
    output[out + 1] = '.';
    out += 2;
    for (int i = 0; i < -point; ++i) {
      output[out] = '0';
      ++out;
    }
    for (int i = 0; i < n; ++i) {
      output[out] = exact[i];
      ++out;
    }
  } else {
    int end = point > n ? point : n;
    for (int i = 0; i < end; ++i) {
      if (i == point) {
        output[out] = '.';
        ++out;
      }
      output[out] = i < n ? exact[i] : '0';
      ++out;
    }
  }
  return out;
}
