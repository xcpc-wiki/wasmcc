#ifndef _WASMCC_CPP_ARRAY_CAPTURE_H
#define _WASMCC_CPP_ARRAY_CAPTURE_H

// Copying a captured array uses the same element construction as vector.
template <class T> T *__copy_array(T *source, int n) {
  T *destination = (T *)__builtin_allocate_array(n, __builtin_sizeof<T>());
  for (int i = 0; i < n; i++)
    __builtin_initialize<T>(destination + i, source[i]);
  return destination;
}

#endif
