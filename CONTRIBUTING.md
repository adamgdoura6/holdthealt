# Contributing

Bug reports and ideas are welcome as [issues](https://github.com/adamgdoura6/holdthealt/issues). For anything bigger than a
small fix, please open an issue before you write code, so we can agree on it first.

1. Fork the repository and make a branch.
2. The README explains how to build. Before you send your change, run:
   ```sh
   cargo fmt
   cargo clippy --workspace --all-targets --no-deps -- -D warnings
   cargo test --release --workspace
   ```
3. Open a pull request against `main` and say how you tested it. It can be merged once the Windows build passes and it has
   been reviewed.

Never include recordings, dictated text or anything else private in issues, tests or logs. `vendor/` holds unmodified code
from other projects, so please send changes to those projects instead.

Contributions are accepted under the project's licence, GPL-3.0-or-later.
