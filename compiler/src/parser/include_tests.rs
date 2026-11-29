use crate::{lexer, parser};

fn parses(source: &str) -> bool {
    lexer::lex(source).and_then(parser::parse).is_ok()
}

#[test]
fn typedefs_and_prototypes_are_ordinary_c_declarations() {
    assert!(parses(
        "typedef int count;int add(count, count);int main(){count a=2;return add(a,3);}int add(count a,count b){return a+b;}"
    ));
    assert!(!parses(
        "int add(int);double add(int);int main(){return 0;}"
    ));
    assert!(!parses(
        "typedef int value;typedef double value;int main(){return 0;}"
    ));
    assert!(parses(
        "typedef int value;int main(){{typedef double value;value a=1.5;}value b=2;return b;}"
    ));
    assert!(!parses(
        "int main(){count value=1;return value;}typedef int count;"
    ));
}
