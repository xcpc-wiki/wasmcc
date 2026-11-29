#include <__wasmcc/assert>

#undef assert
#ifdef NDEBUG
#define assert(condition) ((void)0)
#else
#define assert(condition)                                                           \
  ((condition) ? (void)0 : __wasmcc_assert_fail(__FILE__, __LINE__, #condition))
#endif
