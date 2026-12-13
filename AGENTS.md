# Agentry

## Git and checks

- Work in the existing checkout on the current branch. Do not create worktrees. Only change branches when the user asks.
- Build, test and package on a local Apple Silicon Mac. Include `[skip ci]` in commit messages. Do not trigger GitHub Actions unless the user explicitly asks.
- Run the relevant local checks in [CONTRIBUTING.md](CONTRIBUTING.md) and report what passed or could not run.

## Mac previews

- Use `./scripts/package-macos.sh` to produce the DMG and `SHA256SUMS` locally. Verify the mounted image before publishing.
- Keep the README download and checksum links on the same release. Use the Mac tag namespace to avoid collisions with the original CLI releases.
