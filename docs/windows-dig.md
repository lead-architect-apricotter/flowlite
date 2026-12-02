# flowlite on Windows: dig

Dig only. No source changes. Every outside claim cites a file under `docs/windows-dig/sources/`.
Claims about flowlite itself cite `file:line` in this fork, branch `windows-dig`, taken from the
fork's default branch on 2026-12-02. A claim marked **UNVERIFIED** has no fetched source.

Rule for the port: Windows code sits beside the Unix code behind `#[cfg(windows)]` and
`#[cfg(unix)]`. Linux and Mac keep what they have today.

## 1. Every Unix-only spot, and what replaces it on Windows

### Production code (these stop `cargo build` on Windows)

| # | file:line | What it does | Windows replacement |
|---|---|---|---|
| 1 | `Cargo.toml` (`libc = "0.2.186"`) | libc for killpg, flock, sysctl | Keep for unix only: move under `[target.'cfg(unix)'.dependencies]`. Add `process-wrap` for both. |
| 2 | `src/orchestrator/task_run_attempt_children.rs:88` | `terminate_process_group` sends SIGTERM to the group | Windows has no SIGTERM. See section 4: polite step is a best effort, then job kill. |
| 3 | same file `:105-107` | `process_group_is_gone`: `killpg(pgid, 0)` and `ESRCH` | Ask the job: no active processes. process-wrap's `try_wait` does this on its completion port (`process-wrap/src_tokio_job_object.rs` lines 221-239). |
| 4 | same file `:119-134` | `kill_process_group` / `signal_process_group`: `killpg(.., SIGKILL)` | `TerminateJobObject` via process-wrap `start_kill` (`src_tokio_job_object.rs` line 193-195). |
| 5 | same file `:20` and `src/orchestrator/task_run_attempt_dispatcher.rs:439` | The group id is stored as `Option<i32>` (the pid) | On Windows a pid does not identify a job. Keep a job handle in `TaskRunAttemptChild` (a `JobObjectHandle`, `src_tokio_job_object.rs` line 164). The `process_group_id` column stays, written as the leader pid, for display only. |
| 6 | `src/orchestrator/task_run_attempt_dispatcher.rs:334` | `tokio::process::Command::new("sh")` | The shell pick, section 5. |
| 7 | same file `:355` | `.arg("-c")` | Same shell pick: `-c` for bash, `-Command` for powershell, `/C` for cmd. |
| 8 | same file `:370` | `.process_group(0)` | Replaced by `CommandWrap` with `ProcessGroup::leader()` on Unix and `JobObject` on Windows. |
| 9 | `src/orchestrator/recovery.rs:102` | `killpg(.., SIGKILL)` on orphans found at startup | See risk 3: on Windows a job with kill-on-close dies with flowlite, so there are no orphans to find. |
| 10 | same file `:111-153` | `system_boot_time()`: `/proc/stat` (Linux), `sysctl` (macOS), `None` elsewhere | The existing `#[cfg(not(any(linux, macos)))]` arm already compiles on Windows and returns `None`, which refuses every kill. Fine as a first step; `GetTickCount64` (`ms-getTickCount64.md`) can give a real boot time later. |
| 11 | `src/serve_state.rs:2, 152-170` | `flock(fd, LOCK_EX \| LOCK_NB)`, `EWOULDBLOCK`, `AsRawFd` | `LockFileEx` with `LOCKFILE_EXCLUSIVE_LOCK \| LOCKFILE_FAIL_IMMEDIATELY` (`ms-lockfileex.md`), on the `File` handle. Lock held by the open handle, same as today. |
| 12 | `src/cli/commands/serve.rs:188-206` | `tokio::signal::unix::signal(SignalKind::terminate())` | `#[cfg(windows)]` arm: `tokio::signal::windows::ctrl_break()` and `ctrl_close()` / `ctrl_shutdown()` beside `ctrl_c()` (`tokio-signal-windows.rs`). `ctrl_c()` itself already works on both (`tokio-signal-ctrl_c.rs` lines 10-12). |

### Test-only code (these stop `cargo test` on Windows)

