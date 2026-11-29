use super::*;

fn marked(source: &str) -> (String, Span) {
    let marker = source.find('@').unwrap();
    let prefix = &source[..marker];
    let position = Span {
        line: prefix
            .chars()
            .filter(|character| *character == '\n')
            .count()
            + 1,
        column: prefix.rsplit('\n').next().unwrap().chars().count() + 1,
    };
    (source.replacen('@', "", 1), position)
}

fn hint(source: &str) -> Hover {
    let (source, position) = marked(source);
    hover(&source, position).expect("class hover")
}

fn absent(source: &str) {
    let (source, position) = marked(source);
    assert!(hover(&source, position).is_none());
}

#[test]
fn declared_struct_hover_shows_members_but_not_bodies() {
    let result = hint("struct Gad@get { int value; int size() { return value; } };");
    assert!(result.declaration.starts_with("struct Gadget"));
    assert!(result.declaration.contains("int value;"));
    assert!(result.declaration.contains("int size();"));
    assert!(!result.declaration.contains("return value"));
    assert_eq!(result.range.length, "Gadget".len());
}

#[test]
fn class_hover_keeps_public_prototypes_when_bodies_are_out_of_line() {
    let result = hint(
        "class Secret { int hidden; void internal() {} public: Secret(int n); int exposed; int get() const; protected: int inherited; }; int Secret::get() const { return exposed; } Sec@ret object;",
    );
    assert!(result.declaration.starts_with("class Secret"));
    assert!(result.declaration.contains("Secret(int n);"));
    assert!(result.declaration.contains("int exposed;"));
    assert!(result.declaration.contains("int get() const;"));
    assert!(!result.declaration.contains("void Secret"));
    for private in ["hidden", "internal", "inherited", "return exposed"] {
        assert!(!result.declaration.contains(private));
    }
}

#[test]
fn library_vector_uses_real_public_declarations_and_selected_name_range() {
    let result = hint("#include <vector>\n#line 700 \"virtual.cpp\"\nstd::vec@tor<double> values;");
    assert!(result.declaration.starts_with("class std::vector<double>"));
    assert!(result.declaration.contains("push_back(double value)"));
    assert!(result.declaration.contains("double & operator[](int i)"));
    assert!(
        result
            .declaration
            .contains("vector(int n = 0, double value = double())")
    );
    assert_eq!(result.range.span.line, 3);
    assert_eq!(result.range.span.column, 6);
    assert_eq!(result.range.length, 6);
}

#[test]
fn templates_substitute_public_fields_methods_dimensions_and_base() {
    let result = hint(
        "template<class T> struct Base {}; template<class T, int N> struct Box : public Base<T> { T data[N]; const T *view; T get(T value) const { return value; } private: T hidden; }; Bo@x<double, 3> box;",
    );
    assert!(
        result
            .declaration
            .contains("struct Box<double,3> : public Base<double>")
    );
    assert!(result.declaration.contains("double data[3];"));
    assert!(result.declaration.contains("const double * view;"));
    assert!(
        result
            .declaration
            .contains("double get(double value) const;")
    );
    assert!(!result.declaration.contains("hidden"));
}

#[test]
fn namespace_aliases_typedefs_and_scoped_aliases_keep_original_ranges() {
    for source in [
        "namespace a { struct Item { int from_a; }; } namespace b { struct Item { int from_b; }; } a::It@em value;",
        "namespace a { struct Item { int from_a; }; } using Alias = a::Item; Ali@as value;",
        "namespace a { struct Item { int from_a; }; } using Ali@as = a::Item;",
        "namespace a { struct Item { int from_a; }; } typedef a::Item Ali@as;",
        "namespace a { struct Item { int from_a; }; } void f() { using Alias = a::Item; Ali@as value; }",
        "namespace a { struct Item { int from_a; }; } using namespace a; It@em value;",
    ] {
        let result = hint(source);
        assert!(result.declaration.starts_with("struct a::Item"));
        assert!(result.declaration.contains("from_a"));
        assert!(!result.declaration.contains("from_b"));
        let (source, _) = marked(source);
        let start = offset(&source, result.range.span).unwrap();
        let selected: String = source[start..].chars().take(result.range.length).collect();
        assert!(selected == "Alias" || selected == "Item");
    }
}

#[test]
fn template_aliases_resolve_actual_instance_not_alias_spelling() {
    let result = hint(
        "#include <vector>\ntemplate<class T> using Values = std::vector<T>; Val@ues<double> values;",
    );
    assert!(result.declaration.starts_with("class std::vector<double>"));
    assert!(result.declaration.contains("push_back(double value)"));
    assert_eq!(result.range.length, 6);
}

