#ifndef _WASMCC_CPP_LIMITS_H
#define _WASMCC_CPP_LIMITS_H

// Target scalar limits; long double uses the same representation as double.
namespace std {
template <class T> class numeric_limits {};
template <> class numeric_limits<short> {
public:
  static short max() { return 32767; }
  static short min() { return (-32767 - 1); }
  static short lowest() { return (-32767 - 1); }
};
template <> class numeric_limits<unsigned short> {
public:
  static unsigned short max() { return 65535; }
  static unsigned short min() { return 0; }
  static unsigned short lowest() { return 0; }
};
template <> class numeric_limits<int> {
public:
  static int max() { return 2147483647; }
  static int min() { return (-2147483647 - 1); }
  static int lowest() { return (-2147483647 - 1); }
};
template <> class numeric_limits<unsigned int> {
public:
  static unsigned int max() { return 4294967295u; }
  static unsigned int min() { return 0u; }
  static unsigned int lowest() { return 0u; }
};
template <> class numeric_limits<long> {
public:
  static long max() { return 2147483647L; }
  static long min() { return (-2147483647L - 1L); }
  static long lowest() { return (-2147483647L - 1L); }
};
template <> class numeric_limits<unsigned long> {
public:
  static unsigned long max() { return 4294967295UL; }
  static unsigned long min() { return 0UL; }
  static unsigned long lowest() { return 0UL; }
};
template <> class numeric_limits<long long> {
public:
  static long long max() { return 9223372036854775807ll; }
  static long long min() { return (-9223372036854775807ll - 1); }
  static long long lowest() { return (-9223372036854775807ll - 1); }
};
template <> class numeric_limits<unsigned long long> {
public:
  static unsigned long long max() { return 18446744073709551615ull; }
  static unsigned long long min() { return 0ull; }
  static unsigned long long lowest() { return 0ull; }
};
template <> class numeric_limits<char> {
public:
  static char max() { return 255; }
  static char min() { return 0; }
  static char lowest() { return 0; }
};
template <> class numeric_limits<bool> {
public:
  static bool max() { return true; }
  static bool min() { return false; }
  static bool lowest() { return false; }
};
template <> class numeric_limits<float> {
public:
  static float max() { return 3.4028234663852886e38f; }
  static float min() { return 1.1754943508222875e-38f; }
  static float lowest() { return -3.4028234663852886e38f; }
};
template <> class numeric_limits<double> {
public:
  static double max() { return 1.7976931348623157e308; }
  static double min() { return 2.2250738585072014e-308; }
  static double lowest() { return -1.7976931348623157e308; }
};
} // namespace std

#endif
