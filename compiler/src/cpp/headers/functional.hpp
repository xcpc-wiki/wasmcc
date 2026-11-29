#ifndef _WASMCC_CPP_FUNCTIONAL_H
#define _WASMCC_CPP_FUNCTIONAL_H

namespace std {
template <class Signature> class function;
template <class T = void> struct plus {
  template <class U> auto operator()(const U &a, const U &b) { return a + b; }
};
template <class T> class less {
public:
  less() {}
  less(const less<T> &other) {}
  bool operator()(const T &a, const T &b) { return a < b; }
};
template <class T> class greater {
public:
  greater() {}
  greater(const greater<T> &other) {}
  bool operator()(const T &a, const T &b) { return a > b; }
};
} // namespace std

#endif
