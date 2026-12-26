#!/usr/bin/env python3
"""What a cranky binary costs: start-up time and memory (spike #623, #706).

Each run gets a fresh directory with a private dbus-daemon, a headless sway (as
crates/app/tests/integration/sandbox does) and its own HOME, then starts the binary with the
config.toml given. The session's bus, compositor and bar are never touched, and the fonts are the
two directories the devShell pins (CRANKY_FONTCONFIG_FILE).

  cost.py measure [binary] [config]
      `just cost`: `startup` then `memory`, keeping Pss, Rss and Pss_Anon. With no binary, a locked
      release build; with no config, the repository's config.toml.
  cost.py startup <binary> <config> [--runs 10]
      wall time from exec to the first wl_surface.commit that follows an attached wl_buffer,
      read from the client's WAYLAND_DEBUG output.
  cost.py memory <binary> <config> [--runs 5] [--settle 10] [--after "command"]
      /proc/<pid>/smaps_rollup, <settle> seconds after that first frame.
  cost.py hold <binary> <config> [--wrap "heaptrack --record-only -o heap"] [--seconds 15] [--keep]
      start it (optionally under a wrapper), keep it for <seconds>, stop it with SIGTERM.
  cost.py shell <binary> <config> [--keep] [--no-debug] -- <command...>
      start it, wait for the first frame, run <command> in the sandbox's environment
      (CRANKY_PID and SANDBOX are set), then stop everything.

Every mode takes --assets <dir> (copied over the config directory), --log <RUST_LOG filter> and
--wire (keep the Wayland wire lines in cranky.stderr).
"""

import argparse
import ctypes
import json
import os
import re
import shutil
import signal
import statistics
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

REPOSITORY = Path(__file__).resolve().parent.parent
FONTS_VARIABLE = "CRANKY_FONTCONFIG_FILE"
DIR_PREFIX = "cranky-cost-"

STARTUP_RUNS = 10
MEMORY_RUNS = 5
SETTLE_SECONDS = 10.0
READY_TIMEOUT = 30.0
STOP_GRACE = 8.0

ATTACH = re.compile(r"wl_surface[@#]\d+\.attach\(wl_buffer")
COMMIT = re.compile(r"wl_surface[@#]\d+\.commit\(")
WIRE_MARKS = ("wl_", "zwlr_", "xdg_", "wp_")

# Variables that would lead a process to the person's own session, or change what is measured.
SESSION_VARIABLES = frozenset(
    {
        "DBUS_SESSION_BUS_ADDRESS",
        "DISPLAY",
        "HYPRLAND_INSTANCE_SIGNATURE",
        "I3SOCK",
        "NOTIFY_SOCKET",
        "PIPEWIRE_REMOTE",
        "PIPEWIRE_RUNTIME_DIR",
        "PULSE_COOKIE",
        "PULSE_SERVER",
        "RUST_LOG",
        "SWAYSOCK",
        "WAYLAND_DEBUG",
        "WAYLAND_DISPLAY",
        "WAYLAND_SOCKET",
    }
)

MEMORY_KEYS = ["Pss", "Rss", "Pss_Anon", "Pss_File", "Pss_Shmem", "VmHWM", "Threads"]
MEASURE_KEYS = ["Pss", "Rss", "Pss_Anon"]

STOP_SIGNALS = (signal.SIGINT, signal.SIGTERM, signal.SIGHUP, signal.SIGQUIT)
PR_SET_CHILD_SUBREAPER = 36

# Runtime directories of the sandboxes that are still up, for the cleanup of an interrupted run.
open_directories = set()


class CostError(Exception):
    """A measurement that could not be taken."""


class Interrupted(BaseException):
    """A signal asked the run to stop."""

    def __init__(self, number):
        super().__init__(number)
        self.number = number


def interrupt(number, _frame):
    # The cleanup this starts must not be cut short by a second signal.
    for other in STOP_SIGNALS:
        signal.signal(other, signal.SIG_IGN)
    raise Interrupted(number)


