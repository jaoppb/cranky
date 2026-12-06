#!/usr/bin/env bash
# Prove locally what release-check.yml proves, with its jobs side by side, as
# `just release-check` does (requires docker):
#
#   tarball           the release tarball, the binary started outside Nix,
#                     then cranky-bin, which repackages that tarball;
#   cranky            the source package, built without its check();
#   cranky-git        the package built from git, without its check();
#   check-cranky      the check() of cranky, under makepkg;
#   check-cranky-git  the check() of cranky-git, under makepkg.
#
# Every line a job writes is shown with its name in front, and kept in
# target/release-check/logs/<job>.log. A failed job lets the others finish;
# the script then names it and exits non-zero. An interrupt stops every job
# and kills the containers this run started, which carry its label.
set -euo pipefail

cd "$(dirname "$0")/../.."

names=(tarball cranky cranky-git check-cranky check-cranky-git)
logs=target/release-check/logs

# One job's steps, with its output prefixed and logged.
run_job() {
	local name=$1
	case "${name}" in
	tarball) scripts/release/build.sh && scripts/release/smoke.sh && scripts/release/aur.sh local cranky-bin ;;
	check-*) scripts/release/aur.sh check "${name#check-}" ;;
	*) scripts/release/aur.sh local --nocheck "${name}" ;;
	esac 2>&1 | tee "${logs}/${name}.log" | sed -u "s/^/[${name}] /"
}

# The script starts itself once per job, each in a process group of its own.
if [[ $# -eq 2 && "$1" == job ]]; then
	status=0
	run_job "$2" || status=$?
	echo "[$2] finished after ${SECONDS}s with status ${status}"
	exit "${status}"
fi
if [[ $# -ne 0 ]]; then
	echo "usage: $0" >&2
	exit 2
fi

RELEASE_CHECK_RUN="$$-${EPOCHSECONDS}"
export RELEASE_CHECK_RUN
# shellcheck source=scripts/release/common.sh
source scripts/release/common.sh

pids=()

# Kills the containers of this run while any job's process group is alive.
# A docker client passes the signal on to its container, whose first process
# ignores it, so the containers are killed by label, and a client caught
# starting one keeps its group alive until the next round.
stop() {
	trap - INT TERM
	echo "interrupted: stopping every job and its containers" >&2
	local pid groups
	for pid in "${pids[@]}"; do
		kill -TERM -- "-${pid}" 2>/dev/null || true
	done
	groups="$(IFS=,; echo "${pids[*]}")"
	while pgrep --pgroup "${groups}" >/dev/null; do
		docker ps --quiet --filter "label=$(container_label)" | xargs --no-run-if-empty docker kill >/dev/null
		sleep 1
	done
	exit 130
}
trap 'stop' INT TERM

rm -rf "${logs}"
mkdir -p "${logs}"
for name in "${names[@]}"; do
	setsid scripts/release/check.sh job "${name}" &
	pids+=("$!")
done

failed=0
for index in "${!names[@]}"; do
	name="${names[index]}"
	if wait "${pids[index]}"; then
		echo "passed: ${name} (${logs}/${name}.log)"
	else
		echo "FAILED: ${name} (${logs}/${name}.log)" >&2
		failed=1
	fi
done
echo "all jobs ended after ${SECONDS}s"
exit "${failed}"
