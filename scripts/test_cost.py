"""Tests of cost.py, run by crates/app/tests/cost.rs. They measure nothing: the bus, the
compositor and the bar are small fakes."""

import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from argparse import Namespace
from pathlib import Path
from unittest import mock

import cost

SCRIPTS = Path(__file__).resolve().parent

FAKE_BUS = """
import os, time
print("unix:dir=" + os.environ["XDG_RUNTIME_DIR"] + ",guid=0", flush=True)
time.sleep(120)
"""

FAKE_SWAY = """
import time
print("cranky-ready wayland-1 /nowhere", flush=True)
time.sleep(120)
"""

# Leaves a detached child behind, as a wrapper or a script's command can.
FAKE_CRANKY = """
import os, subprocess, sys, time
child = subprocess.Popen(["sleep", "120"], start_new_session=True)
with open(os.environ["FAKE_PIDS"], "a") as pids:
    pids.write(f"{os.getpid()} {child.pid}\\n")
print("-> wl_surface@3.attach(wl_buffer@7, 0, 0)", file=sys.stderr)
print("-> wl_surface@3.commit()", file=sys.stderr, flush=True)
time.sleep(120)
"""


def alive(pid):
    state = cost.process_table().get(pid)
    return state is not None and state[0] != "Z"


class Detection(unittest.TestCase):
    def test_the_first_frame_is_the_commit_after_an_attached_buffer(self):
        frame = cost.FirstFrame()
        self.assertFalse(frame.feed("-> wl_surface@3.commit()"))
        self.assertFalse(frame.feed("-> wl_surface@3.attach(null, 0, 0)"))
        self.assertFalse(frame.feed("-> wl_surface@3.commit()"))
        self.assertFalse(frame.feed("-> wl_surface#3.attach(wl_buffer#7, 0, 0)"))
        self.assertTrue(frame.feed("-> wl_surface#3.commit()"))


class Numbers(unittest.TestCase):
    def test_smaps_sizes_are_read_in_kb_with_the_peak_and_threads(self):
        fields = cost.smaps_fields(
            "00400000-7fff [rollup]\nRss:  200 kB\nPss:  100 kB\nPss_Anon:  40 kB\n",
            "Name:\tcranky\nVmHWM:\t  250 kB\nThreads:\t18\n",
        )
        self.assertEqual(
            fields, {"Rss": 200, "Pss": 100, "Pss_Anon": 40, "VmHWM": 250, "Threads": 18}
        )

    def test_a_process_that_is_gone_is_an_error_not_a_zero(self):
        gone = subprocess.Popen(["true"])
        gone.wait()
        with self.assertRaises(cost.CostError):
            cost.read_memory(gone.pid)

    def test_the_summary_has_the_median_and_the_spread(self):
        found = cost.summary("Pss", [30, 10, 20, 90], "kB")
        self.assertEqual(
            (found["median"], found["min"], found["max"], found["spread"]), (25, 10, 90, 80)
        )


class Isolation(unittest.TestCase):
    def test_nothing_of_the_session_reaches_a_run(self):
        session = {name: "session" for name in cost.SESSION_VARIABLES}
        session.update(
            PATH="/bin",
            HOME="/home/person",
            XDG_RUNTIME_DIR="/run/user/1000",
            XDG_CONFIG_DIRS="/etc/person",
            CRANKY_INSTANCE="dev",
            CRANKY_ASSETS_DIR="/person/assets",
            CRANKY_FONTCONFIG_FILE="/store/fonts.conf",
        )
        found = cost.sandbox_environment(session, "/run/sandbox")
        self.assertNotIn("session", found.values())
        self.assertFalse([name for name in found if name.startswith("CRANKY_")])
        self.assertNotIn("XDG_CONFIG_DIRS", found)
        self.assertEqual(found["XDG_RUNTIME_DIR"], "/run/sandbox")
        self.assertEqual(found["HOME"], "/run/sandbox/home")
        self.assertIn("/run/sandbox", found["DBUS_SYSTEM_BUS_ADDRESS"])
        self.assertEqual(found["FONTCONFIG_FILE"], "/store/fonts.conf")

    def test_outside_the_devshell_it_refuses(self):
        environment = dict(os.environ)
        environment.pop("CRANKY_DEVSHELL", None)
        run = subprocess.run(
            [sys.executable, "-B", SCRIPTS / "cost.py", "measure"],
            env=environment,
            capture_output=True,
            text=True,
            timeout=30,
        )
        self.assertEqual(run.returncode, 1)
        self.assertIn("devShell", run.stderr)


