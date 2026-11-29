#ifndef _WASMCC_STDIO_H
#define _WASMCC_STDIO_H

#include <stdarg.h>
#include <stddef.h>

#define stdin 0
#define stdout 1
#define stderr 2
#define EOF -1

int fprintf(int stream, const char *format, ...);
int printf(const char *format, ...);
int scanf(const char *format, ...);
int vfprintf(int stream, const char *format, va_list arguments);
int vprintf(const char *format, va_list arguments);
int vscanf(const char *format, va_list arguments);
int getchar(void);
int putchar(int value);
int puts(const char *text);
int getchar_unlocked(void);
int putchar_unlocked(int value);
size_t fread(void *destination, size_t size, size_t count, int stream);
size_t fwrite(const void *source, size_t size, size_t count, int stream);

// Internal checked decimal extraction used by <iostream>.
int __wasmcc_scan_int(int *destination);

// Internal input cursor access used by C++ formatted readers.
int __wasmcc_input_peek(int offset);
void __wasmcc_input_consume(int length);

#endif
