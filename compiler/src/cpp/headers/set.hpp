#ifndef _WASMCC_CPP_SET_H
#define _WASMCC_CPP_SET_H
#include <algorithm>
#include <utility>
#include <vector>

namespace std {
template <class T> class set {
  vector<T> values;

public:
  using value_type = T;
  using iterator = const value_type *;
  using const_iterator = iterator;
  using size_type = unsigned int;
  using difference_type = int;

  set() {}
  set(const set<T> &other) { values = other.values; }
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
template <class T> class multiset {
  vector<T> values;

public:
  using value_type = T;
  using iterator = const value_type *;
  using const_iterator = iterator;
  using size_type = unsigned int;
  using difference_type = int;

  multiset() {}
  multiset(const multiset<T> &other) { values = other.values; }
  int size() { return values.size(); }
  int empty() { return values.empty(); }
  T *begin() { return values.begin(); }
  T *end() { return values.end(); }
  auto rbegin() { return reverse_iterator<T *>(end()); }
  auto rend() { return reverse_iterator<T *>(begin()); }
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
  int count(T value) { return upper_bound(value) - lower_bound(value); }
  T *insert(T value) {
    auto position = upper_bound(value);
    return values.insert(position, value);
  }
  void push_back(T value) { insert(value); }
  T *erase(T *position) { return values.erase(position); }
  T *erase(T *first, T *last) { return values.erase(first, last); }
  int erase(T value) {
    auto first = lower_bound(value), last = upper_bound(value);
    int n = last - first;
    values.erase(first, last);
    return n;
  }
  void clear() { values.clear(); }
};
} // namespace std

#endif
