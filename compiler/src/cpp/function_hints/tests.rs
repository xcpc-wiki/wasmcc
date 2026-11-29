use super::*;

pub(super) fn cursor(marked: &str) -> (String, Span) {
    let offset = marked.find('$').unwrap();
    let prefix = &marked[..offset];
    let position = Span {
        line: prefix.chars().filter(|c| *c == '\n').count() + 1,
        column: prefix.rsplit('\n').next().unwrap().chars().count() + 1,
    };
    (marked.replacen('$', "", 1), position)
}

pub(super) fn completion(source: &str, position: Span) -> Option<(Completion, bool)> {
    let request = CompletionRequest::new(crate::symbols::completion_probe(source, position)?);
    complete_with_context(&request)
}

fn labels(marked: &str) -> Vec<String> {
    let (source, position) = cursor(marked);
    completion(&source, position)
        .unwrap()
        .0
        .items
        .into_iter()
        .map(|item| item.label)
        .collect()
}

fn declaration(marked: &str) -> String {
    let (source, position) = cursor(marked);
    hover(&source, position).unwrap().declaration
}

#[test]
fn vector_member_completion_recovers_and_replaces_only_the_typed_prefix() {
    let (source, position) =
        cursor("#include <vector>\n// 中文😀\nvoid f(){std::vector<int> values;values.pu$");
    let (result, _) = completion(&source, position).unwrap();
    assert_eq!(result.range.span.line, 3);
    assert_eq!(result.range.span.column, position.column - 2);
    assert_eq!(result.range.length, 2);
    assert!(result.items.iter().any(|item| item.label == "push_back"));
}

#[test]
fn iterator_overloads_preserve_distinct_parameter_shapes() {
    let text =
        declaration("#include <vector>\nvoid f(){ std::vector<int> a; a.ins$ert(a.begin(), 1); }");
    let parameter_types: Vec<Vec<Vec<String>>> = text
        .lines()
        .map(|line| {
            let tokens = token::scan(line).unwrap();
            let start = tokens.iter().position(|token| token.text == "(").unwrap() + 1;
            let end = tokens.iter().rposition(|token| token.text == ")").unwrap();
            tokens[start..end]
                .split(|token| token.text == ",")
                .map(|parameter| {
                    parameter[..parameter.len() - 1]
                        .iter()
                        .map(|token| token.text.clone())
                        .collect()
                })
                .collect()
        })
        .collect();
    for expected in [
        vec![vec!["int", "*"], vec!["int"], vec!["int"]],
        vec![vec!["int", "*"], vec!["int"]],
        vec![vec!["int", "*"], vec!["int", "*"], vec!["int", "*"]],
    ] {
        assert!(
            parameter_types.iter().any(|actual| actual == &expected),
            "{text}"
        );
    }
}

#[test]
fn receiver_inference_uses_declarations_references_auto_index_and_call_results() {
    for expression in [
        "#include <vector>\nvoid f(){ std::vector<int> a; std::vector<int>* p = &a; p->pu$ }",
        "#include <vector>\nvoid f(){ std::vector<int> a; auto &ref = a; ref.pu$ }",
        "#include <vector>\nvoid f(){ std::vector<std::vector<int>> a(1); a[0].pu$ }",
        "#include <vector>\nvoid f(){ std::vector<std::vector<int>> a(1); a.front().pu$ }",
        "#include <vector>\nstd::vector<int> make(); void f(){ make().pu$ }",
    ] {
        assert!(
            labels(expression).iter().any(|name| name == "push_back"),
            "{expression}"
        );
    }
}

#[test]
fn subscript_completion_uses_the_selected_overload_or_agreeing_recovery_candidates() {
    let declarations = "struct First {void first();};struct Second {void second();};";
    let overloaded = "struct Box {First a;Second b;\
        First& operator[](int){return a;}Second& operator[](double){return b;}};";
    let agreeing = "struct Box {First a;\
        First& operator[](int){return a;}First& operator[](double){return a;}};";
    for (operators, index, expected) in [
        (overloaded, "0.5", &["second"][..]),
        (overloaded, "unknown()", &[][..]),
        (agreeing, "unknown()", &["first"][..]),
    ] {
        let source = format!("{declarations}{operators}void f(){{Box box;box[{index}].$;}}");
        assert_eq!(labels(&source), expected, "{source}");
    }
}

#[test]
fn algorithm_completion_respects_import_scope_and_shadowing() {
    for (source, visible) in [
        ("void f(){std::so$}", false),
        ("#include <vector>\nvoid f(){std::so$}", false),
        ("#include <algorithm>\nvoid f(){std::so$}", true),
        ("#include <algorithm>\nvoid f(){so$}", false),
        ("#include <algorithm>\nusing namespace std;void f(){so$}", true),
        ("#include <algorithm>\nvoid f(){using std::sort;so$}", true),
        ("#include <algorithm>\nvoid f(){{using std::sort;}so$}", false),
        ("#include <algorithm>\nvoid f(){so$;using std::sort;}", false),
        ("#include <algorithm>\nusing namespace std;void f(){int sort;so$}", false),
        ("#include <algorithm>\nvoid f(){int std;std::so$}", false),
    ] {
        assert_eq!(labels(source).iter().any(|name| name == "sort"), visible, "{source}");
    }
}

