# Windows dig 2: service or start-at-login, and your Claude Code session

Question (Lead Architect, Dec 2): can a Windows service hold my logged-in Claude Code session, visible when I am at the computer, while my iPhone also connects? Dig only. Sources are under `docs/windows-dig/sources/session/`. **UNVERIFIED** marks a claim with no fetched source.

## Short answer

Not directly. A service runs in session 0 and cannot show a window or console on your desktop. Three shapes work. The simplest, and the one that gives you what you described, is **not a service**: a console that starts at your login.

## What the sources say

**1. A service has no desk.**
- "Services cannot directly interact with a user as of Windows Vista." (`interactive-services.md`, the Important note.)
- "All services run in Terminal Services session 0 ... if an interactive service displays a user interface, it is visible only to the user who connected to session 0." The old interactive-service switch is off by default (`NoInteractiveServices` defaults to 1) and Microsoft says not to use it in new code (same file).

**2. A service can run as you.**
- Each service runs in the security context of a user account, set when the service is installed; the service control manager loads that account's profile (`service-user-accounts.md`).
- The SCM does not maintain the password; an expired password means the service fails to start (same file).
- Claude Code on Windows keeps its login in `%USERPROFILE%\.claude\.credentials.json`, protected by your profile folder's permissions (`cc-authentication.md`, line 226). So a service that runs as you reads the same login. As LocalSystem it would not: it is a different account with a different profile (inferred from the two sources above; I did not test it).

**3. A service can start a program in your desktop session.** This is Microsoft's own pattern for "talk to the user from a service" (`interactive-services.md`):
- `WTSQueryUserToken` gets the logged-on user's token for a session; the caller must be LocalSystem with `SE_TCB_NAME`, and Microsoft says it is "intended for highly trusted services" (`wtsqueryusertoken.md`).
- `CreateProcessAsUser` with `lpDesktop = "winsta0\default"` makes the new process interactive; without it the process lands on a non-visible desktop (`createprocessasuser.md`, lines 249-251).
- Microsoft's example is a hidden helper app started this way, talking to the service over IPC such as named pipes, with an ACL so the pipe is not exposed (`interactive-services.md`).

**4. Starting at login needs no service.** Task Scheduler's logon type `InteractiveToken` means "User must already be logged on. The task will be run only in an existing interactive session" (`taskschd-principal-logontype.md`; XML form in `taskschd-logontype-simpletype.md`, a logon trigger in `taskschd-logon-trigger-xml.md`). Microsoft's page also names the `HKLM\...\CurrentVersion\Run` key as the way to start an app in each session (`interactive-services.md`). Both start the program inside your session, as you.

**5. Claude Code already does the phone part.** (`cc-remote-control.md`)
- `claude --remote-control` starts a normal interactive session that is also reachable from the phone: "You can type messages locally while the session is also available remotely." Messages from terminal, browser and phone are interchangeable (line 14).
- `claude remote-control` is a server mode: the process stays running, shows a URL and QR code, and serves up to 32 sessions (default; `--capacity`).
- The session runs on your machine. "The `claude` process has to keep running"; close the terminal and the session goes offline until you bring it back with `--continue` or `--session-id` (Limitations).
- Server mode gives up after about 10 minutes without a network and the process exits; an interactive session keeps retrying (Limitations).
- Some commands are terminal-only; `/reload-plugins` works only in an interactive terminal (Limitations).
- The claude.ai/code web page is a second place to read and type into the same session, so at your desk a browser tab is a window into it. This is from the doc's first lines (lines 7-18), not from a test.

**6. A program can host a terminal.** The Windows pseudoconsole (ConPTY) is "an external host for character-mode subsystem activities that replace the user interactivity portion of the default console host window" (`createpseudoconsole-session.md`). It is how a layer could own a terminal session and let a window attach to it. The page says nothing about attaching from a different logon session, so that part is **UNVERIFIED**.

## The three shapes

| | What runs where | At your desk | Phone | Before anyone logs in | Complexity |
|---|---|---|---|---|---|
| **A. Console at login** | flowlite and `claude --remote-control` start in your session, as you (Task Scheduler `InteractiveToken` or the Run key) | the console is right there; type in it | yes, same session | nothing runs | low |
| **B. Service as you** | flowlite as a service logged on as your account, in session 0, no window; Claude in server mode | a browser tab on claude.ai/code, or a window the layer hosts through ConPTY (unverified) | yes | runs | medium; whether server mode runs with no console at all is **UNVERIFIED** |
| **C. Service plus a helper in your session** | the service in session 0 starts a helper in your session with `WTSQueryUserToken` and `CreateProcessAsUser` | the helper shows the console | yes | the service runs; the console only exists once you log in | high; needs LocalSystem and `SE_TCB_NAME`, which Microsoft calls for highly trusted services only |

## Link to the first dig

A console that starts at your login is also what makes the polite stop work: `GenerateConsoleCtrlEvent` only reaches processes that share the sender's console (`docs/windows-dig/sources/ms-generateconsolectrlevent.md`; first dig, section 2). In shape A, flowlite has a console, so tasks get a grace period. In shapes B and C the service has no console, so tasks are killed.

## What I would pick, and the one thing that decides it

Shape A first. It is exactly "logged in as me, interact at the computer, phone connects", with one flag. Nothing here needs a service.

The decider is one question: **do you need things running when nobody is logged in** (after a reboot, before you sit down)? If no, A is enough. If yes, B is the next step; C only if you want the console on your desktop while a service owns the processes.

## Not dug

- Windows automatic sign-in after reboot (would let shape A start without you). No source fetched.
- Whether `claude remote-control` runs correctly under a service with no console (shape B).
- Whether a ConPTY created by a service can be attached from a window in your session (the "tap").
- Whether the Run key or Task Scheduler runs at login before or after network is up, which matters for the 10-minute rule.
- Fast user switching: other accounts on the machine get their own sessions; the sources say only that a service cannot assume you are in session 0.
