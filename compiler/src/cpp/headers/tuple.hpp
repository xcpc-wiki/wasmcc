#ifndef _WASMCC_CPP_TUPLE_H
#define _WASMCC_CPP_TUPLE_H

namespace std {
// Fixed-arity specializations use void for missing elements.
template <class A, class B = void, class C = void, class D = void,
          class E = void, class F = void, class G = void, class H = void>
class tuple {
public:
  A _0;
  B _1;
  C _2;
  D _3;
  E _4;
  F _5;
  G _6;
  H _7;
  tuple(A a = A(), B b = B(), C c = C(), D d = D(), E e = E(), F f = F(),
        G g = G(), H h = H())
      : _0(a), _1(b), _2(c), _3(d), _4(e), _5(f), _6(g), _7(h) {}
  bool operator<(const tuple &other) const {
    if (_0 < other._0)
      return true;
    if (other._0 < _0)
      return false;
    if (_1 < other._1)
      return true;
    if (other._1 < _1)
      return false;
    if (_2 < other._2)
      return true;
    if (other._2 < _2)
      return false;
    if (_3 < other._3)
      return true;
    if (other._3 < _3)
      return false;
    if (_4 < other._4)
      return true;
    if (other._4 < _4)
      return false;
    if (_5 < other._5)
      return true;
    if (other._5 < _5)
      return false;
    if (_6 < other._6)
      return true;
    if (other._6 < _6)
      return false;
    return _7 < other._7;
  }
  bool operator>(const tuple &other) const { return other < *this; }
  bool operator==(const tuple &other) const {
    return _0 == other._0 && _1 == other._1 && _2 == other._2 &&
           _3 == other._3 && _4 == other._4 && _5 == other._5 &&
           _6 == other._6 && _7 == other._7;
  }
  bool operator!=(const tuple &other) const { return !(*this == other); }
};

template <class A> class tuple<A, void, void, void, void, void, void, void> {
  using self_type = tuple<A>;

public:
  A _0;
  tuple(A a = A()) : _0(a) {}
  bool operator<(const self_type &other) const { return _0 < other._0; }
  bool operator>(const self_type &other) const { return other < *this; }
  bool operator==(const self_type &other) const { return _0 == other._0; }
  bool operator!=(const self_type &other) const { return !(*this == other); }
};

template <class A, class B>
class tuple<A, B, void, void, void, void, void, void> {
  using self_type = tuple<A, B>;

public:
  A first;
  B second;
  tuple(A a = A(), B b = B()) : first(a), second(b) {}
  bool operator<(const self_type &other) const {
    if (first < other.first)
      return true;
    if (other.first < first)
      return false;
    return second < other.second;
  }
  bool operator>(const self_type &other) const { return other < *this; }
  bool operator==(const self_type &other) const {
    return first == other.first && second == other.second;
  }
  bool operator!=(const self_type &other) const { return !(*this == other); }
};

template <class A, class B, class C>
class tuple<A, B, C, void, void, void, void, void> {
  using self_type = tuple<A, B, C>;

public:
  A _0;
  B _1;
  C _2;
  tuple(A a = A(), B b = B(), C c = C()) : _0(a), _1(b), _2(c) {}
  bool operator<(const self_type &other) const {
    if (_0 < other._0)
      return true;
    if (other._0 < _0)
      return false;
    if (_1 < other._1)
      return true;
    if (other._1 < _1)
      return false;
    return _2 < other._2;
  }
  bool operator>(const self_type &other) const { return other < *this; }
  bool operator==(const self_type &other) const {
    return _0 == other._0 && _1 == other._1 && _2 == other._2;
  }
  bool operator!=(const self_type &other) const { return !(*this == other); }
};

template <class A, class B, class C, class D>
class tuple<A, B, C, D, void, void, void, void> {
  using self_type = tuple<A, B, C, D>;

public:
  A _0;
  B _1;
  C _2;
  D _3;
  tuple(A a = A(), B b = B(), C c = C(), D d = D())
      : _0(a), _1(b), _2(c), _3(d) {}
  bool operator<(const self_type &other) const {
    if (_0 < other._0)
      return true;
    if (other._0 < _0)
      return false;
    if (_1 < other._1)
      return true;
    if (other._1 < _1)
      return false;
    if (_2 < other._2)
      return true;
    if (other._2 < _2)
      return false;
    return _3 < other._3;
  }
  bool operator>(const self_type &other) const { return other < *this; }
  bool operator==(const self_type &other) const {
    return _0 == other._0 && _1 == other._1 && _2 == other._2 && _3 == other._3;
  }
  bool operator!=(const self_type &other) const { return !(*this == other); }
};

template <class A, class B, class C, class D, class E>
class tuple<A, B, C, D, E, void, void, void> {
  using self_type = tuple<A, B, C, D, E>;

public:
  A _0;
  B _1;
  C _2;
  D _3;
  E _4;
  tuple(A a = A(), B b = B(), C c = C(), D d = D(), E e = E())
      : _0(a), _1(b), _2(c), _3(d), _4(e) {}
  bool operator<(const self_type &other) const {
    if (_0 < other._0)
      return true;
    if (other._0 < _0)
      return false;
    if (_1 < other._1)
      return true;
    if (other._1 < _1)
      return false;
    if (_2 < other._2)
      return true;
    if (other._2 < _2)
      return false;
    if (_3 < other._3)
      return true;
    if (other._3 < _3)
      return false;
    return _4 < other._4;
  }
  bool operator>(const self_type &other) const { return other < *this; }
  bool operator==(const self_type &other) const {
    return _0 == other._0 && _1 == other._1 && _2 == other._2 &&
           _3 == other._3 && _4 == other._4;
  }
  bool operator!=(const self_type &other) const { return !(*this == other); }
};

template <class A, class B, class C, class D, class E, class F>
class tuple<A, B, C, D, E, F, void, void> {
  using self_type = tuple<A, B, C, D, E, F>;

public:
  A _0;
  B _1;
  C _2;
  D _3;
  E _4;
  F _5;
  tuple(A a = A(), B b = B(), C c = C(), D d = D(), E e = E(), F f = F())
      : _0(a), _1(b), _2(c), _3(d), _4(e), _5(f) {}
  bool operator<(const self_type &other) const {
    if (_0 < other._0)
      return true;
    if (other._0 < _0)
      return false;
    if (_1 < other._1)
      return true;
    if (other._1 < _1)
      return false;
    if (_2 < other._2)
      return true;
    if (other._2 < _2)
      return false;
    if (_3 < other._3)
      return true;
    if (other._3 < _3)
      return false;
    if (_4 < other._4)
      return true;
    if (other._4 < _4)
      return false;
    return _5 < other._5;
  }
  bool operator>(const self_type &other) const { return other < *this; }
  bool operator==(const self_type &other) const {
    return _0 == other._0 && _1 == other._1 && _2 == other._2 &&
           _3 == other._3 && _4 == other._4 && _5 == other._5;
  }
  bool operator!=(const self_type &other) const { return !(*this == other); }
};

template <class A, class B, class C, class D, class E, class F, class G>
class tuple<A, B, C, D, E, F, G, void> {
  using self_type = tuple<A, B, C, D, E, F, G>;

public:
  A _0;
  B _1;
  C _2;
  D _3;
  E _4;
  F _5;
  G _6;
  tuple(A a = A(), B b = B(), C c = C(), D d = D(), E e = E(), F f = F(),
        G g = G())
      : _0(a), _1(b), _2(c), _3(d), _4(e), _5(f), _6(g) {}
  bool operator<(const self_type &other) const {
    if (_0 < other._0)
      return true;
    if (other._0 < _0)
      return false;
    if (_1 < other._1)
      return true;
    if (other._1 < _1)
      return false;
    if (_2 < other._2)
      return true;
    if (other._2 < _2)
      return false;
    if (_3 < other._3)
      return true;
    if (other._3 < _3)
      return false;
    if (_4 < other._4)
      return true;
    if (other._4 < _4)
      return false;
    if (_5 < other._5)
      return true;
    if (other._5 < _5)
      return false;
    return _6 < other._6;
  }
  bool operator>(const self_type &other) const { return other < *this; }
  bool operator==(const self_type &other) const {
    return _0 == other._0 && _1 == other._1 && _2 == other._2 &&
           _3 == other._3 && _4 == other._4 && _5 == other._5 && _6 == other._6;
  }
  bool operator!=(const self_type &other) const { return !(*this == other); }
};

template <class A> tuple(A) -> tuple<A>;
template <class A, class B> tuple(A, B) -> tuple<A, B>;
template <class A, class B, class C> tuple(A, B, C) -> tuple<A, B, C>;
template <class A, class B, class C, class D>
tuple(A, B, C, D) -> tuple<A, B, C, D>;
template <class A, class B, class C, class D, class E>
tuple(A, B, C, D, E) -> tuple<A, B, C, D, E>;
template <class A, class B, class C, class D, class E, class F>
tuple(A, B, C, D, E, F) -> tuple<A, B, C, D, E, F>;
template <class A, class B, class C, class D, class E, class F, class G>
tuple(A, B, C, D, E, F, G) -> tuple<A, B, C, D, E, F, G>;
template <class A, class B, class C, class D, class E, class F, class G,
          class H>
tuple(A, B, C, D, E, F, G, H) -> tuple<A, B, C, D, E, F, G, H>;

template <class A> tuple<A> make_tuple(A a) { return tuple<A>(a); }
template <class A, class B> tuple<A, B> make_tuple(A a, B b) {
  return tuple<A, B>(a, b);
}
template <class A, class B, class C> tuple<A, B, C> make_tuple(A a, B b, C c) {
  return tuple<A, B, C>(a, b, c);
}
template <class A, class B, class C, class D>
tuple<A, B, C, D> make_tuple(A a, B b, C c, D d) {
  return tuple<A, B, C, D>(a, b, c, d);
}
template <class A, class B, class C, class D, class E>
tuple<A, B, C, D, E> make_tuple(A a, B b, C c, D d, E e) {
  return tuple<A, B, C, D, E>(a, b, c, d, e);
}
template <class A, class B, class C, class D, class E, class F>
tuple<A, B, C, D, E, F> make_tuple(A a, B b, C c, D d, E e, F f) {
  return tuple<A, B, C, D, E, F>(a, b, c, d, e, f);
}
template <class A, class B, class C, class D, class E, class F, class G>
tuple<A, B, C, D, E, F, G> make_tuple(A a, B b, C c, D d, E e, F f, G g) {
  return tuple<A, B, C, D, E, F, G>(a, b, c, d, e, f, g);
}
template <class A, class B, class C, class D, class E, class F, class G,
          class H>
tuple<A, B, C, D, E, F, G, H> make_tuple(A a, B b, C c, D d, E e, F f, G g,
                                         H h) {
  return tuple<A, B, C, D, E, F, G, H>(a, b, c, d, e, f, g, h);
}
template <int Index, class Tuple> auto &get(Tuple &value);
} // namespace std

#endif
