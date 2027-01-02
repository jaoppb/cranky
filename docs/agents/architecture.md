# Architecture

How the parts work. The folder map, the shape of a crate and the rule that binds the two script engines are under "Architecture" in [`AGENTS.md`](../../AGENTS.md).

## Startup (`crates/app/src/app/bootstrap/`)

`crates/app/src/main.rs` only calls `cranky::app::run()`, which builds the Tokio runtime and then: reads env → loads config → builds `SignalHub` → creates four mpsc channels (`DisplayCommand`, `LayoutEvent`, `UiCommand`, `SystemCommand`) → builds `WaylandAdapter` + `ModuleRegistry` → `CrankyApp::new` loads and spawns modules → conditionally starts secondary adapters (DBus/MPRIS/SNI/metrics/Hyprland/time) based on `app.active_signals()` → `app.run(...)`. Adapters only start if some loaded module actually subscribes to their signal. The notification service is the exception: it starts and stops with `[notifications] enabled`, at boot and on a reload (`bootstrap/notifications.rs`), on a thread of its own with its own runtime, whatever the modules subscribe to.

## Signals (`crates/shared/events/src/signals/`)

`SignalHub` owns one `tokio::sync::watch` channel per state source — config, hyprland, time, dbus, systray, metrics, mpris, module sizes, monitor scales, module errors — plus a broadcast channel for pointer events. `SignalKind` (Time, Hyprland, DBus, Systray, Metrics, Mpris) is what modules declare in their `metadata()`; a module is only woken for signals it subscribes to.

## Modules are scripts, and each one is an actor

Every visual element — including the bar itself (`bar.lua`) — is a Lua or Rhai script in `assets/modules/`, embedded in the binary via `include_str!` (`crates/shared/embedded/`, which also embeds the script libraries of `assets/lib/` and the style sheets of `assets/styles/`) and never written to disk. User overrides live in `modules/` (and `lib/` for libraries, which `require` and `import` load) of the cranky config directory (`$XDG_CONFIG_HOME/cranky`, else `~/.config/cranky`, resolved once in `AppEnvironment::config_dir`) and take precedence over the embedded copy. `EngineSelection::Auto` tries Lua then Rhai; `EngineSelection::Explicit` pins one.

The Rust side sees a module only through `AnyModulePort` (`crates/features/module_runtime/src/ports/module.rs`): `init`, `subscriptions`, `dbus_subscriptions`, `styles`, `style_sheets` (its own sheets and those its libraries declare), `refresh`, `render(monitor) -> VNode`, `call_function`, `call_function_with_args`.

Script-side contract: define `init()`, `metadata()` (returns `subscriptions` + `styles`), `refresh()`, `render(monitor)`. Globals injected: `ui` (element constructors `flex`/`grid`/`text`/`progress`/`rect`/`image`/`module`/`popup`/`panel`, plus `ui.action.exec|call|systray`), `signals`, `config`, `sys`. `ui.module(name)` embeds a child module — that's how `bar.lua` composes the left/center/right slots.

`ModuleRegistry::spawn_all` gives each module its own `EventLoop` task (`crates/features/module_runtime/src/adapters/event_loop/`) with its own `RenderPipeline` and its own Wayland (sub)surface, addressed by `(ModuleId, MonitorId)`.

## Render pipeline (per module, per monitor)

`crates/features/module_runtime/src/domain/render_pipeline/`: script `render()` produces a `VNode` tree → **diff** against the previous tree (`crates/features/render/src/vdom/adapters/differ.rs`) → **layout** via taffy (`crates/features/render/src/layout_engine/adapters/taffy/`), with CSS resolved by lightningcss (`crates/features/render/src/styling/`) → **paint** into a tiny-skia canvas → `SurfaceManagerPort::submit_buffer` writes into a shared-memory buffer (`crates/adapters/wayland/src/adapters/shm.rs`).

State kept per `MonitorId`, so multi-monitor is a first-class dimension throughout — module state, popups, sizes, and interactions are all keyed by monitor.

`RenderingMode` (`[rendering]` in config) is either `Immediate { fps_limit }` or `Timebased { duration_ms }`.

## Showing a surface (`crates/app/src/app/state/holds/mod.rs`)

A show of a hidden surface waits until its content is measured. So does a first map (start-up, a config reload, a new output, a new content variant) of a surface whose width or height is `"auto"`; a surface of fixed size maps at once, since measuring cannot change it. Every change to which surfaces are shown goes through `publish_bar_states`: a site that would go from hidden to shown, or is published for the first time with an `auto` size, is **held** and stays published as hidden, so `signals.surfaces` and the visibility events of the control socket say "shown" only of what is on screen. A `cranky surface` client is answered at once; a hide or a toggle of a held surface cancels the hold. The adapter takes a surface nothing has published yet as hidden, so none appears before the app says so.

1. The app sends each module of the surface a numbered request (`LayoutSender::request_render`): the root of each variant shown and everything embedded.
2. The module applies the signals and bounds it has waiting, renders every monitor, and answers with `LayoutEvent::Rendered` on the queue its size reports went through, so the app has read those sizes when it reads the answer.
3. A round in which a size, the bounds of a child or the set of modules changed is followed by another. The first quiet round releases the surface, and so does 250 ms (`HOLD_LIMIT`), with a warning that names the modules that did not answer. Each release is logged at debug with its time, rounds and reason.
4. The app publishes the surface as shown. The Wayland adapter takes the frames already queued, asks for the size it recorded while the surface was hidden, and attaches nothing until it has a frame of the configured size. A transition in starts with that first buffer.

### Resizing a surface (`holds/resize.rs`)

A surface on screen that wants another size keeps its old one until the content of the new one is painted, so the compositor never stretches the old picture into it. Only a new size waits, and so does a frame marked as measuring differently on a surface with an `auto` side; margins, anchors, the exclusive zone and the layer go out at once.

1. The Wayland adapter keeps the size it wants, and the frames of that surface, and gives the modules the new bounds to paint. The app reads the waiting surfaces after each wakeup (`DisplayServerPort::waiting_surfaces`) and holds each one.
2. The rounds, the 250 ms limit and the logging are those of a show (`resize held`). A size other than the one already held is a change in its round, and does not move the deadline. A hide cancels the hold, and the adapter keeps the waited size for the next show.
3. On release (`DisplayServerPort::release_surfaces`) the adapter commits the new size together with the frames painted for it. With no frame of that size it sends the size alone. A configure that answers a size a later request replaced is only acknowledged.

## Styling

CSS files in `assets/styles/`, embedded like modules and resolved per module — a module declares its sheets in `metadata().styles`, and a library it imports declares its own the same way. The declarations live in the module's `LibraryRecord`, which is shared and only grows: `style_sheets()` puts the library sheets before the module's, and a late import makes the render pipeline and the module's resolver (`crates/app/src/app/registry/live_styles.rs`) restyle without a reload. Classes are scoped per module (convention 7 of [`AGENTS.md`](../../AGENTS.md)). Element tags (`bar`, `text`, `flex`, …) and pseudo-classes (`:focus`, `:hover`) are selectable.

## Hot reload

`notify` watchers on the config file, the config directory's `modules/`, `lib/`, `styles/` and `images/` push `SystemCommand::ReloadModule` / `LibraryChanged` / `ReloadStyle` / `ReloadImage` into `CrankyApp`'s system channel, which rebuilds the affected modules in place. Editing a module script, CSS file or image requires no restart.
