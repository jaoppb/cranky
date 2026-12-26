# Recipes run only inside the flake devShell (`nix develop`, or direnv with `.envrc`), so a local
# run and CI use the same tools, at the versions flake.lock pins. just evaluates every assignment
# before it runs a recipe, so this guard covers all of them, new ones included; `just --list`
# evaluates nothing and works anywhere. flake.nix sets CRANKY_DEVSHELL.
_devshell := if env("CRANKY_DEVSHELL", "") == "" { error("run just inside the flake devShell: 'nix develop -c just <recipe>', or enter it with 'nix develop' or 'direnv allow'") } else { "" }

[private]
default:
    @just --list --unsorted

# Run cargo build in debug mode
[group('build')]
build:
    cargo build

# Run cargo build in release mode
[group('build')]
release:
    cargo build --release --locked

# Run cargo clean to clean the build target
[group('build')]
clean:
    cargo clean

# Run Cranky in debug mode as the instance `dev`, so it runs next to an installed bar (`CRANKY_INSTANCE=dev cranky <command>` reaches it), reading the builtin modules and styles from the repo's assets/ so editing one reloads the running bar
[group('run')]
run:
    CRANKY_INSTANCE=dev \
    CRANKY_ASSETS_DIR="{{justfile_directory()}}/assets" \
    cargo run

# Run Cranky in release mode
[group('run')]
run-release:
    CRANKY_INSTANCE=dev cargo run --release

# Run the full gate a pull request must pass: formatting, Clippy, documentation, architecture, LOC limits, tests, dependencies and workflows; a pass on a clean worktree lets the pre-push hook skip it
[group('quality')]
check:
    ./scripts/gate.sh run {{quote(just_executable())}} _check

[private]
_check: fmt-check lint doc-check arch-check loc-check test deps-check workflows-check pkgbuild-check

# Format all code with rustfmt
[group('quality')]
fmt:
    cargo fmt --all

# Check code formatting with rustfmt
[group('quality')]
fmt-check:
    cargo fmt --all -- --check

# Run Clippy, denying warnings
[group('quality')]
lint:
    cargo clippy --workspace --all-targets --all-features -- -D warnings

# Build the documentation with rustdoc, private items included, denying warnings such as broken intra-doc links
[group('quality')]
doc-check:
    RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --document-private-items

# Apply Clippy's automatic fixes, including to dirty and staged files
[group('quality')]
lint-fix:
    cargo clippy --fix --allow-dirty --allow-staged --workspace --all-targets --all-features

# Run architecture lint checks
[group('quality')]
arch-check:
    cargo test -p cranky --test architecture

# Check the 400 production LOC per file limit
[group('quality')]
loc-check:
    ./scripts/lint-loc.sh

# Check dependencies against deny.toml: advisories, licences, bans and sources (requires cargo-deny and the network)
[group('quality')]
deps-check:
    cargo deny check

# Check the Arch PKGBUILDs declared under [release.arch] of tools.toml, offline: declared lines, bash syntax and makepkg --printsrcinfo when makepkg is installed
[group('quality')]
pkgbuild-check:
    tools release arch check

# Lint the GitHub workflows and their shell scripts, then audit their `uses:` references against [actions] of tools.toml (requires actionlint and shellcheck; the audit reads GitHub through gh, so it needs the network and gh authentication or GH_TOKEN)
[group('quality')]
workflows-check: actions-check
    @command -v shellcheck >/dev/null || { echo "shellcheck not found: actionlint would skip the shell checks" >&2; exit 1; }
    actionlint

# Run every test: unit, architecture and integration (needs dbus-daemon, sway and grim)
[group('test')]
test:
    cargo test --workspace

# Run the unit tests and the architecture gate, which need no running service
[group('test')]
test-unit:
    cargo test --workspace --lib --bins
    cargo test -p cranky --test architecture

# Accept the golden images the built-in modules draw now and delete the references no case owns; look at them before committing
[group('test')]
golden-update:
    CRANKY_GOLDEN=update cargo test -p cranky --test golden the_images_match_the_references

# Draw every built-in module and case onto target/gallery/sheet.png, with target/gallery/index.html and the images beside it
[group('test')]
gallery:
    CRANKY_GOLDEN=gallery cargo test -p cranky --test golden the_gallery_writes

# Run the D-Bus, Wayland and full-app integration tests alone, optionally only the cases matching a name
[group('test')]
test-integration *args:
    cargo test -p cranky --test integration -- {{args}}

# Run every test and generate a coverage report (requires cargo-llvm-cov and genhtml)
[group('test')]
coverage:
    cargo llvm-cov --workspace --lcov --output-path lcov.info
    genhtml lcov.info --output-directory coverage_report

# Check that the tests cover at least 80% of lines (requires cargo-llvm-cov)
[group('test')]
coverage-check:
    cargo llvm-cov --workspace --fail-under-lines 80

