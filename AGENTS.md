# AI Agents

This document tracks AI agents and their contributions to the oxc-sourcemap project.

## Purpose

This file serves to:

- Document AI agent contributions to the project
- Provide transparency about automated contributions
- Track the evolution of AI-assisted development in this codebase

## Build Instructions

To build and develop this project, you'll need:

### Prerequisites

- [Rust toolchain](https://rustup.rs/) (version specified in `rust-toolchain.toml`)
- [Just command runner](https://github.com/casey/just) for task automation

### Initial Setup

`just init` has already been run, all tools (`cargo-shear`, `dprint`) are already installed, do not run `just init`.

Rust and `cargo` components `clippy`, `rust-docs` and `rustfmt` has already been installed, do not install them.

### Development Workflow

```bash
# Run all checks (recommended before committing)
just ready

# Format code
just fmt

# Individual commands
cargo check --all-targets --all-features  # Check compilation
cargo test                                # Run tests
cargo clippy --all-targets --all-features # Run linter
```

The `just ready` command runs a comprehensive check including git status verification, compilation checks, tests, linting, and formatting.

## Testing

All tests are integration tests in `tests/`. Do not add `#[cfg(test)]` modules or `#[test]` functions under `src/`.

- Tests for a module go in the file named after it: `src/decode.rs` is tested by `tests/decode.rs`. Add to the matching file, or create it.
- Tests use only the public API of `oxc_sourcemap`, as a downstream crate would. Do not widen visibility (`pub`, `pub(crate)`, test-only accessors) to make something testable.
- To cover internal behavior, go through the public entry point that reaches it. For example, check the VLQ encoder through `SourceMap::to_json().mappings`, and read or set fields that have no accessor through `SourceMap::into_parts` and `SourceMap::from_parts`.
- Tests for the `napi` feature start with `#![cfg(feature = "napi")]`. `cargo test` skips them, so run them with `cargo test --features napi`.
- Doc examples in `src/` are documentation, not unit tests, and stay where they are.

## Guidelines for AI Agent Contributions

When AI agents contribute to this project:

1. **Transparency**: All AI-generated contributions should be clearly documented
2. **Review**: AI contributions must undergo the same review process as human contributions
3. **Quality**: AI contributions must meet the same quality standards as human contributions
4. **Attribution**: Significant AI contributions should be properly attributed

## Contact

For questions about AI agent contributions or this documentation, please open an issue in the repository.
