use super::tests::{check, declaration, query};
use super::*;

#[test]
fn declarations_retain_qualifiers_and_declarators() {
    declaration(
        "int f(const int &^value){return @value;}",
        "const int &value",
    );
    declaration(
        "int f(int const &^value){return @value;}",
        "int const &value",
    );
    declaration(
        "int f(){int *const ^pointer=nullptr; return @pointer;}",
        "int *const pointer",
    );
    declaration(
        "int f(){const int *^pointer=nullptr; return @pointer;}",
        "const int *pointer",
    );
    declaration(
        "int f(){int ^values[2][3]={{1}}; return @values[0][0];}",
        "int values[2][3]",
    );
    declaration("int f(int ^values[3]){return @values[0];}", "int values[3]");
    declaration(
        "int f(){int *first=nullptr, ^second=2; return @second;}",
        "int second",
    );
    declaration(
        "int f(){int (*^callback)(int);return @callback(1);}",
        "int (*callback)(int)",
    );
    declaration(
        "int f(){const int // type\n&^value=1;return @value;}",
        "const int &value",
    );
}

#[test]
fn declarations_preserve_alias_templates_and_resolve_auto() {
    declaration(
        "using Count=unsigned long; int f(){Count ^count=1;return @count;}",
        "Count count",
    );
    declaration(
        "int f(){using Count=long; Count ^count=1;return @count;}",
        "Count count",
    );
    declaration(
        "#include <vector>\nint f(){std::vector<std::vector<int>> ^values; @values;}",
        "std::vector<std::vector<int>> values",
    );
    declaration(
        "int f(int n){const auto &^value=n;return @value;}",
        "const int &value",
    );
    declaration("void f(int n){auto *^pointer=&n;@pointer;}", "int *pointer");
}

#[test]
fn function_hover_preserves_qualifiers_parameters_and_exception_specifiers() {
    declaration(
        "const int *^pick(const int &value, int index){return nullptr;} int f(){@pick(1,2);}",
        "const int *pick(const int &value, int index)",
    );
    declaration(
        "int add(int other); int ^add(int value){return value;} int f(){return @add(1);}",
        "int add(int value)",
    );
    declaration(
        "int ^ready() noexcept {return 1;} int f(){return @ready();}",
        "int ready() noexcept",
    );
    declaration(
        "int ^unnamed(const int &, int *); int f(){return @unnamed(1,nullptr);}",
        "int unnamed(const int &, int *)",
    );
    declaration(
        "using Count=int;const char *label(const Count & n=3);const char *^label(const Count & n){return nullptr;}void use(){@label();}",
        "const char *label(const Count & n = 3)",
    );
    declaration(
        "int value;auto &^reference(){return value;}void f(){@reference();}",
        "int &reference()",
    );
    declaration(
        "auto ^number(){return 1+0.5;}void f(){@number();}",
        "double number()",
    );
}

#[test]
fn hover_uses_shadowed_binding_and_full_occurrence() {
    declaration(
        "int f(int value){{const int &^value=2;return val@ue;}}",
        "const int &value",
    );
    declaration(
        "int f(int ^value){{auto value=2;}return value@;}",
        "int value",
    );
    declaration(
        r#"int f(){const char *text="😀"; const int ^value=1; return @value;}"#,
        "const int value",
    );
    declaration(
        r#"int f(){char ^values[sizeof("😀")]; return @values[0];}"#,
        r#"char values[sizeof("😀")]"#,
    );
}

#[test]
fn expanded_types_do_not_supply_hover_spelling() {
    let symbol = query("#define TYPE int\nint f(){TYPE ^value=1;return @value;}").unwrap();
    assert!(symbol.declaration.is_none());
    let symbol = query(
        "#define TYPE int\nTYPE ^helper(int value){return value;} int f(){return @helper(1);}",
    )
    .unwrap();
    assert!(symbol.declaration.is_none());
}

#[test]
fn function_definitions_can_follow_calls_and_prototypes() {
    check("int f(){return tw@ice(2);} int ^twice(int x){return x*2;}");
    check("int twice(int other); int f(){return tw@ice(2);} int ^twice(int x){return x*2;}");
}