#[test]
fn source_provenance_rejects_same_name_values_comments_strings_and_macros() {
    for source in [
        "struct Gadget {}; void f() { int Gad@get = 0; }",
        "struct Gadget {}; void f() { int Gadget = 0; Gad@get = 1; }",
        "struct Gadget {}; // Gad@get\n",
        "struct Gadget {}; const char *text = \"Gad@get\";",
        "#define KIND Gadget\nstruct Gadget {}; K@IND object;",
    ] {
        absent(source);
    }
}

#[test]
fn recovery_discards_failed_statement_type_facts_but_keeps_valid_prefix() {
    absent("struct Gadget {}; void f() { Gad@get broken = ; Gadget discarded; }");
    absent("struct Gadget {}; void f() { Gadget broken = ; Gad@get discarded; }");
    let result = hint("struct Gadget {}; void f() { Gad@get valid; Gadget broken = ; }");
    assert!(result.declaration.starts_with("struct Gadget"));
}

#[test]
fn ambiguous_imports_and_shadowed_qualifiers_do_not_guess() {
    absent(
        "namespace a { struct Item {}; } namespace b { struct Item {}; } using namespace a; using namespace b; void f() { It@em value; }",
    );
    absent("namespace a { struct Item {}; } void f() { int a = 0; a::It@em value; }");
}

#[test]
fn constructor_types_follow_supported_expression_and_recovery_provenance() {
    absent("namespace a { struct Item { Item(int value); }; } void f() { a::It@em(3); }");
    let result = hint(
        "namespace a { struct Item { Item(int value); }; } void f() { auto object = a::It@em(3); }",
    );
    assert!(result.declaration.starts_with("struct a::Item"));
    assert!(result.declaration.contains("Item(int value);"));
}

#[test]
fn public_api_preserves_special_members_and_complex_declarators() {
    let result = hint(
        "#include <vector>\nstruct Bo@x { Box() = default; Box(int value) = delete; template<class T> T convert(T value) { return value; } int (*invoke)(double); int apply(std::vector<int> values = {1,2}) { return values[0]; } };",
    );
    let declaration: String = result
        .declaration
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    for expected in [
        "Box()=default;",
        "Box(intvalue)=delete;",
        "template<classT>Tconvert(Tvalue);",
        "invoke)(double);",
        "values={1,2}",
    ] {
        assert!(declaration.contains(expected), "{declaration}");
    }
    assert!(!declaration.contains("return"), "{declaration}");
}

#[test]
fn forward_declarations_do_not_invent_class_definitions() {
    let result = hint("class Fu@ture;");
    assert!(result.declaration.contains("class Future;"));
    assert!(!result.declaration.contains('{'));
}

#[test]
fn invalid_template_arity_does_not_fabricate_an_instance_api() {
    absent("#include <vector>\nstd::vec@tor<> values;");
    absent("#include <vector>\nstd::vec@tor<double, int> values;");
    absent("struct Item {}; It@em<double> value;");
}

#[test]
fn specializations_select_the_compiler_api_instead_of_the_primary_template() {
    let result = hint(
        "template<class T>struct Box{int primary;};template<class T>struct Box<T*>{T pointed;};Bo@x<int*> value;",
    );
    let declaration: String = result
        .declaration
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    assert!(declaration.contains("intpointed;"), "{declaration}");
    assert!(!declaration.contains("primary"));
    absent(
        "template<class T,class U>struct Pair{int primary;};template<class T>struct Pair<T,int>{T first;};template<class T>struct Pair<int,T>{T second;};Pa@ir<int,int> value;",
    );
}

#[test]
fn field_aliases_preserve_declarator_shapes_without_adding_pointer_layers() {
    let result = hint(
        "#include <vector>\n#define MATRIX std::vector<std::vector<int>>\nusing Ptr=int*;struct Li@nk { Ptr first, second; int *left, right; static const int limit=3; MATRIX rows; };",
    );
    let declaration: String = result
        .declaration
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    assert!(declaration.contains("Ptrfirst;"), "{declaration}");
    assert!(declaration.contains("Ptrsecond;"), "{declaration}");
    assert!(declaration.contains("int*left;"), "{declaration}");
    assert!(declaration.contains("intright;"), "{declaration}");
    assert!(
        declaration.contains("staticconstintlimit;"),
        "{declaration}"
    );
    assert!(
        declaration.contains("std::vector<std::vector<int>>rows;"),
        "{declaration}"
    );
}

#[test]
fn unrelated_headers_do_not_supply_vector_class_declarations() {
    absent("std::vec@tor<int> values;");
    absent("#include <cmath>\nstd::vec@tor<int> values;");
}
