#ifndef _WASMCC_CPP_MINMAX_H
#define _WASMCC_CPP_MINMAX_H

namespace std {
template <class T> T min(T a, T b) { return a < b ? a : b; }
template <class T> T max(T a, T b) { return a > b ? a : b; }
} // namespace std

#endif
