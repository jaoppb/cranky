# Changelog

All notable changes to Cranky are recorded here, newest first. The format follows [Keep a Changelog 1.1.0](https://keepachangelog.com/en/1.1.0/) and the project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

Entries are written by hand and list only what a user or a script author sees; a breaking change starts with **Breaking:**. A pull request adds its entry under `## [Unreleased]`; "Pull requests" in [`CONTRIBUTING.md`](CONTRIBUTING.md) says when. The sections for 0.14.0 and earlier were written after the fact from the git history, so they are a summary; the [GitHub releases](https://github.com/jaoppb/cranky/releases) have the generated notes.

## [Unreleased]

### Added

- `overflow-y: scroll`, `auto` or `hidden` on a `ui.flex` or `ui.grid` clips its content to the box, and the mouse wheel or a touchpad scrolls it without running the script. No scroll bar is drawn yet, and a `ui.module` inside such a box draws nothing. See "Scrolling boxes" in [`docs/bars.md`](docs/bars.md) (#732).
- `sys.time.today`, `date`, `add` and `days_between` give a Lua or a Rhai module date arithmetic, with the names and rules of JavaScript's `Temporal.PlainDate`. The built-in calendar and the `when` library use them. See "Script API" in [`docs/bars.md`](docs/bars.md) (#460).
- `cranky store list` shows what modules have saved and `cranky store clear <owner>…|--all` deletes it, with or without a running bar. See "Saved data" in [`docs/modules.md`](docs/modules.md) (#780).
- `sys.store.get`, `set` and `delete` let a Lua or a Rhai module save data that is still there after a restart. See "Script API" in [`docs/bars.md`](docs/bars.md) (#778).
- A library can declare the style sheets that draw what it builds, with `metadata()` returning `styles` as a module's does, and a module that imports it gets them without listing them. `parts` brings `card` and `parts`, and `sliders` brings `slider`. A copy of `parts` or `sliders` you ejected before this declares nothing, and built-in modules that import it lose those sheets: eject it again (`cranky lib eject parts sliders --force` replaces your copy, edits included). See "The style sheets of a library" in [`docs/modules.md`](docs/modules.md) (#556).
- Style sheets can give each side of a box its own border (`border-top`, `border-right`, `border-bottom`, `border-left` and their `-width` and `-color` longhands), with diagonal corners between sides that differ, and take `box-sizing: content-box`. The default stays `border-box`. See "CSS borders and `box-sizing`" in [`docs/bars.md`](docs/bars.md) (#770).
- Scripts can draw the menu a tray item publishes over `com.canonical.dbusmenu`: the `"Menu"` action of `ui.action.systray`, the `systray_menu` subscription and `signals.systray_menu`, `ui.action.systray_menu` and `sys.systray.close_menu()`. No built-in module draws it yet. See "Tray menus" in [`docs/bars.md`](docs/bars.md) (#665).
- The `[images]` table of `config.toml` sets the limits of pictures: `max_side` (512), `max_source_mib` (16) and `cache_entries` (32). A reload applies them. See "Picture limits" in [`docs/bars.md`](docs/bars.md) (#468).
- The `[mpris]` table of `config.toml` chooses the active media player: `priority`, `on_pause`, `preferred` and `preferred_mode`. See "The active media player" in [`docs/bars.md`](docs/bars.md) (#547).

### Changed

- Style sheets take `background-clip: padding-box` (#770).
- A surface on an edge whose top element is `box-sizing: content-box` grows by that element's padding and border across the edge, without reserving more space (#770).
- Do not disturb is remembered across restarts, so one left on is still on after a reboot (#779).
- **Breaking:** `border-width` and `border-color` with more than one value now set each side by its own, as CSS does; before, the first value set all four sides (#770).
- With no player picked, the active media player is now a playing one before a paused one before a stopped one, instead of the first one found, and it moves when the playing player changes. `signals.mpris.active_player` and the built-in media modules follow. `priority = "discovery"` in `[mpris]` keeps the first one found (#547).

### Fixed

- An `auto` bar or surface whose content grows or shrinks no longer shows its old picture stretched or squeezed while it resizes: it keeps its size until the new content is painted, at most 250 ms, and changes both at once (#768).
- The bar's content no longer moves when its monitor gains or loses the focus. The ring around the focused bar is now a 2px rule outside it, on the side facing the windows, which takes no reserved space; a `bar.css` of your own that keeps the old ring still moves. Clicking a card or a word button no longer moves it either (#770).
- Showing more `ui.image` sources at once than the cache keeps no longer makes them evict and load each other without end; a picture a module shows is never dropped (#468).
- The seek slider of the media modules no longer jumps back after a seek. A position or volume asked of a player shows at once in `signals.mpris` and gives way to the player's report, or after two seconds; a seek made in the player (`Seeked`) shows without waiting for the next read; and a released or scrolled slider, any of them, keeps its value until the next refresh, so wheel steps add up (#602).
- A scroll made right after the pointer enters a surface, before it moves, is no longer ignored: it reaches the slider, `on_scroll` handler or scrolling box under the pointer (#809).
- Editing a library reloads a module that first imports it after `init()` too: a `require` in Lua or an `import` in Rhai inside a function, one that failed included (#555).
- A hidden bar or surface is shown only once its content is measured, so an `auto` one appears at its size instead of at the one it had before and then growing. The same holds for an `auto` one at start-up, after a reload and on a new output. Scripts and `cranky surface` subscribers read it as hidden until then, at most 250 ms, and its transition in starts once it is on screen: an animated surface now slides or fades in at start-up, after a config reload and on a new output too (#759).
- In Rhai, `set` with a number on an ordinary map stores it; before, `map.set("a", 2)` did nothing (#778).

### Security

- zbus is updated to 6.12.0, which fixes [RUSTSEC-2026-0740](https://rustsec.org/advisories/RUSTSEC-2026-0740), where one message could cut Cranky off from D-Bus or use up its memory, and [RUSTSEC-2026-0752](https://rustsec.org/advisories/RUSTSEC-2026-0752), where a deadlock could stop its D-Bus services from answering calls (#803).

## [0.24.0] - 2026-12-28

### Added

- `cranky notifications invoke [<id> [<key>]]` runs an action of a notification, for key bindings and scripts, as `dunstctl action`: the default one without a key, and of the notification `dismiss` would take without an id. Cranky asks for an activation token for it too, but Hyprland 0.57 raises no window for an action no click led to (#749).
- Notification toasts and the list show pictures: the content picture (`image-data`, `image-path`) left of the text, with the app's icon (`app_icon`, `desktop-entry`) small before its name, or the icon alone in the large place. A picture is read only from pixels the app sends, a regular file or an icon theme, within limits on size; `icon-static` is advertised. Items of `signals.notifications` gain `image` and `icon`, sources for `ui.image`, and the `parts` library's `band` takes a `lead` node before the title (#674).
- An app can raise its window when its notification is acted on: with the action of a click or of a script, Cranky sends an activation token (`ActivationToken`) it got from the compositor. On Hyprland this needs `misc:focus_on_activate` on: [`docs/bars.md`](docs/bars.md) says how (#748).
- Notification toasts and the list draw the actions an app sent as buttons (three, then `+N`), and an entry with a default action is lighter under the pointer. The libraries' `entry.content` takes `sys` in Rhai, as `content(ui, sys, item)` (#747).
- `sys.format.upper(text)`, in Lua and Rhai, writes every letter in capitals, accented ones too (#747).
- Apps' notification actions work: a left click on a toast or on a row of the list runs the notification's default action (a toast without one is still dismissed, and a right click always dismisses), `ui.action.notifications("invoke", id, key?)` and `sys.notifications.invoke(id, key?)` run any action, the `resident` hint keeps a notification after its action, and `actions` is advertised (#673).
- The `quick_actions` panel has a `notifications` section, last in the default `sections`: the notification list with the newest 3 entries (`notifications_limit`), left out while Cranky is not receiving notifications. A configuration that lists `sections` adds `"notifications"` to it. With every section the default panel no longer fits a 720p screen: [`docs/bars.md`](docs/bars.md) says how to make it fit (#672).
- The built-in `notifications` module, a bar item with the unread count, a do-not-disturb mark and a popup with the list, and `notifications_list`, the list as a module of its own, with do not disturb, clear-all and dismiss. The default `config.toml` has the item in its bar; an existing configuration adds `"notifications"` to a slot (#671).
- `time_format`, an option of `notification_toasts` and `notifications_list`: `"age"`, a `strftime` pattern or a list of rules by age and day. By default a time is the hour today, `yesterday HH:MM`, then `dd/mm`. The builtin libraries `when` and `entry` hold what the two share (#671).
- `sys.format.time(pattern, unix)` writes a given instant, and `signals.notifications.urgent` counts the unread critical entries (#671).
- `cranky notifications`, for key bindings and scripts, as `dunstctl` and `makoctl`: `dnd on|off|toggle|status`, `dismiss [<id>]`, `clear` and `list [--json]`. Bind `cranky notifications dnd toggle` where you had `dunstctl set-paused toggle`. Each exits 1 with the reason while Cranky is not receiving notifications (#677).
- Notification toasts: the built-in `notification_toasts` module, the root of a `[surface.toasts]`, shows the newest notifications (5 by default, critical ones first, with `limit`), dismisses one on a right click and follows the focused monitor as `follow` says. The default `config.toml` now has that surface and `[notifications] enabled = true`, **so Cranky receives notifications if you run without a configuration of your own**; stop `dunst`, `mako` or `swaync`, or set `enabled = false`. An existing configuration is unchanged: [`docs/bars.md`](docs/bars.md) has the block to add (#670).
- `cranky surface show|hide|toggle`, and in Lua and Rhai the `surface` global (`name`, `anchor`, `orientation`, and the `width` and `height` it has on screen), `config.surfaces`, `signals.surfaces`, `sys.surface` and `ui.action.surface`. The control socket takes `surface.hide|show|toggle`, `cranky events` listens to the `surface` topic by default and prints `surface.visibility`, and `cranky module instances` and the stats JSON say `surface` beside the old keys (#701).
- `cranky config migrate` rewrites `[bar.<name>]` as `[surface.<name>]`, and `[root]` straight to `[surface.main]`, keeping comments and the order of keys. It also renames `click_other_bar` to `click_other_surface` and the `drawer_toggle` option `bar` to `surface`, and writes nothing when a mix of `[[rule]]` entries has no `[surface.*]` equivalent: it names them for you to rewrite (#702).
- `[surface.<name>]`, one kind of window for bars, drawers and boxes: `anchor` (an edge, a corner or `center`), `width` and `height` (pixels, `"fill"`, a share or `"auto"` on one axis), `exclusive` (off by default) and every other key, sub-table and rule a bar has. At a corner `edge` picks the edge when the shape does not. A surface at the centre has no edge: `bar.edge` is `nil` (Lua) or `()` (Rhai) there. `dismiss` also takes `click_other_surface` (#700).
- `input` on a surface and its rules: `"surface"` (the default) takes the pointer everywhere, `"drawn"` only where something is painted, so clicks in the gaps reach what is below, and `"none"` nowhere (#703).
- `direction` in `[animation]`, a surface's or bar's `animation` and a rule's: the side a slide leaves through. Toward a side the surface does not touch, it goes until it is off the screen; a surface at the centre only slides when `direction` is set (#700).
- Cranky can be the notification daemon of the session, with `[notifications] enabled = true` (off by default). While another daemon is running, Cranky leaves it alone and takes over when it exits. The toasts and the list below show them, and a module of yours can read `signals.notifications`. `cranky config check` notes when the switch is on and no module reads them (#668).
- `signals.notifications` for modules, in Lua and Rhai, and the `[notifications]` table of `config.toml` (`enabled`, off by default, and `timeout_ms`) (#667).
- `signals.time.unix`, the time in seconds since the Unix epoch (#667).
- `ui.action.notifications(verb, id?)` for clicks, and `sys.notifications.dismiss`, `clear`, `set_dnd`, `toggle_dnd` and `mark_read` from code, in Lua and Rhai (#669).
- Text can wrap: `white-space: pre-wrap` wraps a text at the width of its box, and `line-clamp: <n>` keeps at most `n` lines, ending the last one with `…`. Texts that ask for neither look as before (#676).

### Changed

- **Breaking:** `cranky events` without `--topic` now prints `surface.visibility` instead of `bar.visibility`: pass `--topic bar` to a script that reads the old shape (#701).
- The `systray` keeps the proportions of an icon that is not square instead of stretching it, and reads an icon file by its content, whatever its extension says. A file over 16 MiB is not loaded, and an icon name with a `/` or `..` that is not an absolute path to a file is ignored. In your own `systray.css`, add `object-fit: contain` to `.picture` to keep the proportions too (#666).

### Deprecated

- The bar names of the command line and of scripts, in favour of the surface names: `cranky bar`, `bar`, `config.bars`, `signals.bars`, `sys.bar`, `ui.action.bar`, the `bar` option of `drawer_toggle`, and `bar.*` on the control socket. They still work, with a line on stderr for `cranky bar` and one warning per module, also noted by `cranky config check`, and **0.26.0 stops reading them** (#701).
- `[bar.<name>]` is deprecated in favour of `[surface.<name>]`. It still loads, with one warning in the log and a note in `cranky config check`, and **0.26.0 stops reading it**. [`docs/bars.md`](docs/bars.md) has the key by key translation (#700).

### Removed

- The check for a leftover `widgets/` folder in `--assets-dir` / `CRANKY_ASSETS_DIR`, with its error and its warning. A directory with `widgets/` and no `modules/` is now treated like any other: `widgets/` is not read, and no message says so (#569).

### Fixed

- **Breaking:** `monitor.width` and `monitor.height` are the output's logical size, after its scale and rotation, in Lua and Rhai; they were always `0`. Until the compositor has told the size they are now `nil` or `()`, not `0`, so a script that compares or calculates with them has to test first: write `monitor.width ~= nil and monitor.width < 1600` in Lua, `monitor.width != () && monitor.width < 1600` in Rhai. A new mode, scale or rotation renders the modules on that output again. On a compositor without `xdg-output`, a bar sized as a share of an output turned 90° or 270° now takes the share of the turned side (#740).
- The bar answers the pointer again after the only one is unplugged and plugged back; before, hover and clicks did nothing until a restart (#705).
- A bar with `visible = false` and no animation now shows on `cranky bar show` and `cranky bar toggle`; before, nothing appeared (#657).
- Hiding a bar right after showing it no longer ends cranky with `layer_surface has never been configured` (#657).
- `sys.bar` without `monitor` no longer does nothing when no output is known to be focused, or when the bar's `monitors` leave the focused output out: it acts on every output the bar is on. **On sway, where scripts that called it this way did nothing, they now act on every output; pass `monitor` for a single one** (#663).
- The bar holds about 4 MB less memory: the queue of the log file holds 1024 lines instead of 128,000. When the disk cannot keep up and the queue fills, lines are dropped as before, and `cranky.log` now says how many; `CRANKY_LOG_QUEUE` sets the size (#704).

### Security

- zbus is updated to 6.9.0, which fixes [RUSTSEC-2026-0724](https://rustsec.org/advisories/RUSTSEC-2026-0724): any program that may send Cranky a message on the bus could make it stop reading from that connection, which notifications, the tray, media and brightness depend on (#735).

## [0.23.0] - 2026-12-26

### Added

- Shared parts for the built-in look, for your own modules too: the `parts` style sheet (label and icon plates, buttons, chips, progress, popup frame), a heading band in `card`, and the `parts` library (`band`, `card`, `icon_plate`) in Lua and Rhai (#631).
- Cranky has a logo and a brand guide, [`docs/brand.md`](docs/brand.md): what the built-in look is made of, and a 16-colour terminal palette that matches it (#605).
- `font-weight` works: `normal`, `bold`, `1` to `1000`, `bolder` and `lighter`, inherited and through `var()`; a family without the asked weight draws its nearest one (#603).
- `ui.image` loads SVG, from a file, an `https://` URL or the new `embedded:<name>` source. An SVG loads nothing outside itself and its text uses the system fonts (#469).
- `ui.image({ src = "embedded:<name>" })` names a built-in image or a file of that name in the `images/` folder of the config directory, which wins and is reloaded when it changes (#469).
- `cranky image list` and `cranky image eject` show and copy the images `embedded:` names (#469).
- A switch for dry remarks: `[wording] remarks` (on by default) has built-in texts say the fact and then a remark, or the fact alone. It covers the error drawn for a failed module and, at a terminal, the command line's errors, `config check`, `config migrate` and the crash report line. Scripts follow it with `sys.format.remark(fact, remark)` and `config.remarks`, in Lua and Rhai; in Rhai, a script function called `remark` with two parameters now hides the built-in one (#626).

### Changed

- **Breaking:** the built-in look is Blunt block instead of Tokyo Night: new colours, square corners, 10 and 12px for the two small text sizes, 30px rows, a solid focus ring and dark-on-bone tooltips. If you have your own copy of `base.css`, it still wins: run `cranky style eject base --force` to start from the new one. The volume and brightness rows of the quick actions panel are cards with their title and value in a heading band, the value without `%` and `off` while muted (#631).
- **Breaking:** the built-in font is MartianMono Nerd Font Mono instead of FiraCode Nerd Font Mono. The AUR packages depend on `ttf-martian-mono-nerd`; elsewhere install it yourself (`nerd-fonts.martian-mono`). It is wider, so fixed widths in your own sheets may need room, and it has no ExtraBold face (800 draws as Bold). Some columns of the metrics popup and the calendar's week numbers are wider. To keep FiraCode, run `cranky style eject base`, set `--font-family: "FiraCode Nerd Font Mono";` and keep the font installed (AUR users install `ttf-firacode-nerd` themselves). If you already have your own `base.css`, its `--font-family` still wins: change it to get the new font (#613).
- **Breaking:** the `clock` shows the date after the time, in capitals, and no seconds by default: new options `date_format` (default `"%a %d %b"`) and `vertical_date_format` (default `"%a\n%d"`), and `format` defaults to `"%H:%M"`. **If your `format` already has the date, as the old example `config.toml` did, it now shows twice:** remove it from `format`, or set `date_format = ""` under `[modules.clock]`. In your own `clock.css`, the root is `.root`, the time `.time` and the date `.date` (#632).
- **Breaking:** the bar has no border, rounded corners or side padding, the focused monitor's bar shows a 2px accent ring, and each built-in module is a block as thick as the bar. This is by the module's name, so a script of yours that replaces one (`modules/clock.lua`, say) is stretched too, and a bare `ui.text` root then draws at the top. Centre it in a `ui.flex` with `align-items: center`, or run `cranky style eject bar` and add `module.clock:horizontal { height: auto; }` to the copy. A `bar.lua` or `bar.rhai` of yours gives a built-in module no full height until it passes the module's name as its class (#632).
- **Breaking:** `drawer_toggle` with no `icon` draws Cranky's cog as a picture instead of the gear glyph, dark on the accent colour while the drawer shows; the pictures are `embedded:cog.svg` and `embedded:cog-pressed.svg`, which a file of the same name in `images/` of your config directory replaces. A set `icon` keeps its glyph. In your own `drawer_toggle.css`, the picture is `.cog` (#632).
- **Breaking:** the `systray` draws 16px icons (`--systray-icon-size` of `systray.css`, no longer `--icon-size`) in full-height cells with no gap, an item with a title has the class `titled`, the empty state is a flex `.empty` around its text, its default `empty_label` is `"no tray items"` and its tooltip `no tray items.`, followed by a remark when remarks are on. If you set `empty_label = "systray: none"`, a vertical bar now shows its first character instead of a dash (#632).
- The `workspace` items are blocks as tall as the bar with no gap, the workspace of the focused monitor is filled with the accent colour, and the tooltip reads `workspace 2.`, followed by a remark when remarks are on (#632).
- **Breaking:** the `sliders` library's `slider_row(icon, slider, value)` is `row(title, icon, slider, value)`, and `slider(value, min, on_change)` is `control(value, min, on_change)`. `slider.css` no longer styles `.icon` and `.value`; a module that uses `sliders` lists `card`, `parts` and `slider` in its styles. Update your own scripts and ejected modules (#631).
- **Breaking:** built-in class names changed, so update your own sheets: in `systray` `.icon` is `.picture`; in `drawer_toggle` `.icon` is `.glyph`; the `volume` and `brightness` percentages are `.value` instead of `.label`; `.nav-btn` and `.today-btn` are `.chip` (also `.nav` and `.reset`) and `.sort` is `.chip`; the `mpris` `.btn-*` buttons are `.button` (play/pause also `.primary`); `battery` `.low` is `.warning`; `mpris_card` `.progress` is `.seek`; `quick_actions` `.frame` is `.section` (#631).
- **Breaking:** the `metrics` module writes each usage as a number where it drew a progress bar, the temperature takes warning and critical colours (from 70 and 85 °C), and the network arrows are bolder glyphs. With `cpu = "percentage_nproc"` the CPU number is the sum over the cores. The level class (`warning`, `critical`) is on the `.item`, so update your own `metrics.css`: it has no `progress` to style (#633).
- **Breaking:** the `volume` module has no `-` and `+` areas in the bar: scroll to step, click to mute. It draws an icon plate and the level without `%` (`off` when muted, a warning plate over 100), and a vertical bar now shows the number under the plate (`show_percentage = false` still hides it). Its `.icon` is a plate from the `parts` sheet and its `.button` class is gone, so update your own `volume.css` (#633).
- **Breaking:** the `brightness` module has no `-` and `+` areas in the bar: scroll to step, or use the popup. It draws an icon plate and the level without `%`, and a vertical bar now shows the number under the plate (`show_percentage = false` still hides it). The popup is one grid under `.popup` with no `.row`, so update your own `brightness.css` (#633).
- **Breaking:** the `battery` module draws an icon plate and the charge without `%`, a critical charge as a whole red block, and a vertical bar now shows the number under the plate. Its level class is on the item, and the popup is a grid under `.popup` of `.key` and `.value` texts (`STATE`, `LEFT`, `POWER`, `HEALTH`) in place of `.row` lines, so update your own `battery.css` (#633).
- **Breaking:** the `mpris` module draws its transport as blocks as tall as the bar and dims the track (`.track-info.paused`) while the player is not playing. Its texts are new: the track's tooltip is three lines (title, artist, `playing on <player>.`), the button tooltips are lowercase with a remark, and a track with no title is `unknown track`. It no longer draws filled buttons, so check your own `mpris.css` (#633).
- Text that a sheet already declares `font-weight` on changes its look, since the property was ignored before. In the built-in modules the calendar's title, weekdays and current day, the systray tooltip's title and the titles of the metrics popup and the media card and popup are now bold. If your own sheets declare it, check them (#603).
- **Breaking:** `calendar` is a card with the month in its heading band: month and weekday names are capitals, `<`, `today` and `>` sit together on the right, and the days of the other months are readable. `size = "full"` no longer draws larger type and cells, only the `today` chip. Its `.header` is inside a `.band`, the weekdays and days inside a `.body`; check your own `calendar.css` (#634).
- **Breaking:** `metrics_card` is a `SYSTEM` card of tiles with no progress bars. A temperature now warns from 70 and is critical from 85 °C (158 and 185 °F) unless `temperature_max` is set, the RAM, swap and disk tooltips read `6.1 GB of 16.0 GB.`, and its sheet classes are `.tile`, `.label` and `.value` instead of `.row` and `progress` (#634).
- **Breaking:** `mpris_card` is a card of its own, with a `NOW PLAYING` band and the transport beside the cover, so a panel that embeds it no longer wraps it in one. Its `.player` moved to the band, its lines are in `.names`, its buttons are `.button` boxes around a `.glyph` (play/pause also `.primary`), and a missing title or artist reads `unknown track` or `unknown artist` (#634).
- **Breaking:** `quick_actions` shows the calendar first by default (a `sections` you set keeps its order), is drawn in the popup frame with every card as wide as the panel, and its embeds have the class `.embed`. If you copied `quick_actions.css`, the root is now `.root.frame` and the media card has a `.section` (#634).
- **Breaking:** `metrics_popup` has a heading band per section in capitals, bold arrows for the network rates, and a warning or critical level on the label too: a sensor's colour moved from its value to its key. A process past 100% CPU fits its column. Its `.title`, `.header` and `.key` colour rules are gone for `.band`, `.body` and `.label` ones; check your own `metrics_popup.css` (#634).
- **Breaking:** `mpris_popup` puts the transport beside the cover, with a play or pause glyph that follows the status and previous and next disabled as in the card, shows the player at the end of the title row and the volume without `%` (`off` when it cannot be set). Its buttons are `.button` boxes around a `.glyph`, and `.row.disabled` gives way to `.disabled` on each control (#634).
- A picture drawn at less than half its size is averaged down instead of sampled, so it looks smoother (#469).
- SVG tray icons now draw their text and no longer read files they name (#469).
- One save of a module, library, style sheet or image reloads once, about 100 ms later, instead of once per file event (#469).

## [0.22.0] - 2026-12-25

### Added

- Cranky sets the pointer cursor over its bars, popups and panels: a hand over anything clickable, a resize arrow over a slider and a grabbing hand while it is dragged, the arrow elsewhere. A new `cursor` CSS property overrides it, inherited as in CSS. It needs a compositor with `cursor-shape-v1` (Hyprland and sway have it) (#544).
- The `:root` selector matches the top element of a module's tree and of each popup, panel and tooltip content (#565).
- The `bar` selector matches the top element of a bar's root module; before, it matched nothing. The built-in `bar { }` rule of `base.css` keeps its `font-size` and `gap` and loses `height` and `margin`, which never applied and stay `[bar.<name>]` keys. In your own copy of `base.css`, remove those two lines: they would now apply to that element (#550).

### Changed

- **Breaking:** the built-in modules look different: they share one scale of sizes, declared as custom properties in `base.css` (`docs/bars.md` lists them). Spacing is 4, 8, 12 or 16px, corners 4 or 8px and text 12, 14, 16 or 28px, so padding, gaps and some font sizes changed, and a vertical bar writes its metric readings at 12px in at most four characters, with the network arrows on their own line. If you have your own copy of `base.css`, add this block to it, or the built-in modules lose their sizes and font:

  ```css
  * {
      --font-family: "FiraCode Nerd Font Mono";
      --space-1: 4px;
      --space-2: 8px;
      --space-3: 12px;
      --space-4: 16px;
      --radius-sm: 4px;
      --radius-md: 8px;
      --text-sm: 12px;
      --text-md: 14px;
      --text-lg: 16px;
      --text-xl: 28px;
      --row-height: 28px;
      --icon-size: 24px;
      --card-width: 240px;
      --popup-width: 360px;
      --border-width: 2px;
      --slider-track: 6px;
      --slider-handle: 12px;
      --progress-size: 8px;
      --cover-size: 64px;
  }

  :root { font-family: var(--font-family); }
  ```
- **Breaking:** the built-in font is now FiraCode Nerd Font Mono; before, the built-in style named a font that never applied, and text was drawn in the system's monospace (#565). The AUR packages depend on it (`ttf-firacode-nerd`); other installs have to get it. Two ways out: install FiraCode Nerd Font Mono, or choose another font, either for every module with `--font-family` in your own `base.css` (a copy of the whole sheet) or for one module with `font-family` on a container in its sheet:

  ```css
  --font-family: "Iosevka Nerd Font";          /* in base.css, in the `*` block */
  .root { font-family: "Iosevka Nerd Font"; }  /* in one module's sheet */
  ```

  If you already have your own copy of `base.css`, installing the font changes nothing until you add both the token, in the `*` block, and the rule that applies it: `:root { font-family: var(--font-family); }`.
- cranky warns, once for each, about a font that a loaded style sheet names and no installed font provides (#565).
- **Breaking:** a border now takes room, as in browser CSS: content is laid out inside the border and the padding; before, `border` was only painted, over the padding. The built-in bar, popups, panels and cards that have a border are that much larger, or hold their content that much further in. In a user sheet, a box sized by its content grows by twice the border width, and a box with a declared size keeps it and has that much less room inside. To keep the old size, take the border width off the padding:

  ```css
  .card { border: 2px solid #565f89; padding: 8px; }  /* before: content 8px from the edge */
  .card { border: 2px solid #565f89; padding: 6px; }  /* after: the same */
  ```

  Where the padding is smaller than the border, remove the padding and make the border thinner, or accept the larger box (#551).
- Every script is now called a module, not a widget: the built-in scripts live in `assets/modules/`, and `docs/widgets.md` is now `docs/modules.md` (#546).
- **Breaking:** `--assets-dir` / `CRANKY_ASSETS_DIR` reads `modules/`, no longer `widgets/`, with no fallback: rename the folder. A directory with `widgets/` and no `modules/` stops the start with an error, and `cranky module list`, `style list`, `lib list` and `config paths` warn about it on stderr and ignore the whole directory (#546).

### Removed

- **Breaking:** the `ui.widget` alias of `ui.module`, in Lua and Rhai. A Lua script calls `ui.module`, a Rhai script (where `module` is a reserved word) `ui.load_module` (#546).

### Fixed

- The `mpris` track tooltip draws its lines one under the other, not run together in one row (#551).
- On a vertical bar `metrics` writes its text readings compactly, so they fit: a rounded number and a unit letter (`6G`), the network on two lines and the temperature as `55°`. The popup has the full readings (#551).
- On a vertical bar an empty `systray` shows `–` in place of `systray: none` (or the first character of your own `empty_label`), and with `show_icons = false` each title's first character (#551).
- On a vertical bar `workspace` shows the first character of a named workspace, as it already did for special ones; numbers stay whole. The tooltip has the full name (#551).
- `drawer_toggle` draws only the first character of its `icon` option; a longer one was cut off by the button (#551).
- `metrics_popup`: a memory or disk value such as `610.0 GB / 900.0 GB` and a process's memory such as `1024.0 MB` no longer run past their column; the popup is a little wider (#551).
- `display: none` hides an element and everything in it; before, it took no room but was still painted, so a hidden text was drawn over its neighbours. On a vertical bar the `systray` titles no longer cover the icons (#551).
- `width: auto` and `height: auto` on a text, progress bar, rect, image or embedded module now give it its content's size, as declaring nothing does; before, a text got no size at all, so the metrics popup cut off its network and sensor values. An embedded module with `height: auto` also keeps following its content (#583).
- `font-family: inherit`, `initial` and `unset` are read as CSS keywords, not as the name of a font (#565).
- cranky no longer exits on `wrong configure serial` when a bar is hidden and shown again before it has read what the compositor sent in between (#528).
- The log of a panicked module says `the crash list was busy` when that may be why it has no crash report entry, instead of `no entry recorded` (#535).
- **Breaking:** a higher-priority style declaration always wins, and it overrides only what it names (#567). No built-in module changes look; a user sheet can, after upgrading:
  - A `var()` value no longer beats a higher-priority written value. With `.root { padding-left: var(--space); }` and `.root:vertical { padding-left: 0; }`, a vertical bar had the left padding of `--space`, and now has `0`.
  - A side that a longhand does not name keeps its value. With `.card { padding: 8px; }` and `.card.wide { padding-left: 0; }`, the other three sides were `0`, and are now `8px`. `margin`, and `grid-column-start` and its like, work the same way.
  - A lower-priority `em` or `rem` length no longer beats a higher-priority `px` one. With `.item { padding: 1em; }` and `.item:hover { padding-left: 0; }`, a hovered item had `1em` on the left, and now has `0`.
  - An `em` length follows a `font-size` set through `var()`. With `.title { font-size: var(--big); padding-left: 1em; }` and `--big: 20px`, the padding was `1em` of the parent's font size, and is now `20px`.
  - `em` and `rem` inside `var()` resolve as they do when written. With `--pad: 1em` on a 12px font, `padding: var(--pad)` was `16px`, and is now `12px`.
  - A `var()` that is undeclared, or whose value does not fit the property, unsets the property as in browser CSS; an inherited one takes the parent's value. With `.a { width: 40px; }` and `.a.b { width: var(--typo); }`, the width was `40px`, and is now not set.
  - `initial`, and `inherit` where the parent has no value, beat a lower-priority value of `color`, `accent-color` and `text-align`. With `.a { color: red; }` and `.a.b { color: initial; }`, the colour was `red`, and is now not set.
- `object-fit` accepts `var()`, and `var()` on two longhands of one box (`padding-left` and `padding-right`) keeps both (#567).

## [0.21.0] - 2026-12-23

**Upgrading from 0.20.0.** A config whose popup tables still set `embed` no longer loads, so the bar does not start: run `cranky config migrate --write`, which renames it to `paint`. A table that sets both keys needs `embed` removed by hand.

### Added

- `ui.image` takes a `fallback` node, in Lua and Rhai, drawn in the image's place while its `src` loads or after it failed (#545).
- Script libraries: `require("<name>")` in Lua and `import "<name>" as <name>;` in Rhai load a library from the config directory's `lib/`, then `--assets-dir`, then the binary, and editing one reloads the modules that import it. The first one built in is `options` (#539).
- `cranky lib list` and `cranky lib eject` show the libraries and copy them into `lib/` (#539).
- `sys.format.level(value, items)` in Lua and Rhai: the item of a list that stands for a value from 0 to 100 (#539).
- A shared `card.css` with the box of a card, which `metrics_card` and `metrics_popup` use (#539).
- The built-in libraries `icons` (the volume and backlight glyphs) and `sliders` (a slider row), and the shared `slider.css` that draws the row; `volume`, `brightness` and `quick_actions` use them (#540).
- A built-in quick-actions panel: the `quick_actions` module, the root of a drawer bar, with media, volume, brightness, system and calendar sections picked and ordered by `sections`, and the `drawer_toggle` widget that opens it (`bar`, default `"drawer"`, and `icon`). `docs/bars.md` has the recipe. A `modules/drawer_toggle.*` copied from `examples/drawer` still overrides the built-in and ignores `bar` (#305).
- `config.bars`, the names of the configured bars, for Lua and Rhai scripts (#305).
- `signals.audio`: the default audio output and input (`available`, `sink`, `source`, each device with `name`, `description`, `volume` and `muted`) from a `PulseAudio` or `pipewire-pulse` server on a local socket, followed without polling and only while a module subscribes to `audio`. The Arch packages gain the optional dependency `pulse-native-provider` (#301).
- `sys.audio.set_volume`, `step_volume`, `set_mute` and `toggle_mute` in Lua and Rhai change the default output (`"sink"`) or input (`"source"`) of a module that subscribes to `audio` (#517).
- The `calendar` widget takes `week_numbers` (`false`), a column of ISO 8601 week numbers, and `size` (`"compact"` or `"full"`); `full` has larger cells and type and a `Today` button (#303).
- A built-in `volume` module and style sheet: the level and mute of the default output or input (`device`), `-` and `+` areas, scroll to step and click to mute; not in a bar unless you add it to its `options` (#518).
- A built-in `metrics_card` module: CPU, memory, swap, disk and temperature as labelled usage bars in one card, for a drawer or a popup. Temperature and disk rows need `[metrics]` to enable them; `temperature_max` sets the temperature that fills its bar (#304).
- The built-in `mpris_card` module and style sheet: the media card of a panel, embedded with `ui.module`, with the cover, track, progress slider, transport and a player switcher of its own; it polls the playback position only while its bar is visible (#302).
- `signals.mpris.players[...]` has `can_go_next` and `can_go_previous`, from the player's `CanGoNext` and `CanGoPrevious` (#302).
- `cranky config check` reads the names of the connected outputs when there is a Wayland display, and loads the content each of them runs, so a module configuration that only a combination of content rules produces is checked. Without a display it prints a `note:` line for a bar with content rules, and `--json` has a new `outputs` key (`null` then) (#496).

### Changed

- `mpris_card` and `mpris_popup` show a music glyph in the cover's place when there is no art or it cannot be shown, so the layout no longer jumps (#545).
- `calendar` checks `first_day_of_week` at `init`: a value that is not `"sunday"` or `"monday"` keeps the default and logs a warning, and a value that is not a string no longer fails the module's load (#303).
- `cranky config check` names a module that only a content variant places or configures as `main[2]/clock`, in the problem subject and in a style sheet's `declared by` (#496).

### Removed

- **Breaking:** the popup's `embed` key, deprecated in 0.20.0, is no longer read: `[popup]`, `[bar.<name>.popup]` or the popup of a rule that sets it fails the load with an error naming the table (`bar.main.rule[0].popup.embed`), and `cranky config check` reports one problem per table. Use `paint`; `cranky config migrate` rewrites it (#519).

### Fixed

- A D-Bus subscription to a well-known name hears only that name's owner. Every media player received the other players' changes, so a stopped one could blank the playing one's cover, seek bar and skip buttons; scripts' `dbus` signal subscriptions with a destination were affected too (#545).
- The brightness service no longer spins a CPU core, and starves the rest of the bar, on a machine with a backlight: reading the backlight's level file woke it to read the file again (#305).
- A slow or hung mount no longer freezes the bar: disk space is read per mount in the background, so a mount that takes more than 2 s keeps its last reading (or is left out until it has one) and is logged once. Healthy disks appear within 2 s of start-up, and then lag one `update_interval_ms` (#543).

## [0.20.0] - 2026-12-22

### Added

- `paint = "composite" | "subsurface"` on a bar (and in a `[[bar.<name>.rule]]` that states `monitors` and not `focused`) chooses how its modules reach the screen. `composite`, the new default, paints the root and every module into the bar's one buffer, so the bar is one surface with one shm buffer and one alpha object, a module's repaint damages only its own rectangle, and a `fade` is a true group opacity: a module is as dim as the root behind it. `subsurface` keeps one `wl_subsurface` per module, as before. A module that the config no longer lists is dropped from a bar in both forms. The blend of a popup's embedded modules now rounds to the nearest level, so a popup pixel can differ by one from before (#493).
- A panic leaves a local crash report: `crash-<unix seconds>-<pid>-<counter>.txt` in the instance's state directory (`~/.local/state/cranky/<instance>/`, mode 0600), with four lines: the cranky version, the module (`main[2]/clock`, or `unknown` outside a module), the panic location and its message. Nothing is uploaded and the file holds no environment, configuration, script text or backtrace, but a message can quote a script line or a path, so read it before attaching it to a bug report. The first 5 panics of a run each get one attempt, stderr gets a line saying where the file is (or why there is none), and the error log of a panicked module (#400) names the file. At startup all but the newest 10 reports are deleted (#401).
- A module whose script task panics is no longer a silently frozen surface: the bar logs an `error` naming it (`main[2]/clock`) with the panic message, shows the failure where the parent embeds it, and `cranky module stats` lists it as `dead`, which wins over `running` and `unloaded` when any copy of the name panicked. The module is not restarted: reloading it (editing its script, or `cranky module reload`) brings it back and clears the error, and a config reload clears them all (#400).
- `dismiss = ["click_other_bar"]` hides a bar on a press on another Cranky bar of its output, a module or a popup of it included; that bar still gets the press, and the dismissal waits for the click that follows so a toggle button of the bar closes it and does not reopen it. It needs no `keyboard` mode and no `wp_viewporter` (#494).
- `cranky module stats [<module>] [--json]` asks the running bar for the render counters of its modules: renders, skipped renders, the time of each stage (`script`, `diff`, `layout`, `paint`) and the age of the last render, slowest first, with the modules a config reload dropped listed last as `unloaded`. `--json` adds per-output rows, the child stages, the maximum of each stage and the refreshes per signal. Over the control socket it is `module.stats`; a reply too long for the 64 KiB line limit is the error `reply_too_large`, which asks for a module name (#398).
- A `[[bar.<name>.rule]]` that states `monitors` and not `focused` can set `options` and `modules`: the bar places other modules and configures them differently on the outputs it names. Outputs with the same matching content rules form a variant of the bar that runs its own scripts, started with its first output and stopped with its last; an instance of a variant is named `main[2]/clock` by `cranky module instances`, where `[2]` is the second rule. `cranky config check` loads the bar with each content rule alone and with all of them. `options` and `modules` in a rule that states `focused` are an error, and so is `module` (#481).
- The bar stops cleanly on SIGTERM, SIGINT and SIGHUP (SIGHUP unless the bar inherited it ignored, as under `nohup`): it flushes its log, writes `Received SIGTERM, stopping.` and `Cranky stopped.`, and exits with status 0. A bar a script has frozen is ended by SIGKILL 3 seconds after the first signal, or at once by a second signal sent 500 ms or more after the first, so `pkill`, `systemctl stop` and Ctrl-C still end it (#395).
- With `RUST_LOG=cranky=debug`, every render pass of a module logs one line with its module, its output and the time of each stage it ran (`script_us`, `diff_us`, `layout_us`, `paint_us`): four, three when nothing was painted, two when the render was skipped. The default level logs nothing new (#397).
- `[stats] record = true` (off by default) keeps the cost of every module over days: every `interval_secs` (60 by default, from 10 to 3600; anything else fails the load) the bar appends one JSON line per module that did something to `stats-<YYYY-MM-DD>.jsonl` (UTC date) in the state directory of the instance, beside the log, mode 0600. A line is the change over one interval: `refreshes` per signal and, per output, `renders`, `skipped` and the `count` and `total_us` of each stage, with no maximum and nothing that is zero. Recording starts from the moment it is on and writes nothing about the past; a stop by reload or by a signal writes the partial interval first. The newest 30 `stats-YYYY-MM-DD.jsonl` files stay, today's among them, and nothing else is ever deleted. When a line cannot be written the bar warns once, pauses recording for `interval_secs` (doubling up to an hour on each failed retry), and goes on; with `record = false` no file is created or deleted (#399).
- A script error is counted per module and per call: `cranky module stats` has an `ERRORS` column, `--json` and the `module.stats` reply carry `script_errors` (`{"render": 3}`: counts of `init`, `refresh`, `render` and `callback`, a kind that never failed left out), and each line of the stats file written with `[stats] record = true` carries the change of the interval under the same key; the line stays `"v": 1`. A `render` that throws or returns no node, a failing `refresh`, a failing click, scroll, slider or dismiss handler and a failed `init` each count one; no error text is stored (#403).
- `cranky module stats` answers while the bar is frozen by a script: a thread of its own serves it from the counters, and a module that has been in one stage of its work for a second or more is `in_stage`, with the `stage` (`init`, `refresh`, `callback`, `script`, `diff`, `layout` or `paint`) and its `stage_age_ms` in `--json`, and a new `STAGE` column (`script 12s`) in the table. Other commands still wait for the bar and answer `busy` while it is frozen (#404).
- `docs/observability.md` is the one page on observability: the state directory, the log level, reading and recording the stats, what to attach to a bug report and what a frozen bar does (#402).

### Changed

- `paint = "composite" | "subsurface"` is now also how a popup's embedded modules are painted: `[popup] paint` and `[bar.<name>.popup] paint` (and the popup of a rule) take the values, default and meaning `embed` had. `embed` is deprecated: it is still read and logs a warning naming the config file and the key, and **it is removed in v0.21.0**. Setting both `embed` and `paint` in one popup table is a config error. `cranky config migrate` rewrites `embed` as `paint`, together with `[root]` when there is one, and checks that the popup resolves the same (#505).
- A `render()` that fails no longer makes its module vanish from the bar: the frame it drew last stays, and the failed pass counts only in `script_errors` (`render`), not in `renders`, `skipped` or the stage timings. A module whose very first render fails still draws an empty node, counted as a render (#504).
- **Breaking:** a Rhai module whose `init()` throws no longer loads, as a Lua one never did: the bar reports the error like any failed module load, and `cranky config check` reports it as a problem (#403).
- The surface a bar that lists `click_outside` uses for a press outside it is now under every Cranky bar of its output on `top` and `overlay`, on the `top` layer, so another Cranky bar keeps its clicks, hover and scroll while a drawer is open and the toggle button of a drawer toggles it. A press on a bar on `bottom` or `background` still dismisses. A bar on `overlay` no longer catches a press on another program's surface above `top`: that press does not dismiss; Escape and the toggle still do. A click on a fullscreen window no longer dismisses it on sway; on Hyprland 0.57.2 it still does. Every bar now creates this surface, mapped only while it lists `click_outside` (#494).
- `contrib/systemd/cranky.service` and `cranky-uwsm.service` gain `RestartPreventExitStatus=SIGKILL`: a bar force-ended after a stop that did not finish in time is not restarted, and the unit shows as failed. A bar killed by `kill -9` or the kernel's out-of-memory killer is no longer restarted either. A frozen bar that is signalled now dies by SIGKILL, not by the signal sent (#395).
- The log moved from `$XDG_CACHE_HOME/cranky/cranky.log.<date>` (`~/.cache/cranky`) to `$XDG_STATE_HOME/cranky/<instance>/cranky.log.<date>` (`~/.local/state/cranky/<instance>/`), so each instance has its own log, clearing the cache no longer erases it, and only the newest 30 files are kept. The folders are private to you (mode 0700); when one cannot be made, the bar logs to stdout alone and warns on stderr. `cranky config paths` shows the folder as `state dir` (`state_dir` in JSON). The old files in the cache folder are not touched: you can delete them (#394).

- **Breaking:** a bar started without `--instance` or `CRANKY_INSTANCE` is the instance `default`, no longer the one named by `$WAYLAND_DISPLAY`: its control socket is `$XDG_RUNTIME_DIR/cranky/default.sock`, and a command with no name reaches it whatever the session. A second session sets `CRANKY_INSTANCE`. `.` and `..` are refused as instance names. A package upgrade does not restart the user service, so a bar started before the upgrade still owns `<display>.sock` and the new client finds no bar: restart it after upgrading (`systemctl --user restart cranky`, or log out) (#393).

## [0.19.0] - 2026-12-20

### Added

- `kind = "fade"` and `kind = "slide_fade"` in `[animation]`, `[bar.<name>.animation]` and a rule's `animation`: a bar fades in place, or slides through its edge while it fades, when it is shown and hidden, with the same `duration_ms`, `easing`, turnaround and exclusive-zone rules as `"slide"`. The compositor applies the opacity through `wp_alpha_modifier_v1`, so no module repaints; without it `fade` behaves as `none` and `slide_fade` as `slide`, with a warning. `examples/drawer` uses `slide_fade` (#249).
- `dismiss = ["click_outside"]` hides a bar on a mouse press outside it, on its output: a transparent surface under the shown bar takes the press, which the window below does not get; with a popup of the bar open, the first press closes the popup. It needs no `keyboard` mode (only `escape` does now) and `wp_viewporter` from the compositor (#256).

### Changed

- `examples/drawer` (Lua and Rhai) no longer takes the keyboard: it drops `keyboard = "exclusive"` and uses `dismiss = ["click_outside"]`, so you keep typing in the focused window while the drawer is open and a click outside it, its close button or the toggle closes it; Escape no longer does. `docs/bars.md` describes the pair (`keyboard = "none"` with `click_outside`), says that `on_demand` takes the keyboard at once on Hyprland, and keeps `exclusive` with `escape` as the alternative (#295).
- **Breaking:** `focus_lost` is no longer a value of `dismiss`: a config that lists it fails to load, with the valid values in the error, and `escape` is the only value that needs a `keyboard` mode (#256).

### Removed

- **Breaking:** the deprecated `[root]` table no longer loads: a config that still has one fails to load, and `cranky config check` reports it, with an error that names `cranky config migrate`, which still rewrites `[root]` as `[bar.main]` (#247).

## [0.18.0] - 2026-12-19

### Added

- `sys.format.bytes(value)`, `number(value, decimals)`, `pad(value, width)`, `truncate(text, max_chars [, ellipsis])` and `slug(text)`, in Lua and Rhai, write numbers and text the same way in both engines: 1024 steps from `B` to `TB`, printf-style rounding, zeros after the sign, cuts counted in characters with the ellipsis inside the limit; a wrong argument type is a script error and an out-of-range one is clamped (#458).
- The `mpris_popup` shows the cover of the track (`mpris:artUrl`) left of its title, artist and player, cropped to a 64 px square with rounded corners; a player with no art gets no cover box (#449).
- `ui.image` takes `src`, a `file://` URL, an absolute path or an `https://` URL, in Lua and Rhai: the picture loads in the background, is cached (at most 32 sources, 512 px on the longer side, 16 MiB per source) and a failed load is logged and retried after a minute; an `https://` source makes Cranky send an outbound request (#467).
- `object-fit` (`fill`, `contain`, `cover`, `none` and `scale-down`) on a `ui.image` node fits its picture into its box, centred; `fill` stays the default (#466).
- `border-radius` now rounds the corners of a `ui.image` node, clipping its picture to the box (#466).
- `sys.popup.toggle(monitor)`, `close(monitor)`, `is_open(monitor)` and `any_open()`, in Lua and Rhai, keep which monitors a module shows its popup on, and Cranky closes that state itself when the popup is dismissed, so a script needs no table of its own and no `on_popup_dismiss` for it; the built-in `clock` and `metrics` widgets use it (#364).

### Changed

- **Breaking:** `sys.time.format(pattern)` is now `sys.format.time(pattern)`, and `sys.time` is gone: a script in `modules/` that calls the old name fails until it is renamed (#458).
- The built-in widgets print through `sys.format` instead of formatters of their own, so Lua and Rhai now agree on exact ties (a battery at 62.5% reads `62%`, as printf rounds), the `mpris` title is cut at 30 characters with `…` instead of `...` and loses a space before it, and a workspace id with a multibyte character gets one `-` per character in Lua as in Rhai (#458).
- The built-in `battery`, `brightness` and `mpris` widgets keep their popup state in `sys.popup` instead of a table of their own, in Lua and Rhai; a copy of one of them in `modules/` that you built on `show_popups` or `popup_monitors` is unaffected, and `brightness` and `mpris` now key their per-monitor state by the monitor's `id` (#457).
- **Breaking:** the `album_art` field of `signals.mpris.players` is now `art_url`, and it is cleared when a track has no art (#449).
- README.md and `config.toml` no longer show options no widget reads (`[modules.workspace]` `border_radius` and `active`, `[modules.systray]` `icon_size`, `[modules.mpris]` `show_icon`), the brightness comment in `config.toml` now matches the widget (scrolling steps it, a middle or right click does nothing), and the new `docs/widgets.md` lists every option, default, signal and function of the built-in widgets (#380).
- The systray tooltip's title is now bold and its description smaller and muted, through `.tooltip-title` and `.tooltip-desc` in `systray.css`, and the calendar's previous and next buttons no longer carry the unused `btn` class, only `nav-btn` (#381).
- The calendar no longer rebuilds its 42 day cells and weekday header every second: each monitor reuses them until the date or the month it shows changes, in Lua and Rhai, and `calendar.rhai` keeps its constant tables at the top of the script (#384).
- **Breaking:** the built-in palette is declared once, as custom properties (`--bg`, `--fg`, `--muted`, `--accent`, …) on `*` in `base.css`, and every built-in sheet reads it through `var()`, so re-theming is one block. A `base.css` you ejected or overrode before this change lacks the block: eject it again, or copy the block in, or the built-in widgets lose their colours. A rule that sets `border` through `var()` and another that sets `border-image-source` through `var()` now resolve the same way every time (#382).

### Fixed

- The battery widget's `low` and `critical` and the brightness widget's `step` are checked at `init`, in Lua and Rhai alike: an option that is not a number, or is outside `0 <= critical <= low <= 100` (`0 < step <= 100`), keeps its default and logs a warning that names the option (#383).

## [0.17.0] - 2026-12-17

### Added

- `ui.action.hyprland.toggle_special(name)` and `ui.action.hyprland.focus_workspace(id)`, in Lua and Rhai, are click actions that send the dispatcher to Hyprland's command socket with the name as data, with no shell and no `hyprctl` (#375).
- `ui.action.mpris.play_pause(player)`, `next`, `previous`, `play`, `pause` and `stop`, in Lua and Rhai, are click actions that ask a media player over D-Bus, with no shell and no `playerctl`; `player` is a key of `signals.mpris.players` (#376).
- `ui.action.mpris.seek(player, offset)`, `set_position(player, seconds)`, `set_volume(player, volume)` and `step_volume(player, delta)`, in Lua and Rhai, ask a media player over D-Bus to move its position or set its volume, and `sys.mpris` has the same four as calls for a script function, such as a slider's `on_change`; Cranky refuses a value out of range, an unknown player or one that cannot seek or be controlled with a warning, and sends nothing (#445).
- `signals.mpris.players[...]` has `volume`, `position`, `length`, `can_seek`, `can_control` and `track_id`; `position` is read once a second, and only while a module calls the new `sys.mpris.watch_position(true)` (#445).
- The built-in `mpris_popup` module and style sheet: the seek and volume controls of one player (#445).

### Changed

- The metrics popup is a 2x2 grid of cards (CPU, Memory & Disks, Processes, Network & Sensors), so it fits a 1280x720 output: the per-core bars sit two to a row (four above 16 cores), the RAM, swap and disk bars line up in fixed columns, mount paths longer than 14 characters and process names longer than 16 are shortened with `…` at a character, processes get `PID` / `Name` / `CPU` / `MEM` headings and a `by CPU` / `by MEM` toggle, sensors turn yellow from 70 °C and red from 85 °C (158 / 185 °F), and the popup's border is the bar's, with its gradient on the focused monitor. A card with no data is left out (#428).
- **Breaking:** the built-in MPRIS widget controls players over D-Bus and no longer needs `playerctl` installed. Its Lua `create_button` takes an action (`ui.action.call(...)`, `ui.action.mpris.*(...)`) instead of a command string it told apart by a `playerctl` prefix, which matters to anyone who copied the widget (#376).
- The built-in `mpris` widget opens a popup, per monitor, from its track text (a right click on the icon in a vertical bar), with the track, a seek slider, the transport buttons and a volume slider (#445).

### Fixed

- Clicking a special workspace whose name holds `'` or `"` toggles it: the workspace widget no longer builds a `sh -c` command out of the workspace name, and sends typed Hyprland actions instead, in Lua and Rhai (#375).
- The Lua MPRIS widget shortens a long track at a character, not at a byte, so a track with a non-ASCII artist or title (or the ` — ` it adds itself) is no longer cut inside a character and shown blank, and the vertical Lua workspace widget shows a whole first character for a special workspace whose name starts with a non-ASCII letter, as Rhai does (#367).
- The calendar keeps the month you paged to per monitor, so paging on one output leaves the others on theirs (`reset_today` returns only that output to today), and before the first time signal it shows the current month instead of January 2026 (#373).
- The clock's `format` and `vertical_format` are full C `strftime` strings in Lua and Rhai alike (`%a %d %b %H:%M`, `%e`, `%j`, `%%`, and the flags `-`, `_`, `0`, `^`); the Rhai clock no longer prints `%a` as written, and both clocks show the system time before the first time signal. Scripts can write the time themselves with the new `sys.time.format(pattern)` (#369).
- The battery, brightness, metrics and metrics popup widgets treat a missing or unit signal the same way in Lua and in Rhai: no data, back to the empty state, instead of the Rhai widgets keeping the previous value or failing on a missing process list (#371).
- The MPRIS widget keeps the player you picked by its bus name, per monitor: a player that sorts earlier starting up (a browser tab playing audio) no longer switches the widget to another player, cycling on one monitor leaves the others alone, and when the picked player goes away the widget shows the player MPRIS reports as active (#372).
- A bar with `exclusive = false` (a drawer that floats over the windows) is no longer laid out inside the space other bars reserve: its margins count from the output's edge, so a right-edge `size = "auto"` bar with `margin.top = 48` fills the output's height less its margins under a 40 px top bar, with no negative margin (#296).
- A module whose popup or panel is closed because its bar was hidden, or because the output it was on was removed or the config reloaded, is told it closed, as when the compositor dismisses it, so it no longer keeps state that says the popup is open and toggles it "closed" on the next click instead of opening it (#261).
- The Lua and Rhai workspace widgets build ids, labels and the active item the same way for special workspaces: a name such as `special:my.ws` keeps its element id (`ws-special-my-ws`) in Rhai, `special:` is labelled `special` in both, and the id `-1` is never an open special workspace in either (#370).

## [0.16.1] - 2026-12-15

### Fixed

- On an output with a buffer scale above 1 (fractional scales such as 1.5 or 1.2), a bar no longer closes the Wayland connection with "buffer size is not an integer multiple of the buffer scale" when the compositor configures it to an odd size, and a bar that fails at startup or at runtime exits with a non-zero status instead of hanging, so `Restart=on-failure` restarts it (#425, #426).

## [0.16.0] - 2026-12-15

**Upgrading from 0.15.0.** See the **Breaking** entries under Changed:

- script callbacks in `modules/` are called as `fn(ctx, ...bound)`: a `function toggle(monitor)` becomes `function toggle(ctx)` and reads `ctx.monitor`;
- `signals.time` is a table: read `signals.time.rfc3339` (the former string) or its integer fields;
- `signals.metrics.network_tx` and `network_rx` are bytes per second (over the physical interfaces unless `network_interfaces` is set), and `signals.metrics.temperature` is the CPU package sensor's reading;
- Lua and Rhai now handle an invalid class, a text node's `text`, a progress bar's `orientation`, `sys.monitors` and an element without a known `type` the same way (a Lua table that relied on being a flex needs `type = "flex"`);
- a `RUST_LOG` filter that names a module path uses the new `cranky_<unit>` log targets;
- `[root]` is deprecated in favour of `[bar.<name>]`: `cranky config migrate --write` rewrites it.

### Added

- Bound values keep their type in Lua and Rhai: `ui.action.call("f", 2)` hands `f` the integer `2` (it arrived as the float `2.0` in both), and Rhai binds any number of values with `ui.action.script_call_with(name, [values])` (`call_script_with` and `func_with` too) instead of stopping at six. `ui.action.call(name, ...)` still cannot bind values in Rhai, which parses `object.call(...)` as a function-pointer call; the runtime's own arguments stay floats.
- Elements take an `on_scroll` handler, the same in Lua and Rhai: `on_scroll = ui.action.call("name")` calls the script function `name(monitor, axis, amount)` when the wheel or a touchpad scrolls over the element, or over a child without one, with the output name, `"vertical"` or `"horizontal"` and the signed amount. Elements without it ignore scrolling, as before. The script port now passes typed arguments (text or numbers) to the functions it calls, so a handler can take more than the monitor.
- `ui.slider` is an interactive slider element, the same in Lua and Rhai: `ui.slider(value, { min, max, step, orientation, class, on_change })`, or a `{ type = "slider", ... }` table or `#{ type: "slider", ... }` map. A press with the primary button sets the value where it lands, moving with the button held drags it (the slider shows the value under the pointer, even off the track, until the release), and the wheel steps it by `step` (15 units per step, up and right raise it, as the brightness widget does). `on_change = ui.action.call(name)` calls `name(monitor, value, phase)` with `phase` `"drag"`, `"end"` or `"scroll"`; drag calls are at most one every 50 ms and `"end"` always carries the final value. The style sheet reaches the track (the slider's own rule), the `::fill` and the `::handle` of a slider, and a slider without an `on_change` is only drawn. `on_scroll` is unchanged; a scroll over a slider is taken by the slider and does not reach an ancestor's `on_scroll`.
- Clicking the built-in `metrics` widget opens a popup, one per monitor, with a `btop`-style dashboard (the new built-in `metrics_popup` module and style sheet): overall and per-core CPU bars, RAM and swap, the top processes (PID, name, CPU %, resident memory) with a click-to-switch between CPU and memory order, every disk, each network interface's rate and every temperature sensor. The processes are listed only while a popup is open, so a closed popup costs nothing; the `[metrics]` keys `process_limit` (8 by default) and `process_sort` (`cpu` or `memory`, the list shown first) tune the list. Scripts get `signals.metrics.processes` (`by_cpu` and `by_memory`, each a list of `{ pid, name, cpu, memory_bytes }`, empty unless a module watches), `signals.metrics.interfaces` (`{ name, tx, rx }` in bytes per second, for the interfaces the network total counts) and `sys.metrics.watch_processes(true|false)`, the same in Lua and Rhai; a module that calls it subscribes to `"processes"` (the same signal as `"metrics"`), and its watch ends when it is reloaded or removed.
- A built-in `battery` module shows the charge of a laptop's batteries: an icon for the charge (a bolt while charging) and the percentage, in the `charging`, `low` (20 % and below) or `critical` (10 % and below) colour, with the `low`, `critical` and `show_percentage` options. Clicking it opens a popup with the state, the time remaining, the power drawn, the health and, with several batteries, one row for each. A vertical bar shows only the icon. It reads UPower on the system bus and is updated by its signals, not polled; a machine without a battery or without UPower shows nothing, and the bar picks UPower up when it starts. Scripts subscribe to `"battery"` and read `signals.battery` the same way in Lua and Rhai: `present`, `percentage`, `state` (`charging`, `discharging`, `empty`, `full`, `pending_charge`, `pending_discharge` or `unknown`), `time_to_empty` and `time_to_full` in seconds (`nil`/`()` when unknown), `power_draw_w`, `health_pct` and `devices`, one table with a `name` and the same readings for each battery. Without a battery `present` is false and the readings are zero.
- A built-in `brightness` module shows and changes the brightness of a monitor that has a backlight, such as a laptop panel: an icon for the level and the percentage, with the `step` (5) and `show_percentage` options. Clicking it opens a popup with a row, with `-` and `+` buttons, for each monitor that has a backlight. A backlight belongs to the output its sysfs path goes through (`eDP-1`), or else to the first laptop panel (`eDP`, `LVDS`, `DSI`); a monitor without one shows nothing. It writes through `org.freedesktop.login1` `SetBrightness`, so no root or udev rule is needed, and writes the device file when that fails; it reads the file on every change the kernel announces and every two seconds. Scripts subscribe to `"brightness"` and read `signals.brightness` the same way in Lua and Rhai, a table by output name of `percent` (0 to 100) and `device`, and call `sys.brightness.set(monitor, percent)` and `sys.brightness.step(monitor, delta)`, which clamp to 1–100.
- The popup of the built-in `brightness` module has a slider in every monitor's row (`-`, slider, `+`, then the percentage; no limit on the rows): clicking it, dragging it or scrolling over it sets that monitor's brightness (1 to 100 %), in Lua and Rhai. The item in the bar is unchanged.
- `ui.action.call(name, ...)` binds values to the call, the same in Lua and Rhai (in Rhai `ui.action.script_call`, `call_script` or `func`): the function receives them first, then the arguments the runtime passes (the monitor for a click, `monitor, axis, amount` for `on_scroll`, `monitor, value, phase` for a slider's `on_change`). A value is a string, number, boolean, `nil`/`()` (its position is kept), or a list or string-keyed map of values, nested; a function, userdata, a table with other keys, a number that is not finite or a value nested too deep raises an error when the action is built. Calls without bound values are unchanged.
- The `brightness` module also controls external monitors over DDC/CI (VCP feature 0x10), listed next to the laptop panel in the popup and in `signals.brightness`, with no difference in Lua or Rhai. An output reaches its monitor through the `ddc` link of its `/sys/class/drm/card*-<output>` entry, and its `device` is `ddc-<i2c bus>`; laptop panels stay on their backlight. DDC/CI is slow, so the level is read when the output appears and every minute (to see changes made on the monitor's buttons), never on the two-second poll, and a change shows at once while it is sent from a task of its own, the latest value winning when several pile up. A monitor that does not answer, or a user without access to `/dev/i2c-*` (the `i2c` group and the `i2c-dev` kernel module), has no brightness and one warning in the log, and the rest keep working.
- Scrolling over the `brightness` item steps that monitor's brightness by `step` percent, up (or right) for brighter and down (or left) for dimmer, the same in Lua and Rhai. The distance adds up per monitor and a step is made for every 15 units (a notch of a mouse wheel), so a touchpad does not jump and a fast spin makes several; turning back drops what was left over.
- The `brightness` bar item has a `-` area before the icon and a `+` area after the percentage (after the icon when `show_percentage` is off), the same in Lua and Rhai: a left click on one lowers or raises that monitor's brightness by `step` percent, never below 1 %, and does not open the popup. The middle and right clicks of the item no longer step; the left click on the rest of it still opens the popup. A left or right bar shows only the icon, so it has no areas and keeps the scroll.
- A `DBus` object path in a value or signal a script reads (`signals.dbus`) is now its text, such as `/org/example/One`; it used to be `nil`/`()`.
- `cranky events [--topic <topic>]...` streams the running bar's events, one JSON line each (`bar.visibility` for the default `bar` topic), until interrupted, so scripts can react without polling. It exits 1 when the bar goes away and 3 when none is running. The `cranky-control` crate gains `PersistentClient`, which sends several requests on one connection and matches replies by `id`.
- `[resolution]` in `config.toml` chooses which copy of a module script wins: `order = "layer-first"` (the default, unchanged) or `"engine-first"`, and `prefer_engine = "lua"` (default) or `"rhai"`. A pinned `engine` still wins, style sheets are unaffected, and `cranky module list` reports the order and honours the pins.
- `docs/bars.md` is the guide to bars: every `[bar.<name>]` key and sub-table, rules, stacking, `cranky bar`, keyboard and dismissal, the script API and the CSS pseudo-classes, recipes (a bottom bar, a left sidebar, the laptop panel, a keybind, the drawer) and the move from `[root]`. The README links it and its sample config, like the bundled `config.toml`, now uses `[bar.main]`.
- `examples/drawer/` is a worked quick-settings drawer, in Lua and in Rhai: a button in the top bar toggles a hidden overlay bar on the right edge (`visible = false`, `exclusive = false`, `size = "auto"`, a slide) with `ui.action.bar` and `signals.bars`, and Escape or the same button closes it. It is not built in: copy one of its two config directories into yours.
- `cranky config migrate` rewrites a config's deprecated `[root]` as `[bar.main]` and prints it; `--write` saves `<config>.bak` first and replaces the file atomically (`--force` replaces an older backup), following a symlinked config to its target. `name` becomes `module` (omitted when it is `"bar"`), `height` becomes `size`, `[root.unfocused]` becomes a `[[bar.main.rule]]` with `focused = false`, every other key moves to `[bar.main.options]`, and `vertical_alignment`, which nothing read, is removed with a note on stderr. Comments and the order of the other keys are kept. It fails and writes nothing for a file that is not TOML, one with both `[root]` and `[bar.*]`, or a result that would not resolve to the same bars; a config with no `[root]` is left alone and exits 0.
- Modules show, hide and toggle bars, and see which are shown, in Lua and Rhai. `ui.action.bar(verb, name [, opts])` is a click action and `sys.bar(verb, name [, opts])` does the same from script code (a handler, a `refresh`); `verb` is `"show"`, `"hide"` or `"toggle"`. `opts.monitor` is an output name, a list of names or `"all"` (an output called `all` is a one-element list); without it a click acts on the monitor clicked and `sys.bar` on the focused one. A module that subscribes to `"bars"` gets `signals.bars[<bar>][<output>].visible` and is woken on every change, whoever made it (the CLI, a script, Escape); `visible` changes when a transition starts. A command that names a bar the config lacks is shown as an error of the module that sent it.
- `cranky bar hide|show|toggle [<name>...] [--monitor <output>]...` unmaps and maps named bars on the running bar, at once, and a hidden bar gives its space back to the windows. Without a name a command acts on the bars configured `visible = true`; a bar with `visible = false` is reached by name. `--monitor` can be repeated, and a command that names an unknown bar or output is refused with `unknown_bar` or `unknown_monitor` and changes nothing. `toggle` shows every target if any is hidden, otherwise hides them all. What each bar shows on each output survives a config reload.
- A bar with `keyboard` set takes keyboard focus: `none`, `on_demand` or `exclusive` is asked of the compositor for its layer surface (`on_demand` needs layer-shell version 4, below which the bar logs a warning and takes `none`). With `dismiss = ["escape"]`, Escape closes the popups the bar has open and, pressed again, hides the bar through the same path as `cranky bar hide`, with its slide and its exclusive zone. A keyboard focus change never hides a bar. `dismiss = ["focus_lost"]` is a `cranky config check` error until #256 ships it, and `on_demand` with `escape` only takes keys after a hover or a click on sway while a window is focused.
- `cranky module instances [--json]` asks the running bar for its module instances, one per bar and module, named `<bar>/<module>` with the outputs each renders on and whether it is the bar's root. `cranky module list` is unchanged: it lists the module scripts that can be loaded.
- `[bar.<name>]` tables declare named bars: `module`, `edge`, `size`, `length`, `align`, `margin`, `layer`, `order`, `exclusive`, `visible`, `keyboard`, `dismiss` and `monitors`, with `options`, `modules`, `popup`, `animation` and `[[rule]]` sub-tables. The table is closed, so an unknown key is an error, and `cranky config check` reports every rule a bar breaks (a size below 1, a percentage outside 1 to 100, `monitors = []`, `dismiss` without a keyboard mode, `focus_lost`, `exclusive` without `escape`, a bad name). Only `main` (else the first bar by name) is drawn, as today, and keys that do nothing yet are logged once at load.
- `size = "auto"` makes a bar as thick as its content: the root module is measured with the thickness axis free and the layer surface follows it as modules grow and shrink, 30 pixels thick until the first measure. `length = "<n>%"` makes a bar that share of its output's logical size along the edge, less the bar's margins there, and follows a mode or scale change (the size comes from `zxdg_output_manager_v1`, else the output's mode divided by its scale; until it is known a percentage fills like `"fill"`). Thickness and length are kept between 1 pixel and the output's extent, the exclusive zone is always the thickness plus the margins across the edge, a hidden bar is measured when it is shown, and a bar whose size keeps changing (a content that answers the bar's size with another) keeps its size after 8 resizes in a row and logs a warning. A config reload that changes the bar, a change of its output's size or scale, and showing the bar again give the bound back and apply the new size at once.
- Modules see their bar as a `bar` global in Lua and Rhai: `bar.name`, `bar.edge` (`top`, `bottom`, `left` or `right`), `bar.orientation` (`horizontal` or `vertical`) and `bar.size` (the thickness in pixels; `0` for `size = "auto"` until a size is measured). Stylesheets match the bar with `:horizontal`, `:vertical` and `:edge(<edge>)` on every element of any module placed in it, next to `:hover` and the others (`.root:vertical:hover`); an `:edge()` that names no edge matches nothing and is logged.
- `[animation]` and `[bar.<name>.animation]` (and a rule's `animation`, merged key by key in that order) slide a bar through its own edge when it is shown and hidden: `kind` (`"slide"` or `"none"`, the default), `duration_ms` (0 to 5000; 0 is `"none"`) and `easing` (`linear`, `ease_in`, `ease_out`, `ease_in_out` or `cubic_bezier(x1, y1, x2, y2)`). The bar's space goes back to the windows when a hide starts and returns when a show starts, a toggle mid-slide reverses from where the bar is, a sliding-out bar takes no pointer input and its popups close at once. `cranky config check` reports an unknown key, kind or easing, a `duration_ms` outside 0 to 5000 and a `cubic_bezier` with an x value outside 0 to 1.
- `[[bar.<name>.rule]]` varies a bar by monitor and focus: an entry states `monitors` (the globs of a bar's own `monitors`), `focused`, or both, and overrides `edge`, `size`, `length`, `align`, `margin`, `layer`, `order`, `exclusive`, `keyboard`, `dismiss`, `popup` and `animation`. Every matching entry is merged over the bar in file order, so a later one wins; `margin`, `popup` and `animation` merge key by key and the rest replace. An entry with no condition, an unknown key, or `visible`, `module`, `options` or `modules` is a `cranky config check` error, as is a rule, or the rules together, that break a `keyboard` and `dismiss` rule. A combination that is only invalid on one monitor is logged once and that rule skipped. A bar with a `focused` rule starts the Hyprland adapter even when no module subscribes to it, and the running surface follows the focus: edge, size, length, align, margin, exclusive zone and layer change live, and a module's `bar` global and the `:vertical` and `:edge()` styling of each monitor see the bar as its rules resolve it. `order`, `keyboard`, `dismiss` and `popup` are resolved but have no effect until their own issues land.
- `[metrics]` keys `temperature_sensor` (the label of the sensor to read, such as `k10temp Tctl`), `network_interfaces` (the interfaces whose traffic counts) and `disk_mount` (the mount point the metrics widget shows, `/` by default).
- `signals.metrics.sensors` lists every sensor with a plausible reading as `{ label, temperature }`, in the configured scale, while temperature is on.
- The metrics widget shows swap usage (`SWP`) the same way as RAM, unless the machine has no swap or `swap = "disabled"`.
- The clock stacks its time in a bar on the left or the right edge: the new `vertical_format` option (default `"%H\n%M"`) is shown one centred line per row there, and `format` everywhere else (`.time:vertical` in `clock.css`). A horizontal bar renders as before.
- The workspace widget stacks its items in a column in a bar on the left or the right edge (`.container:vertical` in `workspace.css`), and shows a special workspace by the first character of its name there; the tooltip and the click keep the full name. A horizontal bar renders as before.
- The metrics widget stacks its items in a column in a bar on the left or the right edge, each one a label over its value, with a bar filling upwards (`.container:vertical`, `.item:vertical` and `progress:vertical` in `metrics.css`). A horizontal bar renders as before.
- The systray stacks its icons in a column in a bar on the left or the right edge and leaves out the item titles there, whatever `show_titles` says (`.container:vertical` and `.title:vertical` in `systray.css`); its menus open beside the bar. A horizontal bar renders as before.
- The mpris widget shows one play/pause icon in a bar on the left or the right edge, with the title, artist, status and player in its tooltip and a click that plays or pauses; a horizontal bar renders as before. The Rhai mpris widget now shows the active player instead of an empty container.
- The built-in `bar` module lays its `left`, `center` and `right` slots out as a column, `left` at the top and `right` at the bottom, in a bar on the left or the right edge (`.root:vertical`, `.left:vertical`, `.center:vertical` and `.right:vertical` in `bar.css`). The slot lists are read from the bar's `options` only, as `[bar.<name>.options]` sets them; a bar on the top or bottom edge renders as before.
- An unknown key anywhere in `config.toml` is now reported instead of silently ignored: at startup and on every hot reload the bar logs a warning with the key's full path (for example `metrics.cpu_mode`) and loads the config anyway, and `cranky config check` lists each one as a `config` problem. Tables that are open by design (the extra keys of `[root]`, module options in `[modules.<name>]` and `[bar.<name>.options|modules]`; `[animation]` keeps its own check of unknown keys) are never reported.
- A `modules/` or `styles/` directory created in the cranky config directory while the bar runs is now watched, so its first override hot-reloads without a restart; files already in it when it appears are reloaded once. This also holds when the config directory itself did not exist at start.

### Changed

- **Breaking:** every script callback (a click, scroll, slider or popup/panel dismissal handler) is called as `fn(ctx, ...bound)`: one context table (Lua) or map (Rhai) first, then the values bound with `ui.action.call(name, ...)`, replacing the positional arguments (`monitor`, `monitor, axis, amount`, `monitor, value, phase`). `ctx` has the same flat fields in both engines: `event` (`"click"`, `"scroll"`, `"slider"` or `"dismiss"`), `monitor` (absent, `nil`/`()`, when the call has none), `axis` and `amount` for a scroll, `value` and `phase` for a slider. A script in `modules/` that declares `function toggle(monitor)` must become `function toggle(ctx)` and read `ctx.monitor`. Rhai no longer retries a call with fewer arguments: a callback that exists with the wrong number of parameters now fails with a logged error instead of being skipped (an undefined function is still skipped). All built-in widgets use the new form.
- **Breaking:** an invalid class string is handled the same way in Lua and Rhai: it is dropped as a whole, the node renders without any class, and one warning naming the string is logged. This covers the `class` key of a table or map and the class argument of `ui.text`, `ui.progress`, `ui.rect` and `ui.module`. Lua used to drop it silently; Rhai used to reject the whole node (an empty flex), so a Rhai script with a class typo now renders its node unstyled instead.
- **Breaking:** a text node's `text` is read the same way in Lua and Rhai: a string, or a number shown as Rust writes it (`5`, `1.5`), and empty when there is none. Any other value (a boolean, a table or array, Rhai's `()`) is refused with the same logged error: a `{ type = "text", text = ... }` table or `#{ type: "text", text: ... }` map makes the whole render an empty flex, and `ui.text(value)` gives an empty text node. Rhai now accepts a number as `text` in a map (it emptied the render); Lua no longer shows empty text for a boolean or table `text`.
- **Breaking:** a progress bar's `orientation` (the key of a table or map and the argument of `ui.progress`) is read the same way in Lua and Rhai: in any case (`"Vertical"` is vertical), and a name that is neither `horizontal` nor `vertical` is horizontal with one logged warning naming it. Rhai used to accept only lowercase and reject the whole node for anything else, so `"Vertical"` now works there; Lua gains the warning for an unknown name.
- **Breaking:** `sys.monitors` offers the same lookups in Lua and Rhai: `all()`, `focused()`, `current()` (the same as `focused()`, no argument), `get(id)` and `by_name(name)`. Rhai's `current(monitor)`, which returned the map it was given, is gone (use the `monitor` argument of `render` or `current()`); Lua gains `by_name(name)` and Rhai gains `get(id)`. A lookup that finds nothing is `nil` in Lua and `()` in Rhai.
- **Breaking:** an element table or map without a known `type` is refused the same way in Lua and Rhai: a missing `type`, `type = ""` or an unknown name makes the whole render an empty flex, with the error logged. Lua used to render a table without `type` (or with an empty one) as a flex, so a Lua script that relied on it now needs `type = "flex"`; Rhai already refused it.
- **Breaking:** `signals.time` is a table instead of a string, the same in Lua and Rhai: `rfc3339` (the former string, such as `2026-11-18T08:06:40-03:00`), `zone_name` (the zone database name, such as `America/Sao_Paulo`; `nil` in Lua and `()` in Rhai when unknown), `abbreviation` (such as `-03` or `CET`), `offset_seconds` (east of UTC), and the integers `year`, `month`, `day`, `hour`, `minute` and `second` (60 during a leap second). A script that read the string reads `signals.time.rfc3339` instead, or the integer fields, as the builtin clock and calendar now do.
- **Breaking:** `signals.metrics.network_tx` and `network_rx` are bytes per second over the time between two samples, counting only physical interfaces unless `network_interfaces` is set, instead of the raw bytes every interface (loopback and bridges included) moved since the previous sample. The metrics widget shows them with `/s`.
- **Breaking:** `signals.metrics.temperature` is the CPU package sensor's reading (or the `temperature_sensor`'s), absent when that sensor is missing, instead of the average of every sensor on the machine.
- The repository follows the `stable` Rust channel (`rust-toolchain.toml`), pinned by `flake.lock` for the devShell and CI and moved with `nix flake update`; `rust-version = "1.100"` stays as the floor for building from source.
- `[root.unfocused]` loads as a `focused = false` rule of the bar `main` (its height as `size`, its `margin`); its `vertical_alignment`, which nothing read, is ignored. Until Hyprland reports a focused monitor, and without Hyprland, every monitor now counts as focused, so the unfocused height no longer applies to every bar at startup.
- Log targets follow the new crate layout: a module path such as `cranky::features::systray::adapters::watcher` is now `cranky_systray::adapters::watcher`, one crate per unit named `cranky_<unit>`. A `RUST_LOG` filter that names a module path must be updated; the default `cranky=info` still matches every one, since each crate name starts with `cranky`.
- Systray icon files (from an item's theme path, an absolute icon path or an icon theme) are decoded only as PNG, JPEG, GIF, WebP, BMP and ICO, plus SVG as before; EXR, HDR, DDS, Farbfeld, PNM, QOI, TGA and TIFF icons no longer load, which keeps the binary smaller.

### Deprecated

- `[root]` is a deprecated alias of `[bar.main]` (`name` becomes `module`, `height` becomes `size`, every other key moves to `options`). It keeps loading and logs a warning, and it is an error when mixed with `[bar.*]`.

### Fixed

- A boot failure is written to `cranky.log` (in `$XDG_CACHE_HOME/cranky`) as well as stderr, so a bar started from `exec-once` that does not appear leaves its reason in the log; the message shows the error and each cause behind it, not only the outermost. When the log file cannot be created, one warning on stderr says so and the bar logs to stdout alone.
- `just record-profile` takes samply's own options from `SAMPLY_ARGS` (`SAMPLY_ARGS='-d 10' just record-profile`); its arguments still go to cranky, so `-- -d 10` no longer pretends to limit the recording.
- A systray item that sends `WindowId` as a non-negative `i32`, or `Menu` as an object path, keeps its window id and its menu instead of losing them.
- A tray item whose icon pixmap has a negative width or height, such as `i32::MIN`, is skipped when the closest pixmap is chosen, so it can no longer crash a debug build or hide a valid pixmap of the same item.
- The sample `config.toml`, the README and `docs/bars.md` showed the frame-rate table as `[render]`, but Cranky reads `[rendering]`, so its `mode` and `fps_limit` were silently ignored. They now say `[rendering]`; the new unknown-key warning would have caught it.
- Gradient text is painted as one gradient across the whole text, wherever it is drawn; away from the top-left corner of the bar it used to show only the first colour.
- A Rhai module subscribed to `"systray"` now gets the tray items in `signals.systray` as an array, as a Lua one does; it was always empty. A signal that cannot be converted for a Rhai module is logged as an error instead of being dropped silently.
- The bar on a monitor redraws when Hyprland's focus moves to or from it, with or without a `focused` rule, so the `:focus` look of the bar root follows the focus instead of staying highlighted.
- A bar slide steps at most as often as the `[render]` frame limit allows: with an `Immediate` mode and an `fps_limit`, a frame callback that comes sooner than `1 / fps_limit` after the last step leaves the bar where it is, and the slide still ends on time. `Timebased` and an `Immediate` mode with no limit step on every callback, as before.
- Popups and tooltips of a bar that a `[[bar.<name>.rule]]` moves to another edge open away from the edge it sits on, on the monitors and while the focus the rule matches, instead of from the edge the bar declares.
- The bundled `config.toml` sets the `[metrics]` keys cranky reads (`cpu`, `memory`, `swap`, `disk`, …) instead of `cpu_mode`, `temp_fahrenheit` and others that were silently ignored, so the default bar now shows the disk usage of `/`.
- Sensor readings outside -40 to 150 °C, such as the -128 °C placeholder, no longer distort the temperature.
- The metrics widget shows the disk mounted on `disk_mount` instead of whichever disk the OS listed first.
- In `percentage_nproc`, the CPU bar fills at 100% per core instead of saturating as soon as one core is busy.
- The Rhai metrics widget rounds to one decimal like the Lua one instead of truncating.

## [0.15.0] - 2026-11-29

### Added

- Command line: `cranky --help` and `cranky --version`; `cranky` and `cranky run` both start the bar, so an existing `exec-once = cranky` keeps working.
- `--config <path>` and `CRANKY_CONFIG` select the configuration file; a named file must exist instead of falling back to the bundled default.
- `--instance <name>` and `CRANKY_INSTANCE` name a bar (default `$WAYLAND_DISPLAY`), so a repo build such as `just run` (instance `dev`) runs next to the installed bar; a second bar under the same name refuses to start.
- `--assets-dir <dir>` and `CRANKY_ASSETS_DIR` read the builtin widgets and styles from a directory laid out like `assets/`, and reload them when its files change.
- A control socket at `$XDG_RUNTIME_DIR/cranky/<instance>.sock` with `cranky module reload [<name>]` and `cranky style reload [<name>]`, to reload one or every module or style sheet of a running bar.
- `cranky module list`, `cranky style list` and `cranky config paths` show which copy of a module or style sheet loads and which rule picked each path, as a table or with `--json`; no Wayland session or running bar needed.
- `cranky module eject <name>…` (`--with-style`, `--engine lua|rhai`, `--all`), `cranky style eject <name>…` (`--all`) and `cranky config eject` copy the builtins and the default config into your config directory to customise them; an existing file is kept unless `--force` is given.
- `cranky config check` validates the config file, every module it loads (including each `init()`) and every style sheet, without starting the bar; `--json` output, exit code 1 on problems.
- A calendar widget (`calendar` module) opened from the clock popup, built on a new CSS grid element (`ui.grid`).
- Popups and panels: a popup system with exclusivity (`[popup] behavior`: `global`, `per_monitor`, `per_module`, `per_module_and_monitor`), `[popup] offset` from the bar edge, nested popups, modules embedded in popups with `ui.module`, and Esc closing the focused popup.
- `[popup] embed` chooses how embedded modules are drawn: `composite` (default) or `subsurface`, which does not render live on Hyprland 0.56.2 and older.
- A `cranky` global in Lua and Rhai scripts that holds `ui`, `signals`, `config` and `sys`; the bare globals still work.
- Multi-button `on_click` handlers and systray fallbacks.
- CSS support: pseudo-classes (`:hover`, `:focus`) with reactive styling, real gradient borders, specificity, cascade layers and `!important`, inheritance of `color`, `font-family` and `font-size`, `var()` and custom properties, `calc()` with percentages, real `em`/`rem` resolution, and `text-align` on text.
- Native HiDPI scaling.
- A broken embedded module shows an error placeholder, and modules embedded in a popup are spawned only when needed.

### Changed

- The builtin widgets and styles are built into the binary and no longer deployed at start. `~/.local/share/cranky` is no longer read or written by cranky and can be deleted; files in `modules/` and `styles/` of your config directory still take precedence.
- The config file, `modules/` and `styles/` follow `XDG_CONFIG_HOME` (falling back to `~/.config/cranky` when it is unset, empty or not absolute).
- **Breaking:** the `hour` module is now `clock`: rename `[modules.hour]` to `[modules.clock]` and `hour` to `clock` in `left`, `center` and `right`, and any `hour.lua`/`hour.css` override to `clock.*`.
- Flex containers default to `align-items: stretch`.
- **Breaking:** `signals.time` is a fixed 25-byte string in whole seconds with a numeric offset, such as `2026-11-18T08:06:40-03:00`, and no longer carries a fraction of a second. The first 19 characters, which the builtin clock and calendar read, are unchanged.
- The release binary is stripped, and the `cranky-git` AUR package builds from release tags.
- **Breaking:** on Hyprland 0.57 a special workspace's id in `signals.hyprland` (the workspace's `id` and a monitor's `special_workspace_id`) is its name, a string such as `special:magic`, not a negative number; a script override that compares it as a number must check its type first (`type()` in Lua, `type_of()` in Rhai).

### Fixed

- Special workspaces show again on Hyprland 0.57.2 (#191).
- The workspace module no longer stays empty on Hyprland 0.57.2 when no special workspace is active (#18).
- A failing Hyprland state fetch no longer retries and logs on every event (#111).
- Esc closes popups again after cranky restarts in the same Hyprland session (#163).
- Moving the pointer no longer floods the log with `input_rx lagged` warnings, and a click, leave or popup dismissal is no longer lost to a burst of motion (#164).
- A tray item that registers the moment cranky claims `org.kde.StatusNotifierWatcher` is no longer lost, and starting cranky no longer logs zbus's "requesting name before setting up the object server" warning (#165).
- A missing value in a signal or a config option (for example an MPRIS player with no track name or artist) reaches Lua scripts as `nil` instead of a truthy userdata, so the Lua `mpris` widget no longer fails to render (#166).
- A second cranky showing a cranky tray now sees items that register or leave after it joined: the watcher announces them, and the hosts that register (#186).
- A crash on stale or ghost Hyprland monitor state, and workspace state after monitors are added or removed or the active monitor is not yet known.
- A layout panic on containers that were emptied and repopulated.
- Text is painted inside its padding.
- Embedded modules fill the box their embedder resolves, and keep their surface across hot reload.
- Popups, tooltips and pointer input on Hyprland: tooltips are click-through, popups anchor and tear down correctly with children, and the pointer target stays fixed while a button is held.
- Systray applet icons update live instead of being cached.
- A missing temperature sensor is reported as absent.

## [0.14.0] - 2026-08-30

### Added

- CSS styling: widgets are styled with per-module stylesheets (parsed with lightningcss), deployed to the local share directory and hot-reloaded on change.
- Default stylesheets for the base, hour, workspace, applet, mpris and metrics modules.
- Lua widgets can build their UI with a new DSL (`flex`, `text`, `progress`, `rect`, `image`, `module`); all built-in Lua widgets now use it.
- Modules can embed other modules recursively, each rendered as its own subsurface.

### Changed

- The Hyprland workspace module uses the Hyprland 0.55+ Lua dispatch syntax.
- Background services (metrics, systray, MPRIS, Hyprland, time) start only when a loaded module subscribes to them.
- The applet module and its signals are renamed to systray.
- Rendering uses double buffering, and module updates run as native async tasks, for smoother output and lower overhead.
- Faster startup (lighter system info collection) and cached systray icons.

### Fixed

- Image pixel byte order is no longer wrong when painting images.

## [0.13.0] - 2026-08-18

### Added

- The MPRIS widget has clickable controls: play/pause, next, previous and cycling between active players.
- The MPRIS widget truncates long track titles and shows a multi-line tooltip with title, artist, status and player.

### Changed

- The MPRIS widget uses Nerd Font icons for its buttons.

### Fixed

- The MPRIS widget now updates when MPRIS D-Bus signals arrive.
- Modules render correctly after a monitor is hot-plugged.
- Clicking to toggle special workspaces now works.

## [0.12.0] - 2026-08-05

### Added

- Modules accept an optional `engine` field in their config to choose the scripting engine (Lua or Rhai).
- Rhai versions of the built-in applet, metrics, hour and workspace modules.

### Fixed

- SNI tooltip text has its HTML formatting tags stripped.

## [0.11.1] - 2026-07-28

### Fixed

- Special workspace tracking and appearance in the workspace module.

## [0.11.0] - 2026-07-28

### Changed

- Better SNI tray applet state and icon handling.

### Fixed

- Tray tooltips are redrawn in place instead of being recreated.

## [0.10.0] - 2026-07-26

### Added

- Tooltips are laid out as real elements, and pointer events bubble up through the element tree like in the DOM.

### Fixed

- Pointer hit testing and the processing of queued pointer events.

## [0.9.0] - 2026-07-24

### Changed

- Faster handling of D-Bus and system tray events.

### Fixed

- The bar now renders correctly after a monitor is plugged in or out, because active layouts are recalculated.

## [0.8.0] - 2026-07-18

### Changed

- Lua and Rhai modules now refresh when the events they subscribe to arrive, which lowers idle CPU use.

## [0.7.0] - 2026-07-10

### Changed

- Workspace state and the workspace module logic were reworked for Hyprland.

### Fixed

- Bars on an unfocused monitor no longer freeze.

## [0.6.3] - 2026-07-04

Release-process changes only; no user-visible changes.

## [0.6.2] - 2026-07-04

Release-process changes only; no user-visible changes.

## [0.6.1] - 2026-07-04

Release-process changes only; no user-visible changes (fixes AUR package publishing).

## [0.6.0] - 2026-07-04

### Added

- Hyprland special workspaces are supported in the workspace module.
- The bar follows monitors that are connected or disconnected while it runs.
- The metrics module has a refreshed look and options to disable individual metrics.

### Fixed

- The Wayland bar no longer disappears or breaks after a hot reload.

## [0.5.0] - 2026-06-22

### Added

- System tray support through StatusNotifierItem applets, with live property updates, robust icon loading and High-DPI icons.
- System metrics collection through `sysinfo`, exposed to the metrics widget.
- Modules are now Lua scripts, and the bar renders each one on its own Wayland subsurface.
- Pointer input handling for modules.
- Inactive bar styling based on monitor focus.
- Full configuration hot reloading.
- Bars are created dynamically for outputs as they become available.
- Margins and borders for the bar.

### Changed

- Rendering is now multi-surface, with layout calculated separately from painting.
- Icons are redrawn when a monitor's scale changes, which fixes blurry rendering.

### Fixed

- Metrics module not updating, and text clipping.
- Lua runtime error for applets without an icon.
- Wrong colors (endianness, inverted icon colors) and overlapping subsurfaces.
- Wayland EPIPE errors, memory leaks, and HiDPI scaling problems.
- Workspace updates arriving late.
- Startup panics and errors (Tokio reactor, Wayland configure, zbus invalid bus name).

## [0.4.0] - 2026-04-26

### Changed

- Faster applet icon rendering.

## [0.3.1] - 2026-04-25

### Fixed

- Applets for disconnected apps are now disposed of correctly.

## [0.3.0] - 2026-04-21

### Added

- Applet module.
- Rendering mode setting in the configuration, with a render scheduler.

## [0.2.0] - 2026-04-12

### Added

- Separate configuration for the unfocused bar.
- Hyprland-style gradients for bar colors.
- Dynamic monitor hotplugging.
- Configuration hot reloading, with an error overlay when the config is invalid.
- Font family mapping.

### Changed

- Bar height and margins are applied when the configuration changes.
- Hyprland state is now polled centrally.

### Fixed

- Font selection issues.

## [0.1.2] - 2026-04-02

### Added

- Arch Linux `PKGBUILD-bin` package that installs a prebuilt release.

### Changed

- Release packages now include the README and LICENSE.

## [0.1.1] - 2026-04-02

### Added

- Arch Linux PKGBUILDs and systemd unit files (standard and uwsm).

## [0.1.0] - 2026-04-01

### Added

- Initial release of the Cranky Wayland bar for Hyprland, with a workspace module that styles the focused monitor.

[Unreleased]: https://github.com/jaoppb/cranky/compare/v0.24.0...HEAD
[0.24.0]: https://github.com/jaoppb/cranky/compare/v0.23.0...v0.24.0
[0.23.0]: https://github.com/jaoppb/cranky/compare/v0.22.0...v0.23.0
[0.22.0]: https://github.com/jaoppb/cranky/compare/v0.21.0...v0.22.0
[0.21.0]: https://github.com/jaoppb/cranky/compare/v0.20.0...v0.21.0
[0.20.0]: https://github.com/jaoppb/cranky/compare/v0.19.0...v0.20.0
[0.19.0]: https://github.com/jaoppb/cranky/compare/v0.18.0...v0.19.0
[0.18.0]: https://github.com/jaoppb/cranky/compare/v0.17.0...v0.18.0
[0.17.0]: https://github.com/jaoppb/cranky/compare/v0.16.1...v0.17.0
[0.16.1]: https://github.com/jaoppb/cranky/compare/v0.16.0...v0.16.1
[0.16.0]: https://github.com/jaoppb/cranky/compare/v0.15.0...v0.16.0
[0.15.0]: https://github.com/jaoppb/cranky/compare/v0.14.0...v0.15.0
[0.14.0]: https://github.com/jaoppb/cranky/compare/v0.13.0...v0.14.0
[0.13.0]: https://github.com/jaoppb/cranky/compare/v0.12.0...v0.13.0
[0.12.0]: https://github.com/jaoppb/cranky/compare/v0.11.1...v0.12.0
[0.11.1]: https://github.com/jaoppb/cranky/compare/v0.11.0...v0.11.1
[0.11.0]: https://github.com/jaoppb/cranky/compare/v0.10.0...v0.11.0
[0.10.0]: https://github.com/jaoppb/cranky/compare/v0.9.0...v0.10.0
[0.9.0]: https://github.com/jaoppb/cranky/compare/v0.8.0...v0.9.0
[0.8.0]: https://github.com/jaoppb/cranky/compare/v0.7.0...v0.8.0
[0.7.0]: https://github.com/jaoppb/cranky/compare/v0.6.3...v0.7.0
[0.6.3]: https://github.com/jaoppb/cranky/compare/v0.6.2...v0.6.3
[0.6.2]: https://github.com/jaoppb/cranky/compare/v0.6.1...v0.6.2
[0.6.1]: https://github.com/jaoppb/cranky/compare/v0.6.0...v0.6.1
[0.6.0]: https://github.com/jaoppb/cranky/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/jaoppb/cranky/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/jaoppb/cranky/compare/v0.3.1...v0.4.0
[0.3.1]: https://github.com/jaoppb/cranky/compare/v0.3.0...v0.3.1
[0.3.0]: https://github.com/jaoppb/cranky/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/jaoppb/cranky/compare/v0.1.2...v0.2.0
[0.1.2]: https://github.com/jaoppb/cranky/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/jaoppb/cranky/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/jaoppb/cranky/releases/tag/v0.1.0
