# Code rules

The detail behind "Hard constraints" in [`AGENTS.md`](../../AGENTS.md). The limits to write within are there and are not repeated here; this file says where they are set, what enforces them and how to meet them.

## Toolchain and lint tables

- **Pinned toolchain** (`rust-toolchain.toml`): `stable` with `rustfmt` and `clippy`, which `flake.lock` (`rust-overlay`) pins to one release in the devShell and CI; `nix flake update` moves it. The gate is only meaningful on that pinned release.
- **Lint groups at deny** (`[workspace.lints]` in the root `Cargo.toml`, which every member inherits with `[lints] workspace = true`): rustc `unused`, `rust_2018_idioms`, `future_incompatible`; clippy `all`, `pedantic`, `nursery`, `cargo`.
- **`cargo` group**: a crate that appears twice in `Cargo.lock` must be listed in `allowed-duplicate-crates` (`clippy.toml`) and in the `skip` entries of `deny.toml`, which records why.
- **Docs build clean**: `[lints.rustdoc]` denies `all`, and `just doc-check` (part of `just check`) runs `cargo doc` with private items and warnings denied, so a broken intra-doc link fails the gate.

## Identifiers, size and shape

- The thresholds are set in `clippy.toml`: `min-ident-chars-threshold`, `single-char-binding-names-threshold`, `max-fn-params-bools`, `max-struct-bools`, `too-many-arguments-threshold`, `too-many-lines-threshold`, `cognitive-complexity-threshold` (`clippy::cognitive_complexity`, forbidden) and `excessive-nesting-threshold` (`clippy::excessive_nesting`, forbidden).
- Bring a function under them with early returns, `let ... else`, `?`, iterator adapters, or a helper named after the one job it does.
- **Logging wrappers:** a `tracing` macro expands into branches that `cognitive_complexity` counts against its caller, which is why a log call can tip a function over its limit.

## Lint suppressions and macros

- **Zero lint exceptions** is held by `allow_attributes` and `allow_attributes_without_reason`, both forbidden, and by `no_source_file_suppresses_a_lint` in `crates/app/tests/architecture.rs`, which scans `crates/`.
- **A macro that emits an `allow`** for a forbidden lint does not compile, because `forbid` turns it into a hard error (`E0453`). In place of `#[tokio::test]` and `#[tokio::main]`, tests use `cranky_test_utils::block_on`; in place of `mockall`, ports get hand-written fakes; in place of `#[tracing::instrument]`, use an explicit span; in place of clap's derive macros, the parser in `src/app/cli` uses clap's builder API.

## Public surface

- The lints are in `[lints.rust]`, at forbid: `unreachable_pub`, `missing_debug_implementations` and `missing_docs`.
- **Visibility:** an item is private, `pub(super)` or `pub(in crate::…)` inside a module nothing outside reaches, and `pub(crate)` only inside a `pub` module chain, because `clippy::redundant_pub_crate` rejects it anywhere else (and rejects `pub(super)` right below a crate root). `pub` is for what another crate uses (`crates/app/src/main.rs`, `crates/app/benches/`, `crates/app/tests/integration`, and every other crate for the crates built on it), and for the `pub` module chain that `pub(crate)` items need.

## The crates that deviate

The `unsafe` code in `crates/shared/unsafe` is the shm memory mapping, the private keymap file read and the `Send` taffy tree. That crate's lint table is the workspace one without `unsafe_code` and with `clippy::non_send_fields_in_send_ty` off; `member_crate_lints_differ_only_where_unsafe_requires` keeps the two in step. The other deviating member is `crates/shared/test-utils`, whose table is the workspace one minus the seven lints `clippy.toml` already relaxes in tests (`unwrap_used`, `expect_used`, `panic`, `indexing_slicing`, `print_stdout`, `print_stderr`, `dbg_macro`), kept in step by `test_utils_lints_differ_only_by_test_relaxations`; it is only ever a dev-dependency, which `test_utils_is_only_a_dev_dependency` checks. Every other member, `crates/shared/time` included, inherits the workspace table, which `every_other_member_inherits_the_workspace_lints` checks; a third deviating member fails the gate.

## File size

The 400-line limit skips `#[cfg(test)]` blocks, and test-only files too: anything inside a `tests/` directory or named `tests.rs`/`tests_*.rs`. It is enforced by `verify_file_loc_limits` in `crates/app/tests/architecture.rs` and `scripts/lint-loc.sh`. 400 fits the cohesive units this codebase has (most run 250–400 lines).

## Layers

Each unit is a crate whose manifest lists the units it depends on, so cargo itself refuses a dependency cycle and an upward dependency. `arch-lint.toml`, checked by `arch_lint::check!()` in `crates/app/tests/architecture.rs`, keeps the hexagon inside a feature crate. The architecture gate also keeps the dependency table honest through the lint-table tests above.
