# Quick-settings drawer

A worked example of a bar that starts hidden: a button in the top bar opens a drawer on the right
edge, which slides in over the windows and closes on Escape, on its own close button or on the same
button.

`lua/` and `rhai/` hold the same example in each language: a `config.toml`, two modules
(`drawer_toggle`, the button, and `quick_settings`, the drawer) and a style sheet. They are not
built into cranky: copy the files of one of them into your config directory
(`$XDG_CONFIG_HOME/cranky`, else `~/.config/cranky`), keeping the `modules/` and `styles/`
folders, and run `cranky config check`. Merge the `[bar.*]` tables into your own `config.toml` if
you have one.

What it shows:

- `[bar.drawer]` with `visible = false`, `exclusive = false`, `layer = "overlay"` and
  `size = "auto"`, and a `slide` animation;
- `keyboard = "exclusive"` with `dismiss = ["escape", "click_outside"]`, so Escape or a click
  outside the drawer hides it;
- `ui.action.bar("toggle", "drawer")` on the button, and `signals.bars` to paint it pressed while the
  drawer is shown.

The entries run `wpctl` and `loginctl`; change them to your own commands.
