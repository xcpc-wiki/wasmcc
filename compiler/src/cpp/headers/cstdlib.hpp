#ifndef _WASMCC_CPP_CSTDLIB_H
#define _WASMCC_CPP_CSTDLIB_H

#include <stdlib.h>

template <class T> T abs(T a) { return a < 0 ? -a : a; }

int rand() {
  static unsigned int state = 1;
  state = state * 1103515245u + 12345u;
  return int((state >> 16) & 32767u);
}

namespace std {
using ::abs;
using ::exit;
using ::rand;
using ::size_t;
} // namespace std

#endif
