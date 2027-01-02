# Surfaces and bars

A surface is a window Cranky owns, declared as a named `[surface.<name>]` table of `config.toml`. It can sit at any edge, corner or the middle of any monitor, several can share a monitor, and one that starts hidden is what other tools call a drawer or a panel. A bar is one surface among them, told apart only by its values: there is no separate kind. This guide is the reference for every key and command, then recipes, then the notes for moving an old config over.

- [Reference](#reference)
- [Recipes](#recipes)
- [Moving from `[bar.<name>]`](#moving-from-barname)
- [Migrating from `[root]`](#migrating-from-root)
- [Known limits](#known-limits)

## Reference

### The surface table

```toml
[surface.main]
module = "bar"                # the root module's script
anchor = "top"                # "top_left", "top", "top_right", "left", "center", "right",
                              # "bottom_left", "bottom" or "bottom_right"
width = "fill"                # pixels (1 or more), "fill", a share such as "60%" or "auto"
height = 30                   # the same
# edge = "left"               # only at a corner: the edge the surface belongs to
margin = { top = 0, right = 0, bottom = 0, left = 0 }
layer = "top"                 # "background", "bottom", "top" or "overlay"
order = 0                     # inside a layer, lower reserves its space first
exclusive = false             # reserve the surface's space, so windows do not cover it
paint = "composite"           # "composite" (one buffer) or "subsurface" (one surface a module)
input = "surface"             # where it takes the pointer: "surface", "drawn" or "none"
visible = true                # shown at start; false makes a surface you open by name
keyboard = "none"             # "none", "on_demand" or "exclusive"
dismiss = []                  # "escape", "click_outside", "click_other_surface"
monitors = ["DP-*", "!DP-3"]  # output-name globs; unset means every monitor
```

Every key is optional and the values above are the defaults; with `anchor = "left"` or `"right"` the default size is `width = 30` and `height = "fill"`. A top bar therefore needs only `exclusive = true`. The table is closed: an unknown key is an error, which is why the root module's own settings live in `options`. `cranky config check` reports every rule a surface breaks (a size below 1, a percentage outside 1 to 100, `"auto"` on both axes, `exclusive = true` at the centre, `monitors = []`, `"escape"` in `dismiss` without a keyboard mode, a bad name) before you restart.

A name is 1 to 32 characters of `A-Z`, `a-z`, `0-9`, `_` and `-`. A config with no `[surface.*]` and no `[bar.*]` gets one bar called `main`, which reserves its space. The same name in both tables is an error.

| Key | Meaning |
| --- | --- |
| `module` | The script that is the surface's root, `bar` by default (the built-in one, which lays out `left`, `center` and `right`). Any module you place in `modules/` can be a root. |
| `anchor` | Where on its output the surface sits: the middle of an edge, a corner, or `center`, which touches no edge. |
| `width`, `height` | The size. A number is pixels, `"fill"` takes the whole axis (it anchors both of its ends), `"60%"` is that share of the output (less the margins on that axis) and `"auto"` follows the content, on one axis only (30 pixels until the first measure). |
| `edge` | At a corner, which of its two edges the surface belongs to, when its shape does not say it: see [Edges](#edges). |
| `margin` | Space around the surface, `top`, `right`, `bottom` and `left`, in pixels. A negative value is allowed. The exclusive zone is the thickness plus the margins across the edge. A margin on a side the surface is not anchored to does nothing. |
| `layer` | The layer-shell layer. See [Stacking](#stacking-layer-and-order). |
| `order` | Order inside a layer. See [Stacking](#stacking-layer-and-order). |
| `exclusive` | Whether the surface reserves its space. It cannot at `center`, nor when its thickness is `"fill"`. A surface that does not reserve space ignores the space others reserve, so its margins count from the output's edge. |
| `paint` | How the modules reach the screen. `"composite"` (the default) paints the root and every module into the surface's one buffer, which Cranky blends itself: one surface with one shm buffer, a module's repaint rebuilds and damages only its own rectangle, and a fade is a true group opacity. `"subsurface"` gives each module a `wl_subsurface` of its own. It is independent of the `paint` of the surface's popups. A rule may set it only when it states `monitors` and not `focused`; it is a `cranky config check` error otherwise, because the surfaces would be rebuilt on every focus move. |
| `input` | Where the surface takes the pointer. See [Input](#input). Not a key of `[bar.<name>]`. |
| `visible` | Whether it is shown at start. Runtime state (`cranky surface`, a module, Escape) is not stored in the file. |
| `keyboard`, `dismiss` | See [Keyboard and dismissal](#keyboard-and-dismissal). |
| `monitors` | Output-name patterns: globs (`DP-*`), and a leading `!` negates (`!DP-3`). A monitor that matches none of the patterns gets no copy of it; unset means every monitor, including ones the config never mentions and ones plugged in later. |

Output names are the ones your compositor shows (`hyprctl monitors`, `swaymsg -t get_outputs`).

### Edges

A surface belongs to the edge its anchor names: it runs along it (`:horizontal` or `:vertical`), its popups and tooltips open away from it, and it slides out through it. A corner touches two edges, so its shape picks one:

1. the `"auto"` axis is the thickness;
2. else a `"fill"` or share axis is the length;
3. else the longer pixel side is the length, and a tie is horizontal.

So `width = 360, height = "auto"` at `top_right` is a top surface, and `width = 40, height = 600` at `top_left` a left one. `edge` overrides it and must name one of the corner's two edges. A surface at `center` touches none: it runs as its shape says and its popups open below it.

### Input

`input` says where the surface takes the pointer. What it does not take reaches whatever is underneath, another surface or a window.

- `"surface"` (the default): all of its box.
- `"drawn"`: only where something is painted, so the gaps between toasts pass clicks. A pixel counts when its alpha is above 0, so a clickable box with no background takes clicks only on its text or picture: give it a background, however faint, to make it solid. With `paint = "subsurface"` each module's surface follows its own pixels, and a clear pixel of a module over a painted background goes to the surface's root module, not to that module.
- `"none"`: nowhere. No click, scroll or hover reaches it.

A press that falls through is a press outside the surface: with `dismiss = ["click_outside"]` it hides the surface, on a gap of a `"drawn"` one and anywhere on a `"none"` one. A `"none"` surface cannot be focused by a click, so `keyboard = "on_demand"` gives it no keys that way. Popups and tooltips keep their own rule: a popup takes the pointer and a tooltip never does, whatever the surface says.

### Sub-tables

```toml
[surface.main.options]        # the root module's options: its `config.options`
left = ["workspace"]
center = ["clock"]
right = ["metrics", "systray"]

[surface.main.modules.clock]      # options for this surface's clock only
format = "%H:%M"

[surface.main.popup]              # popups opened from this surface
offset = { x = 0, y = 4 }
paint = "composite"

[surface.main.animation]          # how this surface slides in and out
kind = "slide"
duration_ms = 180
easing = "ease_out"
```

- **`options`** go to the bar's root module. For the built-in `bar` module they are the `left`, `center` and `right` slot lists.
- **`modules.<module>`** holds the options of one module as placed in this bar. It is merged, key by key, over the global `[modules.<module>]`, so a bar overrides only what it names. Every bar has its own instance of each module it places (one per bar and module, serving all of that bar's outputs), so a clock in two bars is two actors. `cranky module instances` lists them.
- **`popup`** overrides `offset` and `paint` of the global `[popup]` for this bar. `paint` takes `"composite"` (the default) or `"subsurface"`, as on a bar, for the modules a popup embeds. `embed`, the name `paint` had before 0.20.0, is no longer read: a `[popup]`, `[bar.<name>.popup]` or rule popup table that sets it fails to load, with an error naming the table (rules counted from 0, as in `bar.main.rule[0].popup`), and `cranky config migrate` renames it. A config that fails to load on a reload keeps the previous bars. Popups and tooltips open away from the bar's edge, and `[popup].offset` is the gap from that edge. `behavior` stays global.
- **`animation`** overrides the global `[animation]`. See [Animation](#animation).

### Rules by monitor and focus

`[[surface.<name>.rule]]` varies one bar by monitor and by focus:

```toml
[[surface.main.rule]]
focused = false      # the monitor Hyprland does not report as focused
height = 24

[[surface.main.rule]]
monitors = ["eDP-1"] # the laptop panel
anchor = "bottom"
```

- A rule states `monitors` (the same globs as the bar's own), `focused`, or both. A rule with no condition is an error.
- Every rule whose conditions hold is merged over the bar **in file order**, so a later rule wins. There is no specificity and no priority key.
- `margin`, `popup` and `animation` merge key by key; every other key replaces.
- A rule can set `anchor`, `width`, `height`, `edge`, `margin`, `layer`, `order`, `exclusive`, `paint`, `keyboard`, `input`, `dismiss`, `popup` and `animation`. `paint` replaces and makes no content variant, but it is an error in a rule that states `focused`, since the bar's surfaces would be rebuilt on every focus move. It cannot set `visible` (that is runtime state) or `module` (a different root module is a different bar: use a second bar with its own `monitors`). Those are errors.
- A rule that states `monitors` and not `focused` can also set `options` and `modules`: its content for the outputs it names (see "Content per monitor" below). With `focused` they are an error, because content that followed the focus would respawn the bar's scripts on every focus move.
- `focused` needs Hyprland. Until Hyprland reports a focused monitor, and without Hyprland, every monitor counts as focused. A bar with a `focused` rule starts the Hyprland adapter even when no module subscribes to it, and the surface follows the focus live: anchor, size, margin, exclusive zone and layer change without a reload. A rule of a `[bar.<name>]` table sets `edge`, `size`, `length` and `align` in their place.
- A rule, or rules together, that break a `keyboard` and `dismiss` rule are a `cranky config check` error. A combination that is only invalid on one monitor is logged once and that rule is skipped.

### Content per monitor

A rule with `monitors` can change what the bar places and how its modules are configured on those outputs:

```toml
[surface.main.options]
left = ["workspaces"]
right = ["clock"]

[surface.main.modules.clock]
format = "%H:%M"

[[surface.main.rule]]
monitors = ["eDP-1"]
options = { right = ["battery", "clock"] }   # the laptop panel also shows the battery
modules = { clock = { format = "%H:%M:%S" } }
```

- `options` and `modules` are merged over the bar's own in file order: tables key by key, a scalar or an array replaces. `modules` merges each entry over the bar's entry of the same name.
- The outputs of a bar are grouped into **variants** by the set of content rules that match them. Each variant is one independent set of module instances with its own root: nothing is shared between variants, and the outputs of one variant share one instance, as they do on a bar without content rules. A variant is the same bar everywhere else: one name, one `visible` state, one `cranky surface` target, and `surface.name` is the same in every variant's scripts.
- A variant starts when the first output that runs it appears, at startup, when you plug an output in, or after a reload, and stops (its scripts end) when its last output goes away; plugging the output in again starts fresh scripts. A bar without content rules loads at startup and is never stopped. A variant whose modules fail to load is logged once and that output shows nothing of the bar until the configuration reloads.
- `cranky module instances` and the logs name an instance with the rules of its variant, numbered from 1 as `cranky config check` numbers them: `main[2]/clock` runs in the variant of the second rule, `main[1,3]/clock` in the one where the first and third match, and `main/clock` is the variant no content rule matches. Render statistics stay one `main/clock` entry.
- `cranky config check` loads the bar without its content rules, with each content rule alone and with all of them together, so a module that only a rule places is checked. With a Wayland display it also loads the content of each connected output, so the combination your monitors produce is checked too; without one, a combination of some but not all rules is not, and the check prints a `note:` saying the outputs were not read.

### Stacking: layer and order

`layer` is the guaranteed part. A bar on `overlay` covers a bar on `top`, which covers `bottom` and `background`. Windows sit between `bottom` and `top`.

`order` acts inside one layer: a lower value reserves its exclusive zone first and owns the corner, a higher one is mapped later. Which of two bars in the same layer paints on top where they overlap is the compositor's choice, so treat `order` as best effort and use `layer` when it matters.

### Keyboard and dismissal

`keyboard` asks the compositor for keyboard focus on the bar's surface:

- `none`: never takes the keyboard. Keys keep going to the focused window while the bar is shown.
- `on_demand`: takes it when the compositor decides. On Hyprland that is as soon as the bar is shown, even with a window focused, and a click on the window does not give it back; on sway it is after a hover or a click on the bar. It needs layer-shell version 4; below that the bar logs a warning and behaves as `none`.
- `exclusive`: takes it as soon as the bar is shown and keeps it until the bar hides.

`dismiss = ["escape"]` closes the popups the bar has open on Escape and, pressed again, hides the bar through the same path as `cranky surface hide`, with its slide and its exclusive zone. `escape` needs a `keyboard` other than `none`, and `keyboard = "exclusive"` needs `escape` in `dismiss`, so a bar cannot lock your keyboard with no way out.

Per compositor: on sway, `on_demand` with `escape` does not catch the key right after the bar opens; use `exclusive` for a drawer that closes on Escape.

`dismiss = ["click_outside"]` hides the bar on a mouse press outside it, on its output: while the bar is shown, a transparent surface as large as the output sits under it and takes the press. Like Escape, the first press closes the popups the bar has open and the next one hides the bar, through the same path as `cranky surface hide`. Only a press counts (not a scroll, not a movement), and only on the output of the bar. The click is consumed: the window under the bar never sees the press that closes it. "Outside" means a press that reaches no other Cranky bar: that surface sits under every Cranky bar on `top` and `overlay` of the output, so the workspace buttons, the scroll and the hover styles of the top bar keep working while a drawer is open, a press on one of them reaches it and the drawer stays, and the toggle button of an open drawer toggles it as it does with no drawer. A Cranky bar on `bottom` or `background` is under the surface: a press on it dismisses. It needs no `keyboard` mode, and the compositor must offer `wp_viewporter`: without it a bar that lists `click_outside` logs a warning and Escape and the toggle still work. A rule that changes `dismiss` while the bar is shown takes effect the next time the bar is shown. `focus_lost` is not a value of `dismiss`: a config that lists it fails to load.

`dismiss = ["click_other_surface"]` (`click_other_bar` is the same) hides the bar on a press on another Cranky bar of its output: the bar, a module of it or a popup of it. The press still lands on that bar, which runs its action. It needs no surface, no `keyboard` mode and no `wp_viewporter`, and it is valid alone or with `click_outside`. A popup the bar has open closes first, as for the other values. The bar is asked to hide after the click that follows the press has run (about 100 ms), so a button that toggles the bar closes it and does not open it again.

**Leaving the keyboard with the focused window.** A bar with `keyboard = "none"` (the default) and `dismiss = ["click_outside"]` never takes the keyboard: you keep typing in the focused window while it is shown, and a click outside it closes it. Escape cannot close such a bar, because a bar that does not hold the keyboard never sees the key; bind a key in the compositor to `cranky surface hide <name>` if you want one. `on_demand` is not a way to get this on Hyprland (see above). A popup the bar opens still takes the keyboard on Hyprland until it closes, and Escape closes it; on sway a popup never takes it.

### Animation

```toml
[animation]               # the default for every bar
kind = "slide"            # "slide", "fade", "slide_fade" or "none" (the default)
duration_ms = 180         # 0 to 5000; 0 is "none"
easing = "ease_out"       # linear, ease_in, ease_out, ease_in_out or cubic_bezier(x1, y1, x2, y2)
# direction = "bottom"    # "top", "right", "bottom" or "left"; unset, the surface's edge
```

A slide moves a surface through its own edge (up for a top bar, left for a left one), or through the side `direction` names, so no module repaints. Toward a side the surface does not touch, it travels from where it stands until it is off the output. A surface at `center` has no edge: without `direction`, `"slide"` behaves as `"none"` and `"slide_fade"` as `"fade"`, with one warning in the log. The bar's space goes back to the windows when a hide starts and is taken again when a show starts. A toggle in the middle of a slide turns around from where the bar is. A bar on its way out takes no pointer input and its popups close at once. Resolution, key by key: the defaults, `[animation]`, `[surface.<name>.animation]`, then a matching rule's `animation`. A `cubic_bezier` x value must be between 0 and 1.

A fade changes the opacity of the bar and of every module in place, and `slide_fade` does both at once, with the same `duration_ms` and `easing`. The compositor applies the opacity (`wp_alpha_modifier_v1`, which sway and Hyprland have), so no module repaints; without it `fade` behaves as `none` and `slide_fade` as `slide`, with one warning in the log. Everything said of the slide holds for a fade (the bar's space, the turnaround, pointer input, popups). A composite bar (the default `paint`) has one alpha object, on the bar's surface, so it fades as a group: in the middle of a fade a module is as dim as the background behind it, and the background does not show through it. With `paint = "subsurface"` each surface is blended on its own, so in the middle of a fade the bar's background shows faintly through its modules. Hyprland also animates layer surfaces itself when they are mapped and unmapped, which stacks with the fade; a layer rule that turns its animation off for the `cranky` namespace leaves only cranky's (the rule syntax differs between Hyprland versions, so see its documentation).

Separately, `[rendering]` still sets the frame limit; a slide steps no more often than `fps_limit` allows and still ends on time.

### Controlling surfaces: `cranky surface`

```sh
cranky surface show|hide|toggle [<name>...] [--monitor <output>]...
```

The command acts on a running bar, at once. A hidden bar unmaps and gives its space back to the windows.

- With no name, it acts on the bars configured `visible = true`. A bar with `visible = false` is reached only by name.
- `--monitor` may be repeated; without it, every output.
- It is all or nothing: an unknown bar or output is refused (`unknown_bar` or `unknown_monitor`) before anything changes.
- `toggle` treats its targets as a group: if any of them is hidden, all are shown; otherwise all are hidden.
- What each bar shows on each output survives a config reload. A reload otherwise rebuilds every bar and module, and a config that fails to load keeps the previous bars.

`cranky module instances [--json]` lists the module instances of each surface and the outputs they render on.

### Script API

**`surface`** is a global in Lua and Rhai that tells a module where it is placed: `surface.name`, `surface.anchor` (`"top_left"`, `"top"`, ..., `"center"`), `surface.orientation` (`"horizontal"` or `"vertical"`), and `surface.width` and `surface.height`, the size in logical pixels the whole surface has on the output being rendered, the same for every module in it. Both are `nil` in Lua and `()` in Rhai until the compositor has configured the surface there, and in `init` and `refresh`, which are for no output; the module renders again when the size changes. On a monitor where a rule changes the anchor, the module sees the surface as that rule resolves it. A module on an `"auto"` axis that sizes its content from that same side can keep resizing until the bar stops it.

**`monitor`**, what `render(monitor)` receives, has `monitor.width` and `monitor.height`: the logical size of the output, after its scale and rotation (a 3840x2160 output at scale 2, turned 90°, is 1080 wide and 1920 high). `sys.monitors.get(id)` and `sys.monitors.by_name(name)` give the same. They are the size of the output, not of the surface (that is `surface`). Both are `nil` in Lua and `()` in Rhai until the compositor has told the size, so test for that before comparing or calculating:

```lua
local narrow = monitor.width ~= nil and monitor.width < 1600
```

```rhai
let narrow = monitor.width != () && monitor.width < 1600;
```

A new mode, scale or rotation renders the modules on that output again, without running `refresh`; a surface's root module may also be refreshed, as it is whenever the surfaces are laid out again. On a compositor without `xdg-output` (Hyprland and sway have it), the size is the output's mode divided by its whole-number scale, turned as the output is.

**`config.surfaces`** is a read-only list (Lua) or array (Rhai) of the names of the configured surfaces (`[surface.*]` and `[bar.*]`), sorted, hidden ones and those no output shows included; it is `["main"]` when none is configured. A module can check a name against it in `init`, before `signals.surfaces` has arrived.

**`config.remarks`** is `true` while `[wording] remarks` is on. Write the fact and its remark with `sys.format.remark` rather than testing it, and never put in the remark anything the reader needs: with remarks off, the fact alone must say what happened and what to do.

**`ui.action.surface(verb, name [, opts])`** is a click action; **`sys.surface(verb, name [, opts])`** does the same from code (a handler, a `refresh`). `verb` is `"show"`, `"hide"` or `"toggle"`. `opts.monitor` is an output name, a list of names or `"all"`; without it a click acts on the monitor clicked and `sys.surface` on the focused one. When no output is known to be focused (always so on sway, and on Hyprland before the first focus event), or the surface's `monitors` leave the focused output out, `sys.surface` acts on every output the surface is on instead, shown or not, so a `toggle` shows it on all of them if it is hidden on any; a `sys.surface` that names its outputs, or says `"all"`, and a click are not affected. A name the config lacks shows up as an error of the module that sent it.

```lua
on_click = ui.action.surface("toggle", "drawer")
```

#### Deprecated names

The bar names still work and stop working in 0.26.0. A module that uses one gets one warning in the log and a `note:` in `cranky config check`. Both read the source of the script and of its libraries, so a name built at run time is not seen, and a variable of your own called `bar` is taken for the global.

| Deprecated | Write instead |
| --- | --- |
| `bar` | `surface` (`bar` keeps `name`, `edge` (the edge of the anchor, `nil` or `()` at the centre), `orientation` and `size`, the thickness in pixels, `0` when it is not a number of pixels) |
| `config.bars` | `config.surfaces` |
| `signals.bars`, `subscriptions = { "bars" }` | `signals.surfaces`, `subscriptions = { "surfaces" }` |
| `sys.bar`, `ui.action.bar` | `sys.surface`, `ui.action.surface` |
| `[modules.drawer_toggle] bar` | `surface` |
| `cranky bar` | `cranky surface` |

**`ui.action.hyprland.toggle_special(name)`** and **`ui.action.hyprland.focus_workspace(id)`** are click actions, the same in Lua and Rhai, that send a dispatcher straight to Hyprland's command socket: the first shows or hides the special workspace `name` (without its `special:` prefix), the second focuses the workspace numbered `id` (an integer). The name travels as data, never through a shell or `hyprctl`, so a name with `'`, `"` or `\` reaches Hyprland unchanged; build no `ui.action.exec` string out of a workspace name. A dispatch Hyprland rejects, or one sent outside a Hyprland session, is logged as a warning. The built-in `workspace` module uses them.

**`ui.action.mpris.play_pause(player)`**, **`next`**, **`previous`**, **`play`**, **`pause`** and **`stop`** are click actions, the same in Lua and Rhai, that ask a media player to do that: each takes one string, the `player`, which is a key of `signals.mpris.players` (the bus name without its `org.mpris.MediaPlayer2.` prefix, such as `spotify`). The call goes to the player over D-Bus (`org.mpris.MediaPlayer2.Player`), with no shell and no `playerctl`; build no `ui.action.exec` string out of signal data. A player that is gone, a name that is not valid or a session bus that is not connected is logged as a warning. The built-in `mpris` module uses them.

Four more `ui.action.mpris` actions take a number after the player: **`seek(player, offset)`** moves the position by `offset` seconds (negative goes back), **`set_position(player, seconds)`** moves to `seconds` from the start of the track, **`set_volume(player, volume)`** sets the volume from `0.0` to `1.0` as MPRIS reports it, and **`step_volume(player, delta)`** adds `delta` to the volume the player has and keeps the result from `0.0` to `1.0`. A whole number (`10`) and a fractional one (`10.5`) both work, in Lua and in Rhai. Cranky checks them against `signals.mpris` before it sends anything: a number that is not finite, a volume outside `0.0` to `1.0`, a negative position or one past the track's length, a player that is not in `signals.mpris.players`, a player whose `can_seek` (seek, set_position) or `can_control` (set_volume, step_volume) is false, one with no `volume`, and a `set_position` with no `track_id` are each logged as a warning and nothing is sent. A slider's `on_change` only takes `ui.action.call`, so a script function that needs the slider's value calls **`sys.mpris.seek`**, **`set_position`**, **`set_volume`** or **`step_volume`** with the same arguments instead (they queue the control and return nothing; the other verbs are click actions only), as in `ui.slider(volume * 100, { on_change = ui.action.call("volume_to") })` with `function volume_to(ctx) sys.mpris.set_volume(player, ctx.value / 100) end`. **`sys.mpris.watch_position(true|false)`** asks for the position to be sampled; a module's watch ends when it is reloaded or removed.

**The position and volume asked for show at once.** As one of the four is sent, `signals.mpris` takes the value asked for (`position` only while it is being sampled), so every module follows it without waiting for the player. A report away from that value, such as a read made before the player moved, is ignored for up to two seconds; the first one near it (1.5 seconds of playback for a position, 0.01 for a volume) takes over, and after two seconds whatever the player last reported does, so a request it ignored does not stay. A failed call takes the value back at once, another track drops the position asked for, and a player's `Seeked` signal, which it sends when it jumps by itself, moves the position without waiting for the next read.

Each entry of `signals.mpris.players` also has `volume` (`0.0` to `1.0`), `length` and `position` (seconds), `can_seek`, `can_control`, `can_go_next` and `can_go_previous` (booleans) and `track_id` and `art_url` (strings). `art_url` is the player's `mpris:artUrl` untouched, usually a `file://` path and sometimes an `https://` URL; it is cleared when a new track has none. Any of them is `nil` (Lua) or `()` (Rhai) when the player does not report it. MPRIS never announces the position, so `position` is read once a second for every player, and only while some module called `sys.mpris.watch_position(true)`; it is absent otherwise and up to a second old.

**The active media player.** `signals.mpris.active_player` is the player the built-in `mpris`, `mpris_popup` and `mpris_card` show on a monitor where you picked none with their arrows. A pick wins over everything below; while its player is gone the active one is shown, and the pick comes back with the player. The `[mpris]` table of `config.toml` says how the active player is chosen, and a reload applies it at once:

```toml
[mpris]
priority = "status"       # or "discovery"
on_pause = "switch"       # or "keep"
preferred = []            # such as ["spotify", "firefox"]
preferred_mode = "ties"   # or "always"
```

- With `priority = "status"`, a `playing` player beats a `paused` one, which beats a `stopped` one (or one that reports no status).
- `preferred` lists player names, the most preferred first, and an earlier one beats a later one. A name matches the player of that key in `signals.mpris.players` and every key that starts with it and a `.`, so `firefox` also matches `firefox.instance_1_23`. Case counts. With `preferred_mode = "ties"` the list only ranks players of the same status; with `"always"` a listed player beats an unlisted one, and an earlier one a later one, whatever their status.
- Between players that rank the same, the active one stays; when it is beaten or leaves, the one that appeared first takes over.
- With `on_pause = "switch"`, an active player that pauses gives way to a playing one. With `"keep"`, one that pauses while active counts as playing until it stops or leaves (a player that was already paused when Cranky first saw it does not).
- With `priority = "discovery"` the status is ignored: a listed player beats an unlisted one, then the one that appeared first wins, and `on_pause` and `preferred_mode` do nothing.

The built-in `mpris` module opens a popup, one per monitor, when its track text is clicked (a right click on the icon in a vertical bar; the left click still plays or pauses): the track's cover when the player has one (64 px, cropped to a square, loaded in the background; an `https://` cover is fetched by Cranky) left of the untruncated title, artist and player, a seek row (`-10s`, the position, a slider, the length, `+10s`), the previous, play/pause and next buttons, and a volume row (`-`, a slider, `+` in steps of 5%, the percentage). Both sliders send while they are dragged. A row the player cannot do is dimmed (`disabled`) and does nothing. The popup is the built-in `mpris_popup` module, one instance per player, which takes the player as its `player` option, so a monitor's popup shows the player that monitor shows.

**Callback context.** Every script function an action, a scroll, a slider or a dismissal calls is called as `fn(ctx, ...bound)`: first one `ctx` table (Lua) or map (Rhai), then the values bound to the call. `ctx` has flat fields, the same names and types in both engines: `event` (`"click"`, `"scroll"`, `"slider"` or `"dismiss"`, the last for `on_popup_dismiss` and `on_panel_dismiss`), `monitor` (the output name; absent, `nil` in Lua and `()` in Rhai, when the call has none); a scroll adds `axis` (`"vertical"` or `"horizontal"`) and `amount` (a float), a slider `value` (a float) and `phase` (`"drag"`, `"end"` or `"scroll"`). More fields may be added later, so read the ones you need and ignore the rest. **Breaking:** callbacks used to take positional arguments (`function toggle(monitor)`, `scrolled(monitor, axis, amount)`, `set_volume(monitor, value, phase)`, and Rhai retried with fewer arguments for a function declared with fewer parameters); change them to `function toggle(ctx)` and read `ctx.monitor`, `ctx.axis`, `ctx.amount`, `ctx.value` and `ctx.phase`. A Rhai callback must declare a parameter for `ctx` and one for each bound value: a function that exists with another number of parameters is an error in the log (the call fails), while a function the script does not define at all is still skipped. Lua ignores extra arguments, so a Lua callback may leave `ctx` out when it does not need it.

**Bound values.** `ui.action.call(name, ...)` binds values to the call (Rhai: `ui.action.script_call(name, ...)`, or `call_script` or `func`, for one to six values, and `script_call_with(name, [...])`, `call_script_with` or `func_with` for any number: the array is the whole list of values, so one list to bind is `[[...]]`. Rhai parses `ui.action.call(...)` as calling a function pointer before it looks up any registered function, so `call` cannot bind values there). The function receives `ctx` first and then them, in the order written. So `ui.action.call("popup_up", name)` calls `popup_up(ctx, name)`, and one function can serve every row of a list. A bound value is a string, a number, a boolean, `nil` (Rhai `()`, its position is kept), or a list or string-keyed map of such values, nested; anything else (a function, userdata, a table with mixed or non-string keys, a number that is not finite, a table that holds itself) raises an error when the action is built. A whole number stays an integer and a fractional one is a float, in both engines (`2` arrives as `2`, `2.0` as `2.0`); the numbers the runtime passes (scroll amount, slider value) are floats. A call with nothing bound is unchanged. The built-in `brightness` popup binds the monitor's name to each row's buttons and slider.

**`on_scroll`** is a prop of any element, next to `on_click` and `on_hover`, that runs a script function when the mouse wheel or a touchpad scrolls over it (or over a child that has no `on_scroll`). It takes `ui.action.call(name)` and nothing else (values bound to it follow `ctx`, see above). The function is called as `name(ctx)`, with `ctx.monitor` the output the pointer is on, `ctx.axis` `"vertical"` or `"horizontal"`, and `ctx.amount` the signed distance in the compositor's units (negative is up or left). An element without `on_scroll` ignores the scroll, and so does one scrolled before the pointer moved over its surface. The built-in `brightness` module uses it: scrolling up or right raises that monitor's brightness by its `step` option and down or left lowers it, one step for every 15 units scrolled (the distance adds up per monitor, and turning back drops the remainder); its `-` and `+` areas step by a left click, and its middle and right clicks do nothing. Each row of its popup also has a `ui.slider` (1 to 100, step 1, `::fill` and `::handle` styled in its sheet) between `-` and `+`: a click or drag sets that monitor to the value under the pointer, and a scroll over it steps by 1.

```lua
on_scroll = ui.action.call("scrolled")

function scrolled(ctx)
  if ctx.axis == "vertical" and ctx.amount < 0 then raise(ctx.monitor) end
end
```

**`ui.slider`** is a `ui.progress` the pointer sets: `ui.slider(value, opts)`, `ui.slider({ value = ..., ... })` or the element `{ type = "slider", ... }` (a Rhai map `#{ type: "slider", ... }`), the same in Lua and Rhai. Its keys are `value`, `min` (0), `max` (100), `step` (1), `orientation` (`"horizontal"`, or `"vertical"` with `min` at the bottom, read like a progress bar's), `class`, `id` and `on_change`. `value` is held inside `min..max` and on the step; a `max` that is not above `min` (or either one not a number) makes the range 0 to 100, and a `step` that is not a positive number makes it 1, each with one warning in the log, the same in both engines. The slider is a leaf, styled like a progress bar: its own rule is the track, and the style sheet reaches its parts with the pseudo-elements `::fill` (the part up to the value, which takes the track's `accent-color` or `color` when it has no background) and `::handle` (the thumb, 12 px square unless its rule sets `width` and `height`, kept inside the track at both ends). `.volume::fill` is the same as `.volume > fill`.

```lua
ui.slider(volume, { class = "volume", on_change = ui.action.call("set_volume") })

function set_volume(ctx)
  sys.audio.set_volume("sink", ctx.value)
end
```

```css
.volume { background-color: #333333; height: 6px; border-radius: 3px; }
.volume::fill { background-color: #7aa2f7; border-radius: 3px; }
.volume::handle { background-color: #ffffff; width: 14px; height: 14px; border-radius: 7px; }
```

A slider only reacts to the pointer when its `on_change` is `ui.action.call(name)` (Rhai: `ui.action.script_call(name)`); without one it is drawn and does nothing. `name(ctx)` (with any bound values after `ctx`) is called with `ctx.monitor` the output the pointer is on, `ctx.value` the new value as a number and `ctx.phase`: `"drag"` for the press with the primary button, which sets the value where it lands, and for the pointer moving after it with the button held; `"end"` for the release, with the final value; and `"scroll"` for the wheel. While the button is held the slider shows the value under the pointer (held inside the track, even when the pointer leaves it) instead of the script's `value`. After the release, and after a wheel step, it keeps showing the new value until the module's signals next refresh it, for two seconds at most, so the old one does not flash back and several wheel steps add up. During a drag the calls are at most one every 50 ms, the latest value winning, and the `"end"` call is never held back; the same holds when the pointer leaves the surface mid-drag. A scroll over a slider steps it by `step`, with no `on_scroll`: up and right raise it, down and left lower it, one step for every 15 units (the distance adds up per monitor and turning back drops the remainder, as for `brightness`), and a vertical slider ignores the horizontal axis. The slider takes that scroll itself, so an `on_scroll` of an ancestor does not hear it; `on_scroll` is otherwise unchanged. Only the primary button acts on a slider.

**`signals.audio`**: a module that lists `"audio"` in `metadata().subscriptions` follows the default audio output and input of a `PulseAudio` or `PipeWire` (`pipewire-pulse`) server. It reads `{ available, sink, source }`: `available` is `false` until a server is connected and has been read, and `sink` and `source` are `{ name, description, volume, muted }`, or `nil` (Lua) or `()` (Rhai) when there is no such device (a source that only monitors an output is not one). `volume` is a percentage of the device's normal level and can be over 100. Only a local Unix socket is used: `$XDG_RUNTIME_DIR/pulse/native`, or `PULSE_SERVER` when it is `unix:<path>` or a bare absolute path. Any other value, such as a `tcp:` host, a list or a `{machine-id}` prefix, turns audio off with one warning. The authentication cookie is read from `PULSE_COOKIE` when set, else from `~/.config/pulse/cookie` (under `$XDG_CONFIG_HOME`) or `~/.pulse-cookie`. `PULSE_RUNTIME_PATH`, `client.conf` and the X11 root window property are not read. While the server is away the bar retries, and it follows the server only while some module subscribes to `audio`.

**Notifications.** **`ui.action.notifications(verb [, id [, key]])`** is a click action, and **`sys.notifications`** asks the same from code, the same in Lua and Rhai:

| Click action | From code | Effect |
| --- | --- | --- |
| `ui.action.notifications("dismiss", id)` | `sys.notifications.dismiss(id)` | Removes the entry with this `id` from the list. |
| `ui.action.notifications("clear")` | `sys.notifications.clear()` | Removes every entry. |
| `ui.action.notifications("toggle_dnd")` | `sys.notifications.toggle_dnd()` | Flips do not disturb. |
| | `sys.notifications.set_dnd(on)` | Turns do not disturb on (`true`) or off (`false`). |
| `ui.action.notifications("mark_read")` | `sys.notifications.mark_read()` | Counts every entry as read. |
| `ui.action.notifications("invoke", id)` | `sys.notifications.invoke(id)` | Runs the default action of the entry. |
| `ui.action.notifications("invoke", id, key)` | `sys.notifications.invoke(id, key)` | Runs the action `key` of the entry, one of its `actions`. |

`id` is the `id` of an entry of `signals.notifications.items`, a whole number from 0 to 4294967295; one that is not in the list is ignored. `invoke` without a `key`, or with `nil` (Lua) or `()` (Rhai), runs `default`. A key the entry does not offer is ignored, `default` included when the app sent none. An action closes the entry, unless its app marked it `resident`. An unknown verb, a `dismiss` or an `invoke` without an id, anything else passed as one (a string included), a `key` that is not a string, a `set_dnd` without a boolean and an argument a verb does not take are script errors. The calls return nothing and the result shows up in `signals.notifications`. They need no subscription, and are dropped, with a debug log, while no notification service is running; nothing is replayed.

**Tray menus.** An item may publish its menu on the bus (`com.canonical.dbusmenu`) for the tray to draw. **`ui.action.systray(item.id, "Menu")`** opens that menu for scripts, on the monitor clicked, and sends the app no `ContextMenu`; `"Menu"` on the item whose menu is open there closes it. An item that names no menu, or one whose menu cannot be read within 2 seconds (logged), gets the `"ContextMenu"` chain instead. `"ContextMenu"` and `"Primary"` are as before. One menu is open at a time in the whole tray, and it closes when its item leaves the bus. No built-in module draws it yet.

A module that lists `"systray_menu"` in `metadata().subscriptions` reads `signals.systray_menu`, the same in Lua and Rhai: `nil` (Lua) or `()` (Rhai) while no menu is open, else `{ item, monitor, entries, open }`. `item` is the id of the tray item, as in `signals.systray`; `monitor` the output of the click; `entries` the root level; `open` the ids of the open submenus, outermost first. Each entry is `{ id, kind, label, enabled, toggle, checked, icon, children }`: `id` a whole number; `kind` `"entry"` or `"separator"`; `label` without its access key marks; `enabled` and `checked` booleans; `toggle` `"check"`, `"radio"` or `nil`/`()`; `icon` `{ data, size }`, as a tray item's `icon.image`, or `nil`/`()`; `children` `nil`/`()` for a plain entry, else the submenu's entries (empty until the app fills it). Entries the app hides are left out. While a menu is open it follows the app's updates; a closed menu is not read.

| Click action | From code | Effect |
| --- | --- | --- |
| `ui.action.systray_menu("activate", id)` | | Sends the app the click. A plain entry closes the menu; a check or radio entry leaves it open. |
| `ui.action.systray_menu("open", id)` | | Opens that entry's submenu and closes any open one that does not lead to it; on the innermost open one, closes it. |
| `ui.action.systray_menu("close")` | `sys.systray.close_menu()` | Closes the menu, for instance from `on_popup_dismiss`. |

A request for an entry that is not in the menu, is disabled or is a separator, `activate` of a submenu and `open` of a plain entry do nothing (logged at debug). An unknown verb, an id that is not a whole number and an argument to `close` are script errors.

A menu is cut, with one warning per read for each bound, at 8 levels, 256 entries in a level, 2048 entries in all, 256 characters in a label and 1 MiB of icon data.

**`sys.audio`** changes the default devices, the same in Lua and Rhai. `target` is `"sink"` (output) or `"source"` (input):

| Call | Effect |
| --- | --- |
| `sys.audio.set_volume(target, percent)` | Sets every channel to `percent`, held from 0 to 100. |
| `sys.audio.step_volume(target, delta)` | Adds `delta` points, kept from 0 to the higher of 100 and the volume now: stepping up from 130 stays at 130, stepping down subtracts. |
| `sys.audio.set_mute(target, on)` | Mutes (`true`) or unmutes (`false`). |
| `sys.audio.toggle_mute(target)` | Flips the mute state. |

A fractional `percent` or `delta` is rounded to a whole number. Another target, or a value of the wrong type, is a script error. Changing the volume never touches mute. The calls return nothing and the result shows up in `signals.audio`; quick calls (a dragged slider, repeated steps) add up and only the latest value is sent to a slow server. A module that calls `sys.audio` must list `"audio"` in its subscriptions, since a call never starts the audio service. A call is dropped, with a debug log, while there is no server or no device of that kind, and nothing is replayed after a reconnect.

**`signals.notifications`**: a module that lists `"notifications"` in `metadata().subscriptions` reads `{ available, dnd, unread, urgent, items }`, the same in Lua and Rhai. `available` says whether Cranky is receiving notifications, `dnd` whether do not disturb is on, `unread` how many entries were not seen, `urgent` how many of those are critical, and `items` lists them newest first. Each item is `{ id, app, summary, body, urgency, time, toast, actions, value, count, image, icon }`: `urgency` is `"low"`, `"normal"` or `"critical"`; `time` is when it arrived, or was last replaced or repeated, in seconds since the Unix epoch, so `signals.time.unix - item.time` is its age (subscribe to `"time"` too: `signals.time.unix` is the time now, as seconds since the Unix epoch); `toast` is `true` while it shows as a toast; `actions` is a list of `{ key, label }` in the app's order, the `default` one, which a click on a notification runs, included; `value` is a progress from 0 to 100, or `nil` (Lua) or `()` (Rhai) when the app sent none; `count` is how many equal notifications the entry stands for, from 1; `image` (the content picture) and `icon` (the app's) are each `nil` (Lua) or `()` (Rhai), or a source for `ui.image({ src = item.image })` that says nothing of where the picture came from and paints nothing once the entry is gone. It starts as `{ available = false, dnd = false, unread = 0, urgent = 0, items = {} }`. Subscribing never turns notifications on; only the config does:

```toml
[notifications]
enabled = false      # true makes Cranky receive notifications
timeout_ms = 5000    # how long one shows when its app sets no time, from 1000 to 60000
```

With `enabled = true`, Cranky claims `org.freedesktop.Notifications` on the session bus. While another daemon holds the name, `available` is `false` and the log names it; Cranky takes over when it exits, so disable a daemon you no longer want. A daemon that asks to replace Cranky gets the name, the list is kept, and Cranky takes the name back when it is free. `items` is ordered by first arrival, newest first: a replaced entry keeps its place, and only `time` says when it changed. Do not disturb is remembered across reloads and restarts, however it was turned on or off; it is saved under the owner `cranky.notifications` in the `data/` folder of the instance's state directory. When the state directory cannot be written, it holds for the run only and the log warns. A reload that turns `enabled` off closes every notification.

An app's hints do this: `urgency` sets `urgency`; `transient` closes the entry when its time runs out; `value` is the progress; `x-canonical-private-synchronous` or `x-dunst-stack-tag` names a tag, and a new notification replaces the open one of the same app and tag; `resident` keeps the entry after one of its actions ran, with its toast, if showing, still counting down. Other hints are ignored.

**Pictures.** The content picture is the first of the hints `image-data`, `image_data`, `image-path` and `image_path` that loads; the app's icon is the first of the `app_icon` argument, the hint `icon_data` and the icon named by `desktop-entry`. A text is an absolute path, a `file://` URL or an icon name; every other scheme and a relative path are refused. Only a regular file is read (a link is followed; a device or a FIFO is refused), of at most `[images] max_source_mib` (16 MiB by default) and 4096×4096 pixels; raw pixels are 8 bit RGB or RGBA of the same bounds. A picture is kept at most 128 px on its longer side, equal ones once, and only while an entry uses it. It is loaded before the notification is taken in: one that takes over 500 ms is left out, and while four loads from the disk are still waiting, only pixels are read. Cranky advertises `icon-static`.

Cranky advertises `actions` and tells the app of an action with the `ActionInvoked` signal, followed by `NotificationClosed` (reason 2) unless the entry is resident; while it does not have the name, an action does nothing. The toasts and the list run the default action on a click and draw the others as buttons (see "Notifications" in [`modules.md`](modules.md)).

With the action of a click or of a script, Cranky sends every activation token it can get: it asks the compositor for one (`xdg_activation_v1`), waits at most 200 ms and tells the app in the `ActivationToken` signal, right before `ActionInvoked`, so the app can ask for its window to be raised. Without one the action is sent all the same. An action run with `cranky notifications invoke` gets one too, asked for the same way. Raising the window is the compositor's choice: Hyprland does it only with `misc:focus_on_activate` on, which is off by default (`hl.config({ misc = { focus_on_activate = true } })` in a Lua configuration, `misc { focus_on_activate = true }` in `hyprland.conf`), and otherwise leaves the window where it is. A compositor may also raise nothing for an invoke that no click led to, from a script or the command line: Hyprland 0.57 does not, whereas a click on a toast raises the window.

**Notifications from the command line.** `cranky notifications` does what `dunstctl` and `makoctl` do, on a running bar:

```sh
cranky notifications dnd on|off|toggle|status
cranky notifications dismiss [<id>]
cranky notifications invoke [<id> [<key>]]
cranky notifications clear
cranky notifications list [--json]
```

- Every `dnd` command prints do not disturb as it now is, `on` or `off`.
- `dismiss` with no id removes the newest notification showing as a toast, else the newest of the list. `dismiss <id>` removes that one, and exits 1 when no open notification has the id. `clear` removes every one. With an empty list, `dismiss` and `clear` do nothing and exit 0.
- `invoke <id> <key>` runs the action of that key; without a key it runs the default action, the one keyed `default`. With no id it takes the notification `dismiss` would take, and never an older one because that has no default action; with an empty list it does nothing and exits 0. It exits 1 when no open notification has the id, or the notification has no such action or no default action. It prints nothing when the action ran; the notification is then closed unless its app marked it `resident`. `list --json` shows each notification's actions, `{"key", "label"}`, under `actions`. On Hyprland 0.57.2, an action run this way with no click before it got an activation token and raised no window, even with `misc:focus_on_activate` on.
- `list` prints a line per notification, newest first: `ID`, `APP`, `URGENCY` and `SUMMARY`, with `(x3)` for one that was repeated three times. `--json` prints the object `{"available", "dnd", "unread", "urgent", "items"}`, with the items as `signals.notifications` has them, bodies included. Listing does not mark them as read.
- While Cranky is not receiving notifications (`enabled` is off, another daemon has the name, or there is no session bus), every command exits 1 and says why. It also exits 1 if the service does not answer within 3 seconds.

In place of `bind = SUPER, N, exec, dunstctl set-paused toggle`:

```conf
# hyprland.conf
bind = SUPER, N, exec, cranky notifications dnd toggle
bind = SUPER SHIFT, N, exec, cranky notifications dismiss
bind = SUPER CTRL, N, exec, cranky notifications invoke
```

**`signals.surfaces`**: a module that lists `"surfaces"` in `metadata().subscriptions` is woken on every change, whoever made it (the CLI, a script, Escape), and reads `signals.surfaces[<name>][<output>].visible`. `visible` changes when a transition starts.

**CSS pseudo-classes**: any module's stylesheet can match the bar it sits in with `:horizontal`, `:vertical` and `:edge(<edge>)`, next to `:hover` and `:focus`; a surface at the centre matches no `:edge()`:

```css
.root:vertical { flex-direction: column; }
.label:edge(left) { font-size: 10px; }
```

**`:root` and the font**: `:root` matches the top element of each tree, that is of a module and of each of its popup, panel and tooltip contents, and nothing below it. The built-in `base.css` uses it to give every tree its font:

```css
* { --font-family: "MartianMono Nerd Font Mono"; }
:root { font-family: var(--font-family); }
```

The Nerd Font package of the default font has Regular, Medium and Bold only, so `font-weight: 800` draws as Bold. Everything below the top element inherits that font. To change it for every module, copy `base.css` into your `styles/` folder (`cranky style eject base`) and change the value of `--font-family`. To change it for one module, set `font-family` on one of its containers, or `--font-family` on its top element (`.root { --font-family: "Hack"; }`), in the module's sheet; declaring the token on a nested element changes nothing by itself, as for any custom property. `:root` is as specific as a class, and a rule of a module's sheet wins over `base.css`, so `.root { font-family: "Hack"; }` does it too.

**Font weight**: `font-weight` takes `normal`, `bold`, a number from 1 to 1000, `bolder` and `lighter` (one step from the parent's weight, as in CSS), also through `var()`, and is inherited like `font-family`. When the family has no face of that weight, its nearest one is drawn, as CSS font matching picks it (a variable font takes the exact weight): cranky does not embolden a face itself, and a weight never changes the family. A text is measured in the weight it is drawn in, so bold text in a proportional font takes more room. A sheet of yours that already declares `font-weight` changes its look, since it was ignored before. `font-style`, `font-stretch` and the `font` shorthand are not read.

**Wrapping text**: a text breaks only at its own newlines, and is as wide as its longest line, unless a style asks it to wrap:

```css
.body {
  white-space: pre-wrap; /* or `pre`, the default */
  line-clamp: 3;         /* or `none`, the default */
}
```

`white-space: pre-wrap` wraps the text at the width of its box and keeps its newlines and spaces, and the box grows as tall as the lines. A word wider than the box, a URL say, breaks between characters. It is inherited, so it can go on a container; the CSS values `normal`, `nowrap`, `pre-line` and `break-spaces` are ignored with a warning. `line-clamp` keeps at most that many lines, the text's own newlines counted, and ends the last one with `…`. It goes on the text itself (it is not inherited) and does nothing to a text that does not wrap. `text-align` aligns each line.

A text wraps only where something limits its width: a `width` or `max-width` on it or on a container, or a bar or output with a fixed width. Where nothing does (a popup or an `"auto"` side bar that grows with its content), give one a `max-width`. A fixed `height` does not cut lines. A module embedded with `ui.module` keeps its own width unless the embedding sheet gives it one (`module.name { width: 100%; }`); with a given width it wraps in it and is as tall as its lines.

**Scrolling boxes.** `overflow-y` on a `ui.flex` or a `ui.grid` makes it a box whose content is painted, clicked and hovered inside its content box (its size less its border and padding) only. Give the box a height for the content to overflow, with `height` or `max-height` or by what holds it:

```css
.list {
  flex-direction: column;
  max-height: 240px;
  overflow-y: auto; /* `scroll` is the same; `hidden` clips and never scrolls */
}
```

The mouse wheel or a touchpad over the box scrolls it: a wheel notch moves 60 logical pixels and a touchpad moves pixel for pixel. Scrolling runs no script. One scroll goes to one taker, the innermost of a `ui.slider`, an element with `on_scroll` and a scrolling box under the pointer; a box already at its end keeps it, so nothing behind it moves. Only vertical scrolls move a box, and no scroll bar is drawn yet.

Cranky keeps the position for each monitor, surface and box. A box is known by its `key` when it has one, else by its place in the tree, so give it another `key` to start it at the top again. When the content changes, the distance scrolled stays, held inside the new height. A closed popup or panel forgets the positions of its boxes; a hidden bar or surface keeps them.

The items of a column with `overflow-y` keep their natural height instead of shrinking to fit, unless a `flex-shrink` says otherwise. Every item is still laid out, on screen or not, so a very long one costs what its length costs. Build items from plain elements: a `ui.module` inside such a box draws nothing yet and is named in one warning in the log. `overflow`, `overflow-x` and the other values of `overflow-y` are ignored with a warning.

**Theme tokens.** `base.css` declares the colours and the sizes of the built-in sheets once, as custom properties in its `*` block. To change one for every module, copy the sheet with `cranky style eject base` and edit the value. To change one for a single module, declare it again in the `*` block of your copy of that module's sheet.

| Token | Value | What it sizes |
| --- | --- | --- |
| `--space-1` … `--space-4` | 4, 8, 12, 16px | `gap`, `padding` and `margin`. No built-in sheet uses `--space-4`; it is there for yours. |
| `--radius-sm`, `--radius-md` | 0, 0px | corners: items and cards; bars, popups and panels |
| `--text-sm`, `--text-md`, `--text-lg`, `--text-xl` | 10, 12, 16, 28px | `font-size` |
| `--row-height` | 30px | the drawer button |
| `--icon-size` | 24px | tray icons |
| `--card-width` | 240px | the calendar's minimum width |
| `--popup-width` | 360px | the quick actions panel |
| `--border-width` | 2px | the focus rule of the bar, the borders of popups and toasts and the focus ring of cards and buttons |
| `--slider-track`, `--slider-handle` | 6, 12px | sliders |
| `--progress-size` | 8px | the thickness of a progress bar |
| `--cover-size` | 64px | the media cover |

The colours are `--bg`, `--fg`, `--fg-dim`, `--fg-bright`, `--muted`, `--outline`, `--accent`, `--accent-alt`, `--info`, `--ok`, `--warn`, `--danger`, the `--surface` family and `--focus-ring`; `--font-family` is above. A copy of `base.css` replaces the built-in one, so it has to declare every token: there is no fallback. The bar's thickness and margin are not tokens: they are the size and `margin` of [`[surface.<name>]`](#the-surface-table).

**Full-height modules.** The built-in `bar` gives each slot's module its name as a class (`ui.module({ name = "clock", class = "clock" })`, Rhai `ui.load_module("clock", "clock")`), and `bar.css` makes `workspace`, `clock`, `systray`, `drawer_toggle`, `metrics`, `volume`, `brightness`, `battery` and `mpris` as thick as the bar. A module of your own keeps its size, centred; to fill the bar, run `cranky style eject bar`, add `module.<name> { height: 100%; }` and pass the class as above (the built-in `bar` already does). The rule goes by name, so your own script under a built-in name is stretched too, and one whose top element is a bare text draws at the top: put the text in a `ui.flex` with `align-items: center`, or add this line to your copy of `bar.css`:

```css
module.clock:horizontal { height: auto; }
```

**Images**: `ui.image` paints a picture either from raw pixels, `ui.image({ data = <RGBA bytes>, pixel_size = { width = w, height = h } })`, or from a source, `ui.image({ src = "<source>" })` (Rhai: `ui.image(#{ src: "<source>" })`), the same in both engines. `src` is a `file://` URL, an absolute path (`/home/me/cover.png`), an `https://` URL or `embedded:<name>` (below); anything else (`http://`, a relative path, a `data:` URL) paints nothing and logs a warning. A node with both `src` and `data` uses `src`. A node with `src` may also give a `fallback`, any node (`ui.image({ src = url, fallback = ui.text("?") })`, Rhai: `fallback: ui.text("?")`): it is drawn in the image's place while the source loads and after it failed. The fallback replaces the whole image node, so it carries its own `class` and `tooltip`. The picture loads in the background, so without a `fallback` the image is an empty box, keeping the size its CSS gives it (24 by 24 without one), until it arrives, and the module is rendered again when it does. The formats are PNG, JPEG, WebP, GIF (its first frame), BMP, ICO and SVG (below), told apart by their content; a source over `max_source_mib` is refused, and a bitmap is shrunk so its longer side is at most `max_side` (see "Picture limits" below). A picture drawn at less than half its size is averaged down by halves first, so small icons stay sharp. Cranky keeps the `cache_entries` most recently used sources, failures included, and never drops one a module is showing. A source that fails to load is logged at warn, paints nothing and is tried again by the first render a minute later. An `https://` source makes Cranky send an outbound request (at most 3 redirects, 10 s in all, certificates checked against the system store); a file that changes on disk under the same path is not noticed while its picture is cached.

**Picture limits.** The `[images]` table of `config.toml` sets how large a picture may be and how many are kept, and a reload applies it at once:

```toml
[images]
max_side = 512         # the longer side a picture keeps, in pixels, from 128 to 2048
max_source_mib = 16    # the largest source that is read, from 1 to 64
cache_entries = 32     # how many ui.image sources are kept, from 8 to 128
```

`cache_entries × max_side² × 4` bytes must be at most 512 MiB, so at `max_side = 2048` no more than 32 entries. A value out of range, or over that, is refused with the rest of the file, and `cranky config check` says which. `max_side` and `max_source_mib` cover `ui.image`, notification pictures (still kept at 128 px at most) and theme icons; `cache_entries` covers `ui.image` only. A reload that changes a limit makes `ui.image` read its pictures again; an icon already in the tray stays until its app changes it. Every source in a module's latest tree, its closed popups and tooltips included, is kept: when modules show more than `cache_entries` of them, all stay, past the 512 MiB too, and the log says so.

**SVG images.** An SVG is drawn once with its longer side at `max_side`, keeping its proportions, then shrunk to its box like any picture, at every scale. It can load nothing outside itself: a file or URL it names is ignored, while `data:` images and `#id` references work. Its `<text>` is drawn with the fonts installed on the machine, so it can look different elsewhere (turn text into paths to avoid that). Compressed `.svgz` is not read, and CSS does not tint an SVG. Tray icons in SVG follow the same rules.

**Embedded images.** `ui.image({ src = "embedded:<name>" })` names an image that comes with Cranky, or your own: `<name>` is a plain file name, looked for in the `images/` folder of the config directory, then in `images/` under `--assets-dir`, then among the built-in images (`cog.svg` and `cog-pressed.svg`, the button of `drawer_toggle`). Writing, changing or removing a file in those folders reloads the modules, so the new picture shows at once; a folder under `--assets-dir` or the config directory may be created while Cranky runs. `cranky image list` shows each name and the copy in use (`--json` for scripts), and `cranky image eject <name>… | --all [--force]` copies a built-in or `--assets-dir` image into your `images/`.

**Pointer cursor.** Over a bar, a popup or a panel, Cranky shows a hand (`pointer`) on anything with a click action (`on_click` on any button), a resize arrow (`ew-resize`, or `ns-resize` on a vertical one) on a slider with an `on_change`, a grabbing hand (`grabbing`) while that slider is dragged, and the arrow (`default`) everywhere else, tooltips included. A click action on an element also covers its children. Scroll and hover actions alone do not change the cursor.

The `cursor` property overrides this. It takes every CSS keyword: `none` hides the pointer and `auto` (the initial value) means the behaviour above. As in CSS it is inherited, so a value on a container applies to every element inside it that declares none, clickable ones and sliders included; `cursor: auto` on a child brings the behaviour above back. Inheritance stops at a module's edge, since each module has its own sheets. `url(...)` images and unknown values are ignored with one warning in the log. A compositor without `cursor-shape-v1` keeps its own cursor, `none` included, which the log says at debug level.

```css
.volume { cursor: row-resize; }
.label { cursor: default; }  /* no hand, although its row is clickable */
```

**CSS borders and `box-sizing`**: a border has a width and a colour for each side, set with `border`, `border-width` and `border-color` (one to four values, as in CSS), the shorthands `border-top`, `border-right`, `border-bottom` and `border-left`, and their `-width` and `-color` longhands. Sides that differ meet on the diagonal of their corner, and `border-radius` curves them; a `border-image` gradient spans the whole box. A side is drawn when it has a width and a colour, and takes its room even when the colour is `transparent`; `border-style` is not read. `background-clip: padding-box` keeps the background out from under the border (the default is `border-box`). `box-sizing: content-box` makes `width`, `height` and their minimum and maximum measure the content, so that padding and border are added around it. Unlike in a browser the default is `border-box`, and neither property is inherited.

```css
.tab { border-bottom: 2px solid transparent; }
.tab.active { border-bottom-color: var(--accent); }
```

**Drawing outside a surface**: when a surface's top element is `box-sizing: content-box` and the surface is on an edge, the element's padding and border across that edge are added to the surface's thickness and not taken from it. The surface grows by them on the side facing the windows, the reserved space stays that of the `height` (or, on a left or right edge, the `width`), and that strip takes no pointer. The built-in `bar.css` draws the focused monitor's rule there:

```css
.root:edge(top) {
  box-sizing: content-box;
  background-clip: padding-box;
  border-bottom: var(--border-width) solid transparent;
}
.root:focus { border-color: var(--accent); }
```

The rule then lies over the gap, or over the top of a window where there is none. To have windows make room for it instead, raise `height` by the rule's thickness and set `box-sizing: border-box` on `.root` in your own `bar.css`. A `bar.css` of your own that keeps the older `.root:focus { border: ... }` ring still moves the bar's content.

**CSS on images**: a `ui.image` node takes `object-fit`, with `fill` (the default, the picture stretched over its box), `contain` (all of it, keeping its proportions), `cover` (the whole box, keeping its proportions and cropping what overflows), `none` (its own size, one image pixel per logical pixel) and `scale-down` (`none`, or `contain` when the picture is larger than the box); the picture is always centred, and `object-fit` is not inherited. `border-radius` rounds the corners of the image, clipping the picture to its box. An image with neither paints as before.

```css
.cover { width: 64px; height: 64px; object-fit: cover; border-radius: 6px; }
```

**`sys.format`** writes numbers, text and the time as strings, and picks the item of a list for a value, by the same rules in Lua and Rhai. Every call but `level`, which returns an item of its list, returns a string, and an argument of the wrong kind is a script error naming the call and the argument (`sys.format.number: expected decimals to be a whole number`); nothing is coerced, so `"12"` is not a number and `12` is not a string (`sys.format.slug(tostring(id))`, `sys.format.slug(id.to_string())`). "A whole number" is an integer or a float with no fraction (`5.0`), never `2.5`, `NaN` or `inf`. A number out of range is clamped, not refused.

| Call | Result |
| --- | --- |
| `sys.format.bytes(value)` | `value` divided by 1024 while it is at least 1024, up to `TB`, with one decimal and its unit: `bytes(1536)` is `"1.5 KB"`, `bytes(250)` is `"250.0 B"`. A negative value stays in `B`. |
| `sys.format.number(value, decimals)` | `value` with `decimals` digits after the point, `decimals` clamped to `0..=15`: `number(7, 2)` is `"7.00"`. |
| `sys.format.pad(value, width)` | The whole number `value` with zeros on the left up to `width` characters, the sign counted, `width` clamped to `0..=1024`: `pad(5, 2)` is `"05"`, `pad(-5, 3)` is `"-05"`, `pad(123, 2)` is `"123"`. |
| `sys.format.truncate(text, max_chars [, ellipsis])` | `text` when it has at most `max_chars` characters (not bytes); otherwise its first `max_chars` minus the ellipsis's length characters, without the whitespace at their end, then `ellipsis` (`"…"` when omitted, `nil` or `()`; `""` cuts with no mark). `truncate("Isolated Web    Content", 16)` is `"Isolated Web…"`. When `max_chars` is no longer than the ellipsis, the result is the first `max_chars` characters of the ellipsis (`truncate("abcdef", 2, "...")` is `".."`), and `max_chars` below 0 reads as 0. |
| `sys.format.slug(text)` | `text` with every character outside `[A-Za-z0-9_-]` replaced by one `-`: `slug("special:magic")` is `"special-magic"`. |
| `sys.format.upper(text)` | `text` with every letter in capitals, accented and other non-ASCII ones too: `upper("répondre")` is `"RÉPONDRE"`, `upper("straße")` is `"STRASSE"`. Lua's `string.upper` changes ASCII letters only. |
| `sys.format.time(pattern [, unix])` | The time of the latest `signals.time` (the system's time before the first one), or the instant `unix` (whole seconds since the Unix epoch) in that same time zone, as the C `strftime` conversions `pattern` names, in the C locale; see below. |
| `sys.format.level(value, items)` | The item of the list `items` that stands for `value` on a 0 to 100 scale, whatever the item's type: with `n` items, the one at position `floor(value * n / 100)` counted from 0, the last one at 100. `value` is clamped to `0..=100` and `NaN` reads as 0; an empty list gives `nil` / `()`. `level(34, {"low", "mid", "high"})` is `"mid"`. |
| `sys.format.remark(fact, remark)` | `fact` followed by a dry remark while `[wording] remarks` is on, else `fact` unchanged; `remark` is a string or a list of strings, of which one is picked at each start and config reload, the same on every monitor. A `.` is added to a `fact` that ends in none of `.`, `!` and `?`: `remark("battery 12%.", "you knew.")` is `"battery 12%. you knew."`. |

`number` rounds as C's `printf("%.Nf")` does: the exact binary value is rounded and an exact tie goes to the even digit, so `number(0.25, 1)` is `"0.2"`, `number(2.5, 0)` is `"2"` and `number(62.5, 0)` is `"62"`. `NaN` and the infinities print as `NaN`, `inf` and `-inf`.

`sys.format.time(pattern)` writes the conversions of C's `strftime` that `pattern` names, with the same result in Lua and Rhai: `%a %A %b %B %c %C %d %D %e %F %g %G %h %H %I %j %k %l %m %M %n %p %P %r %R %s %S %t %T %u %U %V %w %W %x %X %y %Y %z %Z %%`, and the flags `-` (no padding), `_` (spaces), `0` (zeros) and `^` (upper case) after the `%`. Text that is not a conversion is kept as written. The built-in `clock` module's `format` and `vertical_format` options go through it.

In Rhai a script function named `bytes`, `number`, `pad`, `truncate`, `slug`, `upper`, `time`, `level` or `remark` with the same number of parameters is called instead of the one on `sys.format`: do not give a helper one of those names. A helper function cannot see `sys`, so pass it in from the callback (`fn price(sys, value) { sys.format.number(value, 2) }`).

**`sys.time`** does date arithmetic, the same in Lua and Rhai. Its names and rules are those of JavaScript's `Temporal.PlainDate`, in snake case, on the proleptic Gregorian calendar with ISO 8601 weeks. It writes no text: `sys.format.time` does that.

| Call | Result |
| --- | --- |
| `sys.time.today()` | The date of the latest `signals.time` (the system's date before the first one). |
| `sys.time.date(value)` | The date `value` names: a table or map with `year`, `month` and `day` (other keys are ignored, so a date can be passed back), or the local date, in the zone of `signals.time`, of the instant `value` in whole seconds since the Unix epoch. |
| `sys.time.add(date, duration)` | `date` moved by `duration`, a table or map of `years`, `months`, `weeks` and `days`, each optional and possibly negative. Years and months come first, keeping the day within the month (January 31 plus one month is the last day of February), then weeks and days. |
| `sys.time.days_between(from, to)` | The days from the date `from` to the date `to`, negative when `to` is earlier. |

`today`, `date` and `add` return a table (Lua) or a map (Rhai):

| Field | Meaning |
| --- | --- |
| `year`, `month`, `day` | The date, `month` from 1. |
| `day_of_week` | 1 for Monday to 7 for Sunday. |
| `day_of_year` | From 1. |
| `days_in_month`, `days_in_year` | The length of its month and of its year. |
| `in_leap_year` | `true` when its year has a February 29. |
| `week_of_year`, `year_of_week` | The ISO 8601 week, and the year that week belongs to, which differs from `year` for a few days around January 1. |

A bad value is a script error, never clamped: a value of the wrong type, a missing field, a day that does not exist (month 13, April 31), an unknown key in a duration, or a year outside 1 to 9999, given or computed. The message is the same in both engines (`sys.time.date: expected value.day to be from 1 to 30`). The limit on the years also holds for dates a script only passes through: the built-in calendar cannot draw January of year 1, nor, with `week_numbers`, December 9999.

```lua
local first = sys.time.date({ year = 2027, month = 2, day = 1 })
local blanks = first.day_of_week - 1 -- cells before the 1st in a grid that starts on Monday
local next_month = sys.time.add(first, { months = 1 })
```

In Rhai a script function named `today`, `date`, `add` or `days_between` with the same number of parameters is called instead of the one on `sys.time`: do not give a helper one of those names.

**`sys.popup.toggle(monitor)`, `close(monitor)`, `is_open(monitor)` and `any_open()`** keep which monitors a module shows its popup on, the same in Lua and Rhai. `monitor` is `ctx.monitor` of a callback or the monitor `render` receives; `nil` / `()` does nothing and reads as closed, and any other value is an error. The state is per module and keyed by monitor, and Cranky closes it when the popup is dismissed, before it calls `on_popup_dismiss`, so that callback is only needed for something else the script does on a dismissal. In Rhai, do not name a script function `toggle`, `close`, `is_open` or `any_open`: a call on `sys.popup` would reach it instead.

```lua
function toggle_popup(ctx)
	sys.popup.toggle(ctx.monitor)
end

-- in render(monitor):
if sys.popup.is_open(monitor) then node.popup = ui.popup({ content = ui.module({ name = "calendar" }) }) end
```

**`sys.store`** saves data that is still there after Cranky restarts, the same in Lua and Rhai, in `init`, `refresh`, `render` and callbacks.

```lua
local month = sys.store.get("month")  -- the value, or nil when nothing was saved
sys.store.set("month", 3)             -- saved; sys.store.set("month", nil) removes it
sys.store.delete("month")             -- removes it; a key that is not there is no error
```

```rhai
let month = sys.store.get("month");   // the value, or () when nothing was saved
sys.store.set("month", 3);            // sys.store.set("month", ()) removes it
sys.store.delete("month");
```

- **Whose data.** It belongs to the module's script name (`clock`): every copy of that module, on any surface, variant or embedding, reads and writes the same keys, and no module reaches another's. For a value per surface or per monitor, put `surface.name` or the monitor id in the key. Your own `clock` in `modules/` has the same name as the built-in one, and so the same data. A module whose name is not 1 to 64 of `A-Z`, `a-z`, `0-9`, `.`, `_` and `-`, or starts with `cranky.`, gets a script error from every call.
- **Values** are `nil` / `()`, booleans, integers, floats, text, lists and maps, and 1 stays apart from 1.0. `get` returns a copy: changing it saves nothing until you `set` it. A copy of the module is not told when another one changes a key; it reads the new value at its next call.
- **Lua tables.** A table whose keys are all whole numbers from 1 up is a list as long as the largest, its gaps saved as `nil`, so `{1, nil, 3}` and `{[5] = "x"}` come back as they were; an empty table is a list too. Any other table is a map, whose keys must be text. Lua drops trailing `nil`s by itself (`{1, nil}` is `{1}`), so they are not saved.
- **A refused call** is a script error that names the key and the reason, and changes nothing: a function or userdata, a number that is not finite, text that is not UTF-8, a map key that is not text, lists and maps nested over 16 deep, a key that is empty or over 128 bytes, or more than 64 KiB for everything the module saved.
- **Where it is.** One file per module, `$XDG_STATE_HOME/cranky/<instance>/data/<name>.json` (see [`observability.md`](observability.md)), in plain text: **do not save secrets**. No call waits for the disk: a change is written a second after the last one, within five seconds at most, and when Cranky stops. `cranky config check` saves nothing.
- **In Rhai**, do not name a script function `get`, `set` or `delete`: a call on `sys.store` would reach it instead.

Cranky does not know the shape of what a module saves. A module that changes it keeps a `version` key and upgrades in `init()`:

```lua
function init()
	if (sys.store.get("version") or 1) < 2 then
		local city = sys.store.get("city") -- version 1 saved one city
		sys.store.set("cities", city and { city } or {})
		sys.store.delete("city")
		sys.store.set("version", 2)
	end
end
```

```rhai
fn init() {
    let version = sys.store.get("version");
    if version == () || version < 2 {
        let city = sys.store.get("city"); // version 1 saved one city
        sys.store.set("cities", if city == () { [] } else { [city] });
        sys.store.delete("city");
        sys.store.set("version", 2);
    }
}
```

An `:edge()` that names no edge matches nothing and is logged. [`modules.md`](modules.md) lists the options each built-in module reads. The built-in `bar`, `clock`, `workspace`, `metrics`, `systray`, `mpris`, `battery` and `brightness` modules already lay themselves out for a left or right bar (the clock stacks its time, with a `vertical_format` option; mpris shows one play/pause icon; the battery and the brightness show their icon, with the percentage as a tooltip). The calendar only opens from the clock's popup, the metrics dashboard only from the metrics module's, and the `mpris_popup` only from the mpris module's.

## Recipes

Each recipe is a fragment of `config.toml`. Put the modules it uses in your `modules/` folder as usual and run `cranky config check`.

### A bottom bar

```toml
[surface.main]
anchor = "bottom"
height = 32
exclusive = true

[surface.main.options]
left = ["workspace"]
center = ["clock"]
right = ["metrics", "systray"]
```

### A top bar plus a left sidebar

Two bars on the same monitor, each with its own root and its own modules:

```toml
[surface.main]
height = 32
exclusive = true

[surface.main.options]
center = ["clock"]
right = ["metrics"]

[surface.side]
anchor = "left"
width = 56
exclusive = true
order = 1                 # reserve its space after the top bar

[surface.side.options]
left = ["workspace"]
right = ["systray"]
```

The side bar's slots stack as a column: `left` at the top, `right` at the bottom. With the corner shared by two exclusive bars, the lower `order` reserves first and owns it.

### A different size and edge on the laptop panel

```toml
[surface.main]
height = 32
exclusive = true

[[surface.main.rule]]
monitors = ["eDP-1"]
anchor = "bottom"
height = 40
```

Every other monitor keeps the top bar. To give the laptop panel a different root `module`, or content that follows the focus, use a second surface instead: set `monitors = ["!eDP-1"]` on `main` and declare a second one with `monitors = ["eDP-1"]`. A different slot list or different module options on some outputs need no second surface: see "Content per monitor".

### A panel toggled by a keybind

A panel that starts hidden, shown and hidden from Hyprland:

```toml
[surface.panel]
anchor = "right"
width = 320
layer = "overlay"
visible = false
keyboard = "exclusive"
dismiss = ["escape"]

[surface.panel.animation]
kind = "slide"
duration_ms = 180
```

```conf
# hyprland.conf
bind = SUPER, P, exec, cranky surface toggle panel
bind = SUPER SHIFT, P, exec, cranky surface toggle panel --monitor DP-1
```

Escape hides it again. Add `--instance <name>` or set `CRANKY_INSTANCE` if you run more than one cranky.

### A box in the middle of the screen

```toml
[surface.box]
module = "quick_actions"
anchor = "center"
width = 360
height = "auto"
layer = "overlay"
visible = false
dismiss = ["click_outside"]

[surface.box.animation]
kind = "slide_fade"
direction = "bottom"
```

`cranky surface toggle box` brings it up from below the screen and sends it back.

### A quick-settings drawer

`examples/drawer/` has a full worked drawer in Lua and in Rhai: a button in the top bar toggles an overlay bar on the right edge with `ui.action.surface` and `signals.surfaces`, The drawer leaves the keyboard with the focused window (no `keyboard` key, `dismiss = ["click_outside"]`), and a click on the desktop, its close button or the same button closes it, while the top bar keeps its clicks. Copy one of its two directories into your config directory; its README lists what each part shows.

### Quick-actions panel

The built-in `quick_actions` module is a ready-made panel for a drawer, and the built-in `drawer_toggle` module opens it from a bar, so nothing is copied:

```toml
[surface.main]
height = 40
exclusive = true

[surface.main.options]
left = ["workspace"]
center = ["clock"]
right = ["drawer_toggle"]

[surface.drawer]
module = "quick_actions"
anchor = "right"
width = "auto"
height = "fill"
margin = { top = 48, right = 8, bottom = 8, left = 0 }
layer = "overlay"
visible = false
dismiss = ["click_outside"]

[surface.drawer.animation]
kind = "slide_fade"
duration_ms = 180
easing = "ease_out"
```

The panel is 360 px wide and lists its sections from top to bottom. `sections` picks them and their order; this is the default:

```toml
[modules.quick_actions]
sections = ["calendar", "media", "volume", "brightness", "system", "notifications"]
notifications_limit = 3
```

| Section | What it shows | Hidden when |
| --- | --- | --- |
| `calendar` | the `calendar` with `size = "full"` | never |
| `media` | the `mpris_card` of the player | no MPRIS player is running |
| `volume` | a slider for the default output; a click on its icon mutes | no audio server or no output |
| `brightness` | a slider for the backlight of the monitor the panel is on | that monitor has none |
| `system` | the `metrics_card`, with the rows `[metrics]` enables | never |
| `notifications` | the `notifications_list`, with the newest `notifications_limit` entries (3) and `+N more` | Cranky is not receiving notifications (`[notifications] enabled` is not `true`, or another daemon has the name) |

Opening the panel marks every notification as read. Times are written as `[modules.notifications_list] time_format` says, the popup's and the panel's alike; its `limit` is the popup's alone, and the panel takes `notifications_limit` (a whole number from 1; anything else logs a warning and shows 3).

**The default panel does not fit a 720p screen.** With every section and three short notifications it is 789 px tall (626 px with none listed, more with long text), a drawer under a 40 px bar with the margins above has 664 px, and nothing scrolls, so the end of the list is cut off. To make it fit, list fewer sections: without `calendar` it is 575 px. A smaller `notifications_limit` alone is not enough: with `1` it is still 671 px.

A section left out of `sections` is not followed: its service is not started for the panel. An unknown name or a repeated one is skipped with a warning, and a value that is not a list shows the default sections. To add a section of your own, eject the script (`cranky module eject quick_actions`) and edit it.

`[modules.drawer_toggle]` takes `surface`, the surface it toggles (`"drawer"`), and `icon`. A `surface` that names no configured surface logs a warning and draws nothing. **If you copied `examples/drawer`**, your own `modules/drawer_toggle.lua` or `.rhai` keeps overriding the built-in, and it ignores `surface` and `icon`: delete or rename it to use the built-in.

### Notification toasts

The built-in `notification_toasts` module is the root of a surface of its own: it shows the surface while a notification is on screen as a toast and hides it when the last one goes. A new configuration has it. To add it to a configuration you already have:

```toml
[notifications]
enabled = true

[surface.toasts]
module = "notification_toasts"
anchor = "top_right"
width = 360
height = "auto"
margin = { top = 56, right = 8, bottom = 0, left = 0 }
layer = "overlay"
input = "drawn"
visible = false
```

`[notifications] enabled = true` is what makes Cranky receive notifications; the surface alone does not. If you use `dunst`, `mako` or `swaync`, stop it: Cranky waits while another daemon has the name, and takes over when it exits. The top margin is measured from the top of the screen, so raise it for a taller bar. Give the module a surface of its own: in a slot of a bar it would show and hide the bar.

A toast has the app's name (cut at 20 characters) and the arrival time in a heading band, then the title (up to 2 lines), the body (up to 3), a progress bar when the app sends one, and `x3` and the like for repeats. A left click runs its default action, or dismisses it when it has none; a right click dismisses it and removes it from the list. Low urgency has a dark band. A critical toast has a red band and outline and says `! URGENT`, comes first and stays until it is dismissed. Do not disturb shows only critical ones.

```toml
[modules.notification_toasts]
limit = 5            # how many show at once; a "+N more" line counts the ones waiting
follow = "arrival"   # "arrival", "stay" or "focus"
# time_format = "age"  # see "Notification times" in modules.md
```

A toast that waits behind `+N more` keeps its time, so it can run out unseen. The stack shows on the focused output, or on every output while none is known to be focused. When the focus moves while toasts show, `follow = "arrival"` moves the stack there with the next new notification, `"focus"` at once, and `"stay"` leaves it where it is until it is empty.

### Notification indicator and list

The built-in `notifications` module is a bar item that counts what you have not seen and opens the list; a new configuration has it. In one you already have, add it to a slot:

```toml
[surface.main.options]
right = ["metrics", "notifications", "systray"]
```

[`modules.md`](modules.md#notifications) says what it and `notifications_list` draw and their options.

## Moving from `[bar.<name>]`

`[bar.<name>]`, the table of 0.23.0 and older, is deprecated: it still loads into the same surfaces, the log warns once on each load and `cranky config check` notes each table, and **0.26.0 stops reading it**. The warning names `cranky config migrate`, which rewrites the tables for you. It prints the result and leaves the file alone; `--write` replaces the file:

```sh
cranky config migrate            # print the migrated config
cranky config migrate --write    # save <config>.bak, then replace the file
```

By hand:

| `[bar.<name>]` | `[surface.<name>]` |
| --- | --- |
| `edge = "top"`, `length = "fill"` | `anchor = "top"`, `width = "fill"`, `height = <size>` |
| `edge = "left"`, `length = "fill"` | `anchor = "left"`, `width = <size>`, `height = "fill"` |
| `length = 600`, `align = "end"` on `top` | `anchor = "top_right"`, `width = 600`, `height = <size>` |
| `exclusive` unset | `exclusive = true` (a bar's default; a surface's is `false`) |
| `dismiss = ["click_other_bar"]` | `dismiss = ["click_other_surface"]` |
| every other key, sub-table and rule | unchanged |

A corner whose shape gives another edge than the bar had (a bar thicker than it is long) also needs `edge`. A rule's `edge`, `size`, `length` and `align` move the same way.

`cranky config migrate` also renames the `bar` option of `drawer_toggle` to `surface` (in `[modules.drawer_toggle]` and in the module options of a surface or a rule; with both set, `bar` is removed with a note) and `click_other_bar` in `[surface.*]` tables. `anchor`, `width` and `height` are always written out. It does not rewrite your scripts.

A surface rule names `width` or `height` where a bar rule said `size` or `length`, and `anchor` where it said `edge` or `align`, so some mixes of rules cannot be said again: one rule that turns a bar to a side and another that changes its thickness, say. The command then writes nothing and names the bar and the rules, for you to rewrite by hand. It does not know whether two `monitors` patterns ever match the same output, so it may refuse a mix your monitors never produce.

`--write` saves `<config>.bak` first and replaces the file atomically (`--force` overwrites an older backup). Comments and the order of the other keys are kept. It fails and writes nothing for a file that is not TOML, one that does not load, or a result that would not behave as the file does. A file with nothing old in it is left alone. The `.bak` file is the way back: an older cranky does not read `[surface.*]` and so would draw no bar of yours, so to return to it, restore `<config>.bak`.

## Migrating from `[root]`

`[root]`, the single-bar table of older versions, is no longer read: a config with one fails to load (and `cranky config check` reports it) with an error that names `cranky config migrate`. `[surface.main]` replaces it. Moving over:

| `[root]` | `[surface.main]` |
| --- | --- |
| `name` | `module` |
| `height` | `height`, with `anchor = "top"`, `width = "fill"` and `exclusive = true` |
| `margin` | `margin` |
| `[root.unfocused]` | a `[[surface.main.rule]]` with `focused = false` |
| every other key (`left`, `center`, `right`, ...) | `[surface.main.options]` |

`cranky config migrate` does it for you, as above. It also renames the popup's removed `embed` key to `paint` (in `[popup]`, `[bar.<name>.popup]` and the popup of a rule, in any form the table is written), and refuses a popup table that sets both. A file with `[root]` beside `[bar.*]` or `[surface.*]` is refused, since it cannot tell which one wins.

## Known limits

- **The click that dismisses a bar is consumed** (`click_outside`): a client cannot pass a click on, so the window or the desktop under the bar never gets it. A press on another Cranky bar (`top` or `overlay`) is not one: it reaches that bar.
- **A surface of another program above the backdrop** keeps its clicks and does not dismiss the bar: layer-shell does not define the stacking inside one layer, so a program mapped after the bar on the same layer or on a higher one sits above the backdrop. The backdrop of a bar on `overlay` is on `top`, under the bars, so it also does not catch a press on a surface of another program on `overlay`, or on `top` and mapped after Cranky: those presses do not dismiss, and Escape and the toggle still do.
- **A click on a fullscreen window depends on the compositor** (`click_outside` on a bar on `overlay`): on sway the backdrop, now on `top`, receives nothing over a fullscreen window, so the click does not dismiss the bar; on Hyprland 0.57.2 it still dismisses it. Escape and the toggle close the bar on both.
- **The backdrop goes under the bars by creation order**, which layer-shell does not define; it was measured on sway 1.12 and Hyprland 0.57.2. On a compositor that stacks it above a bar, a press on that bar dismisses as before. A Cranky bar on `bottom` or `background` is always under it.
- **An open popup holds the keyboard on Hyprland** until it closes, also when its bar has `keyboard = "none"`: the popup takes a grab, which is what lets a click outside it close it.
- **Stacking inside one layer** is the compositor's choice; only `layer` is guaranteed.
- **Popups embedding modules as subsurfaces** (`paint = "subsurface"`) do not render live on Hyprland 0.56.2 and older; keep `composite`.
- **A slide toward a side an exclusive surface does not touch** starts from where the surface would be on an empty output: where other surfaces reserve space beside it, it jumps by that much as the slide starts.
- **`"auto"`** follows the content and stops after 8 resizes in a row if the content keeps answering the bar's size with another; a warning is logged.