def catch_stop_signals():
    for number in STOP_SIGNALS:
        # An ignored signal stays ignored, as under nohup.
        if signal.getsignal(number) != signal.SIG_IGN:
            signal.signal(number, interrupt)


def adopt_orphans():
    """Makes every process a run starts stay a descendant of this one, even a detached one."""
    libc = ctypes.CDLL(None, use_errno=True)
    if libc.prctl(PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0) != 0:
        raise CostError("cannot become a subreaper: " + os.strerror(ctypes.get_errno()))


def process_table():
    """`{pid: (state, parent)}` of every process."""
    table = {}
    for entry in os.listdir("/proc"):
        if not entry.isdigit():
            continue
        try:
            with open(f"/proc/{entry}/stat", errors="replace") as stat:
                fields = stat.read().rpartition(")")[2].split()
        except OSError:
            continue
        table[int(entry)] = (fields[0], int(fields[1]))
    return table


def descendants(root):
    """The living processes below `root`."""
    table = process_table()
    found = []
    parents = [root]
    while parents:
        parent = parents.pop()
        children = [pid for pid, (_, above) in table.items() if above == parent]
        parents.extend(children)
        found.extend(pid for pid in children if table[pid][0] != "Z")
    return found


def reap():
    try:
        while os.waitpid(-1, os.WNOHANG) != (0, 0):
            pass
    except ChildProcessError:
        pass


def sweep():
    """Ends whatever is still running below this process: nothing else is its descendant."""
    for number in (signal.SIGTERM, signal.SIGKILL):
        for pid in descendants(os.getpid()):
            try:
                os.kill(pid, number)
            except ProcessLookupError:
                pass
        deadline = time.monotonic() + STOP_GRACE
        while descendants(os.getpid()) and time.monotonic() < deadline:
            reap()
            time.sleep(0.02)
    reap()


def cleanup():
    sweep()
    while open_directories:
        shutil.rmtree(open_directories.pop(), ignore_errors=True)


def require_devshell(environment):
    if not environment.get("CRANKY_DEVSHELL") or not environment.get(FONTS_VARIABLE):
        raise CostError("run inside the flake devShell: 'nix develop -c just cost'")


def sandbox_environment(environment, directory):
    """`environment` without the session, with a HOME and a runtime directory of its own."""
    home = os.path.join(directory, "home")
    kept = {
        name: value
        for name, value in environment.items()
        if name not in SESSION_VARIABLES and not name.startswith(("CRANKY_", "XDG_"))
    }
    kept.update(
        HOME=home,
        XDG_RUNTIME_DIR=directory,
        XDG_CONFIG_HOME=os.path.join(home, ".config"),
        XDG_STATE_HOME=os.path.join(home, ".local", "state"),
        XDG_CACHE_HOME=os.path.join(home, ".cache"),
        XDG_DATA_HOME=os.path.join(home, ".local", "share"),
        # XDG_DATA_DIRS holds the devShell's icons and data, not the session.
        XDG_DATA_DIRS=environment.get("XDG_DATA_DIRS", ""),
        DBUS_SYSTEM_BUS_ADDRESS="unix:path=" + os.path.join(directory, "no-system-bus"),
        FONTCONFIG_FILE=environment[FONTS_VARIABLE],
    )
    return kept


def line_starting(process, prefix, what):
    """The first line of `process`'s stdout that starts with `prefix`, waited for with a limit."""
    found = []
    done = threading.Event()

    def read():
        for line in process.stdout:
            if line.startswith(prefix):
                found.append(line.strip())
                break
        done.set()

    threading.Thread(target=read, daemon=True).start()
    if not done.wait(READY_TIMEOUT) or not found:
        raise CostError(f"{what} did not start")
    return found[0]


class FirstFrame:
    """Finds, line by line, the first commit that follows an attached buffer."""

    def __init__(self):
        self.attached = False

    def feed(self, line):
        if ATTACH.search(line):
            self.attached = True
            return False
        return self.attached and COMMIT.search(line) is not None


