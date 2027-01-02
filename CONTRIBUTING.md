# Contributing to Cranky

This is the procedure: how to set up, file an issue, open a pull request and cut a release. The rules it relies on (conventions, hard constraints, commands, labels, branch and commit naming, the gate) are in [`AGENTS.md`](AGENTS.md) and the files under `docs/agents/` it points to, and apply to humans and agents alike. Read it before your first change.

## Setup

1. Install [Nix](https://nixos.org/download/) with flakes enabled, and clone the repository.
2. Enter the devShell, either by hand or through [direnv](https://direnv.net/):

   ```bash
   nix develop    # or, once: direnv allow
   ```

   The devShell provides everything the gate needs, at the versions `flake.lock` pins: the Rust toolchain from `rust-toolchain.toml` (`stable`, the release `flake.lock` pins), `just`, `lefthook`, `cargo-deny`, `cargo-llvm-cov`, `actionlint`, `shellcheck`, `git-lfs`, `tools` and `gh`, and `dbus-daemon`, `sway` and `grim` for the integration tests. Nothing else needs installing.

   Every `just` recipe refuses to run outside the devShell (see "Commands" in `AGENTS.md`). From outside, run `nix develop -c just <recipe>`.
3. Install the git hooks, and turn on Git LFS for the clone (the golden images are stored in it):

   ```bash
   just setup
   git lfs pull    # fetches the images if the clone was made without git-lfs
   ```

4. Check that everything works with `just check`.

To see a change to a module or style without rebuilding, start the bar with `just run`. It sets `CRANKY_ASSETS_DIR` to the repository's `assets/`, so the bar reads `assets/modules/` and `assets/styles/` from disk and reloads a file when you save it. Your own overrides in `~/.config/cranky` still win over them, so move one aside if an edit seems to have no effect. `just run-release` runs the builtins compiled into the binary, as a release does, unless `CRANKY_ASSETS_DIR` is already set in your shell. Outside `just`, pass `--assets-dir <dir>` or set `CRANKY_ASSETS_DIR`.

### GitHub access for the audit recipes

`just issues-check`, `just repo-check`, `just project-cards-check`, `just project-settings-check` and `just actions-check` read GitHub through `gh`, so run `gh auth login` first. `just repo-check` also audits the merge settings, which only an account with push access can see. `just project-cards-sync` and `just project-settings-sync` write to the Project board and need the `project` scope: `gh auth refresh -s project`. A contributor without that scope can skip these recipes; the maintainer runs them.

## Before you push

Run the gate that "Issues, branches and commits" in `AGENTS.md` describes: `just check`, plus the extra recipes it names for your kind of change.

Commit first, then run `just check`: a pass on a clean worktree is recorded, and the pre-push hook then runs only the two network checks, `deps-check` and `workflows-check`, instead of the whole gate again. It says which it does and why; the rules are in [`docs/agents/commands.md`](docs/agents/commands.md).

## Golden images

`just check` draws every built-in module under the cases of `crates/app/tests/golden/matrix.rs`, with fake signals and the pinned font and no compositor, and compares each image with its reference under `crates/app/tests/golden/references/`. It also checks that each Rhai script renders the same tree as its Lua one.

- **Beyond the cases** (#566): the default bar composed from its modules (both orientations, scales 1 and 2) and the composed `quick_actions` panel; one image per `:hover` or `:focus` selector of a module's sheets, on the first element it matches, which must differ from the same render with the state off; and one per place of a script that builds a tooltip (`PLACES` in `tooltips.rs`, approved by the maintainer). A selector no case matches, a rule that changes nothing, a `class = "tooltip"` a script builds that the table does not declare, and a declared tooltip its row does not draw each fail.
- **Layout invariants** (#551), in the same test target, read the laid-out tree of every row, of the composed bar at scales 1 and 2 and of the composed `quick_actions`, not the pixels: every node lies inside its parent's content box (less its border and padding); in a flex container with `align-items: center` the children's centres differ by one physical pixel at most; every text fits its box; a bar module's root is no thicker than the bar; a popup or panel fits a 1280x720 output beside the bar; an embedded module is no larger than its frame. A `display: none` subtree is skipped. There is no exemption list and no warning level: fix the sheet or the script. The standalone rows of `bar` and `quick_actions` are read composed.
- **The composed trees** are `composed::bar(&painter, orientation, zoom)` and `composed::quick_actions(&painter)`: the parent's laid-out tree, each embedded module's tree with where its parent placed it, and the image.
- **A mismatch** fails with the module, the case, how many pixels differ and where, and writes the actual and diff images under `target/golden/`.
- **To accept a deliberate change**, run `just golden-update`, which also deletes the references no case owns, look at the images it changed, and commit them with the change that caused them. Nothing updates them on its own.
- **To see everything at once**, run `just gallery` and open `target/gallery/sheet.png` or `target/gallery/index.html`.
- **Git LFS:** the references are in LFS (`.gitattributes`). `just setup` turns on its filters for your clone, and lefthook's hooks upload the objects when you push. A test that finds a pointer where an image should be tells you to run `git lfs install --local` and `git lfs pull`. A fork needs LFS storage of its own to push new references.
- **The cases are fixed:** adding or dropping one needs the maintainer.

## Cost

What a change costs in start-up time and memory is measured with `just cost`, on a quiet machine. It is not a CI check.

```bash
just cost                                    # a locked release build of the checkout, with config.toml
just cost path/to/cranky path/to/config.toml # a binary as it is, with another configuration
```

Each run has a private `dbus-daemon`, a headless sway and a `HOME` of its own, and only the two font directories the devShell pins, so your bar, buses and compositor are not touched. It prints one JSON line per metric, with the median, `min`, `max` and `spread`:

- **Start-up** (`exec_to_first_commit`, median of 10): from starting the process to the first surface commit that follows an attached buffer.
- **Memory** (`Pss`, `Rss`, `Pss_Anon`, median of 5): from `/proc/<pid>/smaps_rollup`, 10 s after that first frame.

**The budget** (decided in #623):

- **A part that is off** in the configuration keeps the median start-up within 1 ms, and the median PSS within 0.7 MB, of a baseline measured in the same session on the same machine. `just cost` compares nothing: build the baseline binary (the commit the change starts from), measure it and yours one after the other, and compare the medians.
- **A part that is on** has a ceiling of its own, stated in its issue and measured the same way. Notifications: idle, at most 3 ms and 1 MB over the baseline; with 10 toasts open, at most 6 MB over; ten seconds after the last toast closed, within 1 MB of idle.

State the numbers, the commits and what else the machine was doing in the pull request.

`scripts/cost.py` has more modes, run from the devShell as `python3 scripts/cost.py <mode> <binary> <config>`:

- `startup` and `memory` are the two halves of `just cost` (`--runs`; `memory` also `--settle` and `--after "<command>"`, run after the first frame).
- `hold` keeps the bar up for `--seconds`, under a `--wrap` such as `"heaptrack --record-only -o heap"` for a heap profile of the profiling build (`cargo build --profile profiling --locked`, then `target/profiling/cranky`). Without `--record-only`, heaptrack opens its GUI on the sandbox's invisible sway and the run times out.
- `shell ... -- <command>` runs a command in the sandbox of a running bar, with `CRANKY_PID` and `SANDBOX` set.

All of them take `--assets <dir>`, copied over the configuration directory, for the user scripts and styles a part needs.

## The Figma file

[Cranky in Figma](https://www.figma.com/design/b0g7xJzMHDk0mgPkMXhjep) (view-only; the maintainer edits) is a **design surface** for exploring layouts, **not the source of truth**: `assets/styles/base.css` and the golden images are what `just check` enforces, and no sheet or script is generated from the file.

It holds the tokens of `base.css` as variables, with one mode per theme (Blunt block and Rusted machine), the shared components, and an editable rebuild of each built-in module. A built-in module that is new, or whose look changes, is drawn there first and approved by the maintainer before its code is written (see "Design before code" in `AGENTS.md`). If you cannot edit the file, put a picture of the proposed look in the issue instead. The pull request carries the `just golden-update` either way.

Frames are approximations of what Cranky draws:

- **Font:** Figma's server has Martian Mono, not MartianMono Nerd Font Mono, so icons are vectors taken from the Nerd Font.
- **Layout:** taffy and Figma's auto layout do not treat flex and rounding alike.
- **Weight:** a rebuild sets each text in the Martian Mono style of the weight its sheet declares with `font-weight`, Regular where it declares none.

**Keeping it in step:** after the merge, whoever wrote a pull request that changes `base.css` runs the [`figma-sync`](.agents/skills/figma-sync/SKILL.md) skill, and whoever drew a change moves the approved frames into the rebuild (see [`docs/agents/figma.md`](docs/agents/figma.md)). If you cannot (you need edit access), say so in the pull request and the maintainer does it.

## Filing an issue

Open a new issue and pick the form for its type: Feature, Fix, Chore, Docs, Refactor or Spike. Each form applies its `type:*` label and title prefix. Blank issues are disabled. Fill in:

- **Description:** what and why.
- **Dependencies:** the issues that must close first, or "None.".
- **Definition of Done:** checkable outcomes.

A form cannot apply an `area:*` label or set a milestone, so the issue still needs triage after you file it. The maintainer adds one `area:*` label, the release milestone and, when it groups with other work, a parent (see "Issues, branches and commits" in `AGENTS.md`). Until then the **Tools** workflow fails its `issues-check` run, and GitHub may email you that the run failed. That is expected, and there is nothing for you to do.

## Issue lifecycle

Every issue is a card of the public Project board [Cranky](https://github.com/users/jaoppb/projects/7). New issues are added to it by the board's built-in auto-add workflow. The board must stay **public**: CI's `issues-check` reads it with the workflow's default token, and that job fails if the board is private.

The card's Status follows the `builtin:cosmo` preset that `tools.toml` names:

| Status | When |
| --- | --- |
| Backlog | The default, and where an issue stays until it is triaged and unblocked |
| Ready | One `type:*` label, an `area:*` label, a milestone, the board fields Priority (`P0`–`P3`) and Effort (at most 8), no open blocker, and no unstarted parent that is not an epic |
| In progress | Moved here by hand when work starts |
| In review | An issue with a linked pull request that is started, or that passes the Ready gate |
| Done | The issue is closed |

Epic cards are never moved by the sync; they are moved by hand.

Nothing in CI moves the cards. The maintainer runs, locally:

- `just project-cards-check`, which prints the moves the cards need and the frozen cards, and writes nothing. `just project-cards-check --explain <issue>` shows why a card stays where it is.
- `just project-cards-sync`, which writes the moves.
- `just project-settings-check` and `just project-settings-sync`, which compare and apply the Project's title, visibility and fields (Status, Priority, Effort) declared in `tools.toml`.

The branch ruleset `main` (the 11 required checks) is declared under `[github.rulesets]` and applied by the maintainer with `tools repo rulesets sync`; `just repo-check` reports drift. `just actions-check` audits the pins of the workflows and runs as part of `just workflows-check`. Every external `uses:` is pinned as `<commit sha> # vX.Y.Z`: the commit the version tag points to, not the SHA of an annotated tag object.

A local `just issues-check` also reports an issue missing from the board. CI's run skips that rule, because nothing in CI adds cards.

## Pull requests

1. Branch from `main` with the name `AGENTS.md` gives (`<type>/<issue>`). Move the issue's card to In progress by hand (until #97 automates it).
2. Commit following `AGENTS.md`, and make sure `just check` passes.
   If the change alters what a user or a script author sees (a command or flag, the config, the scripting API, a behaviour, a removal, a notable fix), add a line for it under `## [Unreleased]` in `CHANGELOG.md` in the same pull request, under `Added`, `Changed`, `Deprecated`, `Removed`, `Fixed` or `Security`. Internal changes (refactors, tests, lints, CI, docs) get no entry. The `Changelog Entry` check (`changelog.yml`, `just changelog-check`) fails a pull request that touches `crates/`, `assets/` or `config.toml` without touching `CHANGELOG.md`; a pull request that needs no entry (a refactor under `crates/`, say) carries the `skip-changelog` label, and adding or removing the label re-runs the check. It is not one of the required checks.
   Text a user reads (the README, `docs/`, a message in the bar) follows "Wording" in [`docs/brand.md`](docs/brand.md), and a change to how a built-in module looks follows its colour, type and shape rules.
3. Open the pull request against `main`. The template asks for `Closes #<n>`, what changed, notes for the reviewer, and the test plan. Dependent changes can go out as a stack of pull requests, each based on the one below it.
4. The 11 required checks must be green. The `test` job can fail once on the runner without a code cause; re-run the failed job once before investigating.
5. The maintainer merges, with a merge commit.

## Releasing

Maintainers only. A release is a version bump merged like any other change; merging it tags and releases:

1. From the devShell, run `just release-issue <major|minor|patch|X.Y.Z>`. `tools release issue` reads the current version from `origin/main` and files the bump issue as `[release.issue]` of `tools.toml` declares it (title, labels, the body in `.github/release-issue.md`), on the milestone of `vX.Y.Z` and the board, or reuses the open one. It appends the `<!-- tools:release-issue version=X.Y.Z -->` marker that `just repo-check` recognises the issue by, so do not file it by hand. `--dry-run` prints the plan.
2. Run `just release-bump <major|minor|patch|X.Y.Z> <issue>`. `tools release bump` starts from `origin/main`, writes the version into `Cargo.toml` and `Cargo.lock`, renames `## [Unreleased]` in `CHANGELOG.md` to `## [X.Y.Z] - YYYY-MM-DD` with an empty one above it, sets the milestone of `vX.Y.Z` to `state = "closed"` in `tools.toml`, writes `pkgver` and `pkgrel` into `contrib/arch/PKGBUILD` and `contrib/arch/PKGBUILD-bin`, and commits that on `chore/<issue>`. The checksums are left alone: the release workflow writes them once the release is published (`cranky-git` takes its version from the tags). It then runs the `verify` command of `[release.bump]` in `tools.toml` on that commit (`just check`, the gate), pushes the branch and opens the pull request. It refuses a version that is not greater than the current one, and a milestone with open issues or pull requests other than the bump issue: close or move them first. `--dry-run` checks every precondition and prints the plan. Release candidates are not supported: the PKGBUILDs have no pre-release version.
3. Merge the pull request once the checks pass. Leave the GitHub milestone open: `just repo-check` reports a `pending close` instead of drift while nothing but the bump issue is open in it. The bump touches the release inputs, so the optional **Release check** workflow also runs: it builds the release tarball and the AUR packages the way the release will, and also `cranky-git`, which the release does not publish. `just release-check` does the same locally (it needs docker).
4. Once the release is published, run `just repo-milestones-sync` from an up-to-date `main`: it closes the milestone on GitHub.

Nobody pushes a tag. `tag-release.yml` runs when a push to `main` changes `Cargo.toml`: `tools release tag push` tags the pushed commit only when that push changed the version, then the workflow calls `release.yml` with the tag. The tag is never moved.

`release.yml` runs the full CI gate, writes the release notes (the `## [X.Y.Z]` section of `CHANGELOG.md`, which is what `## [Unreleased]` held when the bump renamed it, so the GitHub release notes are never generated from the pull requests; its relative links made absolute at the tag) after checking that the tag is the Cargo version, then builds the binary outside Nix, in the `debian:bookworm` image `scripts/release/common.sh` pins, with the latest stable Rust `rust-toolchain.toml` names and `--locked`. The binary runs on glibc 2.36 or newer and needs `libxkbcommon`. It must start on Arch Linux and on that image before the GitHub release is published with those notes. Both AUR packages, `cranky` and `cranky-bin`, are then built, installed and started in an Arch Linux container before either is published, with `tools release arch publish` and the `AUR_SSH_KEY` secret of the `aur-release` environment (the prepared PKGBUILDs replace the checked-in ones for that step; `release-check.yml` runs it with `--dry-run`). `cranky-git` is not part of a release: `.github/workflows/aur-git.yml` builds, installs and starts it the same way, then publishes it, whenever a change to `contrib/arch/PKGBUILD-git` reaches `main` (or when the workflow is run by hand from `main`: `gh workflow run aur-git.yml --ref main`).

If something goes wrong:
- A failed run of `release.yml` is fixed by re-running its failed jobs.
- A tag that was not created or released is recovered by running **Tag Release** by hand from `main`: `gh workflow run tag-release.yml --ref main -f tag=vX.Y.Z` (with `-f ref=<commit>` to tag a commit other than `main`'s head). It creates a missing tag, or releases an existing one as it is, and never moves one.
- Once the GitHub release exists, a fault that needs a code change gets a new patch version, never a moved tag.

## Labels

The labels `tools.toml` declares. `just repo-check` fails when this list, the one in `AGENTS.md` and `tools.toml` disagree.

<!-- labels:start -->
- `type:feat`
- `type:fix`
- `type:chore`
- `type:docs`
- `type:refactor`
- `type:spike`
- `area:wayland`
- `area:rendering`
- `area:scripting`
- `area:modules`
- `area:tooling`
- `area:docs`
- `epic`
- `skip-changelog`
<!-- labels:end -->
