import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, lstatSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, readlinkSync, rmSync, writeFileSync } from "node:fs";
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
  const info = { CFBundleName: "FolderWeave", CFBundleDisplayName: "FolderWeave", CFBundleDevelopmentRegion: "en",
    CFBundleExecutable: "folderweave", CFBundleIconFile: "icon.icns",
    CFBundleIdentifier: "org.folderweave.desktop", CFBundleShortVersionString: "0.1.0-alpha.1",
    LSMinimumSystemVersion: "13.3" };
  const fields = Object.entries(info).map(([key, value]) => `<key>${key}</key><string>${value}</string>`).join("");
  writeFileSync(join(contents, "Info.plist"), `<?xml version="1.0"?><plist version="1.0"><dict>${fields}</dict></plist>`);
  writeFileSync(join(contents, "Resources", "icon.icns"), "合成资源\n");
  for (const lang of ["en", "zh-Hans"]) {
    const folder = join(contents, "Resources", lang + ".lproj");
    mkdirSync(folder);
    writeFileSync(join(folder, "InfoPlist.strings"),
      '"CFBundleDisplayName" = "织档 FolderWeave";\n"CFBundleName" = "织档 FolderWeave";\n');
  }
  const built = run("/usr/bin/xcrun", ["clang", "-x", "c", "-arch", "arm64", "-mmacosx-version-min=13.3",
    "-o", join(contents, "MacOS", "folderweave"), "-"], { input: "int main(void) { return 0; }" });
  assert.equal(built.status, 0, built.stderr);
  return { app, directory };
}

test("macOS 保留原安装路径，中英文系统均提供双语应用名", () => {
  const src = join(root, "desktop", "src-tauri");
  const config = JSON.parse(readFileSync(join(src, "tauri.conf.json"), "utf8"));
  assert.equal(config.productName, "FolderWeave");
  assert.equal(config.identifier, "org.folderweave.desktop");
  const mac = JSON.parse(readFileSync(join(src, "tauri.macos.conf.json"), "utf8"));
  for (const lang of ["en", "zh-Hans"]) {
    const file = Object.entries(mac.bundle.resources).find(([, target]) => target === lang + ".lproj/InfoPlist.strings");
    assert.ok(file, lang);
    const strings = readFileSync(join(src, file[0]), "utf8");
    assert.match(strings, /"CFBundleDisplayName" = "织档 FolderWeave";/);
    assert.match(strings, /"CFBundleName" = "织档 FolderWeave";/);
  }
});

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

  const quietDir = join(directory, "静态核验");
  const quiet = run(process.execPath, [script, "verify", "arm64", image, "--static"], {
    env: { ...env, FOLDERWEAVE_INSTALLER_WORK_DIR: quietDir },
  });
  assert.equal(quiet.status, 0, quiet.stderr);
  assert.match(quiet.stdout, /Spotlight.*织档 FolderWeave/);
  assert.match(quiet.stdout, /静态核验通过，未启动应用/);
  assert.deepEqual(readdirSync(quietDir), []);
  const mixed = run(process.execPath, [script, "verify", "arm64", image, "--static", "--interactive"], { env });
  assert.notEqual(mixed.status, 0);
  assert.match(mixed.stderr, /用法/);

  // 挂载只读映像，确认包含标准 macOS 拖拽安装所需的 Applications 替身与引导背景
  const mount = join(directory, "mount");
  mkdirSync(mount);
  const attached = run("/usr/bin/hdiutil", ["attach", "-readonly", "-noautoopen", "-nobrowse", "-mountpoint", mount, image]);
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

test("仅英文应用名不能通过 Spotlight 双语核验", { skip: process.platform !== "darwin" }, async (t) => {
  const { verifySpotlightNames } = await import("../scripts/installer-macos.mjs");
  const { app, directory } = fixture(t);
  for (const lang of ["en", "zh-Hans"]) {
    writeFileSync(join(app, "Contents", "Resources", lang + ".lproj", "InfoPlist.strings"),
      '"CFBundleDisplayName" = "FolderWeave";\n"CFBundleName" = "FolderWeave";\n');
  }
  assert.throws(() => verifySpotlightNames(app, directory), /Spotlight 缺少双语应用名称/);
});

test("Beta 构建保留调用参数，并拒绝嵌入本机依赖路径的候选", async () => {
  const { betaBuildEnv, verifyBuildPaths } = await import("../scripts/installer-macos.mjs");
  assert.throws(() => verifyBuildPaths(Buffer.from("/Volumes/Sample/Development/Caches/Rust/")), /构建目录/);
  const local = { RUSTFLAGS: "-C debuginfo=0", CARGO_HOME: "/cache with spaces" };
  const args = betaBuildEnv("/tmp/build", local).CARGO_ENCODED_RUSTFLAGS.split("\x1f");
  assert.deepEqual(args.slice(0, 2), ["-C", "debuginfo=0"]);
  assert.ok(args.some(arg => arg.startsWith("--remap-path-prefix=/cache with spaces=")));
  assert.equal(local.CARGO_ENCODED_RUSTFLAGS, undefined);
  assert.throws(() => verifyBuildPaths(Buffer.from("path/.local/dev/cargo/registry")), /构建目录/);
  assert.throws(() => verifyBuildPaths(Buffer.from("/cache with spaces/registry"), local), /构建目录/);
  assert.throws(() => verifyBuildPaths(Buffer.from("/tmp/build/release"), local, "/tmp/build"), /构建目录/);
  verifyBuildPaths(Buffer.from("/build/source2/registry"));
});
