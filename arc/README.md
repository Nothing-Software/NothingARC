# Nothing ARC

ARC is the desktop application developed by Nothing Software. It is an independent fork of OpenCode and is not affiliated with OpenCode or Anomaly Innovations. The original OpenCode authors retain their copyright. See the [MIT license](../LICENSE) and [Desktop third-party notices](../packages/desktop/THIRD_PARTY_NOTICES.md).

The [UI map and design specification](design.md) describe how the Nothing Software design language maps onto Rune.

## Windows source build

Install Git, Rustup, and Visual Studio with the C++ x64 build tools and Windows SDK. The Rune workspace pins Rust and its components in [rust-toolchain.toml](../packages/desktop/rust-toolchain.toml). The desktop guardrails also need Node.js 18+ or Bun. Run Cargo and Rune scripts from the desktop workspace as described in the [upstream instructions](../packages/desktop/README.md).

For local sessions, put a compatible upstream CLI on PATH. The `v2.7.0` release provides a Windows CLI archive and `SHA256SUMS`. ARC can also connect to an explicitly configured server.

```powershell
Set-Location packages/desktop
rustup toolchain install
cargo run --locked -p opencode-desktop -- --live
```

For a clean upstream smoke run, start from a separate checkout of the exact source tag and use a temporary profile. Set these variables in the smoke run's shell before launching the app.

```powershell
$env:RUNE_DIRS_ROOT = Join-Path ([IO.Path]::GetTempPath()) ("arc-smoke-" + [guid]::NewGuid())
$env:OPENCODE_DISABLE_AUTOUPDATE = '1'
```

After visual checks, run the pre-push guardrails in the desktop workspace.

```powershell
pwsh scripts/guardrails.ps1
```

In the Windows source build, the window title is ARC, its app ID is `software.nothing.arc`, and its URL scheme is `nothing-arc`. The app uses the `nothing-arc.debug` profile in a debug build and `nothing-arc` in a release build. Its managed local server keeps configuration and state in that profile and binds to an OS-assigned loopback port. ARC disables the official desktop updater. Windows file properties use the numeric form of the ARC version.

## Versions and upstream updates

[version.txt](version.txt) tracks the ARC version. In `f2.7.1`, `2.7` is the upstream release line and `1` is the first ARC update on that line. Increment the final number for each ARC update. [upstream.toml](upstream.toml) records the exact upstream tag and commit separately.

Work on `custom/2.7` for the current line. When upstream publishes `v2.8.0`, fetch its exact tag and compare the peeled commit with the official release. Use the same Windows smoke procedure on the untouched tag before applying ARC changes.

On a new clone of the fork, add the read-only upstream remote before fetching.

```powershell
git remote add upstream https://github.com/anomalyco/opencode.git
git remote set-url --push upstream DISABLED
git config remote.pushDefault origin
```

```powershell
git fetch --no-tags upstream refs/tags/v2.8.0:refs/tags/v2.8.0
git rev-parse 'refs/tags/v2.8.0^{commit}'
git log --reverse --oneline v2.7.0..custom/2.7
git switch -c custom/2.8 refs/tags/v2.8.0
```

On the new branch, port ARC identity and release safeguards first, update both metadata files, and restart numbering at `f2.8.1`. Then cherry-pick the UI commits individually, oldest first, with `git cherry-pick -x <commit>`. Resolve conflicts at the relevant UI layer and check the affected live screens. Record any intentionally dropped patches in the new branch. Leave the published `custom/2.7` history intact. Push the new branch to `origin` only.

## Publishing

The Nothing Software fork has GitHub Actions disabled in its repository settings. Its inherited workflows include scheduled releases, deployment jobs, and references to upstream signing credentials and publishing infrastructure. Keep Actions disabled until ARC has reviewed, fork-owned workflows. Do not supply upstream secrets, run the upstream packaging or publication scripts on the fork, or publish a release or tag an ARC version before owner approval.
