# Agentry for Mac

A floating Rune window for assigning project work to Agent 0. A local Go service manages one Codex App Server thread per job, launches bounded Claude Code workers and stores job history in SQLite. This directory builds independently of the original Go CLI.

## Run

On Apple Silicon, install the Xcode command line tools, Go 1.25+ and stable Rust with Cargo. Sign in to Codex and Claude Code with their own CLIs. Agentry adds ~/.local/bin, /opt/homebrew/bin and /usr/local/bin to the application search path. It never reads provider credentials itself.

```sh
cd desktop
./build-macos.sh
open dist/Agentry.app
```

The first build downloads a checksum-pinned Rune source archive and the locked Cargo and Go dependencies. Regenerate the bundled icon with `sh render-icon.sh` on a Mac with Metal. For a faster development build use `PROFILE=debug ./build-macos.sh`. The bundle is ad hoc signed for local development. It is not notarized.

## Use

- Press ⌘⇧Space to show or hide the board. Drag the header to move it. Pin it above other windows, collapse it into a strip, or expand to the room display.
- Add a folder with the project picker or drop one on the board. Selecting a project routes the next job there. The board continues to show jobs in all projects.
- Enter sends, Shift+Enter adds a line. Attach a PNG, JPEG or WebP with the plus button or drop it onto the window. Codex receives its local path. Image history references the original file, so moving or replacing it changes the preview.
- Click a job to review the timeline, steer Agent 0, answer a question or stop the whole team. For a running worker, steering waits for its handoff. Back returns to the board. ⌘N starts a fresh brief.
- Review means the lead returned a result. Inspect the changes and checks before marking it done. You can continue a finished job using its Codex thread, archive it or restore it from the clock menu. A stopped job may have left edits in place.
- ⌘, opens settings. Model overrides apply to new jobs. Blank fields use the local Codex default and Claude's opus alias. Only use IDs available in your accounts.
- While work is active, Agentry holds a display wake assertion and uses the shorter enabled display-sleep or screen-saver timeout, falling back to five minutes if both are unavailable. Input returns to the earlier frame. Escape dismisses the current idle presentation. Sleep, lock and session loss release the assertion. Manual fullscreen stays until dismissed. In Settings you can disable automatic presentation or hide job details in fullscreen.
- The optional BIGAGENT relay sends job titles, status and activity (which may contain paths, commands or text) to 127.0.0.1 port 19777. BIGAGENT can also observe the provider sessions separately. If using both apps, enable automatic fullscreen on only one to avoid competing presentations.

## Execution and data

Only use trusted project folders. Codex runs with workspace-write and on-request approvals. The UI can accept or decline individual command and file-change requests. Extra permission-grant requests are denied. The lead decides when to call the three Agentry tools.

- agentry_delegate runs one worker. Its CLI tools are Read, Glob, Grep and, for implementation, Edit and Write with acceptEdits. This permits automatic edits. No shell or delegation tool is offered to the worker. MCP is configured with an empty strict set. These settings are not an OS sandbox. Local harness configuration and hooks can still affect execution.
- agentry_research runs two or three independent read-only workers in parallel. Their results go back to the lead. Workers time out after 30 minutes.
- agentry_ask waits for a user decision. Approvals have one-use request IDs.

The scheduler allows four active jobs, with one job per overlapping checkout. It cannot coordinate writes from external programs. Agent 0 is instructed to stay on the current branch, inspect results and run relevant checks. Model instructions are not hard guarantees. No automatic commit or push step exists.

The service listens on a private Unix socket under ~/Library/Application Support/Agentry. This directory holds preferences, jobs.sqlite, a lock and service.log. History is local plaintext, including prompts, command snippets, replies and decisions. Providers receive tasks through the signed-in harnesses. Archive hides a job without deleting its data. The service stays alive for active work after the panel quits, then exits after about a minute without clients or active jobs. After a service interruption, unfinished jobs are marked stopped and can be continued explicitly. The clients do not replay a failed send automatically.

## Development

```sh
./bootstrap.sh
cargo test --locked
mkdir -p /tmp/agentry-ai-sandbox
(cd engine && TMPDIR=/tmp/agentry-ai-sandbox go test -race ./...)
```

Go tests use Python 3 subprocess fixtures with no model account. Rune tests drive the actual panel controls. To render fixture scenes without starting a service, use a debug build and run its executable with `--scene board --snap /tmp/board.png --scale 2` or `--scene ambient --size 1440x900 --snap /tmp/ambient.png`. Other scenes include welcome, settings, picker and job. `AGENTRY_DESKTOP_TEST=1` runs a brief native tray, hide/show and fullscreen sequence with synthetic idle samples, then quits.

Set AGENTRY_DATA to a dedicated short absolute directory for an isolated profile. AGENTRY_IDLE_SECONDS overrides idle detection (0 disables it). AGENTRY_CODEX and AGENTRY_CLAUDE can point at alternate executable paths. Model fallbacks are AGENTRY_LEAD_MODEL and AGENTRY_WORKER_MODEL. Environment changes need a fresh service. The release tested here targets macOS arm64. Rune renders the UI, a small AppKit bridge handles full-display presentation, and Unix sockets and process groups currently require a Unix host.