#[test]
fn loop_and_control_flow_scopes() {
    check("int i(){return 1;} int f(){for(int ^i=0;@i<2;++i){} return 0;}");
    check("int f(int ^x){do{int x=2;}while(@x); return 0;}");
    check("int ^x(){return 1;} int f(){while(1) int x=0; return @x();}");
    check("int f(){int values[2]={1,2};for(int ^x:values){return @x;}return 0;}");
    check("int ^x(){return 1;} int f(){int values[2]={1,2};for(int x:values){}return @x();}");
}

#[test]
fn includes_do_not_supply_document_spans() {
    check("#include <cmath>\nint f(){return sq@rt(4);}");
    check("#include <cmath>\nint sqrt(int x){return x;} int f(){return sq@rt(4.0);}");
    check(
        "#include <algorithm>\nint ^max(int a,int b){return a;} using namespace std;int f(){return ma@x(1,2);}",
    );
    check(
        "#include <algorithm>\nint max(int value){return value;} int f(){using std::max;return ma@x(1);}",
    );
}

#[test]
fn definitions_respect_ambiguous_overloads_and_qualified_lookup() {
    check("int choose(long long); double choose(double); int f(){return cho@ose(1);}");
    check(
        "int value(){return 1;} namespace N{int ^value(){return 2;}} int f(){return N::val@ue();}",
    );
    check("int choose(int x){return x;} int f(){return cho@ose<int>(1);}");
}

#[test]
fn ordinary_globals_and_namespace_objects_bind_without_name_barriers() {
    declaration("int ^cin=1;int f(){return @cin;}", "int cin");
    declaration(
        "namespace data{int ^value=1;}int f(){return data::@value;}",
        "int value",
    );
    check("int f(){return @later;}int later=1;");
    declaration(
        "#include <iostream>\nusing namespace std;int f(){int ^cin=7;return @cin;}",
        "int cin",
    );
}

#[test]
fn stream_header_hovers_use_declarations_but_never_main_definitions() {
    for (name, ty) in [("cin", "istream"), ("cout", "ostream")] {
        let line = format!("void f(){{std::{name};std::{name};}}");
        let source = format!("#include <iostream>\n#line 900 \"virtual.cpp\"\n{line}");
        let position = Span {
            line: 3,
            column: line.find(name).unwrap() + 1,
        };
        let (declaration, occurrence) = hover(&source, position).unwrap();
        let declaration = declaration.unwrap();
        assert!(declaration.contains(ty), "{declaration}");
        assert!(declaration.contains(name), "{declaration}");
        assert_eq!(occurrence.span.line, 3);
        assert_eq!(occurrence.span.column, position.column);
        assert_eq!(occurrence.length, name.len());
        assert!(find(&source, position).is_none());
        let ranges = occurrences(&source, position, true);
        assert_eq!(ranges.len(), 2);
        assert!(ranges.iter().all(|range| range.span.line == 3 && range.length == name.len()));
        let absent = format!("void f(){{std::{name};}}");
        assert!(
            hover(
                &absent,
                Span {
                    line: 1,
                    column: absent.find(name).unwrap() + 1
                }
            )
            .is_none()
        );
    }
    declaration(
        "#include <iostream>\n#line 200 \"other.cpp\"\nint ^value=3;\nint f(){return @value;}",
        "int value",
    );
    let source = "#include <iostream>\n#line 100 \"logical.cpp\"\nvoid f(){std::co;}";
    let column = source.lines().nth(2).unwrap().find("co;").unwrap() + 3;
    let completion =
        crate::symbols::complete(source, crate::Language::Cpp, Span { line: 3, column }).unwrap();
    assert!(completion.items.iter().any(|item| {
        item.label == "cout"
            && item
                .detail
                .as_ref()
                .is_some_and(|detail| detail.contains("ostream"))
    }));
    assert_eq!(completion.range.span.line, 3);
    assert_eq!(completion.range.length, 2);
}
