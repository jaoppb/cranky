#!/usr/bin/env bash
# The parts of scripts/release/aur.sh that run inside archlinux:base-devel,
# with the repository read-only at /workspace and the local sources, empty in
# release and git modes, read-only at /sources. makepkg refuses to run as
# root, so it runs as an unprivileged user with no sudo.
#
#   prepare  copies the PKGBUILD of each package PACKAGE_NAMES lists (aur.sh
#            picks them from the mode and, in local mode, its arguments),
#            points it at the local sources and the workspace version
#            (VERSION) in local mode, or at the tag's version in release mode, resolves
#            cranky-git's pkgver in git mode, fills in its checksums and
#            writes its .SRCINFO, and leaves the two files in
#            /prepared/<package>. It builds nothing.
#   build    reads /prepared, read-only here like every other mount. As root,
#            it installs the dependencies every .SRCINFO there names; then it
#            builds each package with makepkg's --check or --nocheck, its
#            second argument (without checkdepends for --nocheck), installs
#            it, starts the installed binary and removes it.
#   check    reads /prepared the same way and runs each package's prepare()
#            and check() alone: build() and package() become no-ops, and
#            nothing is archived or installed.
set -euo pipefail

phase=$1
check_flag=${2:---check}

# git: makepkg clones cranky-git's source to fill in its checksums, and in
# git mode to resolve its pkgver.
pacman -Syu --noconfirm --needed git pacman-contrib sudo >/dev/null
useradd --create-home builder
work=/home/builder/work
mkdir -p "${work}"

# A package's directory: its PKGBUILD, or the prepared one, and its local
# sources, owned by the build user.
stage() {
	local name=$1 pkgbuild=$2 dir="${work}/$1"
	mkdir -p "${dir}"
	cp "${pkgbuild}" "${dir}/PKGBUILD"
	cp -r "/sources/${name}/." "${dir}/"
	chown -R builder:builder "${dir}"
}

# Release mode: the checked-in PKGBUILD is at the previous release, so its
# pkgver and pkgrel lines are rewritten in place (one pkgver stays) before
# updpkgsums fills in the checksums of that version's sources.
set_release_version() {
	local file=$1 key
	for key in pkgver pkgrel; do
		if [[ "$(grep --count "^${key}=" "${file}")" != 1 ]]; then
			echo "error: ${file} needs exactly one ${key}= line" >&2
			exit 1
		fi
	done
	sed -i -e "s/^pkgver=.*/pkgver=${VERSION}/" -e 's/^pkgrel=.*/pkgrel=1/' "${file}"
}

prepare() {
	local name=$1 dir="${work}/$1"
	stage "${name}" "/workspace/contrib/arch/$2"
	if [[ "${MODE}" == local ]]; then
		# Point the sources at the local files, under the names the PKGBUILD
		# gives them. The last assignment wins when makepkg sources the file.
		local file line='source=('
		for file in "${dir}"/*.tar.gz "${dir}"/*.service; do
			if [[ -e "${file}" ]]; then
				line+=" \"${file##*/}\""
			fi
		done
		# A git package clones the bare repository by its absolute path, which
		# stage() gives it in the build container too.
		if [[ -d "${dir}/cranky.git" ]]; then
			line+=" \"${name}::git+file://${dir}/cranky.git\""
		fi
		printf '\n%s )\n' "${line}" >>"${dir}/PKGBUILD"
		# A bump does not write the PKGBUILDs (the release does), so a
		# versioned package takes the workspace version its local sources are
		# named for; cranky-git's pkgver() resolves its own.
		if [[ ! -d "${dir}/cranky.git" ]]; then
			printf 'pkgver=%s\n' "${VERSION}" >>"${dir}/PKGBUILD"
		fi
	fi
	if [[ "${MODE}" == release ]]; then
		set_release_version "${dir}/PKGBUILD"
	fi
	(
		cd "${dir}"
		if [[ "${MODE}" == git ]]; then
			# Clone the source and run pkgver() alone, which writes the version
			# it resolves into the PKGBUILD; nothing is built.
			sudo -u builder makepkg --nobuild --noprepare --nodeps --noconfirm
			# pkgver() itself refuses anything but a plain version; this checks
			# again what makepkg wrote, before the AUR and every user source it.
			if ! grep --quiet --extended-regexp --line-regexp \
				'pkgver=[0-9]+(\.[0-9]+)*\.r[0-9]+\.g[0-9a-f]{7,}' PKGBUILD; then
				echo "error: pkgver() resolved to an unexpected version" >&2
				exit 1
			fi
			# The build container clones main again; if main moved in
			# between, the published pkgver names an older commit, which only
			# the AUR page shows: makepkg resolves it again for every user.
		fi
		sudo -u builder updpkgsums
		sudo -u builder makepkg --printsrcinfo | sudo -u builder tee .SRCINFO >/dev/null
	)
	mkdir -p "/prepared/${name}"
	cp "${dir}/PKGBUILD" "${dir}/.SRCINFO" "/prepared/${name}/"
	# The prepared files go back to the owner of the output directory.
	chown -R --reference=/prepared "/prepared/${name}"
}

