double __math_sqrt(double x) { return __builtin_sqrt(x); }
long double __math_sqrtl(long double x) { return __math_sqrt(x); }
double __math_floor(double x) { return __builtin_floor(x); }
double __math_ceil(double x) { return __builtin_ceil(x); }
double __math_round(double x) {
  return x < 0 ? __math_ceil(x - 0.5) : __math_floor(x + 0.5);
}
double __math_fabs(double x) {
  return __builtin_f64_from_bits(__builtin_f64_bits(x) &
                                 9223372036854775807ULL);
}
double __math_log(double x) {
  if (x != x || x == 1.0 / 0.0)
    return x;
  if (x < 0)
    return 0.0 / 0.0;
  if (x == 0)
    return -1.0 / 0.0;
  int exponent = 0;
  while (x > 2) {
    x /= 2;
    ++exponent;
  }
  while (x < 1) {
    x *= 2;
    --exponent;
  }
  double z = (x - 1) / (x + 1), term = z, sum = 0;
  for (int i = 1; i < 100; i += 2) {
    sum += term / i;
    term *= z * z;
  }
  return sum * 2 + exponent * 0.6931471805599453094;
}
double __math_exp(double x) {
  if (x > 709.78)
    return 1.0 / 0.0;
  if (x < -745)
    return 0;
  int exponent = (int)__math_floor(x / 0.6931471805599453094);
  double rest = x - exponent * 0.6931471805599453094;
  double term = 1, result = 1;
  for (int i = 1; i <= 24; i++) {
    term *= rest / i;
    result += term;
  }
  while (exponent > 0) {
    result *= 2;
    --exponent;
  }
  while (exponent < 0) {
    result /= 2;
    ++exponent;
  }
  return result;
}
double __math_pow(double x, double exponent) {
  if (exponent == __math_floor(exponent) && __math_fabs(exponent) < 9E18) {
    long long n = (long long)exponent;
    if (n < 0) {
      x = 1 / x;
      n = -n;
    }
    double result = 1;
    while (n) {
      if (n & 1)
        result *= x;
      x *= x;
      n >>= 1;
    }
    return result;
  }
  if (x <= 0)
    return 0.0 / 0.0;
  return __math_exp(exponent * __math_log(x));
}
double __math_cos(double x) {
  const double pi = 3.14159265358979323846;
  x -= __math_floor(x / (2 * pi)) * 2 * pi;
  if (x > pi)
    x -= 2 * pi;
  double term = 1, result = 1;
  for (int i = 1; i <= 18; i++) {
    term *= -x * x / ((2 * i - 1) * (2 * i));
    result += term;
  }
  return result;
}
double __math_sin(double x) { return __math_cos(1.57079632679489661923 - x); }
double __math_acos(double x) {
  if (x == 1)
    return 0;
  if (x == -1)
    return 3.14159265358979323846;
  if (x < -1 || x > 1)
    return 0.0 / 0.0;
  double low = 0, high = 3.14159265358979323846;
  for (int i = 0; i < 60; i++) {
    double mid = (low + high) / 2;
    if (__math_cos(mid) > x)
      low = mid;
    else
      high = mid;
  }
  return (low + high) / 2;
}
double __math_log10(double x) { return __math_log(x) / 2.302585092994045684; }
double __math_log2(double x) { return __math_log(x) / 0.6931471805599453094; }
