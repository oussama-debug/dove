<p align="center"><img src=".github/dove.png" width="120" alt=""></p>

<h1 align="center">dove</h1>

<p align="center">A desktop agent for macOS. Say or type what you want, and it does it in the apps you already use.</p>

<p align="center">Early development. Nothing is ready to install yet.</p>

<p align="center"><img src=".github/preview.png" alt="dove writing a reply in a mail app: the island at the top of the screen says what it is doing, and its own pointer carries the plan as a short checklist"></p>

## What you see

These pictures show the interface as designed. The app is being built toward them.

**The island.** A glass mark and a small pill sit at the top centre of the screen. One word or one line says what dove is doing, and the stop button is always there. Esc twice stops everything.

<p align="center"><img src=".github/island.png" alt="The island in eight states: waking, listening, hearing, working, several tasks at once, asking, done, and typing"></p>

**The pointer.** dove draws its own violet pointer, so you always see where it is working, with its plan beside it. Move your mouse or type, and it pauses.

**Lanes.** Ask for the next thing while the last one runs. One task works in front, up to three more run in the background without touching your pointer, and the rest wait in a queue.

<p align="center"><img src=".github/lanes.png" alt="Three tasks running at once in a list under the island, with a finished task card on the right"></p>

## How it works

- **Ear** turns speech into words while you talk.
- **Eyes** read every window through the accessibility tree and keep the latest frame of each display.
- **Mind** has three layers: a local reflex for short known commands, a quick decider, and a planner that turns a request into native actions.
- **Hands** press, write, scroll, open apps and arrange windows, on the exact element the planner names.
- **Guard** waits for you on actions you marked "ask first", and stops everything when you say stop.

All of them run at once, so you can interrupt or correct dove at any moment.

## Principles

- No server and no account. Keys stay in the system keychain.
- Any provider. A new one is an adapter in `packages/models`; nothing else changes.
- Your words, window text and frames go only to the providers you set up.

## Targets

| Path                            | Target       |
| ------------------------------- | ------------ |
| Known command, speech to action | p95 ≤ 250 ms |
| End of speech to first action   | p50 ≤ 900 ms |
| Stop to everything stopped      | < 50 ms      |
| Key or speech to the island     | ≤ 16 ms      |

Measured numbers will be added once recorded runs exist.

## Build

You need rustup (it reads `rust-toolchain.toml`), `cargo-deny` and `cargo-machete`.

```sh
git config core.hooksPath .githooks
tools/verify.sh full
tools/verify.sh desktop
cargo run --release -p dove-desktop-gpui
```

dove reads the providers' keys from the login keychain, under the service `dev.dove.app`. Without the planner's key it does not act.

On first launch, allow Accessibility, Screen Recording and Microphone in System Settings, under Privacy and Security. The menu bar icon opens each one.

## Layout

```text
apps/desktop-gpui the app: the island, the overlay, and the engine behind them
packages/agent    one request from start to end
packages/contract types shared by the engine and the interface
packages/eyes     windows and frames, at every moment
packages/mac      everything that touches macOS
packages/models   provider adapters
packages/native   window calls the UI framework does not offer
packages/runtime  lanes that hear, think and act at once
packages/tools    the actions a planner may call
```

## Contributing

Pull requests are welcome. Start with [CONTRIBUTING.md](CONTRIBUTING.md).

## License

[Apache-2.0](LICENSE)
