use super::tests::{check, declaration};

#[test]
fn broken_siblings_preserve_definitions_and_hover() {
    declaration(
        "int ^before(int value){return value;} int broken(){int x=;} int after(){return be@fore(1);}",
        "int before(int value)",
    );
    declaration(
        "int broken(){int x=;} int ^after(int value){return value;} int caller(){return af@ter(1);}",
        "int after(int value)",
    );
    declaration(
        "int ^broken(const int &value){int x=;} int caller(){return bro@ken(1);}",
        "int broken(const int &value)",
    );
}

#[test]
fn incomplete_blocks_keep_only_completed_prefixes() {
    declaration(
        "int main(){const int *^value=nullptr;@value;return 0;",
        "const int *value",
    );
    check("int f(int value){return @value +");
    check("int f(int value){int @value=;}");
    check("int f(int value){broken + ; int @tail=1;return tail;}");
}

#[test]
fn malformed_shadow_tails_never_fall_back_to_outer_bindings() {
    check("int value(){return 1;} int f(){{int value=;return @value();}}");
    check("int f(int value){{int value=;{return @value;}}}");
    check("int f(int value){{int value=;return @value;");
    declaration(
        "int f(int ^value){{int value= }return @value;}",
        "int value",
    );
    declaration(
        r#"int f(int ^value){{int value=;const char *s="}";{int value=2;}}return @value;}"#,
        "int value",
    );
    declaration(
        "int f(int ^value){if(1){int value=;return value;}else{return @value;}}",
        "int value",
    );
}

#[test]
fn recovered_switches_keep_prefix_and_resume_at_their_brace() {
    declaration(
        "int f(int ^value){switch(1){case 0:return @value;broken + ;case 1:int value=2;}}",
        "int value",
    );
    declaration(
        "int f(int ^value){switch(1){case 0:return @value;",
        "int value",
    );
    declaration(
        "int f(int ^value){switch(1){case 0:int value=;}return @value;}",
        "int value",
    );
    check("int f(int value){switch(1){case 0:int value=;case 1:return @value;}}");
    check("int f(int value){switch(1){case 0:return 0;case @value + :return 1;}}");
}

#[test]
fn appended_errors_preserve_loop_scopes_and_declaration_order() {
    declaration(
        "int f(){for(int ^i=0;@i<2;++i){int value=;}broken + ;}",
        "int i",
    );
    declaration(
        "int f(){int ^i=9;for(int i=0;i<2;++i){}return @i;broken + ;}",
        "int i",
    );
    declaration(
        "int f(){int values[2]={1,2};for(int ^value:values){return @value;}broken + ;}",
        "int value",
    );
    declaration(
        "int ^value(){return 1;} int f(){int x=@value();int value=2;broken + ;}",
        "int value()",
    );
    check("int f(){for(int i=0;i<2;++i){}return @i;broken + ;}");
}

#[test]
fn malformed_bodies_do_not_hide_ambiguous_overloads_or_duplicate_definitions() {
    check(
        "double choose(double x){int y=;} int choose(long long x){return x;} int f(){return cho@ose(1);}",
    );
    check("int choose(int x){return x;} int choose(int x){int y=;} int f(){return cho@ose(1);}");
    check(
        "int f(){return cho@ose(1);} int choose(long long x){return x;} double choose(double x){broken",
    );
    declaration(
        "int choose(int x);int ^choose(int x){int y=;}int f(){return cho@ose(1);}",
        "int choose(int x)",
    );
}

#[test]
fn symbols_resolve_inside_deeply_nested_expressions_and_blocks() {
    for body in [
        format!("return {}@value{};", "(".repeat(140), ")".repeat(140)),
        format!("{}return @value;{}", "{".repeat(140), "}".repeat(140)),
    ] {
        declaration(&format!("int deep(int ^value){{{body}}}"), "int value");
    }
}

#[test]
fn failed_blocks_do_not_change_later_alias_or_callable_resolution() {
    declaration(
        "using Count=int;int broken(){using Count=double;int bad=;}int after(Count value){auto ^copy=value;return @copy;}",
        "int copy",
    );
    check(
        "namespace N {int local(int);}int ^local(int n){return n;}int broken(){using namespace N;using local=int;int bad=;}int after(){return @local(1);}",
    );
}
