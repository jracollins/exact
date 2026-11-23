# Port of contract/cli/tests/growth.rs app(uses), EACH=16, ROOTS=4.
import sys, os
EACH, ROOTS = 16, 4
uses = int(sys.argv[1]); out = sys.argv[2]
s = ["component App\n  state first = 0\n"]
for i in range(uses * ROOTS): s.append(f"  state s{i} = first\n")
s.append("  view\n    column\n")
for i in range(uses): s.append(f'      Card(label="c{i}")\n')
s.append("\ncomponent Card\n  props\n    label: string\n")
for j in range(EACH): s.append(f"  state n{j} = 0\n")
s.append("  state total = 0\n  action add(by)\n    total = total + by\n")
for j in range(EACH): s.append(f"  action bump{j}\n    n{j} = n{j} + 1\n    add(1)\n")
s.append("  view\n    column\n      text label\n")
for j in range(EACH): s.append(f'      button press=bump{j} appearance="none"\n        text `${{n{j}}}`\n')
os.makedirs(out, exist_ok=True); open(os.path.join(out, "app.contract"), "w").write("".join(s))
