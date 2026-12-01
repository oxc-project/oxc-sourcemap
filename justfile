#!/usr/bin/env -S just --justfile

set windows-shell := ["powershell.exe", "-NoLogo", "-Command"]
set shell := ["bash", "-cu"]

_default:
  @just --list -u

alias r := ready

init:
  cargo binstall watchexec-cli cargo-shear@1.13.1 dprint -y
  # Clone tc39 source map tests for spec compliance testing, at the commit CI uses
  git clone https://github.com/tc39/source-map-tests.git tests/source-map-tests || true
  git -C tests/source-map-tests checkout --quiet bc255a703449b2bc10989772d940df5bf37acf4f

ready:
  git diff --exit-code --quiet
  cargo check --all-targets --all-features
  cargo test
  cargo clippy --all-targets --all-features
  just fmt

fmt:
  -cargo shear --fix --check-test-targets # remove all unused dependencies
  cargo fmt --all
  dprint fmt
