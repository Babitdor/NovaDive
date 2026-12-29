<div align="center">

<img src="assets/cursor.png" width="60" alt="">

# NovaDive

**An ultra-fast computer-use agent for Windows and macOS, built in Rust.**

**Free to use with your existing subscriptions.** NovaDive adds no subscription fee or per-task charge.

Speak while it works, change your mind mid-task, and see every move.

[Releases](https://github.com/Babitdor/NovaDive/releases) · [Models](MODELS.md) · [Roadmap](DIVE4.md) · [Build from source](#development)

</div>

Say **"Open YouTube and find a Rust tutorial."** Press **Alt+Shift+Space** to talk, or type in the companion app. Keep talking to steer the run, and press **Esc** or **Stop** to cancel it.

## Install on Windows x64

1. Download and run the installer from [Releases](https://github.com/Babitdor/NovaDive/releases). It installs per user, adds a Start menu shortcut, and opens the welcome screen. The installed app does not need a Rust toolchain.
2. Choose **Install voice** or continue with text. The default voice pack includes **Cohere Transcribe 2 Nano (Q4_K_M, 14 languages)**, with **Moonshine Medium** and **GigaAM v4** selectable under **Settings → Voice**, plus **Silero VAD** for detecting speech. Downloads are SHA-256 verified and stored in `%LOCALAPPDATA%\NovaDive-Computer\voice-0.6`.
3. Choose a provider and sign in with its own login. Onboarding offers **Codex** and **Antigravity**; **Settings → Providers** also supports **Claude Code**, **OpenCode**, and other setup guides. Provider installs use Windows Package Manager (WinGet) when available. You can also enter an API key under **Settings → Model** and select a matching model.

The Windows installer is unsigned. Speech recognition runs locally; model-based commands send the transcript, relevant screen context, and requested screenshots to your selected provider. Only use NovaDive on content you are comfortable sharing.

## Install on macOS

Requires **macOS 14 or later** on **Apple Silicon**.

1. Open the disk image from [Releases](https://github.com/Babitdor/NovaDive/releases), drag NovaDive to Applications, and launch it. The app is not notarized yet; allow it under **System Settings → Privacy & Security → Open Anyway**.
2. In **System Settings → Privacy & Security**, enable NovaDive under **Accessibility** and **Screen & System Audio Recording**, then reopen the app. macOS asks for microphone access the first time you speak.
3. Choose **Install voice** (about 308 MiB) or continue with text. Voice files are stored in `~/Library/Application Support/NovaDive-Computer/voice-0.6`.
4. Choose a provider and sign in. Provider installs use [Homebrew](https://brew.sh), and sign-in opens in Terminal.

An update not signed with the same Developer ID is treated as a new app by macOS, so permissions may need to be granted again.

## Using NovaDive

- Press **Alt+Shift+Space** to toggle listening. Change the shortcut in **Settings → Controls**; **Esc** or **Stop** cancels an active task.
- Open **Settings → Appearance** to switch themes and accent colors. Changes apply immediately and are saved automatically.
- Turn on **Hide notch** or **Close to tray** in **Settings → Controls** if you prefer a quieter desktop experience. On macOS, the menu bar icon toggles listening and right-click opens or quits the app.
- Open the companion timeline to inspect utterances, steering updates, screen snapshots, tool calls, results, and timings. Runs can be copied or exported as Markdown or JSON.
- NovaDive checks public GitHub releases for stable updates at launch and every six hours. Settings and optional voice files are kept separately from the app binary.
- Supported providers include **ChatGPT via Codex, Claude Code, Antigravity, Cursor, OpenCode, Grok, Kiro, and Pi**, plus OpenAI-compatible, Anthropic, and Gemini API connections. Your provider's quotas and charges still apply.

## How it works

NovaDive combines local Windows UI Automation, screenshots, native input, and a Rust agent loop so the model plans actions while Rust handles coordinates, pacing, waits, and on-screen change detection. Voice steering updates the active run as you speak, and the notch shows whether the agent is thinking, acting, reading, watching, or verifying.

## Development

Prerequisites: the MSVC Rust toolchain and Windows SDK on Windows; Rust and Xcode Command Line Tools on macOS.

```powershell
cargo build --locked --release --workspace
cargo test --locked --workspace

# Launch the app
.\target\release\novadive.exe

# Run a live task with a full trace
.\target\release\novadive.exe run "Open Calculator and compute 57 * 8" --model gemini-helium --effort low

# Render a headless UI snapshot
.\target\release\novadive.exe snap --out timeline.png --tab timeline
```

The workspace is split into `novadive-core`, `novadive-uia`, `novadive-cursor`, `novadive-providers`, `novadive-voice`, `novadive-agent`, and `novadive-app`.

## Packaging and releases

- Windows: run `./scripts/package.ps1` to build `NovaDive-Setup.exe`.
- macOS: run `./scripts/package-mac.sh` to build the disk image and zip. Set `SIGN_IDENTITY` and `NOTARY_PROFILE` for signed and notarized builds.
- Stable release: update the workspace version and lockfile, push to `main`, then run the [Windows release workflow](https://github.com/Babitdor/NovaDive/actions/workflows/windows-release.yml) from `main`. The workflow tests the workspace, builds the installer, and creates the release tag. The [macOS release workflow](https://github.com/Babitdor/NovaDive/actions/workflows/macos-release.yml) then attaches the Mac app to that release.