| file:line | What | Note |
|---|---|---|
| `src/orchestrator/task_run_attempt_dispatcher.rs:795` | `use std::os::unix::ffi::OsStringExt` inside `mod tests`; used at `:1370` with `OsString::from_vec(b"NOT_UTF8_\xff")` | **Test only.** On Windows build the odd name with `OsString::from_wide(&[..lone surrogate..])` (`std::os::windows::ffi::OsStringExt`) behind `#[cfg(windows)]`. |
| `src/orchestrator/recovery.rs:168-186, 292-325` | tests use `CommandExt::process_group`, `Command::new("sh")`, `libc::kill`, `libc::killpg` | Gate the whole recovery test module `#[cfg(unix)]` first; write Windows twins later. |
| `src/test_support.rs:93-121` | `libc::pipe`, `dup`, `dup2` to swap stdin | Unix only. Gate it, or replace with a `Stdio` pipe on Windows. |
| `tests/common/mod.rs:94-120` and callers (`adhoc_submit.rs`, `dashboard_auth.rs`, `dashboard_host.rs`, `idle_timeout.rs`, `restart_resume.rs`, `serve_lock.rs`, ...) | `ServerGuard` sends `libc::SIGTERM` with `libc::kill` to the built binary | Windows: there is no way to send a polite stop to a no-console child, so the guard would call `Child::kill` (hard). The tests that assert on graceful shutdown (`restart_resume.rs`) need a Windows variant or stay `#[cfg(unix)]`. |
| `src/crud/multistatements/rerun_job.rs:171, 198` | working dir `"/tmp"` | Make it `std::env::temp_dir()`. |
| `src/orchestrator/task_run_attempt_env.rs:180, 481-725` | fixture paths `/srv/flowlite/...` | Pure strings, but asserted with `/` separators. Build expected values from `Path::join`. |
| many tests under `src/orchestrator/` and `tests/` | commands such as `sleep 30`, `echo`, `$$`, `kill -TERM` | POSIX shell commands. Counts: dispatcher 18 hits, monitor 22 hits, `tests/mcp_server.rs` 11 (grep for `sleep \|echo \|printf \|kill -\|$$`). They run under Git Bash on Windows (section 5) and need no rewrite if bash is the shell. |

### Docs that promise `sh`

`REFERENCE.md:148` ("since `sh -c <command>` inherits its environment") and `REFERENCE.md:237` ("`sh -c` would read it first") describe the shell as a contract. `README.md:44` and `REFERENCE.md:162,371,404,...` use `$FLOWLITE_TASK_OUTPUT`, `> "..."` redirects and `./script.sh`. Any shell pick has to answer: do these YAML files run unchanged on Windows?

### Searched for and not found

No other `cfg(unix)`, `std::os::unix`, `/bin/`, `bash` or hard-coded `0.0.0.0` in `src/` (grep, 2026-12-02). SQLite is opened with `SqliteConnectOptions::new().filename(path)` (`src/toolkit.rs:85-90`), a path, not a URL, so no URL-escaping of `C:\...` arises.

## 2. The Windows mechanism (what each Microsoft source says)

**Job objects (3a).**
- A job object manages a group of processes as a unit (`ms-job-objects-overview.md` line 3 area; description line).
- `AssignProcessToJobObject` associates a process; the association cannot be broken (`ms-job-objects-overview.md:24`).
- By default, children created with `CreateProcess` by a process already in the job are also in the job (`ms-job-objects-overview.md:32`). Breakaway happens only with `JOB_OBJECT_LIMIT_BREAKAWAY_OK` plus `CREATE_BREAKAWAY_FROM_JOB`, or `JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK` (`:34-35`). Flowlite must set neither.
- `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`: closing the last job handle terminates every process in the job (`ms-job-objects-overview.md:80`; flag in `ms-job-limit-info.md:188`).
- `TerminateJobObject` terminates all processes currently in the job (`ms-terminate-job.md`).
- Nested jobs exist from Windows 8 / Server 2012. Before that a process could be in only one job (`ms-job-objects-overview.md:26`, `ms-assign-process.md:72,103-106`). Nesting matters if flowlite itself runs inside another job (a CI runner, Task Scheduler, a terminal that uses jobs): the new job must be empty or in the hierarchy (`ms-assign-process.md:72`). Windows 10 and 11 nest, so this works there.
- Knowing when every process is gone: `JOBOBJECT_BASIC_ACCOUNTING_INFORMATION.ActiveProcesses` (`ms-job-accounting-info.md:95`), or a completion port that receives `JOB_OBJECT_MSG_ACTIVE_PROCESS_ZERO` (`ms-job-assoc-completion-port.md:134`). Microsoft warns messages can be missed if the port is attached while processes start and exit, so attach it while the job is empty (`ms-job-assoc-completion-port.md:257`). That is exactly what process-wrap does: it creates the job, attaches the port, then assigns (`process-wrap/src_windows.rs`, `make_job_object`, lines 210-234).

