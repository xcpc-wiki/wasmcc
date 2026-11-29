use super::*;

fn bare(source: &str) -> Program {
    Parser::bare(super::super::token::scan(source).unwrap())
        .unwrap()
        .program(false)
        .unwrap()
}

fn body(function: &Function) -> &[Stmt] {
    let StmtKind::Block(body) = &function.body.kind else {
        panic!("expected function body")
    };
    body
}

#[test]
fn explicit_root_types_and_user_namespace_types_are_distinct() {
    let program = bare("class T {}; namespace N { class T {}; T local; ::T root; }");
    assert_eq!(program.globals[0].ty.name, "N::T");
    assert_eq!(program.globals[1].ty.name, "T");
    assert_eq!(program.globals[1].names, ["N::root"]);
}

#[test]
fn block_imports_and_aliases_do_not_escape() {
    let program = bare(
        "namespace N { class T {}; } int f() { { using namespace N; T value; using Alias = int; Alias other; } T(1); Alias(2); return 0; }",
    );
    let outer = body(&program.functions[0]);
    let StmtKind::Block(inner) = &outer[0].kind else {
        panic!("expected nested block")
    };
    assert!(matches!(&inner[0].kind, StmtKind::Using(Using::Namespace(name)) if name == "N"));
    assert!(matches!(&inner[1].kind, StmtKind::Declare(ds) if ds[0].ty.name == "N::T"));
    for (statement, expected) in outer[1..3].iter().zip(["T", "Alias"]) {
        let StmtKind::Expr(Expr {
            kind: ExprKind::Call(callee, _),
            ..
        }) = &statement.kind
        else {
            panic!("expected expression call")
        };
        assert!(matches!(&callee.kind, ExprKind::Var(name) if name == expected));
    }
}

#[test]
fn local_variables_and_parameters_hide_imported_types() {
    let program = bare(
        "namespace N { class T {}; } using namespace N; int f(int T) { return sizeof(T); } int g() { int T = 3; return sizeof(T); }",
    );
    for function in &program.functions {
        assert!(matches!(
            &body(function).last().unwrap().kind,
            StmtKind::Return(Some(Expr {
                kind: ExprKind::SizeOf(_),
                ..
            }))
        ));
    }
}

#[test]
fn ambiguous_imported_types_are_rejected() {
    let source = "namespace A { class T {}; } namespace B { class T {}; } using namespace A; using namespace B; int f() { T value; return 0; }";
    assert!(
        Parser::bare(super::super::token::scan(source).unwrap())
            .unwrap()
            .program(false)
            .is_err()
    );
    let source = "namespace A { class T {}; } namespace B { class T {}; } using A::T; using B::T;";
    assert!(
        Parser::bare(super::super::token::scan(source).unwrap())
            .unwrap()
            .program(false)
            .is_err()
    );
}

#[test]
fn class_aliases_remain_qualified_and_keep_source_locations() {
    let source = "struct C { using Value = int; Value field; };\nC::Value value;\nint f() { Value(1); return 0; }";
    let program = bare(source);
    assert_eq!(program.globals[0].ty.name, "int");
    assert_eq!(program.globals[0].span.line, 2);
    let StmtKind::Expr(Expr {
        kind: ExprKind::Call(callee, _),
        ..
    }) = &body(&program.functions[0])[0].kind
    else {
        panic!("expected expression call")
    };
    assert!(matches!(&callee.kind, ExprKind::Var(name) if name == "Value"));
}

#[test]
fn namespace_imports_work_transitively_without_leaking() {
    let program = bare(
        "namespace A { class T {}; } namespace B { using namespace A; } int f() { using namespace B; T value; return 0; } int g() { T(1); return 0; }",
    );
    assert!(
        matches!(&body(&program.functions[0])[1].kind, StmtKind::Declare(ds) if ds[0].ty.name == "A::T")
    );
    let StmtKind::Expr(Expr {
        kind: ExprKind::Call(callee, _),
        ..
    }) = &body(&program.functions[1])[0].kind
    else {
        panic!("expected expression call")
    };
    assert!(matches!(&callee.kind, ExprKind::Var(name) if name == "T"));
}

#[test]
fn friend_definitions_belong_to_the_enclosing_namespace() {
    let program = bare("namespace N { class C { friend int probe(C value) { return 1; } }; }");
    assert_eq!(program.functions[0].name, "N::probe");
    assert_eq!(program.functions[0].params[0].ty.name, "N::C");
}

#[test]
fn template_defaults_keep_their_real_namespace() {
    let program = bare(
        "namespace N { template<class T> class Box {}; template<class T = Box<int>> class Holder {}; }",
    );
    assert_eq!(
        program.classes[1].defaults[0].as_deref(),
        Some("N::Box<int>")
    );
}

#[test]
fn cyclic_namespace_imports_terminate_without_inventing_types() {
    let program = bare(
        "namespace A {} namespace B { using namespace A; } namespace A { using namespace B; } int f() { using namespace A; Missing(1); return 0; }",
    );
    let StmtKind::Expr(Expr {
        kind: ExprKind::Call(callee, _),
        ..
    }) = &body(&program.functions[0])[1].kind
    else {
        panic!("expected call")
    };
    assert!(matches!(&callee.kind, ExprKind::Var(name) if name == "Missing"));
}

#[test]
fn named_imports_must_resolve_even_with_explicit_root() {
    for source in ["using ::missing;", "using namespace ::missing;"] {
        assert!(
            Parser::bare(super::super::token::scan(source).unwrap())
                .unwrap()
                .program(false)
                .is_err()
        );
    }
}

#[test]
fn empty_namespaces_hide_outer_qualified_roots() {
    let program = bare(
        "namespace Lib { class T {}; } namespace App::Lib {} namespace App { ::Lib::T value; }",
    );
    assert_eq!(program.globals[0].ty.name, "Lib::T");
    for source in [
        "namespace Lib { class T {}; } namespace App { namespace Lib {} Lib::T value; }",
        "namespace Lib { class T {}; } namespace App { namespace Lib {} using Lib::T; }",
    ] {
        assert!(
            Parser::bare(super::super::token::scan(source).unwrap())
                .unwrap()
                .program(false)
                .is_err()
        );
    }
}

#[test]
fn nested_class_names_are_not_previous_template_parameters() {
    let program = bare(
        "namespace Lib { template<class Value> class Holder { Value value; }; } template<class T> struct Box { struct Value { T value; }; Value cell; };",
    );
    let nested = program
        .classes
        .iter()
        .find(|class| class.name == "Box<T>::Value")
        .unwrap();
    assert_eq!(nested.generics, ["T"]);
    assert_eq!(nested.fields[0].ty.name, "T");
    let outer = program
        .classes
        .iter()
        .find(|class| class.name == "Box")
        .unwrap();
    assert_eq!(outer.fields[0].ty.name, "Box<T>::Value");
}
