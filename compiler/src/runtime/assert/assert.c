void __stdio___wasmcc_assert_fail(const char *file, int line,
                                   const char *condition) {
  __stdio_fprintf(2, "%s:%d: Assertion '%s' failed.\n", file, line, condition);
  __builtin_trap();
}
