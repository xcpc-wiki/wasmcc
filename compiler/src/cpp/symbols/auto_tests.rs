use super::completion_tests::completion;
use super::tests::declaration;
use super::*;

#[test]
fn auto_keyword_hover_selects_keyword_but_defines_the_variable() {
    let source = "void f(){auto value=1+0.5;}";
    let keyword = source.find("auto").unwrap();
    let symbol = find(
        source,
        Span {
            line: 1,
            column: keyword + 2,
        },
    )
    .unwrap();
    assert_eq!(symbol.declaration.as_deref(), Some("double value"));
    assert_eq!(
        symbol.definition.span.column,
        source.find("value").unwrap() + 1
    );
    assert_eq!(symbol.occurrence.span.column, keyword + 1);
    assert_eq!(symbol.occurrence.length, 4);
}

#[test]
fn auto_hover_resolves_shadowing_ranges_and_concrete_templates() {
    declaration(
        "void f(){auto value=1;{auto ^value=0.5;@value;}}",
        "double value",
    );
    declaration(
        "void f(){auto ^value=1;{auto value=0.5;}@value;}",
        "int value",
    );
    declaration(
        "#include <vector>\nvoid f(){std::vector<double> values;for(auto &^value:values){@value;}}",
        "double &value",
    );
    declaration(
        "template<class T>void sample(T arg){auto ^value=arg;@value;}void f(){sample(1);sample(0.5);}",
        "auto value",
    );
    declaration("auto ^value=1+0.5;void f(){@value;}", "double value");
    declaration(
        "template<class T>struct Box{void sample(T input){auto ^value=input+0.5;@value;}};void f(){Box<int> box;box.sample(1);}",
        "double value",
    );
    declaration("auto ^value=missing();void f(){@value;}", "auto value");
}

#[test]
fn auto_completion_keeps_inferred_details_at_recovered_sites() {
    completion(
        "struct Values{int* begin();};void broken(){missing();}void f(){auto value=Values{};auto iterator=value.begin();@;}",
        &[
            ("broken", 3, "void broken()"),
            ("f", 3, "void f()"),
            ("value", 6, "Values value"),
            ("iterator", 6, "int* iterator"),
        ],
    );
    completion(
        "void f(){auto value=1+0.5;return @",
        &[("f", 3, "void f()"), ("value", 6, "double value")],
    );
}
