#ifndef _WASMCC_CPP_BIT_H
#define _WASMCC_CPP_BIT_H

namespace std {
template <class T> T bit_ceil(T value) {
  if (value <= 1)
    return 1;
  --value;
  for (int shift = 1; shift < __builtin_sizeof<T>() * 8; shift *= 2)
    value |= value >> shift;
  return value + 1;
}
int __lg(long long n) {
  int result = -1;
  while (n > 0) {
    ++result;
    n >>= 1;
  }
  return result;
}
} // namespace std
template <class T> int __builtin_popcount(T n) {
  int result = 0;
  while (n) {
    n &= n - 1;
    ++result;
  }
  return result;
}
int __builtin_popcountll(unsigned long long n) { return __builtin_popcount(n); }

#endif
