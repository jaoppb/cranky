#!/usr/bin/env bash
# Write the workspace version of Cargo.toml into the cranky and cranky-bin
# PKGBUILDs in contrib/arch (cranky-git takes its version from the tags), and
# fold the change into the bump commit that `tools release bump` just made.
# It is a `verify` command of [release.bump] in tools.toml, so it runs on that
# commit; run by hand it only edits the files.
# `version_files_agree` in crates/app/tests/architecture.rs checks the same files.
set -euo pipefail

cd "$(dirname "$0")/.."

# The first `version` key in Cargo.toml is the one in [workspace.package].
version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)"
if [[ ! "${version}" =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]]; then
	echo "error: '${version}' in Cargo.toml is not a version of the form X.Y.Z; the PKGBUILDs have no release candidate" >&2
	exit 1
fi

for pkgbuild in contrib/arch/PKGBUILD contrib/arch/PKGBUILD-bin; do
	sed -i -e "s/^pkgver=.*/pkgver=${version}/" -e "s/^pkgrel=.*/pkgrel=1/" "${pkgbuild}"
	# sed changes nothing, silently, when a line it expects is gone.
	for line in "pkgver=${version}" "pkgrel=1"; do
		if ! grep --quiet --fixed-strings --line-regexp -- "${line}" "${pkgbuild}"; then
			echo "error: ${pkgbuild} does not carry the line: ${line}" >&2
			exit 1
		fi
	done
done

if [[ -n "$(git status --porcelain -- contrib/arch)" ]]; then
	git add contrib/arch
	git commit --amend --no-edit
fi
