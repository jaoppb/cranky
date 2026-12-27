# Quick-settings drawer

A worked example of a bar that starts hidden: a button in the top bar opens a drawer on the right
edge, which slides and fades in over the windows and closes on a click outside it, on its own close
button or on the same button. It never takes the keyboard, so you keep typing in the focused window
while it is open.

`lua/` and `rhai/` hold the same example in each language: a `config.toml`, two modules
(`drawer_toggle`, the button, and `quick_settings`, the drawer) and a style sheet. They are not
built into cranky: copy the files of one of them into your config directory
(`$XDG_CONFIG_HOME/cranky`, else `~/.config/cranky`), keeping the `modules/` and `styles/`
folders, and run `cranky config check`. Merge the `[surface.*]` tables into your own `config.toml` if
you have one.

What it shows:

- `[surface.drawer]` with `visible = false`, `exclusive = false`, `layer = "overlay"`,
  `width = "auto"` and `height = "fill"`, and a `slide_fade` animation;
- no `keyboard` key (so `"none"`) with `dismiss = ["click_outside"]`: the drawer leaves the keyboard
  with the focused window and a click outside it hides it; the top bar keeps its clicks while it is
  open, and `dismiss = ["click_outside", "click_other_surface"]` would also hide it on a click there. For a drawer that closes on Escape, set
  `keyboard = "exclusive"` and `dismiss = ["escape", "click_outside"]`; it then takes every key while
  shown;
- `ui.action.surface("toggle", "drawer")` on the button, and `signals.surfaces` to paint it pressed while the
  drawer is shown.

The entries run `wpctl` and `loginctl`; change them to your own commands.
