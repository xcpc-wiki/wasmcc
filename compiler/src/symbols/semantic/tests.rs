use super::*;

// Mark every expected identifier: § variable, ¶ parameter, ƒ function.
// Comparing the entire stream checks spelling, ordering, scope and exclusions.
fn check(marked: &str, language: Language) {
    let mut source = String::new();
    let (mut line, mut column) = (1, 1);
    let mut expected = Vec::new();
    let mut characters = marked.chars().peekable();
    while let Some(character) = characters.next() {
        let kind = match character {
            '§' => Some(VARIABLE),
            '¶' => Some(PARAMETER),
            'ƒ' => Some(FUNCTION),
            _ => None,
        };
        if let Some(kind) = kind {
            let length = characters
                .clone()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .count();
            assert!(length > 0);
            expected.push((line, column, length, kind));
        } else {
            source.push(character);
            if character == '\n' {
                line += 1;
                column = 1;
            } else {
                column += 1;
            }
        }
    }
    let actual: Vec<_> = semantic_tokens(&source, language)
        .into_iter()
        .map(|token| {
            (
                token.range.span.line,
                token.range.span.column,
                token.range.length,
                token.kind,
            )
        })
        .collect();
    assert_eq!(actual, expected, "{source}");
}

#[test]
fn vector_constructor_argument_is_a_variable_not_a_parameter_declaration() {
    check(
        "#include <vector>\nusing namespace std;\nint ƒmain(){int §n=3;vector<int> §a(§n);return §n;}",
        Language::Cpp,
    );
    check(
        "#include <vector>\nint ƒf(int ¶n){std::vector<int> §a(¶n);return ¶n;}",
        Language::Cpp,
    );
}

#[test]
fn shadowed_bindings_keep_their_kind_and_leave_scope() {
    for language in [Language::C, Language::Cpp] {
        check(
            "int ƒg(int ¶x){return ¶x;}int ƒf(int ¶n){{int §n=2;§n++;}for(int §i=0;§i<¶n;++§i){¶n+=§i;}return ƒg(¶n);}",
            language,
        );
        check("int ƒf(){for(int §i=0;§i<2;++§i){}return i;}", language);
        check("int ƒf(){return later;int §later=1;}", language);
        check("int ƒg(){return 1;}int ƒf(){int §g=2;return §g;}", language);
    }
}

#[test]
fn recovery_preserves_only_reliable_prefixes_and_siblings() {
    for language in [Language::C, Language::Cpp] {
        check("int ƒf(int ¶n){int §x=¶n;return §x;broken", language);
        check("int ƒf(int ¶n){int n=;return n;}", language);
    }
    check(
        "int ƒbefore(int ¶n){return ¶n;}int ƒbroken(){int x=;}int ƒafter(int ¶n){return ¶n;}",
        Language::Cpp,
    );
}

#[test]
fn comments_strings_unicode_and_macro_generated_positions_are_excluded() {
    for language in [Language::C, Language::Cpp] {
        check(
            "int ƒf(int ¶n){/* 😀 n f */const char *§s=\"😀 n f\";return ¶n;}",
            language,
        );
    }
    check(
        "#define NAME n\nint ƒf(int ¶n){return NAME;}",
        Language::Cpp,
    );
    check(
        "#define ID(x) x\nint ƒf(int ¶n){return ID(n);}",
        Language::Cpp,
    );
    check(
        "#define DECL int n=1\nint ƒf(int ¶n){DECL;return n;}",
        Language::Cpp,
    );
}

#[test]
fn cpp_globals_and_header_references_stay_in_physical_coordinates() {
    check(
        "#include <iostream>\n#line 500 \"logical.cpp\"\nint §n=2;int ƒf(){std::§cout;return §n;}",
        Language::Cpp,
    );
}
