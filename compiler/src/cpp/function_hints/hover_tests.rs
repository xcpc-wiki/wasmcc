use super::*;

use super::tests::{completion, cursor};

fn declaration(marked: &str, name: &str) -> String {
    let (source, position) = cursor(marked);
    let result = hover(&source, position).unwrap_or_else(|| panic!("missing hover: {marked}"));
    let end = Span {
        line: result.range.span.line,
        column: result.range.span.column + result.range.length,
    };
    assert_eq!(
        &source[offset(&source, result.range.span).unwrap()..offset(&source, end).unwrap()],
        name
    );
    result.declaration
}

fn absent(marked: &str) {
    let (source, position) = cursor(marked);
    assert!(hover(&source, position).is_none(), "{marked}");
}

#[test]
fn callable_ranges_select_the_name_not_qualifiers_or_arguments() {
    for source in [
        "namespace numbers {int count(int n);}void use(){numbers::co$unt(1);}",
        "namespace numbers {int count(int n);}void use(){auto pointer=&numbers::co$unt;}",
    ] {
        let text = declaration(source, "count");
        assert!(text.contains("numbers::count(int n)"), "{text}");
    }
    absent("namespace numbers {int count(int n);}void use(){num$bers::count(1);}");
}

#[test]
fn member_declarations_and_out_of_line_definitions_keep_prototype_occurrences() {
    for source in [
        "struct Counter { int co$unt(int n = 3); }; int Counter::count(int n){return n;}",
        "struct Counter { int count(int n); }; int Counter::co$unt(int n){return n;}",
        "struct Counter { int count(int n = 3); }; void use(){Counter c;c.co$unt();}",
        "struct Counter { static int count(int n); };void use(){Counter::co$unt(1);}",
    ] {
        let text = declaration(source, "count");
        assert!(text.contains("Counter::count(int n"), "{text}");
    }
}

#[test]
fn source_qualifiers_aliases_defaults_and_noexcept_are_not_erased() {
    for (source, name, expected) in [
        (
            "using Count=int;const char *la$bel(const Count & amount=3);",
            "label",
            "const char *label(const Count & amount = 3)",
        ),
        (
            "struct Counter {int co$unt(const int & n=3) const noexcept;};",
            "count",
            "Counter::count(const int & n = 3) const noexcept",
        ),
    ] {
        let text = declaration(source, name);
        assert!(text.contains(expected), "{text}");
    }
}

#[test]
fn overloads_templates_and_explicit_arguments_keep_real_signatures() {
    let text = declaration(
        "int count(int n);double count(double n);void use(){co$unt(1);}",
        "count",
    );
    assert!(text.contains("int count(int n)"), "{text}");
    assert!(text.contains("double count(double n)"), "{text}");
    let text = declaration(
        "namespace numbers {template<class T = int> T id(T n = T()){return n;}}void use(){numbers::i$d<double>();}",
        "id",
    );
    assert!(
        text.contains("double numbers::id<double>(double n = double())"),
        "{text}"
    );
    let text = declaration("template<class T = int> T i$d(T n = T()){return n;}", "id");
    assert!(text.contains("template <class T = int>"), "{text}");
    assert!(text.contains("T id(T n = T())"), "{text}");
}

#[test]
fn standard_callable_overloads_and_defaults_keep_library_types_and_ranges() {
    absent("void f(){std::so$rt((int*)0,(int*)0);}");
    let text = declaration(
        "#include <algorithm>\nvoid use(){int values[3]={3,1,2};std::so$rt(values,values+3);}",
        "sort",
    );
    assert!(text.lines().any(|line| line.contains("Iterator first")
        && line.contains("Iterator last")
        && !line.contains("Compare compare")), "{text}");
    assert!(text.lines().any(|line| line.contains("Iterator first")
        && line.contains("Iterator last")
        && line.contains("Compare compare")), "{text}");
    let text = declaration(
        "#include <algorithm>\nusing namespace std;void sort(int value){}void f(){int a[3]={3,1,2};so$rt(a,a+3);}",
        "sort",
    );
    assert!(text.contains("int value") && text.contains("Iterator first"), "{text}");
    let text = declaration(
        "#include <vector>\nvoid use(){std::vector<double> values;values.res$ize(3);}",
        "resize",
    );
    assert!(text.contains("std::vector<double>::resize"), "{text}");
    assert!(text.contains("double value = double()"), "{text}");
}

#[test]
fn actual_auto_returns_work_at_declarations_and_calls_without_main() {
    for source in [
        "auto number(){return 1 + 0.5;}void use(){nu$mber();}",
        "auto nu$mber();auto number(){return 1 + 0.5;}",
        "auto nu$mber(){return 1 + 0.5;}void broken(){int invalid=;}",
    ] {
        let text = declaration(source, "number");
        assert!(text.contains("double number()"), "{text}");
    }
    let text = declaration("struct Counter { auto co$unt(){return 1+0.5;} };", "count");
    assert!(text.contains("double Counter::count()"), "{text}");
}

