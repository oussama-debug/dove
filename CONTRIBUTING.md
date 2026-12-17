# Contributing

Thanks for helping with dove.

## Before you start

For anything bigger than a small fix, open an issue first, so we can agree on the approach before you write the code.

## Set up

```sh
git config core.hooksPath .githooks
```

The pre-commit hook checks formatting and refuses disabled lints.

## Make a change

- One change per pull request, linked to its issue with `Closes #123`.
- Add a unit test for what you change. A fix comes with a test that fails without it.
- Run `tools/verify.sh full`. On a Mac, also run `tools/verify.sh desktop` when you touch `apps/desktop-gpui`, `packages/mac` or `packages/native`.
- Lints are never turned off in code. Fix the code instead.
- Shared packages name no provider and no app. `tools/verify.sh full` checks this.
- Write commit messages as plain sentences about what changes for the person using dove.

## Security

Please report security issues privately, as described in [SECURITY.md](SECURITY.md).
