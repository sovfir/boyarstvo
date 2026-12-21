#!/usr/bin/env bash
# Сборка веб-версии: wasm + wasm-bindgen (+ wasm-opt) -> dist/
# Требования: Rust с целью wasm32-unknown-unknown, .tools/wasm-bindgen-* и
# .tools/binaryen. Оба инструмента кладутся в .tools самим проектом.
set -euo pipefail
cd "$(dirname "$0")"

# Rustup-тулчейн (в нём есть цель wasm32-unknown-unknown); Homebrew-ранстак
# её может не знать.
if [[ -x "$HOME/.cargo/bin/cargo" ]]; then
  export PATH="$HOME/.cargo/bin:$PATH"
fi

NAME="boyarstvo"
WASM_BINDGEN_DIR="$(ls -d .tools/wasm-bindgen-*/ 2>/dev/null | head -1 || true)"
if [[ -n "$WASM_BINDGEN_DIR" ]]; then
  export PATH="$PWD/${WASM_BINDGEN_DIR}:$PWD/${WASM_BINDGEN_DIR}bin:$PWD/.tools/binaryen/bin:$PATH"
fi
if ! command -v wasm-bindgen >/dev/null 2>&1; then
  echo "wasm-bindgen не найден. Положите wasm-bindgen-cli в .tools/wasm-bindgen-<version>-<target>/bin" >&2
  exit 1
fi

PROFILE="${PROFILE:-release}"
if [[ "$PROFILE" == "release" ]]; then
  cargo build --release --target wasm32-unknown-unknown --bin "$NAME"
  WASM="target/wasm32-unknown-unknown/release/$NAME.wasm"
else
  cargo build --target wasm32-unknown-unknown --bin "$NAME"
  WASM="target/wasm32-unknown-unknown/debug/$NAME.wasm"
fi

rm -rf dist
mkdir -p dist
wasm-bindgen --target web --no-typescript --out-dir dist --out-name "$NAME" "$WASM"

if command -v wasm-opt >/dev/null 2>&1; then
  echo "wasm-opt -Oz ..."
  wasm-opt -Oz \
    --enable-bulk-memory --enable-sign-ext --enable-nontrapping-float-to-int \
    --enable-mutable-globals --enable-reference-types --enable-multivalue \
    "dist/${NAME}_bg.wasm" -o "dist/${NAME}_bg.wasm"
fi

# Ассеты и веб-оболочка
cp -R assets dist/assets
cp web/index.html web/style.css web/app.js dist/
# Для GitHub Pages: не запускать Jekyll-обработку
: > dist/.nojekyll

echo "Готово: dist/"
ls -lh dist
