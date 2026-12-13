# Developing Agentry

Start with the [Mac prerequisites](README.md#build-from-source). The Rust panel lives in `src/`. The Go service in `engine/` owns the job queue, provider processes, and SQLite history. The two communicate over a private Unix socket.

## Test locally

```sh
./bootstrap.sh
cargo test --locked
(
  cd engine
  go vet ./...
  TMPDIR=/tmp go test -race ./...
)
PROFILE=debug ./build-macos.sh
```

Rune tests exercise the panel controls. Service tests run Python 3 fixtures and need a short temporary path for Unix sockets. Neither suite needs a model account. Run `./build-macos.sh` for a release build. Both builds ad hoc sign the bundle and verify its signature.

To test the menu bar, show and hide behaviour, and fullscreen transitions on your Mac, run the following from the repository root. The probe quits after the sequence.

```sh
AGENTRY_DATA="$(mktemp -d /tmp/agentry.XXXXXX)" AGENTRY_DESKTOP_TEST=1 dist/Agentry.app/Contents/MacOS/Agentry
```

## Refresh the screenshots and tour

Run `./scripts/capture-media.sh` on a Mac with Metal and ffmpeg. It builds the debug panel and renders the sample projects into `docs/media/` with an isolated profile. The tour replays `scripts/tour.json`. It opens a job, drafts a follow-up, changes another project’s bot, then returns to the draft. Check the recording after changing control names or layout.

To capture one scene after a debug build, run

```sh
target/debug/agentry-desktop --list-scenes
AGENTRY_DATA="$(mktemp -d /tmp/agentry.XXXXXX)" target/debug/agentry-desktop --scene board --scale 2 --snap /tmp/board.png
```

Use `sh render-icon.sh` to regenerate the bundled icon.

## Local overrides

Set environment variables before starting the app. Restart the service for changes to take effect. Wait for active work to finish first.

| Variable | Purpose |
| --- | --- |
| `AGENTRY_DATA` | Short absolute path to an isolated profile |
| `AGENTRY_IDLE_SECONDS` | Idle timeout in seconds, with 0 disabling idle detection |
| `AGENTRY_CODEX`, `AGENTRY_CLAUDE` | Paths to the provider executables |
| `AGENTRY_LEAD_MODEL`, `AGENTRY_WORKER_MODEL` | Explicit model overrides for new jobs. A worker override takes precedence over Agent 0’s choice |

## Package a Mac preview locally

Run the tests above, then run `./scripts/package-macos.sh` on Apple Silicon. It builds the release app, checks both executables, and creates `dist/Agentry-mac-arm64.dmg` and `dist/SHA256SUMS`. It uploads nothing. GitHub Actions runs only on manual request.

Before publishing, check the files locally.

```sh
(cd dist && shasum -a 256 -c SHA256SUMS)
open dist/Agentry-mac-arm64.dmg
```

Verify the mounted app, copy it to a test location, and check launch and the menu bar. Eject the image afterwards. Upload the DMG and checksum together as a GitHub prerelease using a new tag such as `mac-v0.1.0-alpha.2`. Update the README links to that specific release. The repository also has older CLI tags, and GitHub’s latest stable release may point to one of them.
