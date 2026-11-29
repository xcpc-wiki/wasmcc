#ifndef _WASMCC_CPP_UNORDERED_MAP_H
#define _WASMCC_CPP_UNORDERED_MAP_H
#include <utility>
#include <vector>

namespace std {
template <class K, class V> class unordered_map {
  vector<pair<K, V>> entries;

public:
  using value_type = pair<K, V>;
  using iterator = value_type *;
  using const_iterator = const value_type *;
  using size_type = unsigned int;
  using difference_type = int;

  unordered_map() {}
  unordered_map(const unordered_map<K, V> &other) { entries = other.entries; }
  int size() { return entries.size(); }
  int empty() { return entries.empty(); }
  pair<K, V> *begin() { return entries.begin(); }
  pair<K, V> *end() { return entries.end(); }
  int position(const K &key) {
    int i = 0;
    while (i < size() && entries[i].first < key)
      ++i;
    return i;
  }
  pair<K, V> *find(const K &key) {
    int i = position(key);
    if (i < size() && entries[i].first == key)
      return begin() + i;
    return end();
  }
  int count(const K &key) { return find(key) != end(); }
  V &operator[](K key) {
    int i = position(key);
    if (i == size() || entries[i].first != key)
      entries.insert(begin() + i, pair<K, V>(key, V()));
    return entries[i].second;
  }
  pair<pair<K, V> *, bool> insert(pair<K, V> entry) {
    int i = position(entry.first);
    if (i < size() && entries[i].first == entry.first)
      return pair<pair<K, V> *, bool>(begin() + i, false);
    entries.insert(begin() + i, entry);
    return pair<pair<K, V> *, bool>(begin() + i, true);
  }
  void push_back(pair<K, V> entry) { insert(entry); }
  int erase(const K &key) {
    auto it = find(key);
    if (it == end())
      return 0;
    entries.erase(it);
    return 1;
  }
  void clear() { entries.clear(); }
};
} // namespace std

#endif
