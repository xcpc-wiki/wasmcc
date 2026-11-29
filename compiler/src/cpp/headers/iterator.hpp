#ifndef _WASMCC_CPP_ITERATOR_H
#define _WASMCC_CPP_ITERATOR_H

namespace std {
template <class Iterator> int distance(Iterator first, Iterator last) {
  return last - first;
}
template <class Iterator> Iterator next(Iterator it, int n = 1) {
  for (int i = 0; i < n; i++)
    ++it;
  return it;
}
template <class Iterator> Iterator prev(Iterator it, int n = 1) {
  for (int i = 0; i < n; i++)
    --it;
  return it;
}
template <class Iterator> void advance(Iterator &it, int n) {
  if (n >= 0)
    while (n--)
      ++it;
  else
    while (n++)
      --it;
}
template <class Iterator> class reverse_iterator {
  Iterator current;

public:
  reverse_iterator(Iterator value = Iterator()) { current = value; }
  reverse_iterator(const reverse_iterator<Iterator> &other) {
    current = other.current;
  }
  reverse_iterator<Iterator> &
  operator=(const reverse_iterator<Iterator> &other) {
    current = other.current;
    return *this;
  }
  auto &operator*() {
    auto it = current;
    --it;
    return *it;
  }
  reverse_iterator<Iterator> &operator++() {
    --current;
    return *this;
  }
  reverse_iterator<Iterator> &operator--() {
    ++current;
    return *this;
  }
  reverse_iterator<Iterator> operator++(int) {
    auto old = *this;
    --current;
    return old;
  }
  reverse_iterator<Iterator> operator--(int) {
    auto old = *this;
    ++current;
    return old;
  }
  Iterator base() { return current; }
  reverse_iterator<Iterator> &operator+=(int n) {
    current -= n;
    return *this;
  }
  reverse_iterator<Iterator> &operator-=(int n) {
    current += n;
    return *this;
  }
  reverse_iterator<Iterator> operator+(int n) {
    return reverse_iterator<Iterator>(current - n);
  }
  reverse_iterator<Iterator> operator-(int n) {
    return reverse_iterator<Iterator>(current + n);
  }
  bool operator==(const reverse_iterator<Iterator> &other) {
    return current == other.current;
  }
  bool operator!=(const reverse_iterator<Iterator> &other) {
    return current != other.current;
  }
  bool operator<(const reverse_iterator<Iterator> &other) {
    return current > other.current;
  }
  bool operator>(const reverse_iterator<Iterator> &other) {
    return current < other.current;
  }
  bool operator<=(const reverse_iterator<Iterator> &other) {
    return current >= other.current;
  }
  bool operator>=(const reverse_iterator<Iterator> &other) {
    return current <= other.current;
  }
  int operator-(const reverse_iterator<Iterator> &other) {
    return other.current - current;
  }
};
} // namespace std

#endif
