use super::*;

fn marked(source: &str) -> (String, Span) {
    let offset = source.find('@').unwrap();
    let prefix = &source[..offset];
    let span = Span {
        line: prefix.bytes().filter(|&byte| byte == b'\n').count() + 1,
        column: prefix.rsplit('\n').next().unwrap().chars().count() + 1,
    };
    let source = source.replacen('@', "", 1);
    let unit = crate::source::preprocess(&source, crate::Language::Cpp, true).unwrap();
    let span = unit.origins.from_main(span).unwrap();
    (source, span)
}

fn inferred(source: &str, expected: Option<&str>) {
    let (source, span) = marked(source);
    let queries = TypeQueries::new(&source).unwrap();
    assert_eq!(queries.variable_type(span), expected, "{source}");
}

#[test]
fn numeric_promotions_are_available_as_variable_facts_without_main() {
    for (expression, expected) in [
        ("1u", "unsigned int"),
        ("1 + 0.5", "double"),
        ("true ? 1 : 0.5", "double"),
    ] {
        inferred(
            &format!("void sample(){{auto @value={expression};}}"),
            Some(expected),
        );
    }
}

#[test]
fn pointers_references_and_auto_declarators_use_actual_types() {
    inferred("void f(){int n=1;auto @pointer=&n;}", Some("int*"));
    inferred("int n;auto *@pointer=&n;", Some("int*"));
    inferred("void f(){int n=1;auto &@alias=n;}", Some("int&"));
    inferred(
        "void f(){int n=1;int *p=&n;auto *&@alias=p;}",
        Some("int*&"),
    );
    inferred(
        "void f(){int n=1;int &alias=n;auto @copy=alias;}",
        Some("int"),
    );
    inferred("void f(){auto *@invalid=1;}", None);
}

#[test]
fn iterator_calls_and_reference_elements_have_distinct_types() {
    inferred(
        "#include <vector>\nvoid f(){std::vector<double> values;auto @iterator=values.begin();}",
        Some("double*"),
    );
    inferred(
        "#include <vector>\nvoid f(){std::vector<int> values(1);auto &@element=values[0];}",
        Some("int&"),
    );
}

#[test]
fn inferred_and_explicit_function_returns_drive_variables() {
    inferred(
        "template<class T>auto identity(T value){return value;}void f(){auto @value=identity(0.5);}",
        Some("double"),
    );
    inferred(
        "auto number(){return 1;}auto number(int value){return 0.5;}void f(){auto @value=number(1);}",
        Some("double"),
    );
    inferred(
        "auto number();auto number(){return 0.5;}void f(){auto @value=number();}",
        Some("double"),
    );
    inferred(
        "double number();double number();void f(){auto @value=number();}",
        Some("double"),
    );
    inferred(
        "auto number(){return 1;}auto number(int n=0){return 0.5;}void f(){auto @value=number();}",
        None,
    );
    inferred(
        "struct Picker{auto pick(int n=0){return 1;}auto pick(double n=0){return 0.5;}};void f(){Picker p;auto @value=p.pick();}",
        None,
    );
    inferred(
        "void sample(auto @value){}void f(){sample(0.5);}",
        Some("double"),
    );
}

#[test]
fn range_variables_and_template_contexts_reuse_real_lowering() {
    inferred(
        "#include <vector>\nvoid f(){std::vector<double> values;for(auto &@value:values){auto copy=value;}}",
        Some("double&"),
    );
    inferred(
        "template<class T>void sample(T arg){auto @value=arg+0.5;}void f(){sample(1);}",
        Some("double"),
    );
    inferred(
        "template<class T>void sample(T arg){auto @value=arg;}void f(){sample(1);sample(0.5);}",
        None,
    );
    inferred(
        "template<class T>void sample(T arg){auto @value=arg;}",
        None,
    );
    inferred(
        "template<class T>struct Box{T get(){return T();}};void f(){Box<double> box;auto @value=box.get();}",
        Some("double"),
    );
}

#[test]
fn errors_hide_unestablished_variable_types_but_keep_valid_prefixes() {
    inferred("void f(){auto @value=1;auto unfinished=", Some("int"));
    inferred("void f(){auto @value=missing();}", None);
    inferred(
        "auto recursive(){return recursive();}void f(){auto @value=recursive();}",
        None,
    );
    inferred(
        "auto mixed(int n){if(n)return 1;return 0.5;}void f(){auto @value=mixed(1);}",
        None,
    );
    inferred(
        "auto unfinished();void f(){auto @value=unfinished();}",
        None,
    );
}

#[test]
fn function_facts_do_not_infer_from_truncated_recovered_bodies() {
    for marked_source in [
        "auto @value(){return 1;auto incomplete=",
        "auto @value(){return 1;{int invalid=;}}",
        "auto @value(){return 1;switch(1){case 1: invalid ???;}}",
    ] {
        let (source, span) = marked(marked_source);
        let queries = TypeQueries::new(&source).unwrap();
        assert_eq!(queries.function_return(span), None, "{source}");
    }
}

#[test]
fn nested_calls_keep_distinct_member_name_results() {
    let source = "#include <vector>\nstd::vector<int> values(){return std::vector<int>();}void f(){auto n=values().size();}";
    let unit = crate::source::preprocess(source, crate::Language::Cpp, true).unwrap();
    let main_source = source.split_once('\n').unwrap().1;
    let queries = TypeQueries::new(source).unwrap();
    let base = Span {
        line: 2,
        column: main_source.rfind("values()").unwrap() + 1,
    };
    let member = Span {
        line: 2,
        column: main_source.find("size()").unwrap() + 1,
    };
    let base = unit.origins.from_main(base).unwrap();
    let member = unit.origins.from_main(member).unwrap();
    assert_eq!(queries.call_name_result(base), Some("std::vector<int>"));
    assert_eq!(queries.call_name_result(member), Some("int"));
}