class Cranky:
    """A started binary and what its stderr said."""

    def __init__(self, argv, environment, directory, wire):
        self.stderr_path = os.path.join(directory, "cranky.stderr")
        self.first_frame = None
        self.seen = threading.Event()
        with open(os.path.join(directory, "cranky.stdout"), "w") as out:
            self.started = time.monotonic()
            self.process = subprocess.Popen(
                argv,
                env=environment,
                stdin=subprocess.DEVNULL,
                stdout=out,
                stderr=subprocess.PIPE,
                text=True,
                errors="replace",
                start_new_session=True,
            )
        self.follower = threading.Thread(target=self.follow, args=(wire,), daemon=True)
        self.follower.start()

    def follow(self, wire):
        detector = FirstFrame()
        with open(self.stderr_path, "w", buffering=1) as keep:
            for line in self.process.stderr:
                if not self.seen.is_set() and detector.feed(line):
                    self.first_frame = time.monotonic() - self.started
                    self.seen.set()
                if wire or not any(mark in line for mark in WIRE_MARKS):
                    keep.write(line)
        self.seen.set()

    def wait_first_frame(self, timeout=READY_TIMEOUT):
        """Seconds from exec to the first frame."""
        self.seen.wait(timeout)
        if self.first_frame is None:
            tail = Path(self.stderr_path).read_text(errors="replace")[-2000:]
            raise CostError(f"no first frame within {timeout:.0f} s; stderr ends with:\n{tail}")
        return self.first_frame


class Sandbox:
    """The private bus, compositor and HOME of one run; leaving it ends every process of it."""

    def __init__(self, options):
        self.options = options
        self.procs = []
        self.dir = None
        self.env = {}

    def __enter__(self):
        adopt_orphans()
        self.dir = tempfile.mkdtemp(prefix=DIR_PREFIX)
        open_directories.add(self.dir)
        try:
            self.prepare_home()
            self.start_bus()
            self.start_sway()
        except BaseException:
            self.stop()
            raise
        return self

    def __exit__(self, *_exception):
        self.stop()

    def prepare_home(self):
        self.env = sandbox_environment(os.environ, self.dir)
        config_dir = os.path.join(self.env["XDG_CONFIG_HOME"], "cranky")
        os.makedirs(config_dir)
        shutil.copy(self.options.config, os.path.join(config_dir, "config.toml"))
        if self.options.assets:
            shutil.copytree(self.options.assets, config_dir, dirs_exist_ok=True)

    def spawn(self, argv, environment, **streams):
        process = subprocess.Popen(
            argv,
            env=environment,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            text=True,
            start_new_session=True,
            **streams,
        )
        self.procs.append(process)
        return process

    def start_bus(self):
        conf = os.path.join(self.dir, "bus.conf")
        Path(conf).write_text(f"""<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:dir={self.dir}</listen>
  <policy context="default">
    <allow send_destination="*"/>
    <allow receive_sender="*"/>
    <allow own="*"/>
  </policy>
</busconfig>
""")
        bus = self.spawn(
            ["dbus-daemon", "--nofork", "--print-address", "--config-file=" + conf], self.env
        )
        address = line_starting(bus, "unix:", "the private dbus-daemon")
        if self.dir not in address:
            raise CostError(f"the dbus-daemon is not private: {address}")
        self.env["DBUS_SESSION_BUS_ADDRESS"] = address

    def start_sway(self):
        conf = os.path.join(self.dir, "sway.conf")
        Path(conf).write_text(
            'xwayland disable\nexec echo "cranky-ready $WAYLAND_DISPLAY $SWAYSOCK"\n'
        )
        environment = dict(
            self.env,
            WLR_BACKENDS="headless",
            WLR_RENDERER="pixman",
            WLR_LIBINPUT_NO_DEVICES="1",
        )
        with open(os.path.join(self.dir, "sway.log"), "w") as log:
            sway = self.spawn(["sway", "--config", conf], environment, stderr=log)
        ready = line_starting(sway, "cranky-ready", "sway")
        _, display, socket = ready.split()
        self.env.update(WAYLAND_DISPLAY=display, SWAYSOCK=socket)

    def start_cranky(self, debug=True, wrap=None):
        environment = dict(self.env)
        if self.options.log:
            environment["RUST_LOG"] = self.options.log
        if debug:
            environment["WAYLAND_DEBUG"] = "1"
        argv = (wrap.split() if wrap else []) + [os.path.abspath(self.options.binary)]
        cranky = Cranky(argv, environment, self.dir, self.options.wire)
        self.procs.append(cranky.process)
        return cranky

    def stop(self):
        """Ends the processes, the last started first, then whatever they left behind."""
        for process in reversed(self.procs):
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=STOP_GRACE)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()
        self.procs = []
        sweep()
        if not getattr(self.options, "keep", False):
            shutil.rmtree(self.dir, ignore_errors=True)
        open_directories.discard(self.dir)


