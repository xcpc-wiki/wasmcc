use super::tests::highlight;

#[test]
fn highlights_follow_declaration_identity() {
    highlight(
        "int f(int ^@value){^value;{int value=2;value;}return ^value;} int g(int value){return value;}",
    );
    highlight("int f(int value){value;{int ^@value=2;^value;}return value;}");
    highlight("int f(){int ^value=sizeof(^value);return ^val@ue;}");
    highlight("int f(){return @later;int later=1;}");
    highlight("int f(){int first=1,^@second=first;return ^second+first;}");
    highlight(r#"int f(int ^value){const char *text="😀 value";/* value */return ^value@;}"#);
}

#[test]
fn highlights_respect_loop_and_control_flow_scopes() {
    highlight("int f(){int i=9;for(int ^@i=0;^i<2;++^i){int x=^i;{int i=1;i;}}return i;}");
    highlight("int f(){int ^@i=9;for(int i=0;i<2;++i){i;}return ^i;}");
    highlight("int f(int ^@values){for(int values:^values){values;}return ^values;}");
    highlight("int f(){int values[2]={1,2};for(int ^@value:values){^value;}return value;}");
    highlight(
        "int f(int ^@x){if(^x){int x=1;x;}else{^x;}while(^x){int x=2;x;}do{int x=3;x;}while(^x);return ^x;}",
    );
    highlight("int f(int ^@x){switch(^x){case 0:^x;int x=1;case 1:x;}return ^x;}");
}

#[test]
fn highlights_unify_only_unambiguous_function_declarations() {
    highlight(
        "int ^@helper(int first);int ^helper(int second);int caller(){return ^helper(1);}int ^helper(int value){return value;}",
    );
    highlight("int ^helper(int);int ^helper(int);int f(){return ^hel@per(1);}");
    highlight("int ^@value(){return 1;}int f(){^value();int value=1;value;{int value=2;value;}}");
    highlight(
        "int value(){return 1;}int f(){value();int ^@value=1;^value;{int value=2;value;}return ^value;}",
    );
    highlight(
        "int helper(int value);int helper(int ^@value){return ^value;}int f(){return helper(1);}",
    );
    for source in [
        "int choose(int x){return x;}int @choose(int x){return x;}",
        "int choose(long long x){return x;}double choose(double x){int y=;}int f(){return @choose(1);}",
        "int choose(int x){return x;}int choose(int x){int y=;}int f(){return @choose(1);}",
    ] {
        highlight(source);
    }
}

#[test]
fn highlights_keep_unrelated_bindings_and_macro_provenance_separate() {
    highlight("int ^@value(){return 1;}struct A{int value;};int f(){A a;a.value=1;return ^value();}");
    highlight("int f(int ^@object){^object.value;return ^object;}");
    highlight("namespace N{int f(int ^@value){return ^value;}}");
    for source in [
        "int choose(int x){return x;}int f(){return @choose<int>(1);}",
        "int f(int x){/* @x */return x;}",
        "int f(int x){// @x\nreturn x;}",
        r#"int f(int x){const char *text="@x";return x;}"#,
        "#define NAME x\nint f(int x){return @NAME;}",
        "#define ID(x) x\nint f(int x){return ID(@x);}",
        "#define DECL int x=1\nint f(int x){DECL;return @x;}",
        "#if 0\nint absent(){return 0;}\n#endif\nint f(){return @absent();}",
    ] {
        highlight(source);
    }
    highlight("#define ID(x) x\nint f(int ^@x){ID(x);return ^x;}");
    highlight("#define DECL int x=1\nint f(int ^@x){DECL;return x;}");
    highlight("#define VALUE 1\nint f(int ^@x){int y=VALUE;return ^x;}");
    highlight("int f(int ^@x){auto fn=[x](){return x;};return ^x;}");
}

#[test]
fn highlights_keep_reliable_prefixes_and_exclude_discarded_tails() {
    highlight("int f(int ^@value){return ^value;broken");
    highlight("int f(){int ^@value=1;return ^value;");
    highlight("int f(int ^@value){{return ^value;");
    highlight("int f(int ^@value){^value;broken + ;value;}");
    highlight("int f(int ^@value){{int value=;return value;}return ^value;}");
    highlight("int f(int ^@value){switch(1){case 0:^value;broken + ;case 1:value;}return ^value;}");
    highlight("int f(){for(int ^@i=0;^i<2;++^i){^i;int value=;}return i;broken + ;}");
    highlight("int ^@broken(int value){int x=;}int caller(){return ^broken(1);}");
    highlight(
        "int ^broken(int first);int ^@broken(int value){int x=;}int caller(){return ^broken(1);}",
    );
    highlight(
        "int f(int ^@value){return ^value;}int broken(){int x=;}int g(int value){return value;}",
    );
    for source in [
        "int f(int value){return @value +",
        "int f(int value){int value=;return @value;}",
        "int f(int value){broken + ;int @value=1;}",
        "int f(int value){return @value;}int broken(",
        "int f(int value){return @value;}int global=;",
    ] {
        highlight(source);
    }
}
