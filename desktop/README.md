# Agentry for Mac

A floating Rune window for assigning project work to Agent 0. A local Go service runs Agent 0 through the Codex CLI in temporary sessions, launches bounded Claude Code workers and stores job history in SQLite. This directory builds independently of the original Go CLI.

## Run

On Apple Silicon, install the Xcode command line tools, Go 1.25+ and stable Rust with Cargo. Sign in to Codex and Claude Code with their own CLIs. On macOS, Agentry prefers the Codex CLI bundled with ChatGPT or Codex in /Applications so the available models match the desktop harness. AGENTRY_CODEX takes precedence. For executables on PATH, Agentry adds ~/.local/bin, /opt/homebrew/bin and /usr/local/bin to the application search path. It never reads provider credentials itself.

```sh
cd desktop
./build-macos.sh
open dist/Agentry.app
```

The first build downloads a checksum-pinned Rune source archive and the locked Cargo and Go dependencies. Regenerate the bundled icon with `sh render-icon.sh` on a Mac with Metal. For a faster development build use `PROFILE=debug ./build-macos.sh`. The bundle is ad hoc signed for local development. It is not notarized.

## Use

- Press ⌘⇧Space to show or hide the board. Drag the header to move it. The window starts unpinned. Click Pin to keep it above other windows for this session, then Pinned to turn that off. Collapse it into a strip or expand it to the room display.
- Add a folder with the project picker or drop one on the board. Selecting a project routes the next job there. The board shows all projects. Live jobs share the available space above the composer. Each expanded job shows the current activity, elapsed time since the turn started, and the latest update. Finished jobs remain in compact rows below.
- Enter sends and opens the new job. Shift+Enter adds a line. The dots show activity while Agent 0 works. Replies appear as Codex sends text. Scroll up to read earlier messages, then scroll to the bottom to follow the reply again. Attach a PNG, JPEG or WebP with the plus button or drop it onto the window. Codex receives its local path. Image history references the original file, so moving or replacing it changes the preview.
- Click a job to review the timeline, steer Agent 0, answer a question or stop the whole team. While a worker runs, steering waits for its handoff. Only messages acknowledged by Codex for this turn enter future conversation history. For rejected, unsent or unconfirmed steering, use Restore to draft to review and send it again. If delivery is unknown, check the project first to avoid repeating work. Back returns to the board. ⌘N starts a fresh brief.
- The empty board and first project use Agentry’s round purple bot. Other projects automatically get their own shapes and colours. In the project picker, choose Bot… beside a folder to customise it. Save applies the change to all jobs for that folder. Reset restores the automatic choice. Workers share the project’s shape and have distinct colours.
- The ASCII bot appears on the board and beside an open job. Its face folds into bouncing dots and then an orbit while thinking. A sweeping gaze and radar rings indicate search, a moving pencil means editing, and an arc means checking or testing. A flying bead indicates a command, spiralling dots indicate delegation and five pulsing dots indicate a streaming reply. Reduce Motion holds a still pose for each activity.
- Review means the lead returned a result. Inspect the changes and checks before marking it done. You can continue a finished conversation in Agentry, archive it or restore it from the clock menu. A stopped job may have left edits in place.
- ⌘, opens settings. Model overrides apply to new jobs. If Codex rejects the model before work begins, Retry resends that message and any attached image in the same job with the current Agent 0 setting. Blank fields use the local Codex default and Claude's opus alias. Only use IDs available in your accounts.
- With active work and automatic fullscreen enabled, Agentry requests display wake in the last five seconds before the macOS display sleep timeout. At the timeout the board comes forward in fullscreen. Input restores the previous window frame and pin state. If display sleep is disabled or unavailable, the board stays windowed. Escape dismisses the current idle presentation. Sleep, lock and session loss release the assertion. Manual fullscreen stays until dismissed. In Settings you can disable automatic presentation or hide job details in fullscreen.
- The optional BIGAGENT relay sends job titles, status and activity (which may contain paths, commands or text) to 127.0.0.1 port 19777. BIGAGENT can also observe the provider sessions separately. If using both apps, enable automatic fullscreen on only one to avoid competing presentations.

## Execution and data

Agentry runs `codex app-server --stdio` with an ephemeral thread for each new turn. It checks that Codex confirmed temporary mode before sending messages. Follow-ups use `thread/inject_items` to restore the job’s user and Agent 0 messages from SQLite. The current turn can still receive steering and approval responses. Earlier tool logs stay in Agentry, and older images are referenced by path. Attach an image again to send its contents. Claude workers run with `--no-session-persistence`. These settings keep new conversations out of the CLIs’ saved session lists. Existing Codex chats are left in place.

Only use trusted project folders. Codex runs with workspace-write and on-request approvals. The UI can accept or decline individual command and file-change requests. Decisions are recorded separately from chat. Allow and Deny leave your draft and attachment in the editor. Extra permission-grant requests are denied. The lead decides when to call the three Agentry tools.

- agentry_delegate runs one worker. Its CLI tools are Read, Glob, Grep and, for implementation, Edit and Write with acceptEdits. This permits automatic edits. No shell or delegation tool is offered to the worker. MCP is configured with an empty strict set. These settings are not an OS sandbox. Local harness configuration and hooks can still affect execution.
- agentry_research runs two or three independent read-only workers in parallel. Their results go back to the lead. Workers time out after 30 minutes.
- agentry_ask waits for a user decision. Approvals have one-use request IDs.

The scheduler allows four active jobs, with one job per overlapping checkout. It cannot coordinate writes from external programs. Agent 0 is instructed to stay on the current branch, inspect results and run relevant checks. Model instructions are not hard guarantees. No automatic commit or push step exists.

The service listens on a private Unix socket under ~/Library/Application Support/Agentry. This directory holds preferences, jobs.sqlite, a lock and service.log. History is local plaintext, including prompts, command snippets, replies and decisions. Providers receive tasks through the signed-in harnesses. Archive hides a job without deleting its data. The service stays alive for active work after the panel quits, then exits after about a minute without clients or active jobs. A separate supervisor for each provider holds the service lock and stops its process group on cancellation or loss of the service. A replacement service waits for those locks to be released. Unfinished jobs are marked stopped and can be continued explicitly. Inspect partial edits before resuming. Tools that detach into a different process group may outlive their provider. The clients do not replay a failed send automatically.

## Development

```sh
./bootstrap.sh
cargo test --locked
mkdir -p /tmp/agentry-ai-sandbox
(cd engine && TMPDIR=/tmp/agentry-ai-sandbox go test -race ./...)
```

Go tests use Python 3 subprocess fixtures and a local Unix socket with no model account. Rune tests drive the actual panel controls. To render fixture scenes without starting a service, use a debug build and run its executable with `--scene board --snap /tmp/board.png --scale 2` or `--scene ambient --size 1440x900 --snap /tmp/ambient.png`. Other scenes include solo, pair, welcome, settings, picker, job, thinking and replying. `AGENTRY_DESKTOP_TEST=1` runs a brief native tray, hide/show and fullscreen sequence with synthetic idle samples, then quits.

Set AGENTRY_DATA to a dedicated short absolute directory for an isolated profile. AGENTRY_IDLE_SECONDS overrides idle detection (0 disables it). AGENTRY_CODEX and AGENTRY_CLAUDE can point at alternate executable paths. Model fallbacks are AGENTRY_LEAD_MODEL and AGENTRY_WORKER_MODEL. Environment changes need a fresh service. The release tested here targets macOS arm64. Rune renders the UI, a small AppKit bridge handles full-display presentation, and Unix sockets and process groups currently require a Unix host.
