import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));

function walk(dir, exts, out = []) {
  for (const name of readdirSync(dir)) {
    const full = join(dir, name);
    const st = statSync(full);
    if (st.isDirectory()) {
      if (name === "node_modules" || name === "target" || name === "dist") continue;
      walk(full, exts, out);
    } else if (exts.some((ext) => name.endsWith(ext))) {
      out.push(full);
    }
  }
  return out;
}

test("J04 红线：源码中不存在未授权主动联网、遥测或局域网发现调用", () => {
  const rustFiles = walk(join(root, "crates"), [".rs"]);
  const tauriFiles = walk(join(root, "desktop/src-tauri/src"), [".rs"]);
  const forbiddenRust = [/\breqwest::/, /\bureq::/, /\bhyper::Client/, /\bTcpStream::connect\b/, /\bUdpSocket::bind\b/];
  for (const file of [...rustFiles, ...tauriFiles]) {
    const rel = relative(root, file).replace(/\\/g, "/");
    const text = readFileSync(file, "utf8");
    for (const pat of forbiddenRust) {
      if (rel === "crates/weave-preview/src/isolation/worker.rs" && pat.source === "\\bTcpStream::connect\\b") {
        // A15 沙盒隔离探测子进程显式验证回环连接被操作系统沙盒以 PermissionDenied 阻断
        assert.match(text, /denied\(TcpStream::connect\(\("127\.0\.0\.1", port\)\)\)/);
        continue;
      }
      assert.equal(pat.test(text), false, `${rel} matched forbidden network pattern ${pat}`);
    }
  }

  const tsFiles = walk(join(root, "desktop/src"), [".ts", ".tsx"]).filter((f) => !f.endsWith(".test.ts") && !f.endsWith(".test.tsx"));
  const forbiddenTs = [/\bfetch\s*\(/, /\bnew\s+XMLHttpRequest\b/, /\bnew\s+WebSocket\b/, /\bnavigator\.sendBeacon\b/];
  for (const file of tsFiles) {
    const text = readFileSync(file, "utf8");
    for (const pat of forbiddenTs) {
      assert.equal(pat.test(text), false, `${relative(root, file)} matched forbidden browser network pattern ${pat}`);
    }
  }
});

test("J04 红线：C06 方案 B 强制在 macOS 要求 APFS 风险确认并在正向改名前捕获受保护 C04 快照", () => {
  const renameSource = readFileSync(join(root, "crates/weave-app/src/first_save/rename.rs"), "utf8");
  assert.match(renameSource, /pub const REQUIRES_APFS_RISK_ACK:\s*bool\s*=\s*cfg!\(target_os = "macos"\);/);
  const docsSource = readFileSync(join(root, "desktop/src-tauri/src/session/documents.rs"), "utf8");
  assert.match(docsSource, /REQUIRES_APFS_RISK_ACK && !acknowledge_risk/);
  assert.match(docsSource, /self\.snapshots_capture_with_owner_revision\(/);
  assert.match(docsSource, /!captured\.snapshot\.protected/);
});

test("J04 红线：全套跨端契约中所有高风险自动化与联网开关默认关闭", () => {
  const delivery = JSON.parse(readFileSync(join(root, "tests/delivery-crypto-v1.json"), "utf8"));
  assert.equal(delivery.encryptionAndLock.defaultEncryptionEnabled, false);
  assert.equal(delivery.encryptionAndLock.defaultAppLockEnabled, false);
  assert.equal(delivery.encryptionAndLock.onlineRecoverySupported, false);
  assert.equal(delivery.encryptionAndLock.modifiesOriginals, false);
  assert.equal(delivery.backup.defaultAutoBackupEnabled, false);
  assert.equal(delivery.backup.forbidInsideProjectDir, true);
  assert.equal(delivery.deliveryAndReports.autoSendSupported, false);
  assert.equal(delivery.portable.copyCredentialsAllowed, false);
  assert.equal(delivery.exclusiveFormats.hijackGenericAssociations, false);

  const platform = JSON.parse(readFileSync(join(root, "tests/platform-release-v1.json"), "utf8"));
  assert.equal(platform.globalShortcuts.defaultEnabled, false);
  assert.equal(platform.globalShortcuts.logUnrelatedKeys, false);
  assert.equal(platform.contextMenu.defaultEnabled, false);
  assert.equal(platform.diagnostics.autoUpload, false);
  assert.equal(platform.offlineUpgrade.networkCheck, false);
  assert.equal(platform.reservedCapabilities.localAi.defaultEnabled, false);
  assert.equal(platform.reservedCapabilities.localAi.onlineModelCallAllowed, false);
  assert.equal(platform.reservedCapabilities.localAi.silentModelDownloadAllowed, false);
  assert.equal(platform.reservedCapabilities.geography.onlineBasemapAllowed, false);
  assert.equal(platform.reservedCapabilities.geography.gpsHiddenByDefault, true);
  assert.equal(platform.reservedCapabilities.mobileCompanion.desktopPathInExchangeAllowed, false);
  assert.equal(platform.redLines.gitPermanentlyReadOnly, true);
  assert.equal(platform.redLines.c06PlanBSnapshotGuardRequired, true);
});

test("J02 & J05 红线：公开文档、Apache-2.0 许可、NOTICE 与独立 AI 训练声明齐全", () => {
  const license = readFileSync(join(root, "LICENSE"), "utf8");
  assert.match(license, /Apache License\s+Version 2\.0, January 2004/);
  assert.equal(existsSync(join(root, "NOTICE")), true, "Apache-2.0 发布应附带 NOTICE 声明");
  const aiPolicy = readFileSync(join(root, "AI-POLICY.md"), "utf8");
  assert.match(aiPolicy, /Anthropic/i);
  assert.match(aiPolicy, /Apache-2\.0/);
  for (const rel of ["docs/license-audit.md", "docs/formats.md", "docs/user-guide.md"]) {
    const content = readFileSync(join(root, rel), "utf8");
    assert.ok(content.length > 500, `${rel} should be substantive`);
    assert.equal(/\/Users\/|C:\\Users\\/.test(content), false, `${rel} must not contain personal local paths`);
  }
});

test("生产 UI 红线：面向用户的界面文案不得暴露内部开发任务或方案代号", () => {
  const uiFiles = [
    "desktop/src/workbench/SettingsView.tsx",
    "desktop/src/workbench/FilePreviewDrawer.tsx",
    "desktop/src/workbench/ProjectDetailView.tsx",
    "desktop/src/Start.tsx",
    "desktop/src/RenamePage.tsx",
    "desktop/src/DeliveryCopy.ts",
    "desktop/src/PlatformCopy.ts",
  ];
  const forbidden = /\b(C04|C06)\b|方案\s*B|[（(](?:H\d{2}|I\d{2}|J03)\b/;
  for (const rel of uiFiles) {
    const content = readFileSync(join(root, rel), "utf8");
    assert.equal(forbidden.test(content), false, `${rel} 不得向最终用户暴露内部开发代号`);
  }
});
