# Benchmark generators

Public inputs used for the measurements in the issue "Development speed and web output size".

- `gen_growth.py N OUT` — the generator from `contract/cli/tests/growth.rs`, N component uses.
- `gen_themed.py N OUT` — theme-fixture's `app.forma` and a `Tile` whose style rows name tokens and
  `var(--exact-safe-area-inset-top)`, used N times.
- `VAR=btn FULL=1 gen_icons.py USES ICONS OUT` — an `Icon` component whose path calls a lookup `fn`
  over ICONS icons, used USES times through 8 button components (the issue used `64 160`).

Each writes an app directory; build it with `bun scripts/exact.mjs contract build OUT/app.contract`
or `web-build --render none`.
