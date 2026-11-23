# Synthetic "design-system" app: theme-fixture's public app.forma, and a Tile
# component whose style rows name design tokens and CSS var()s, used N times.
import sys, os, shutil
uses = int(sys.argv[1]); out = sys.argv[2]
os.makedirs(out, exist_ok=True)
shutil.copy(os.path.join(os.path.dirname(__file__), "../../apps/theme-fixture/app.forma"), out)
s = ["component App\n  state picked = 0\n  view\n    scroll width=\"100%\" height=\"100%\" background-color=\"surface.page\" color=\"text.primary\"\n      column gap=4\n"]
for i in range(uses):
    s.append(f'        Tile(label="t{i}", n={i})\n')
s.append('''
component Tile
  props
    label: string
    n: number
  state on = false
  action toggle
    on = !on
  view
    column padding=12 gap=6 border-radius=12 background-color=(on ? "accent.soft" : "surface.card") border-width=1 border-style="solid" border-color="border.hairline" padding-top="var(--exact-safe-area-inset-top)" min-height="var(--exact-safe-area-inset-top)"
      text label color="text.primary"
      text `${n}` color="text.secondary"
      row gap=8 min-width="var(--exact-safe-area-inset-top)"
        button press=toggle appearance="none" padding=8 border-radius=8 background-color="accent.fill" color="text.label" min-height="var(--exact-safe-area-inset-top)"
          text on ? "On" : "Off"
        view height=20 flex=1 border-radius=4 background-image="linear-gradient(90deg, accent.fill, surface.card)"
''')
open(os.path.join(out, "app.contract"), "w").write("".join(s))
