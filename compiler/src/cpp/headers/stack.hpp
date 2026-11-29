#ifndef _WASMCC_CPP_STACK_H
#define _WASMCC_CPP_STACK_H
#include <vector>

namespace std {
template <class T> class stack {
  vector<T> values;

public:
  using value_type = T;
  using size_type = unsigned int;

  stack() {}
  stack(const stack<T> &other) { values = other.values; }
  int size() { return values.size(); }
  int empty() { return values.empty(); }
  T &top() { return values.back(); }
  void push(T value) { values.push_back(value); }
  void pop() { values.pop_back(); }
};
} // namespace std

#endif
