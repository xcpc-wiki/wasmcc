use super::tests::assert_completion;

#[test]
fn completion_snapshots_parameters_and_nearest_locals() {
    assert_completion(
        "int f(int argument) { int value[2] = {1, 2}; { int value = 2; int local = argument; |; int after = 1; } }",
        &[
            ("argument", 6, "int argument"),
            ("f", 3, "int f(int argument)"),
            ("local", 6, "int local"),
            ("value", 6, "int value"),
        ],
    );
    assert_completion(
        "int f(int argument) { int value[2] = {1, 2}; { int expired = 1; } |; }",
        &[
            ("argument", 6, "int argument"),
            ("f", 3, "int f(int argument)"),
            ("value", 6, "int value[2]"),
        ],
    );
}

#[test]
fn completion_obeys_declarator_and_statement_order() {
    assert_completion(
        "int f(int parameter) { int earlier = 1; int current = |, later = 2; }",
        &[
            ("current", 6, "int current"),
            ("earlier", 6, "int earlier"),
            ("f", 3, "int f(int parameter)"),
            ("parameter", 6, "int parameter"),
        ],
    );
}

#[test]
fn completion_sees_only_file_objects_already_declared() {
    assert_completion(
        "int global_first; int global_current = global|, global_later = 1;",
        &[("global_first", 6, "int global_first"), ("global_current", 6, "int global_current")],
    );
    assert_completion(
        "int global_first; int f(void) { int global_first[2]; return global|; } int global_later;",
        &[("global_first", 6, "int global_first[2]")],
    );
}

#[test]
fn completion_keeps_for_bindings_only_inside_the_loop() {
    assert_completion(
        "int f(int parameter) { for (int index = 0; index < 2; index++) { int local = 1; |; } }",
        &[
            ("f", 3, "int f(int parameter)"),
            ("index", 6, "int index"),
            ("local", 6, "int local"),
            ("parameter", 6, "int parameter"),
        ],
    );
    assert_completion(
        "int f(int parameter) { for (int index = 0; index < 2; index++) {} |; }",
        &[
            ("f", 3, "int f(int parameter)"),
            ("parameter", 6, "int parameter"),
        ],
    );
    assert_completion(
        "int f(int parameter) { for (int index = 0; |",
        &[
            ("f", 3, "int f(int parameter)"),
            ("index", 6, "int index"),
            ("parameter", 6, "int parameter"),
        ],
    );
}

#[test]
fn completion_keeps_forward_functions_during_fallback() {
    assert_completion(
        "int f(int parameter) { int value = 1; |va } int later(int input) { return input; } void notify(void) {}",
        &[
            ("f", 3, "int f(int parameter)"),
            ("later", 3, "int later(int input)"),
            ("notify", 3, "void notify(void)"),
            ("parameter", 6, "int parameter"),
            ("value", 6, "int value"),
        ],
    );
    assert_completion(
        "int f(int value) { |va } int repeated() { return 1; } int repeated() { return 2; }",
        &[("f", 3, "int f(int value)"), ("value", 6, "int value")],
    );
}

#[test]
fn completion_accepts_callees_arguments_and_recovered_conditions() {
    for source in [
        "int f(int value) { |va(); }",
        "int f(int value) { if (|va) {} }",
        "int f(int value) { while (|va",
        "int f(int value) { return |va",
    ] {
        assert_completion(
            source,
            &[("f", 3, "int f(int value)"), ("value", 6, "int value")],
        );
    }
    assert_completion(
        "int f(int value) { return helper(|va } int helper(int argument) { return argument; }",
        &[
            ("f", 3, "int f(int value)"),
            ("helper", 3, "int helper(int argument)"),
            ("value", 6, "int value"),
        ],
    );
}

#[test]
fn completion_ambiguous_inner_bindings_block_outer_names() {
    assert_completion(
        "int f(int value, int other) { { int value = 1; int value = 2; |; } }",
        &[
            ("f", 3, "int f(int value, int other)"),
            ("other", 6, "int other"),
        ],
    );
    assert_completion(
        "int helper(void) { return 1; } int f(void) { int helper = 1; |; }",
        &[("f", 3, "int f(void)"), ("helper", 6, "int helper")],
    );
}

#[test]
fn completion_never_revives_discarded_shadows() {
    for inner in [
        "int value = ; |;",
        "int value = 2; int bad = ; |;",
    ] {
        let source = format!("int f(int value) {{ {{ {inner} }} return value; }}");
        assert_completion(&source, &[]);
    }
    // An error after a reliable expression does not erase that prefix.
    assert_completion(
        "int f(int value) { |; int bad = ; value++; }",
        &[("f", 3, "int f(int value)"), ("value", 6, "int value")],
    );
}

#[test]
fn completion_in_variadic_macro_arguments_preserves_va_list_spelling() {
    assert_completion(
        "#include <stdarg.h>\nint forward(const char *format, ...) { va_list args; va_list copy; va_start(args, format); va_copy(copy, ar|); }",
        &[("args", 6, "va_list args")],
    );
}

#[test]
fn completion_rejects_nonexpression_and_noncode_sites() {
    for source in [
        "int f(int value) { printf(\"va|\"); }",
        "int f(int value) { /* va| */ return value; }",
        "int f(int value) { // va|\n return value; }",
        "int f(int value) { return 'v|'; }",
        "int f(int value) { value.va|; }",
        "int f(int value) { value->va|; }",
        "int f(int value) { value::va|; }",
        "int f(int value) { return 123|; }",
        "int f(int value) { return 0xva|; }",
        "int f(int value) { int va|; }",
        "int f(int value) { int va| = value; }",
        "int va|(int value) { return value; }",
        "int f(int va|) { return 1; }",
        "#include <va|>\nint f(int value) { return value; }",
    ] {
        assert_completion(source, &[]);
    }
}
