<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/brand/lockup-dark.svg">
    <img src="docs/brand/lockup-light.svg" alt="Cranky" width="437">
  </picture>
</p>

<p align="center"><strong>It's a bar. It shows the time.</strong></p>

<p align="center">
  <a href="https://github.com/jaoppb/cranky/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/jaoppb/cranky/ci.yml?branch=main&label=CI&style=for-the-badge&labelColor=0c0c0d" alt="CI"></a>
  <a href="https://github.com/jaoppb/cranky/releases/latest"><img src="https://img.shields.io/github/v/release/jaoppb/cranky?style=for-the-badge&labelColor=0c0c0d&color=c63d0a" alt="Release"></a>
  <a href="https://aur.archlinux.org/packages/cranky"><img src="https://img.shields.io/aur/version/cranky?label=AUR&style=for-the-badge&labelColor=0c0c0d&color=e6e3dc" alt="AUR"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/jaoppb/cranky?style=for-the-badge&labelColor=0c0c0d&color=e6e3dc" alt="License: MIT"></a>
</p>

Cranky is a modular Wayland bar for Hyprland, written in Rust. Every visual element, the bar included, is a small Lua or Rhai script, and yours win over the built-in ones.

## Features

- **Small.** Software rendering (`tiny-skia`) into shared memory buffers. No GPU, no toolkit, nothing to notice in `top`.
- **Scripted.** Every element is a Lua or Rhai module, the bar included. Yours take precedence over the built-in ones.
- **Put where you want it.** Named bars on any edge of any monitor, several per monitor, with rules by monitor and focus, and drawer bars that stay hidden until called. Modules sit in `left`, `center` and `right`.
- **Styled with CSS.** One sheet per module, scoped to it. `.label` is your label and nobody else's.
- **Reloads on save.** Config, module or sheet: edit, save, look. No restart.
- **Knows Hyprland.** A workspace module that follows focus across monitors.
- **Shapes text properly.** `cosmic-text` does the shaping and the layout.

The look is a default, not a rule: every colour, font and shape is yours to replace. [`docs/brand.md`](docs/brand.md) describes the identity, the logo and a terminal palette that matches it.

## Tech stack

- **Language:** Rust, with modules in Lua (`mlua`) or Rhai
- **Runtime:** `tokio` (asynchronous I/O)
- **Wayland:** `wayland-client` with `layer-shell` support
- **Layout and styling:** `taffy` and `lightningcss`
- **Rendering:** `tiny-skia` (2D graphics) and `cosmic-text` (text)
- **System integration:** `zbus` (D-Bus), `sysinfo`

## Installation