# Every dependency a .SRCINFO names, architecture-specific ones included;
# checkdepends only when check() runs.
dependencies_of() {
	local kinds='make\|check'
	if [[ "${check_flag}" == --nocheck ]]; then
		kinds='make'
	fi
	sed -n "s/^\t\(${kinds}\)\{0,1\}depends\(_x86_64\)\{0,1\} = //p" "$1"
}

# The packages the prepare phase left, read from the read-only mount before
# any build runs, with every dependency they name installed as root.
prepared_packages() {
	packages=()
	for name in cranky cranky-bin cranky-git; do
		if [[ -d "/prepared/${name}" ]]; then
			packages+=("${name}")
		fi
	done
	mapfile -t deps < <(
		for name in "${packages[@]}"; do
			dependencies_of "/prepared/${name}/.SRCINFO"
		done
	)
	if ((${#deps[@]} > 0)); then
		pacman -S --needed --noconfirm -- "${deps[@]}"
	fi
}

# Build a package, install it, start the installed binary, then remove it:
# the packages conflict.
install_and_start() {
	local name=$1
	stage "${name}" "/prepared/${name}/PKGBUILD"
	(
		cd "${work}/${name}"
		sudo -u builder makepkg --noconfirm "${check_flag}"
		# Not the -debug package makepkg may split off: those of cranky and
		# cranky-git hold the same file.
		pacman -U --noconfirm "./${name}"-[0-9]*.pkg.tar.zst
	)
	sudo -u builder /workspace/scripts/release/start.sh /usr/bin/cranky
	pacman -R --noconfirm "${name}"
}

# Run a package's prepare() and check() under makepkg, exactly as a build
# does: the functions defined last win when makepkg sources the PKGBUILD, so
# build() and package() do nothing, and --noarchive writes no package.
check_only() {
	local name=$1
	stage "${name}" "/prepared/${name}/PKGBUILD"
	printf '\nbuild() { :; }\npackage() { :; }\n' >>"${work}/${name}/PKGBUILD"
	(
		cd "${work}/${name}"
		sudo -u builder makepkg --noconfirm --check --noarchive
	)
}

case "${phase}" in
prepare)
	read -ra names <<<"${PACKAGE_NAMES}"
	for name in "${names[@]}"; do
		case "${name}" in
		cranky) prepare cranky PKGBUILD ;;
		cranky-bin) prepare cranky-bin PKGBUILD-bin ;;
		cranky-git) prepare cranky-git PKGBUILD-git ;;
		*)
			echo "error: unknown package ${name}" >&2
			exit 2
			;;
		esac
	done
	;;
build)
	prepared_packages
	for name in "${packages[@]}"; do
		install_and_start "${name}"
	done
	;;
check)
	check_flag=--check
	prepared_packages
	for name in "${packages[@]}"; do
		check_only "${name}"
	done
	;;
*)
	echo "usage: $0 prepare | build [--check|--nocheck] | check" >&2
	exit 2
	;;
esac
