#ifndef _WASMCC_CPP_OPTIONAL_H
#define _WASMCC_CPP_OPTIONAL_H
#include <__wasmcc/assert>

namespace std {
template <class T> class optional {
  T *stored;
  bool engaged;

public:
  optional() {
    stored = (T *)0;
    engaged = false;
  }
  optional(T value) {
    stored = (T *)0;
    engaged = false;
    *this = value;
  }
  optional(const optional<T> &other) {
    stored = (T *)0;
    engaged = false;
    if (other.has_value())
      *this = other.value();
  }
  ~optional() {
    reset();
    __builtin_deallocate(stored);
  }
  optional<T> &operator=(T value) {
    if (engaged)
      stored[0] = value;
    else {
      if (!stored)
        stored = (T *)__builtin_allocate(__builtin_sizeof<T>());
      __builtin_initialize<T>(stored, value);
      engaged = true;
    }
    return *this;
  }
  optional<T> &operator=(const optional<T> &other) {
    if (other.has_value())
      *this = other.value();
    else
      reset();
    return *this;
  }
  bool has_value() const { return engaged; }
  explicit operator bool() const { return engaged; }
  T &value() const {
    __wasmcc_checked_assert(engaged);
    return stored[0];
  }
  T &operator*() const { return stored[0]; }
  void reset() {
    if (engaged) {
      __builtin_destroy<T>(stored);
      engaged = false;
    }
  }
};
} // namespace std

#endif
