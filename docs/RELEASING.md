# Releasing

Releases are signed so the in-app updater can verify them. The signing key never lives in this repository.

## One-time setup

1. **Signing key** (kept outside the repo and outside any cloud-synced folder, and backed up privately):
   ```bash
   npx tauri signer generate -w ~/.keystroke-overlay-keys/updater.key
   ```
   Paste the printed **public** key into `src-tauri/tauri.conf.json` → `plugins.updater.pubkey`.
   If the private key is lost, installed copies can never auto-update again; if it leaks, anyone could ship updates.
   `tools/release.mjs` reads it from `~/.keystroke-overlay-keys/updater.key`.
2. **Stable channel release** (manual releases only; the Release workflow creates it if it is missing): on GitHub create a
   release tagged `channel-stable`, tick *pre-release* (so it never becomes "latest"), title "Stable channel". It only ever
   holds `stable.json`.

## Code signing (Windows; not active)

Two different signatures, both needed:
- **Update signature** (above): lets the app check an update came from us. Users never see it.
- **Code signing** (Authenticode): Windows shows it as the publisher. Without it, SmartScreen warns on every download
  and antivirus tools are quicker to flag a program that watches the keyboard. SignPath Foundation signs open-source
  projects for free; the certificate is in **their** name ("SignPath Foundation"), linked to this repository.

**Status: not active.** SignPath Foundation declined the application on 2026-10-18 (not enough public visibility yet)
and invited a new one later, so releases are unsigned ([decision 0012](decisions/0012-releases-stay-unsigned-for-now.md)).
The steps below are kept for a new application.

The release workflow is ready for it: until `SIGNPATH_ORGANIZATION_ID` is set it builds unsigned, as before. To turn
it on (the maintainer, once):
1. **Apply** at signpath.org with this repository. They check it is open source (MIT), public, built on GitHub
   Actions, and has the code signing policy in README.md (the "Code signing" section). Approval can take a few weeks.
