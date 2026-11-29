#ifndef _WASMCC_CPP_CSTRING_H
#define _WASMCC_CPP_CSTRING_H

#include <string.h>

namespace std {
using ::memcpy;
using ::memset;
using ::size_t;
using ::strcmp;
using ::strcpy;
using ::strlen;
} // namespace std

#endif
