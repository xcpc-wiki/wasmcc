use super::tests::{assert_definition, assert_hover, position};
use super::*;

#[test]
fn broken_sibling_bodies_preserve_signatures_and_good_functions_in_both_orders() {
    let good = "double good(float input) { float value = (double)input; return value + broken(value); }\n";
    let broken = "float broken(double arg) { float local = arg; double bad = ; local = arg; }\n";
    for source in [format!("{good}{broken}"), format!("{broken}{good}")] {
        assert_definition(&source, "input;", 0, "input)", 0);
        assert_definition(&source, "broken(value)", 0, "broken(double", 0);
        assert_hover(&source, "broken(value)", 0, "float broken(double arg)");
        assert_hover(&source, "local =", 0, "float local");
        assert!(find(&source, position(&source, "bad =", 0)).is_none());
        assert!(find(&source, position(&source, "local =", 1)).is_none());
    }
}

#[test]
fn unfinished_function_keeps_only_complete_statement_prefixes() {
    let prefix = "/* 😀 */ int main(void) {\n float value = .5f;\n double output = (double)value;\n sizeof(value++);\n";
    for source in [
        prefix.to_owned(),
        format!("{prefix} int pending ="),
        format!("{prefix} return value +"),
    ] {
        assert_hover(&source, "main(", 0, "int main(void)");
        assert_definition(&source, "value;", 0, "value =", 0);
        assert_hover(&source, "value++", 0, "float value");
        if source.contains("pending") {
            assert!(find(&source, position(&source, "pending", 0)).is_none());
        }
        if source.contains("return") {
            assert!(find(&source, position(&source, "value +", 0)).is_none());
        }
    }
}

#[test]
fn malformed_inner_shadows_and_discarded_tails_never_fall_back_to_outer_names() {
    for inner in [
        "int value = ; value++;",
        "int value = 2; value++; int invalid = ; value++;",
        "if (value + ) { value++; } value++;",
    ] {
        let source = format!("int f(int value) {{ {{ {inner} }} return value; }}");
        assert_definition(&source, "value;", 0, "value)", 0);
        assert_hover(&source, "value;", 0, "int value");
        let discarded = if inner.starts_with("int value = 2") {
            1
        } else {
            0
        };
        assert!(find(&source, position(&source, "value++;", discarded)).is_none());
        if inner.starts_with("int value = 2") {
            assert_definition(&source, "value++;", 0, "value =", 0);
            assert_hover(&source, "value++;", 0, "int value");
        }
    }
}

#[test]
fn recovery_skips_nested_braces_and_resumes_only_at_its_own_block_boundary() {
    let source = "int f(int value) { { int inner = value; int bad = { value; { value; } }; printf(\"}\"); value++; } int after = value; return after; } int later(int arg) { return arg; }";
    assert_definition(source, "value;", 0, "value)", 0);
    assert_hover(source, "inner =", 0, "int inner");
    for occurrence in [1, 2] {
        assert!(find(source, position(source, "value;", occurrence)).is_none());
    }
    assert!(find(source, position(source, "value++;", 0)).is_none());
    assert_definition(source, "value;", 3, "value)", 0);
    assert_definition(source, "after;", 0, "after =", 0);
    // A parser can consume `}` while attempting an expression. Recovery
    // must rewind to the statement start to find the correct boundary.
    let source = "int f(int value) { { int invalid = } return value; }";
    assert_definition(source, "value;", 0, "value)", 0);
}

#[test]
fn loop_scope_survives_a_later_syntax_error() {
    let source =
        "int f() { int i = 7; for (int i = i; i < 2; i++) { i++; } int invalid = ; return i; }";
    assert_definition(source, "i++)", 0, "i =", 1);
    assert_definition(source, "i++;", 0, "i =", 1);
    assert!(find(source, position(source, "i;", 1)).is_none());
}