**The spawn race (3b).** A child that runs before it is in the job can start grandchildren that are not in the job: the inheritance rule (`ms-job-objects-overview.md:32`) applies only after assignment. Microsoft names the fix for one case: for `JOB_OBJECT_SECURITY_ONLY_TOKEN` "the process must be created suspended ... `CreateProcess` with the `CREATE_SUSPENDED` flag" (`ms-assign-process.md:101`). Microsoft's page does not use the word "race" for the grandchild case; the suspend, assign, resume order is the standard way to close it and it is what process-wrap implements (`process-wrap/src_windows.rs:64-69`, `src_tokio_job_object.rs:129-135`, resume by `ResumeThread`, `ms-resumethread.md`).
- Can `tokio::process` do it? Yes, without a raw spawn. `tokio::process::Command::creation_flags(u32)` exists on Windows (`tokio-process-mod.rs:675`), forwarding to std (`rust-std-os-windows-process.rs:186-192`). Pass `CREATE_SUSPENDED`; take the process handle from the spawned `Child`; assign to the job; resume the main thread. Note std ORs in `CREATE_UNICODE_ENVIRONMENT` itself. `spawn_with` (a custom spawn) is `tokio_unstable` only (`tokio-process-mod.rs:931`) and not needed.
- Gap to check on the build: resuming needs the thread handle. `CreateProcess` returns it, but std does not expose it, so process-wrap opens the threads with `OpenThread` using a Toolhelp snapshot (`processwrap-cargo.toml` features list: `Win32_System_Diagnostics_ToolHelp`, `src_windows.rs:33`). Not a problem when using the crate; a reason not to hand-roll.

**Polite stop (3c).** `GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, pgid)` sends to a process group created with `CREATE_NEW_PROCESS_GROUP` (`ms-generateconsolectrlevent.md`; `ms-process-creation-flags.md:43`). Limits that matter here:
- Only processes in the group **that share the console of the calling process** receive it (`ms-generateconsolectrlevent.md`, the `dwProcessGroupId` paragraph).
- A process that creates its own console does not receive it, nor do its descendants (same paragraph). `CREATE_NEW_CONSOLE` makes `CREATE_NEW_PROCESS_GROUP` ignored (`ms-process-creation-flags.md:43`).
- `CREATE_NO_WINDOW`: the "console handle for the application is not set" (`ms-process-creation-flags.md:44`). A child with no console cannot receive it, and `DETACHED_PROCESS` children have none (`:54`).
- `CREATE_NEW_PROCESS_GROUP` disables CTRL+C for that group but leaves CTRL+BREAK on (`ms-createprocess.md:247-248`).
- Default handler for CTRL+BREAK calls `ExitProcess`; a program can install its own (`ms-console-ctrl-handlers.md`).
- So: it works only if flowlite has a console (started from a terminal) and the task stays on that console. If flowlite runs as a service, scheduled task or with no console, it cannot work. I found no Microsoft statement that makes it work for a child without a console. The honest "terminate" step before the kill on Windows is therefore:
  1. If flowlite has a console: send `CTRL_BREAK_EVENT` to the task's group (needs `CREATE_NEW_PROCESS_GROUP` plus a shared console, so no `CREATE_NO_WINDOW`), wait the grace.
  2. Otherwise skip the polite step (log "no polite stop available") and go straight to `TerminateJobObject`.
  Either way the final step is `TerminateJobObject`, which is unconditional.
