# Observability

What a running bar costs, which modules are alive, and what to attach to a bug report. Everything stays on your machine: the counters live in memory, and the files below are written only to your own state directory. The bar sends no stats, logs or crash reports anywhere; the only network use in Cranky is an https image a script or the configuration asks for.

## The state directory

Everything an instance writes goes to `$XDG_STATE_HOME/cranky/<instance>/` (`~/.local/state/cranky/<instance>/` when `$XDG_STATE_HOME` is unset or not an absolute path). `cranky config paths` prints it as `state dir` (`state_dir` in JSON), also when no bar is running. The folders are private to you (mode `0700`); when one cannot be made, the bar logs to stdout alone and warns on stderr.

| File | What | Kept |
| --- | --- | --- |
| `cranky.log.<date>` | The log, one file per day. | The newest 30. |
| `stats-<YYYY-MM-DD>.jsonl` | The recorded stats, only with `[stats] record = true`. See [Recording the stats over days](#recording-the-stats-over-days). | The newest 30. |
| `data/<owner>.json` | What an owner saved to be read after a restart, one file each, in plain text (mode `0600`). `<owner>.json.bad` is a file that could not be read, kept aside. | Until the owner has nothing left in it, or you delete it. |
| `crash-<unix seconds>-<pid>-<counter>.txt` | A crash report. See [Reporting a bug](#reporting-a-bug). | The newest 10, trimmed at startup. |

Only files named exactly like these are ever deleted. The log used to live in `$XDG_CACHE_HOME/cranky` (`~/.cache/cranky`); those old files are not touched, and you can delete them.

A bar started without `--instance` or `CRANKY_INSTANCE` is the instance `default`, whatever the session. Two bars at once each need their own name, or the second refuses to start; each gets its own state directory, so their logs do not mix.

## The log level

`RUST_LOG` is the only switch; the default is `cranky=info`. `RUST_LOG=cranky=debug` additionally logs one line per render pass of a module with its output and the time of each stage (`script_us`, `diff_us`, `layout_us`, `paint_us`). That is a lot of lines: use it for a short capture, not as a standing setting.

The lines of `cranky.log.<date>` wait in a queue of 1024 for a thread that writes them, so the bar never waits on the disk. A line that comes while the queue is full is dropped, and the file says so: `WARN cranky::app::bootstrap: the log queue was full, lines lost: <n>`, written when the writing thread next gets to the file, so it can stand up to a queue's length before the gap. A long `RUST_LOG=cranky=debug` capture on a slow disk may need more room: `CRANKY_LOG_QUEUE`, a number of lines from 1 to 128000, read at start; anything else warns on stderr and keeps 1024. Each place in the queue takes 32 bytes of memory from the start. stdout is not queued.

## Reading the stats

`cranky module stats` prints one line per `<bar>/<module>` with its state, its `STAGE` (`script 12s`, or `-`), the renders and skipped renders summed over the outputs, `ERRORS` (the script errors of every kind added up, see below), the milliseconds spent in `script`, `diff`, `layout` and `paint`, `TOTAL` (their sum, what the lines are sorted by, largest first) and `LAST`, the time since the latest render. A module that runs is `running`; one that has been in one stage of its work for a second or more is `in_stage`, see [A frozen bar](#a-frozen-bar); one the configuration dropped keeps its numbers and is listed after the running ones as `unloaded`; adding it back continues its totals. A module with a copy whose task panicked is `dead` until it is reloaded, whatever else it is; it is listed after the running ones and the bar logs the panic as an error. Counters start at the first spawn of the module in this process and are never reset by a reload, and the copies of a module in one bar share one line. `<module>` is the bare script name (`clock`), and a name with no counters is an `unknown_module` error.

`--json` prints every key the table leaves out, on one line: `{"stats":{"modules":[{"module":"main/clock","state":"running","since_ms":86400000,"refreshes":{"time":420},"monitors":{"DP-1":{"renders":420,"skipped":380,"last_render_age_ms":812,"last_change_age_ms":60812,"stages":{"script":{"count":420,"total_us":51200,"max_us":900}}}}}]}}`. Durations are integers named `*_us` and ages `*_ms`. `stages` also has the dotted children `layout.styles`, `layout.tree`, `layout.floating`, `paint.surface` (also as `paint.bar`) and `paint.floating`, which are inside their parent and are not counted twice in `TOTAL`; a stage that never ran has no key, and neither has a signal that never refreshed the module in `refreshes` (`time`, `hyprland`, `dbus`, `systray`, `metrics`, `mpris`, `battery`, `brightness`, `audio`, `notifications`, `surfaces`, and `bars` with the same count, its deprecated spelling; `paint.bar` is likewise also written as `paint.surface`, both until 0.26.0, so do not add the two up). `script_errors` counts the calls of the module's script that failed, by the call: `init`, `refresh`, `render` (the script threw, or returned something that is no node) and `callback` (a handler a click, a scroll, a slider move or a dismissal called). A kind that never failed has no key, so `{}` is a module with no error. Only the count is kept: the text of an error is in the log, never in the stats. A failed `render` leaves the frame the module drew last on screen and counts only here: not in `renders`, `skipped`, `last_render_age_ms` or `stages`; a module whose first render on an output fails has no frame to keep, so it draws the empty node and counts as a render pass. A failed `init` is a module that did not load: it is counted on the entry of that name, which is made on the spot when the name had none. `monitors` holds a row for every output the module has rendered on; an output that is gone has `"state": "disconnected"` and keeps its numbers. An `in_stage` module also has `stage` (`init`, `refresh`, `callback`, `script`, `diff`, `layout` or `paint`) and `stage_age_ms`, the time it has been in it. Keys and states may be added in later versions and never renamed, so a script ignores what it does not know.

Over the socket it is `{"v":1,"cmd":"module.stats","args":{"name":"clock"}}` (`args` may be empty), and the payload is under `data.stats`. A reply never goes over the 64 KiB line limit: when the stats of every module do not fit, the bar answers the error `reply_too_large` and the message says to pass a module name. A thread of its own serves the control socket and answers this command from the counters, so a bar frozen by a script still answers it; the other commands wait for the bar and are answered `busy` when it does not answer in 5 seconds. Against a bar from before this command, `cranky module stats` exits 1 with `the running bar is older than this client and has no stats; restart it`.

## Recording the stats over days

The counters die with the process. With `[stats] record = true` the bar also appends them to a file, so you can see which module costs what over days:

```toml
[stats]
record = true        # default false: nothing is created or deleted while it is off
interval_secs = 60   # default 60, from 10 to 3600; anything else fails the load
```

Every `interval_secs` the bar appends one line per module that did something in that interval to `stats-<YYYY-MM-DD>.jsonl` in the state directory of the instance (`cranky config paths` shows it as `state dir`), beside `cranky.log.<date>`; the date is the UTC date of the line's `start`, like the log's. The file is private to you (mode 0600). A line is the change over one interval, not a total:

```json
{"v":1,"start":1797264000,"interval_s":60,"module":"top/clock","refreshes":{"time":60},"script_errors":{"render":2},"monitors":{"DP-1":{"renders":60,"skipped":55,"stages":{"script":{"count":60,"total_us":7300}}}}}
```

`start` is Unix seconds and `interval_s` the measured length, which is not always the configured one. `refreshes`, `script_errors` and `monitors` have the shape of `module stats --json`, with `total_us` and no maximum, no ages and no state; anything that is zero is left out, so a module that only refreshed has no `monitors`, a module whose only news is an error has just `script_errors`, and a module that did nothing has no line. `stages` also has the dotted children (`layout.styles`, `paint.bar`, ...), which are inside their parent. Keys may be added in later versions and never renamed, and `v` changes only for a line that is incompatible, so a reader ignores what it does not know and sorts by `start`.

Recording starts when `record` becomes true, at boot or by a config reload, and writes nothing about the past. Turning it off by reload, changing `interval_secs`, and stopping the bar with SIGTERM, SIGINT or SIGHUP write the interval so far first. The newest 30 files named exactly `stats-YYYY-MM-DD.jsonl` are kept, today's among them, when recording starts and at each new UTC day; nothing else in the folder is ever deleted, and with `record = false` nothing is. At 20 modules busy every minute a file is about 5 MB, so up to about 150 MB for 30 days.

When a line cannot be written (the folder is not writable, the disk is full, something that is not a file has the name), the bar logs one warning and stops recording for `interval_secs`, then tries again with a fresh start, never writing what happened in between; each failed try doubles the wait, up to an hour, and the first line that is written logs one line saying recording works again. The bar keeps running throughout.

## Reporting a bug

Attach:

- the Cranky version and the compositor;
- the tail of `cranky.log.<date>` from the state directory;
- the output of `cranky module stats --json`, when the problem is a slow or missing module;
- the crash report, when there is one.

**Read every file before you attach it.** A panic message can quote a script line, a path or a window title, and the log can name your modules and outputs. A crash report holds only the version, the module, the panic location and its message, with no environment, configuration, script text or backtrace, but the message is what a script or a window gave it.

When a module's script task panics, the bar logs an `error` naming it (`main[2]/clock`), the module is `dead` in `cranky module stats`, and the log line carries the path of its crash report, or "no report written" with the reason. The bar is not restarted and the module is not either: reloading it brings it back.

Where to look when stderr names no report:

- On stderr the hook prints `cranky: crash report written to <path>`, or `cranky: no crash report written: <reason>` (the directory could not be written, or this is past the 5th panic of the run, which only get counted).
- A panic outside any module is reported with the module `unknown`, and nothing in `cranky.log` names its file.
- A bar started from `exec-once` or a service has no stderr you read, so the file is there and nothing points to it: look for `crash-*.txt` in the state directory, newest first.

## A frozen bar

A script has no instruction limit and runs on the thread of the bar, so a module stuck in a loop freezes every module. `cranky module stats` still answers, because a thread of its own serves it from the counters: the stuck module is `in_stage`, with the `stage` it is in (`script` for a `render` that never returns, `refresh`, `callback`, `init`, or `diff`, `layout` and `paint`) and its `stage_age_ms`, which grows each time you ask. A stage under a second long is not reported, so a healthy module is `running`. `dead` and `unloaded` win over `in_stage`. Which modules run, and which are dead, is what the bar published last, so a bar frozen mid-reload shows what it knew before. Nothing else is answered while the bar is frozen: `cranky module reload`, `surface show` and the rest answer `busy`.

On SIGTERM, SIGINT or SIGHUP it stops cleanly, flushing the log and the last stats interval. A frozen bar cannot do that, so it is ended by SIGKILL 3 seconds after the first signal (or at once by a second signal sent 500 ms or more after the first). In that case the tail of the log and the stats of the last interval are lost; `RestartPreventExitStatus=SIGKILL` in the service files keeps it from coming back by itself.
