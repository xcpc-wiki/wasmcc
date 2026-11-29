use super::tests::{assert_definition, assert_highlight_group, assert_hover, position};
use super::*;

#[test]
fn hover_distinguishes_named_void_and_unspecified_parameter_lists() {
    let source = "void show(int value) {} void empty(void) {} void unspecified() {} int f() { show(1); empty(); unspecified(); return 0; }";
    assert_hover(source, "show(1)", 0, "void show(int value)");
    assert_hover(source, "empty();", 0, "void empty(void)");
    assert_hover(source, "unspecified();", 0, "void unspecified()");
}

#[test]
fn forward_catalog_uses_source_definitions_but_not_later_prototypes() {
    for source in [
        "int first(){return later(1);}int later(int);int later(int value){return value;}",
        "int later(int);int first(){return later(1);}int later(int value){int broken=;}",
    ] {
        assert_definition(source, "later(1)", 0, "later(int value)", 0);
        assert_hover(source, "later(1)", 0, "int later(int value)");
    }
    let source = "int first(){return later(1);}int later(int);";
    assert!(find(source, position(source, "later(1)", 0)).is_none());
    assert!(hover(source, position(source, "later(1)", 0)).is_none());
}

#[test]
fn hover_tracks_shadowed_shapes_and_unicode_occurrence_columns() {
    let source = "/* 😀 */ int f(int value) { { int value[3] = {1, 2, 3}; value[0] = value[1]; } return value; }";
    assert_hover(source, "value[", 2, "int value[3]");
    assert_hover(source, "value;", 0, "int value");
    assert_definition(source, "value[1]", 0, "value[3]", 0);
    let end = position(source, "value;", 0).column + "value".len();
    let symbol = find(source, Span { line: 1, column: end }).unwrap();
    assert_eq!(symbol.definition.span.column, position(source, "value)", 0).column);
    assert!(find(source, Span { line: 1, column: end + 1 }).is_none());
}

#[test]
fn bounded_c_types_keep_their_source_declarations() {
    for (source, needle, expected) in [
        (
            "int f() { char byte = 'x'; return byte; }",
            "byte;",
            "char byte",
        ),
        (
            "char f() { return 'x'; } int g() { return f(); }",
            "f();",
            "char f()",
        ),
        (
            "int f() { int *pointer; return pointer; }",
            "pointer;",
            "int * pointer",
        ),
        (
            "int f() { const int value = 1; return value; }",
            "value;",
            "const int value",
        ),
    ] {
        assert_hover(source, needle, 0, expected);
    }
}

#[test]
fn functions_parameters_recursion_and_local_function_shadowing() {
    let source = "int helper(int value) { return helper(value); } int other() { int helper = 1; return helper; } int last() { return helper(2); }";
    assert_definition(source, "helper(value", 0, "helper(int", 0);
    assert_definition(source, "value);", 0, "value)", 0);
    let source = "int helper() { return 1; } int other() { int helper = 0; return helper(); }";
    assert_definition(source, "helper();", 0, "helper =", 0);
    let source = "int first(int value) { return value; } int second() { return value; }";
    assert!(find(source, position(source, "value;", 1)).is_none());
}

#[test]
fn nonblock_clauses_do_not_leak_declarations() {
    let source =
        "int f(int x) { if (x) int y = x; else int y = x; while (x) int z = x; return y + z; }";
    assert_definition(source, "x;", 0, "x)", 0);
    assert_definition(source, "x;", 1, "x)", 0);
    assert_definition(source, "x;", 2, "x)", 0);
    assert!(find(source, position(source, "y +", 0)).is_none());
    assert!(find(source, position(source, "z;", 0)).is_none());
}

#[test]
fn file_objects_follow_declaration_order_and_lexical_shadowing() {
    let source = "int early(void) { return shared; }\n\
        extern int shared;\n\
        int *pointer = &shared;\n\
        int shared = 7;\n\
        int uses(void) { int local = shared; { int shared = 8; local += shared; } return local; }";
    assert!(find(source, position(source, "shared;", 0)).is_none());
    assert_definition(source, "shared;", 2, "shared;", 1);
    assert_definition(source, "shared;", 3, "shared;", 1);
    assert_definition(source, "shared;", 4, "shared = 8", 0);
    assert_hover(source, "shared;", 3, "int shared");
    assert_highlight_group(
        source,
        &[("shared;", 1), ("shared;", 2), ("shared = 7", 0), ("shared;", 3)],
    );
}
