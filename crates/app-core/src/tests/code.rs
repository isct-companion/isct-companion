use super::*;

/// Layout, comments and line breaks are the same sheet; what selects or
/// sets anything else is not, including white space between two selectors.
#[test]
fn css_is_the_same_whatever_its_layout_and_differs_in_what_it_does() {
    let same = |one: &str, other: &str| normal(Language::Css, one) == normal(Language::Css, other);
    let sheet = ".a .b{border-radius:17px;color:red}";
    for laid_out in [
        ".a .b {\r\n  border-radius:17px;\r\n  color:red\r\n}\r\n",
        "/* card */ .a  .b{ border-radius:17px ; color:red }",
        "\n.a\t.b{border-radius:17px;/* why */color:red}",
    ] {
        assert!(same(sheet, laid_out), "{laid_out}");
    }
    for different in [
        ".a .b{border-radius:8px;color:red}",
        ".a.b{border-radius:17px;color:red}",
        ".a :hover{color:red}",
        "a/**/b{color:red}",
        ".a .b{border-radius:17px;color:\"red\"}",
    ] {
        assert!(!same(sheet, different), "{different}");
    }
    assert!(!same(".a :hover{color:red}", ".a:hover{color:red}"));
    assert!(!same("a/**/b{color:red}", "ab{color:red}"));
}

/// A script is the same only in its line breaks.
#[test]
fn javascript_is_the_same_only_in_its_line_breaks() {
    let same = |one: &str, other: &str| {
        normal(Language::JavaScript, one) == normal(Language::JavaScript, other)
    };
    assert!(same("a();\nb();\n", "a();\r\nb();\r\n"));
    assert!(same("a();\nb();", "a();\rb();"));
    assert!(!same("a();\nb();", "a(); b();"));
}
