#!/usr/bin/env bash
# Prove the AUR packages in clean Arch Linux containers: fill in their
# checksums, write .SRCINFO, build them with makepkg (check() included),
# install each one and start the installed binary.
#
#   local    all three packages, or only those named after it. The sources
#            are the tarball scripts/release/build.sh made, a `git archive`
#            of the working tree's tracked files, and, for cranky-git, a bare
#            repository holding that same tree as its main branch, with the
#            tags pkgver() describes it from, each staged only when its
#            package is named. A pull request is checked before any tag exists;
#            release-check.yml proves each package in a job of its own, and
#            scripts/release/check.sh runs them side by side. Nothing is kept.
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
	echo "usage: $0 local [cranky|cranky-bin|cranky-git ...] | $0 release|git" >&2
	exit 2
}

if [[ $# -lt 1 ]]; then
	usage
fi
mode=$1
shift
case "${mode}" in
local)
	selected=("$@")
	if ((${#selected[@]} == 0)); then
		selected=(cranky cranky-bin cranky-git)
	fi
	;;
release) selected=(cranky cranky-bin) ;;
git) selected=(cranky-git) ;;
*) usage ;;
esac
# A package list belongs to local mode alone; release and git publish fixed sets.
if [[ "${mode}" != local && $# -gt 0 ]]; then
	usage
fi
for name in "${selected[@]}"; do
	if [[ "${name}" != cranky && "${name}" != cranky-bin && "${name}" != cranky-git ]]; then
		echo "error: unknown package ${name}" >&2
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

out="${OUT_DIR}/aur"
if [[ "${mode}" == local ]]; then
	# Outside OUT_DIR, whose owner build.sh resets when it finishes, and one
	# directory per package list, so scripts/release/check.sh runs the local
	# packages side by side.
	out="target/release-check/$(IFS=-; echo "${packages[*]}")"
fi
rm -rf "${out}"
mkdir -p "${out}/sources/cranky" "${out}/sources/cranky-bin" "${out}/sources/cranky-git" "${out}/prepared"
if [[ "${mode}" == local ]]; then
	version="$(workspace_version)"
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
	--env MODE="${mode}" \
	--env PACKAGE_NAMES="${packages[*]}" \
	archlinux:base-devel \
	bash /workspace/scripts/release/aur-container.sh prepare

docker run --rm --label "$(container_label)" \
	--volume "${PWD}:/workspace:ro" \
	--volume "${PWD}/${out}/sources:/sources:ro" \
	--volume "${PWD}/${out}/prepared:/prepared:ro" \
	archlinux:base-devel \
	bash /workspace/scripts/release/aur-container.sh build

if [[ "${mode}" != local ]]; then
	pairs=(cranky:pkg-src cranky-bin:pkg-bin)
	if [[ "${mode}" == git ]]; then
		pairs=(cranky-git:pkg-git)
	fi
	for pair in "${pairs[@]}"; do
		mkdir -p "${out}/${pair#*:}"
		cp "${out}/prepared/${pair%%:*}/PKGBUILD" "${out}/prepared/${pair%%:*}/.SRCINFO" "${out}/${pair#*:}/"
	done
fi
