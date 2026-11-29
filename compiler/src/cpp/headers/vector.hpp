#ifndef _WASMCC_CPP_VECTOR_H
#define _WASMCC_CPP_VECTOR_H
#include <__wasmcc/assert>
#include <__wasmcc/minmax>
#include <iterator>

namespace std {
template <class T> class initializer_list;
template <class T> class vector {
  T *storage;
  int count, allocated;

public:
  using value_type = T;
  using iterator = value_type *;
  using const_iterator = const value_type *;
  using size_type = unsigned int;
  using difference_type = int;

  vector(int n = 0, T value = T()) {
    storage = (T *)__builtin_allocate_array(n, __builtin_sizeof<T>());
    count = n;
    allocated = n;
    for (int i = 0; i < n; i++)
      __builtin_initialize<T>(storage + i, value);
  }
  vector(T *first, T *last) {
    count = 0;
    allocated = 0;
    storage = (T *)0;
    while (first != last) {
      push_back(*first);
      ++first;
    }
  }
  template <class Iterator> vector(Iterator first, Iterator last) {
    count = 0;
    allocated = 0;
    storage = (T *)0;
    while (first != last) {
      push_back(*first);
      ++first;
    }
  }
  vector(const vector<T> &other) {
    count = other.count;
    allocated = count;
    storage = (T *)__builtin_allocate_array(count, __builtin_sizeof<T>());
    for (int i = 0; i < count; i++)
      __builtin_initialize<T>(storage + i, other.storage[i]);
  }
  ~vector() {
    clear();
    __builtin_deallocate(storage);
  }
  vector<T> &operator=(const vector<T> &other) {
    if (storage != other.storage) {
      resize(other.count);
      for (int i = 0; i < count; i++)
        storage[i] = other.storage[i];
    }
    return *this;
  }
  T &operator[](int i) { return storage[i]; }
  int size() { return count; }
  int capacity() { return allocated; }
  int empty() { return count == 0; }
  T *begin() { return storage; }
  auto rbegin() { return reverse_iterator<T *>(end()); }
  auto rend() { return reverse_iterator<T *>(begin()); }
  T &at(int i) {
    __wasmcc_checked_assert(i >= 0 && i < count);
    return storage[i];
  }
  T *data() { return storage; }
  T &emplace_back(T value = T()) {
    push_back(value);
    return back();
  }
  void assign(int n, T value = T()) {
    clear();
    resize(n, value);
  }
  void assign(T *first, T *last) {
    vector<T> values(first, last);
    *this = values;
  }
  bool operator==(const vector<T> &other) {
    if (count != other.count)
      return false;
    for (int i = 0; i < count; i++)
      if (storage[i] != other.storage[i])
        return false;
    return true;
  }
  bool operator!=(const vector<T> &other) { return !(*this == other); }
  bool operator<(const vector<T> &other) {
    int n = min(count, other.count);
    for (int i = 0; i < n; i++)
      if (storage[i] != other.storage[i])
        return storage[i] < other.storage[i];
    return count < other.count;
  }
  T *end() { return storage + count; }
  T &front() { return (*this)[0]; }
  T &back() { return (*this)[count - 1]; }
  void reserve(int n) {
    if (n <= allocated)
      return;
    T *next = (T *)__builtin_allocate_array(n, __builtin_sizeof<T>());
    for (int i = 0; i < count; i++)
      __builtin_initialize<T>(next + i, storage[i]);
    if (__builtin_needs_destroy<T>())
      for (int i = count; i > 0; --i)
        __builtin_destroy<T>(storage + i - 1);
    __builtin_deallocate(storage);
    storage = next;
    allocated = n;
  }
  void push_back(T value) {
    if (count == allocated)
      reserve(max(1, allocated * 2));
    __builtin_initialize<T>(storage + count, value);
    ++count;
  }
  void pop_back() {
    --count;
    __builtin_destroy<T>(storage + count);
  }
  void clear() {
    if (__builtin_needs_destroy<T>())
      for (int i = count; i > 0; --i)
        __builtin_destroy<T>(storage + i - 1);
    count = 0;
  }
  void resize(int n, T value = T()) {
    reserve(n);
    for (int i = count; i < n; i++)
      __builtin_initialize<T>(storage + i, value);
    if (__builtin_needs_destroy<T>())
      for (int i = count; i > n; --i)
        __builtin_destroy<T>(storage + i - 1);
    count = n;
  }
  T *erase(T *first, T *last) {
    int start = first - storage, finish = last - storage;
    for (int i = finish; i < count; i++)
      storage[start + i - finish] = storage[i];
    int next_count = count - (finish - start);
    if (__builtin_needs_destroy<T>())
      for (int i = count; i > next_count; --i)
        __builtin_destroy<T>(storage + i - 1);
    count = next_count;
    return storage + start;
  }
  T *erase(T *position) { return erase(position, position + 1); }
  T *insert(T *position, int n, T value) {
    int i = position - storage;
    for (int j = 0; j < n; j++)
      insert(begin() + i + j, value);
    return begin() + i;
  }
  T *insert(T *position, T *first, T *last) {
    int i = position - storage;
    vector<T> values(first, last);
    for (int j = 0; j < values.size(); j++)
      insert(begin() + i + j, values[j]);
    return begin() + i;
  }
  T *insert(T *position, const initializer_list<T> &values) {
    return insert(position, values.begin(), values.end());
  }
  T *insert(T *position, T value) {
    int index = position - storage;
    push_back(value);
    for (int i = count - 1; i > index; i--)
      storage[i] = storage[i - 1];
    storage[index] = value;
    return storage + index;
  }
};

template <class T> vector(int, T) -> vector<T>;
template <class T> vector(T *, T *) -> vector<T>;
template <class T>
vector(reverse_iterator<T *>, reverse_iterator<T *>) -> vector<T>;
template <class T> vector(const vector<T> &) -> vector<T>;
} // namespace std

#include <initializer_list>

#endif
