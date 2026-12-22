import { spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
const installerScript = join(root, "scripts", "installer-macos.mjs");
const validArches = new Set(["arm64", "x64"]);

function trimEnv(env, key) {
  return typeof env[key] === "string" ? env[key].trim() : "";
}

/**
 * 解析并校验 macOS 签名与苹果公证环境变量。
 * 规则：
 * 1. 未配置任何苹果签名变量时：requireSigning=true 则直接失败；否则明确回退到未签名打包模式。
 * 2. 一旦配置了任意苹果签名/公证变量，则必须配齐完整凭据，防止半套配置静默产出未签名包。
 */
export function resolveSigningConfig(env = process.env, { requireSigning = false } = {}) {
  const identity = trimEnv(env, "APPLE_SIGNING_IDENTITY");
  const certificate = trimEnv(env, "APPLE_CERTIFICATE");
  const certificatePassword = trimEnv(env, "APPLE_CERTIFICATE_PASSWORD");
  const apiKey = trimEnv(env, "APPLE_API_KEY");
  const apiKeyId = trimEnv(env, "APPLE_API_KEY_ID");
  const apiIssuer = trimEnv(env, "APPLE_API_ISSUER");
  const appleId = trimEnv(env, "APPLE_ID");
  const appPassword = trimEnv(env, "APPLE_APP_SPECIFIC_PASSWORD");
  const teamId = trimEnv(env, "APPLE_TEAM_ID");
  const skipNotarization = trimEnv(env, "APPLE_SKIP_NOTARIZATION") === "1";

  const anyConfigured = Boolean(
    identity || certificate || certificatePassword || apiKey || apiKeyId || apiIssuer || appleId || appPassword || teamId,
  );

  if (!anyConfigured) {
    if (requireSigning) {
      throw new Error(
        "已要求 macOS 正式签名与公证，但未检测到 Apple Secrets（需配置 APPLE_SIGNING_IDENTITY、APPLE_CERTIFICATE、APPLE_CERTIFICATE_PASSWORD 及公证凭据）。",
      );
    }
    return { mode: "unsigned" };
  }

  if (!identity) {
    throw new Error("检测到部分苹果签名配置，但缺少 APPLE_SIGNING_IDENTITY（例如 Developer ID Application: ...）。");
  }
  if (Boolean(certificate) !== Boolean(certificatePassword)) {
    throw new Error("APPLE_CERTIFICATE 与 APPLE_CERTIFICATE_PASSWORD 必须成对配置（或在本地使用登录钥匙串时两者均留空）。");
  }

  if (skipNotarization) {
    return {
      mode: "sign-only",
      identity,
      certificate,
      certificatePassword,
      notary: null,
    };
  }

  const anyApiKey = Boolean(apiKey || apiKeyId || apiIssuer);
  const fullApiKey = Boolean(apiKey && apiKeyId && apiIssuer);
  const anyAppleId = Boolean(appleId || appPassword || teamId);
  const fullAppleId = Boolean(appleId && appPassword && teamId);

  if (anyApiKey && !fullApiKey) {
    throw new Error("App Store Connect API 公证凭据不完整，需同时提供 APPLE_API_KEY、APPLE_API_KEY_ID、APPLE_API_ISSUER。");
  }
  if (!fullApiKey && anyAppleId && !fullAppleId) {
    throw new Error("Apple ID 公证凭据不完整，需同时提供 APPLE_ID、APPLE_APP_SPECIFIC_PASSWORD、APPLE_TEAM_ID。");
  }
  if (!fullApiKey && !fullAppleId) {
    throw new Error(
      "已配置签名证书但缺少苹果公证凭据：请配置 APPLE_API_KEY / APPLE_API_KEY_ID / APPLE_API_ISSUER（推荐），或 APPLE_ID / APPLE_APP_SPECIFIC_PASSWORD / APPLE_TEAM_ID。",
    );
  }

  return {
    mode: "sign-and-notarize",
    identity,
    certificate,
    certificatePassword,
    notary: fullApiKey
      ? { type: "api-key", apiKey, apiKeyId, apiIssuer }
      : { type: "apple-id", appleId, appPassword, teamId },
  };
}

function run(command, args, { label, allowFailure = false } = {}) {
  const result = spawnSync(command, args, { encoding: "utf8", cwd: root });
  if (result.error) throw result.error;
  if (result.status !== 0 && !allowFailure) {
    const detail = (result.stderr || result.stdout || "").trim();
    throw new Error(`${label ?? basename(command)} 失败 (${result.status ?? result.signal})：${detail}`);
  }
  return result;
}

function setupEphemeralKeychain(workDir, certificateBase64, certificatePassword) {
  const p12Path = join(workDir, "signing-cert.p12");
  const keychainPath = join(workDir, "folderweave-signing.keychain-db");
  const keychainPassword = randomBytes(24).toString("hex");
  writeFileSync(p12Path, Buffer.from(certificateBase64, "base64"), { mode: 0o600 });

  const existingList = run("/usr/bin/security", ["list-keychains", "-d", "user"], { label: "读取钥匙串列表" })
    .stdout.split("\n")
    .map((line) => line.trim().replace(/^"|"$/g, ""))
    .filter(Boolean);

  run("/usr/bin/security", ["create-keychain", "-p", keychainPassword, keychainPath], { label: "创建临时钥匙串" });
  run("/usr/bin/security", ["set-keychain-settings", "-lut", "21600", keychainPath], { label: "配置临时钥匙串超时" });
  run("/usr/bin/security", ["unlock-keychain", "-p", keychainPassword, keychainPath], { label: "解锁临时钥匙串" });
  run(
    "/usr/bin/security",
    [
      "import",
      p12Path,
      "-k",
      keychainPath,
      "-P",
      certificatePassword,
      "-f",
      "pkcs12",
      "-T",
      "/usr/bin/codesign",
      "-T",
      "/usr/bin/security",
    ],
    { label: "导入开发者证书" },
  );
  run(
    "/usr/bin/security",
    ["set-key-partition-list", "-S", "apple-tool:,apple:,codesign:", "-s", "-k", keychainPassword, keychainPath],
    { label: "授权 codesign 访问临时钥匙串" },
  );
  run("/usr/bin/security", ["list-keychains", "-d", "user", "-s", keychainPath, ...existingList], {
    label: "挂载临时钥匙串",
  });

  return {
    keychainPath,
    cleanup() {
      if (existingList.length > 0) {
        run("/usr/bin/security", ["list-keychains", "-d", "user", "-s", ...existingList], { allowFailure: true });
      }
      run("/usr/bin/security", ["delete-keychain", keychainPath], { allowFailure: true });
    },
  };
}

function buildNotaryArgs(notary, workDir) {
  if (notary.type === "api-key") {
    let keyPath = notary.apiKey;
    if (!existsSync(keyPath)) {
      keyPath = join(workDir, `AuthKey_${notary.apiKeyId}.p8`);
      const content = notary.apiKey.includes("BEGIN PRIVATE KEY")
        ? Buffer.from(notary.apiKey, "utf8")
        : Buffer.from(notary.apiKey, "base64");
      writeFileSync(keyPath, content, { mode: 0o600 });
    }
    return ["--key", keyPath, "--key-id", notary.apiKeyId, "--issuer", notary.apiIssuer];
  }
  return ["--apple-id", notary.appleId, "--password", notary.appPassword, "--team-id", notary.teamId];
}

function notarizeArtifact(artifactPath, notary, workDir, label) {
  const authArgs = buildNotaryArgs(notary, workDir);
  console.log(`正在提交苹果公证（${label}）...`);
  const result = run(
    "/usr/bin/xcrun",
    ["notarytool", "submit", artifactPath, ...authArgs, "--wait", "--timeout", "20m", "--output-format", "json"],
    { label: `苹果公证(${label})`, allowFailure: true },
  );
  let parsed = null;
  try {
    parsed = JSON.parse(result.stdout);
  } catch {
    // 忽略非 JSON 输出，下方按 status 处理
  }
  if (result.status !== 0 || parsed?.status !== "Accepted") {
    const submissionId = parsed?.id;
    let detail = parsed ? JSON.stringify(parsed) : (result.stderr || result.stdout || "").trim();
    if (submissionId) {
      const logRes = run("/usr/bin/xcrun", ["notarytool", "log", submissionId, ...authArgs], { allowFailure: true });
      if (logRes.stdout?.trim()) {
        detail += `\nNotary log:\n${logRes.stdout.trim()}`;
      }
    }
    throw new Error(`苹果公证未通过（${label}）：${detail}`);
  }
  console.log(`苹果公证已通过（${label}，id=${parsed.id}）`);
}

function signTarget(targetPath, identity, keychainPath, { deepRuntime = false } = {}) {
  const args = ["--force", "--timestamp", "--sign", identity];
  if (deepRuntime) {
    args.push("--deep", "--options", "runtime");
  }
  if (keychainPath) {
    args.push("--keychain", keychainPath);
  }
  args.push(targetPath);
  run("/usr/bin/codesign", args, { label: `签名 ${basename(targetPath)}` });

  const verifyArgs = ["--verify", "--verbose=2"];
  if (deepRuntime) verifyArgs.push("--deep", "--strict");
  verifyArgs.push(targetPath);
  run("/usr/bin/codesign", verifyArgs, { label: `校验签名 ${basename(targetPath)}` });
}

function packDmg(arch, appPath, outputDir) {
  const res = run(process.execPath, [installerScript, "pack", arch, appPath, outputDir], {
    label: "封装 macOS DMG",
  });
  const dmgPath = res.stdout.trim().split("\n").at(-1)?.trim();
  if (!dmgPath || !existsSync(dmgPath)) {
    throw new Error("未能获取封装生成的 DMG 路径。");
  }
  return dmgPath;
}

function packUpdaterTarball(arch, appPath, outputDir) {
  if (process.env.CREATE_UPDATER_TARBALL !== "1") return null;
  const plistJson = run(
    "/usr/bin/plutil",
    ["-convert", "json", "-o", "-", join(appPath, "Contents", "Info.plist")],
    { label: "读取应用版本号" },
  ).stdout;
  const version = JSON.parse(plistJson).CFBundleShortVersionString;
  const tarPath = join(outputDir, `FolderWeave-${version}-macos-${arch}.app.tar.gz`);
  run("/usr/bin/tar", ["-czf", tarPath, "-C", dirname(appPath), basename(appPath)], {
    label: `封装自动更新包 ${basename(tarPath)}`,
  });
  return tarPath;
}

function execute(arch, appPath, outputDir, requireSigning) {
  if (process.platform !== "darwin") {
    throw new Error("此脚本仅支持在 macOS 上执行。");
  }
  if (!validArches.has(arch)) {
    throw new Error(`不支持的 macOS 架构：${arch}（仅支持 arm64 或 x64）`);
  }
  if (!existsSync(appPath)) {
    throw new Error(`找不到待打包应用：${appPath}`);
  }
  mkdirSync(outputDir, { recursive: true });

  const config = resolveSigningConfig(process.env, { requireSigning });
  if (config.mode === "unsigned") {
    console.log("[unsigned] 未配置 Apple 签名 Secrets，跳过签名与公证，输出未签名测试 DMG。");
    packUpdaterTarball(arch, appPath, outputDir);
    const dmgPath = packDmg(arch, appPath, outputDir);
    console.log(dmgPath);
    return;
  }

  const workDir = mkdtempSync(join(tmpdir(), "fw-macos-sign-"));
  let keychainHandle = null;
  try {
    if (config.certificate) {
      keychainHandle = setupEphemeralKeychain(workDir, config.certificate, config.certificatePassword);
    }
    const keychainPath = keychainHandle?.keychainPath ?? null;

    // 1. 以 Hardened Runtime 签名 .app
    signTarget(appPath, config.identity, keychainPath, { deepRuntime: true });

    // 2. 先对 .app 单独公证并装订（Staple），确保用户拖入「应用程序」后即使完全离线也能直接通过 Gatekeeper
    if (config.mode === "sign-and-notarize") {
      const appZip = join(workDir, `FolderWeave-${arch}-app.zip`);
      run("/usr/bin/ditto", ["-c", "-k", "--keepParent", appPath, appZip], { label: "压缩应用以供公证" });
      notarizeArtifact(appZip, config.notary, workDir, `.app ${arch}`);
      run("/usr/bin/xcrun", ["stapler", "staple", appPath], { label: "装订 .app 公证票据" });
      run("/usr/bin/xcrun", ["stapler", "validate", appPath], { label: "校验 .app 公证票据" });
    }

    // 2.5 从已签名（并装订公证票据）的 .app 封装 Tauri 自动更新包 .app.tar.gz
    const updaterTar = packUpdaterTarball(arch, appPath, outputDir);
    if (updaterTar) {
      console.log(`已封装 macOS 自动更新包：${updaterTar}`);
    }

    // 3. 用现有标准封装脚本生成并校验拖拽安装 DMG
    const dmgPath = packDmg(arch, appPath, outputDir);

    // 4. 签名 DMG，并完成 DMG 公证、装订与 Gatekeeper 校验
    signTarget(dmgPath, config.identity, keychainPath, { deepRuntime: false });
    if (config.mode === "sign-and-notarize") {
      notarizeArtifact(dmgPath, config.notary, workDir, `.dmg ${arch}`);
      run("/usr/bin/xcrun", ["stapler", "staple", dmgPath], { label: "装订 .dmg 公证票据" });
      run("/usr/bin/xcrun", ["stapler", "validate", dmgPath], { label: "校验 .dmg 公证票据" });
      run("/usr/sbin/spctl", ["-a", "-t", "open", "--context", "context:primary-signature", "-v", dmgPath], {
        label: "Gatekeeper DMG 验收",
      });
    }

    console.log(dmgPath);
  } finally {
    keychainHandle?.cleanup();
    rmSync(workDir, { recursive: true, force: true });
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    const args = process.argv.slice(2);
    const requireSigning = args.includes("--require-signing");
    const positional = args.filter((arg) => arg !== "--require-signing");
    if (positional.length !== 3) {
      throw new Error(
        "用法：node scripts/sign-notarize-macos.mjs <arm64|x64> <FolderWeave.app 路径> <输出目录> [--require-signing]",
      );
    }
    execute(positional[0], resolve(positional[1]), resolve(positional[2]), requireSigning);
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