2. Turn on **two-factor login** on GitHub and SignPath for everyone who can change the repository (they require it).
3. In SignPath, once the project exists:
   - an **artifact configuration** that signs every `.exe` in the uploaded zip (both uploads are one file each):
     ```xml
     <?xml version="1.0" encoding="utf-8"?>
     <artifact-configuration xmlns="http://signpath.io/artifact-configuration/v1">
       <zip-file>
         <pe-file path="*.exe">
           <authenticode-sign/>
         </pe-file>
       </zip-file>
     </artifact-configuration>
     ```
   - the **release-signing** policy, with GitHub as its trusted build system and the maintainer as approver (every
     signing request then waits for the maintainer's approval in SignPath, like the "release" environment on GitHub);
   - an **API token** for a CI user that may submit signing requests.
4. On GitHub → Settings → Secrets and variables → Actions:
   - secret `SIGNPATH_API_TOKEN`;
   - variables `SIGNPATH_ORGANIZATION_ID`, `SIGNPATH_PROJECT_SLUG`, `SIGNPATH_SIGNING_POLICY_SLUG` and
     `SIGNPATH_ARTIFACT_CONFIGURATION_SLUG` (the names SignPath shows).

What a release then does (`.github/workflows/release.yml`): build the app's `.exe` → SignPath signs it → pack it into
the installer → SignPath signs the installer → check both signatures → make the update signature over the signed
installer → publish. Each SignPath step waits up to an hour for approval. `tools/release.mjs --stage app | installer |
finish` runs one part each; on your PC it runs all three, unsigned. The uninstaller inside the installer stays
unsigned (SignPath can't reach inside an NSIS installer); Windows only shows it when someone uninstalls.

## Mac download (Apple Silicon, not signed by Apple)

Every release also gets `Keystroke-Overlay_<version>_macOS-arm64.zip` attached, with no extra step. After the Windows
release is published, the Release workflow runs `.github/workflows/mac-app.yml` on a Mac machine (it uses no secrets and
no build cache), and the last job, `mac-publish`, attaches the zip to the same release. The zip holds
`Keystroke Overlay.app` and `THIRD-PARTY-NOTICES.html` for the Mac build (`node tools/notices.mjs --target
aarch64-apple-darwin`). `ci.yml` runs the same workflow whenever the app's Rust code, packages or workflows change, so a break shows up before release day. To try
it without releasing: Actions → **Mac app** → Run workflow, and download the `mac-app` artifact.

What to know:
- The app is **not signed or notarized by Apple**. The workflow signs the whole app ad hoc (which Apple Silicon needs) and
  checks that signature. On first launch macOS blocks it; the person clicks **Open Anyway** in System Settings → Privacy &
  Security. Signing and notarizing would need an Apple Developer account (US$99 a year); the project uses the free route,
  so they are not planned.
- **In-app updates on a Mac** ([0017](decisions/0017-macs-update-in-the-app.md)). After attaching the zip, `mac-publish`
  (in the `release` environment, so it waits for your approval like the Windows job) signs
  `Keystroke-Overlay_<version>_macOS-arm64.app.tar.gz` with the update key and adds `darwin-aarch64` entries to
  `latest.json` and, for a Stable release, `stable.json`. It and `linux-publish` take turns on the manifests.
- **The Mac signing certificate.** Before `mac-publish`, `mac-sign` (also in `release`, on a Mac machine) signs the app
  with the project's own self-made certificate instead of ad hoc, so macOS sees every update as the same app and keeps
  its keyboard permission. Until the two secrets below exist, it leaves the app signed ad hoc and says so in a warning.
  Make the certificate once, on the Mac, in Terminal (it's valid for ten years; Apple's `/usr/bin/openssl`):

  ```bash
  mkdir ~/ko-signing && cd ~/ko-signing
  printf '[req]\ndistinguished_name=dn\nx509_extensions=ext\nprompt=no\n[dn]\nCN=Keystroke Overlay Mac signing\n[ext]\nbasicConstraints=critical,CA:false\nkeyUsage=critical,digitalSignature\nextendedKeyUsage=critical,codeSigning\n' > cert.cnf
  /usr/bin/openssl req -x509 -newkey rsa:2048 -nodes -days 3650 -config cert.cnf -keyout key.pem -out cert.pem
  /usr/bin/openssl pkcs12 -export -inkey key.pem -in cert.pem -name "Keystroke Overlay Mac signing" -out signing.p12
  base64 -i signing.p12 | pbcopy
  ```

  The last but one command asks for a password. Then in GitHub, **Settings → Environments → release → Add environment
  secret**: `MAC_SIGNING_P12` (paste; the last command copied it) and `MAC_SIGNING_P12_PASSWORD`. Keep `signing.p12`
  and its password where you keep the update key, then delete the folder. A new certificate later (lost, or after ten
  years) works too, but Mac users renew the keyboard permission once more.
- After every update the person must allow keyboard access again: the window offers **Renew keyboard access**, which clears the old entry (`tccutil reset ListenEvent com.keyoverlay.app`); the
  permission belongs to one exact build and every build has a new code hash. The user guide says how; the ways around it
  are in docs/MAC-PORT.md.
- **The first release that carries the zip (v2.0):** the workflow builds in CI (green since October 2026), but its release jobs (attaching the zip) first run with this release, so check the release page afterwards (or try it first: Actions →
  **Mac app** → Run workflow). Say in that release's CHANGELOG entry that a Mac download
  (Apple Silicon, Open Anyway on first launch) is attached.
- If the Mac job fails, the Windows release is already published. Fix the cause, then re-run only the failed jobs; the
  upload replaces any earlier zip (`--clobber`).
- Intel Macs are not covered yet.

## Linux download (x86-64)

Every release also gets `Keystroke-Overlay_<version>_linux-x86_64.AppImage` (one file that runs on most distributions)
and `Keystroke-Overlay_<version>_linux-amd64.deb` (Debian and Ubuntu) attached, with no extra step. After the Windows
release is published, the Release workflow runs `.github/workflows/linux-app.yml` on Ubuntu 22.04 (no secrets, no build
cache), and `linux-publish` attaches both files to the same release and signs the AppImage for the updater. `ci.yml` runs the same workflow whenever the app's Rust code, packages or workflows change. To
try it without releasing: Actions → **Linux app** → Run workflow, and download the `linux-app` artifact.

What to know:
- **The AppImage's start-up program (`AppRun`) is kept in the repository**, in `tools/linux/` with its SHA-256 checksum,
  and put where Tauri's bundler looks before it would download it. Builds then don't depend on that download (it failed
  for hours once, stopping every Linux build), and a changed file stops the build. It comes from the AppImage project
  (MIT), mirrored by Tauri at `tauri-apps/binary-releases`, release `apprun-old`. To update it (only when a Tauri
  upgrade needs a newer one): download the new file from that release, replace `tools/linux/AppRun-x86_64`, write its
  `sha256sum` into `AppRun-x86_64.sha256`, and let the Linux app workflow prove it builds. Its license,
  `tools/linux/AppRun.LICENSE.txt` (word for word from AppImageKit), goes into the Linux notices (`tools/notices.mjs`).
- Key capture works on **X11 desktops**, and on **Wayland desktops** for users in the `input` group ([LINUX-PORT.md](LINUX-PORT.md)).
- **In-app updates on Linux (AppImage only).** After attaching the files, `linux-publish` signs the AppImage with the
  update key and adds `linux-x86_64-appimage` and `linux-x86_64` entries (the same signature and download link) to `latest.json` and, for a Stable release,
  to `stable.json`. The build job never sees the key: `linux-publish` runs in the `release` environment, so **GitHub asks
  for your approval a second time** (once for the Windows job, once for this one), and only the signing step is given the
  key. The step refuses to touch a manifest that belongs to another version. The .deb can't update itself; it stays a
  download, and a copy installed from it says so when you check for updates (the app only checks on Linux when it runs as
  an AppImage, so it is never offered the AppImage). An AppImage that is not run as an AppImage (copied elsewhere) may not be able to replace itself.
- **The first release that carries them (v2.0):** the workflow builds and is tested in CI, but `linux-publish` first runs with this release, so check the release page afterwards (or try it first: Run
  workflow), and mention the Linux downloads in that release's CHANGELOG entry.
- If the Linux job fails, the Windows release is already published. Fix the cause and re-run only the failed jobs; the
  upload replaces any earlier files (`--clobber`).

## Versioning rule (decides the channel)

`x.y.z` — **the middle number is Stable, the last number is Latest.**

- **`x.y.0`** (1.2.0, 1.3.0, …) → published to **Stable and Latest**. These are the releases to recommend to everyone.
- **`x.y.z`, z > 0** (1.2.1, 1.2.2, …) → **Latest only**: quick fixes for people who want them right away.
- **An important fix for Stable users** (say, a bug in the first Stable release): when you run the Release workflow on a patch version, tick
  **"Also make this the Stable version"**. The release is then published to Stable too.

`tools/release.mjs` applies this automatically (it writes `stable.json` only when the version ends in `.0`;
`--stable` / `--latest-only` override it for a rare exception).

## The easy way: one click on GitHub (recommended)

The repository has a **Release** workflow (`.github/workflows/release.yml`) that does everything below by itself.

One-time setup: an environment named `release` with yourself as a
**required reviewer** (every release then waits for your approval before the signing key is used), holding both secrets:
`TAURI_SIGNING_PRIVATE_KEY` (the text of your `updater.key`) and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` (the key's password;
see "Signing key password" below). Keep both in the `release` environment, not at the repository level: an environment
secret wins over a repository secret with the same name, so a newer copy at the repository level is silently ignored.
That is what failed the first two v1.4.0 runs with "Wrong password for that key".

**Safety rules the workflow enforces:** it only releases a commit that is already on `main` (merge first); every GitHub
Action it uses is pinned to an exact commit, and Dependabot (`.github/dependabot.yml`) opens a pull request each month when
one has a new version, for you to review; and it uses no shared build cache, so nothing another workflow left behind can end
up inside a signed installer.

Each release (a coding assistant such as Claude Code can do steps 1 and 2 with the GitHub command-line tool; the person
releasing then only approves it, from the website or the GitHub phone app):
1. Raise the version (`package.json`, `package-lock.json`, `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`;
   the release reads it from `tauri.conf.json`) and add the CHANGELOG entry.
2. GitHub → **Actions → Release → Run workflow** → type the version to confirm → **Run** (or push a tag named `v<version>`).
3. It checks the version/tag/CHANGELOG match and that the release doesn't already exist, runs `npm test`, builds and signs the
   installer, creates the GitHub release with the CHANGELOG text as the notes (the update manifests `latest.json` and `stable.json` carry the same full text, because the in-app update dialog shows the manifest's notes), and — for `x.y.0` versions — updates the Stable channel.

The signing key is read from the encrypted secret and never appears in logs; pull requests from forks cannot access it.
The manual steps below are the fallback (and what the workflow runs internally).

## Signing key password

The update key has a password (since October 2026), kept in the maintainer's password manager and in the `release` environment's secret
`TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Without it the key can't sign anything, and nobody can recover it.

To change the password, change it on the **same** key: that keeps the public key, so every installed copy keeps
updating. Never generate a new key for this: a new key would cut off every existing install from updates. On Windows,
in PowerShell, with [minisign](https://github.com/jedisct1/minisign/releases) downloaded (`$minisign` = the full path
of its `x86_64\minisign.exe`):

1. Back up `~/.keystroke-overlay-keys/updater.key` somewhere private and offline first.
2. Unpack it (the file is a base64-encoded minisign key), change the password, and pack it again:
   `[IO.File]::WriteAllBytes("$PWD\updater.minisign", [Convert]::FromBase64String((Get-Content updater.key -Raw)))`,
   then `& $minisign -C -s .\updater.minisign` (it asks for the current password, then the new one twice), then
   `[Convert]::ToBase64String([IO.File]::ReadAllBytes("$PWD\updater.minisign")) | Set-Content updater.key -NoNewline`
   and delete `updater.minisign`.
3. Check it before relying on it: sign a test file with `npx --yes @tauri-apps/cli@<the project's version> signer sign
   -f updater.key test.txt` (the password in `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`), decode `test.txt.sig` and
   `plugins.updater.pubkey` (in `src-tauri/tauri.conf.json`) from base64, and run `minisign -V` on them. It must say
   "Signature and comment signature verified".
4. Update both secrets in the `release` environment, straight from the checked file and password so nothing is
   retyped (in the project folder, signed in with `gh auth login`; `$pw` is the password that passed step 3):

   ```powershell
   gh secret set TAURI_SIGNING_PRIVATE_KEY_PASSWORD --env release --body $pw
   cmd /c "gh secret set TAURI_SIGNING_PRIVATE_KEY --env release < ""%USERPROFILE%\.keystroke-overlay-keys\updater.key"""
   gh secret list --env release
   ```

   The list should show both as just updated (`cmd`'s `<` passes the file unchanged; a PowerShell pipe can alter it).
   Then replace every backup of the old file.

## Release notes format

From v1.4.0 (v1.3.0 and earlier used bold lines, which the app still colors), every CHANGELOG entry uses only these sections, in this order, each as a `###` heading. Leave out a section with
nothing in it. The app colors each one in "What's new" and the update popup, and `tools/changelog-section.mjs` (run by
the release workflow) refuses an entry with another heading, the wrong order or a section twice.

| Heading | For |
|---|---|
| `### ✨ New` | things you couldn't do before |
| `### 🛠 Improved` | things that work better |
| `### 🐛 Fixed` | bugs that are gone |
| `### ⚡ Performance — vX.Y.Z vs vA.B.C` | speed and memory, with numbers against the last release (the part after " — " is free) |
| `### 🧰 Under the hood` | changes for developers |

Don't end the entry with "Your settings … are kept": the script adds that line to every release. The list of sections
lives in `ui/settings/release-notes.js`; add a section there, give it a color token in `settings.css`, and add a row
here.

## Every release (manual)

1. Raise `version` in the same five files as above (same number).
2. Add an entry to [CHANGELOG.md](../CHANGELOG.md) in the release notes format above.
3. `npm test`
4. Build + sign:
   ```bash
   npm run release -- "short note"              # Stable too, automatically, if the version is x.y.0
   npm run release -- --manual "short note"     # the in-app updater can't apply it; users are sent to GitHub
   npm run release -- --stable "short note"     # a patch release that Stable users should get too
   npm run release -- --latest-only "note"     # an x.y.0 that should not go to Stable (rare)
   ```
   Output goes to `release/<version>/` (git-ignored).
5. On GitHub: Releases → new release tagged `v<version>`; paste the CHANGELOG entry as the description (the in-app
   "What's new" window fetches this text); upload `Keystroke-Overlay_<version>_x64-setup.exe` and `latest.json`.
6. For an `x.y.0` release: upload `stable.json` (the script creates it) to the `channel-stable` release (delete the old one first).

## Channels

- **Latest** reads `releases/latest/download/latest.json` — every release.
- **Stable** reads `releases/download/channel-stable/stable.json` — only `x.y.0` releases (see the versioning rule above).
- Users are never downgraded; a Stable user simply waits until Stable catches up.

## How the app uses this

A background check runs about once an hour while the app is running, and when the settings window opens (can be turned off).
If something newer exists, the tray icon gets an orange dot and an "Update available" entry at the top of its menu (it opens
General), and a button appears in the settings window; the user must click it and confirm. The installer is verified against the public key before it runs.

## Third-party notices

The app is built from open-source libraries whose licenses ask that their notices go with the app. The release
workflow writes them (`npm run notices`, using cargo-about 0.9.2 and `src-tauri/about.toml`), puts the file in the
installer (it lands next to the app as `THIRD-PARTY-NOTICES.html`) and attaches it to the GitHub release.

If a library update brings a license that is not listed in `src-tauri/about.toml`, the release stops there. Check that
the new license is compatible with MIT (permissive licenses like MIT, BSD or Apache are; GPL and AGPL are not), then add
it to the list. To try it on your PC: `cargo install cargo-about --version 0.9.2 --locked --features cli`, then
`npm run notices`.

## After publishing: antivirus

A program that reads the keyboard is exactly what antivirus tools watch for, and a new version has no reputation yet.
After each public release (it takes about five minutes):

1. Download the installer from the release page and scan it on your PC with Windows Security (right-click → Scan).
2. If Windows Security flags it, submit the installer at microsoft.com/wdsi/filesubmission as a **software
   developer**, and say it was detected incorrectly. In the notes, link the release page and say it is an open-source
   keystroke overlay for OBS whose keys never leave the PC. If nothing is flagged, there is nothing to do.
3. If a user reports another antivirus (Avast, Norton, Kaspersky, …), use that vendor's false-positive form the same way.
4. On the user's issue, say what was submitted, and again when the vendor has cleared it: the user guide tells people to
   wait for that before restoring a quarantined copy.

Signed releases (Code signing above) build reputation much faster, so these reports become rare.

## Checks before publishing a public release

- `npm run check:privacy` passes
- **Five minutes on the Mac** (the M1), with the Mac download from the draft or the **Mac app** workflow's artifact:
  1. Install it over the previous version and open it (first time: **Open Anyway** in System Settings → Privacy &
     Security).
  2. Keyboard access: if keys don't show, the notice offers **Renew keyboard access** (or, on a copy it doesn't
     recognize as updated, **Allow keyboard access**); switch it on, **Restart now**. With the release's signing
     certificate the permission survives updates, so after the first certificate-signed release this step should be
     needed only once.
  3. In OBS, press a few keys, including a modifier and an F key with Fn: they light up and let go.
  4. Click through every tab of the settings window: Mac words (⌘, menu bar, Open at login), nothing cut off, no
     Windows-only option.
  5. Switch **General → Appearance → Language** to one other language and back: the window reloads in it, nothing cut
     off, and the menu bar menu follows.
  6. If something is wrong, don't publish: note it in docs/MAC-PORT.md and fix it first.
- **Right after publishing, on the Mac:** with the previous version installed, **Check now**, then **Update now**: it
  installs and the app opens again by itself (a copy older than v2.2.0 closes instead; open it by hand). Keys show
  without renewing anything, except once when coming from an ad-hoc signed copy (v2.1 or older): then **Renew keyboard
  access** must appear and work. `latest.json` on the release must have `darwin-aarch64` entries; if `mac-publish`
  failed, re-run only it.
- The latest **Security scan** run (it runs every Monday; Actions → Security scan) is green
- The full e2e suite passes on your PC (`npm run test:e2e`); the **E2E (Windows)** workflow runs the same suite on GitHub for every pull request that changes the app or the tests, and on demand, and becomes a required release step once it has passed reliably there
- Dependency licenses still compatible with MIT: checked automatically (see Third-party notices)
- Test builds can use a local mock update server via the build-time variable `KEYOVERLAY_TEST_UPDATE_BASE`
  (never set it in a real build)
