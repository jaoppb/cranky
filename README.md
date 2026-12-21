# Cranky

[![CI](https://github.com/jaoppb/cranky/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/jaoppb/cranky/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/jaoppb/cranky)](https://github.com/jaoppb/cranky/releases/latest)
[![AUR](https://img.shields.io/aur/version/cranky)](https://aur.archlinux.org/packages/cranky)
[![License: MIT](https://img.shields.io/github/license/jaoppb/cranky)](LICENSE)

Cranky is a minimalist, performant, and modular bar for Hyprland, written in Rust. It is designed with a focus on low resource consumption, high performance, and ease of extensibility: every visual element, the bar included, is a small Lua or Rhai script you can override.

## 🚀 Features

- **Low Footprint:** Efficient CPU and memory usage using software rendering (`tiny-skia`) to shared memory buffers.
- **100% Modular:** Every visual element is a self-contained script module, and yours take precedence over the built-in ones.
- **Flexible Positioning:** Named bars on any edge of any monitor, several per monitor, with rules by monitor and focus, and hidden drawer bars that slide in; modules sit in `left`, `center` and `right` slots.
- **Styled with CSS:** Each module has its own stylesheet, scoped to it.
- **Hot Reload:** Editing the configuration, a module or a stylesheet takes effect without a restart.
- **Hyprland Integration:** Built-in workspace module with support for multi-monitor focus tracking.
- **High-Quality Typography:** Advanced text shaping and layout using `cosmic-text`.

## 🛠 Tech Stack

- **Language:** Rust, with modules in Lua (`mlua`) or Rhai
- **Runtime:** `tokio` (Asynchronous I/O)
- **Wayland:** `wayland-client` with `layer-shell` support
- **Layout and styling:** `taffy` and `lightningcss`
- **Rendering:** `tiny-skia` (2D graphics) and `cosmic-text` (Text)
- **System Integration:** `zbus` (DBus), `sysinfo`

## 📦 Installation

Cranky needs a Wayland compositor with layer-shell support; it is built for [Hyprland](https://hyprland.org/).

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

## ⚙️ Configuration

Cranky looks for its configuration file at `config.toml` in its config directory, `$XDG_CONFIG_HOME/cranky`. When `XDG_CONFIG_HOME` is unset, empty or not an absolute path, that is `~/.config/cranky`. The `modules/` and `styles/` folders mentioned below live in the same directory.

### Command line

`cranky` starts the bar; `cranky run` does the same, so an existing `exec-once = cranky` line keeps working. `cranky --help` lists the options and `cranky --version` prints the version. The global options are valid on every command, before or after it.

| Option | Variable | Meaning |
| --- | --- | --- |
| `--config <path>` | `CRANKY_CONFIG` | The configuration file. The flag wins over the variable, the variable over `config.toml` in the config directory, and that over the default bundled in the binary. A path you name must exist: a missing file stops the start instead of falling back to the bundled default. A relative path is read from the directory you start `cranky` in, and an empty value counts as not given. Only the file changes: `modules/` and `styles/` still come from the config directory, and the file is watched for edits wherever it is. |
| `--assets-dir <dir>` | `CRANKY_ASSETS_DIR` | Reads the builtin widgets and styles from `<dir>`, laid out like this repository's [`assets/`](assets) (`widgets/` and `styles/`), instead of from the binary, and reloads them when a file in it changes. The flag wins over the variable. The directory must exist, and a missing `widgets/` or `styles/` inside it is fine. A relative path is read from the directory you start `cranky` in, and an empty value counts as not given. Without it, the builtins come from the binary. |
| `--instance <name>` | `CRANKY_INSTANCE` | The name of this bar, made of letters, digits, `.`, `_` and `-`; anything else, and `.` or `..` alone, is a usage error (exit code 2). Default: `default`, whatever the session. It names the control socket, and only one bar can run under a name: see [Controlling a running bar](#controlling-a-running-bar). |

#### Seeing what is loaded

Three read-only commands show which copy of a module or style sheet the bar would load and which rule picked each path. They need no Wayland session and no running bar. Results go to stdout; without `--json` they are a table for people, whose layout can change.

| Command | Prints |
| --- | --- |
| `cranky module list` | Every module (builtin, in your `modules/` folder or in the assets directory) with its engine, where it loads from and the file. |
| `cranky style list` | The same for style sheets, without the engine. |
| `cranky config paths` | The config file, the config directory, the assets directory and the state directory of the instance (where its logs go), each with the rule that picked it and whether it exists. |

A module is shown once, as the copy the bar loads when no engine is pinned, in the order of `[resolution]` (see below; by default your override first, then the assets directory, then the binary, trying Lua before Rhai in each place), with a module that pins an `engine` in `[modules.<name>]` resolved for that engine. The text table ends with a `resolution:` line and the JSON has a `resolution` object with `order` and `prefer_engine`. The origin is `user`, `assets_dir` or `embedded`, and `path` is `null` for `embedded`. A script that fails to parse is still listed as the winner; the bar skips it at load time.

`--json` prints one JSON object whose keys are stable:

```json
{"modules":[{"name":"clock","engine":"lua","origin":"user","path":"/home/me/.config/cranky/modules/clock.lua"}],"resolution":{"order":"layer-first","prefer_engine":"lua"}}
{"styles":[{"name":"base","origin":"embedded","path":null}]}
{"config_file":{"path":"/home/me/.config/cranky/config.toml","origin":"default","exists":true},"config_dir":{"path":"/home/me/.config/cranky","origin":"xdg","exists":true},"assets_dir":{"path":null,"origin":"unset","exists":null}}
```

For `config paths`, `origin` is `flag`, `env`, `xdg`, `default`, `instance` (the state directory, named after the instance) or, for an assets directory nobody gave, `unset` (then `path` and `exists` are `null`). A path that does not exist is reported with `"exists":false` instead of stopping the command, so a wrong `--assets-dir` shows up here. The exit code is 0, or 2 for a usage error.

```toml
[bar.main]
size = 40
margin = { top = 8, right = 8, bottom = -8, left = 8 }

[bar.main.options]
left = ["workspace"]
center = ["clock"]
right = ["metrics", "systray"]

[rendering]
mode = "immediate"
fps_limit = 30

[popup]
behavior = "global"

[modules.clock]
format = "%H:%M:%S %d/%m/%Y"
# vertical_format = "%H\n%M"

# [modules.calendar]
# first_day_of_week = "sunday"   # or "monday"

[modules.metrics]
network = false
temperature = false

[modules.systray]
show_icons = true
show_titles = false
# max_items = 6
# empty_label = "systray: none"

[modules.battery]
low = 20
critical = 10
show_percentage = true

[modules.brightness]
step = 5
show_percentage = true
```

Every option a built-in widget reads, with its default, signals and functions, is in [`docs/widgets.md`](docs/widgets.md).

### Bars

A bar is a `[bar.<name>]` table. It has an edge (`top`, `bottom`, `left` or `right`), a size, a layer, and optionally the monitors it appears on; several bars can share a monitor, `[[bar.<name>.rule]]` changes one by monitor or focus, and a bar with `visible = false` is a drawer that `cranky bar toggle <name>` or a module slides in. [`docs/bars.md`](docs/bars.md) is the reference for every key, command and script API, with recipes (a bottom bar, a left sidebar, a different bar on the laptop panel, a keybind, a drawer) and how to move an old `[root]` config over with `cranky config migrate`. A worked drawer is in [`examples/drawer/`](examples/drawer).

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
| `cranky module stats [<module>] [--json]` | Lists the render counters of every module the bar has run, or of the modules called `<module>` in every bar: renders, skipped renders, the time spent in each stage and how long ago the last render was. Slowest first, running modules before unloaded ones. See [Reading the stats](#reading-the-stats). |
| `cranky style reload [<name>]` | Reloads one style sheet (`base` reloads every module), or every module when no name is given. |
| `cranky bar hide\|show\|toggle [<name>...] [--monitor <output>]...` | Hides, shows or toggles named bars, on every output or only on the `--monitor` ones; with no name, the bars configured `visible = true`. |
| `cranky events [--topic <topic>]...` | Prints the events of the running bar, one JSON line each as the bar writes it, until you interrupt it; `--topic` is repeatable and defaults to `bar`. Exits 1 when the bar goes away (or drops it for reading too slowly), 3 when no bar listens. |

A command prints nothing when the bar accepted it: the bar checks the name, queues the reload and answers, and does not make the command wait for the reload itself. Exit codes: `0` accepted, `1` the bar refused it (an unknown module, style, bar or output, for example) or the command failed, `2` a usage error, `3` no bar is listening on the instance's socket.

Only one bar can own a name. Starting a second `cranky` under a name in use stops with an error that suggests `--instance`; a socket a crashed bar left behind is replaced by the next start. A bar started before upgrading to 0.20 still owns `<display>.sock`, while a new client looks for `default.sock`: restart the bar after upgrading (`systemctl --user restart cranky`, or log out), since a package upgrade does not restart the user service. `just run` starts the bar as the instance `dev`, so a repo build runs next to your installed bar: reach it with `CRANKY_INSTANCE=dev cranky module reload`.

The protocol is one JSON object per line. A one-shot client sends `{"v":1,"cmd":"module.reload","args":{"name":"clock"}}` and reads back `{"ok":true}` or `{"ok":false,"error":{"code":"unknown_module","message":"..."}}`. A line is at most 64 KiB. The error codes are stable and the messages are not.

A connection stays open for more requests, so a client can send several and read the replies in the order it sent them. A request may carry an `id` of any JSON type, which its reply repeats (`{"ok":true,"id":7}`); it is left out of a reply when the request had none. Rules of a connection:

- A line that is not a valid request gets a `bad_request` reply and the connection stays open; a line over 64 KiB gets one and the connection is closed.
- A connection that sends no request for 30 seconds is closed, unless it is subscribed. When the client closes its writing side the bar answers what it already read and closes the connection. A tool that waits for the bar to close the connection after the reply (`nc -U`, `socat`) therefore waits for the 30 seconds: have it close its writing side (`nc -N`) or stop after one line.
- At most 16 connections are served at once; more are dropped.

`cranky events` does this for you and prints the event lines, so `cranky events | jq -c 'select(.data.visible == false)'` reacts to every bar that closes. It does not reconnect: when the bar quits it exits 1, and a script that wants to carry on starts it again. To do it yourself, subscribe: `{"v":1,"cmd":"events.subscribe","args":{"topics":["bar"]}}`. The reply is `{"ok":true}`, and from then on the bar writes an event line whenever a bar is shown or hidden, in between the replies to later requests: `{"event":"bar.visibility","data":{"bar":"main","output":"DP-1","visible":false}}`. Event lines have an `event` key and replies have `ok`, which tells them apart. Only changes are sent, not the current state, and a bar that appears or goes away with its output is not a change. A subscribed connection is not closed for being idle, but one that does not read fast enough to keep up (more than 64 events behind) is closed, so read events as they come. An unknown topic is a `bad_request`; `bar` is the only topic.

#### Reading the stats

`cranky module stats` prints one line per `<bar>/<module>` with the renders and skipped renders summed over the outputs, the milliseconds spent in `script`, `diff`, `layout` and `paint`, `TOTAL` (their sum, what the lines are sorted by, largest first) and `LAST`, the time since the latest render. A module that runs is `running`; one the configuration dropped keeps its numbers and is listed after the running ones as `unloaded`; adding it back continues its totals. A module with a copy whose task panicked is `dead` until it is reloaded, whatever else it is; it is listed after the running ones and the bar logs the panic as an error. Counters start at the first spawn of the module in this process and are never reset by a reload, and the copies of a module in one bar share one line. `<module>` is the bare script name (`clock`), and a name with no counters is an `unknown_module` error.

`--json` prints every key the table leaves out, on one line: `{"stats":{"modules":[{"module":"main/clock","state":"running","since_ms":86400000,"refreshes":{"time":420},"monitors":{"DP-1":{"renders":420,"skipped":380,"last_render_age_ms":812,"last_change_age_ms":60812,"stages":{"script":{"count":420,"total_us":51200,"max_us":900}}}}}]}}`. Durations are integers named `*_us` and ages `*_ms`. `stages` also has the dotted children `layout.styles`, `layout.tree`, `layout.floating`, `paint.bar` and `paint.floating`, which are inside their parent and are not counted twice in `TOTAL`; a stage that never ran has no key, and neither has a signal that never refreshed the module in `refreshes` (`time`, `hyprland`, `dbus`, `systray`, `metrics`, `mpris`, `battery`, `brightness`, `bars`). `monitors` holds a row for every output the module has rendered on; an output that is gone has `"state": "disconnected"` and keeps its numbers. Keys and states may be added in later versions and never renamed, so a script ignores what it does not know.

Over the socket it is `{"v":1,"cmd":"module.stats","args":{"name":"clock"}}` (`args` may be empty), and the payload is under `data.stats`. A reply never goes over the 64 KiB line limit: when the stats of every module do not fit, the bar answers the error `reply_too_large` and the message says to pass a module name. The bar answers on its one thread, so a bar frozen by a script does not answer. Against a bar from before this command, `cranky module stats` exits 1 with `the running bar is older than this client and has no stats; restart it`.

#### Recording the stats over days

The counters die with the process. With `[stats] record = true` the bar also appends them to a file, so you can see which module costs what over days:

```toml
[stats]
record = true        # default false: nothing is created or deleted while it is off
interval_secs = 60   # default 60, from 10 to 3600; anything else fails the load
```

Every `interval_secs` the bar appends one line per module that did something in that interval to `stats-<YYYY-MM-DD>.jsonl` in the state directory of the instance (`cranky config paths` shows it as `state dir`), beside `cranky.log.<date>`; the date is the UTC date of the line's `start`, like the log's. The file is private to you (mode 0600). A line is the change over one interval, not a total:

```json
{"v":1,"start":1797264000,"interval_s":60,"module":"top/clock","refreshes":{"time":60},"monitors":{"DP-1":{"renders":60,"skipped":55,"stages":{"script":{"count":60,"total_us":7300}}}}}
```

`start` is Unix seconds and `interval_s` the measured length, which is not always the configured one. `refreshes` and `monitors` have the shape of `module stats --json`, with `total_us` and no maximum, no ages and no state; anything that is zero is left out, so a module that only refreshed has no `monitors`, and a module that did nothing has no line. `stages` also has the dotted children (`layout.styles`, `paint.bar`, ...), which are inside their parent. Keys may be added in later versions and never renamed, and `v` changes only for a line that is incompatible, so a reader ignores what it does not know and sorts by `start`.

Recording starts when `record` becomes true, at boot or by a config reload, and writes nothing about the past. Turning it off by reload, changing `interval_secs`, and stopping the bar with SIGTERM, SIGINT or SIGHUP write the interval so far first. The newest 30 files named exactly `stats-YYYY-MM-DD.jsonl` are kept, today's among them, when recording starts and at each new UTC day; nothing else in the folder is ever deleted, and with `record = false` nothing is. At 20 modules busy every minute a file is about 5 MB, so up to about 150 MB for 30 days.

When a line cannot be written (the folder is not writable, the disk is full, something that is not a file has the name), the bar logs one warning and stops recording for `interval_secs`, then tries again with a fresh start, never writing what happened in between; each failed try doubles the wait, up to an hour, and the first line that is written logs one line saying recording works again. The bar keeps running throughout.

#### Customising a builtin

To change a builtin, copy it into your config directory and edit the copy; the bar reloads it when you save. These commands need no Wayland session and no running bar, and each prints the path of every file it writes.

| Command | Writes |
| --- | --- |
| `cranky module eject <name>…` | The module script into `modules/`. `--with-style` also writes the style sheet of the same name into `styles/`, `--engine lua\|rhai` picks the flavour (default `lua`), and `--all` ejects every builtin module. |
| `cranky style eject <name>…` | The style sheet into `styles/`; `--all` ejects every builtin one, `base` included. |
| `cranky config eject` | The default `config.toml`, to the file `--config` or the config directory names. |

For example, `cranky module eject clock --with-style` writes `modules/clock.lua` and `styles/clock.css`. The copy is the builtin the bar would run without your override: from `--assets-dir` when given, else from the binary. An existing file is never overwritten unless you pass `--force`, and a refusal or an unknown name (the error lists the valid ones) exits 1 without writing anything.

#### Checking a setup

`cranky config check` validates a setup without starting the bar, for use before a restart and in CI for a config kept in a repository. It loads the config file, then every module the bar would load (the root, each enabled `[modules.*]` entry and the modules named in `left`, `center` and `right`) with its engine, runs each module's `init()`, and parses `base` and every style sheet those modules declare. It needs no Wayland session and no D-Bus, and honours `--config`, `--assets-dir` and `--instance` like the bar.

It reports every problem, one line each as `<kind> <subject>: <message> (<file>)`, and prints `ok` when there is none. A broken script is reported even when a lower-priority copy (the builtin, say) would load in its place, and a style sheet that is missing or does not parse is a problem. A config that cannot be loaded ends the check there, since it names the modules. Modules a script embeds at run time with `ui.module()` are not checked, and neither is a script file the bar cannot read (it falls back to the next copy, as the bar does) or a Rhai `init()` that throws (the bar ignores it). `--json` prints `{"ok": false, "problems": [{"kind": "config|module|style", "subject": "...", "path": "..." or null, "message": "..."}]}` instead; the keys are stable and the messages are not. Both go to stdout; the exit code is `0` for a valid setup and `1` for problems.

## 🧩 Writing a module

The built-in modules (`bar`, `workspace`, `clock`, `calendar`, `metrics`, `mpris`, `battery`, `brightness`, `systray`) and their stylesheets are built into the binary, so nothing is installed or copied on first run. Versions before 0.15 deployed them to `~/.local/share/cranky`; cranky no longer reads or writes that folder, and you can delete it. A file with the same name in `modules/` or `styles/` of the config directory (`~/.config/cranky` by default) takes precedence, and a new name adds a module you can place in a bar's `options` like any other. With `--assets-dir`, the order is your config directory, then that directory, then the binary.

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

The modules in [`assets/widgets/`](assets/widgets) show the rest of the API: `ui` (`flex`, `grid`, `text`, `progress`, `rect`, `image`, `module`, `popup`, `panel` and the click actions), `signals`, `config` and `sys`. Classes are scoped to the module, so `.label` in `hello.css` styles only `hello`.

## 🧪 Development

See [`CONTRIBUTING.md`](CONTRIBUTING.md) for the setup, the gate a pull request must pass, and how issues and releases work, and [`AGENTS.md`](AGENTS.md) for the architecture and the rules.