Cranky needs a Wayland compositor with layer-shell support; it is built for [Hyprland](https://hyprland.org/).

### The default font

The built-in style uses [MartianMono Nerd Font Mono](https://www.nerdfonts.com/font-downloads), with ligatures. The three AUR packages depend on it (`ttf-martian-mono-nerd`); the Nix package and the release tarball do not carry it, so install it yourself (on NixOS, `nerd-fonts.martian-mono`). Without it, text is drawn in another font and cranky logs a warning at startup. The package has no ExtraBold face, so `font-weight: 800` draws as Bold.

To use another font, set it in one of two ways (`docs/bars.md` has the rules). To keep FiraCode, the default up to 0.22, set `"FiraCode Nerd Font Mono"` and keep that font installed (`ttf-firacode-nerd`, `nerd-fonts.fira-code`), since the packages no longer depend on it:

```css
/* every module: your own copy of base.css (`cranky style eject base`), in the `*` block */
--font-family: "Iosevka Nerd Font";

/* one module: that module's sheet, on a container */
.root { font-family: "Iosevka Nerd Font"; }
```

### Arch Linux (AUR)

- [`cranky`](https://aur.archlinux.org/packages/cranky): builds the latest release from source, and needs Rust 1.100 or newer.
- [`cranky-bin`](https://aur.archlinux.org/packages/cranky-bin): the prebuilt release binary.
- [`cranky-git`](https://aur.archlinux.org/packages/cranky-git): builds the latest `main`, and needs Rust 1.100 or newer.

```bash
paru -S cranky   # or cranky-bin, cranky-git, with any AUR helper
```

### Nix

```bash
nix run github:jaoppb/cranky
```

The flake exposes the package as `packages.<system>.default`, for `x86_64-linux` and `aarch64-linux`.

### Release tarball

Each [release](https://github.com/jaoppb/cranky/releases) carries `cranky-vX.Y.Z-x86_64.tar.gz` with the binary, this README and the license. The binary needs glibc 2.36 or newer (Debian 12 or newer, for example) and libxkbcommon.

### From source

With [rustup](https://rustup.rs/), which installs the current stable toolchain named by `rust-toolchain.toml`, plus `pkg-config` and the libxkbcommon development files:

```bash
git clone https://github.com/jaoppb/cranky.git
cd cranky
cargo build --release
```

The binary will be available at `target/release/cranky`.

## Configuration

Cranky looks for its configuration file at `config.toml` in its config directory, `$XDG_CONFIG_HOME/cranky`. When `XDG_CONFIG_HOME` is unset, empty or not an absolute path, that is `~/.config/cranky`. The `modules/`, `lib/` and `styles/` folders mentioned below live in the same directory.

### Command line

`cranky` starts the bar; `cranky run` does the same, so an existing `exec-once = cranky` line keeps working. `cranky --help` lists the options and `cranky --version` prints the version. The global options are valid on every command, before or after it.

| Option | Variable | Meaning |
| --- | --- | --- |
| `--config <path>` | `CRANKY_CONFIG` | The configuration file. The flag wins over the variable, the variable over `config.toml` in the config directory, and that over the default bundled in the binary. A path you name must exist: a missing file stops the start instead of falling back to the bundled default. A relative path is read from the directory you start `cranky` in, and an empty value counts as not given. Only the file changes: `modules/`, `lib/` and `styles/` still come from the config directory, and the file is watched for edits wherever it is. |
| `--assets-dir <dir>` | `CRANKY_ASSETS_DIR` | Reads the builtin modules and styles from `<dir>`, laid out like this repository's [`assets/`](assets) (`modules/`, `lib/` and `styles/`), instead of from the binary, and reloads them when a file in it changes. The flag wins over the variable. The directory must exist, and a missing `modules/`, `lib/` or `styles/` inside it is fine. A relative path is read from the directory you start `cranky` in, and an empty value counts as not given. Without it, the builtins come from the binary. |
| `--instance <name>` | `CRANKY_INSTANCE` | The name of this bar, made of letters, digits, `.`, `_` and `-`; anything else, and `.` or `..` alone, is a usage error (exit code 2). Default: `default`, whatever the session. It names the control socket, and only one bar can run under a name: see [Controlling a running bar](#controlling-a-running-bar). |

#### Seeing what is loaded

Three read-only commands show which copy of a module or style sheet the bar would load and which rule picked each path. They need no Wayland session and no running bar. Results go to stdout; without `--json` they are a table for people, whose layout can change.

| Command | Prints |
| --- | --- |
| `cranky module list` | Every module (builtin, in your `modules/` folder or in the assets directory) with its engine, where it loads from and the file. |
| `cranky style list` | The same for style sheets, without the engine. |
| `cranky lib list` | Every script library, in each language, with where it loads from. |
| `cranky config paths` | The config file, the config directory, the assets directory and the state directory of the instance (where its logs go), each with the rule that picked it and whether it exists. |
| `cranky store list [--json]` | The files of saved data of the instance, with their size. See "Saved data" in [`docs/modules.md`](docs/modules.md). |

A module is shown once, as the copy the bar loads when no engine is pinned, in the order of `[resolution]` (see below; by default your override first, then the assets directory, then the binary, trying Lua before Rhai in each place), with a module that pins an `engine` in `[modules.<name>]` resolved for that engine. The text table ends with a `resolution:` line and the JSON has a `resolution` object with `order` and `prefer_engine`. The origin is `user`, `assets_dir` or `embedded`, and `path` is `null` for `embedded`. A script that fails to parse is still listed as the winner; the bar skips it at load time.

`--json` prints one JSON object whose keys are stable:

```json
{"modules":[{"name":"clock","engine":"lua","origin":"user","path":"/home/me/.config/cranky/modules/clock.lua"}],"resolution":{"order":"layer-first","prefer_engine":"lua"}}
{"styles":[{"name":"base","origin":"embedded","path":null}]}
{"config_file":{"path":"/home/me/.config/cranky/config.toml","origin":"default","exists":true},"config_dir":{"path":"/home/me/.config/cranky","origin":"xdg","exists":true},"assets_dir":{"path":null,"origin":"unset","exists":null}}
```

For `config paths`, `origin` is `flag`, `env`, `xdg`, `default`, `instance` (the state directory, named after the instance) or, for an assets directory nobody gave, `unset` (then `path` and `exists` are `null`). A path that does not exist is reported with `"exists":false` instead of stopping the command, so a wrong `--assets-dir` shows up here. The exit code is 0, or 2 for a usage error.

```toml
[surface.main]
height = 40
exclusive = true
margin = { top = 8, right = 8, bottom = -8, left = 8 }

[surface.main.options]
left = ["workspace"]
center = ["clock"]
right = ["metrics", "systray"]

[rendering]
mode = "immediate"
fps_limit = 30

[popup]
behavior = "global"

[modules.clock]
# format = "%H:%M"
# date_format = "%a %d %b"       # the date after the time, drawn in capitals; "" hides it
# vertical_format = "%H\n%M"
# vertical_date_format = "%a\n%d"

# [modules.calendar]
# first_day_of_week = "sunday"   # or "monday"

[modules.metrics]
network = false
temperature = false

[modules.systray]
show_icons = true
show_titles = false
# max_items = 6
# empty_label = "no tray items"

[modules.battery]
low = 20
critical = 10
show_percentage = true

[modules.brightness]
step = 5
show_percentage = true

[modules.volume]
device = "sink"
step = 5
show_percentage = true
```

Every option a built-in module reads, with its default, signals and functions, is in [`docs/modules.md`](docs/modules.md).

### Bars

A bar is a surface, declared as a `[surface.<name>]` table. It has an anchor (an edge, a corner or the centre), a width, a height, a layer, and optionally the monitors it appears on; several can share a monitor, `[[surface.<name>.rule]]` changes one by monitor or focus, and one with `visible = false` is a drawer that `cranky surface toggle <name>` or a module slides in. [`docs/bars.md`](docs/bars.md) is the reference for every key, command and script API, with recipes (a bottom bar, a left sidebar, a different bar on the laptop panel, a keybind, a drawer) and how to move the deprecated `[bar.<name>]` tables over. A worked drawer is in [`examples/drawer/`](examples/drawer).

### Which copy of a module wins

A module script can exist in three places (your `modules/` folder, the assets directory, the binary) and in two engines (Lua and Rhai). A module that pins no `engine` in `[modules.<name>]` is tried in an order the `[resolution]` table sets:

```toml
[resolution]
order = "layer-first"   # or "engine-first"
prefer_engine = "lua"   # or "rhai"
```

- `layer-first` (the default) tries each place with both engines before the next place: your Rhai override beats the assets directory's Lua script.
- `engine-first` tries every place for the preferred engine before any place of the other: the assets directory's Lua script beats your Rhai override, until you pick `prefer_engine = "rhai"`.
- `prefer_engine` (default `lua`) is the engine tried first in both orders.

A script that fails to load is skipped for the next candidate. A module with `engine = "lua"` or `"rhai"` in `[modules.<name>]` only ever uses that engine, whatever `[resolution]` says. Style sheets have no engine and always go user, assets directory, binary. `cranky module list` shows the order in use.

### Controlling a running bar

A running bar listens on a Unix socket, `$XDG_RUNTIME_DIR/cranky/<instance>.sock`, in a directory only you can enter (mode `0700`). The instance name is `--instance` / `CRANKY_INSTANCE`, else `default`: a command with no name reaches the `default` bar whatever the session, and two bars with different names run side by side, each reached only by its own name. A second session sets `CRANKY_INSTANCE` (or passes `--instance`) for its bar and for its commands.

| Command | Does |
| --- | --- |
| `cranky module reload [<name>]` | Reloads one module, or every module when no name is given. |
| `cranky module stats [<module>] [--json]` | Lists the render counters of every module the bar has run, or of the modules called `<module>` in every bar: renders, skipped renders, the time spent in each stage and how long ago the last render was. Slowest first, running modules before unloaded ones. See [`docs/observability.md`](docs/observability.md). |
| `cranky style reload [<name>]` | Reloads one style sheet (`base` reloads every module), or every module when no name is given. |
| `cranky surface hide\|show\|toggle [<name>...] [--monitor <output>]...` | Hides, shows or toggles named surfaces, on every output or only on the `--monitor` ones; with no name, those configured `visible = true`. `cranky bar` is its deprecated spelling, gone in 0.26.0. |
| `cranky events [--topic <topic>]...` | Prints the events of the running bar, one JSON line each as the bar writes it, until you interrupt it; `--topic` is repeatable and defaults to `surface`. Exits 1 when the bar goes away (or drops it for reading too slowly), 3 when no bar listens. |
| `cranky store clear <owner>...\|--all` | Deletes saved data and reloads the modules it belonged to; with no bar running it deletes the files itself. See "Saved data" in [`docs/modules.md`](docs/modules.md). |

A command prints nothing when the bar accepted it: the bar checks the name, queues the reload and answers, and does not make the command wait for the reload itself. Exit codes: `0` accepted, `1` the bar refused it (an unknown module, style, bar or output, for example) or the command failed, `2` a usage error, `3` no bar is listening on the instance's socket.

Only one bar can own a name. Starting a second `cranky` under a name in use stops with an error that suggests `--instance`; a socket a crashed bar left behind is replaced by the next start. A bar started before upgrading to 0.20 still owns `<display>.sock`, while a new client looks for `default.sock`: restart the bar after upgrading (`systemctl --user restart cranky`, or log out), since a package upgrade does not restart the user service. `just run` starts the bar as the instance `dev`, so a repo build runs next to your installed bar: reach it with `CRANKY_INSTANCE=dev cranky module reload`.

The protocol is one JSON object per line. A one-shot client sends `{"v":1,"cmd":"module.reload","args":{"name":"clock"}}` and reads back `{"ok":true}` or `{"ok":false,"error":{"code":"unknown_module","message":"..."}}`. A line is at most 64 KiB. The error codes are stable and the messages are not.

A connection stays open for more requests, so a client can send several and read the replies in the order it sent them. A request may carry an `id` of any JSON type, which its reply repeats (`{"ok":true,"id":7}`); it is left out of a reply when the request had none. Rules of a connection:

- A line that is not a valid request gets a `bad_request` reply and the connection stays open; a line over 64 KiB gets one and the connection is closed.
- A connection that sends no request for 30 seconds is closed, unless it is subscribed. When the client closes its writing side the bar answers what it already read and closes the connection. A tool that waits for the bar to close the connection after the reply (`nc -U`, `socat`) therefore waits for the 30 seconds: have it close its writing side (`nc -N`) or stop after one line.
- At most 16 connections are served at once; more are dropped.

`cranky events` does this for you and prints the event lines, so `cranky events | jq -c 'select(.data.visible == false)'` reacts to every bar that closes. It does not reconnect: when the bar quits it exits 1, and a script that wants to carry on starts it again. To do it yourself, subscribe: `{"v":1,"cmd":"events.subscribe","args":{"topics":["surface"]}}`. The reply is `{"ok":true}`, and from then on the bar writes an event line whenever a surface is shown or hidden, in between the replies to later requests: `{"event":"surface.visibility","data":{"surface":"main","output":"DP-1","visible":false}}`. Event lines have an `event` key and replies have `ok`, which tells them apart. Only changes are sent, not the current state, and a surface that appears or goes away with its output is not a change. A subscribed connection is not closed for being idle, but one that does not read fast enough to keep up (more than 64 events behind) is closed, so read events as they come. An unknown topic is a `bad_request`; the topics are `surface` and its deprecated spelling `bar`, which sends the same events as `bar.visibility` with the name under `bar`. The commands `bar.hide`, `bar.show` and `bar.toggle` are likewise still read beside `surface.*` until 0.26.0.

#### Reading and recording the stats

`cranky module stats` shows what each module costs (renders, time per stage, `running`, `dead` or `unloaded`), and `[stats] record = true` keeps it over days in a file in the state directory. The shapes, the states and the file line are in [`docs/observability.md`](docs/observability.md), along with the log level, the crash reports and what to attach to a bug report.

#### Customising a builtin

To change a builtin, copy it into your config directory and edit the copy; the bar reloads it when you save. These commands need no Wayland session and no running bar, and each prints the path of every file it writes.

| Command | Writes |
| --- | --- |
| `cranky module eject <name>…` | The module script into `modules/`. `--with-style` also writes the style sheet of the same name into `styles/`, `--engine lua\|rhai` picks the flavour (default `lua`), and `--all` ejects every builtin module. |
| `cranky style eject <name>…` | The style sheet into `styles/`; `--all` ejects every builtin one, `base` included. |
| `cranky lib eject <name>…` | The script library into `lib/`; `--engine lua\|rhai` picks the flavour (default `lua`) and `--all` ejects every builtin one. |
| `cranky image eject <name>…` | The image into `images/`, where it replaces the builtin that `ui.image` names `embedded:<name>`; `--all` ejects every builtin one (none yet). `cranky image list` shows which copy each name uses. |
| `cranky config eject` | The default `config.toml`, to the file `--config` or the config directory names. |

For example, `cranky module eject clock --with-style` writes `modules/clock.lua` and `styles/clock.css`. The copy is the builtin the bar would run without your override: from `--assets-dir` when given, else from the binary. An existing file is never overwritten unless you pass `--force`, and a refusal or an unknown name (the error lists the valid ones) exits 1 without writing anything.

#### Checking a setup

`cranky config check` validates a setup without starting the bar, for use before a restart and in CI for a config kept in a repository. It loads the config file, then every module the bar would load (the root, each enabled `[modules.*]` entry and the modules named in `left`, `center` and `right`) with its engine, runs each module's `init()`, and parses `base` and every style sheet those modules declare. It needs no Wayland session and no D-Bus; it uses the Wayland display when there is one, and honours `--config`, `--assets-dir` and `--instance` like the bar.

For a bar with content rules, the check loads the bar without them, with each rule alone and with all of them together. With a display it also reads the names of the connected outputs, over a connection that creates no surface and talks to no running bar, and loads the content each output the bar accepts would run. Without a display (CI, a tty, ssh), or when the compositor does not answer within 2 seconds, it says so in a `note:` line after the result, which is not a problem and does not change the exit code. To get the display-less result in a session, unset `WAYLAND_DISPLAY`.

It reports every problem, one line each as `<kind> <subject>: <message> (<file>)`, and prints `ok` when there is none. A broken script is reported even when a lower-priority copy (the builtin, say) would load in its place, and a style sheet that is missing or does not parse is a problem. A module that only a content rule, or a combination of rules, places or configures this way is named with its variant (`main[1,3]/clock`, the rules numbered from 1), in the subject and in a style sheet's `declared by`; any other module keeps its bare name. A config that cannot be loaded ends the check there, since it names the modules. Modules a script embeds at run time with `ui.module()` are not checked, and neither is a script file the bar cannot read (it falls back to the next copy, as the bar does). `--json` prints `{"ok": false, "outputs": ["DP-1"] or null, "problems": [{"kind": "config|module|style", "subject": "...", "path": "..." or null, "message": "..."}]}` instead (`outputs` is `null` when they were not read, and `[]` when none is connected); the keys are stable and the messages are not. Both go to stdout; the exit code is `0` for a valid setup and `1` for problems.

## Writing a module

The built-in modules (`bar`, `workspace`, `clock`, `calendar`, `metrics`, `metrics_card`, `mpris`, `mpris_card`, `battery`, `brightness`, `volume`, `systray`, `quick_actions`, `drawer_toggle`) and their stylesheets are built into the binary, so nothing is installed or copied on first run. Versions before 0.15 deployed them to `~/.local/share/cranky`; cranky no longer reads or writes that folder, and you can delete it. A file with the same name in `modules/` or `styles/` of the config directory (`~/.config/cranky` by default) takes precedence, and a new name adds a module you can place in a bar's `options` like any other. With `--assets-dir`, the order is your config directory, then that directory, then the binary.

A module is a Lua (`.lua`) or Rhai (`.rhai`) script that defines four functions:

```lua
-- ~/.config/cranky/modules/hello.lua (under $XDG_CONFIG_HOME/cranky when it is set)
local greeting = "hello"

function init()
	local options = config.module or config.options or {} -- [modules.hello]
	greeting = options.greeting or greeting
end

function metadata()
	return { subscriptions = {}, styles = { "hello" } } -- styles/hello.css
end

function refresh()
	-- called when a subscribed signal (e.g. "time") changes; read it from `signals`
end

function render(monitor)
	return ui.text({ class = "label", text = greeting })
end
```

The modules in [`assets/modules/`](assets/modules) show the rest of the API: `ui` (`flex`, `grid`, `text`, `progress`, `rect`, `image`, `module`, `popup`, `panel` and the click actions), `signals`, `config` and `sys`. Classes are scoped to the module, so `.label` in `hello.css` styles only `hello`. To share code or a style sheet between modules, see "Sharing code between modules" in [`docs/modules.md`](docs/modules.md).

## Development

See [`CONTRIBUTING.md`](CONTRIBUTING.md) for the setup, the gate a pull request must pass, and how issues and releases work, [`AGENTS.md`](AGENTS.md) for the rules, and [`docs/agents/architecture.md`](docs/agents/architecture.md) for how the parts work.
