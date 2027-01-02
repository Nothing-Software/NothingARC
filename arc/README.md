# Nothing ARC

ARC is the desktop application developed by Nothing Software. It is an independent fork of OpenCode and is not affiliated with OpenCode or Anomaly Innovations. The original OpenCode authors retain their copyright. See the [MIT license](../LICENSE) and [Desktop third-party notices](../packages/desktop/THIRD_PARTY_NOTICES.md).

The [UI map and design specification](design.md) describe how the Nothing Software design language maps onto Rune.

The E3 brand pack supplies the ARC mark and platform icons. ARC uses its own product name in Rune's interface. Built-in Anomaly model services remain separate providers, and their connection identifiers are unchanged.

## Windows source build

Install Git, Rustup, and Visual Studio with the C++ x64 build tools and Windows SDK. The Rune workspace pins Rust and its components in [rust-toolchain.toml](../packages/desktop/rust-toolchain.toml). The desktop guardrails also need Node.js 18+ or Bun. Run Cargo and Rune scripts from the desktop workspace as described in the [upstream instructions](../packages/desktop/README.md).

For local sessions with account bindings and quotas, use the CLI from this checkout. Install workspace dependencies with Bun first. ARC can also connect to an explicitly configured server.

```powershell
Set-Location packages/desktop
rustup toolchain install
$env:OPENCODE_DESKTOP_CLI_DEV = (Resolve-Path ../cli).Path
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

In the Windows source build, the window title is ARC, its app ID is `software.nothing.arc`, and its URL scheme is `nothing-arc`. The app uses the `nothing-arc.debug` profile in a debug build and `nothing-arc` in a release build. Its managed local server keeps configuration and state in that profile and binds to an OS-assigned loopback port. ARC updates the desktop and its bundled CLI together from Nothing ARC releases. Windows file properties use the numeric form of the ARC version.

## Codex accounts and plan limits

In **Accounts and usage**, choose **Add account** and select **Codex browser** or **Codex device code** under OpenAI. Each login supplies both chats and the quota windows on that account's card. **Refresh** updates one card.

Existing Codex browser and device connections with workspace metadata can use the cards directly. When you create a local OpenAI chat in the desktop app, ARC pins the current primary ChatGPT or Codex connection if one is available. The account button beside the model in the composer offers three choices.

- Select a named account to pin it. **Use for this chat** on a card does the same. If that account goes missing or runs out of quota, choose a replacement.
- Choose **Follow the primary account** to clear the pin and use the current primary on each new answer. **Make primary** affects these chats and future chats. Existing pins stay in place.
- Choose **Auto · Codex limits** to let ARC select a Codex connection for this chat. **Any connected Codex account may receive the chat context.** Use a pin if the conversation must stay in one workspace.

For OpenAI, Auto verifies the selected model and speed against each Codex workspace catalog and checks live quota before starting an answer. It keeps the previous account while it still qualifies. Otherwise it compares each eligible account's most depleted window, prefers the largest remaining percentage and breaks ties by earlier reset. If no account qualifies, ARC stops before sending the prompt. A running answer stays on its original account.

The local model menu uses `GET /api/experimental/usage/codex-models`. Each entry contains a credential ID and model IDs, with null for an unverified catalog. ARC reuses a successful lookup for up to a minute per login. Auto combines verified results and labels exclusive models when every account responded. Pinned chats and chats following a primary Codex login show that account's models. Retry an incomplete check from the menu. The effort scale and speed controls use the selected model's capabilities. Ultrafast appears only when offered.

ARC keeps the selected subscription through tool calls and retries within a response. A change applies to the next answer. ARC does not replay a failed request on another account. If ARC cannot read the selection, use **Retry** to verify it.

ARC keeps a local snapshot of each account's last successful quota read. These snapshots contain the local credential ID, plan, limits and timestamps. On startup ARC restores the snapshots and checks the active account if its data is due. While the panel is open, ARC prioritizes the current chat's account and refreshes it every minute, other accounts every five minutes, or sooner when a limit resets. At most two reads run in parallel. After a reply, ARC refreshes the account that served the request even if the panel is closed. Replies within 15 seconds of a read share a delayed refresh.

On a network failure ARC marks retained values **Last known** and shows the date and time of the successful read. Retries while the panel is open start at 15 seconds and back off to five minutes. If the OAuth provider rejects renewal with `invalid_grant`, choose **Sign in again** on the affected card. Auto never relies on cached card values to select an account.

Use **Manage accounts** to sign in again on a saved connection. ARC checks the user and workspace against the selected account and keeps the local credential ID, name, primary selection and chat bindings. Browser and device sign-ins for the same verified Codex identity reuse the saved connection. ARC never matches by email alone. Deleting a connection does not transfer its chats.

The local API accepts `PUT /api/session/{sessionID}/arc-account` with `{"accountID":null,"experimental":{"auto":true}}` for Auto, `{"accountID":null}` to follow the primary or a credential ID in `accountID` to pin it. After a successful change, `experimental.arc.account.updated` tells other windows to reload the selection. Its only payload field is `sessionID`, which is null for a bulk move. Windows also reload on reconnect.

### Move existing ChatGPT chats

The older **Sign in with ChatGPT** method uses a different OAuth grant. Its registration may lack a comparable workspace ID. ARC leaves both connections in place and asks you to choose the destination explicitly. For accounts with similar names, rename them under **Manage accounts** first.

1. Connect the destination with **Codex browser** or **Codex device code** once, unless it is already listed.
2. In **Accounts and usage**, choose **Move chats to Codex** on the old ChatGPT card. Choose the destination Codex card.
3. Check both names and the total, including archived chats across all projects on this local server. **Back** cancels the preview. Choose **Move chats** to confirm. Future messages in these chats will share their context with the chosen account.

The experimental `POST /api/experimental/session/arc-account/migrate` endpoint previews a source and target pair. Confirmation checks the revision for the selected pair and the exact set of chat IDs in one SQLite transaction. If the selection changed, reopen the preview. Only the pinned credential reference changes. Messages, timestamps, archive state, chats following the primary account, other accounts' pins and the default selection stay intact. The original login remains available for individual reassignment. Existing separate quota profiles remain accessible.

ARC Core owns the OAuth grant and renewal. The local server delegates quota reads to a short-lived official Codex App Server using experimental `account/login/start` with `chatgptAuthTokens` and `account/rateLimits/read`. The helper receives only the current access token and workspace over private stdio, uses ephemeral storage and exits after the read. The desktop receives display data. SessionRunner keeps using ARC's native OpenAI provider for model requests, tools, permissions and recovery.

### Verify with two accounts

1. Connect two Codex accounts and give them distinct names. Set A as primary, pin one chat to B and leave another chat following the primary account. Check the badges and plan windows in each chat.
2. Send a message in each chat. Change the primary account during a tool call in the unpinned chat. The in-progress response should finish on the original account and the next message should use the new primary. Verify the pinned chat still uses B. Repeat with a pin change during a tool call.
3. Restart ARC. Check that the chat history, pins and primary selection are unchanged. Refresh one card while offline and verify its last known values remain visible. Reconnect and refresh it again.
4. Sign in again on a saved connection with the same user and workspace. Check that the name and pins remain, and that ARC has not created a duplicate card.
5. Open a disposable chat in two windows on the same local server. Leave the account menu open in one and enable Auto in the other. Check both selections without reopening the chat. Restart ARC and verify Auto persists. Check that manual selection replaces Auto.
6. With controlled quota data, exhaust one window during a tool call. Verify the current answer finishes on the original account and only the next answer switches. Exhaust all windows and verify no model request is sent.
7. Preview a move of a test ChatGPT connection. Change one pin from another window. Confirm the stale preview returns HTTP 409 with no partial move. Preview again, confirm and verify both windows reflect the move.

### Build requirements

Use ARC's managed local server with the bundled App Server. For a packaged build, install workspace dependencies and run the following from `packages/cli` on the host platform. Keep the existing server channel to reuse its database. A branch-derived preview channel can open a different database, making saved accounts and chats appear absent. The examples target the standard `latest` profile. Give each new server build its own version.

```powershell
$env:OPENCODE_CHANNEL = 'latest'
$env:OPENCODE_VERSION = '2.7.0-arc.9'
bun run build --single --skip-install --skip-web-ui
```

```bash
OPENCODE_CHANNEL=latest OPENCODE_VERSION=2.7.0-arc.9 bun run build --single --skip-install --skip-web-ui
```

ARC packaging picks up `packages/cli/dist/cli-<platform>-<arch>`. For cross-builds, set `OPENCODE_RUNE_CLI_BIN` to the matching ARC binary and `OPENCODE_CLI_VERSION` to its version. Use `-Arc` with the Windows packaging script or set `ARC_BUNDLE_CODEX=1` for the macOS `build-app.sh` script.

Windows and macOS packaging share the [Codex App Server manifest](../packages/desktop/scripts/arc-codex.json). It pins the upstream release, target triples, archive hashes and licence and notice hashes. Both scripts check the digest before extraction and verify the version, target, variant and executable inside the package. Update all four targets together when changing releases. Keep the previous manifest for rollback and rebuild into a clean staging directory.

The Windows packaging script accepts `-Arc` to stage the official App Server beside ARC in `arc-quota-server`. To stage the component next to a Windows source build, run the following from the desktop workspace with a build in `target/debug`.

```powershell
pwsh apps/installer/scripts/stage-arc-quota-server.ps1 -Stage target/debug -Arch x64
```

For a native macOS source build, run the following from the desktop workspace. The script selects Apple Silicon or Intel and accepts an optional second argument for a cross-build target. It checks the archive and notices before staging. Start ARC from the same directory as the staged component.

```bash
cargo build --locked -p opencode-desktop
bash apps/desktop/scripts/stage-arc-quota-server.sh target/debug
OPENCODE_DESKTOP_CLI_DEV="$(cd ../cli && pwd)" target/debug/opencode-desktop --live
```

Development builds without the bundle can still read the current external Codex profile via `ARC_CODEX_EXECUTABLE`. This fallback does not receive ARC's OAuth grant.

### Codex account proxies

On the local ARC server, open **Accounts and usage → Proxies** to save an HTTP CONNECT proxy. Right-click a Codex account and choose a saved proxy, or choose **No proxy** to use the normal connection. Existing accounts start without an assignment. A proxy cannot be deleted while accounts use it. Windows protects saved proxy passwords with the operating system's user-scoped credential protection. Use an `https://` proxy address if the link to the proxy itself must be encrypted.