def smaps_fields(rollup, status):
    """The sizes in kB of an smaps_rollup, with the peak RSS and thread count of a status."""
    fields = {}
    for line in rollup.splitlines():
        parts = line.split()
        if len(parts) == 3 and parts[2] == "kB":
            fields[parts[0].rstrip(":")] = int(parts[1])
    for line in status.splitlines():
        key, _, value = line.partition(":")
        if key in ("VmHWM", "Threads"):
            fields[key] = int(value.split()[0])
    return fields


def read_memory(pid):
    try:
        rollup = Path(f"/proc/{pid}/smaps_rollup").read_text()
        status = Path(f"/proc/{pid}/status").read_text()
    except OSError as error:
        raise CostError(f"cranky was gone before its memory was read: {error}") from error
    fields = smaps_fields(rollup, status)
    missing = [key for key in MEMORY_KEYS if key not in fields]
    if missing:
        raise CostError(f"cranky reports no {', '.join(missing)}: it may have exited")
    return fields


def summary(name, values, unit):
    return {
        "metric": name,
        "unit": unit,
        "runs": len(values),
        "median": round(statistics.median(values), 3),
        "min": round(min(values), 3),
        "max": round(max(values), 3),
        "spread": round(max(values) - min(values), 3),
        "values": [round(value, 3) for value in values],
    }


def report(name, values, unit):
    print(json.dumps(summary(name, values, unit)), flush=True)


def run_startup(options):
    times = []
    for _ in range(options.runs):
        with Sandbox(options) as box:
            times.append(box.start_cranky().wait_first_frame() * 1000)
    report("exec_to_first_commit", times, "ms")


def run_memory(options, keys=tuple(MEMORY_KEYS)):
    seen = {key: [] for key in keys}
    for _ in range(options.runs):
        with Sandbox(options) as box:
            cranky = box.start_cranky()
            cranky.wait_first_frame()
            if options.after:
                environment = dict(box.env, CRANKY_PID=str(cranky.process.pid))
                subprocess.run(options.after, shell=True, env=environment, check=True)
            time.sleep(options.settle)
            fields = read_memory(cranky.process.pid)
            for key in keys:
                seen[key].append(fields[key])
    for key in keys:
        report(key, seen[key], "count" if key == "Threads" else "kB")


def release_binary():
    """Builds the locked release binary of this checkout and says where it is."""
    subprocess.run(["cargo", "build", "--release", "--locked"], cwd=REPOSITORY, check=True)
    metadata = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--no-deps"],
        cwd=REPOSITORY,
        check=True,
        capture_output=True,
        text=True,
    )
    return os.path.join(json.loads(metadata.stdout)["target_directory"], "release", "cranky")


def run_measure(options):
    options.binary = options.binary or release_binary()
    options.config = options.config or str(REPOSITORY / "config.toml")
    check_inputs(options)
    print(f"binary {options.binary}\nconfig {options.config}", file=sys.stderr, flush=True)
    options.runs = STARTUP_RUNS
    run_startup(options)
    options.runs = MEMORY_RUNS
    options.settle = SETTLE_SECONDS
    options.after = None
    run_memory(options, tuple(MEASURE_KEYS))


