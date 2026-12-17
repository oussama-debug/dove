<p align="center"><img src=".github/dove.png" width="160" alt=""></p>

# dove

A desktop agent for macOS. Say or type what you want, and it does it in the apps you already use.

Early development. Nothing is ready to install yet.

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

You need Bun 1.4.5, Node.js 24, rustup (it reads `rust-toolchain.toml`), `cargo-deny` and `cargo-machete`.

```sh
bun install
git config core.hooksPath .githooks
bun run verify
bun run verify:desktop
cd apps/desktop && bun run app
```

On first launch, allow Accessibility, Screen Recording and Microphone in System Settings, under Privacy and Security.

## Layout

```text
apps/desktop      the app: the island, the overlay and the native side
packages/agent    one request from start to end
packages/contract types shared by the engine and the interface
packages/eyes     windows and frames, at every moment
packages/mac      everything that touches macOS
packages/models   provider adapters
packages/runtime  lanes that hear, think and act at once
packages/tools    the actions a planner may call
packages/ui       interface components
```

## Contributing

Pull requests are welcome. Start with [CONTRIBUTING.md](CONTRIBUTING.md).

## License

[Apache-2.0](LICENSE)
