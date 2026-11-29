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
