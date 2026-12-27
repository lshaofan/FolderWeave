#!/usr/bin/env bash
set -euo pipefail
archive="$1"
version="$2"
scratch="$(mktemp -d)"
trap 'python3 -c "import shutil,sys;shutil.rmtree(sys.argv[1])" "$scratch"' EXIT

# 使用 Cargo 已下载并锁定的客户端验签库，单独验证已签名的版本字段。
crate=( "${CARGO_HOME:-$HOME/.cargo}"/registry/cache/*/minisign-verify-0.3.2.crate )
test "${#crate[@]}" -eq 1
digest="$(awk '/^name = "minisign-verify"$/ {getline; getline; getline; print $3}' Cargo.lock | tr -d '"')"
test "$(shasum -a 256 "${crate[0]}" | cut -d' ' -f1)" = "$digest"
tar -xzf "${crate[0]}" -C "$scratch"
rustc --edition 2018 --crate-type=lib --crate-name minisign_verify "$scratch/minisign-verify-0.3.2/src/lib.rs" -o "$scratch/libminisign_verify.rlib"
rustc --edition 2021 scripts/verify-updater.rs --extern minisign_verify="$scratch/libminisign_verify.rlib" -o "$scratch/check"
node -e 'process.stdout.write(Buffer.from(require("./desktop/src-tauri/tauri.conf.json").plugins.updater.pubkey,"base64"))' > "$scratch/pub"
# 保持与已分发客户端的更新公钥一致。换钥需要独立迁移方案。
test "$(shasum -a 256 "$scratch/pub" | cut -d' ' -f1)" = ed004008fb9987537d6215a1bf94459fd41eefdfb73292571b8a7cd0ffbde097
node -e 'process.stdout.write(Buffer.from(require("fs").readFileSync(process.argv[1],"utf8"),"base64"))' "$archive.sig" > "$scratch/sig"
"$scratch/check" "$scratch/pub" "$scratch/sig" "$archive" "$version"
tar -xzf "$archive" -C "$scratch"
app="$scratch/FolderWeave.app"
codesign --verify --deep --strict "$app"
xcrun stapler validate "$app"
test "$(lipo -archs "$app/Contents/MacOS/folderweave")" = arm64
test "$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")" = "$version"
if [ -n "${APP:-}" ]; then diff -rq "$APP" "$app"; fi
