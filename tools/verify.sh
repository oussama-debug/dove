#!/bin/sh
# The repository's checks. `fast` runs before each commit; `full` checks the shared code on any
# machine; `desktop` checks the Mac crates on a Mac. The first check that fails ends the run with
# its exit code.
set -u
cd "$(git rev-parse --show-toplevel)" || exit 1

# The Mac crates build only on macOS, so `full` leaves them to `desktop`.
MAC_CRATES='dove-desktop-gpui dove-mac dove-native'

escapes() {
  (git grep --untracked -nIiE '#[[:space:]]*!?[[:space:]]*\[[[:space:]]*(allow|expect)[[:space:]]*\(|cfg_attr[[:space:]]*\(.*(allow|expect)[[:space:]]*\(' -- ':!tools/verify.sh'; [ $? -eq 1 ]) &&
    (git grep --untracked -nIE '(^|,)[[:space:]]*(allow|expect)[[:space:]]*\(' -- '*.rs'; [ $? -eq 1 ])
}

config() {
  files=$(git ls-files -co --exclude-standard) &&
    ! printf '%s\n' "$files" | grep -E '(^|/)\.cargo/config(\.toml)?$' &&
    for f in $(printf '%s\n' "$files" | grep '/Cargo\.toml$' | grep -vx 'packages/native/Cargo\.toml'); do
      grep -qx 'lints.workspace = true' "$f" || grep -A1 -x '\[lints\]' "$f" | grep -qx 'workspace = true' || {
        echo "$f: add [lints] workspace = true"
        return 1
      }
    done &&
    {
      [ "$(awk '/^\[workspace\.lints\./{p=1;next} /^\[/{p=0} p' Cargo.toml | grep -v -e '^$' -e '^unsafe_code')" = "$(awk '/^\[lints\./{p=1;next} /^\[/{p=0} p' packages/native/Cargo.toml | grep -v -e '^$' -e '^unsafe_code' -e '^undocumented_unsafe_blocks')" ] || {
        echo 'packages/native/Cargo.toml: its lints must match the workspace apart from unsafe'
        return 1
      }
    }
}

fast() {
  escapes && config && cargo fmt --all --check
}

# Shared crates name no provider, no platform library and no app.
neutral() {
  (git grep --untracked -nIiE 'gemini|google|openai|anthropic|claude|chatgpt|gpt-[0-9]|mistral|ollama' -- packages/contract/src packages/agent/src packages/runtime/src packages/eyes/src packages/tools/src; [ $? -eq 1 ]) &&
    (git grep --untracked -nIE '^(objc2|core-foundation|core-graphics|cocoa|block2|windows|windows-sys|x11|wayland|gtk)' -- packages/contract/Cargo.toml packages/agent/Cargo.toml packages/runtime/Cargo.toml packages/eyes/Cargo.toml packages/tools/Cargo.toml; [ $? -eq 1 ]) &&
    (git grep --untracked -nIE "[\"'\`](com|org|net|io|dev|me|co|app|ai|in|de|fr|uk|ch|jp|so|sh|tv|cc|gg|xyz)\.[A-Za-z0-9_-]+\.[A-Za-z0-9._-]*[A-Za-z0-9]" -- packages apps ':!apps/desktop-gpui/rules.json' | grep -vE '\.example\.|dev\.dove\.|com\.apple\.(application-bundle|authentication-services-credential-provider-ui)'; [ $? -eq 1 ]) &&
    (git grep --untracked -nIE '"([^"]*[^A-Za-z"])?(Safari|Xcode|TextEdit|Slack|Chrome|Firefox|Spotify|Figma|Notion|Finder|Discord|WhatsApp|Telegram|Outlook|Keynote)([^A-Za-z][^"]*)?"|"(Notes|Mail|Calendar)"' -- packages apps ':!apps/desktop-gpui/rules.json'; [ $? -eq 1 ])
}

full() {
  set --
  for crate in $MAC_CRATES; do set -- "$@" --exclude "$crate"; done
  fast && neutral &&
    cargo clippy --workspace "$@" --all-targets --locked -- -D warnings &&
    cargo test --workspace "$@" --locked &&
    cargo deny --config tools/deny.toml check &&
    cargo machete
}

desktop() {
  set --
  for crate in $MAC_CRATES; do set -- "$@" -p "$crate"; done
  cargo clippy "$@" --all-targets --locked -- -D warnings &&
    cargo test "$@" --locked
}

case "${1:-}" in
  fast | neutral | full | desktop) "$1" ;;
  *)
    echo "usage: tools/verify.sh fast|neutral|full|desktop" >&2
    exit 2
    ;;
esac
