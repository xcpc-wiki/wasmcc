#ifndef _WASMCC_CPP_QUEUE_H
#define _WASMCC_CPP_QUEUE_H
#include <functional>
#include <vector>

namespace std {
template <class T> class queue {
  vector<T> values;
  int head;

public:
  using value_type = T;
  using size_type = unsigned int;

  queue() { head = 0; }
  queue(const queue<T> &other) {
    values = other.values;
    head = other.head;
  }
  int size() { return values.size() - head; }
  int empty() { return size() == 0; }
  T &front() { return values[head]; }
  T &back() { return values.back(); }
  void push(T value) { values.push_back(value); }
  void pop() { ++head; }
};
template <class T, class Container = vector<T>, class Compare = less<T>>
class priority_queue {
  Container values;
  Compare compare;

public:
  using value_type = T;
  using size_type = unsigned int;

  priority_queue() {}
  priority_queue(const priority_queue<T, Container, Compare> &other) {
    values = other.values;
  }
  int size() { return values.size(); }
  int empty() { return values.empty(); }
  T &top() { return values.front(); }
  void emplace(T value = T()) { push(value); }
  void push(T value) {
    values.push_back(value);
    int i = size() - 1;
    while (i > 0) {
      int parent = (i - 1) / 2;
      if (!compare(values[parent], values[i]))
        break;
      T saved = values[parent];
      values[parent] = values[i];
      values[i] = saved;
      i = parent;
    }
  }
  void pop() {
    values[0] = values.back();
    values.pop_back();
    int i = 0;
    while (i * 2 + 1 < size()) {
      int next = i * 2 + 1;
      if (next + 1 < size() && compare(values[next], values[next + 1]))
        ++next;
      if (!compare(values[i], values[next]))
        break;
      T saved = values[i];
      values[i] = values[next];
      values[next] = saved;
      i = next;
    }
  }
};
} // namespace std

#endif
