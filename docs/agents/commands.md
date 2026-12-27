# Commands

The recipes and the hook behaviour that "Commands" in [`AGENTS.md`](../../AGENTS.md) leaves out. The everyday recipes, and the devShell every recipe runs in, are there.

| Task | Command |
| --- | --- |
| Docs | `just doc-check` (`cargo doc` with private items, warnings denied) |
| Architecture gate | `just arch-check` (= `cargo test --test architecture`) |
| LOC limit | `just loc-check` (= `scripts/lint-loc.sh`) |
| Dependencies | `just deps-check` (`cargo deny check` against `deny.toml`; needs the network) |
| PKGBUILDs | `just pkgbuild-check` (`tools release arch check`, offline: declared lines, bash syntax, `makepkg --printsrcinfo` when installed) |
| Workflows | `just workflows-check` (actionlint, with shellcheck, then `just actions-check`: the `uses:` pins against `[actions]` of `tools.toml`; needs the network) |
| Coverage | `just coverage-check` (fails under 80% lines), `just coverage` (HTML report) |
| Benchmarks | `just bench` (criterion, `crates/app/benches/benchmarks.rs`, on the devShell's two pinned font directories), `just bench-check` (compile only) |
| Cost | `just cost [binary] [config]` (start-up and memory of a release build in a private bus and headless sway, `scripts/cost.py`; see "Cost" in `CONTRIBUTING.md`) |
| Profiling | `just record-profile` (builds the `profiling` profile; samply's options go in `SAMPLY_ARGS`, as in `SAMPLY_ARGS='-d 10' just record-profile`, and the recipe's arguments go to cranky) then `just analyze-profile` (see the `analyze-profile` skill in `.agents/skills/`) |
| GitHub audit | `just issues-check`, `just repo-check`, `just repo-milestones-sync`, `just project-cards-check`, `just project-cards-sync`, `just project-settings-check`, `just project-settings-sync`, `just actions-check` (see `CONTRIBUTING.md`) |
| Release | `just release-issue <major|minor|patch|X.Y.Z>`, then `just release-bump <major|minor|patch|X.Y.Z> <issue>` (see "Releasing" in `CONTRIBUTING.md`); `just release-check` builds the release tarball and the three AUR packages as `release-check.yml` does (needs docker) |

## Compile cache

`just sccache-stats` shows the hit rate of the compile cache the devShell wraps `rustc` with (`RUSTC_WRAPPER=sccache`, shared by every worktree; CI empties it and keeps `Swatinem/rust-cache`).

## Git hooks and the gate record

`lefthook.yml` calls the recipes: `lint-fix`, `fmt` and `lint` in sequence, `arch-check`, and `loc-check` pre-commit; pre-push it runs `scripts/gate.sh push` (through `.lefthook/pre-push/gate.sh`).

A successful `just check` records the tree of `HEAD` in the worktree's own git directory (`cranky-gate-passed`), only when the worktree, untracked files included, was clean before and after; starting a run removes the record. The pre-push hook then runs only `just deps-check workflows-check` (both read the network, so they can start failing on unchanged code) when the push is one ref, the checked-out branch at `HEAD`, the worktree is clean and the tree of `HEAD` is the recorded one. Anything else (another ref, a tag, a delete, several refs, no readable record, any change) runs the full `just check`.
