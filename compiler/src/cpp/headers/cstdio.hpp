#ifndef _WASMCC_CPP_CSTDIO_H
#define _WASMCC_CPP_CSTDIO_H

#include <stdio.h>

namespace std {
using ::fprintf;
using ::fread;
using ::fwrite;
using ::getchar;
using ::getchar_unlocked;
using ::printf;
using ::putchar;
using ::putchar_unlocked;
using ::puts;
using ::scanf;
using ::size_t;
using ::va_list;
using ::vfprintf;
using ::vprintf;
using ::vscanf;
} // namespace std

#endif
