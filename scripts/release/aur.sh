#!/usr/bin/env bash
# Prove the AUR packages in clean Arch Linux containers: fill in their
# checksums, write .SRCINFO, build them with makepkg (check() included),
# install each one and start the installed binary.
#
#   local    all three packages, or only those named after it; with
#            --nocheck, makepkg skips check(), which the check mode proves
#            apart. The sources
#            are the tarball scripts/release/build.sh made, a `git archive`
#            of the working tree's tracked files, and, for cranky-git, a bare
#            repository holding that same tree as its main branch, with the
#            tags pkgver() describes it from, each staged only when its
#            package is named. A pull request is checked before any tag exists;
#            release-check.yml proves each package in a job of its own, and
#            scripts/release/check.sh runs them side by side. Nothing is kept.
#   check    the check() of cranky and cranky-git, or only of those named
#            after it, from the same local sources: makepkg runs prepare()
#            and check() alone, then installs nothing.
#   release  cranky and cranky-bin, from the published sources of the tag.
#            cranky-git follows main, not the tag. The PKGBUILD and
#            .SRCINFO of each package land in OUT_DIR/aur/pkg-src and
#            OUT_DIR/aur/pkg-bin, for publishing, only once both packages
#            built, installed and started.
#   git      cranky-git alone, from main on GitHub, with pkgver set to the
#            version pkgver() resolves, since the AUR shows that one. Its
#            PKGBUILD and .SRCINFO land in OUT_DIR/aur/pkg-git once it built,
#            installed and started.
#
# Two containers keep what gets published out of reach of the build: the
# first prepares the files and builds nothing; the second, which runs every
# build script and test, mounts nothing writable.
set -euo pipefail

usage() {
	echo "usage: $0 local [--nocheck] [cranky|cranky-bin|cranky-git ...] | $0 check [cranky|cranky-git ...] | $0 release|git" >&2
	exit 2
}

if [[ $# -lt 1 ]]; then
	usage
fi
mode=$1
shift
# makepkg's own flag for the build container: the local mode may skip check().
check_flag=--check
if [[ "${mode}" == local && "${1:-}" == --nocheck ]]; then
	check_flag=--nocheck
	shift
fi
# The packages each mode may build; cranky-bin repackages a built binary and
# has no check().
case "${mode}" in
local) known=(cranky cranky-bin cranky-git) ;;
check) known=(cranky cranky-git) ;;
release) known=(cranky cranky-bin) ;;
git) known=(cranky-git) ;;
*) usage ;;
esac
# A package list belongs to the local and check modes alone; release and git
# publish fixed sets.
if [[ "${mode}" != local && "${mode}" != check && $# -gt 0 ]]; then
	usage
fi
selected=("$@")
if ((${#selected[@]} == 0)); then
	selected=("${known[@]}")
fi
for name in "${selected[@]}"; do
	if [[ " ${known[*]} " != *" ${name} "* ]]; then
		echo "error: unknown package ${name} for ${mode}" >&2
		usage
	fi
done
# The packages in their fixed order, each once.
packages=()
for name in cranky cranky-bin cranky-git; do
	if [[ " ${selected[*]} " == *" ${name} "* ]]; then
		packages+=("${name}")
	fi
done

wants() {
	[[ " ${packages[*]} " == *" $1 "* ]]
}

cd "$(dirname "$0")/../.."
# shellcheck source=scripts/release/common.sh
source scripts/release/common.sh

# The container phase that builds: the check mode runs check() alone.
phase=build
if [[ "${mode}" == check ]]; then
	phase=check
fi

out="${OUT_DIR}/aur"
# The check mode stages the local sources as the local mode does.
sources=${mode}
if [[ "${mode}" == local || "${mode}" == check ]]; then
	sources=local
	# Outside OUT_DIR, whose owner build.sh resets when it finishes, and one
	# directory per package list and mode, so scripts/release/check.sh runs
	# the local packages and their checks side by side.
	out="target/release-check/$(IFS=-; echo "${packages[*]}")"
	if [[ "${mode}" == check ]]; then
		out+=-check
	fi
fi
# A bump does not write the PKGBUILDs, so the release stages them at the
# version of the tag it checked out, which the workspace holds.
version=
if [[ "${mode}" != git ]]; then
	version="$(workspace_version)"
fi
rm -rf "${out}"
mkdir -p "${out}/sources/cranky" "${out}/sources/cranky-bin" "${out}/sources/cranky-git" "${out}/prepared"
if [[ "${sources}" == local ]]; then
	# HEAD with any uncommitted change to a tracked file, as a commit object
	# that no ref or stash entry points at. git stash create rewrites the index
	# it reads, so it reads a copy, which side-by-side runs do not lock.
	cp "$(git rev-parse --git-path index)" "${out}/index"
	tree="$(GIT_INDEX_FILE="${PWD}/${out}/index" git stash create)"
	if wants cranky; then
		git archive --format=tar.gz --prefix="cranky-${version}/" --output="${out}/sources/cranky/cranky-${version}.tar.gz" "${tree:-HEAD}"
	fi
	if wants cranky-bin; then
		cp "$(tarball_path)" "${out}/sources/cranky-bin/cranky-bin-${version}.tar.gz"
		cp contrib/systemd/cranky.service contrib/systemd/cranky-uwsm.service "${out}/sources/cranky-bin/"
	fi
	if wants cranky-git; then
		# Fetched into, not pushed from, so no hook of this repository runs.
		# HEAD names main whatever init.defaultBranch says: makepkg checks it
		# out. With uncommitted changes, pkgver() counts the two commits git
		# stash made.
		git init --quiet --bare --initial-branch=main "${out}/sources/cranky-git/cranky.git"
		git -C "${out}/sources/cranky-git/cranky.git" fetch --quiet --no-tags "${PWD}" \
			"${tree:-HEAD}:refs/heads/main" 'refs/tags/*:refs/tags/*'
	fi
fi

docker run --rm --label "$(container_label)" \
	--volume "${PWD}:/workspace:ro" \
	--volume "${PWD}/${out}/sources:/sources:ro" \
	--volume "${PWD}/${out}/prepared:/prepared" \
	--env MODE="${sources}" \
	--env VERSION="${version}" \
	--env PACKAGE_NAMES="${packages[*]}" \
	archlinux:base-devel \
	bash /workspace/scripts/release/aur-container.sh prepare

docker run --rm --label "$(container_label)" \
	--volume "${PWD}:/workspace:ro" \
	--volume "${PWD}/${out}/sources:/sources:ro" \
	--volume "${PWD}/${out}/prepared:/prepared:ro" \
	archlinux:base-devel \
	bash /workspace/scripts/release/aur-container.sh "${phase}" "${check_flag}"

if [[ "${sources}" != local ]]; then
	pairs=(cranky:pkg-src cranky-bin:pkg-bin)
	if [[ "${mode}" == git ]]; then
		pairs=(cranky-git:pkg-git)
	fi
	for pair in "${pairs[@]}"; do
		mkdir -p "${out}/${pair#*:}"
		cp "${out}/prepared/${pair%%:*}/PKGBUILD" "${out}/prepared/${pair%%:*}/.SRCINFO" "${out}/${pair#*:}/"
	done
fi
