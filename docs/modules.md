# Built-in modules

Each built-in module is a script in `assets/modules/` (Lua and Rhai, the same behaviour in both). A module reads its options from `[modules.<name>]` in `config.toml`, or from `[surface.<name>.modules.<name>]` for one surface (see [`bars.md`](bars.md)); a key a module does not read is ignored, so this page lists every one that does. A value of the wrong type is kept at its default only where the table says it is checked.

Every script defines the four functions the runtime calls, `init()`, `metadata()`, `refresh()` and `render(monitor)` (the `bar` and the popup modules too); the "Functions" column lists the others, which a click, a scroll, a slider or a popup dismissal calls as `fn(ctx, ...)` (see "Callback context" in [`bars.md`](bars.md)).

| Module | Options (default) | Signals | Functions |
| --- | --- | --- | --- |
| `bar` | `left`, `center`, `right`: lists of module names (`[]`); they are the bar's `options`, not `[modules.bar]` | none | none |
| `workspace` | none | `hyprland` | none |
| `clock` | `format` (`"%H:%M"`), `vertical_format` (`"%H\n%M"`), `date_format` (`"%a %d %b"`) and `vertical_date_format` (`"%a\n%d"`): the date after the time, drawn in capitals, `""` hides it; `on_click`: a shell command that replaces the popup toggle (unset) | `time` | `toggle_popup` |
| `calendar` | `first_day_of_week`: `"sunday"` or `"monday"` (`"sunday"`); `week_numbers` (`false`); `size`: `"compact"` or `"full"` (`"compact"`); checked at `init` (a bad one keeps its default and logs a warning) | `time` | `prev_month`, `next_month`, `reset_today` |
| `systray` | `show_icons` (`true`), `show_titles` (`true`), `max_items` (`6`), `empty_label` (`"no tray items"`) | `systray` | none |
| `metrics` | `cpu`, `memory`, `swap`, `disk`, `network`, `temperature`: `false` hides that metric even when `[metrics]` enables it (shown) | `metrics`, `processes` | `toggle_popup`, `on_popup_dismiss` |
| `metrics_card` | `cpu`, `memory`, `swap`, `disk`, `temperature`: `false` hides that row (shown); `temperature_max`: a number above 0, the scale of the temperature tile in the unit of `[metrics] temperature`: warning from 50% of it and critical from 80% (unset: warning from 70 and critical from 85 °C, 158 and 185 °F), checked at `init` (a bad one keeps the default and logs a warning) | `metrics` | none |
| `metrics_popup` | none (the process list size and order are `process_limit` and `process_sort` of `[metrics]`) | `metrics` | `toggle_sort` |
| `mpris` | none | `mpris` | `toggle_popup`, `on_popup_dismiss`, `cycle_prev`, `cycle_next` |
| `mpris_popup` | `player`: the bus name it shows; set by `mpris`, not by you | `mpris` | `seek_to`, `volume_to` |
| `mpris_card` | none | `mpris`, `bars` | `seek_to`, `cycle_prev`, `cycle_next` |
| `battery` | `low` (`20`) and `critical` (`10`): percentages from 0 to 100 with `critical <= low`, checked at `init` (a bad one keeps its default and logs a warning); `show_percentage` (`true`) | `battery` | `toggle_popup`, `on_popup_dismiss` |
| `quick_actions` | `sections`: list of `"calendar"`, `"media"`, `"volume"`, `"brightness"`, `"system"`, `"notifications"` (all six, in this order); `notifications_limit` (3): the entries of the notifications section; both checked at `init` (see "Quick-actions panel" in [`bars.md`](bars.md)) | `mpris`, `audio`, `brightness`, `notifications`, for the sections listed | `mute_clicked`, `volume_changed`, `brightness_changed` |
| `notification_toasts` | `limit` (5): the toasts shown at once; `follow` (`"arrival"`): `"arrival"`, `"stay"` or `"focus"`, when the stack moves to the focused output; `time_format`: how each time is written (see "Notification times"); checked at `init` (see "Notification toasts" in [`bars.md`](bars.md)) | `notifications`, `surfaces`, `hyprland`, `time` | none |
| `notifications` | none | `notifications` | `toggle_popup` |
| `notifications_list` | `limit` (5): the entries shown at once; `time_format` (see "Notification times"); `host`: set by `notifications`, not by you | `notifications`, `time`, `surfaces` outside the popup | none |
| `drawer_toggle` | `surface`: the surface it shows and hides (`"drawer"`; `bar` is its deprecated spelling); `icon` (unset: the cog, `embedded:cog.svg`, and `embedded:cog-pressed.svg` while pressed), a glyph drawn instead of the cog: only its first character is drawn; checked at `init` | `surfaces` | none |
| `brightness` | `step`: percent per step, above 0 and at most 100 (`5`), checked at `init`; `show_percentage` (`true`) | `brightness` | `toggle_popup`, `on_popup_dismiss`, `step_up`, `step_down`, `scrolled`, `popup_up`, `popup_down`, `popup_slider` |
| `volume` | `device`: `"sink"` (output) or `"source"` (input) (`"sink"`); `step`: percent per step, from 1 to 100 (`5`); `show_percentage` (`true`); all checked at `init` (a bad one keeps its default and logs a warning) | `audio` | `toggle_device_mute`, `step_up`, `step_down`, `scrolled` |