- Caveat on running (1) from inside flowlite: `GenerateConsoleCtrlEvent` with a group id signals processes on flowlite's own console. If flowlite is in the same console as the group, the shell child's handler runs; flowlite itself is not in that group, so it is not signalled, except CTRL_C (which Microsoft says cannot be limited to a group, `ms-generateconsolectrlevent.md` CTRL_C row). Never use `CTRL_C_EVENT`.
- Whether `bash.exe` (MSYS) turns a CTRL_BREAK into a SIGTERM for its children is **UNVERIFIED** (no source fetched).

## 3. The crate pick (3d)

| | process-wrap 11.0.0 | win32job 2.1.0 | hand-rolled `windows-sys` 0.101.0 |
|---|---|---|---|
| License | Apache-2.0 OR MIT (`processwrap-crates-api.json`) | MIT OR Apache-2.0 (`win32job-crates-api.json`) | MIT OR Apache-2.0 (`windowssys-crates-api.json`) |
| Last release | 2026-11-24 | 2026-11-10 | 2026-11-30 |
| tokio | Yes: feature `tokio1`; `CommandWrap` over `tokio::process::Command` (`processwrap-cargo.toml:75`, `src_tokio.rs`) | No async. Sync `Job` only; no process spawning (`win32job-readme.md`, `win32job-lib.rs`) | Any, you write it |
| a. job objects, kill, empty-test | Yes: kill = `TerminateJobObject`, waits on all processes via completion port (`src_tokio_job_object.rs:193-240`) | Create, limits, assign, kill-on-close. Not "is it empty"; not completion ports (`win32job-job.rs`) | Yes, ~150 lines |
| b. suspend, assign, resume | Yes, built in (`src_windows.rs:64-69`) | No; you spawn and assign yourself | You write it, plus the thread-handle work |
| c. polite stop | **No**: `signal()` exists only under `cfg(unix)` (`src_tokio_core.rs:271-282`, `src_tokio_process_group.rs:239`). Windows polite stop must be added by flowlite | No | You write it |
| Unix side | `ProcessGroup::leader()` does `killpg`, with `signal(sig)` (`src_tokio_process_group.rs:122-124,239-240`) | None | None |
| MSRV | 1.88.0 (crates API) | not listed | 1.85 |
| Pulls `windows` crate | Yes, `windows` 0.62.2 optional (`processwrap-cargo.toml:43`); Windows types are not exposed in its API (`:44-45`) | Yes, 0.62 | `windows-sys` |

**Pick: `process-wrap` 11.0.0**, features `tokio1`, `process-group` (unix), `job-object` (windows). It covers a and b, replaces our six `libc` call sites on Unix too (so one code path calls `start_kill`, `try_wait`, `signal`), and it is the only one with tokio support and the close-the-race ordering already tested. Missing piece: c (polite stop on Windows), which is about 20 lines of `windows-sys` on top.

Caveats: (1) process-wrap wraps the command, so `command.wrap(JobObject)` must come with its `CreationFlags` and `KillOnDrop` shims instead of raw `creation_flags` / `kill_on_drop` (`src_lib.rs` section "KillOnDrop and CreationFlags"). (2) Its Unix `ProcessGroup::leader()` replaces `.process_group(0)`; the kill-by-pgid path must be re-checked against our "group outlives the leader" probe (`task_run_attempt_children.rs:91-108`), which process-wrap does not give on Unix. Keep our `killpg(.., 0)` probe on Unix under `cfg(unix)`; use process-wrap only to spawn and to kill on Windows. That is the lowest-risk first cut, and it leaves Linux and Mac code byte-identical.

## 4. Where the grace period goes (monitor)

`task_run_attempt_monitor.rs:314-327` (`begin_termination`): grace zero kills now; otherwise `terminate_process_group()` and a `Termination { kill_at }` stored on the child. `:356-360` (`handle_terminating`): finish when past `kill_at` or the group is gone; `:380` kills. These two functions only need the three methods on `TaskRunAttemptChild` (terminate, is-gone, kill). Implement those three per OS and the monitor is unchanged. Also `Orchestrator::shutdown` calls `terminate_all` (`task_run_attempt_children.rs:187-224`), same three methods.

## 5. The shell pick (3e)