#[test]
fn concrete_template_calls_do_not_turn_conflicting_definition_facts_into_a_guess() {
    let text = declaration(
        "template<class T>auto va$lue(T input){return input;}void use(){value(1);value(0.5);}",
        "value",
    );
    assert!(text.contains("auto value(T input)"), "{text}");
    let text = declaration(
        "template<class T>auto value(T input){return input;}void use(){va$lue(1);value(0.5);}",
        "value",
    );
    assert!(text.contains("int value(T input)"), "{text}");
    let text = declaration(
        "template<class T>auto value(T input){return input;}void use(){value(1);va$lue<double>(0.5);}",
        "value",
    );
    assert!(
        text.contains("double value<double>(double input)"),
        "{text}"
    );
    let text = declaration(
        "struct Convert {template<class T>auto value(T input){return input;}};void use(){Convert c;c.value(1);c.va$lue<double>(0.5);}",
        "value",
    );
    assert!(
        text.contains("double Convert::value<double>(double input)"),
        "{text}"
    );
    let text = declaration(
        "auto value(int input){return 1;}auto value(double input){return 0.5;}void use(){va$lue(1);}",
        "value",
    );
    assert!(text.contains("int value(int input)"), "{text}");
    assert!(text.contains("double value(double input)"), "{text}");
}

#[test]
fn actual_auto_receiver_types_drive_members_and_completion() {
    let text = declaration(
        "#include <vector>\ntemplate<class T>std::vector<T> make(T x){return std::vector<T>();}void use(){auto values=make(1+0.5);values.pu$sh_back(2);}",
        "push_back",
    );
    assert!(
        text.contains("std::vector<double>::push_back(double value)"),
        "{text}"
    );
    let text = declaration(
        "#include <vector>\nauto make(){return std::vector<int>();}void use(){make().pu$sh_back(2);}",
        "push_back",
    );
    assert!(
        text.contains("std::vector<int>::push_back(int value)"),
        "{text}"
    );
    let (source, position) = cursor(
        "#include <vector>\nauto make(){return std::vector<int>();}void use(){auto values=make();values.pu$ }",
    );
    let completion = completion(&source, position).unwrap().0;
    let push = completion
        .items
        .iter()
        .find(|item| item.label == "push_back")
        .unwrap();
    assert!(push.detail.as_ref().unwrap().contains("int value"));
}

#[test]
fn unknown_returns_shadowed_names_and_private_methods_remain_honest() {
    absent("int count(int n);void use(){int count;co$unt;}");
    absent("struct Counter {private:int hidden();};void use(){Counter c;c.hi$dden();}");
    absent("struct Counter {private:static int hidden();};void use(){Counter::hi$dden();}");
    absent(
        "class Counter {static int hidden();};int Counter::hidden(){return 1;}void use(){Counter::hi$dden();}",
    );
    absent(
        "#include <vector>\nauto make(){return std::vector<int>();}void use(){auto values=make();{int values;values.pu$sh_back(2);}}",
    );
    let text = declaration("auto nu$mber(){return 1;int unfinished=;}", "number");
    assert!(text.contains("auto number()"), "{text}");
    let text = declaration("void sort(int value){}void f(){so$rt(1);}", "sort");
    assert!(text.contains("int value") && !text.contains("Iterator"), "{text}");
}

#[test]
fn member_template_arguments_and_prior_nested_templates_keep_selected_ranges() {
    let text = declaration(
        "#include <vector>\nvoid use(){std::vector<std::vector<int>> values;values.pu$sh_back(std::vector<int>());}",
        "push_back",
    );
    assert!(text.contains("std::vector<int> value"), "{text}");
    let text = declaration(
        "int count(int n);void use(){int count;::co$unt(1);}",
        "count",
    );
    assert!(text.contains("int count(int n)"), "{text}");
}

#[test]
fn template_arguments_do_not_rewrite_string_literal_defaults() {
    let text = declaration(
        "template<class T>const char *label(const char *text=\"T\"){return text;}void use(){la$bel<double>();}",
        "label",
    );
    assert!(text.contains("\"T\""), "{text}");
    assert!(!text.contains("\"double\""), "{text}");
}

#[test]
fn macro_overload_spans_do_not_borrow_other_method_declarations() {
    let text = declaration(
        "#define METHODS double f(int value){return 0.5;} int f(double value){return 1;}\nstruct Macro { METHODS };void use(){Macro object;object.f$(1);}",
        "f",
    );
    assert!(text.contains("double Macro::f(int value)"), "{text}");
    assert!(text.contains("int Macro::f(double value)"), "{text}");
}
