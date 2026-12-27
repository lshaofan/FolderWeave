#!/bin/bash
# 仅对本次创建的空白镜像执行真实满盘测试。请从仓库内调用。
set -euo pipefail
[[ "$(uname -s)" == Darwin ]] || { echo '需要 macOS' >&2; exit 1; }
cd "$(dirname "$0")/.."
mkdir -p .local
scratch="$(mktemp -d "$PWD/.local/l00.XXXXXXXX")"
contacts=""
volume="$scratch/volume"
image="$scratch/tiny.dmg"
echo "隔离测试目录 $scratch"

cleanup() {
  # 挂载失败或信号打断时也核对设备，不递归清空挂载目录。
  if [[ -d "$volume" ]]; then
    if [[ "$(stat -f %d "$volume")" != "$(stat -f %d "$(dirname "$volume")")" ]]; then
      /usr/bin/hdiutil detach "$volume" || { echo "卸载失败，保留 $scratch" >&2; exit 1; }
    fi
    rmdir "$volume"
  fi
  if [[ -n "$contacts" ]]; then rmdir "$contacts"; fi
  if [[ -f "$image" ]]; then unlink "$image"; fi
  if [[ -f "$scratch/result" ]]; then unlink "$scratch/result"; fi
  rmdir "$scratch"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
mkdir "$volume"
/usr/bin/hdiutil create -size 32m -type UDIF -fs HFS+ -volname WeaveSynthetic "$image"
/usr/bin/hdiutil attach -nobrowse -noautoopen -mountpoint "$volume" "$image"
WEAVE_TEST_TINY_VOLUME="$volume" cargo test --offline --locked -p folderweave --bin folderweave -- \
  session::workbench_hub::tests::guards::full_test_volume_keeps_original_and_allows_retry \
  --exact --ignored | tee "$scratch/result"
grep -q 'test result: ok. 1 passed; 0 failed' "$scratch/result"

# 导出不得触碰 Git 工作树。卸载同一专用镜像，改挂到系统临时目录。
/usr/bin/hdiutil detach "$volume"
rmdir "$volume"
contacts="$(mktemp -d "${TMPDIR:-/tmp}/fw-contacts.XXXXXXXX")"
volume="$contacts/volume"
echo "通讯录导出与跨卷移动隔离目录 $contacts"
mkdir "$volume"
/usr/bin/hdiutil attach -nobrowse -noautoopen -mountpoint "$volume" "$image"
for case_name in \
  session::workbench_hub::contacts::tests_exchange::contact_export_tiny_volume \
  session::workbench_hub::targets::transfer::tests::cross_volume_recovery_and_full_destination
do
  WEAVE_TEST_TINY_VOLUME="$volume" cargo test --offline --locked -p folderweave --bin folderweave -- \
    "$case_name" --exact --ignored | tee "$scratch/result"
  grep -q 'test result: ok. 1 passed; 0 failed' "$scratch/result"
done
