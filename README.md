# Agentry for Mac

Keep an eye on coding jobs across projects from a floating panel. Press **⌘⇧Space** to see who needs an answer, what’s running, and which changes are ready to review.

**[Download Agentry for Mac ↓](https://github.com/marcodenic/agentry/releases/download/mac-v0.1.0-alpha.4/Agentry-mac-arm64.dmg)** · Apple Silicon · Free alpha · [First-launch help](#if-macos-blocks-the-first-launch)

<p align="center">
  <a href="docs/media/tour.mp4"><img src="docs/media/board.png" width="470" alt="Agentry showing one project waiting for an answer, another testing, a third delegating to two workers, and a fourth project ready for review"></a>
</p>

<p align="center">
  <a href="docs/media/tour.mp4">Watch the 19-second tour (MP4)</a> ·
  <a href="docs/media/ambient.png">Fullscreen view</a> ·
  <a href="docs/media/bot-editor.png">Project bots</a>
</p>

Codex leads each job as **Agent 0**. It can bring in Claude Code workers to investigate a question or edit files. Open a job to read the live reply, give more direction, answer a question, or stop the team. Each project has its own animated ASCII bot so you can recognise it at a glance.

## Install the Mac preview

If you’re upgrading, let active jobs finish, quit Agentry from the menu bar and wait about a minute for the service to exit.

1. Download [Agentry-mac-arm64.dmg](https://github.com/marcodenic/agentry/releases/download/mac-v0.1.0-alpha.4/Agentry-mac-arm64.dmg) on an Apple Silicon Mac. No compiler or developer tools are needed to install Agentry.
2. Open the DMG, drag **Agentry** into **Applications**, then eject the disk image.
3. Open **Agentry** from Applications. Click the purple bot in the Dock, press **⌘⇧Space**, or choose **Show Agentry** from the menu bar to reopen the panel. For menu bar only, turn off **Settings → Show in Dock** and return to the board to save.

Agentry uses your existing tools. Install and sign in to **Codex** for Agent 0 and **Claude Code** for delegated work. These tools and their accounts are separate from the app.

### If macOS blocks the first launch

This free preview is locally signed. It has no Apple Developer ID signature or Apple notarisation, so macOS may say it can’t verify the developer.

**Check the download first.** Use only the [official preview](https://github.com/marcodenic/agentry/releases/tag/mac-v0.1.0-alpha.4). In Terminal, run this command and compare the result with [SHA256SUMS](https://github.com/marcodenic/agentry/releases/download/mac-v0.1.0-alpha.4/SHA256SUMS) from the same release.

```sh
shasum -a 256 "$HOME/Downloads/Agentry-mac-arm64.dmg"
```

If the checksum differs, the app appears damaged, or macOS reports malware, stop and discard the download. A matching checksum confirms you have the published file. It cannot establish that the software is safe.

If you trust this copy and the warning is about an unverified developer, try [System Settings → Privacy & Security → Open Anyway](https://support.apple.com/en-us/102445) after the first launch attempt.

Alternatively, to remove the download quarantine **only from the verified Agentry copy** you moved to Applications, run this in Terminal.

```sh
xattr -dr com.apple.quarantine "/Applications/Agentry.app"
open "/Applications/Agentry.app"
```

This bypasses the downloaded-app check for that copy. Gatekeeper stays enabled for other apps. If the command fails, please [report the error](https://github.com/marcodenic/agentry/issues).

## Try a job

1. Drop a trusted project folder onto the board or click **Choose a project folder…**.
2. Give Agent 0 a specific task. For example, “Trace how this project saves window size. Show me where it resets and suggest a test. Leave the files unchanged.”
3. Press **Enter**. Return to the board while the job runs. Select another folder to start a separate job.
4. Open **Needs you** to answer a question. For **Approval**, read the request on the board and choose **Allow once** or **Deny**. When offered, **Allow for session** covers matching requests until the current turn ends. When a job reaches **Review**, inspect the diff and test results before choosing **Mark done**. A result can arrive even if checks failed.

In **Settings → [Approval mode](docs/guide.md#approval-mode)**, the default **Approve for me** lets Codex review eligible requests while the sandbox stays on. Choose **Ask me** to review them yourself. **Full access** lets Agent 0 run commands, use the network and change files outside the project without asking. It requires confirmation and applies across projects until you change it. Fable spending still requires your approval.

To change how Agent 0 works or delegates, edit the [AGENTRY.md instructions](engine/AGENTRY.md) in **Settings** (⌘,). Return to the board to save your changes.

Agentry runs up to four jobs at once and limits overlapping checkouts to one active job. Stopping a job can leave edits on disk. Claude implementation workers can edit files automatically.

## Where the work goes

Agentry stores job history in plaintext under `~/Library/Application Support/Agentry/`. Tasks and relevant project context go to the providers through your signed-in tools. Archiving keeps the job on disk. Automatic fullscreen can show job details when you step away. You can hide them or disable it in **Settings** (⌘,).

## Build from source

You’ll need an Apple Silicon Mac, Xcode Command Line Tools, Go 1.25 or newer, and stable Rust with Cargo. Install and sign in to Codex and Claude Code with their own CLIs.

From the repository root, run

```sh
./build-macos.sh
open dist/Agentry.app
```

The first build downloads Rune and the locked Rust and Go dependencies. The app is signed locally for development and has not been notarized.

[Using Agentry](docs/guide.md) · [Development](CONTRIBUTING.md) · [MIT license](LICENSE)

Looking for the original terminal app? See the [last CLI source and instructions](https://github.com/marcodenic/agentry/tree/37a220d4cdb15db5c2dddf659947eddc8bde52bc).
