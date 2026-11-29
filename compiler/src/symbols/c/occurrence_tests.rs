use super::tests::{
    assert_definition, assert_highlight_group, assert_highlights, assert_hover, highlight_ranges,
    position,
};
use super::*;

#[test]
fn highlights_distinguish_outer_inner_and_sibling_bindings() {
    let source = "int f(int value) {\n value++;\n { value++; int value = sizeof value; value++; }\n { value++; }\n return value;\n}";
    assert_highlight_group(
        source,
        &[
            ("value)", 0),
            ("value++;", 0),
            ("value++;", 1),
            ("value++;", 3),
            ("value;", 1),
        ],
    );
    assert_highlight_group(source, &[("value =", 0), ("value;", 0), ("value++;", 2)]);
}

#[test]
fn highlights_obey_for_scope_and_declaration_order() {
    let source = "int f() { int i = 7; for (int i = sizeof i; i < 2; i++) { i++; } return i; }";
    assert_highlight_group(source, &[("i =", 0), ("i;", 1)]);
    assert_highlight_group(
        source,
        &[("i =", 1), ("i;", 0), ("i <", 0), ("i++)", 0), ("i++;", 0)],
    );
    let source = "int f() { for (int i = 0; i < 2; i++) i++; return i; }";
    assert_highlights(source, "i;", 0, &[]);
    let source = "int f(int x) { { x++; int x = sizeof x, y = x; x++; } return x; }";
    assert_highlight_group(source, &[("x)", 0), ("x++;", 0), ("x;", 1)]);
    assert_highlight_group(source, &[("x =", 0), ("x,", 0), ("x;", 0), ("x++;", 1)]);
    let source = "int f() { x++; int x = sizeof x; return x; }";
    assert_highlights(source, "x++;", 0, &[]);
    assert_highlight_group(source, &[("x =", 0), ("x;", 0), ("x;", 1)]);
}

#[test]
fn c_conditional_highlights_condition_and_both_branches() {
    let source = "int f(int n) {return n ? (n, n) : n;}";
    assert_highlight_group(source, &[("n)", 0), ("n ?", 0), ("n,", 0), ("n)", 1), ("n;", 0)]);
}

#[test]
fn highlights_resolve_forward_calls_recursion_and_parameters() {
    let source = "int first() { return helper(1); } int helper(int value) { return helper(value); } int other(int value) { int helper = value; return helper; } int last() { return helper(2); }";
    assert_highlight_group(
        source,
        &[
            ("helper(1)", 0),
            ("helper(int", 0),
            ("helper(value", 0),
            ("helper(2)", 0),
        ],
    );
    assert_highlight_group(source, &[("helper =", 0), ("helper;", 0)]);
    assert_highlight_group(source, &[("value)", 0), ("value);", 0)]);
    assert_highlight_group(source, &[("value)", 2), ("value;", 0)]);
}

#[test]
fn highlights_omit_comments_strings_and_keep_unicode_columns_and_token_ends() {
    let source =
        "/* 😀 */ int f(int value) { /* value */ printf(\"value\"); // value\nreturn value; }";
    assert_highlight_group(source, &[("value)", 0), ("value;", 0)]);
    for occurrence in [1, 2, 3] {
        assert_highlights(source, "value", occurrence, &[]);
    }
    let expected = highlight_ranges(source, position(source, "value;", 0));
    for offset in [2, 5] {
        let mut cursor = position(source, "value;", 0);
        cursor.column += offset;
        assert_eq!(highlight_ranges(source, cursor), expected);
    }
    let mut cursor = position(source, "value;", 0);
    cursor.column += 6;
    assert!(occurrences(source, cursor, true).is_empty());
}