## Notifications

`notifications` is the bar item: a bell, the unread count beside it (under it in a vertical bar), with `!` before it when an unread one is critical, and a crossed bell while do not disturb is on. A left click opens the list in a popup, a right click toggles do not disturb, which Cranky remembers across restarts. While the popup is open everything counts as read.

`notifications_list` is that list, a module of its own that any surface can place: one card, `NOTIFICATIONS` with `DND` and `CLEAR` over one row for each of the newest `limit` entries and `+N more` for the rest. A left click on an entry runs its default action, and does nothing when it has none; the `✕` of an entry, or a right click on it, dismisses it. A list on a surface marks entries read while that surface shows.

An entry of the list, and a toast, shows the picture its app sent left of the title and the text (64 px, proportions kept). The app's icon is small before the app name when there is a picture too, and takes the large place when there is none. An entry with neither looks as it did.

An entry of the list, and a toast, draws the actions its app sent as buttons: the first three, in the app's order, leaving out the one keyed `default` and any with an empty label, then `+N` for how many more there are. A left click on a button runs its action; a right click still dismisses. A label is written in capitals on one line and cut with `…`. An entry with a default action is lighter while the pointer is on it.

Both, and `notification_toasts`, draw nothing while Cranky is not receiving notifications: when `[notifications] enabled` is not `true`, or while another daemon has the name. To hand it over to Cranky, set `enabled = true` and stop the other daemon (`systemctl --user disable --now dunst`, `mako` or `swaync`, or remove it from your compositor's startup); Cranky takes the name over as soon as it is free.

### Notification times

`time_format` of `notification_toasts` and `notifications_list` is `"age"` (`now`, `5m`, `2h`, `3d`), a `strftime` pattern, or a list of rules, the first that matches winning:

```toml
[modules.notifications_list]
time_format = [
  { under = "1h", format = "age" },       # younger than an hour (s, m, h or d)
  { days = 0, format = "%H:%M" },         # arrived today
  { days = 6, format = "%a %H:%M" },      # at most 6 calendar days ago
  { format = "%d/%m" },
]
```

A rule with both `under` and `days` needs both, one with neither always matches. What no rule matches is written as by default: `%H:%M` today, `yesterday %H:%M`, then `%d/%m`. A value or rule that is not one of these logs a warning and is left out.

## Wording

Built-in texts say the fact and, at most, one dry remark. `[wording] remarks = false` in `config.toml` leaves the fact alone; it is on by default, applies to every bar and needs no restart. A script writes such a text with `sys.format.remark` (see [`bars.md`](bars.md)).

Outside the module scripts the switch covers:

- the error drawn in place of a module that failed;
- on the command line, a failed command, a `config check` with no problem, a `config migrate` with nothing to do, and the line naming a crash report.

On the command line the remark is a line of its own on stderr, written only when stderr is a terminal and never with `--json`, so output a program reads does not change. The logs have no remarks.

## Notes

- **`calendar`**: `week_numbers = true` adds a column of ISO 8601 week numbers, each the week of its row's Thursday, whatever `first_day_of_week` is. The calendar is a card whose heading band holds the month, which goes back to today on a click, and the chips that page it. `size = "full"` adds a `today` chip for a panel. String values ignore case. `[modules.calendar]` applies to every embed of the calendar, the clock popup's included.
- **`quick_actions`**: the root of a drawer bar, not a bar entry. It draws its own volume and brightness rows (`VOLUME` and `BRIGHTNESS` cards, the value without `%` and `off` while muted) and embeds `mpris_card`, `metrics_card`, `calendar` (`size = "full"`, whatever `[modules.calendar]` says) and `notifications_list` (`limit` from `notifications_limit`, whatever `[modules.notifications_list]` says), each as the instance `quick_actions`. `brightness_changed` takes the monitor's name after `ctx`.
- **`workspace`**: a horizontal bar shows each workspace's name; a vertical one its first character, or the whole number of a numbered one.
- **`systray`**: a vertical bar hides the titles; with `show_icons = false` it shows each title's first character. With no item it shows `–`, or the first character of an `empty_label` of your own.
- **`drawer_toggle`**: painted pressed while its bar shows on the output of the button.
- **`brightness`**: an icon plate and the level with no `%`, beside it in a horizontal bar and under it in a vertical one, where the tooltip says it in words. Scrolling over the item steps by `step` (one step per 15 units scrolled) and a left click opens the popup; there are no `-` and `+` areas, though `step_up` and `step_down` remain. The popup is one grid (`.popup`) with a name plate (`.name`, at least 72px wide), `-`, a slider, `+` and the level for each monitor. `popup_up`, `popup_down` and `popup_slider` take the monitor's name after `ctx`.
- **`battery`**: an icon plate and the charge with no `%`, beside it in a horizontal bar and under it in a vertical one, where the tooltip says it in words. The item takes `charging`, `warning` (at `low`), `critical` or `normal` as a class; a critical one is a whole `--danger` block. A left click opens the popup, one grid (`.popup`) of a label (`.key`, at least 64px wide) and its `.value` for the state, the time left, the power, the health and, with several batteries, each of them.
- **`volume`**: an icon plate and the level with no `%`, beside it in a horizontal bar and under it in a vertical one. A left click toggles mute, a middle or right click does nothing, and scrolling steps by `step` (one step per 15 units scrolled); there are no `-` and `+` areas, though `step_up` and `step_down` remain. The icon follows the level by thirds of the range up to 100%, and the level is the one the server reports, so it can be over 100, when the plate takes `warning`; a source has a microphone icon at any level. Muted, the plate and the text (`.value`, reading `off`) get the class `muted`. The tooltip is the device's description (`.title`) and the level, or `muted.`, with a remark while remarks are on. With no server, or no device of that kind, it draws an empty `.container`.
- **`metrics`**: each reading is an `.item` holding a `.label` plate and its `.value` text; a usage is written as a whole percentage with no `%` (with `cpu = "percentage_nproc"` the CPU one is the sum over the cores, so it can pass 100). The item takes `warning` from 50% of its share and `critical` from 80%, and the temperature from 70 and 85 °C (158 and 185 °F). A vertical bar writes its text readings in at most four characters (`6G`, `1.0T`, `55°`), with each network arrow on a line above its rate, and the popup has the full ones. A metric shows only when `[metrics]` enables it (`disk`, `network` and `temperature` are off unless set there) and its key here is not `false`.
- **`metrics_card`**: a card with a `SYSTEM` band over one tile per reading, its label over its value, for a drawer or a popup. A tile shows only when `[metrics]` has its reading: temperature and disk are off unless set there, so a default config shows three tiles (two without swap). The disk tile is the mount of `[metrics] disk_mount`. In `absolute` mode a tile writes the used bytes, in the small size; hover RAM, SWP or DSK for used of total (from 80% the RAM one adds its remark). From 50% the label turns to the warning colour, and from 80% the whole tile to the critical one; the temperature follows `temperature_max`.
- **`clock`**: with `on_click` set, a click runs the command and the calendar popup no longer opens from the clock.
- **`mpris_card`**: the media card of a panel, to be embedded with `ui.module("mpris_card")`; it is not a bar entry. It picks a player by itself (per monitor: the one picked with its arrows, shown with two players or more, else the active one, else the first; see "The active media player" in [`bars.md`](bars.md)), with its own choice independent of `mpris`. It is a card: a `NOW PLAYING` band with the player's name, then a 64 px cover (a music glyph in a box of that size when the player publishes none, and while it loads or after it failed) beside the title and artist (`unknown track` and `unknown artist` without them) with previous, play/pause and next under them, then the elapsed and total time around a seek slider that seeks on release or on a scroll. Names are cut at 30 characters; previous and next are dimmed when the player refuses them. A track that cannot be seeked (a stream) shows only the elapsed time. With no player it draws an empty `.root`. It asks for the playback position while the bar holding it is visible on some output (while the bars are unknown, while there is a player).
- **`mpris`**: it shows, per monitor, the player picked with its arrows, else the active one (see "The active media player" in [`bars.md`](bars.md)). In a horizontal bar, blocks for previous, play/pause (`.button.primary`) and next, with the cycle buttons around them when there are two players or more, then the track (`.track-info`, cut at 30 characters, also `.paused` while the player is not playing). A vertical bar has the play/pause block alone, with the track as its tooltip and a right click for the popup. The tooltips of the track (title, artist, and `playing on <player>.`, `paused on` or `stopped on`) and of the buttons carry a remark while remarks are on; a track with no title is `unknown track`.
- **`mpris` and `mpris_popup`**: the popup is one `mpris_popup` instance per player, with previous, play/pause and next beside the cover (previous and next disabled when the player refuses them), a seek row and a volume row that reads `off` when the player cannot set it. A seek or a volume change shows at once, in the popup and in `mpris_card`, and gives way to what the player reports (see "The position and volume asked for show at once" in [`bars.md`](bars.md)). The popup's cover has the same placeholder as the card's (`.cover.placeholder` and `.glyph` in the module's style sheet).

## Saved data

What a module saves with `sys.store` is in the `data/` folder of the instance's state directory (`cranky config paths` prints it, usually `~/.local/state/cranky/default/`), one file per owner: `<owner>.json`, where the owner is the module's script name, or `cranky.notifications` for do not disturb. The files are plain text, so do not save secrets in them. Nothing there is deleted by itself, not even when a module is removed from the config. A file Cranky could not read is kept beside it as `<owner>.json.bad`.

`cranky store list` lists the files with their size and whether each is `saved` or `bad, kept aside`; `--json` prints `{"files":[{"owner":…,"bytes":…,"bad":…}]}` on one line. It reads the folder itself, and a running bar writes a change up to 5 seconds later, so the list can be that far behind it.

`cranky store clear <owner>…` deletes what those owners saved, `.bad` and unfinished files included, and `cranky store clear --all` does so for every owner with something saved. A running bar is asked to do it: it also empties the data it holds in memory and reloads the modules of the named owners (with `--all`, of the cleared ones), and do not disturb turns off at once. With no bar running, the command deletes the files itself. It prints each cleared owner on a line of its own; an owner with nothing saved is not an error. A file that cannot be deleted does not stop the others: the command names it and exits 1. Both commands take `--instance`.

## Sharing code between modules

There are two ways to share, for two kinds of code:

- **A rule about a value** (which item of a list stands for a percentage, how a number is written) is built into cranky and is the same call in Lua and Rhai: `sys.format` (see [`bars.md`](bars.md)). `sys.format.level(value, items)` picks the item of a list for a value from 0 to 100, which is how `brightness` and `volume` pick their glyph.
- **Script code** (a node builder, a text built from a script's values) goes in a **library**, a script file a module imports.

### Libraries

A library is `<name>.lua` or `<name>.rhai`, looked up in this order, the first that exists winning: `lib/` of your config directory (`~/.config/cranky/lib/` by default), `lib/` of `--assets-dir`, then the binary. A script names it without folder or extension, and only finds libraries of its own language:

```lua
local option_text = require("options")
sys.log.warn(option_text.rejected("mine", "step", 0, "a number above 0", 5))
```

```rhai
import "options" as options;

fn init() {
    sys.log.warn(options::rejected("mine", "step", 0, "a number above 0", 5));
}
```

A Lua library returns a table of its functions; a Rhai library just defines them. A library may import another one. In Lua, `require` still finds what it found before when no cranky library has the name, so a library named like a system Lua module hides it; Rhai's `import` likewise still finds script files. A library that nowhere has fails the importing module with the engine's error naming it, and `cranky config check` reports it. In Rhai, libraries that import each other are an error.

A Rhai library function cannot see the script's `ui`, `sys` or `config`: pass it what it needs (`fn card(ui, children)`).

Editing a library reloads the modules that imported it, and no other. This holds wherever the import is: at the top of the file or inside a function that runs later.

`cranky lib list` shows each library in each language, where it loads from and its path (`--json` for scripts). `cranky lib eject <name>… | --all [--engine lua|rhai] [--force]` copies builtin libraries into your `lib/`. `cranky module eject` does not copy them: an ejected module keeps using the built-in library until you eject that too.

The built-in libraries are below. In Rhai each function also takes `sys` or `ui` first, as the table shows.

| Library | Lua | Rhai | What it does |
| --- | --- | --- | --- |
| `options` | `rejected(module_name, name, value, wanted, kept)` | the same | returns `<module>: option <name> = <value> is not <wanted>; keeping <kept>`; the module logs it itself |
| `icons` | `volume(device, muted, level)` | `volume(sys, device, muted, level)` | the glyph of the `"sink"` or `"source"` device at a volume in percent: its muted one when `muted`, else by thirds of the range for a sink, one microphone glyph for a source |
| `icons` | `brightness(percent)` | `brightness(sys, percent)` | the glyph of a backlight, by thirds of the range |
| `entry` | `settings(module, options)`, `default_action(item)`, `band(item, time, extra)`, `content(item)` | `settings(module, options)`, `default_action(item)`, `band(ui, sys, item, time, extra)`, `content(ui, sys, item)` | what the notification modules share: their `limit` and `time_format`, and the band and the body, buttons included, of one notification |
| `when` | `rules(value)`, `label(rules, unix, now)` | `rules(value)`, `label(sys, rules, unix, now)` | the rules of a `time_format` and the text of an instant under them |
| `parts` | `band(title, trailing, lead)` | `band(ui, title)`, `band(ui, title, trailing)`, `band(ui, title, trailing, lead)` | a `.band` with `title` (`.title`) and, when given, the nodes of `trailing` on its right (`.trailing`) and the node `lead` before the title (both in a `.lead`) |
| `parts` | `card(band, children)` | `card(ui, band, children)` | a `.card.banded` holding `band` over a `.body` of `children` |
| `parts` | `icon_plate(class, glyph, on_click)` | `icon_plate(ui, class, glyph, on_click)` | an `.icon` around `glyph`, with the classes of `class` (`""` for none) and the left click `on_click`, which may be left out in Lua and is `()` for none in Rhai |
| `sliders` | `row(title, icon, slider, value)` | `row(ui, title, icon, slider, value)` | a card with `title` and `value` in its band over a `.row` of `icon` and `slider` |
| `sliders` | `control(value, min, on_change, state)` | `control(ui, value, min, on_change)`, `control(ui, value, min, on_change, state)` | a `.slider` from `min` to 100 in steps of 1, calling the action `on_change`; `state`, such as `"muted"`, is one more class |

`volume`, `brightness`, `notifications` and `quick_actions` draw their glyphs with `icons`, and `quick_actions` its rows with `sliders` and `parts`. `parts` and `sliders` declare the sheets that draw them, so a module that imports one lists none of those (see below).

### The style sheets of a library

A library declares the sheets that draw what it builds with a `metadata()` of the same shape as a module's: a function of the table a Lua library returns, or a `fn metadata()` of a Rhai library. Only `styles` is read from it, once, when the library loads, and it names sheets of `styles/`, not CSS.

```lua
local gauge = {}

function gauge.metadata()
	return { styles = { "gauge" } }
end

return gauge
```

```rhai
fn metadata() {
    #{ styles: ["gauge"] }
}
```

A module that imports the library gets the sheet without listing it. The order, later sheets winning, is `base`, then the sheets of its libraries, then the module's own list. A library that another one imports comes before that one, and two libraries beside each other come in the order they are imported. Each sheet loads once, and one the module lists too stays where the module put it. A module that lists none still gets the sheet named after it. A library first imported after `init()` restyles the module without reloading it, so the script keeps what it holds. A sheet no place has is warned of and skipped, and `cranky config check` names the library that declared it; the check only sees the libraries a module imports by the end of `init()`.

### Shared style sheets

A module opts in by importing the library that declares a shared sheet, or by listing the sheet before its own, and keeps in its own only what differs, since a later sheet wins:

| Sheet | What it draws |
| --- | --- |
| `card` | `.card`, a box on `--surface-card` that pads its content; `.card.banded`, with a `.band` (title left, `.trailing` right) over a padded `.body`; a 2 px accent border on `.card:focus`, whose room a card that is not the top of its tree keeps at rest |
| `parts` | `.label` (a label plate, on a text) with `.warning`, `.critical` and `.bone`; `.icon` (an icon plate, around a glyph) with `.muted`, `.ok`, `.warning` and `.critical`; `.button` (around a glyph) with `.primary`, `.disabled` and `.text` (around a word, as wide as it); `.chip` (on a text); `progress` with `.warning` and `.critical`; `.frame`, the frame of a popup or panel |
| `slider` | the `.row` of `sliders.row` and its `.slider`, with `.muted` and `.disabled` |

`parts` declares `card` and `parts`, and `sliders` declares `slider`. A card built by `parts` is drawn by `card` and `parts`; a slider row by `card`, `parts` and `slider`. An `.icon`, a `.button` and a `.band` colour the `text` inside them, so a `text { }` rule of your own sheet does not reach it. The tooltip (`.tooltip`, its naming line `.title`) and the module error are in `base.css`, so every module has them.

```lua
function metadata()
	-- Draws its own card, importing no library that would bring the sheets.
	return { styles = { "card", "parts", "mine" } }
end
```