Use **Connect Codex** on a saved proxy to sign in through it, or **Sign in through assigned proxy** on an existing account. ARC uses the Codex device-code flow in an isolated embedded browser. Device-code sign-in must be enabled for the account or workspace. OAuth requests, token renewal, model requests (including prompts, history and attachments), the model catalog, and the bundled Codex quota reader use the account's route. Model streaming uses HTTP for assigned accounts. If an assigned proxy fails, ARC will not retry that request directly. An assignment change applies to new requests; changing an existing assignment also closes that proxy's active tunnels for the account.

**Traffic** shows sent/received tunnel bytes, connections and tunnel errors for today, the last seven days or the last 30 days (UTC), by proxy and Codex account. Sign-ins before an account exists and connectivity checks have their own row. The counters include TLS tunnel data but not underlying TCP overhead or the corporate proxy's own accounting. No request or response bodies are stored for the dashboard.

An account assignment applies to Codex traffic. For a company policy that requires every process on the workstation to use a proxy, configure the operating system or corporate gateway to deny direct external egress, including that of plugins, terminal commands, remote MCP services and updaters. Deploy ARC and the embedded browser ahead of time on restricted machines. Only assign a proxy from a trusted source; ARC's account feature does not configure the workstation firewall.

Before deploying, verify two accounts against two proxies in an isolated ARC profile. Complete device sign-in, send a prompt with an attachment, and refresh the quota for each. Stop proxy A and confirm A cannot continue while B still works. Confirm a third account explicitly set to **No proxy** still works wherever the workstation policy permits it. Compare the traffic dashboard with the proxy logs and check that the host emitted no direct connections for the assigned accounts.

