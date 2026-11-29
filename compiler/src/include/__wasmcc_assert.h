#ifndef _WASMCC_ASSERT_DETAIL_H
#define _WASMCC_ASSERT_DETAIL_H

void __wasmcc_assert_fail(const char *file, int line, const char *condition);

#define __wasmcc_checked_assert(condition)                                           \
  ((condition) ? (void)0 : __wasmcc_assert_fail(__FILE__, __LINE__, #condition))

#endif