#[test]
fn member_completion_uses_the_binding_visible_after_shadowing() {
    assert!(
        labels("#include <vector>\nvoid f(){std::vector<int> a;{int a;}a.pu$}")
            .iter()
            .any(|name| name == "push_back")
    );
    for source in [
        "#include <vector>\nvoid f(){std::vector<int> a;{int a;a.pu$}}",
        "#include <vector>\nstd::vector<int> values;void f(){auto values=unknown();values.pu$}",
        "void f(){int push_back;int receiver;receiver.pu$}",
        "void f(){int local_only;std::local_$}",
    ] {
        assert!(labels(source).is_empty(), "{source}");
    }
}

#[test]
fn unfinished_calls_keep_signature_help_and_substituted_types() {
    for (marked, parameter, label) in [
        (
            "#include <vector>\n#line 900 \"logical.cpp\"\nvoid f(){std::vector<int> a;a.resize(4,$",
            1,
            "resize",
        ),
        (
            "struct C {void add(int x,int y);};void f(){C c;c.add(1,$",
            1,
            "C::add",
        ),
        (
            "auto number(int n){return n+0.5;}void f(){number($",
            0,
            "double number(int n)",
        ),
    ] {
        let (source, position) = cursor(marked);
        let help = signature_help(&source, position).unwrap();
        assert_eq!(help.active_parameter, parameter, "{marked}");
        let signature = &help.signatures[help.active_signature];
        assert!(signature.label.contains(label), "{marked}");
        assert!(
            signature.label[signature.parameter_start..].starts_with(&signature.parameters[0]),
            "{marked}"
        );
    }
}

#[test]
fn unfinished_member_calls_still_have_hover() {
    let text = declaration("#include <vector>\nvoid f(){ std::vector<int> a; a.pu$sh_back(");
    assert!(text.contains("int value"));
}

#[test]
fn nested_calls_literals_comments_and_template_commas_do_not_change_parameter() {
    for (marked, expected) in [
        ("#include <vector>\n#include <algorithm>\nvoid f(){std::vector<int> a;std::sort(a.begin(),a.end(),$);}", 2),
        ("void take(int a,int b);void f(){take((1,2),$);}", 1),
        ("void take(int a,int b);void f(){take(1 /* , , */,$);}", 1),
        ("void take(int a,int b);void f(){take(1,($));}", 1),
        ("void take(const char* a,int b);void f(){take(\",,\",$);}", 1),
        ("#include <utility>\nvoid take(std::pair<int,int> a,int b);void f(){take(std::pair<int,int>(1,2),$);}", 1),
    ] {
        let (source, position) = cursor(marked);
        let help = signature_help(&source, position).unwrap();
        assert_eq!(help.active_parameter, expected, "{marked}");
    }
    let (source, position) = cursor(
        "#include <vector>\n#include <algorithm>\nvoid f(){ std::vector<int> a; std::sort(a.begin(), a.end($)); }",
    );
    let help = signature_help(&source, position).unwrap();
    assert!(help.signatures[0].label.contains("::end("));
    assert_eq!(help.active_parameter, 0);
}

#[test]
fn native_callable_hover_requires_its_header() {
    for (header, marked, expected) in [
        ("cstdio", "void f(){pri$ntf(\"%d\",1);}", "printf(const char *"),
        ("cmath", "void f(){std::sq$rt(2);}", "double"),
    ] {
        let (source, position) = cursor(marked);
        assert!(hover(&source, position).is_none(), "{marked}");
        let text = declaration(&format!("#include <{header}>\n{marked}"));
        assert!(text.contains(expected), "{text}");
        if header == "cstdio" {
            assert!(text.contains("..."), "{text}");
        }
    }
}

#[test]
fn callable_queries_do_not_target_comments_or_literals() {
    for source in [
        "void f(){ /* std::so$ */ }",
        "void f(){ const char* s=\"std::so$\"; }",
    ] {
        let (source, position) = cursor(source);
        assert!(completion(&source, position).is_none());
        assert!(hover(&source, position).is_none());
    }
}

#[test]
fn user_class_member_completion_resolves_access_and_chained_receivers() {
    let names = labels(
        "template<class T> class Box {void hidden();public:void put(T value);};void f(){Box<double> box;box.$}",
    );
    assert!(names.iter().any(|name| name == "put"));
    assert!(!names.iter().any(|name| name == "hidden"));
    assert!(
        labels("#include <vector>\nstruct C {std::vector<int> values;};void f(){C c;c.values.pu$}")
            .iter()
            .any(|name| name == "push_back")
    );
}

#[test]
fn global_auto_and_namespace_receivers_keep_their_import_scope() {
    for source in [
        "#include <vector>\nusing namespace std;auto values=vector<int>();void f(){values.pu$}",
        "#include <vector>\nnamespace data {std::vector<int> values;void f(){values.pu$}}",
    ] {
        assert!(labels(source).iter().any(|name| name == "push_back"), "{source}");
    }
}

#[test]
fn class_method_bodies_keep_receiver_and_field_bindings() {
    assert!(
        labels("#include <vector>\nstruct C { std::vector<int> values; void f(){ values.pu$ } };")
            .iter()
            .any(|name| name == "push_back")
    );
    assert!(
        labels("struct C { void add(int n); void f(){ this->ad$ } };")
            .iter()
            .any(|name| name == "add")
    );
}

