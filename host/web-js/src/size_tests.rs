//! What keeps the generated JavaScript small: shared mounts declared once,
//! literal props folded, conditional expressions and short attribute names,
//! each with the DOM and behaviour unchanged.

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

/// A mount shared in two `for` rows, reading nothing either row binds, is
/// declared once at the root; one reading its row's item stays in the row.
#[test]
fn a_mount_shared_in_several_scopes_is_declared_once_at_the_root() {
    let plan = contract::compile(
        "component App\n  state items = [\"a\", \"b\"]\n  view\n    column\n      for it in items key = it\n        row\n          Sym(name=\"star\")\n          Sym(name=\"layers\")\n          Label(t=it)\n          Label(t=it)\n      for it in items key = it\n        column\n          Sym(name=\"star\")\n          Sym(name=\"clock\")\ncomponent Label\n  props\n    t: string\n  view\n    row padding=4\n      text t\n      text \"!\"\ncomponent Sym\n  props\n    name: string\n  view\n    image (\"symbol:icon.\" + name) width=16 height=16\n",
    )
    .unwrap();
    for (sites, dev) in [(false, false), (true, true)] {
        let js = crate::emit::emit(&plan, sites, dev).unwrap().js;
        let image = js.matches("\"img\"").count();
        assert_eq!(image, 1, "{js}");
        let root = js.find("mount($R=>").unwrap();
        assert!(js[root..].starts_with("mount($R=>{{const $V0=("), "{js}");
        // Its item getter is the row's, so the label is shared within the row.
        assert!(js.contains("const $v") && js.contains("i0()"), "{js}");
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

/// `data-exact-f` and `data-exact-text` take their short names in `h`'s
/// attributes (tree.js `SHORT`), where they stood.
#[test]
fn the_commonest_attributes_take_short_names() {
    let plan = contract::compile(
        "component App\n  view\n    column\n      text \"a\" position=\"relative\"\n",
    )
    .unwrap();
    let js = crate::emit::emit(&plan, false, false).unwrap().js;
    assert!(js.contains(r#"{F:"#) && js.contains(r#"T:""}"#), "{js}");
    assert!(
        !js.contains("\"data-exact-f\"") && !js.contains("\"data-exact-text\""),
        "{js}"
    );
}
