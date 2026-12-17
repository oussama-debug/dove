<div align="center">

<img src=".github/dove.png" width="96" alt="">

<h1>dove</h1>

<h3>Say it. Your Mac does it.</h3>

<p>A desktop agent for macOS that works in the apps you already use.</p>

[![License](https://img.shields.io/badge/license-Apache--2.0-000000?style=flat&colorA=000000&colorB=000000)](LICENSE)
[![Checks](https://img.shields.io/github/actions/workflow/status/oussama-debug/dove/ci.yml?branch=main&style=flat&colorA=000000&colorB=000000&label=checks)](https://github.com/oussama-debug/dove/actions/workflows/ci.yml)
[![macOS](https://img.shields.io/badge/macOS-26-000000?style=flat&colorA=000000&colorB=000000)](#build-from-source)

<p>
  <a href="#features">Features</a> ·
  <a href="#how-it-works">How it works</a> ·
  <a href="#build-from-source">Build</a> ·
  <a href="CONTRIBUTING.md">Contributing</a> ·
  <a href="SECURITY.md">Security</a>
</p>

</div>

<p align="center"><img src=".github/preview.png" alt="dove drafting a reply in Mail: the island under the menu bar says what it is doing, and dove's own pointer says it is not sending yet"></p>

## What is dove?

dove is a desktop agent for the Mac. You say or type what you want, and it does the work in your own apps, on the real buttons and fields, where you can watch it. It tells you what it is doing in one line, asks before anything it cannot undo, and stops the moment you say so.

There is no server and no account. dove talks only to the AI providers you choose, with your own keys.

> [!NOTE]
> dove is in early development, and nothing is ready to install yet. The pictures show the interface as designed; the app is being built toward them.

## Features

### One line at the top of the screen

The island sits under the menu bar. It listens, says what dove is doing, and asks when it needs you. The stop button is always there, and Esc twice stops everything.

<p align="center"><img src=".github/island.png" alt="The island in four moments: listening, working on a reply with two more tasks behind it, asking before it sends, and done"></p>

### A pointer of its own

dove moves its own violet pointer, never yours, so you always see where it is about to act. Before anything final, like Send, it stops and waits for you. Move your mouse, and it pauses.

<p align="center"><img src=".github/pointer.png" alt="dove's pointer resting on the Send button of a reply with the label Waiting for you, while the island asks: Send it now?"></p>

### Several things at once

Ask for the next thing while the last one runs. Each request gets its own lane, with its own progress and its own stop button.

<p align="center"><img src=".github/lanes.png" alt="Five requests in a list under the island: three running with progress bars, one waiting for review and one done"></p>

## How it works

| Part      | What it does                                                                                                       |
| --------- | ------------------------------------------------------------------------------------------------------------------ |
| **Ear**   | Turns speech into words while you talk.                                                                            |
| **Eyes**  | Read every window through the accessibility tree and keep the latest frame of each display.                        |
| **Mind**  | A local reflex for short known commands, a quick decider, and a planner that turns a request into native actions. |
| **Hands** | Press, write, scroll, open apps and arrange windows, on the exact element the planner names.                       |
| **Guard** | Waits for you on actions you marked "ask first", and stops everything when you say stop.                           |

All five run at once, so you can interrupt or correct dove at any moment.

## Privacy

- No server and no account. Keys stay in the macOS keychain.
- Your words, window text and frames go only to the providers you set up.
- Any provider works. A new one is an adapter in `packages/models`, and nothing else changes.

## Targets

| Path                            | Target       |
| ------------------------------- | ------------ |
| Known command, speech to action | p95 ≤ 250 ms |
| End of speech to first action   | p50 ≤ 900 ms |
| Stop to everything stopped      | < 50 ms      |
| Key or speech to the island     | ≤ 16 ms      |

Measured numbers will be added once recorded runs exist.

## Build from source

You need:

- A Mac. dove is built and tested on macOS 26.
- [rustup](https://rustup.rs), which installs the toolchain named in `rust-toolchain.toml`.
- `cargo-deny` and `cargo-machete`, for the checks.

```sh
git config core.hooksPath .githooks
tools/verify.sh full
tools/verify.sh desktop
cargo run --release -p dove-desktop-gpui
```

dove reads the providers' keys from the login keychain, under the service `dev.dove.app`. Without the planner's key it does not act.

On first launch, allow Accessibility, Screen Recording and Microphone in System Settings, under Privacy and Security. The menu bar icon opens each one.

## Project layout

```text
apps/desktop-gpui   the app: the island, the overlay, and the engine behind them
packages/agent      one request from start to end
packages/contract   types shared by the engine and the interface
packages/eyes       windows and frames, at every moment
packages/mac        everything that touches macOS
packages/models     provider adapters
packages/native     window calls the UI framework does not offer
packages/runtime    lanes that hear, think and act at once
packages/tools      the actions a planner may call
```

## Contributing

Pull requests are welcome. For anything bigger than a small fix, open an issue first. [CONTRIBUTING.md](CONTRIBUTING.md) has the setup and the checks.

## Security

To report a security issue, follow [SECURITY.md](SECURITY.md) instead of opening a public issue.

## License

dove is licensed under [Apache-2.0](LICENSE).
