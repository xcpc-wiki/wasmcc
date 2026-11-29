#include <stddef.h>

size_t __string_strlen(const char *text) {
  size_t length = 0;
  while (text[length])
    ++length;
  return length;
}

int __string_strcmp(const char *first, const char *second) {
  size_t position = 0;
  while (first[position] && first[position] == second[position])
    ++position;
  return (first[position] & 255) - (second[position] & 255);
}

char *__string_strcpy(char *destination, const char *source) {
  size_t position = 0;
  while (source[position]) {
    destination[position] = source[position];
    ++position;
  }
  destination[position] = 0;
  return destination;
}

void *__string_memcpy(void *destination, const void *source, size_t count) {
  char *out = (char *)destination;
  const char *in = (const char *)source;
  for (size_t position = 0; position < count; ++position)
    out[position] = in[position];
  return destination;
}

void *__string_memset(void *destination, int value, size_t count) {
  char *bytes = (char *)destination;
  for (size_t position = 0; position < count; ++position)
    bytes[position] = value;
  return destination;
}
