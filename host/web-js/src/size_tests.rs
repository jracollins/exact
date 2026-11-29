//! What keeps the generated JavaScript small, each with the DOM and behaviour
//! unchanged.

/// A `?:` whose arms are each one expression is one, with no labelled block.
#[test]
fn a_conditional_with_expression_arms_is_a_conditional_expression() {
    let plan = contract::compile(
        "component App\n  state on = false\n  state n = 0\n  view\n    column\n      text (on ? \"a\" : n > 2 ? \"b\" : \"c\")\n",
    )
    .unwrap();
    let js = crate::emit::emit(&plan, false, false).unwrap().js;
    assert!(js.contains(r#"(s_0()?"a":((s_1()>2)?"b":"c"))"#), "{js}");
    assert!(!js.contains("break L"), "{js}");
}
