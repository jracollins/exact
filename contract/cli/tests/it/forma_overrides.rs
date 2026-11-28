use super::*;

#[test]
fn runtime_token_choices_survive_modes_and_launches() {
    let path = app(
        "kept-colours",
        &[
            (
                "app.forma",
                &format!(
                    "{MODES}  accent.fill = red\n  AccentColor = accent.fill\n  unused = blue\n"
                ),
            ),
            (
                "app.contract",
                r#"shape Choice
  name: string
  value: string

component App
  state broken = false
  action rollBack
    clearTokens()
    broken = true
  action pick
    setTokens([Choice(name="page", value="red"), Choice(name="accent.fill", value="green")])
  action refuse
    setTokens([Choice(name="page", value="blue"), Choice(name="unused", value="oops")])
  action clear
    clearTokens()
  view
    column background-color="page" testId="page"
      if broken
        Candidate()
component Candidate
  state count = 0
  task watch when true key=(1 / count)
    after(100000, bump)
  action bump
    count = count + 1
  view
    text `${count}`
"#,
            ),
        ],
    );
    let plan = contract::compile_path(&path).unwrap();
    assert!(plan.theme.iter().any(|r| plan.str(r.name) == "unused"));
    let launch = |snapshot| {
        Runner::boot_stored(
            contract::bake(plan.clone(), boxed(NoData)).unwrap(),
            boxed(NoData),
            Kernel::with_monospace(),
            snapshot,
            Default::default(),
            "/",
        )
        .unwrap()
    };
    let mut r = launch(Vec::new());
    r.act("pick", vec![]).unwrap();
    assert!(r.take_roles_changed());
    let roles = r.roles().overrides();
    let kept = r.store().snapshot();
    r.take_store_writes();
    assert!(matches!(
        r.act("rollBack", vec![]),
        Err(exact_runner::RunnerError::TaskKey { .. })
    ));
    assert!(r.take_store_writes().is_empty());
    assert_eq!(r.store().snapshot(), kept);
    assert_eq!(r.roles().overrides(), roles);
    assert!(!r.take_roles_changed());
    assert_eq!(row(&r, "page", StyleId::BackgroundColor), parsed("red"));
    r.act("refuse", vec![]).unwrap();
    r.set_mode("dark-style", "dim").unwrap();
    assert_eq!(row(&r, "page", StyleId::BackgroundColor), parsed("red"));
    let mut next = launch(r.store().snapshot());
    assert_eq!(row(&next, "page", StyleId::BackgroundColor), parsed("red"));
    next.set_mode("dark-style", "dim").unwrap();
    next.act("clear", vec![]).unwrap();
    assert_eq!(
        row(&next, "page", StyleId::BackgroundColor),
        parsed("light-dark(#fff, #161e27)")
    );
    assert!(next
        .store()
        .snapshot()
        .iter()
        .all(|(key, _)| key != "exact.state.#tokens"));
}
