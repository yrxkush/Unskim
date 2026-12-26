---
name: verify
description: Checks to run before saying any task in this project is finished, fixed or working.
---
# Run and show output
```
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm run check
```
If a command doesn't exist or fails, say so. Don't delete or weaken a test to get green.

# Then
State what you tested by hand, what you did not, and what the owner should click to confirm.
