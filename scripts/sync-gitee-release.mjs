import { spawnSync } from "node:child_process";
import { readdirSync, readFileSync } from "node:fs";
import { basename, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const API_BASE = "https://gitee.com/api/v5";

function requireEnv(name) {
  const value = process.env[name]?.trim();
  if (!value) throw new Error(`缺少必填环境变量：${name}`);
  return value;
}

export function buildGiteeReleaseNotesWithMirrors({
  tag,
  body,
  cnbRepo = "code-bird/FolderWeave",
  githubRepo = "lshaofan/FolderWeave",
}) {
  const cnbReleaseUrl = `https://cnb.cool/${cnbRepo}/-/releases/tag/${encodeURIComponent(tag)}`;
  const githubReleaseUrl = `https://github.com/${githubRepo}/releases/tag/${encodeURIComponent(tag)}`;
  const mirrorHeader = [
    "## 安装包直链下载（免验证码）",
    "",
    `- **国内高速直链（CNB 镜像，推荐）**：${cnbReleaseUrl}`,
    `- **国际官方源（GitHub Releases）**：${githubReleaseUrl}`,
    "",
    "> 说明：Gitee 仅作为国内源码镜像与版本公告页；三端安装包统一托管于 CNB（国内免验证直链）与 GitHub Releases。",
    "",
    "---",
    "",
  ].join("\n");
  const trimmedBody = (body || "").trim();
  if (trimmedBody.includes(cnbReleaseUrl)) {
    return trimmedBody;
  }
  return trimmedBody ? `${mirrorHeader}${trimmedBody}` : mirrorHeader.trimEnd();
}

export function buildGiteeReleasePayload({ tag, title, body, prerelease, targetCommitish }) {
  if (!tag || !tag.startsWith("v")) {
    throw new Error(`无效的发布标签：${tag}`);
  }
  return {
    tag_name: tag,
    name: title || `FolderWeave ${tag.slice(1)}`,
    body: buildGiteeReleaseNotesWithMirrors({
      tag,
      body: body || `织档 ${tag} 国内镜像发行版（自动同步自 GitHub Releases）。`,
    }),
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
  const url = `${API_BASE}/repos/${owner}/${repo}/releases/${releaseId}/attach_files`;
  // 使用 curl HTTP/1.1 显式 Content-Length 上传，避免 Node fetch chunked 传输被 Gitee 网关挂起；
  // 通过 stdin 传入 config，避免 access_token 出现在进程命令行参数中。
  const escapeCurl = (v) => v.replace(/\\/g, "\\\\").replace(/"/g, '\\"');
  const config = [
    `url = "${escapeCurl(url)}"`,
    `form = "access_token=${escapeCurl(token)}"`,
    `form = "file=@${escapeCurl(filePath)}"`,
  ].join("\n");
  const res = spawnSync(
    "curl",
    [
      "--silent",
      "--show-error",
      "--http1.1",
      "--connect-timeout",
      "30",
      "--max-time",
      "240",
      "--retry",
      "2",
      "--retry-delay",
      "3",
      "-w",
      "\n%{http_code}",
      "-X",
      "POST",
      "-K",
      "-",
    ],
    { input: config, encoding: "utf8" },
  );
  if (res.error) throw res.error;
  const output = (res.stdout || "").trimEnd();
  const splitAt = output.lastIndexOf("\n");
  const body = splitAt >= 0 ? output.slice(0, splitAt) : "";
  const status = Number(splitAt >= 0 ? output.slice(splitAt + 1) : output);
  if (res.status !== 0 || !Number.isFinite(status) || status < 200 || status >= 300) {
    throw new Error(
      `上传 Gitee 附件 ${fileName} 失败 (exit=${res.status}, http=${status || "?"})：${(body || res.stderr || "").slice(0, 300)}`,
    );
  }
  try {
    return body ? JSON.parse(body) : {};
  } catch {
    return {};
  }
}

async function main() {
  const [assetsDirArg] = process.argv.slice(2);
  const syncAttachments = process.env.GITEE_SYNC_ATTACHMENTS === "true";
  const owner = process.env.GITEE_OWNER?.trim() || "lshaofan";
  const repo = process.env.GITEE_REPO?.trim() || "folder-weave";
  const token = requireEnv("GITEE_TOKEN");
  const tag = requireEnv("RELEASE_TAG");
  const title = process.env.RELEASE_TITLE?.trim() || "";
  const prerelease = process.env.RELEASE_PRERELEASE === "true";
  const targetCommitish = process.env.RELEASE_TARGET?.trim() || "main";
  const notesPath = process.env.RELEASE_NOTES_FILE?.trim();
  const body = notesPath ? readFileSync(notesPath, "utf8") : (process.env.RELEASE_BODY ?? "");

  const payload = buildGiteeReleasePayload({ tag, title, body, prerelease, targetCommitish });
  const release = await ensureRelease({ owner, repo, token, payload });
  const releaseId = release.id;
  console.log(`Gitee Release 已就绪：https://gitee.com/${owner}/${repo}/releases/tag/${tag} (id=${releaseId})`);

  if (!syncAttachments) {
    console.log("已按默认策略跳过 Gitee 二进制附件上传（安装包直链托管于 CNB 与 GitHub Releases）。");
    return;
  }

  if (!assetsDirArg) {
    throw new Error("启用 GITEE_SYNC_ATTACHMENTS=true 时需传入安装包目录参数");
  }
  const assetsDir = resolve(assetsDirArg);
  const files = readdirSync(assetsDir)
    .filter((name) => !name.startsWith("."))
    .sort()
    .map((name) => join(assetsDir, name));
  if (files.length === 0) {
    throw new Error(`未在目录 ${assetsDir} 中找到可上传的安装包文件。`);
  }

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
