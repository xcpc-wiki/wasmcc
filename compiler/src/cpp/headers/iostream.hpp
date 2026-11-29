#ifndef _WASMCC_CPP_IOSTREAM_H
#define _WASMCC_CPP_IOSTREAM_H
#include <__wasmcc/wide_integer>
#include <cstdio>
#include <string>

template <int Signed> int __wasmcc_read_wide(__wide_integer<Signed> &result) {
  int length = 0;
  int c = __wasmcc_input_peek(length);
  while (c >= 0 && c <= 32)
    c = __wasmcc_input_peek(++length);
  bool negative = c == '-';
  if (negative || c == '+')
    c = __wasmcc_input_peek(++length);
  __wide_integer<Signed> value;
  int first_digit = length;
  while (c >= '0' && c <= '9') {
    value = value * 10 + (c - '0');
    c = __wasmcc_input_peek(++length);
  }
  __wasmcc_input_consume(length);
  if (length == first_digit)
    return 0;
  result = negative ? -value : value;
  return 1;
}

template <int Signed>
void __wasmcc_write_wide(int stream, __wide_integer<Signed> source) {
  __wide_integer<0> value(source.low, source.high);
  bool negative = Signed && source.high < 0;
  if (negative)
    value = -value;
  char digits[40];
  int start = 40;
  do {
    digits[--start] = (int)(value % 10) + '0';
    value /= 10;
  } while (value);
  if (negative)
    digits[--start] = '-';
  fwrite(digits + start, 1, 40 - start, stream);
}

