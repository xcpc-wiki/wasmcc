#include <limits.h>
#include <stdarg.h>
#include <stddef.h>

// Eight little-endian i32s at the exported stdio address: the input range,
// then one pointer/length/capacity triple per output stream.
#define INPUT_CURSOR 0
#define INPUT_END 1
#define STDOUT_OFFSET 2
#define STDERR_OFFSET 5
#define OUTPUT_POINTER 0
#define OUTPUT_LENGTH 1
#define OUTPUT_CAPACITY 2

int __stdio___wasmcc_input_peek(int offset) {
  int *io = (int *)__builtin_stdio_address();
  int cursor = io[INPUT_CURSOR];
  if (offset >= io[INPUT_END] - cursor)
    return -1;
  return *(char *)(cursor + offset) & 255;
}

void __stdio___wasmcc_input_consume(int length) {
  int *io = (int *)__builtin_stdio_address();
  io[INPUT_CURSOR] += length;
}

int *__stdio_output(int stream) {
  int *io = (int *)__builtin_stdio_address();
  return io + (stream == 2 ? STDERR_OFFSET : STDOUT_OFFSET);
}

int __stdio_reserve_output(int *output, unsigned long long length) {
  int used = output[OUTPUT_LENGTH];
  // Even a full 32-by-32-bit fwrite product leaves room for used.
  unsigned long long needed = length + (unsigned int)used;
  int capacity = output[OUTPUT_CAPACITY];
  int pointer = output[OUTPUT_POINTER];
  if (needed > capacity) {
    int next = __builtin_try_allocate_raw(needed);
    if (next == 0)
      return -1;
    // After allocation succeeds, the allocator's size class fits in int.
    int required = (int)needed;
    int grown = capacity == 0 ? 8 : capacity;
    while (grown < required)
      grown *= 2;
    if (used > 0) {
      __builtin_copy_bytes(next, pointer, used);
      __builtin_deallocate(pointer);
    }
    pointer = next;
    output[OUTPUT_POINTER] = pointer;
    output[OUTPUT_CAPACITY] = grown;
  }
  return pointer + used;
}

void __stdio_commit_output(int *output, int length) {
  output[OUTPUT_LENGTH] += length;
}

int __stdio_write_bytes(int *output, const char *bytes,
                        unsigned long long length) {
  if (length > 0) {
    int destination = __stdio_reserve_output(output, length);
    if (destination < 0)
      return -1;
    int size = (int)length;
    __builtin_copy_bytes(destination, bytes, size);
    __stdio_commit_output(output, size);
    return size;
  }
  return 0;
}

int __stdio_getchar() {
  int *io = (int *)__builtin_stdio_address();
  int cursor = io[INPUT_CURSOR];
  if (cursor == io[INPUT_END])
    return -1;
  io[INPUT_CURSOR] = cursor + 1;
  return *(char *)cursor & 255;
}

int __stdio_space(int value) {
  return value == 32 || (value >= 9 && value <= 13);
}

void __stdio_skip_space() {
  int *io = (int *)__builtin_stdio_address();
  int cursor = io[INPUT_CURSOR];
  int end = io[INPUT_END];
  while (cursor < end && __stdio_space(*(char *)cursor & 255))
    ++cursor;
  io[INPUT_CURSOR] = cursor;
}

int __stdio_string_length(const char *text) {
  int length = 0;
  while (text[length] != 0)
    ++length;
  return length;
}

// Saturate oversized decimal fields rather than wrapping them into small ones.
int __stdio_decimal_field(const char *format, int *position) {
  int at = *position;
  int value = 0;
  while (format[at] >= '0' && format[at] <= '9') {
    int digit = format[at] - '0';
    if (value > INT_MAX / 10 || (value == INT_MAX / 10 && digit > INT_MAX % 10))
      value = INT_MAX;
    else
      value = value * 10 + digit;
    ++at;
  }
  *position = at;
  return value;
}