def real_pid(process, binary):
    """The pid of cranky itself, which is below `process` when a wrapper started it."""
    name = os.path.basename(binary)[:15]
    for pid in [process.pid, *descendants(process.pid)]:
        try:
            if Path(f"/proc/{pid}/comm").read_text().strip() == name:
                return pid
        except OSError:
            pass
    raise CostError(f"no running process named {name}")


def run_hold(options):
    with Sandbox(options) as box:
        cranky = box.start_cranky(wrap=options.wrap)
        first_frame = cranky.wait_first_frame(2 * READY_TIMEOUT)
        time.sleep(options.seconds)
        pid = real_pid(cranky.process, options.binary)
        print(json.dumps({"first_frame_s": first_frame, "pid": pid}), flush=True)
        os.kill(pid, signal.SIGTERM)
        cranky.process.wait(timeout=2 * READY_TIMEOUT)
        cranky.follower.join(STOP_GRACE)
        if options.keep:
            print("kept", box.dir)


def run_shell(options):
    if not options.command:
        raise CostError("shell needs a command after --")
    with Sandbox(options) as box:
        cranky = box.start_cranky(debug=not options.no_debug)
        if options.no_debug:
            time.sleep(2)
        else:
            cranky.wait_first_frame()
        environment = dict(box.env, CRANKY_PID=str(cranky.process.pid), SANDBOX=box.dir)
        # Not in a session of its own: an interactive command needs the terminal.
        code = subprocess.run(options.command, env=environment).returncode
        if options.keep:
            print("kept", box.dir)
    return code


def check_inputs(options):
    if not os.access(options.binary, os.X_OK) or not os.path.isfile(options.binary):
        raise CostError(f"not an executable: {options.binary}")
    if not os.path.isfile(options.config):
        raise CostError(f"no such config: {options.config}")


def parse_arguments(arguments):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    modes = parser.add_subparsers(dest="mode", required=True)
    runs = {"startup": STARTUP_RUNS, "memory": MEMORY_RUNS}
    handlers = {
        "measure": run_measure,
        "startup": run_startup,
        "memory": run_memory,
        "hold": run_hold,
        "shell": run_shell,
    }
    for name, handler in handlers.items():
        mode = modes.add_parser(name)
        mode.set_defaults(handler=handler)
        # `just cost` passes an empty argument for the one left out.
        optional = "?" if name == "measure" else None
        mode.add_argument("binary", nargs=optional)
        mode.add_argument("config", nargs=optional)
        mode.add_argument("--assets", help="a directory copied over the config directory")
        mode.add_argument("--log", help="RUST_LOG of cranky")
        mode.add_argument("--wire", action="store_true", help="keep the Wayland wire lines")
        if name in runs:
            mode.add_argument("--runs", type=int, default=runs[name])
        if name == "memory":
            mode.add_argument("--settle", type=float, default=SETTLE_SECONDS)
            mode.add_argument("--after", help="shell command run right after the first frame")
        if name == "hold":
            mode.add_argument("--wrap")
            mode.add_argument("--seconds", type=float, default=15)
        if name in ("hold", "shell"):
            mode.add_argument("--keep", action="store_true")
        if name == "shell":
            mode.add_argument("--no-debug", action="store_true")
    # Split at "--" by hand: argparse would take the options after the config for the command.
    arguments = list(sys.argv[1:] if arguments is None else arguments)
    command = []
    if arguments[:1] == ["shell"] and "--" in arguments:
        split = arguments.index("--")
        arguments, command = arguments[:split], arguments[split + 1 :]
    options = parser.parse_args(arguments)
    options.command = command
    return options


def main(arguments=None):
    options = parse_arguments(arguments)
    try:
        require_devshell(os.environ)
        catch_stop_signals()
        if options.mode != "measure":
            check_inputs(options)
        try:
            return options.handler(options) or 0
        finally:
            cleanup()
    except Interrupted as stopped:
        cleanup()
        return 128 + stopped.number
    except (CostError, OSError, subprocess.SubprocessError) as error:
        print(f"cost.py: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
