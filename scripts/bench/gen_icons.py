# Public repro: an icon set as `fn`s of string literals (K icons, in sets of
# 40), and an Icon component whose path `d` calls it, used N times.
# VAR=plain|btn|arm  FULL=1 adds a "-fill" suffix check (endsWith/slice).
import sys, os
uses, k, out = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3]
VAR = os.environ.get("VAR", "plain"); FULL = os.environ.get("FULL") == "1"
os.makedirs(out, exist_ok=True)
SET = 40
sets = [range(a, min(a + SET, k)) for a in range(0, k, SET)]
s = []
for n, r in enumerate(sets):
    arms = " : ".join(f'name == "i{j}" ? "M{j} 0l4 4-4 4M{j} 12h8"' for j in r) + ' : ""'
    s.append(f"fn iconSet{n}(name: string): string = {arms}\n")
chain = " : ".join(f'iconSet{n}(name) != "" ? iconSet{n}(name)' for n in range(len(sets))) + ' : ""'
s.append(f"fn iconPath(name: string): string = {chain}\n\n")
s.append("component App\n  state on = false\n  view\n    column\n")
for i in range(uses):
    nm = f"i{i % k}" + ("-fill" if FULL and i % 3 == 0 else "")
    if VAR == "plain": s.append(f'      Icon(name="{nm}", size=24)\n')
    elif VAR == "btn": s.append(f'      Btn{i % 8}(icon="{nm}")\n')
    elif VAR == "arm": s.append(f'      if on\n        Icon(name="{nm}", size=24)\n')
for b in range(8):
    s.append(f'\ncomponent Btn{b}\n  props\n    icon: string\n  view\n    button appearance="none" padding={b}\n      Icon(name=icon, size=16)\n      text "b{b}"\n')
if FULL:
    s.append('''
component Icon
  props
    name: string
    size: number
  view
    row width=size height=size flex-shrink=0 align-items="center" justify-content="center" aria-hidden=true
      svg width=size height=size viewBox="0 0 24 24" flex-shrink=0
        path d=iconPath(name.endsWith("-fill") ? name.slice(0, name.length - 5) : name) fill=(name.endsWith("-fill") ? "currentColor" : "none") stroke="currentColor" stroke-width=2
''')
else:
    s.append('''
component Icon
  props
    name: string
    size: number
  view
    svg width=size height=size viewBox="0 0 24 24"
      path d=iconPath(name) fill="none" stroke="currentColor" stroke-width=2
''')
open(os.path.join(out, "app.contract"), "w").write("".join(s))
