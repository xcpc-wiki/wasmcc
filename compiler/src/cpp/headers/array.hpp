#ifndef _WASMCC_CPP_ARRAY_H
#define _WASMCC_CPP_ARRAY_H

namespace std {
template <class T, int N> class array {
  T *values;
  int initialized;

public:
  using value_type = T;
  using iterator = value_type *;
  using const_iterator = const value_type *;
  using size_type = unsigned int;
  using difference_type = int;

  array() {
    values = (T *)__builtin_allocate_array(N, __builtin_sizeof<T>());
    initialized = 0;
    for (int i = 0; i < N; i++)
      __builtin_initialize<T>(values + i, T());
  }
  array(const array<T, N> &other) {
    values = (T *)__builtin_allocate_array(N, __builtin_sizeof<T>());
    initialized = other.initialized;
    for (int i = 0; i < N; i++)
      __builtin_initialize<T>(values + i, other.values[i]);
  }
  ~array() {
    if (__builtin_needs_destroy<T>())
      for (int i = N; i > 0; --i)
        __builtin_destroy<T>(values + i - 1);
    __builtin_deallocate(values);
  }
  array<T, N> &operator=(const array<T, N> &other) {
    for (int i = 0; i < N; i++)
      values[i] = other.values[i];
    return *this;
  }
  T &operator[](int i) { return values[i]; }
  T *begin() { return values; }
  T *end() { return values + N; }
  T *data() { return values; }
  int size() { return N; }
  int empty() { return N == 0; }
  T &front() { return (*this)[0]; }
  T &back() { return (*this)[N - 1]; }
  void fill(T value) {
    for (int i = 0; i < N; i++)
      values[i] = value;
  }
  void push_back(T value) {
    values[initialized++] = value;
  }
};
} // namespace std

#endif
