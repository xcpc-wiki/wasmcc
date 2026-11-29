#ifndef _WASMCC_CPP_COMPLEX_H
#define _WASMCC_CPP_COMPLEX_H
#include <cmath>

namespace std {
template <class T> class complex {
  T re, im;

public:
  complex(T real = 0, T imag = 0) {
    re = real;
    im = imag;
  }
  T real() const { return re; }
  T imag() const { return im; }
  void real(T value) { re = value; }
  void imag(T value) { im = value; }
  complex<T> operator+() const { return *this; }
  complex<T> operator-() const { return complex<T>(-re, -im); }
  complex<T> &operator+=(const complex<T> &b) {
    re += b.re;
    im += b.im;
    return *this;
  }
  complex<T> &operator-=(const complex<T> &b) {
    re -= b.re;
    im -= b.im;
    return *this;
  }
  complex<T> &operator*=(const complex<T> &b) {
    T r = re * b.re - im * b.im;
    im = re * b.im + im * b.re;
    re = r;
    return *this;
  }
  complex<T> &operator/=(const complex<T> &b) {
    T norm = b.re * b.re + b.im * b.im;
    T r = (re * b.re + im * b.im) / norm;
    im = (im * b.re - re * b.im) / norm;
    re = r;
    return *this;
  }
  complex<T> &operator+=(T b) {
    re += b;
    return *this;
  }
  complex<T> &operator-=(T b) {
    re -= b;
    return *this;
  }
  complex<T> &operator*=(T b) {
    re *= b;
    im *= b;
    return *this;
  }
  complex<T> &operator/=(T b) {
    re /= b;
    im /= b;
    return *this;
  }
  complex<T> operator+(complex<T> b) const {
    b += *this;
    return b;
  }
  complex<T> operator-(complex<T> b) const {
    return complex<T>(re - b.re, im - b.im);
  }
  complex<T> operator*(complex<T> b) const {
    b *= *this;
    return b;
  }
  complex<T> operator/(complex<T> b) const {
    complex<T> value = *this;
    value /= b;
    return value;
  }
  complex<T> operator+(T b) const { return complex<T>(re + b, im); }
  complex<T> operator-(T b) const { return complex<T>(re - b, im); }
  complex<T> operator*(T b) const { return complex<T>(re * b, im * b); }
  complex<T> operator/(T b) const { return complex<T>(re / b, im / b); }
  bool operator==(const complex<T> &b) const {
    return re == b.re && im == b.im;
  }
  bool operator!=(const complex<T> &b) const { return !(*this == b); }
};
template <class T> T real(const complex<T> &value) { return value.real(); }
template <class T> T imag(const complex<T> &value) { return value.imag(); }
template <class T> complex<T> conj(const complex<T> &value) {
  return complex<T>(value.real(), -value.imag());
}
template <class T> T norm(const complex<T> &value) {
  return value.real() * value.real() + value.imag() * value.imag();
}
template <class T> T abs(const complex<T> &value) { return sqrt(norm(value)); }
template <class T> complex<T> polar(T magnitude, T angle = 0) {
  return complex<T>(magnitude * cos(angle), magnitude * sin(angle));
}
} // namespace std

#endif
