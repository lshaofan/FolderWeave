import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const GITHUB_BASE = "https://github.com";

export function buildUpdaterManifest({
  version,
  tag,
  notes,
  pubDate = new Date().toISOString(),
  githubRepo = "lshaofan/FolderWeave",
  signatures,
}) {
  if (!version || typeof version !== "string") {
    throw new Error("缺少有效版本号 version");
  }
  if (!tag || !tag.startsWith("v")) {
    throw new Error(`无效的发布标签：${tag}`);
  }
  const platforms = {};
  const specs = [
    ["darwin-aarch64", `FolderWeave-${version}-macos-arm64.app.tar.gz`],
    ["darwin-x86_64", `FolderWeave-${version}-macos-x64.app.tar.gz`],
    ["windows-x86_64", `FolderWeave-${version}-windows-x64-setup.exe`],
  ];
  for (const [platform, fileName] of specs) {
    const signature = signatures?.[platform]?.trim();
    if (!signature) continue;
    platforms[platform] = {
      signature,
      url: `${GITHUB_BASE}/${githubRepo}/releases/download/${encodeURIComponent(tag)}/${encodeURIComponent(fileName)}`,
    };
  }
  if (Object.keys(platforms).length === 0) {
    throw new Error("未检测到任何平台的 Ed25519 更新签名文件，无法生成 latest.json");
  }
  return {
    version,
    notes: notes || `织档 FolderWeave ${version}`,
    pub_date: pubDate,
    platforms,
  };
}

function main() {
  const [distDirArg] = process.argv.slice(2);
  if (!distDirArg) {
    throw new Error("用法：node scripts/generate-updater-manifest.mjs <dist-release 目录>");
  }
  const distDir = resolve(distDirArg);
  const version = process.env.RELEASE_VERSION?.trim();
  const tag = process.env.RELEASE_TAG?.trim() || (version ? `v${version}` : "");
  const githubRepo = process.env.GITHUB_REPOSITORY?.trim() || "lshaofan/FolderWeave";
  const notesFile = process.env.RELEASE_NOTES_FILE?.trim();
  const notes = notesFile && existsSync(notesFile)
    ? readFileSync(notesFile, "utf8").trim()
    : (process.env.RELEASE_NOTES?.trim() || `织档 FolderWeave ${version}`);

  const candidates = [
    ["darwin-aarch64", `FolderWeave-${version}-macos-arm64.app.tar.gz.sig`],
    ["darwin-x86_64", `FolderWeave-${version}-macos-x64.app.tar.gz.sig`],
    ["windows-x86_64", `FolderWeave-${version}-windows-x64-setup.exe.sig`],
  ];

  const signatures = {};
  for (const [platform, sigName] of candidates) {
    const sigPath = join(distDir, sigName);
    if (existsSync(sigPath)) {
      signatures[platform] = readFileSync(sigPath, "utf8").trim();
    }
  }

  if (Object.keys(signatures).length === 0) {
    console.log("未发现 .sig 更新签名文件（可能未配置 TAURI_SIGNING_PRIVATE_KEY），跳过生成 latest.json。");
    return;
  }

  const manifest = buildUpdaterManifest({
    version,
    tag,
    notes,
    githubRepo,
    signatures,
  });
  const outPath = join(distDir, "latest.json");
  writeFileSync(outPath, JSON.stringify(manifest, null, 2) + "\n", "utf8");
  console.log(`已生成 Tauri 更新清单：${outPath}（平台：${Object.keys(manifest.platforms).join(", ")}）`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    main();
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
