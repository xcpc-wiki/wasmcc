int __stdlib_abs(int value) { return value < 0 ? -value : value; }

void __stdlib_exit(int code) { __builtin_exit(code); }
