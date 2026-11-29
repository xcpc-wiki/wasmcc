#ifndef _WASMCC_CPP_ALGORITHM_H
#define _WASMCC_CPP_ALGORITHM_H
#include <__wasmcc/minmax>
#include <initializer_list>
#include <utility>

namespace std {
template <class Iterator> void sort(Iterator first, Iterator last) {
  if (last - first < 2)
    return;
  auto left = first, right = last - 1;
  auto pivot = *(first + (last - first) / 2);
  while (left <= right) {
    while (*left < pivot)
      ++left;
    while (pivot < *right)
      --right;
    if (left <= right) {
      auto value = *left;
      *left = *right;
      *right = value;
      ++left;
      --right;
    }
  }
  if (first < right + 1)
    sort<Iterator>(first, right + 1);
  if (left < last)
    sort<Iterator>(left, last);
}
template <class Iterator> void reverse(Iterator first, Iterator last) {
  while (first < last) {
    --last;
    if (first >= last)
      break;
    auto value = *first;
    *first = *last;
    *last = value;
    ++first;
  }
}
template <class Iterator, class T>
void fill(Iterator first, Iterator last, T value) {
  while (first != last) {
    *first = value;
    ++first;
  }
}
template <class Iterator, class T>
Iterator lower_bound(Iterator first, Iterator last, T value) {
  while (first < last) {
    auto middle = first + (last - first) / 2;
    if (*middle < value)
      first = middle + 1;
    else
      last = middle;
  }
  return first;
}
template <class Iterator, class T>
Iterator upper_bound(Iterator first, Iterator last, T value) {
  while (first < last) {
    auto middle = first + (last - first) / 2;
    if (*middle <= value)
      first = middle + 1;
    else
      last = middle;
  }
  return first;
}
template <class Iterator> Iterator unique(Iterator first, Iterator last) {
  if (first == last)
    return last;
  auto out = first;
  while (++first != last)
    if (*out != *first)
      *++out = *first;
  return out + 1;
}
template <class Iterator, class T>
int binary_search(Iterator first, Iterator last, T value) {
  auto position = lower_bound<Iterator, T>(first, last, value);
  return position != last && *position == value;
}
template <class Iterator, class T>
Iterator find(Iterator first, Iterator last, T value) {
  while (first != last && *first != value)
    ++first;
  return first;
}
template <class Iterator, class T>
int count(Iterator first, Iterator last, T value) {
  int result = 0;
  while (first != last) {
    if (*first == value)
      ++result;
    ++first;
  }
  return result;
}
template <class Iterator> int is_sorted(Iterator first, Iterator last) {
  if (first == last)
    return 1;
  auto next = first + 1;
  while (next != last) {
    if (*next < *first)
      return 0;
    first = next;
    ++next;
  }
  return 1;
}
template <class Iterator> Iterator min_element(Iterator first, Iterator last) {
  auto result = first;
  while (first != last) {
    if (*first < *result)
      result = first;
    ++first;
  }
  return result;
}
template <class Iterator> Iterator max_element(Iterator first, Iterator last) {
  auto result = first;
  while (first != last) {
    if (*first > *result)
      result = first;
    ++first;
  }
  return result;
}
template <class T> T min(const initializer_list<T> &values) {
  auto result = values.begin();
  auto last = values.end();
  for (auto first = result + 1; first != last; ++first)
    if (*first < *result)
      result = first;
  return *result;
}
template <class T> T max(const initializer_list<T> &values) {
  auto result = values.begin();
  auto last = values.end();
  for (auto first = result + 1; first != last; ++first)
    if (*result < *first)
      result = first;
  return *result;
}
template <class T, class Compare>
T min(const initializer_list<T> &values, Compare compare) {
  auto result = values.begin();
  auto last = values.end();
  for (auto first = result + 1; first != last; ++first)
    if (compare(*first, *result))
      result = first;
  return *result;
}
template <class T, class Compare>
T max(const initializer_list<T> &values, Compare compare) {
  auto result = values.begin();
  auto last = values.end();
  for (auto first = result + 1; first != last; ++first)
    if (compare(*result, *first))
      result = first;
  return *result;
}
template <class Iterator, class T>
Iterator fill_n(Iterator first, int n, T value) {
  for (int i = 0; i < n; i++) {
    *first = value;
    ++first;
  }
  return first;
}
template <class Iterator>
Iterator rotate(Iterator first, Iterator middle, Iterator last) {
  Iterator result = first + (last - middle);
  reverse(first, middle);
  reverse(middle, last);
  reverse(first, last);
  return result;
}
template <class Iterator, class Compare>
void sort(Iterator first, Iterator last, Compare compare) {
  if (last - first < 2)
    return;
  auto left = first, right = last - 1;
  auto pivot = *(first + (last - first) / 2);
  while (left <= right) {
    while (compare(*left, pivot))
      ++left;
    while (compare(pivot, *right))
      --right;
    if (left <= right) {
      auto value = *left;
      *left = *right;
      *right = value;
      ++left;
      --right;
    }
  }
  if (first < right + 1)
    sort<Iterator, Compare>(first, right + 1, compare);
  if (left < last)
    sort<Iterator, Compare>(left, last, compare);
}
template <class Iterator> int next_permutation(Iterator first, Iterator last) {
  if (first == last)
    return 0;
  auto i = last - 1;
  if (i == first)
    return 0;
  while (1) {
    auto next = i;
    --i;
    if (*i < *next) {
      auto j = last;
      while (*i >= *--j) {
      }
      swap(*i, *j);
      reverse(next, last);
      return 1;
    }
    if (i == first) {
      reverse(first, last);
      return 0;
    }
  }
}
template <class Iterator> int prev_permutation(Iterator first, Iterator last) {
  if (first == last)
    return 0;
  auto i = last - 1;
  if (i == first)
    return 0;
  while (1) {
    auto next = i;
    --i;
    if (*i > *next) {
      auto j = last;
      while (*i <= *--j) {
      }
      swap(*i, *j);
      reverse(next, last);
      return 1;
    }
    if (i == first) {
      reverse(first, last);
      return 0;
    }
  }
}
template <class T> T clamp(T value, T low, T high) {
  return min(max(value, low), high);
}
template <class Iterator, class Output>
Output copy(Iterator first, Iterator last, Output out) {
  while (first != last) {
    *out = *first;
    ++out;
    ++first;
  }
  return out;
}
template <class Iterator, class Size, class Output>
Output copy_n(Iterator first, Size count, Output out) {
  for (Size i = 0; i < count; ++i) {
    *out = *first;
    ++out;
    ++first;
  }
  return out;
}
template <class Iterator, class T>
Iterator remove(Iterator first, Iterator last, T value) {
  auto out = first;
  while (first != last) {
    if (*first != value) {
      *out = *first;
      ++out;
    }
    ++first;
  }
  return out;
}
} // namespace std

#endif