namespace std {
class ios_base {
protected:
  int precision;
  char floatfield;

public:
  ios_base() : precision(6), floatfield('g') {}
  static bool sync_with_stdio(bool sync = true) {
    // C and C++ already share the same stdio buffers. Track the setting
    // and return its previous value without switching buffering modes.
    static bool synchronized = true;
    bool previous = synchronized;
    synchronized = sync;
    return previous;
  }
  void __set_precision(int digits) { precision = digits; }
  void __set_floatfield(char conversion) { floatfield = conversion; }
};
using ios = ios_base;
class ostream;
// Stream references allow user-defined operators to stay in C++.
class istream {
  bool failed;
  ostream *tied;

public:
  istream(ostream *stream = nullptr) : failed(false), tied(stream) {}
  ostream *tie() { return tied; }
  ostream *tie(ostream *stream) {
    ostream *previous = tied;
    tied = stream;
    return previous;
  }
  operator bool() { return !failed; }
  bool operator!() { return failed; }
  istream &operator>>(int &value) {
    if (!failed)
      failed = !__wasmcc_scan_int(&value);
    return *this;
  }
  istream &operator>>(unsigned int &value) {
    if (!failed)
      failed = scanf("%u", &value) != 1;
    return *this;
  }
  istream &operator>>(short &value) {
    if (!failed)
      failed = scanf("%hd", &value) != 1;
    return *this;
  }
  istream &operator>>(unsigned short &value) {
    if (!failed)
      failed = scanf("%hu", &value) != 1;
    return *this;
  }
  istream &operator>>(long &value) {
    if (!failed)
      failed = scanf("%ld", &value) != 1;
    return *this;
  }
  istream &operator>>(unsigned long &value) {
    if (!failed)
      failed = scanf("%lu", &value) != 1;
    return *this;
  }
  istream &operator>>(long long &value) {
    if (!failed)
      failed = scanf("%lld", &value) != 1;
    return *this;
  }
  istream &operator>>(unsigned long long &value) {
    if (!failed)
      failed = scanf("%llu", &value) != 1;
    return *this;
  }
  istream &operator>>(float &value) {
    if (!failed)
      failed = scanf("%f", &value) != 1;
    return *this;
  }
  istream &operator>>(double &value) {
    if (!failed)
      failed = scanf("%lf", &value) != 1;
    return *this;
  }
  istream &operator>>(char &value) {
    if (!failed)
      failed = scanf(" %c", &value) != 1;
    return *this;
  }
  istream &operator>>(signed char &value) {
    if (!failed)
      failed = scanf(" %c", (char *)&value) != 1;
    return *this;
  }
  istream &operator>>(unsigned char &value) {
    if (!failed)
      failed = scanf(" %c", (char *)&value) != 1;
    return *this;
  }
  istream &operator>>(bool &value) {
    int number;
    *this >> number;
    if (!failed)
      value = number != 0;
    return *this;
  }
  istream &operator>>(char *value) {
    if (!failed)
      failed = scanf("%s", value) != 1;
    return *this;
  }
  istream &operator>>(string &value) {
    if (!failed)
      failed = value.read() != 1;
    return *this;
  }
  template <int Signed> istream &operator>>(__wide_integer<Signed> &value) {
    if (!failed)
      failed = __wasmcc_read_wide(value) != 1;
    return *this;
  }
};
class ostream : public ios_base {
  ostream *tied;
  int destination;

public:
  ostream() : tied(nullptr), destination(stdout) {}
  explicit ostream(int stream) : tied(nullptr), destination(stream) {}
  ostream *tie() { return tied; }
  ostream *tie(ostream *stream) {
    ostream *previous = tied;
    tied = stream;
    return previous;
  }
  ostream &operator<<(int value) {
    fprintf(destination, "%d", value);
    return *this;
  }
  ostream &operator<<(unsigned int value) {
    fprintf(destination, "%u", value);
    return *this;
  }
  ostream &operator<<(short value) {
    fprintf(destination, "%hd", value);
    return *this;
  }
  ostream &operator<<(unsigned short value) {
    fprintf(destination, "%hu", value);
    return *this;
  }
  ostream &operator<<(long value) {
    fprintf(destination, "%ld", value);
    return *this;
  }
  ostream &operator<<(unsigned long value) {
    fprintf(destination, "%lu", value);
    return *this;
  }
  ostream &operator<<(long long value) {
    fprintf(destination, "%lld", value);
    return *this;
  }
  ostream &operator<<(unsigned long long value) {
    fprintf(destination, "%llu", value);
    return *this;
  }
  ostream &operator<<(float value) { return *this << (double)value; }
  ostream &operator<<(double value) {
    char format[5] = {'%', '.', '*', floatfield, '\0'};
    fprintf(destination, format, precision, value);
    return *this;
  }
  ostream &operator<<(char value) {
    fwrite(&value, 1, 1, destination);
    return *this;
  }
  ostream &operator<<(signed char value) { return *this << (char)value; }
  ostream &operator<<(unsigned char value) { return *this << (char)value; }
  ostream &operator<<(bool value) {
    fprintf(destination, "%d", value);
    return *this;
  }
  ostream &operator<<(ostream &(*manipulator)(ostream &)) {
    return manipulator(*this);
  }
  ostream &operator<<(ios_base &(*manipulator)(ios_base &)) {
    manipulator(*this);
    return *this;
  }
  ostream &operator<<(const char *value) {
    fprintf(destination, "%s", value);
    return *this;
  }
  ostream &operator<<(const string &value) { return *this << value.c_str(); }
  template <int Signed> ostream &operator<<(__wide_integer<Signed> value) {
    __wasmcc_write_wide(destination, value);
    return *this;
  }
};

inline ostream cout;
inline ostream cerr(stderr);
inline istream cin(&cout);
inline ostream &endl(ostream &stream) { return stream << '\n'; }
inline ios_base &fixed(ios_base &stream) {
  stream.__set_floatfield('f');
  return stream;
}
inline ios_base &scientific(ios_base &stream) {
  stream.__set_floatfield('e');
  return stream;
}
inline ios_base &defaultfloat(ios_base &stream) {
  stream.__set_floatfield('g');
  return stream;
}
} // namespace std

#endif
