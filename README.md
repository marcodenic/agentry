# Agentry for Mac

Keep an eye on coding jobs across projects from a floating panel. Press **⌘⇧Space** to see who needs an answer, what’s running, and which changes are ready to review.

<p align="center">
  <a href="desktop/docs/media/tour.mp4"><img src="desktop/docs/media/board.png" width="470" alt="Agentry showing one project waiting for an answer, another testing, a third delegating to two workers, and a fourth project ready for review"></a>
</p>

<p align="center">
  <a href="desktop/docs/media/tour.mp4">Watch the 19-second tour (MP4)</a> ·
  <a href="desktop/docs/media/ambient.png">Fullscreen view</a> ·
  <a href="desktop/docs/media/bot-editor.png">Project bots</a>
</p>

Codex leads each job as **Agent 0**. It can bring in Claude Code workers to investigate a question or edit files. Open a job to read the live reply, give more direction, answer a question, or stop the team. Each project has its own animated ASCII bot so you can recognise it at a glance.

## Build from source

You’ll need an Apple Silicon Mac, Xcode Command Line Tools, Go 1.25 or newer, and stable Rust with Cargo. Install and sign in to Codex and Claude Code with their own CLIs.

From the repository root, run

```sh
cd desktop
./build-macos.sh
open dist/Agentry.app
```

The first build downloads Rune and the locked Rust and Go dependencies. The app is signed locally for development and has not been notarized.

## Try a job

1. Drop a trusted project folder onto the board or click **Choose a project folder…**.
2. Give Agent 0 a specific task. For example, “Trace how this project saves window size. Show me where it resets and suggest a test. Leave the files unchanged.”
3. Press **Enter**. Return to the board while the job runs. Select another folder to start a separate job.
4. Open **Needs you** to answer a question or **Approval** to review a request. When a job reaches **Review**, inspect the diff and test results before choosing **Mark done**. A result can arrive even if checks failed.

Agentry runs up to four jobs at once and limits overlapping checkouts to one active job. Stopping a job can leave edits on disk. Claude implementation workers can edit files automatically.

## Where the work goes

Agentry stores job history in plaintext under `~/Library/Application Support/Agentry/`. Tasks and relevant project context go to the providers through your signed-in tools. Archiving keeps the job on disk. Automatic fullscreen can show job details when you step away. You can hide them or disable it in **Settings** (⌘,).

[Using Agentry](desktop/docs/guide.md) · [Development](desktop/CONTRIBUTING.md) · [MIT license](LICENSE)

Looking for the original terminal app? See the [last CLI source and instructions](https://github.com/marcodenic/agentry/tree/37a220d4cdb15db5c2dddf659947eddc8bde52bc).