// 0: no modifier; 'h'/'H': h/hh; 'l'/'q': l/ll; 'L': long double.
int __stdio_length_field(const char *format, int *position) {
  int at = *position;
  int length = format[at];
  if (length == 'h' || length == 'l' || length == 'L') {
    ++at;
    if (length != 'L' && format[at] == length) {
      ++at;
      length = length == 'h' ? 'H' : 'q';
    }
  } else {
    length = 0;
  }
  *position = at;
  return length;
}

int __stdio_emit_field(int *output, const char *bytes, int length, int zero_at,
                       int zeroes, int width, int left, int zero) {
  unsigned int content = (unsigned int)length + zeroes;
  unsigned int total = content;
  if ((unsigned int)width > total)
    total = width;
  if (total == 0)
    return 0;
  int destination = __stdio_reserve_output(output, total);
  if (destination < 0)
    return -1;
  int padding = total - content;
  int start = 0;
  if (!left && padding > 0) {
    if (zero && length > 0 && bytes[0] == '-') {
      *(char *)destination = '-';
      ++destination;
      start = 1;
    }
    __builtin_fill_bytes(destination, zero ? '0' : ' ', padding);
    destination += padding;
  }
  if (zeroes > 0) {
    if (zero_at > start) {
      __builtin_copy_bytes(destination, bytes + start, zero_at - start);
      destination += zero_at - start;
    }
    __builtin_fill_bytes(destination, '0', zeroes);
    destination += zeroes;
    start = zero_at;
  }
  if (length > start) {
    __builtin_copy_bytes(destination, bytes + start, length - start);
    destination += length - start;
  }
  if (left && padding > 0)
    __builtin_fill_bytes(destination, ' ', padding);
  __stdio_commit_output(output, (int)total);
  return (int)total;
}

int __stdio_emit_integer(int *output, unsigned long long value, int negative,
                         int hex, int alternate, int precision, int width,
                         int left, int zero) {
  char digits[24];
  int start = 24;
  int prefix = alternate && value != 0;
  if (hex) {
    if (value != 0 || precision != 0) {
      do {
        int digit = (int)(value & 15ULL);
        digits[--start] =
            digit < 10 ? '0' + digit : (hex == 'X' ? 'A' : 'a') + digit - 10;
        value >>= 4;
      } while (value != 0);
    }
  } else if (value != 0 || precision != 0) {
    do {
      digits[--start] = '0' + (int)(value % 10ULL);
      value /= 10ULL;
    } while (value != 0);
  }
  int length = 24 - start;
  int leading = 0;
  if (precision >= 0) {
    if (precision > length)
      leading = precision - length;
    zero = 0;
  }
  unsigned int content = (unsigned int)length + leading + negative + 2 * prefix;
  unsigned int total = content;
  if ((unsigned int)width > total)
    total = width;
  if (total == 0)
    return 0;
  int destination = __stdio_reserve_output(output, total);
  if (destination < 0)
    return -1;
  int padding = total - content;
  if (!left && !zero && padding > 0) {
    __builtin_fill_bytes(destination, ' ', padding);
    destination += padding;
  }
  if (negative) {
    *(char *)destination = '-';
    ++destination;
  }
  if (prefix) {
    *(char *)destination = '0';
    *(char *)(destination + 1) = hex;
    destination += 2;
  }
  int zeros = leading + (!left && zero ? padding : 0);
  if (zeros > 0) {
    __builtin_fill_bytes(destination, '0', zeros);
    destination += zeros;
  }
  if (length > 0)
    __builtin_copy_bytes(destination, digits + start, length);
  if (left && padding > 0)
    __builtin_fill_bytes(destination + length, ' ', padding);
  __stdio_commit_output(output, (int)total);
  return (int)total;
}

