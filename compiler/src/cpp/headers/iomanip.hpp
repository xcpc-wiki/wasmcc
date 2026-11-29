#ifndef _WASMCC_CPP_IOMANIP_H
#define _WASMCC_CPP_IOMANIP_H

#include <iostream>

namespace std {
struct __precision { int value; };
inline __precision setprecision(int precision) { return {precision}; }
inline ostream &operator<<(ostream &stream, const __precision &precision) {
  stream.__set_precision(precision.value);
  return stream;
}
} // namespace std

#endif