# Run performance benchmarks with criterion, on the devShell's two pinned font directories alone
[group('profile')]
bench *args:
    FONTCONFIG_FILE="$CRANKY_FONTCONFIG_FILE" cargo bench -p cranky {{args}}

# Measure start-up (median of 10) and memory 10 s after it (median of 5) of a binary with a config, in a private bus and headless sway; without them, a locked release build and config.toml (see "Cost" in CONTRIBUTING.md)
[group('profile')]
[no-cd]
cost binary='' config='':
    python3 {{quote(justfile_directory() / 'scripts/cost.py')}} measure {{quote(binary)}} {{quote(config)}}

# Check that the benchmarks compile, without running them
[group('profile')]
bench-check:
    cargo bench --workspace --no-run

# Show the sccache hit rates, to check that worktrees share compiled dependencies
[group('build')]
sccache-stats:
    sccache --show-stats

# Build the profiling profile (release with debug info) and record a performance profile of it with samply; SAMPLY_ARGS holds samply's options, the arguments go to cranky
[group('profile')]
record-profile *args:
    cargo build --profile profiling --locked
    samply record ${SAMPLY_ARGS:-} --save-only -o scripts/profile.json.gz ./target/profiling/cranky {{args}}

# Analyze performance profile (JSON.GZ)
[group('profile')]
analyze-profile *args:
    python3 scripts/analyze_profile.py {{args}}

# Audit the GitHub issues against tools.toml: type, area, milestone, parent, Project membership and pending label migrations; --no-membership turns off the membership rule only, the board is still read (needs gh authentication, with the read:project scope while the board is private)
[group('repo')]
issues-check *args:
    tools issues check {{args}}

# Check that the GitHub labels, milestones, merge settings and rulesets match tools.toml (needs gh authentication with push access to see the settings)
[group('repo')]
repo-check *args:
    tools repo check {{args}}

# Check only the GitHub labels against tools.toml
[group('repo')]
repo-labels-check *args:
    tools repo labels check {{args}}

# Check only the GitHub milestones against tools.toml
[group('repo')]
repo-milestones-check *args:
    tools repo milestones check {{args}}

# Create, update and close the GitHub milestones as tools.toml declares them, the last step of a release (needs gh authentication with push access)
[group('repo')]
repo-milestones-sync:
    tools repo milestones sync

# Audit the `uses:` references of the workflows against [actions] of tools.toml (needs gh authentication or GH_TOKEN)
[group('repo')]
actions-check *args:
    tools actions check {{args}}

# Fail when the change since <base> touches crates/, assets/ or config.toml without touching CHANGELOG.md, unless <labels> (comma-separated) has skip-changelog; reads no GitHub state
[group('repo')]
changelog-check base labels='':
    tools changelog check --base {{base}} --labels '{{labels}}' --watch crates/ --watch assets/ --watch config.toml --changelog CHANGELOG.md --skip-label skip-changelog

# Print the Status moves the Project cards need and the frozen cards, writing nothing; exits 1 when there are any (needs gh authentication, with the read:project scope while the board is private)
[group('repo')]
project-cards-check *args:
    tools project cards check {{args}}

# Write the planned Status moves to the Project (needs gh authentication with the project scope)
[group('repo')]
project-cards-sync:
    tools project cards sync

# Check that the Project's title, visibility and fields match tools.toml, writing nothing (needs gh authentication, with the read:project scope while the board is private)
[group('repo')]
project-settings-check *args:
    tools project settings check {{args}}

# Apply the Project's title, visibility and fields declared in tools.toml (needs gh authentication with the project scope)
[group('repo')]
project-settings-sync:
    tools project settings sync

# Install git hooks with Lefthook, and turn on the Git LFS filters for this clone
[group('setup')]
setup:
    git lfs install --local --skip-repo
    lefthook install

# Update flake.lock, the pin of every tool in the devShell: all inputs, or only the ones named (flake.nix holds the jaoppb/tools tag)
[group('setup')]
flake-update *inputs:
    nix flake update {{inputs}}

# File the issue of the next release (major, minor, patch or X.Y.Z), or reuse the open one, on its milestone and the board; --dry-run writes nothing (needs gh authentication with the project scope)
[group('release')]
release-issue bump *args:
    tools release issue {{bump}} {{args}}

# Open the pull request that bumps the version (major, minor, patch or X.Y.Z) for issue N: Cargo.toml, Cargo.lock, CHANGELOG.md, the milestone in tools.toml and the Arch packaging; merging it tags and releases (see "Releasing" in CONTRIBUTING.md; needs gh authentication)
[group('release')]
release-bump bump issue *args:
    tools release bump {{bump}} --issue {{issue}} {{args}}

# Build the release tarball outside Nix, start it on Arch and Debian, build, install and start the three AUR packages, and run the source packages' check(), in parallel jobs as release-check.yml does (requires docker; logs in target/release-check/logs)
[group('release')]
release-check:
    ./scripts/release/check.sh