int __stdio_vfprintf(int stream, const char *format, va_list arguments) {
  if (stream != 1 && stream != 2)
    return -1;
  int *output = __stdio_output(stream);
  int format_length = __stdio_string_length(format);
  int at = 0;
  // The retained output fits in linear memory, so this call's count fits
  // in int as well.
  int written = 0;
  while (at < format_length) {
    if (format[at] != '%') {
      int start = at;
      while (at < format_length && format[at] != '%')
        ++at;
      int size = __stdio_write_bytes(output, format + start, at - start);
      if (size < 0)
        return -1;
      written += size;
      continue;
    }
    ++at;
    if (format[at] == '%') {
      if (__stdio_write_bytes(output, format + at, 1) < 0)
        return -1;
      ++written;
      ++at;
      continue;
    }
    int left = 0;
    int zero = 0;
    int alternate = 0;
    while (format[at] == '-' || format[at] == '0' || format[at] == '#') {
      if (format[at] == '-')
        left = 1;
      else if (format[at] == '#')
        alternate = 1;
      else
        zero = 1;
      ++at;
    }
    int dynamic_width = format[at] == '*';
    int width = 0;
    if (dynamic_width)
      ++at;
    else
      width = __stdio_decimal_field(format, &at);
    int precision = -1;
    int dynamic_precision = 0;
    if (format[at] == '.') {
      ++at;
      if (format[at] == '*') {
        dynamic_precision = 1;
        ++at;
      } else {
        precision = __stdio_decimal_field(format, &at);
      }
    }
    int length = __stdio_length_field(format, &at);
    int spec = format[at++];
    int hex = spec == 'x' || spec == 'X';
    if (!hex && spec != 'd' && spec != 'i' && spec != 'u' && spec != 'f' &&
        spec != 'e' && spec != 'g' && spec != 'c' && spec != 's')
      return -1;
    int floating = spec == 'f' || spec == 'e' || spec == 'g';
    int character = spec == 'c' || spec == 's';
    if ((alternate && !hex) || (character && length != 0) ||
        (floating && length != 0 && length != 'l' && length != 'L') ||
        (!floating && length == 'L'))
      return -1;
    if (dynamic_width) {
      width = va_arg(arguments, int);
      if (width < 0) {
        left = 1;
        width = width == INT_MIN ? INT_MAX : -width;
      }
    }
    if (left)
      zero = 0;
    if (dynamic_precision) {
      precision = va_arg(arguments, int);
      if (precision < 0)
        precision = -1;
    }
    int emitted;
    if (floating) {
      double value = va_arg(arguments, double);
      // At most a sign, "0.", and 1074 exact fractional digits.
      char bytes[1077];
      int zero_at = 0;
      int zeroes = 0;
      if (precision < 0)
        precision = 6;
      int size = __stdio_format_float(value, spec, precision, bytes, &zero_at,
                                      &zeroes);
      unsigned long long bits = __builtin_f64_bits(value);
      if (((bits >> 52) & 2047ULL) == 2047ULL)
        zero = 0;
      emitted = __stdio_emit_field(output, bytes, size, zero_at, zeroes, width,
                                   left, zero);
    } else if (character) {
      int value = 0;
      const char *text;
      if (spec == 'c')
        value = va_arg(arguments, int);
      else
        text = va_arg(arguments, const char *);
      if (spec == 'c') {
        char byte[1];
        byte[0] = value;
        emitted = __stdio_emit_field(output, byte, 1, 0, 0, width, left, 0);
      } else {
        int size = 0;
        if (precision < 0) {
          size = __stdio_string_length(text);
        } else {
          while (size < precision && text[size] != 0)
            ++size;
        }
        emitted = __stdio_emit_field(output, text, size, 0, 0, width, left, 0);
      }
    } else {
      unsigned long long value = 0;
      int negative = 0;
      int is_unsigned = spec == 'u' || hex;
      if (length == 'q') {
        if (is_unsigned)
          value = va_arg(arguments, unsigned long long);
        else
          value = (unsigned long long)va_arg(arguments, long long);
        if (!is_unsigned && (value >> 63) != 0) {
          negative = 1;
          value = 0ULL - value;
        }
      } else {
        unsigned int narrow;
        if (length == 'h') {
          int promoted = va_arg(arguments, int);
          narrow = is_unsigned ? (unsigned int)(unsigned short)promoted
                               : (unsigned int)(short)promoted;
        } else if (length == 'H') {
          int promoted = va_arg(arguments, int);
          narrow = is_unsigned ? (unsigned int)(unsigned char)promoted
                               : (unsigned int)(signed char)promoted;
        } else if (length == 'l') {
          if (is_unsigned)
            narrow = va_arg(arguments, unsigned long);
          else
            narrow = (unsigned int)va_arg(arguments, long);
        } else if (is_unsigned) {
          narrow = va_arg(arguments, unsigned int);
        } else {
          narrow = (unsigned int)va_arg(arguments, int);
        }
        if (!is_unsigned && (narrow >> 31) != 0) {
          negative = 1;
          narrow = 0U - narrow;
        }
        value = (unsigned long long)narrow;
      }
      emitted = __stdio_emit_integer(output, value, negative, hex ? spec : 0,
                                     alternate, precision, width, left, zero);
    }
    if (emitted < 0)
      return -1;
    written += emitted;
  }
  return written;
}

