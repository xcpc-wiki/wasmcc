#ifndef _WASMCC_STRING_H
#define _WASMCC_STRING_H

#include <stddef.h>

size_t strlen(const char *text);
int strcmp(const char *first, const char *second);
char *strcpy(char *destination, const char *source);
void *memcpy(void *destination, const void *source, size_t count);
void *memset(void *destination, int value, size_t count);

#endif
