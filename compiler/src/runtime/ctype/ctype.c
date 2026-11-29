int __ctype_isdigit(int value) { return value >= '0' && value <= '9'; }
int __ctype_isalpha(int value) {
  return (value >= 'a' && value <= 'z') || (value >= 'A' && value <= 'Z');
}
int __ctype_isspace(int value) {
  return value == ' ' || (value >= 9 && value <= 13);
}
int __ctype_tolower(int value) {
  return value >= 'A' && value <= 'Z' ? value + 32 : value;
}
int __ctype_toupper(int value) {
  return value >= 'a' && value <= 'z' ? value - 32 : value;
}
