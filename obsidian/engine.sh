#!/bin/sh
# Builds the engine as WebAssembly. Homebrew's Rust has no WebAssembly target,
# so this one comes from rustup, which can stand beside it.
set -e
export RUSTUP_AUTO_INSTALL=0
cd "$(dirname "$0")/.."
rustup=$(command -v rustup || echo /opt/homebrew/opt/rustup/bin/rustup)
toolchain=${NUMLEX_TOOLCHAIN:-1.95.0}
bin=$(dirname "$("$rustup" which --toolchain "$toolchain" cargo)")
PATH="$bin:$PATH" cargo build -p numlex-wasm --lib --profile plugin --target wasm32-wasip1
mkdir -p obsidian/dist
cp target/wasm32-wasip1/plugin/numlex_wasm.wasm obsidian/dist/engine.wasm
ls -l obsidian/dist/engine.wasm
