#ifndef _WASMCC_CPP_INITIALIZER_LIST_H
#define _WASMCC_CPP_INITIALIZER_LIST_H
#include <vector>

namespace std {
template <class T> class initializer_list {
  vector<T> values;

public:
  using value_type = T;
  using iterator = const value_type *;
  using const_iterator = iterator;
  using size_type = unsigned int;

  initializer_list() {}
  void push_back(T value) { values.push_back(value); }
  T *begin() const { return values.begin(); }
  T *end() const { return values.end(); }
  int size() const { return values.size(); }
};
} // namespace std

#endif
