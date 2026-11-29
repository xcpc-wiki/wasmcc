#ifndef _WASMCC_CPP_UNORDERED_SET_H
#define _WASMCC_CPP_UNORDERED_SET_H
#include <algorithm>
#include <utility>
#include <vector>

namespace std {
template <class T> class unordered_set {
  vector<T> values;

public:
  using value_type = T;
  using iterator = const value_type *;
  using const_iterator = iterator;
  using size_type = unsigned int;
  using difference_type = int;

  unordered_set() {}
  unordered_set(const unordered_set<T> &other) { values = other.values; }
  int size() { return values.size(); }
  int empty() { return values.empty(); }
  T *begin() { return values.begin(); }
  T *end() { return values.end(); }
  T *lower_bound(T value) {
    return std::lower_bound<T *, T>(begin(), end(), value);
  }
  T *upper_bound(T value) {
    return std::upper_bound<T *, T>(begin(), end(), value);
  }
  T *find(T value) {
    auto result = lower_bound(value);
    if (result != end() && *result == value)
      return result;
    return end();
  }
  int count(T value) { return find(value) != end(); }
  pair<T *, bool> insert(T value) {
    auto position = lower_bound(value);
    if (position != end() && *position == value)
      return pair<T *, bool>(position, false);
    position = values.insert(position, value);
    return pair<T *, bool>(position, true);
  }
  void push_back(T value) { insert(value); }
  int erase(T value) {
    auto position = find(value);
    if (position == end())
      return 0;
    values.erase(position);
    return 1;
  }
  void clear() { values.clear(); }
};
} // namespace std

#endif
