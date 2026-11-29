use crate::Language;

// Public includes select raw source, never an eagerly parsed library catalog.
// C declarations have one canonical source; the C++ wrappers include that source.
pub(crate) fn resolve(
    name: &str,
    language: Language,
    internal: bool,
) -> Option<(&'static str, &'static str)> {
    macro_rules! c_headers {
        ($($stem:literal),+ $(,)?) => {
            match name {
                $(concat!($stem, ".h") => {
                    return Some((concat!($stem, ".h"), include_str!(concat!("../include/", $stem, ".h"))));
                },)+
                _ => {}
            }
        };
    }
    c_headers!(
        "assert", "ctype", "limits", "math", "stdarg", "stddef", "stdint", "stdio", "stdlib",
        "string"
    );

    if internal && name == "__wasmcc/assert" {
        return Some(("__wasmcc/assert", include_str!("../include/__wasmcc_assert.h")));
    }

    if !matches!(language, Language::Cpp) {
        return None;
    }
    if internal {
        if let Some(header) = implementation_source(name) {
            return Some(header);
        }
        if name == "__wasmcc/minmax" {
            return Some(("__wasmcc/minmax", include_str!("headers/minmax.hpp")));
        }
    }
    macro_rules! cpp_headers {
        ($($stem:literal),+ $(,)?) => {
            match name {
                $($stem => Some(($stem, include_str!(concat!("headers/", $stem, ".hpp")))),)+
                "bits/stdc++.h" => Some(("bits/stdc++.h", include_str!("headers/stdc++.hpp"))),
                _ => None,
            }
        };
    }
    cpp_headers!(
        "algorithm",
        "array",
        "bit",
        "cassert",
        "cctype",
        "climits",
        "cmath",
        "cstdarg",
        "cstddef",
        "cstdint",
        "cstdio",
        "cstdlib",
        "cstring",
        "complex",
        "deque",
        "functional",
        "iomanip",
        "initializer_list",
        "iostream",
        "iterator",
        "limits",
        "map",
        "numeric",
        "optional",
        "queue",
        "random",
        "set",
        "span",
        "stack",
        "string",
        "tuple",
        "unordered_map",
        "unordered_set",
        "utility",
        "vector",
    )
}

// Only compiler-generated intrinsic support or an actual nested internal include
// can request these fragments. In particular, their disk .hpp paths are not API.
pub(crate) fn implementation_source(name: &str) -> Option<(&'static str, &'static str)> {
    match name {
        "__wasmcc/wide_integer" => Some((
            "__wasmcc/wide_integer",
            include_str!("headers/wide_integer.hpp"),
        )),
        "__wasmcc/array_capture" => Some((
            "__wasmcc/array_capture",
            include_str!("headers/array_capture.hpp"),
        )),
        _ => None,
    }
}
