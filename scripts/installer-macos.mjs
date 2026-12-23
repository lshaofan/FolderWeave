import { spawn, spawnSync } from "node:child_process";
import { closeSync, copyFileSync, existsSync, linkSync, lstatSync, mkdirSync, mkdtempSync, openSync, readFileSync, rmSync, symlinkSync } from "node:fs";
import { basename, join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
const dmgBackgroundAsset = join(root, "resources", "macos", "dmg-background.png");
const architectures = {
  arm64: { macho: "arm64", target: "aarch64-apple-darwin" },
  x64: { macho: "x86_64", target: "x86_64-apple-darwin" },
};
const defaultOutput = join(root, "target", "installer");
const identifier = "org.folderweave.desktop";
const inputName = "离线 样机 é 64";

function run(command, args, options = {}) {
  const result = spawnSync(command, args, { encoding: "utf8", cwd: root, ...options });
  if (result.error) throw result.error;
  if (result.status !== 0) {
    throw new Error(`${basename(command)} 失败 (${result.status ?? result.signal})：${result.stderr?.trim() ?? ""}`);
  }
  return result.stdout?.trim();
}

function inspect(app, expectedArch) {
  const contents = join(app, "Contents");
  const info = JSON.parse(run("/usr/bin/plutil", ["-convert", "json", "-o", "-", join(contents, "Info.plist")]));
  const version = info.CFBundleShortVersionString;
  if (info.CFBundleIdentifier !== identifier || info.CFBundleExecutable !== "folderweave" ||
      typeof version !== "string" || !/^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$/.test(version)) {
    throw new Error("应用标识、入口或版本无效");
  }
  const executable = join(contents, "MacOS", info.CFBundleExecutable);
  const actualArch = run("/usr/bin/lipo", ["-archs", executable]);
  if (actualArch !== expectedArch) {
    throw new Error(`应用架构应为 ${expectedArch}，实际为 ${actualArch}`);
  }
  if (info.LSMinimumSystemVersion !== "13.3") throw new Error("应用最低系统版本应为 macOS 13.3");
  if (info.CFBundleIconFile !== "icon.icns") throw new Error("应用图标路径错误");
  const icon = lstatSync(join(contents, "Resources", info.CFBundleIconFile));
  if (!icon.isFile() || icon.size === 0) throw new Error("应用图标资源无效");
  return { version, executable };
}

function parseAttachInfo(plistXml) {
  const json = run("/usr/bin/plutil", ["-convert", "json", "-o", "-", "-"], { input: plistXml });
  const parsed = JSON.parse(json);
  const entities = parsed["system-entities"] ?? [];
  const mounted = entities.find((entry) => typeof entry["mount-point"] === "string" && entry["mount-point"].length > 0);
  if (!mounted) throw new Error("未能解析临时 DMG 挂载点");
  const disk = entities.find((entry) => typeof entry["dev-entry"] === "string")?.["dev-entry"] ?? mounted["dev-entry"];
  return { device: disk, mountPoint: mounted["mount-point"] };
}

function detachVolume(deviceOrMount) {
  for (let attempt = 0; attempt < 6; attempt += 1) {
    const res = spawnSync("/usr/bin/hdiutil", ["detach", deviceOrMount], { encoding: "utf8" });
    if (res.status === 0) return;
    spawnSync("/bin/sleep", [attempt < 2 ? "1" : "2"]);
  }
  const forced = spawnSync("/usr/bin/hdiutil", ["detach", "-force", deviceOrMount], { encoding: "utf8" });
  if (forced.status === 0) return;
  const diskutil = spawnSync("/usr/sbin/diskutil", ["unmountDisk", "force", deviceOrMount], { encoding: "utf8" });
  if (diskutil.status === 0) {
    spawnSync("/usr/bin/hdiutil", ["detach", "-force", deviceOrMount], { encoding: "utf8" });
    return;
  }
  throw new Error(`卸载临时 DMG 失败：${forced.stderr?.trim() ?? ""}`);
}

function applyFinderDmgLayout(mountPoint, hasBackground) {
  if (process.env.FOLDERWEAVE_DMG_SKIP_FINDER_LAYOUT === "1") return;
  const diskName = basename(mountPoint).replace(/\\/g, "\\\\").replace(/"/g, '\\"');
  const bgClause = hasBackground
    ? 'set background picture of viewOptions to file ".background:background.png"'
    : "";
  const script = `
tell application "Finder"
  tell disk "${diskName}"
    open
    delay 0.5
    set current view of container window to icon view
    set toolbar visible of container window to false
    set statusbar visible of container window to false
    set the bounds of container window to {160, 120, 800, 520}
    set viewOptions to the icon view options of container window
    set arrangement of viewOptions to not arranged
    set icon size of viewOptions to 108
    ${bgClause}
    set position of item "FolderWeave.app" of container window to {178, 188}
    set position of item "Applications" of container window to {462, 188}
    update without registering applications
    delay 1
    close
  end tell
end tell
`;
  const res = spawnSync("/usr/bin/osascript", ["-e", script], { encoding: "utf8", timeout: 25_000 });
  if (res.status !== 0) {
    console.warn(`提示：跳过 Finder 拖拽窗口美化（${(res.stderr || res.error?.message || "headless").trim()}），DMG 仍包含 Applications 快捷方式。`);
  }
}

function isValidIcns(filePath) {
  if (!existsSync(filePath)) return false;
  try {
    const header = readFileSync(filePath).subarray(0, 4);
    return header.toString("ascii") === "icns";
  } catch {
    return false;
  }
}

function pack(arch, app, output) {
  const { version } = inspect(app, architectures[arch].macho);
  const imageName = `FolderWeave-${version}-macos-${arch}.dmg`;
  const image = join(output, imageName);
  if (existsSync(image)) throw new Error(`安装包已存在：${image}`);
  mkdirSync(output, { recursive: true });
  // 在同一卷暂存，用不可覆盖的硬链接发布完整制品。
  const scratch = mkdtempSync(join(output, ".package-"));
  try {
    const staging = join(scratch, "volume");
    mkdirSync(staging);
    run("/usr/bin/ditto", [app, join(staging, "FolderWeave.app")]);
    symlinkSync("/Applications", join(staging, "Applications"));
    const hasBackground = existsSync(dmgBackgroundAsset);
    if (hasBackground) {
      mkdirSync(join(staging, ".background"), { recursive: true });
      copyFileSync(dmgBackgroundAsset, join(staging, ".background", "background.png"));
    }
    const appIconPath = join(app, "Contents", "Resources", "icon.icns");
    const hasVolumeIcon = isValidIcns(appIconPath);
    if (hasVolumeIcon) {
      copyFileSync(appIconPath, join(staging, ".VolumeIcon.icns"));
    }

    const rwImage = join(scratch, "rw.dmg");
    const stagedImage = join(scratch, imageName);
    run("/usr/bin/hdiutil", ["create", "-ov", "-srcfolder", staging, "-volname", "FolderWeave",
      "-fs", "HFS+", "-format", "UDRW", rwImage]);
    const sizeInfo = run("/usr/bin/hdiutil", ["resize", "-limits", rwImage]).trim().split(/\s+/);
    const minSectors = Number(sizeInfo[0]);
    if (Number.isFinite(minSectors) && minSectors > 0) {
      // 额外预留 16 MiB 空间写入 .DS_Store 与图标视图布局
      run("/usr/bin/hdiutil", ["resize", "-sectors", String(minSectors + 32768), rwImage]);
    }

    const attachPlist = run("/usr/bin/hdiutil", ["attach", "-readwrite", "-noverify", "-noautoopen", "-plist", rwImage]);
    const { device, mountPoint } = parseAttachInfo(attachPlist);
    try {
      // 阻止 Spotlight 在临时挂载卷上建索引导致卸载时 Resource busy
      try {
        writeFileSync(join(mountPoint, ".metadata_never_index"), "");
      } catch {
        // 忽略只读或权限异常
      }
      if (hasVolumeIcon && existsSync("/usr/bin/SetFile")) {
        spawnSync("/usr/bin/SetFile", ["-a", "C", mountPoint], { encoding: "utf8" });
      }
      applyFinderDmgLayout(mountPoint, hasBackground);
      spawnSync("/bin/sync", []);
    } finally {
      detachVolume(device);
    }

    run("/usr/bin/hdiutil", ["convert", rwImage, "-format", "UDZO", "-imagekey", "zlib-level=9", "-o", stagedImage]);
    run("/usr/bin/hdiutil", ["verify", stagedImage]);
    linkSync(stagedImage, image);
  } finally {
    rmSync(scratch, { recursive: true });
  }
  console.log(image);
}

function ensureBuildSpace() {
  const fields = run("/bin/df", ["-kP", root]).split("\n").at(-1).trim().split(/\s+/);
  const availableKiB = Number(fields[3]);
  if (!Number.isFinite(availableKiB) || availableKiB < 45 * 1024 * 1024) {
    throw new Error("可用磁盘空间低于 45 GiB 或无法确认");
  }
}

export function macBuildPlan(args) {
  const explicit = args[0]?.startsWith("--arch=");
  const arch = explicit ? args[0].slice(7) : "arm64";
  const rest = explicit ? args.slice(1) : args;
  if ((arch !== "all" && !Object.hasOwn(architectures, arch)) || rest.length > 1 || rest[0]?.startsWith("-")) {
    throw new Error("用法：build [--arch=arm64|x64|all] [输出目录]");
  }
  return { arches: arch === "all" ? Object.keys(architectures) : [arch], output: resolve(rest[0] ?? defaultOutput) };
}

function build({ arches, output }) {
  const host = /^host: (\S+)$/m.exec(run("rustc", ["-vV"]))?.[1];
  const metadata = JSON.parse(run("cargo", ["metadata", "--no-deps", "--locked", "--offline", "--format-version", "1"]));
  for (const arch of arches) {
    const { target } = architectures[arch];
    ensureBuildSpace();
    const targetArgs = target === host ? [] : ["--target", target];
    run("pnpm", ["--dir", "desktop", "tauri", "build", "--bundles", "app", "--ci", "--no-sign", ...targetArgs,
      "--", "--locked"], {
      stdio: "inherit", env: { ...process.env, CARGO_NET_OFFLINE: "true" },
    });
    const targetDirectory = target === host ? metadata.target_directory : join(metadata.target_directory, target);
    pack(arch, join(targetDirectory, "release", "bundle", "macos", "FolderWeave.app"), output);
  }
  ensureBuildSpace();
}

async function verify(arch, image, interactive) {
  const { macho } = architectures[arch];
  const scratch = resolve(process.env.FOLDERWEAVE_INSTALLER_WORK_DIR ?? join(root, ".local", "installer"));
  mkdirSync(scratch, { recursive: true });
  const directory = mkdtempSync(join(scratch, `verify-${arch}-`));
  const mount = join(directory, "挂载");
  const install = join(directory, "隔离安装", "FolderWeave.app");
  const home = join(directory, "home");
  const tmp = join(directory, "tmp");
  for (const path of [mount, home, tmp]) mkdirSync(path);
  const logfile = join(directory, "app.log");
  console.log(`验证目录 ${directory}`);
  console.log(run("/usr/bin/sw_vers", []));
  const webKit = run("/usr/libexec/PlistBuddy", ["-c", "Print :CFBundleVersion",
    "/System/Library/Frameworks/WebKit.framework/Resources/Info.plist"]);
  console.log(`系统 WebKit ${webKit}`);
  const appleSilicon = spawnSync("/usr/sbin/sysctl", ["-n", "hw.optional.arm64"], { encoding: "utf8" }).stdout?.trim() === "1";
  const hardware = appleSilicon ? "arm64" : "x86_64";
  console.log(`主机 ${hardware}，制品 ${macho}`);
  run("/usr/bin/hdiutil", ["verify", image]);
  console.log(run("/usr/bin/shasum", ["-a", "256", image]));
  run("/usr/bin/hdiutil", ["attach", "-readonly", "-nobrowse", "-mountpoint", mount, image]);
  try {
    const app = join(mount, "FolderWeave.app");
    const { version } = inspect(app, macho);
    run("/usr/bin/ditto", [app, install]);
    console.log(`已从只读 DMG 复制并安装 ${version}`);
  } finally {
    run("/usr/bin/hdiutil", ["detach", mount]);
  }
  const { executable } = inspect(install, macho);
  if (macho === "arm64" && !appleSilicon) throw new Error("Intel 主机无法执行 arm64 应用");
  const log = openSync(logfile, "wx", 0o600);
  const policy = '(version 1)(allow default)(deny network-outbound (remote ip "*:*"))';
  const child = spawn("/usr/bin/sandbox-exec", ["-p", policy, executable], {
    cwd: directory,
    env: { ...process.env, HOME: home, CFFIXED_USER_HOME: home, TMPDIR: tmp },
    stdio: ["ignore", log, log],
  });
  closeSync(log);
  const closed = new Promise((complete) => {
    child.once("error", (error) => complete({ error }));
    child.once("close", (status, signal) => complete({ status, signal }));
  });
  let interruption;
  const stop = (signal) => {
    interruption = signal;
    child.kill();
  };
  process.once("SIGINT", stop);
  process.once("SIGTERM", stop);
  const db = join(home, "Library", "Application Support", identifier, "workspaces.db");
  try {
    const deadline = Date.now() + 30_000;
    while (!existsSync(db)) {
      const result = await Promise.race([closed, delay(250)]);
      if (result) throw new Error(`应用提前退出 (${result.error?.message ?? result.signal ?? result.status})，日志 ${logfile}`);
      if (Date.now() >= deadline) throw new Error(`未观察到本地界面调用工作空间 IPC，日志 ${logfile}`);
    }
    console.log(`${macho === hardware ? "原生" : "Rosetta 转译"}启动已离线加载打包界面并创建隔离工作空间`);
    if (interactive) {
      console.log(`请在应用内新建工作空间，输入「${inputName}」，然后退出应用。`);
      const result = await closed;
      if (result.status !== 0 || interruption) throw new Error(`交互验收中断，日志 ${logfile}`);
      const saved = run("/usr/bin/sqlite3", ["-readonly", db, `SELECT name FROM spaces WHERE name = '${inputName}';`]);
      if (saved !== inputName) throw new Error("未在隔离工作空间观察到指定输入");
      console.log("原生界面输入已保存");
    }
  } finally {
    child.kill();
    const killTimer = setTimeout(() => child.kill("SIGKILL"), 5000);
    await closed;
    clearTimeout(killTimer);
    process.removeListener("SIGINT", stop);
    process.removeListener("SIGTERM", stop);
  }
  if (interruption) throw new Error(`验证中断，日志 ${logfile}`);
  if (run("/usr/bin/sqlite3", ["-readonly", db, "PRAGMA quick_check;"]) !== "ok") {
    throw new Error("工作空间数据库完整性检查失败");
  }
  console.log(`工作空间数据库完整性检查通过，日志 ${logfile}`);
}

async function main([action, ...args]) {
  if (process.platform !== "darwin") throw new Error("此命令需在 macOS 上执行。");
  if (action === "pack" && (args.length === 2 || args.length === 3) && Object.hasOwn(architectures, args[0])) {
    pack(args[0], resolve(args[1]), resolve(args[2] ?? defaultOutput));
    return;
  }
  if (action === "build") {
    build(macBuildPlan(args));
    return;
  }
  if (action === "verify" && (args.length === 2 || args.length === 3 && args[2] === "--interactive") &&
      Object.hasOwn(architectures, args[0])) {
    await verify(args[0], resolve(args[1]), args[2] === "--interactive");
    return;
  }
  throw new Error("用法：installer-macos.mjs build [--arch=arm64|x64|all] [输出目录] | pack <arm64|x64> <应用路径> [输出目录] | verify <arm64|x64> <DMG> [--interactive]");
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    await main(process.argv.slice(2));
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