int __stdio_fprintf(int stream, const char *format, ...) {
  va_list arguments;
  va_start(arguments, format);
  int written = __stdio_vfprintf(stream, format, arguments);
  va_end(arguments);
  return written;
}

int __stdio_vprintf(const char *format, va_list arguments) {
  return __stdio_vfprintf(1, format, arguments);
}

int __stdio_printf(const char *format, ...) {
  va_list arguments;
  va_start(arguments, format);
  int written = __stdio_vfprintf(1, format, arguments);
  va_end(arguments);
  return written;
}

int __stdio_scan_digit(int c, int hex) {
  if (c >= '0' && c <= '9')
    return c - '0';
  if (hex) {
    c |= 32;
    if (c >= 'a' && c <= 'f')
      return c - 'a' + 10;
  }
  return -1;
}

// Check for a digit before consuming a sign or hexadecimal prefix.
int __stdio_scan_integer(char *destination, int length, int width, int hex) {
  int sign = __stdio___wasmcc_input_peek(0);
  int negative = sign == '-';
  int prefix = sign == '+' || sign == '-';
  if (width != 0 && prefix >= width)
    return 0;
  int first = __stdio___wasmcc_input_peek(prefix);
  if (hex && first == '0' && (width == 0 || width - prefix > 1)) {
    int marker = __stdio___wasmcc_input_peek(prefix + 1);
    if (marker == 'x' || marker == 'X') {
      prefix += 2;
      if (width != 0 && prefix >= width)
        return 0;
      first = __stdio___wasmcc_input_peek(prefix);
    }
  }
  if (__stdio_scan_digit(first, hex) < 0)
    return 0;
  int *io = (int *)__builtin_stdio_address();
  int cursor = io[INPUT_CURSOR] + prefix;
  int available = io[INPUT_END] - cursor;
  if (width != 0 && width - prefix < available)
    available = width - prefix;
  int consumed = 0;
  unsigned long long value = 0;
  unsigned long long radix = hex ? 16ULL : 10ULL;
  while (consumed < available) {
    int c = *(char *)(cursor + consumed) & 255;
    int digit = __stdio_scan_digit(c, hex);
    if (digit < 0)
      break;
    value = value * radix + (unsigned long long)digit;
    ++consumed;
  }
  io[INPUT_CURSOR] = cursor + consumed;
  if (negative)
    value = 0ULL - value;
  if (length == 'H')
    *(unsigned char *)destination = (unsigned char)value;
  else if (length == 'h')
    *(unsigned short *)destination = (unsigned short)value;
  else if (length == 'l')
    *(unsigned long *)destination = (unsigned long)value;
  else if (length == 'q')
    *(unsigned long long *)destination = value;
  else
    *(unsigned int *)destination = (unsigned int)value;
  return 1;
}