class Defaults(unittest.TestCase):
    def measured(self, binary, config):
        options = Namespace(binary=binary, config=config)
        with (
            mock.patch.object(cost, "release_binary", return_value="/built/cranky") as build,
            mock.patch.object(cost, "check_inputs"),
            mock.patch.object(cost, "run_startup"),
            mock.patch.object(cost, "run_memory"),
            mock.patch.object(sys, "stderr"),
        ):
            cost.run_measure(options)
        return options, build.called

    def test_what_is_left_out_is_built_and_taken_from_the_repository(self):
        options, built = self.measured("", "")
        self.assertTrue(built)
        self.assertEqual(options.binary, "/built/cranky")
        self.assertEqual(options.config, str(cost.REPOSITORY / "config.toml"))

    def test_a_given_binary_is_measured_as_it_is(self):
        options, built = self.measured("/given/cranky", "/given/config.toml")
        self.assertFalse(built)
        self.assertEqual(
            (options.binary, options.config), ("/given/cranky", "/given/config.toml")
        )


class Arguments(unittest.TestCase):
    def test_the_options_of_shell_are_not_taken_for_its_command(self):
        options = cost.parse_arguments(
            ["shell", "bin", "config", "--no-debug", "--log", "info", "--", "ls", "--keep"]
        )
        self.assertEqual(
            (options.no_debug, options.log, options.keep), (True, "info", False)
        )
        self.assertEqual(options.command, ["ls", "--keep"])


class Runs(unittest.TestCase):
    """Whole runs of the script against the fakes."""

    def setUp(self):
        self.dir = Path(tempfile.mkdtemp(prefix="cost-test-"))
        self.addCleanup(shutil.rmtree, self.dir, ignore_errors=True)
        self.temporary = self.dir / "tmp"
        self.temporary.mkdir()
        self.pids = self.dir / "pids"
        self.config = self.dir / "config.toml"
        self.config.write_text("")
        # Registered after the directory, so it runs before it goes: a failing case leaks nothing.
        self.addCleanup(self.kill_started)
        self.binary = self.program("cranky", FAKE_CRANKY)
        self.program("dbus-daemon", FAKE_BUS)
        self.program("sway", FAKE_SWAY)
        self.environment = dict(
            os.environ,
            PATH=f"{self.dir}{os.pathsep}{os.environ['PATH']}",
            TMPDIR=str(self.temporary),
            CRANKY_DEVSHELL="1",
            CRANKY_FONTCONFIG_FILE="/nowhere/fonts.conf",
            FAKE_PIDS=str(self.pids),
        )

    def program(self, name, body):
        path = self.dir / name
        path.write_text(f"#!{sys.executable}\n{body}")
        path.chmod(0o755)
        return path

    def started(self):
        if not self.pids.exists():
            return []
        return [int(pid) for pid in self.pids.read_text().split()]

    def kill_started(self):
        for pid in self.started():
            if alive(pid):
                os.kill(pid, signal.SIGKILL)

    def assert_nothing_is_left(self):
        self.assertTrue(self.started())
        self.assertEqual([pid for pid in self.started() if alive(pid)], [])
        self.assertEqual(list(self.temporary.iterdir()), [])

    def test_measure_prints_both_medians_and_leaves_nothing_behind(self):
        script = (
            f"import sys; sys.path.insert(0, {str(SCRIPTS)!r}); import cost\n"
            "cost.STARTUP_RUNS, cost.MEMORY_RUNS, cost.SETTLE_SECONDS = 2, 1, 0\n"
            f"sys.exit(cost.main(['measure', {str(self.binary)!r}, {str(self.config)!r}]))"
        )
        run = subprocess.run(
            [sys.executable, "-B", "-c", script],
            env=self.environment,
            capture_output=True,
            text=True,
            timeout=60,
        )
        self.assertEqual(run.returncode, 0, run.stderr)
        lines = [json.loads(line) for line in run.stdout.splitlines()]
        self.assertEqual(
            [(line["metric"], line["runs"]) for line in lines],
            [("exec_to_first_commit", 2), ("Pss", 1), ("Rss", 1), ("Pss_Anon", 1)],
        )
        self.assert_nothing_is_left()

    def test_an_interrupted_run_ends_what_it_started_and_only_that(self):
        bystander = subprocess.Popen(["sleep", "120"])
        self.addCleanup(bystander.wait)
        self.addCleanup(bystander.kill)
        arguments = ["memory", self.binary, self.config, "--settle", "120"]
        run = subprocess.Popen(
            [sys.executable, "-B", SCRIPTS / "cost.py", *arguments],
            env=self.environment,
            stdout=subprocess.DEVNULL,
        )
        self.addCleanup(run.kill)
        deadline = time.monotonic() + 30
        while len(self.started()) < 2 and time.monotonic() < deadline:
            time.sleep(0.02)
        run.send_signal(signal.SIGTERM)
        self.assertEqual(run.wait(timeout=30), 128 + signal.SIGTERM)
        self.assert_nothing_is_left()
        self.assertIsNone(bystander.poll())


if __name__ == "__main__":
    unittest.main()