What task definitions expect today: POSIX `sh -c` semantics, in the source (`dispatcher.rs:334,355`) and in the contract (`REFERENCE.md:148,237`), with `$FLOWLITE_*` variables in the README example (`README.md:44-49`). On Windows:
- `cmd /C` expands `%VAR%`, not `$VAR` (`learn-cmd.txt`; delayed expansion uses `!`, lines 55, 151). `README.md:44` would not work.
- PowerShell reads environment variables as `$Env:NAME` (`ms-about-environment-variables.md:72`). `"$FLOWLITE_TASK_OUTPUT"` would be an empty PowerShell variable, silently.
- `powershell.exe` 5.1 is the one that is always there: PowerShell 7 "doesn't replace Windows PowerShell 5.1" and installs side by side (`ms-install-pwsh-windows.md:8`). So `pwsh` may be missing. (That 5.1 is present on every Windows install is implied by that sentence, not stated by it; **UNVERIFIED** on bare Server Core.)
- Git for Windows ships `bash.exe` at `C:\Program Files\Git\bin\bash.exe` on the GitHub Windows runner (`runner-images-win2025.md:143`).

**Pick: use a POSIX shell on Windows, Git Bash's `sh.exe` / `bash.exe`, found on PATH or at the Git default, and fail with a clear message when it is absent.** Reason: it is the only choice that makes today's YAML run unchanged, and the docs promise `sh -c`. Make the shell configurable (`[orchestrator] shell = "..."` in `flowlite.toml`, today the config has the `[orchestrator]` section at `src/app_config/orchestrator.rs`), so a Windows-only user can set `powershell.exe -NoProfile -Command` and write PowerShell tasks. `powershell.exe` 5.1 is the documented fallback, never `pwsh` as default (may not be installed) and never `cmd /C` (wrong variable syntax, quoting rules in `learn-cmd.txt` lines 35, 115).

Caveat: `$FLOWLITE_TASK_OUTPUT` values would be Windows paths (`C:\...`). `std::fs::canonicalize` on Windows returns extended-length `\\?\C:\...` paths that "may be incompatible with other applications (if passed to the application on the command-line, or written to a file another application may read)" (`rust-std-fs.rs`, the `canonicalize` doc, Windows paragraph). `run_dir.rs:29` uses `canonicalize`, then the dispatcher passes the result as the child's `current_dir` and in env vars. On Windows swap in a path-simplifying step (or `dunce`) before handing a path to a child. Open question whether `bash.exe` accepts `C:\...` in `> "$FLOWLITE_TASK_OUTPUT"`: **UNVERIFIED**.

## 6. Other breakage (3f)

- **SQLite paths.** `filename(path)` with a `PathBuf` (`toolkit.rs:85`): fine. sqlx's URL form is the one that is picky (`sqlx-sqlite-options.rs:33-37`); flowlite does not use it. WAL (`toolkit.rs:87`) is a SQLite feature, available on Windows. Building `libsqlite3-sys` needs a C compiler (MSVC on the runner); not verified from a source in this dig.
- **Config paths.** `project_dir` default `"."` (`app_config.rs:128`), `working_dir` is a plain `String` (`declared.rs:56`) passed to `current_dir` (`dispatcher.rs:375-381`). Backslashes in YAML double-quoted strings need escaping (`"C:\\work"`); YAML mistakes there are the likely user error. Tests use `"/somewhere/else"` (`app_config.rs:445`), harmless.
- **Line 795.** Test-only (see section 1).
- **Ctrl+C on flowlite itself.** `tokio::signal::ctrl_c()` works on Windows (`tokio-signal-ctrl_c.rs:10-12`). Only the SIGTERM arm (`serve.rs:195-200`) fails to compile. Add `ctrl_break` and `ctrl_close`/`ctrl_shutdown` (`tokio-signal-windows.rs:46,172,231,259,359`). Note: the Windows `ctrl_close` handler gives the process a limited time before termination; the HandlerRoutine page lists the timeouts (`ms-handlerroutine.md`), so the shutdown that waits `kill_grace_seconds` for children may be cut short on window close. Read that page before choosing the default grace.
- **Env stripping.** `serve`'s `FLOWLITE_*` removal uses `vars_os` and `as_encoded_bytes` (`dispatcher.rs:348-352`): works on Windows, but Windows env names are case-insensitive, so `flowlite_smtp__password` would not be stripped by the byte-prefix test. A small `eq_ignore_ascii_case` fix. (Case-insensitivity: **UNVERIFIED**, not fetched.)
- **Serve lock** (`serve_state.rs`) is item 11.