int __stdio___wasmcc_scan_int(int *destination) {
  __stdio_skip_space();
  int *io = (int *)__builtin_stdio_address();
  int cursor = io[INPUT_CURSOR];
  int end = io[INPUT_END];
  if (cursor == end)
    return 0; // Sentry failure: leave the destination untouched.

  int c = *(char *)cursor & 255;
  int negative = c == '-';
  if (negative || c == '+') {
    ++cursor;
    c = cursor < end ? *(char *)cursor & 255 : -1;
  }
  int first_digit = cursor;
  unsigned int limit = (unsigned int)INT_MAX + negative;
  unsigned int cutoff = limit / 10U;
  unsigned int last_digit = limit % 10U;
  unsigned int magnitude = 0;
  int overflow = 0;
  while (c >= '0' && c <= '9') {
    unsigned int digit = c - '0';
    if (!overflow) {
      if (magnitude > cutoff || (magnitude == cutoff && digit > last_digit)) {
        magnitude = limit;
        overflow = 1;
      } else {
        magnitude = magnitude * 10U + digit;
      }
    }
    ++cursor;
    c = cursor < end ? *(char *)cursor & 255 : -1;
  }
  io[INPUT_CURSOR] = cursor;
  if (negative && magnitude == limit)
    *destination = INT_MIN;
  else
    *destination = negative ? -(int)magnitude : (int)magnitude;
  return cursor != first_digit && !overflow;
}

int __stdio_vscanf(const char *format, va_list arguments) {
  int format_length = __stdio_string_length(format);
  int at = 0;
  int assigned = 0;
  while (at < format_length) {
    int c = format[at] & 255;
    if (__stdio_space(c)) {
      __stdio_skip_space();
      ++at;
      continue;
    }
    if (c != '%') {
      // Match a complete UTF-8 literal before consuming any of its bytes.
      int bytes = 1;
      if (c >= 240)
        bytes = 4;
      else if (c >= 224)
        bytes = 3;
      else if (c >= 192)
        bytes = 2;
      if (bytes > format_length - at)
        bytes = format_length - at;
      for (int i = 0; i < bytes; ++i) {
        if (__stdio___wasmcc_input_peek(i) != (format[at + i] & 255))
          return assigned;
      }
      __stdio___wasmcc_input_consume(bytes);
      at += bytes;
      continue;
    }
    ++at;
    int width = __stdio_decimal_field(format, &at);
    int length = __stdio_length_field(format, &at);
    int spec = format[at++];
    if (spec == '%') {
      int next = __stdio___wasmcc_input_peek(0);
      if (next != '%') {
        if (assigned == 0 && next < 0)
          return -1;
        return assigned;
      }
      __stdio___wasmcc_input_consume(1);
      continue;
    }
    int hex = spec == 'x' || spec == 'X';
    if (!hex && spec != 'd' && spec != 'i' && spec != 'u' && spec != 'f' &&
        spec != 'e' && spec != 'g' && spec != 'c' && spec != 's')
      return assigned;
    int floating = spec == 'f' || spec == 'e' || spec == 'g';
    int character = spec == 'c' || spec == 's';
    if ((character && length != 0) ||
        (floating && length != 0 && length != 'l' && length != 'L') ||
        (!floating && length == 'L'))
      return assigned;
    if (spec != 'c')
      __stdio_skip_space();
    if (__stdio___wasmcc_input_peek(0) < 0) {
      if (assigned == 0)
        return -1;
      return assigned;
    }
    char *destination;
    int is_unsigned = spec == 'u' || hex;
    if (character) {
      destination = va_arg(arguments, char *);
    } else if (floating) {
      if (length == 0)
        destination = (char *)va_arg(arguments, float *);
      else
        destination = (char *)va_arg(arguments, double *);
    } else if (length == 'H') {
      if (is_unsigned)
        destination = (char *)va_arg(arguments, unsigned char *);
      else
        destination = (char *)va_arg(arguments, signed char *);
    } else if (length == 'h') {
      if (is_unsigned)
        destination = (char *)va_arg(arguments, unsigned short *);
      else
        destination = (char *)va_arg(arguments, short *);
    } else if (length == 'l') {
      if (is_unsigned)
        destination = (char *)va_arg(arguments, unsigned long *);
      else
        destination = (char *)va_arg(arguments, long *);
    } else if (length == 'q') {
      if (is_unsigned)
        destination = (char *)va_arg(arguments, unsigned long long *);
      else
        destination = (char *)va_arg(arguments, long long *);
    } else if (is_unsigned) {
      destination = (char *)va_arg(arguments, unsigned int *);
    } else {
      destination = (char *)va_arg(arguments, int *);
    }
    if (spec == 's') {
      int *io = (int *)__builtin_stdio_address();
      int cursor = io[INPUT_CURSOR];
      int available = io[INPUT_END] - cursor;
      if (width != 0 && width < available)
        available = width;
      int size = 0;
      while (size < available) {
        int next = *(char *)(cursor + size) & 255;
        if (__stdio_space(next))
          break;
        destination[size++] = next;
      }
      destination[size] = 0;
      io[INPUT_CURSOR] = cursor + size;
    } else if (spec == 'c') {
      *destination = __stdio_getchar();
    } else if (floating) {
      int size = __stdio_float_length(width);
      if (size == 0)
        return assigned;
      unsigned long long bits = __stdio_parse_float_bits(size, length == 0);
      __stdio___wasmcc_input_consume(size);
      if (length == 0)
        *(float *)destination = __builtin_f32_from_bits((unsigned int)bits);
      else
        *(double *)destination = __builtin_f64_from_bits(bits);
    } else {
      if (!__stdio_scan_integer(destination, length, width, hex))
        return assigned;
    }
    ++assigned;
  }
  return assigned;
}

