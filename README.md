<p align="center"><img src=".github/dove.png" width="112" alt=""></p>

<h1 align="center">dove</h1>

<p align="center">A desktop agent for macOS.<br>Say or type what you want, and it does it in the apps you already use.</p>

<p align="center">
  <a href="#what-you-see">What you see</a> ·
  <a href="#how-it-works">How it works</a> ·
  <a href="#build">Build</a> ·
  <a href="CONTRIBUTING.md">Contributing</a> ·
  <a href="SECURITY.md">Security</a>
</p>

<p align="center"><img src=".github/preview.png" alt="dove drafting a reply in Mail: the island under the menu bar says what it is doing, and dove's own pointer says it is not sending yet"></p>

> [!NOTE]
> dove is in early development. Nothing is ready to install yet. The pictures show the interface as designed, and the app is being built toward them.

## What you see

### The island

A glass mark and a small pill sit under the menu bar. One line says what dove is doing, and the stop button is always there. Press Esc twice to stop everything.

<p align="center"><img src=".github/island.png" alt="The island in eight states: waking, listening, hearing, working, several at once, asking, done and typing"></p>

### The pointer

dove draws its own violet pointer beside yours, so you always see where it is working. A short label says what it is about to do. Move your mouse and it pauses.

<p align="center"><img src=".github/pointer.png" alt="dove's pointer moving, clicking, typing, dragging, pausing when you take over, and aiming at a Send button with the label Not yet"></p>

### Lanes

Ask for the next thing while the last one runs. Each request gets its own lane. Stop one, and the others keep going.

<p align="center"><img src=".github/lanes.png" alt="Five requests in a list under the island: three running with progress bars, one waiting for review and one done"></p>

## How it works

| Part      | What it does                                                                                                       |
| --------- | ------------------------------------------------------------------------------------------------------------------ |
| **Ear**   | Turns speech into words while you talk.                                                                            |
| **Eyes**  | Read every window through the accessibility tree and keep the latest frame of each display.                        |
| **Mind**  | A local reflex for short known commands, a quick decider, and a planner that turns a request into native actions. |
| **Hands** | Press, write, scroll, open apps and arrange windows, on the exact element the planner names.                       |
| **Guard** | Waits for you on actions you marked "ask first", and stops everything when you say stop.                           |

All of them run at once, so you can interrupt or correct dove at any moment.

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

## Build

You need a Mac and [rustup](https://rustup.rs), which reads `rust-toolchain.toml`. The checks also need `cargo-deny` and `cargo-machete`. dove is built and tested on macOS 26.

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

To report a security issue, follow [SECURITY.md](SECURITY.md) instead of opening a public issue.

## License

[Apache-2.0](LICENSE)