#[test]
fn highlights_keep_reliable_recovery_prefixes_but_omit_discarded_tails() {
    let source = "int f(int value) { { int inner = value; int bad = ; value++; } return value; } int broken(int arg) { int local = arg; int bad = ; local = arg; }";
    assert_highlight_group(source, &[("value)", 0), ("value;", 0), ("value;", 1)]);
    assert_highlights(source, "value++;", 0, &[]);
    assert_highlight_group(source, &[("arg)", 0), ("arg;", 0)]);
    assert_highlight_group(source, &[("local =", 0)]);
    assert_highlights(source, "local =", 1, &[]);
    assert_highlights(source, "arg;", 1, &[]);
    for occurrence in [0, 1] {
        assert_highlights(source, "bad =", occurrence, &[]);
    }
    let source = "int f(int value) { { int value = ; value++; } return value; }";
    assert_highlight_group(source, &[("value)", 0), ("value;", 0)]);
    assert_highlights(source, "value =", 0, &[]);
    assert_highlights(source, "value++;", 0, &[]);
    let source = "int f(int value) { value++; { int value = 2; value++; int pending =";
    assert_highlight_group(source, &[("value)", 0), ("value++;", 0)]);
    assert_highlight_group(source, &[("value =", 0), ("value++;", 1)]);
    assert_highlights(source, "pending", 0, &[]);
    let source = "int f(int value) { value++; return value +";
    assert_highlight_group(source, &[("value)", 0), ("value++;", 0)]);
    assert_highlights(source, "value +", 0, &[]);
}

#[test]
fn highlights_reject_ambiguous_duplicates_even_before_the_second_declaration() {
    let source = "int f() { int x = 1; x++; int x = 2; return x; }";
    for (needle, occurrence) in [("x =", 0), ("x++;", 0), ("x =", 1), ("x;", 0)] {
        assert_highlights(source, needle, occurrence, &[]);
    }
    let source = "int f(int x) { { int x = 1; int x = 2; x++; } return x; }";
    assert_highlight_group(source, &[("x)", 0), ("x;", 0)]);
    for (needle, occurrence) in [("x =", 0), ("x =", 1), ("x++;", 0)] {
        assert_highlights(source, needle, occurrence, &[]);
    }
    let source = "int f(int x) { int x = 1; return x; }";
    for (needle, occurrence) in [("x)", 0), ("x =", 0), ("x;", 0)] {
        assert_highlights(source, needle, occurrence, &[]);
    }
    let valid = "int duplicate(int value) { return value; }\n";
    let broken = "int duplicate(int arg) { int invalid = ; }\n";
    let caller = "int caller() { return duplicate(1); }";
    for source in [
        format!("{valid}{broken}{caller}"),
        format!("{broken}{valid}{caller}"),
    ] {
        for (needle, occurrence) in [
            ("duplicate(int", 0),
            ("duplicate(int", 1),
            ("duplicate(1)", 0),
        ] {
            assert_highlights(&source, needle, occurrence, &[]);
        }
        assert_highlight_group(&source, &[("value)", 0), ("value;", 0)]);
    }
    let unfinished = "int duplicate(int value) { return value; } int duplicate(int arg) {";
    for occurrence in [0, 1] {
        assert_highlights(unfinished, "duplicate(int", occurrence, &[]);
    }
}

#[test]
fn highlights_remain_empty_for_unreliable_queries() {
    for (source, needle) in [
        ("int f() { return unknown; }", "unknown"),
        (
            "int good() { return good(); } int broken(int) {}",
            "good();",
        ),
        ("int good() { return good(); } /* unfinished", "good();"),
        ("#define value 1\nint f() { return value; }", "value;"),
    ] {
        assert_highlights(source, needle, 0, &[]);
    }
}

#[test]
fn stdarg_macro_arguments_are_highlighted_at_their_original_ranges() {
    let source = "#include <stdarg.h>\nint f(int count, ...) { va_list ap, copy; va_start(ap, count); va_copy(copy, ap); int n = va_arg(copy, int); va_end(copy); va_end(ap); return n; }";
    assert_hover(source, "ap, count", 0, "va_list ap");
    assert_definition(source, "copy, int", 0, "copy;", 0);
    assert!(find(source, position(source, "va_arg", 0)).is_none());
    assert_highlight_group(
        source,
        &[("ap, copy", 0), ("ap, count", 0), ("ap);", 0), ("ap);", 1)],
    );
    assert_highlight_group(
        source,
        &[
            ("copy;", 0),
            ("copy, ap", 0),
            ("copy, int", 0),
            ("copy);", 0),
        ],
    );
}
