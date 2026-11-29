use super::tests::{
    assert_completion, assert_definition, assert_highlight_group, assert_highlights, assert_hover,
    position,
};
use super::*;

#[test]
fn declarations_preserve_float_and_double_source_spelling() {
    let source = "float blend(float left, double right, int count) { float first = (double)left, second = first, values[2] = {left, right}; double wide = second; return values[count] + wide; } double later(void) { return blend(.5f, 2., 0); }";
    assert_hover(
        source,
        "blend(.5f",
        0,
        "float blend(float left, double right, int count)",
    );
    assert_hover(source, "first,", 0, "float first");
    assert_hover(source, "second;", 0, "float second");
    assert_hover(source, "values[count]", 0, "float values[2]");
}

#[test]
fn casts_and_unevaluated_sizeof_keep_source_bindings() {
    let source = "double helper(float input) { return (double)input; } int f(float value) { double values[2] = {value, .5}; return (int)(value + sizeof(value++) + sizeof values + sizeof(helper((float)value)) + sizeof(double)); }";
    assert_definition(source, "input;", 0, "input)", 0);
    assert_definition(source, "value++", 0, "value)", 0);
    assert_definition(source, "values +", 0, "values[2]", 0);
    assert_highlight_group(source, &[("input)", 0), ("input;", 0)]);
    assert_highlight_group(
        source,
        &[
            ("value)", 0),
            ("value,", 0),
            ("value +", 0),
            ("value++", 0),
            ("value))", 0),
        ],
    );
    assert_highlight_group(source, &[("values[2]", 0), ("values +", 0)]);
    assert_highlight_group(source, &[("helper(float", 0), ("helper((float)", 0)]);
    assert_highlights(source, "sizeof(double)", 0, &[]);
}

#[test]
fn floating_completion_keeps_spelling_scopes_and_operand_traversal() {
    for expression in [
        "(float)|va;",
        "sizeof((double)|va);",
        "sizeof(|va",
        "(double)|va",
    ] {
        let source = format!(
            "float f(double value) {{ float local[2] = {{.5f, 2.}}; {{ float value = 1.; {expression} }} }} double later(float input) {{ return input; }}"
        );
        assert_completion(
            &source,
            &[
                ("f", 3, "float f(double value)"),
                ("later", 3, "double later(float input)"),
                ("local", 6, "float local[2]"),
                ("value", 6, "float value"),
            ],
        );
    }
}

#[test]
fn floating_literals_are_not_identifier_query_or_completion_sites() {
    let source =
        "float f(double value) { float local = .5f; local = 2.e+1F + value; return local; }";
    for literal in [".5f", "2.e+1F"] {
        assert!(find(source, position(source, literal, 0)).is_none());
    }
    for expression in [".5|", "2.|", "2.e|", "2.e+1F|", "1e-2|", ".5f|"] {
        assert_completion(
            &format!("float f(double value) {{ return {expression}; }}"),
            &[],
        );
    }
}

#[test]
fn sizeof_intrinsic_does_not_hide_or_invent_source_function_references() {
    let source = "float __c_sizeof(float input) { return input; } double f(double value) { return sizeof(__c_sizeof((float)value)); }";
    assert_definition(source, "__c_sizeof((float)", 0, "__c_sizeof(float", 0);
    assert_hover(
        source,
        "__c_sizeof((float)",
        0,
        "float __c_sizeof(float input)",
    );
    assert_highlight_group(
        source,
        &[("__c_sizeof(float", 0), ("__c_sizeof((float)", 0)],
    );
    assert!(find(source, position(source, "sizeof(__c", 0)).is_none());
}
