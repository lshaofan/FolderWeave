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
    "## 安装包下载",
    "",
    `- **国内下载（CNB 镜像）**：${cnbReleaseUrl}`,
    `- **国际官方源（GitHub Releases）**：${githubReleaseUrl}`,
    "",
    tag === "v0.2.0-beta.1"
      ? "> 此测试版仅适用于 Apple 芯片 Mac。Gitee 提供源码和公告。"
      : "> Gitee 提供源码和公告。安装包以对应版本的 CNB 与 GitHub Releases 附件为准。",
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
    prerelease: tag === "v0.2.0-beta.1" || Boolean(prerelease),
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
    return { action: "updated", id: releaseId };
  }

  if (existing.status !== 404) throw new Error("无法核实 Gitee 标签 " + existing.status);
  const createUrl = `${API_BASE}/repos/${owner}/${repo}/releases`;
  const created = await giteeRequest(createUrl, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ access_token: token, ...payload }),
  });
  if (!created.ok || !created.json?.id) {
    throw new Error(`创建 Gitee Release 失败 (${created.status})：${created.text.slice(0, 300)}`);
  }
  return { action: "created", id: created.json.id };
}

async function listAttachFiles({ owner, repo, token, releaseId }) {
  const url = `${API_BASE}/repos/${owner}/${repo}/releases/${releaseId}/attach_files?access_token=${encodeURIComponent(token)}&per_page=100`;
  const res = await giteeRequest(url);
  if (!res.ok || !Array.isArray(res.json)) throw new Error("无法读取附件列表");
  return res.json;
}

async function deleteAttachFile({ owner, repo, token, releaseId, attachFileId }) {
  const url = `${API_BASE}/repos/${owner}/${repo}/releases/${releaseId}/attach_files/${attachFileId}?access_token=${encodeURIComponent(token)}`;
  const response = await giteeRequest(url, { method: "DELETE" });
  if (!response.ok) throw new Error("无法替换已有附件");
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

  const result = await syncGiteeRelease({ owner, repo, token, tag, name: title, body, prerelease, targetCommitish,
    assetsDir: syncAttachments ? assetsDirArg : undefined, syncAttachments });
  console.log("Gitee " + result.action + " " + tag + "，同步附件 " + result.uploadedAssets.length + " 个");
}

export async function syncGiteeRelease({ owner, repo, token, tag, name: title, body, prerelease, targetCommitish,
  assetsDir, syncAttachments = false, upload = uploadAttachFile }) {
  if (!token) throw new Error("缺少 GITEE_TOKEN");
  const payload = buildGiteeReleasePayload({ tag, title, body, prerelease, targetCommitish });
  if (syncAttachments && !assetsDir) throw new Error("缺少安装包目录");
  const files = syncAttachments ? readdirSync(assetsDir, { withFileTypes: true })
    .filter(entry => entry.isFile() && !entry.name.startsWith("."))
    .map(entry => join(assetsDir, entry.name)).sort() : [];
  if (syncAttachments && !files.length) throw new Error("无可上传附件");
  const { id: releaseId, action } = await ensureRelease({ owner, repo, token, payload });
  const result = { releaseId, action, uploadedAssets: [], replacedAssets: [] };
  if (!syncAttachments) return result;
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
      result.replacedAssets.push(fileName);
    }
    await upload({ owner, repo, token, releaseId, filePath });
    result.uploadedAssets.push(fileName);
  }
  return result;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    await main();
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