## 7. CI (3g)

Current workflow `.github/workflows/ci.yml`: one job, `runs-on: ubuntu-latest`, steps build, test, clippy. Add a matrix:

```yaml
strategy:
  fail-fast: false
  matrix:
    os: [ubuntu-latest, windows-latest]
runs-on: ${{ matrix.os }}
```

plus `defaults: run: shell: bash` is not needed: the `cargo` steps have no shell syntax. Facts: `windows-latest` points at the newest stable Windows image (`runner-images-readme.md:89`); that image has Rust, Cargo, Visual Studio, Git Bash at `C:\Program Files\Git\bin\bash.exe`, and PowerShell 7 (`runner-images-win2025.md:19,104-107,143,219,473`). Step `shell:` keywords `bash`, `pwsh`, `powershell`, `cmd` are documented (`ghdocs-workflow-syntax.md:907-986`). Expect the first Windows run to be red until section 1's test-only spots are gated; start the matrix entry with `continue-on-error: true` and `cargo build` only, then turn on `cargo test`. macOS is not in CI today; adding `macos-latest` is a separate choice (not asked).

## 8. Safety (3h)

Dashboard binds `127.0.0.1` by default: `serve.rs:20-21` (`default_value = "127.0.0.1"`), bound at `:129`. Not loopback and no `[auth]` prints a warning (`:148-157`); the warning is not a refusal. `[auth]` exists (`src/app_config/auth.rs:8`: absent means no login). So the dashboard has no login unless `[auth]` is set, and the loopback default is the only protection. Confirmed in code only; I did not run it.

What changes on Windows: a listener on `127.0.0.1` is loopback only, same as Unix. The Windows Firewall prompt ("allow this app on private/public networks") is raised for apps that listen for inbound connections on non-loopback addresses; I found no authoritative Microsoft statement about loopback-only listeners, and a web search turned up only forum answers (a Microsoft Q&A thread saying `localhost` works without issue while the prompt appears for the same app). **UNVERIFIED**: confirm by running `flowlite serve` on a clean Windows box and watching for the prompt. Documented rule creation, if a user binds to `0.0.0.0` anyway: `learn-firewall-create-inbound-program.txt`. On Windows, "anyone who can reach that address can start commands as this user" is the same risk as Unix, so the existing warning should stay and the Windows doc should say to leave the dashboard on `127.0.0.1`.

Extra Windows-only safety point: a loopback port on Windows is reachable by any local user account on the machine (multi-user machines, RDP servers). Same as Unix; not a new risk.

## 9. Risks and open questions

