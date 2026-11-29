//! What keeps the generated JavaScript small, each with the DOM and behaviour
//! unchanged.

/// A `fn` called with literal arguments, as a component's literal prop makes
/// them, is its value in the plan; one called with state is expanded.
#[test]
fn a_fn_of_literal_arguments_is_its_value() {
    let plan = contract::compile(
        r#"fn label(name: string): string = name == "a" ? "Alpha" : name == "b" ? "Beta" : "Other"

component App
  state pick = "b"
  view
    column
      Tag(name="a")
      Tag(name="bx")
      text label(pick)

component Tag
  props
    name: string
  view
    text label(name.endsWith("x") ? name.slice(0, 1) : name)
"#,
    )
    .unwrap();
    for (sites, dev) in [(false, false), (true, true)] {
        let js = crate::emit::emit(&plan, sites, dev).unwrap().js;
        assert_eq!(js.matches(r#""Other""#).count(), 1, "{js}");
        assert!(
            js.contains(r#""Alpha""#) && js.contains(r#""Beta""#),
            "{js}"
        );
    }
}

/// A literal prop's concatenation is one string in the plan, and its
/// comparisons a bool: the image's source is its literal, and the label's text.
#[test]
fn a_literal_props_concatenation_is_one_string() {
    let plan = contract::compile(
        "component App\n  view\n    column\n      Sym(name=\"star\", label=\"a\")\ncomponent Sym\n  props\n    name: string\n    label: string\n  view\n    row\n      image (\"symbol:\" + name) width=16 height=16\n      text `${label}!` + (label == \"a\" ? \"1\" : \"2\")\n",
    )
    .unwrap();
    let js = crate::emit::emit(&plan, false, false).unwrap().js;
    assert!(js.contains(r#""data-symbol-source":"symbol:star""#), "{js}");
    assert!(js.contains(r#""a!1""#) && !js.contains("cc("), "{js}");
}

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

/// A source that folds to no icon or role (an arm never shown, with an empty
/// name) compiles as it did before folding, where the literal would be refused.
#[test]
fn a_folded_source_that_names_nothing_is_not_refused() {
    let plan = contract::compile(
        "component App\n  view\n    column\n      Sym(name=\"\")\n      Sym(name=\"star\")\ncomponent Sym\n  props\n    name: string\n  view\n    if name != \"\"\n      image (\"symbol:\" + name) width=16 height=16\n",
    );
    assert!(plan.is_ok(), "{}", plan.err().unwrap());
}