## Codex App Server experiment

The [adapter](../packages/core/script/arc-codex/adapter.ts) is isolated from production chat routing. To inspect an already authenticated profile, set `ARC_PROBE_BIN` to the absolute path of the standalone App Server and `ARC_PROBE_HOME` to its absolute Codex home. Run `bun script/arc-codex/probe.ts` from `packages/core`. It defaults to keyring storage. Use `--default-store` for a profile configured by Codex itself. Add `--chat` only to send a fixed prompt that consumes model quota.

The prototype uses the profile's default model, experimental isolated dynamic tools and ephemeral threads. It interrupts Codex at the first tool call so SessionRunner can run the tool. A later step replays history and adds a continuation prompt. This differs from a native model step. Concurrent calls, media, model options, usage accounting, compaction, approvals and recovery still require compatibility work before switching ARC chats to this transport.

## Signed desktop updates

Stable Windows and macOS builds use Rune's settings, update notification, staging and restart flow. The only manifest is [latest.json](https://github.com/Nothing-Software/NothingARC/releases/latest/download/latest.json). The updater requires a valid Ed25519 signature, an increasing sequence, a newer ARC version and the platform signing identity. The installation bundle is separate from the profile. Keep the application ID, profile paths and CLI channel stable across releases. Local debug builds have no production feed.

