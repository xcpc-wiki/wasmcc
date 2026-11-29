#ifndef _WASMCC_CPP_WIDE_INTEGER_H
#define _WASMCC_CPP_WIDE_INTEGER_H

// Signed and unsigned 128-bit values share two native i64 words.
template <int Signed> struct __wide_integer {
  unsigned long long low;
  long long high;
  __wide_integer(long long value = 0) {
    low = (unsigned long long)value;
    high = value < 0 ? -1 : 0;
  }
  __wide_integer(unsigned long long value) {
    low = value;
    high = 0;
  }
  __wide_integer(int value) : __wide_integer((long long)value) {}
  __wide_integer(unsigned int value) : __wide_integer((long long)value) {}
  __wide_integer(double value) : __wide_integer((long long)value) {}
  __wide_integer(unsigned long long lo, long long hi) {
    low = lo;
    high = hi;
  }
  __wide_integer(const __wide_integer<Signed> &other) {
    low = other.low;
    high = other.high;
  }
  __wide_integer<Signed> &operator=(const __wide_integer<Signed> &other) {
    low = other.low;
    high = other.high;
    return *this;
  }
  explicit operator long long() const { return (long long)low; }
  explicit operator int() const { return (int)low; }
  explicit operator bool() const { return low != 0 || high != 0; }
  explicit operator double() const {
    if (Signed)
      return (double)high * 18446744073709551616.0 + (double)low;
    return (double)(unsigned long long)high * 18446744073709551616.0 +
           (double)low;
  }
  bool operator==(__wide_integer<Signed> b) {
    return low == b.low && high == b.high;
  }
  bool operator!=(__wide_integer<Signed> b) { return !(*this == b); }
  bool operator<(__wide_integer<Signed> b) {
    if (Signed)
      return high < b.high || (high == b.high && low < b.low);
    return (unsigned long long)high < (unsigned long long)b.high ||
           (high == b.high && low < b.low);
  }
  bool operator>(__wide_integer<Signed> b) { return b < *this; }
  bool operator<=(__wide_integer<Signed> b) { return !(b < *this); }
  bool operator>=(__wide_integer<Signed> b) { return !(*this < b); }
  bool operator!() { return low == 0 && high == 0; }
  __wide_integer<Signed> operator+() { return *this; }
  __wide_integer<Signed> operator~() {
    return __wide_integer<Signed>(~low, ~high);
  }
  __wide_integer<Signed> operator-() {
    unsigned long long lo = 0ULL - low;
    return __wide_integer<Signed>(
        lo, (long long)(0ULL - (unsigned long long)high - (low != 0)));
  }
  __wide_integer<Signed> operator+(__wide_integer<Signed> b) {
    unsigned long long lo = low + b.low;
    return __wide_integer<Signed>(lo, (long long)((unsigned long long)high +
                                                  (unsigned long long)b.high +
                                                  (lo < low)));
  }
  __wide_integer<Signed> operator-(__wide_integer<Signed> b) {
    return *this + (-b);
  }
  __wide_integer<Signed> operator&(__wide_integer<Signed> b) {
    return __wide_integer<Signed>(low & b.low, high & b.high);
  }
  __wide_integer<Signed> operator|(__wide_integer<Signed> b) {
    return __wide_integer<Signed>(low | b.low, high | b.high);
  }
  __wide_integer<Signed> operator^(__wide_integer<Signed> b) {
    return __wide_integer<Signed>(low ^ b.low, high ^ b.high);
  }
  __wide_integer<Signed> operator<<(int n) {
    if (n == 0)
      return *this;
    if (n >= 128)
      return __wide_integer<Signed>();
    if (n >= 64)
      return __wide_integer<Signed>(0ULL, (long long)(low << (n - 64)));
    return __wide_integer<Signed>(
        low << n,
        (long long)(((unsigned long long)high << n) | (low >> (64 - n))));
  }
  __wide_integer<Signed> operator>>(int n) {
    if (n == 0)
      return *this;
    long long sign = Signed && high < 0 ? -1LL : 0LL;
    if (n >= 128)
      return __wide_integer<Signed>(sign);
    if (!Signed) {
      if (n >= 64)
        return __wide_integer<Signed>((unsigned long long)high >> (n - 64), 0);
      return __wide_integer<Signed>((low >> n) |
                                        ((unsigned long long)high << (64 - n)),
                                    (long long)((unsigned long long)high >> n));
    }
    if (n >= 64)
      return __wide_integer<Signed>((unsigned long long)(high >> (n - 64)),
                                    sign);
    return __wide_integer<Signed>(
        (low >> n) | ((unsigned long long)high << (64 - n)), high >> n);
  }
  __wide_integer<Signed> operator*(__wide_integer<Signed> b) {
    const unsigned long long mask = 4294967295ULL;
    unsigned long long a0 = low & mask, a1 = low >> 32, b0 = b.low & mask,
                       b1 = b.low >> 32;
    unsigned long long p0 = a0 * b0, p1 = a1 * b0 + (p0 >> 32),
                       p2 = a0 * b1 + (p1 & mask);
    unsigned long long hi = a1 * b1 + (p1 >> 32) + (p2 >> 32) +
                            low * (unsigned long long)b.high +
                            (unsigned long long)high * b.low;
    return __wide_integer<Signed>(low * b.low, (long long)hi);
  }
  __wide_integer<Signed> divide(__wide_integer<Signed> b, bool remainder) {
    bool neg = Signed && high < 0, otherneg = Signed && b.high < 0;
    __wide_integer<Signed> a = *this;
    if (neg)
      a = -a;
    if (otherneg)
      b = -b;
    __wide_integer<Signed> q, r;
    for (int i = 127; i >= 0; --i) {
      bool carry = r.high < 0;
      r = r << 1;
      unsigned long long bit =
          i >= 64 ? ((unsigned long long)a.high >> (i - 64)) & 1ULL
                  : (a.low >> i) & 1ULL;
      r.low |= bit;
      bool ge = carry ||
                (unsigned long long)r.high > (unsigned long long)b.high ||
                (r.high == b.high && r.low >= b.low);
      if (ge) {
        r -= b;
        if (i >= 64)
          q.high = (long long)((unsigned long long)q.high | (1ULL << (i - 64)));
        else
          q.low |= 1ULL << i;
      }
    }
    if (remainder) {
      if (neg)
        return -r;
      return r;
    }
    if (neg != otherneg)
      return -q;
    return q;
  }
  __wide_integer<Signed> operator/(__wide_integer<Signed> b) {
    return divide(b, false);
  }
  __wide_integer<Signed> operator%(__wide_integer<Signed> b) {
    return divide(b, true);
  }
  __wide_integer<Signed> &operator+=(__wide_integer<Signed> b) {
    *this = *this + b;
    return *this;
  }
  __wide_integer<Signed> &operator-=(__wide_integer<Signed> b) {
    *this = *this - b;
    return *this;
  }
  __wide_integer<Signed> &operator*=(__wide_integer<Signed> b) {
    *this = *this * b;
    return *this;
  }
  __wide_integer<Signed> &operator/=(__wide_integer<Signed> b) {
    *this = divide(b, false);
    return *this;
  }
  __wide_integer<Signed> &operator%=(__wide_integer<Signed> b) {
    *this = divide(b, true);
    return *this;
  }
  __wide_integer<Signed> &operator&=(__wide_integer<Signed> b) {
    low &= b.low;
    high &= b.high;
    return *this;
  }
  __wide_integer<Signed> &operator|=(__wide_integer<Signed> b) {
    low |= b.low;
    high |= b.high;
    return *this;
  }
  __wide_integer<Signed> &operator^=(__wide_integer<Signed> b) {
    low ^= b.low;
    high ^= b.high;
    return *this;
  }
  __wide_integer<Signed> &operator<<=(int n) {
    *this = *this << n;
    return *this;
  }
  __wide_integer<Signed> &operator>>=(int n) {
    *this = *this >> n;
    return *this;
  }
  __wide_integer<Signed> &operator++() {
    *this += 1;
    return *this;
  }
  __wide_integer<Signed> &operator--() {
    *this -= 1;
    return *this;
  }
  __wide_integer<Signed> operator++(int) {
    __wide_integer<Signed> old = *this;
    ++*this;
    return old;
  }
  __wide_integer<Signed> operator--(int) {
    __wide_integer<Signed> old = *this;
    --*this;
    return old;
  }
};

#endif