int __stdio_scanf(const char *format, ...) {
  va_list arguments;
  va_start(arguments, format);
  int assigned = __stdio_vscanf(format, arguments);
  va_end(arguments);
  return assigned;
}

int __stdio_putchar(int value) {
  int *output = __stdio_output(1);
  int destination = __stdio_reserve_output(output, 1);
  if (destination < 0)
    return -1;
  *(char *)destination = value;
  __stdio_commit_output(output, 1);
  return value & 255;
}

int __stdio_puts(const char *text) {
  int length = __stdio_string_length(text);
  unsigned long long total = (unsigned long long)length + 1;
  int *output = __stdio_output(1);
  int destination = __stdio_reserve_output(output, total);
  if (destination < 0)
    return -1;
  if (length > 0)
    __builtin_copy_bytes(destination, text, length);
  *(char *)(destination + length) = 10;
  __stdio_commit_output(output, total);
  return 0;
}

int __stdio_getchar_unlocked() { return __stdio_getchar(); }

int __stdio_putchar_unlocked(int value) { return __stdio_putchar(value); }

size_t __stdio_fread(void *destination, size_t size, size_t count, int stream) {
  if (stream != 0)
    return 0;
  if (size == 0 || count == 0)
    return 0;
  int *io = (int *)__builtin_stdio_address();
  int cursor = io[INPUT_CURSOR];
  size_t available = io[INPUT_END] - cursor;
  unsigned long long total = (unsigned long long)size * count;
  size_t read = total > available ? available : (size_t)total;
  if (read > 0) {
    __builtin_copy_bytes(destination, cursor, read);
    io[INPUT_CURSOR] = cursor + read;
  }
  return read / size;
}

size_t __stdio_fwrite(const void *source, size_t size, size_t count,
                      int stream) {
  if (stream != 1 && stream != 2)
    return 0;
  if (size == 0 || count == 0)
    return 0;
  unsigned long long total = (unsigned long long)size * count;
  if (__stdio_write_bytes(__stdio_output(stream), (const char *)source, total) <
      0)
    return 0;
  return count;
}
