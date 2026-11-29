#ifndef _WASMCC_CPP_NUMERIC_H
#define _WASMCC_CPP_NUMERIC_H
#include <cstdlib>

namespace std {
template <class T> T gcd(T a, T b) {
  a = abs(a);
  b = abs(b);
  while (b != 0) {
    T saved = b;
    b = a % b;
    a = saved;
  }
  return a;
}
template <class T> T lcm(T a, T b) {
  if (a == 0 || b == 0)
    return 0;
  return abs(a / gcd<T>(a, b) * b);
}
template <class Iterator, class T>
void iota(Iterator first, Iterator last, T value) {
  while (first != last) {
    *first = value;
    ++value;
    ++first;
  }
}
template <class Iterator, class T>
T accumulate(Iterator first, Iterator last, T value) {
  while (first != last) {
    value += *first;
    ++first;
  }
  return value;
}
template <class T> T __gcd(T a, T b) { return gcd(a, b); }
} // namespace std

#endif