1. **Shell contract.** Everything in README/REFERENCE assumes POSIX `sh`. Pick in section 5 means "Git for Windows is a prerequisite". Decide whether that is acceptable for the target user. Biggest product risk.
2. **Polite stop is weaker on Windows.** Works only with a shared console. As a service or hidden process, tasks get no grace: they are killed. Say so in the docs (`kill_grace_seconds` meaning changes).
3. **Crash recovery changes.** On Unix, a flowlite crash leaves task process groups running; recovery kills them at the next start (`recovery.rs:84-105`) and settles the attempts invalid. With `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` on Windows, flowlite's death closes the job handle and kills the tasks (`ms-job-objects-overview.md:80`), so recovery finds nothing running. Decide: is "tasks die with flowlite" the intended Windows behavior? (`tests/restart_resume.rs:1` says "A run in flight when `serve` stops carries on when it starts again"; whether that needs the task process itself to survive was not checked.) Without the flag, a stored pid cannot safely identify a job later.
4. **Handle lifetime.** Job handle must live as long as the child entry. If it is dropped early with kill-on-close set, the task is killed. If never closed, finished jobs leak handles.
5. **Nesting.** If flowlite starts inside someone else's job on Windows 7 or earlier, assignment fails (`ms-assign-process.md:72`). Windows 8+ nests; not a concern for current Windows.
6. **Antivirus or other tooling that puts processes in their own job** may interfere with `CREATE_BREAKAWAY` behavior; not researched.
7. **Path form** (`\\?\`) passed to children, section 5.
8. **Test suite is large and POSIX-flavored.** Many tests spawn `sh` commands (`sleep`, `$$`, `kill -TERM`); with Git Bash they mostly run, but `kill -TERM` inside MSYS bash targets MSYS pids, not Windows pids: **UNVERIFIED**.
9. **Open questions for the owner:** Is Git for Windows an acceptable prerequisite? Should Windows task processes survive a flowlite restart? Is a Windows service wrapper in scope (it removes the console, so no polite stop)?

## 10. Plan for the build paste, in order

1. **Gate, do not change.** Add `#[cfg(unix)]` to the Unix-only test modules and helpers (list in section 1) and `libc` under `[target.'cfg(unix)'.dependencies]`. Goal: `cargo build` and `cargo test --no-run` on Windows compile errors only in the production spots.
2. **CI.** Add the `windows-latest` matrix entry, `continue-on-error: true`, build only.
3. **Shutdown signal** (`serve.rs`): add the `#[cfg(windows)]` arm.
4. **Serve lock** (`serve_state.rs`): `LockFileEx` behind `#[cfg(windows)]`, `flock` unchanged behind `#[cfg(unix)]`. Run `tests/serve_lock.rs` logic with a Windows `ServerGuard`.
5. **Shell**: a small `shell_command()` function: unix returns `sh -c`; windows finds bash (Git), else a configured shell, else a clear error. Add `[orchestrator] shell` config and its doc line.
6. **Process control**: introduce one trait or struct around `TaskRunAttemptChild`'s terminate / is-gone / kill, keep the Unix body as it is today, add the Windows body with `process-wrap` `JobObject` (suspend, assign, resume; `KILL_ON_JOB_CLOSE` decision from risk 3).
7. **Polite step on Windows**: `CREATE_NEW_PROCESS_GROUP`, `GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT)` only when a console is present; else skip and log.
8. **Recovery**: on Windows, document that there is nothing to recover when kill-on-close is used; keep `system_boot_time` returning `None` (already compiles).
9. **Paths**: strip `\\?\` before handing a path to a child; run the working-dir tests.
10. **Test shim**: Windows `ServerGuard` that hard-kills; keep graceful-shutdown tests `#[cfg(unix)]` for now.
11. **CI**: turn on `cargo test` on Windows and drop `continue-on-error`.
12. **Docs**: README and REFERENCE get a short Windows section: prerequisite shell, `127.0.0.1` default, grace behavior, how a task is stopped.

## Source index

All under `docs/windows-dig/sources/`. Microsoft sources are from the MicrosoftDocs repositories on GitHub or learn.microsoft.com, fetched 2026-12-02. Crate sources are from GitHub raw and the crates.io API, same day.
`ms-job-objects-overview.md`, `ms-job-objects.md`, `ms-assign-process.md`, `ms-terminate-job.md`, `ms-nested-jobs.md`, `ms-job-limit-info.md`, `ms-job-accounting-info.md`, `ms-job-assoc-completion-port.md`, `ms-createprocess.md`, `ms-process-creation-flags.md`, `ms-resumethread.md`, `ms-generateconsolectrlevent.md`, `ms-console-ctrl-handlers.md`, `ms-ctrl-c-and-ctrl-break.md`, `ms-creation-of-a-console.md`, `ms-handlerroutine.md`, `ms-setconsolectrlhandler.md`, `ms-registering-control-handler.md`, `ms-lockfileex.md`, `ms-getTickCount64.md`, `ms-getprocesstimes.md`, `ms-install-pwsh-windows.md`, `ms-powershell-exe-help.md`, `ms-pwsh-help.md`, `ms-about-environment-variables.md`, `learn-cmd.txt`, `learn-taskkill.txt`, `learn-firewall-*.txt`, `process-wrap/*`, `processwrap-*`, `win32job-*`, `windowssys-crates-api.json`, `tokio-*`, `rust-std-fs.rs`, `rust-std-os-windows-process.rs`, `sqlx-sqlite-options.rs`, `runner-images-*.md`, `ghdocs-*.md`, `gitforwindows-readme.md`, `ms-getfinalpath-or-longpaths.md`.
