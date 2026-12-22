import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, readlinkSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
const script = join(root, "scripts", "installer-macos.mjs");

function run(command, args, options) {
  const result = spawnSync(command, args, { encoding: "utf8", ...options });
  if (result.error) throw result.error;
  return result;
}

function fixture(t) {
  const work = join(root, ".local", "installer-tests");
  mkdirSync(work, { recursive: true });
  const directory = mkdtempSync(join(work, "test-"));
  t.after(() => rmSync(directory, { recursive: true }));
  const app = join(directory, "FolderWeave.app");
  const contents = join(app, "Contents");
  mkdirSync(join(contents, "MacOS"), { recursive: true });
  mkdirSync(join(contents, "Resources"));
  const info = { CFBundleExecutable: "folderweave", CFBundleIconFile: "icon.icns",
    CFBundleIdentifier: "org.folderweave.desktop", CFBundleShortVersionString: "0.1.0-alpha.1",
    LSMinimumSystemVersion: "13.3" };
  const fields = Object.entries(info).map(([key, value]) => `<key>${key}</key><string>${value}</string>`).join("");
  writeFileSync(join(contents, "Info.plist"), `<?xml version="1.0"?><plist version="1.0"><dict>${fields}</dict></plist>`);
  writeFileSync(join(contents, "Resources", "icon.icns"), "合成资源\n");
  const built = run("/usr/bin/xcrun", ["clang", "-x", "c", "-arch", "arm64", "-mmacosx-version-min=13.3",
    "-o", join(contents, "MacOS", "folderweave"), "-"], { input: "int main(void) { return 0; }" });
  assert.equal(built.status, 0, built.stderr);
  return { app, directory };
}

test("拒绝把 arm64 应用封装成 Intel 安装包", { skip: process.platform !== "darwin" }, (t) => {
  const { app, directory } = fixture(t);
  const result = run(process.execPath, [script, "pack", "x64", app, directory]);
  assert.equal(result.status, 1);
  assert.match(result.stderr, /架构.*x86_64.*arm64/);
});

test("Windows 安装配置使用本地工具缓存、随系统匹配中文且不下载 WebView2", () => {
  const config = JSON.parse(readFileSync(join(root, "desktop", "src-tauri", "tauri.windows.conf.json"), "utf8"));
  assert.equal(config.bundle.useLocalToolsDir, true);
  assert.equal(config.bundle.windows.nsis.installMode, "currentUser");
  assert.deepEqual(config.bundle.windows.nsis.languages, ["SimpChinese", "English"]);
  assert.equal(config.bundle.windows.nsis.displayLanguageSelector, false);
  assert.deepEqual(config.bundle.windows.webviewInstallMode, { type: "skip" });
});

test("封装生成可校验的拖拽安装映像并拒绝覆盖同名安装包", { skip: process.platform !== "darwin" }, (t) => {
  const { app, directory } = fixture(t);
  const output = join(directory, "输出 安装包");
  const image = join(output, "FolderWeave-0.1.0-alpha.1-macos-arm64.dmg");
  const args = [script, "pack", "arm64", app, output];
  const env = { ...process.env, FOLDERWEAVE_DMG_SKIP_FINDER_LAYOUT: "1" };
  const first = run(process.execPath, args, { env });
  assert.equal(first.status, 0, first.stderr);
  const verified = run("/usr/bin/hdiutil", ["verify", image]);
  assert.equal(verified.status, 0, verified.stderr);

  // 挂载只读映像，确认包含标准 macOS 拖拽安装所需的 Applications 替身与引导背景
  const mount = join(directory, "mount");
  mkdirSync(mount);
  const attached = run("/usr/bin/hdiutil", ["attach", "-readonly", "-nobrowse", "-mountpoint", mount, image]);
  assert.equal(attached.status, 0, attached.stderr);
  try {
    assert.equal(existsSync(join(mount, "FolderWeave.app")), true);
    const appsLink = join(mount, "Applications");
    assert.equal(lstatSync(appsLink).isSymbolicLink(), true);
    assert.equal(readlinkSync(appsLink), "/Applications");
    assert.equal(existsSync(join(mount, ".background", "background.png")), true);
  } finally {
    run("/usr/bin/hdiutil", ["detach", mount]);
  }

  const before = readFileSync(image);
  const conflict = run(process.execPath, args, { env });
  assert.equal(conflict.status, 1);
  assert.match(conflict.stderr, /安装包已存在/);
  assert.deepEqual(readFileSync(image), before);
});

test("日常打包仅选择 Apple Silicon，额外架构需要明确指定", async () => {
  const { macBuildPlan } = await import("../scripts/installer-macos.mjs");
  assert.deepEqual(macBuildPlan([]).arches, ["arm64"]);
  assert.deepEqual(macBuildPlan(["预览 包"]).arches, ["arm64"]);
  assert.deepEqual(macBuildPlan(["--arch=x64", "其他目录"]).arches, ["x64"]);
  assert.deepEqual(macBuildPlan(["--arch=all"]).arches, ["arm64", "x64"]);
  assert.throws(() => macBuildPlan(["--arch=unknown"]));
  assert.throws(() => macBuildPlan(["目录", "--arch=x64"]));
});
