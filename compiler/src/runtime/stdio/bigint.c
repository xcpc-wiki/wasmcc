// Little-endian base-1e9 integers. Every limb is in [0, 1e9), so a
// limb product plus carry fits in an unsigned 64-bit intermediate.
int __stdio_fp_mul(int *a, int n, unsigned int factor) {
  unsigned long long carry = 0;
  for (int i = 0; i < n; ++i) {
    unsigned long long product = (unsigned long long)a[i] * factor + carry;
    a[i] = (int)(product % 1000000000ULL);
    carry = product / 1000000000ULL;
  }
  if (carry != 0) {
    a[n] = (int)carry;
    ++n;
  }
  return n;
}

int __stdio_fp_pow2(int *a, int n, int power) {
  while (power >= 29) {
    n = __stdio_fp_mul(a, n, 536870912U);
    power -= 29;
  }
  if (power != 0)
    n = __stdio_fp_mul(a, n, 1U << power);
  return n;
}

int __stdio_fp_pow5(int *a, int n, int power) {
  while (power >= 12) {
    n = __stdio_fp_mul(a, n, 244140625U);
    power -= 12;
  }
  unsigned int factor = 1;
  while (power != 0) {
    factor *= 5;
    --power;
  }
  if (factor != 1)
    n = __stdio_fp_mul(a, n, factor);
  return n;
}

int __stdio_fp_pow10(int *a, int n, int power) {
  int places = power / 9;
  if (places != 0) {
    for (int i = n - 1; i >= 0; --i)
      a[i + places] = a[i];
    for (int i = 0; i < places; ++i)
      a[i] = 0;
    n += places;
  }
  unsigned int factor = 1;
  for (int i = 0; i < power % 9; ++i)
    factor *= 10;
  if (factor != 1)
    n = __stdio_fp_mul(a, n, factor);
  return n;
}

int __stdio_fp_compare(const int *a, int an, const int *b, int bn) {
  if (an != bn)
    return an < bn ? -1 : 1;
  for (int i = an - 1; i >= 0; --i) {
    if (a[i] != b[i])
      return a[i] < b[i] ? -1 : 1;
  }
  return 0;
}

int __stdio_fp_subtract(int *a, int an, const int *b, int bn) {
  int borrow = 0;
  for (int i = 0; i < an; ++i) {
    long long difference = (long long)a[i] - borrow;
    if (i < bn)
      difference -= b[i];
    borrow = difference < 0;
    if (borrow)
      difference += 1000000000LL;
    a[i] = (int)difference;
  }
  while (an > 1 && a[an - 1] == 0)
    --an;
  return an;
}

int __stdio_fp_half(int *a, int n) {
  unsigned long long carry = 0;
  for (int i = n - 1; i >= 0; --i) {
    unsigned long long current =
        carry * 1000000000ULL + (unsigned long long)a[i];
    a[i] = (int)(current / 2ULL);
    carry = current % 2ULL;
  }
  if (n > 1 && a[n - 1] == 0)
    --n;
  return n;
}
