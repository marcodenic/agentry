# Using Agentry

## The board

Show or hide Agentry with **⌘⇧Space**. Click the purple bot in the Dock to reopen the panel. **Settings → Show in Dock** is on by default. Switching it off hides Agentry from both the Dock and ⌘Tab. The menu bar icon and shortcut still work. Return to the board to save your choice.

Drag the header to move the panel. It starts unpinned. Click the pushpin to keep it above other windows for this session. A filled pin means it’s on. The face beside Agentry blinks when idle and changes expression as jobs run, reply or wait for you. Reduce Motion keeps it still. You can also collapse it to a strip or expand it to fill the display.

The folder in the composer sets the destination for the next job. The board still shows jobs across projects. Active jobs share the space above the composer. Expanded jobs show elapsed time and the latest update. Finished jobs appear below them. Drop a folder on the panel or open the folder menu to add one. Only use folders you trust.

| Shortcut | Action |
| --- | --- |
| ⌘N | Start a new brief |
| Enter | Send |
| Shift+Enter | Insert a line break |
| ⌘, | Open Settings |
| Escape | Back out of a panel or dismiss fullscreen |

Attach a PNG, JPEG, or WebP with **+** or drop it onto the window. Agentry references the original file, so moving or replacing it changes the preview. Attach it again to send its contents on a later turn.

<img src="media/pair.png" width="420" alt="Two active projects sharing the panel, one awaiting an answer and the other delegating work">

## Follow a job

Open a job to follow the reply as it arrives. Scroll up to read earlier messages, then return to the bottom to resume following. Switching jobs keeps each draft separate.

- **Needs you** means Agent 0 has a question. **Approval** shows the full request on the board. Choose **Allow once** or **Deny** under that job. When Codex offers **Allow for session**, you can also let it reuse the approval for matching requests during this turn. The approval expires when the turn ends, even if you follow up in the same job. Your draft and attachment stay in the editor. You can still open the job to see its history. Fullscreen stays read-only.
- **Delegating** means Claude Code is working on part of the task. You can type a follow-up now. Agentry waits for the worker to hand back its result before sending it.
- **Review** means Agent 0 returned a result. Check the files and test output before choosing **Mark done**. Continue the conversation if something needs another pass.

Only steering that Codex acknowledges enters future conversation history. Use **Restore to draft** to recover a rejected, unsent, or unconfirmed message. If delivery is unknown, check the project before resending to avoid doing the same work twice.

**Stop** cancels the team. It leaves existing edits in place. After an interruption, inspect the checkout before continuing. The clock menu lets you restore archived jobs.

## Recognise a project

In the folder menu, choose **Bot…** beside a project. **Save** changes the bot for all its jobs. **Reset** restores the automatic choice. Workers use the same shape in different colours.

<img src="media/bot-editor.png" width="400" alt="Project bot editor with a purple circle, worker previews, shape choices and colour swatches">

A sweeping gaze and expanding rings indicate search. The pen draws while files are being edited. A filling arc indicates checks in progress. Five dots orbit the centre during delegation and sometimes while Agent 0 is thinking. A row of pulsing dots means a reply is streaming. A red exclamation mark indicates a failed job or worker. Reduce Motion holds each activity in a still pose.

## Fullscreen

![Fullscreen display showing active projects and their current tasks](media/ambient.png)

With automatic fullscreen enabled and work in progress, Agentry requests display wake five seconds before the macOS display sleep timeout and expands at the timeout. If the timeout is disabled or unavailable, Agentry stays windowed. Input restores the previous window and pin state. Escape dismisses the current presentation. Manual fullscreen lasts until you dismiss it. Sleep, lock, and session loss release the wake assertion.

In **Settings**, hide job details in fullscreen or turn off automatic presentation. If you also use BIGAGENT, enable automatic fullscreen in only one app. The optional relay sends titles, status, and activity to `127.0.0.1:19777`. These can include paths, commands, and text.

## Give Agent 0 instructions

Open **Settings** (⌘,) and edit **AGENTRY.md**. Write in plain language. For example, “Handle implementation yourself. Ask Opus to review changes to the database before you finish.”

Return to the board to save. Changes apply to new jobs and follow-up turns. A running turn keeps its original instructions. **Reset to default** restores the [built-in prompt](../engine/AGENTRY.md). Clearing the field has the same effect when you leave Settings. Agentry stores edits in your local preferences and sends them to Codex. Keep secrets out of the prompt.

## Models and permissions

Agentry uses the signed-in CLIs. It prefers the Codex binary bundled with ChatGPT or Codex under `/Applications`, then checks the executable search path, including `~/.local/bin`, `/opt/homebrew/bin`, and `/usr/local/bin`. [Environment overrides](../CONTRIBUTING.md#local-overrides) take precedence for executable paths.

Agent 0 uses your configured Codex default. For delegated work it can choose the Claude Code aliases `opus` and `fable`. Opus is the default. Before a Fable call, Agentry asks for approval and shows the tasks it would receive. [Fable can use additional credits](https://code.claude.com/docs/en/model-config#fable-and-usage-credits). Model availability and alias versions depend on your account, provider and installed CLI. Keep the CLIs up to date.

Editing the prompt guides delegation. It cannot change your provider access or pin Agent 0 to a specific model. Older jobs can retain their model choices. To switch to current defaults, start a new job. If Codex rejects a model before starting, check your Codex settings and use **Retry** to resend the original input.

### Approval mode

Open **Settings** and choose an **Approval mode**. Go back to save. Your choice applies to new jobs, follow-ups and retries across all projects. Running turns keep their original permissions.

- **Approve for me** is the default. Codex reviews eligible requests and may approve or deny them. The project sandbox stays on. Reviews can use extra tokens.
- **Ask me** keeps the project sandbox on and sends requests for more access to the board.
- **Full access** turns off the Codex sandbox and command approval prompts for Agent 0. It can run commands, use the network and change files outside the project. Enable this only for trusted work. Agentry asks you to confirm and shows **FULL ACCESS** in the composer until you switch modes.

Questions and Fable spending approvals still need you in every mode. Agentry declines separate permission grant requests. Editing **AGENTRY.md** cannot change the approval mode. If Codex cannot confirm the requested mode, Agentry stops before starting the turn.

### Workers

Agent 0 can delegate to one worker or ask two or three workers to research in parallel. Research workers can read and search. Implementation workers can also edit and write automatically. Workers have a 30-minute timeout. The tool list excludes shell and delegation commands, but local configuration and hooks can still affect execution.

Agentry allows up to four active jobs and one per overlapping checkout. Other programs can still write to the same files. The lead is instructed to stay on the current branch. There is no automatic commit or push step.

## History and recovery

Each Codex turn starts a temporary thread. Agentry replays earlier user and lead messages from SQLite for follow-ups. Earlier tool logs stay local. Claude workers run with session persistence disabled. Your providers receive task data through the CLIs.

The service keeps preferences, `jobs.sqlite`, a lock, a private socket, and `service.log` in `~/Library/Application Support/Agentry/`. Prompts, command excerpts, replies, and decisions are stored in plaintext. Archiving hides a job and retains its data.

Quitting the panel lets active work continue. The service exits after about a minute without clients or active jobs. If it fails, supervisors stop the provider process groups and a replacement service waits for their locks to clear. Detached tools can outlive a provider. Unfinished jobs appear as stopped. Agentry does not automatically resend a failed request.
