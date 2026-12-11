# Proposal: install Hop with Homebrew

Status: proposed, not accepted. Owner decision needed before any repository or token is created.

## Goal

Install and upgrade Hop on another macOS or Linux machine, or a friend's, with one command:

```bash
brew install RoTorEx/tap/hop
```

## Why a personal tap

The repository is public and every release already publishes `hop-macos-{x86_64,aarch64}.tar.gz` and `hop-linux-{x86_64,aarch64,armv7}.tar.gz` with SHA-256 digests. A tap only needs a formula that points at those archives. Homebrew core is out of scope: it requires notability and builds from source on its own schedule.

## Scope

1. Create the public repository `RoTorEx/homebrew-tap` with `Formula/hop.rb`. The formula selects the archive for the platform, verifies its SHA-256, installs `bin/hop`, and runs `hop --version` in its test block.
2. Formula caveats tell the user to add `eval "$(hop --shell-init)"` to `~/.zshrc` or `~/.bashrc`. Homebrew does not edit shell profiles.
3. `hop update` detects a binary under the Homebrew prefix (`brew --prefix` or a `Cellar` path) and stops with `Installed by Homebrew. Run brew upgrade hop.` Otherwise it would create a second copy in `~/.hop/bin`.
4. The release workflow updates the formula's version and digests after the archives are published. This needs a fine-grained token with contents write access to the tap only, stored as a repository secret.
5. README gains a Homebrew install section. The home stays `~/.hop`, because the Homebrew binary is outside a marked installation.

## Not covered

- Windows. Keep the ZIP, and consider Scoop later.
- The existing `~/.toolbelt/hop` installation on this machine. It keeps updating through `hop update`.

## Acceptance

- `brew install RoTorEx/tap/hop` on a clean macOS arm64 and Linux x86_64 machine installs the latest release, `brew test hop` passes, and a jump works after adding the shell line.
- `brew upgrade hop` picks up the next release without manual formula edits.
- `hop update` under Homebrew refuses with the message above and changes nothing.

## Decisions needed

- Approve creating `RoTorEx/homebrew-tap` (public).
- Approve the release workflow token and secret.
