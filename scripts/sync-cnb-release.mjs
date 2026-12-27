import { spawnSync } from "node:child_process";
import { readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { basename, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const API_BASE = "https://api.cnb.cool";
const WEB_BASE = "https://cnb.cool";

function requireEnv(name) {
  const value = process.env[name]?.trim();
  if (!value) throw new Error(`缺少必填环境变量：${name}`);
  return value;
}

export function buildCnbReleasePayload({ tag, title, body, prerelease, targetCommitish }) {
  if (!tag || !tag.startsWith("v")) {
    throw new Error(`无效的发布标签：${tag}`);
  }
  const isPrerelease = tag === "v0.2.0-beta.1" || Boolean(prerelease);
  return {
    tag_name: tag,
    name: title || `FolderWeave ${tag.slice(1)}`,
    body: body || `织档 ${tag} 国内高速镜像发行版（自动同步自 GitHub Releases）。`,
    draft: false,
    prerelease: isPrerelease,
    make_latest: isPrerelease ? "false" : "true",
    target_commitish: targetCommitish || "main",
  };
}

export function buildCnbDownloadUrl({ repoSlug, tag, fileName }) {
  if (!repoSlug || !repoSlug.includes("/")) {
    throw new Error(`无效的 CNB 仓库路径：${repoSlug}`);
  }
  if (!tag || !tag.startsWith("v")) {
    throw new Error(`无效的发布标签：${tag}`);
  }
  if (!fileName) {
    throw new Error("缺少附件文件名");
  }
  return `${WEB_BASE}/${repoSlug}/-/releases/download/${encodeURIComponent(tag)}/${encodeURIComponent(fileName)}`;
}

export function rewriteUpdaterManifestForCnb(manifest, { repoSlug, tag }) {
  if (!manifest || typeof manifest !== "object" || !manifest.platforms || typeof manifest.platforms !== "object") {
    throw new Error("无效的 Tauri 更新清单（缺少 platforms 字段）");
  }
  const rewrittenPlatforms = {};
  for (const [platform, entry] of Object.entries(manifest.platforms)) {
    if (!entry || typeof entry !== "object" || typeof entry.url !== "string" || !entry.url.trim()) {
      throw new Error(`更新清单中平台 ${platform} 缺少有效的 url`);
    }
    const parsedUrl = new URL(entry.url);
    const fileName = decodeURIComponent(parsedUrl.pathname.split("/").filter(Boolean).pop() ?? "");
    if (!fileName) {
      throw new Error(`无法从更新地址提取文件名：${entry.url}`);
    }
    rewrittenPlatforms[platform] = {
      ...entry,
      url: buildCnbDownloadUrl({ repoSlug, tag, fileName }),
    };
  }
  return {
    ...manifest,
    platforms: rewrittenPlatforms,
  };
}

async function cnbRequest(url, { token, method = "GET", body } = {}) {
  const headers = {
    Accept: "application/json",
    Authorization: `Bearer ${token}`,
  };
  let serializedBody;
  if (body !== undefined) {
    headers["Content-Type"] = "application/json";
    serializedBody = JSON.stringify(body);
  }
  const response = await fetch(url, { method, headers, body: serializedBody });
  const text = await response.text();
  let json = null;
  try {
    json = text ? JSON.parse(text) : null;
  } catch {
    // 非 JSON 响应保留原始文本用于诊断
  }
  return { ok: response.ok, status: response.status, json, text };
}

async function ensureCnbRelease({ repoSlug, token, payload }) {
  const tagUrl = `${API_BASE}/${repoSlug}/-/releases/tags/${encodeURIComponent(payload.tag_name)}`;
  const existing = await cnbRequest(tagUrl, { token });
  if (existing.ok && existing.json?.id) {
    const releaseId = existing.json.id;
    const patchUrl = `${API_BASE}/${repoSlug}/-/releases/${encodeURIComponent(releaseId)}`;
    const updated = await cnbRequest(patchUrl, {
      token,
      method: "PATCH",
      body: {
        name: payload.name,
        body: payload.body,
        draft: payload.draft,
        prerelease: payload.prerelease,
        make_latest: payload.make_latest,
      },
    });
    if (!updated.ok) {
      throw new Error(`更新 CNB Release 失败 (${updated.status})：${updated.text.slice(0, 300)}`);
    }
    return updated.json ?? existing.json;
  }

  const createUrl = `${API_BASE}/${repoSlug}/-/releases`;
  const created = await cnbRequest(createUrl, {
    token,
    method: "POST",
    body: payload,
  });
  if (!created.ok || !created.json?.id) {
    throw new Error(`创建 CNB Release 失败 (${created.status})：${created.text.slice(0, 300)}`);
  }
  return created.json;
}

function escapeCurlConfig(value) {
  return value.replace(/\\/g, "\\\\").replace(/"/g, '\\"');
}

function putFileToPresignedUrl({ uploadUrl, filePath }) {
  // 通过 stdin 传入预签名 URL，避免签名查询参数暴露在进程命令行与日志中。
  const config = `url = "${escapeCurlConfig(uploadUrl)}"\n`;
  const res = spawnSync(
    "curl",
    [
      "--silent",
      "--show-error",
      "--connect-timeout",
      "30",
      "--max-time",
      "300",
      "--retry",
      "2",
      "--retry-delay",
      "3",
      "-H",
      "Expect:",
      "-w",
      "\n%{http_code}",
      "-X",
      "PUT",
      "-T",
      filePath,
      "-K",
      "-",
    ],
    { input: config, encoding: "utf8" },
  );
  if (res.error) throw res.error;
  const output = (res.stdout || "").trimEnd();
  const splitAt = output.lastIndexOf("\n");
  const responseBody = splitAt >= 0 ? output.slice(0, splitAt) : "";
  const status = Number(splitAt >= 0 ? output.slice(splitAt + 1) : output);
  if (res.status !== 0 || !Number.isFinite(status) || status < 200 || status >= 300) {
    throw new Error(
      `预签名 PUT 上传 ${basename(filePath)} 失败 (exit=${res.status}, http=${status || "?"})：${(responseBody || res.stderr || "").slice(0, 300)}`,
    );
  }
}

async function uploadCnbReleaseAsset({ repoSlug, token, releaseId, filePath }) {
  const assetName = basename(filePath);
  const size = statSync(filePath).size;
  const uploadUrlEndpoint = `${API_BASE}/${repoSlug}/-/releases/${encodeURIComponent(releaseId)}/asset-upload-url`;
  const ticket = await cnbRequest(uploadUrlEndpoint, {
    token,
    method: "POST",
    body: {
      asset_name: assetName,
      overwrite: true,
      size,
    },
  });
  if (!ticket.ok || !ticket.json?.upload_url || !ticket.json?.verify_url) {
    throw new Error(
      `申请 CNB 附件上传地址失败 ${assetName} (${ticket.status})：${ticket.text.slice(0, 300)}`,
    );
  }

  putFileToPresignedUrl({ uploadUrl: ticket.json.upload_url, filePath });

  const verifyUrl = ticket.json.verify_url.startsWith("http")
    ? ticket.json.verify_url
    : `${API_BASE}${ticket.json.verify_url.startsWith("/") ? "" : "/"}${ticket.json.verify_url}`;
  const confirmed = await cnbRequest(verifyUrl, { token, method: "POST" });
  if (!confirmed.ok) {
    throw new Error(
      `确认 CNB 附件上传失败 ${assetName} (${confirmed.status})：${confirmed.text.slice(0, 300)}`,
    );
  }
  return buildCnbDownloadUrl({ repoSlug, tag: process.env.RELEASE_TAG, fileName: assetName });
}

async function main() {
  const [assetsDirArg] = process.argv.slice(2);
  if (!assetsDirArg) {
    throw new Error("用法：node scripts/sync-cnb-release.mjs <安装包目录>");
  }
  const assetsDir = resolve(assetsDirArg);
  const repoSlug = process.env.CNB_REPO?.trim() || "code-bird/FolderWeave";
  const token = requireEnv("CNB_TOKEN");
  const tag = requireEnv("RELEASE_TAG");
  const title = process.env.RELEASE_TITLE?.trim() || "";
  const prerelease = process.env.RELEASE_PRERELEASE === "true";
  const targetCommitish = process.env.RELEASE_TARGET?.trim() || "main";
  const notesPath = process.env.RELEASE_NOTES_FILE?.trim();
  const body = notesPath ? readFileSync(notesPath, "utf8") : (process.env.RELEASE_BODY ?? "");

  // 若上游已产出 Tauri 更新清单 latest.json，自动生成指向 CNB 国内直链的 latest-cn.json 一并上传。
  const latestJsonPath = join(assetsDir, "latest.json");
  const existingNames = readdirSync(assetsDir).filter((name) => !name.startsWith("."));
  if (existingNames.includes("latest.json") && !existingNames.includes("latest-cn.json")) {
    const manifest = JSON.parse(readFileSync(latestJsonPath, "utf8"));
    const cnManifest = rewriteUpdaterManifestForCnb(manifest, { repoSlug, tag });
    writeFileSync(join(assetsDir, "latest-cn.json"), JSON.stringify(cnManifest, null, 2) + "\n", "utf8");
  }

  const files = readdirSync(assetsDir)
    .filter((name) => !name.startsWith(".") && name !== "latest.json")
    .sort()
    .map((name) => join(assetsDir, name));
  if (files.length === 0) {
    throw new Error(`未在目录 ${assetsDir} 中找到可上传的安装包文件。`);
  }

  const payload = buildCnbReleasePayload({ tag, title, body, prerelease, targetCommitish });
  const release = await ensureCnbRelease({ repoSlug, token, payload });
  const releaseId = release.id;
  console.log(`CNB Release 已就绪：${WEB_BASE}/${repoSlug}/-/releases/tag/${tag} (id=${releaseId})`);

  for (const filePath of files) {
    const downloadUrl = await uploadCnbReleaseAsset({ repoSlug, token, releaseId, filePath });
    console.log(`已上传 CNB 附件：${basename(filePath)} -> ${downloadUrl}`);
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    await main();
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
