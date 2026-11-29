use super::*;

pub(super) fn completion(marked: &str, expected: &[(&str, u8, &str)]) {
    let mut source = String::new();
    let mut position = Span { line: 1, column: 1 };
    let mut cursor = None;
    for character in marked.chars() {
        if character == '@' {
            assert!(cursor.replace(position).is_none());
            continue;
        }
        source.push(character);
        if character == '\n' {
            position.line += 1;
            position.column = 1;
        } else {
            position.column += 1;
        }
    }
    let actual = crate::symbols::complete(&source, crate::Language::Cpp, cursor.unwrap())
        .map(|result| result.items)
        .unwrap_or_default();
    let spelling = |text: &str| {
        token::scan(text)
            .unwrap()
            .into_iter()
            .map(|token| (token.kind, token.text))
            .collect::<Vec<_>>()
    };
    let mut actual: Vec<_> = actual
        .iter()
        .map(|item| {
            (
                item.label.as_str(),
                item.kind,
                item.detail.as_deref().map(&spelling),
            )
        })
        .collect();
    let mut expected: Vec<_> = expected
        .iter()
        .map(|&(label, kind, detail)| (label, kind, Some(spelling(detail))))
        .collect();
    expected.sort_unstable();
    actual.sort_unstable();
    assert_eq!(actual, expected, "{source}");
}

#[test]
fn completion_collects_nearest_bindings_and_original_declarations() {
    completion(
        "int f(const int &outer){int value=1;{const long value=2;auto inferred=1;@;}}",
        &[
            ("f", 3, "int f(const int &outer)"),
            ("outer", 6, "const int &outer"),
            ("value", 6, "const long value"),
            ("inferred", 6, "int inferred"),
        ],
    );
    completion(
        "using Count=unsigned long;int f(){Count count=1;const Count &alias=count;@;}",
        &[
            ("f", 3, "int f()"),
            ("count", 6, "Count count"),
            ("alias", 6, "const Count &alias"),
        ],
    );
    completion(
        "int f(){int *first=nullptr, second=@;int later=2;}",
        &[
            ("f", 3, "int f()"),
            ("first", 6, "int *first"),
            ("second", 6, "int second"),
        ],
    );
}

#[test]
fn completion_observes_loop_scopes_and_declaration_order() {
    completion(
        "int f(int outer){for(int i=0;i<2;++i){int local=1;@;int later=2;}}",
        &[
            ("f", 3, "int f(int outer)"),
            ("outer", 6, "int outer"),
            ("i", 6, "int i"),
            ("local", 6, "int local"),
        ],
    );
    completion(
        "int f(int outer){for(int i=0;i<2;++i){}@;int later=2;}",
        &[("f", 3, "int f(int outer)"), ("outer", 6, "int outer")],
    );
    completion(
        "int f(int values){for(int value:@){} }",
        &[("f", 3, "int f(int values)"), ("values", 6, "int values")],
    );
    completion(
        "int f(int values){for(int value:values){@;}}",
        &[
            ("f", 3, "int f(int values)"),
            ("values", 6, "int values"),
            ("value", 6, "int value"),
        ],
    );
    completion(
        "int f(int value){if(value){int sibling=1;}else{@;}}",
        &[("f", 3, "int f(int value)"), ("value", 6, "int value")],
    );
}

#[test]
fn completion_retains_full_function_catalog_when_repairing_expression_holes() {
    completion(
        "int future(int other);int f(int local){return @\n}int future(int value){return value;}",
        &[
            ("f", 3, "int f(int local)"),
            ("local", 6, "int local"),
            ("future", 3, "int future(int value)"),
        ],
    );
    completion(
        "int f(int local){unknown(@\n}int future(int value){return value;}",
        &[
            ("f", 3, "int f(int local)"),
            ("local", 6, "int local"),
            ("future", 3, "int future(int value)"),
        ],
    );
    completion(
        "int f(){return @\n}int choose(int value);double choose(double value);",
        &[("f", 3, "int f()")],
    );
    completion(
        "int choose(int value){return value;}int f(){return @\n}double choose(double value){broken + ;}",
        &[("f", 3, "int f()")],
    );
    completion(
        "int f(){return @\n}int choose(int value){return value;}int choose(int value){broken + ;}",
        &[("f", 3, "int f()")],
    );
}

