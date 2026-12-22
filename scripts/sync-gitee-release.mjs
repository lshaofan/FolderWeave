import { openAsBlob, readdirSync, readFileSync } from "node:fs";
import { basename, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const API_BASE = "https://gitee.com/api/v5";

function requireEnv(name) {
  const value = process.env[name]?.trim();
  if (!value) throw new Error(`缺少必填环境变量：${name}`);
  return value;
}

export function buildGiteeReleasePayload({ tag, title, body, prerelease, targetCommitish }) {
  if (!tag || !tag.startsWith("v")) {
    throw new Error(`无效的发布标签：${tag}`);
  }
  return {
    tag_name: tag,
    name: title || `FolderWeave ${tag.slice(1)}`,
    body: body || `织档 ${tag} 国内镜像发行版（自动同步自 GitHub Releases）。`,
    prerelease: Boolean(prerelease),
    target_commitish: targetCommitish || "main",
  };
}

async function giteeRequest(url, options = {}) {
  const response = await fetch(url, options);
  const text = await response.text();
  let json = null;
  try {
    json = text ? JSON.parse(text) : null;
  } catch {
    // 非 JSON 响应按原文本保留
  }
  return { ok: response.ok, status: response.status, json, text };
}

async function ensureRelease({ owner, repo, token, payload }) {
  const tagUrl = `${API_BASE}/repos/${owner}/${repo}/releases/tags/${encodeURIComponent(payload.tag_name)}?access_token=${encodeURIComponent(token)}`;
  const existing = await giteeRequest(tagUrl);
  if (existing.ok && existing.json?.id) {
    const releaseId = existing.json.id;
    const patchUrl = `${API_BASE}/repos/${owner}/${repo}/releases/${releaseId}`;
    const updated = await giteeRequest(patchUrl, {
      method: "PATCH",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ access_token: token, ...payload }),
    });
    if (!updated.ok) {
      throw new Error(`更新 Gitee Release 失败 (${updated.status})：${updated.text.slice(0, 300)}`);
    }
    return updated.json;
  }

  const createUrl = `${API_BASE}/repos/${owner}/${repo}/releases`;
  const created = await giteeRequest(createUrl, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ access_token: token, ...payload }),
  });
  if (!created.ok || !created.json?.id) {
    throw new Error(`创建 Gitee Release 失败 (${created.status})：${created.text.slice(0, 300)}`);
  }
  return created.json;
}

async function listAttachFiles({ owner, repo, token, releaseId }) {
  const url = `${API_BASE}/repos/${owner}/${repo}/releases/${releaseId}/attach_files?access_token=${encodeURIComponent(token)}&per_page=100`;
  const res = await giteeRequest(url);
  if (!res.ok || !Array.isArray(res.json)) return [];
  return res.json;
}

async function deleteAttachFile({ owner, repo, token, releaseId, attachFileId }) {
  const url = `${API_BASE}/repos/${owner}/${repo}/releases/${releaseId}/attach_files/${attachFileId}?access_token=${encodeURIComponent(token)}`;
  await giteeRequest(url, { method: "DELETE" });
}

async function uploadAttachFile({ owner, repo, token, releaseId, filePath }) {
  const fileName = basename(filePath);
  const form = new FormData();
  form.append("access_token", token);
  const blob = await openAsBlob(filePath);
  form.append("file", blob, fileName);

  const url = `${API_BASE}/repos/${owner}/${repo}/releases/${releaseId}/attach_files`;
  const res = await giteeRequest(url, { method: "POST", body: form });
  if (!res.ok) {
    throw new Error(`上传 Gitee 附件 ${fileName} 失败 (${res.status})：${res.text.slice(0, 300)}`);
  }
  return res.json;
}

async function main() {
  const [assetsDirArg] = process.argv.slice(2);
  if (!assetsDirArg) {
    throw new Error("用法：node scripts/sync-gitee-release.mjs <安装包目录>");
  }
  const assetsDir = resolve(assetsDirArg);
  const owner = process.env.GITEE_OWNER?.trim() || "lshaofan";
  const repo = process.env.GITEE_REPO?.trim() || "folder-weave";
  const token = requireEnv("GITEE_TOKEN");
  const tag = requireEnv("RELEASE_TAG");
  const title = process.env.RELEASE_TITLE?.trim() || "";
  const prerelease = process.env.RELEASE_PRERELEASE === "true";
  const targetCommitish = process.env.RELEASE_TARGET?.trim() || "main";
  const notesPath = process.env.RELEASE_NOTES_FILE?.trim();
  const body = notesPath ? readFileSync(notesPath, "utf8") : (process.env.RELEASE_BODY ?? "");

  const files = readdirSync(assetsDir)
    .filter((name) => !name.startsWith("."))
    .sort()
    .map((name) => join(assetsDir, name));
  if (files.length === 0) {
    throw new Error(`未在目录 ${assetsDir} 中找到可上传的安装包文件。`);
  }

  const payload = buildGiteeReleasePayload({ tag, title, body, prerelease, targetCommitish });
  const release = await ensureRelease({ owner, repo, token, payload });
  const releaseId = release.id;
  console.log(`Gitee Release 已就绪：https://gitee.com/${owner}/${repo}/releases/tag/${tag} (id=${releaseId})`);

  const existingFiles = await listAttachFiles({ owner, repo, token, releaseId });
  const existingByName = new Map(existingFiles.map((item) => [item.name, item.id]));

  for (const filePath of files) {
    const fileName = basename(filePath);
    if (existingByName.has(fileName)) {
      await deleteAttachFile({
        owner,
        repo,
        token,
        releaseId,
        attachFileId: existingByName.get(fileName),
      });
    }
    const uploaded = await uploadAttachFile({ owner, repo, token, releaseId, filePath });
    console.log(`已上传附件：${fileName} -> ${uploaded?.browser_download_url ?? "ok"}`);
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
