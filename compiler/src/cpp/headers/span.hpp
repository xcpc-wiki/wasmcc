#ifndef _WASMCC_CPP_SPAN_H
#define _WASMCC_CPP_SPAN_H

namespace std {
template <class T> class span {
  T *first;
  int count;

public:
  using value_type = T;
  using iterator = T *;
  using const_iterator = const value_type *;
  using size_type = unsigned int;
  using difference_type = int;

  span(T *begin, T *end) {
    first = begin;
    count = end - begin;
  }
  span(T *begin, int n) {
    first = begin;
    count = n;
  }
  T *begin() const { return first; }
  T *end() const { return first + count; }
  T *data() const { return first; }
  int size() const { return count; }
  bool empty() const { return count == 0; }
  T &operator[](int i) const { return first[i]; }
};

template <class T> span(T *, T *) -> span<T>;
template <class T> span(T *, int) -> span<T>;
} // namespace std

#endif