#[test]
fn completion_supports_conditions_calls_and_incomplete_loop_headers() {
    for source in [
        "int f(int value){if(@)return 1;return 0;}",
        "int f(int value){if(@",
        "int f(int value){unknown(@",
        "int f(int value){while(@",
    ] {
        completion(
            source,
            &[("f", 3, "int f(int value)"), ("value", 6, "int value")],
        );
    }
    completion(
        "int f(int value){for(int i=0;@",
        &[
            ("f", 3, "int f(int value)"),
            ("value", 6, "int value"),
            ("i", 6, "int i"),
        ],
    );
    completion(
        "using Count=int;int f(){Count count=1;unknown(@",
        &[("f", 3, "int f()"), ("count", 6, "Count count")],
    );
}

#[test]
fn completion_preserves_visible_globals_and_namespace_bindings() {
    completion(
        "int global=1;int visible(){return 1;}int f(int local){@;}",
        &[
            ("f", 3, "int f(int local)"),
            ("global", 6, "int global"),
            ("local", 6, "int local"),
            ("visible", 3, "int visible()"),
        ],
    );
    completion(
        "int value(){return 1;}namespace N{int value(){return 2;}}int f(){@;}",
        &[("f", 3, "int f()"), ("value", 3, "int value()")],
    );
    completion(
        "int visible(){return 1;}namespace N{int f(int local){@;}}",
        &[
            ("f", 3, "int f(int local)"),
            ("local", 6, "int local"),
            ("visible", 3, "int visible()"),
        ],
    );
}

#[test]
fn completion_requires_supported_expression_site_and_reliable_macro_provenance() {
    for source in [
        "int f(int value){int na@me=1;}",
        "int f(int before,int values[bef@ore]){return 0;}",
        "int f(int before,int value=bef@ore){return 0;}",
        "int va@lue(int other){return other;}",
        "struct Type{};int f(int value){auto x=Ty@pe{};}",
        "int f(int value){/* @ */return value;}",
        "int f(int value){// @\nreturn value;}",
        r#"int f(int value){const char *text="@";return value;}"#,
        "struct A{int value;};int f(int value){A a;a.@;}",
        "struct A{int value;};int f(int value){A *a;a->@;}",
        "namespace N{int value;}int f(int local){N@::value;}",
        "int choose(int value);int f(int value){@choose<int>(value);}",
        "template<class T>T f(T value){return @;}",
        "int f(int value){auto fn=[value](){return @;};}",
        "#define NAME value\nint f(int value){return NA@ME;}",
        "#define ID(x) x\nint f(int value){return ID(@value);}",
        "#if 0\nint f(int value){@;}\n#endif\n",
    ] {
        completion(source, &[]);
    }
    completion(
        "#define DECL int value=1\nint f(int value){DECL;@;}",
        &[("f", 3, "int f(int value)")],
    );
    completion(
        "#define VALUE 1\nint f(int value){int other=VALUE;@;}",
        &[
            ("f", 3, "int f(int value)"),
            ("value", 6, "int value"),
            ("other", 6, "int other"),
        ],
    );
}

#[test]
fn completion_excludes_recovery_discarded_tails_without_losing_reliable_prefixes() {
    completion(
        "int f(int value){@;broken + ;int later=1;}",
        &[("f", 3, "int f(int value)"), ("value", 6, "int value")],
    );
    completion(
        "int f(int value){{int value=;}@;}",
        &[("f", 3, "int f(int value)"), ("value", 6, "int value")],
    );
    for source in [
        "int f(int value){broken + ;@;}",
        "int f(int value){int value=;@;}",
        "int f(int value){switch(1){case 0:broken + ;case 1:@;}}",
        "int f(int value){@;}int broken(",
        "int f(int value){@;}int global=;",
    ] {
        completion(source, &[]);
    }
}

#[test]
fn completion_blocks_type_aliases_and_ambiguous_same_scope_names() {
    completion(
        "int f(int value,int other){int value=2;@;}",
        &[
            ("f", 3, "int f(int value,int other)"),
            ("other", 6, "int other"),
        ],
    );
    completion(
        "int f(int value){{using value=int;@;}}",
        &[("f", 3, "int f(int value)")],
    );
    completion(
        "int value(){return 1;}int f(){using value=int;@;}",
        &[("f", 3, "int f()")],
    );
    completion(
        "int f(int value){{using value=int;}@;}",
        &[("f", 3, "int f(int value)"), ("value", 6, "int value")],
    );
}