The [ARC release workflow](../.github/workflows/arc-release.yml) runs for a tag matching `arc/version.txt` on Nothing-Software/NothingARC. It builds Windows setup and tar.zst files and macOS DMG and ZIP files for x64 and arm64. The final job signs the four update targets and creates a draft. Review and test that draft before marking it latest. Never reuse a test key for production.

1. Generate a dedicated key offline with the pinned Rune tool's `rune-update-sign keygen`. Keep the seed offline with a protected backup. Set repository variables `ARC_UPDATE_PUBLIC_KEY` (64 hex digits), `ARC_WINDOWS_PUBLISHER` (certificate common name) and `ARC_MAC_TEAM_ID`.
2. Restrict both GitHub environments to approved release tags and reviewers. In `arc-signing` set `ARC_PFX`, `ARC_PFX_PASSWORD`, `ARC_MAC_P12`, `ARC_MAC_PASSWORD`, `ARC_APPLE_ID` and `ARC_APPLE_PASSWORD`. Encode both certificate files in base64. Use an app-specific password for notarization.
3. Keep the base64 Ed25519 seed in `ARC_UPDATE_SEED` only in the `arc-release` environment. Verify the signed manifest and payload URLs before publication. Leave inherited workflows disabled.
4. On each platform, upgrade a disposable installation from the previous signed version. Verify the restarted version, settings, account IDs, fixed and Auto chat bindings, and message history. Reject a modified signature and an older build. To revert a published change, build the corrected code with a higher ARC patch number.

## Versions and upstream updates

[version.txt](version.txt) tracks the ARC version. In `f2.7.1`, `2.7` is the upstream release line and `1` is the first ARC update on that line. Increment the final number for each ARC update. [upstream.toml](upstream.toml) records the exact upstream tag and commit separately.

Start new work from `main`. When upstream publishes `v2.8.0`, fetch its exact tag and compare the peeled commit with the official release. Use the same Windows smoke procedure on the untouched tag before applying ARC changes.

On a new clone of the fork, add the read-only upstream remote before fetching.

```powershell
git remote add upstream https://github.com/anomalyco/opencode.git
git remote set-url --push upstream DISABLED
git config remote.pushDefault origin
```

```powershell
git fetch --no-tags upstream refs/tags/v2.8.0:refs/tags/v2.8.0
git rev-parse 'refs/tags/v2.8.0^{commit}'
git log --reverse --no-merges --ancestry-path --oneline v2.7.0..main
git switch -c arc-2.8 refs/tags/v2.8.0
```

On the new branch, port ARC identity and release safeguards first, update both metadata files, and restart numbering at `f2.8.1`. Then cherry-pick the UI commits individually, oldest first, with `git cherry-pick -x <commit>`. Resolve conflicts at the relevant UI layer and check the affected live screens. Record any intentionally dropped patches in the new branch. Preserve the published history on `main`. Push the new branch to `origin` only.

### Compare an upstream tag with ARC

Use separate temporary profiles on the same host for both builds. Record the upstream commit, ARC revision, CLI version, operating system and architecture. Check startup, a streamed answer, a tool call, interruption and reopening the chat after a restart on both builds. Then run the two-account scenarios above on ARC.

For ARC, also check a reply that finishes before the account list loads, an offline restart with cached quota data, and an older quota profile. Inspect the staged CLI and App Server on both architectures for Windows and macOS. Run each native package on its target platform before publishing. Archive verification alone does not establish that the application launches.

## Publishing

The Nothing Software fork has GitHub Actions disabled in its repository settings. Its inherited workflows include scheduled releases, deployment jobs, and references to upstream signing credentials and publishing infrastructure. Keep Actions disabled until ARC has reviewed, fork-owned workflows. Do not supply upstream secrets, run the upstream packaging or publication scripts on the fork, or publish a release or tag an ARC version before owner approval.
