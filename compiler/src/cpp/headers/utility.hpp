#ifndef _WASMCC_CPP_UTILITY_H
#define _WASMCC_CPP_UTILITY_H

namespace std {
template <class First, class Second> class pair {
public:
  First first;
  Second second;
  pair(First a = First(), Second b = Second()) : first(a), second(b) {}
  pair(const pair<First, Second> &other)
      : first(other.first), second(other.second) {}
  pair<First, Second> &operator=(const pair<First, Second> &other) {
    first = other.first;
    second = other.second;
    return *this;
  }
  bool operator<(const pair<First, Second> &other) {
    return first < other.first ||
           (first == other.first && second < other.second);
  }
  bool operator>(const pair<First, Second> &other) { return other < *this; }
  bool operator==(const pair<First, Second> &other) {
    return first == other.first && second == other.second;
  }
  bool operator!=(const pair<First, Second> &other) {
    return !(*this == other);
  }
  bool operator<=(const pair<First, Second> &other) { return !(other < *this); }
  bool operator>=(const pair<First, Second> &other) { return !(*this < other); }
};
template <class A, class B> pair<A, B> make_pair(A a, B b) {
  return pair<A, B>(a, b);
}

template <class T> void swap(T &a, T &b) {
  T value = a;
  a = b;
  b = value;
}
} // namespace std

#endif
