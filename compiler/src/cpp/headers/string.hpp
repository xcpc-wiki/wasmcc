#ifndef _WASMCC_CPP_STRING_H
#define _WASMCC_CPP_STRING_H
#include <__wasmcc/minmax>
#include <cstdio>
#include <iterator>
#include <vector>

namespace std {
class string {
  vector<char> bytes;

public:
  using value_type = char;
  using iterator = value_type *;
  using const_iterator = const value_type *;
  using size_type = unsigned int;
  using difference_type = int;

  static const int npos = -1;
  string() { bytes.push_back(0); }
  string(const char *text) {
    for (int i = 0; text[i] != 0; i++)
      bytes.push_back(text[i]);
    bytes.push_back(0);
  }
  string(const char *first, const char *last) {
    while (first != last) {
      bytes.push_back(*first);
      ++first;
    }
    bytes.push_back(0);
  }
  string(int n, char value) {
    bytes.resize(n, value);
    bytes.push_back(0);
  }
  string(const string &other) { bytes = other.bytes; }
  string &operator=(const string &other) {
    bytes = other.bytes;
    return *this;
  }
  int size() { return bytes.size() - 1; }
  int length() { return size(); }
  int empty() { return size() == 0; }
  char *c_str() { return bytes.begin(); }
  char *data() { return bytes.begin(); }
  char *begin() { return bytes.begin(); }
  char *end() { return bytes.end() - 1; }
  char &operator[](int i) { return bytes[i]; }
  char &front() { return bytes[0]; }
  char &back() { return bytes[size() - 1]; }
  void push_back(char c) {
    bytes.back() = c;
    bytes.push_back(0);
  }
  void pop_back() {
    bytes.pop_back();
    bytes.back() = 0;
  }
  void clear() {
    bytes.clear();
    bytes.push_back(0);
  }
  char *erase(char *position) { return bytes.erase(position); }
  char *erase(char *first, char *last) { return bytes.erase(first, last); }
  string &erase(int start, int n = 2147483647) {
    if (start < 0 || start > size())
      __builtin_trap();
    bytes.erase(begin() + start, begin() + start + min(n, size() - start));
    return *this;
  }
  char *insert(char *position, char c) { return bytes.insert(position, c); }
  auto rbegin() { return reverse_iterator<char *>(end()); }
  auto rend() { return reverse_iterator<char *>(begin()); }
  void reserve(int n) { bytes.reserve(n + 1); }
  void resize(int n, char value = 0) {
    int old = size();
    bytes.resize(n + 1);
    for (int i = old; i < n; i++)
      bytes[i] = value;
    bytes[n] = 0;
  }
  string substr(int start, int count = 2147483647) {
    if (start < 0 || start > size())
      __builtin_trap();
    count = min(count, size() - start);
    string result;
    for (int i = 0; i < count; i++)
      result.push_back(bytes[start + i]);
    return result;
  }
  int find(char c, int start = 0) {
    for (int i = start; i < size(); i++)
      if (bytes[i] == c)
        return i;
    return -1;
  }
  int find(const string &other, int start = 0) {
    for (int i = start; i + other.size() <= size(); i++) {
      int j = 0;
      while (j < other.size() && bytes[i + j] == other.bytes[j])
        ++j;
      if (j == other.size())
        return i;
    }
    return -1;
  }
  int compare(const string &other) {
    int n = min(size(), other.size());
    for (int i = 0; i < n; i++)
      if (bytes[i] != other.bytes[i])
        return bytes[i] < other.bytes[i] ? -1 : 1;
    return size() == other.size() ? 0 : (size() < other.size() ? -1 : 1);
  }
  bool operator==(const string &other) { return compare(other) == 0; }
  bool operator!=(const string &other) { return compare(other) != 0; }
  bool operator<(const string &other) { return compare(other) < 0; }
  bool operator>(const string &other) { return compare(other) > 0; }
  bool operator<=(const string &other) { return compare(other) <= 0; }
  bool operator>=(const string &other) { return compare(other) >= 0; }
  string &operator+=(const string &other) {
    int n = other.size();
    for (int i = 0; i < n; i++)
      push_back(other.bytes[i]);
    return *this;
  }
  string &operator+=(char c) {
    push_back(c);
    return *this;
  }
  string operator+(const string &other) {
    string result = *this;
    result += other;
    return result;
  }
  string operator+(char c) {
    string result = *this;
    result.push_back(c);
    return result;
  }
  int read() {
    clear();
    int length = 0;
    int c = __wasmcc_input_peek(length);
    while (c >= 0 && c <= 32)
      c = __wasmcc_input_peek(++length);
    bool any = c > 32;
    while (c > 32) {
      push_back(c);
      c = __wasmcc_input_peek(++length);
    }
    __wasmcc_input_consume(length);
    return any ? 1 : -1;
  }
};
} // namespace std

#endif
