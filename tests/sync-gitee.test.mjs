import { spawnSync } from "node:child_process";
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import { syncGiteeRelease } from "../scripts/sync-gitee-release.mjs";

const root = fileURLToPath(new URL("../", import.meta.url));

function jsonResponse(status, data) {
  return new Response(status === 204 ? null : JSON.stringify(data), {
    status,
    headers: { "content-type": "application/json" },
  });
}

test("Gitee Release 同步：标签不存在时创建 Release 并上传全部附件", async (t) => {
  const dir = mkdtempSync(join(tmpdir(), "fw-gitee-sync-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  writeFileSync(join(dir, "FolderWeave-0.1.0-macos-arm64.dmg"), "fake-dmg-bytes");
  writeFileSync(join(dir, "SHA256SUMS.txt"), "deadbeef  FolderWeave-0.1.0-macos-arm64.dmg\n");

  const calls = [];
  const fetchImpl = async (url, init = {}) => {
    url = url.split("?")[0];
    calls.push({ url, method: init.method ?? "GET", headers: init.headers, body: init.body });
    if (url.endsWith("/releases/tags/v0.1.0") && (init.method ?? "GET") === "GET") {
      return jsonResponse(404, { message: "Not Found" });
    }
    if (url.endsWith("/releases") && init.method === "POST") {
      return jsonResponse(201, { id: 1001, tag_name: "v0.1.0" });
    }
    if (url.endsWith("/releases/1001/attach_files") && (init.method ?? "GET") === "GET") {
      return jsonResponse(200, []);
    }
    if (url.endsWith("/releases/1001/attach_files") && init.method === "POST") {
      return jsonResponse(201, { id: 2001 });
    }
    throw new Error(`未预期的请求: ${init.method ?? "GET"} ${url}`);
  };

  t.mock.method(globalThis, "fetch", fetchImpl);
  const result = await syncGiteeRelease({
    owner: "lshaofan",
    repo: "folder-weave",
    tag: "v0.1.0",
    name: "FolderWeave 0.1.0",
    body: "",
    targetCommitish: "main",
    prerelease: true,
    assetsDir: dir,
    token: "test-token",
    syncAttachments: true,
    upload: async ({ filePath, releaseId }) => {
      calls.push({ url: "/releases/" + releaseId + "/attach_files", method: "POST", filePath });
    },
  });

  assert.equal(result.action, "created");
  assert.equal(result.releaseId, 1001);
  assert.deepEqual(result.uploadedAssets, [
    "FolderWeave-0.1.0-macos-arm64.dmg",
    "SHA256SUMS.txt",
  ]);

  const createCall = calls.find((c) => c.url.endsWith("/releases") && c.method === "POST");
  assert.ok(createCall, "应调用创建 Release 接口");
  assert.equal(JSON.parse(createCall.body).access_token, "test-token");
  const payload = JSON.parse(createCall.body);
  assert.equal(payload.tag_name, "v0.1.0");
  assert.equal(payload.target_commitish, "main");
  assert.equal(payload.prerelease, true);
  assert.ok(payload.body.length > 0, "空描述应自动回退为非空文本以满足 Gitee 必填校验");

  const uploadCalls = calls.filter(
    (c) => c.url.endsWith("/releases/1001/attach_files") && c.method === "POST",
  );
  assert.equal(uploadCalls.length, 2);
  for (const upload of uploadCalls) {
    assert.ok(readFileSync(upload.filePath).length > 0);
  }
});

test("Gitee Release 同步：已有同标签 Release 时更新说明并覆盖同名附件", async (t) => {
  const dir = mkdtempSync(join(tmpdir(), "fw-gitee-update-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  writeFileSync(join(dir, "SHA256SUMS.txt"), "new-checksum\n");

  const calls = [];
  const fetchImpl = async (url, init = {}) => {
    url = url.split("?")[0];
    calls.push({ url, method: init.method ?? "GET", headers: init.headers, body: init.body });
    if (url.endsWith("/releases/tags/v0.1.0") && (init.method ?? "GET") === "GET") {
      return jsonResponse(200, { id: 1002, tag_name: "v0.1.0" });
    }
    if (url.endsWith("/releases/1002") && init.method === "PATCH") {
      return jsonResponse(200, { id: 1002, tag_name: "v0.1.0" });
    }
    if (url.endsWith("/releases/1002/attach_files") && (init.method ?? "GET") === "GET") {
      return jsonResponse(200, [
        { id: 901, name: "SHA256SUMS.txt" },
        { id: 902, name: "unrelated.txt" },
      ]);
    }
    if (url.endsWith("/releases/1002/attach_files/901") && init.method === "DELETE") {
      return jsonResponse(204, null);
    }
    if (url.endsWith("/releases/1002/attach_files") && init.method === "POST") {
      return jsonResponse(201, { id: 903 });
    }
    throw new Error(`未预期的请求: ${init.method ?? "GET"} ${url}`);
  };

  t.mock.method(globalThis, "fetch", fetchImpl);
  const result = await syncGiteeRelease({
    owner: "lshaofan",
    repo: "folder-weave",
    tag: "v0.1.0",
    name: "FolderWeave 0.1.0",
    body: "正式说明",
    targetCommitish: "main",
    prerelease: false,
    assetsDir: dir,
    token: "test-token",
    syncAttachments: true,
    upload: async ({ filePath, releaseId }) => {
      calls.push({ url: "/releases/" + releaseId + "/attach_files", method: "POST", filePath });
    },
  });

  assert.equal(result.action, "updated");
  assert.deepEqual(result.replacedAssets, ["SHA256SUMS.txt"]);
  assert.deepEqual(result.uploadedAssets, ["SHA256SUMS.txt"]);
  assert.ok(
    calls.some((c) => c.url.endsWith("/releases/1002/attach_files/901") && c.method === "DELETE"),
    "重传同名附件前应删除旧附件",
  );
  assert.ok(
    !calls.some((c) => c.url.endsWith("/attach_files/902")),
    "不应误删无关附件",
  );
});

test("Gitee Release 同步：缺少关键参数时直接报错", async () => {
  await assert.rejects(
    () => syncGiteeRelease({ owner: "lshaofan", repo: "folder-weave", tag: "v0.1.0", token: "" }),
    /GITEE_TOKEN/,
  );
});

test("beta 只发布镜像说明，默认不传二进制，无法核实标签时不创建", async t => {
  const requests = [];
  const options = { token: "fixture", tag: "v0.2.0-beta.1", owner: "test", repo: "sample", prerelease: true };
  t.mock.method(globalThis, "fetch", async (_, init) => {
    requests.push(init);
    if (requests.length === 1) return jsonResponse(404, {});
    if (requests.length === 2) return jsonResponse(201, { id: 1 });
    return jsonResponse(500, {});
  });
  const result = await syncGiteeRelease(options);
  assert.deepEqual(result.uploadedAssets, []);
  assert.match(JSON.parse(requests[1].body).body, /Apple 芯片/);
  await assert.rejects(syncGiteeRelease(options), /无法核实/);
  assert.equal(requests.length, 3);
});

test("Gitee 备用流程仅手动触发，自动同步仍由 mirror-gitee 负责", () => {
  const yaml = readFileSync(join(root, ".github", "workflows", "sync-gitee.yml"), "utf8");
  const automatic = readFileSync(join(root, ".github", "workflows", "mirror-gitee.yml"), "utf8");
  assert.match(automatic, /published/);
  assert.doesNotMatch(yaml, /^  (push|release):/m);
  assert.match(yaml, /RELEASE_NOTES_FILE=/);
  assert.match(yaml, /isDraft/);
  assert.match(yaml, /GITEE_SYNC_ATTACHMENTS=false/);
  assert.match(yaml, /node --test tests\/sync-gitee\.test\.mjs/);
  assert.match(yaml, /workflow_dispatch:/);
  assert.match(yaml, /secrets\.GITEE_ACCESS_TOKEN \|\| secrets\.GITEE_TOKEN/);
  assert.match(yaml, /GIT_ASKPASS/);
  assert.match(yaml, /https:\/\/gitee\.com\/lshaofan\/folder-weave\.git/);
  assert.match(yaml, /git tag -l 'v\*'/);
  assert.match(yaml, /scripts\/sync-gitee-release\.mjs/);
  assert.doesNotMatch(yaml, /oauth2:\$\{\{.*GITEE_ACCESS_TOKEN.*\}\}@/, "禁止将令牌拼入命令行 URL");
});

test("手动恢复在读取来源 main 失败时停止，不推送旧分支或标签", t => {
  const yaml = readFileSync(join(root, ".github/workflows/sync-gitee.yml"), "utf8");
  const block = yaml.split("      - name: Push main branch and v* tags to Gitee")[1]
    .split("      - name:")[0].split("        run: |\n")[1].replace(/^ {10}/gm, "");
  const dir = mkdtempSync(join(tmpdir(), "fw-gitee-fetch-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const result = spawnSync("bash", ["-c", `
    git() {
      if [[ "$1" == fetch && "$*" == *refs/heads/main* ]]; then return 42; fi
      if [[ "$1" == push ]]; then echo unexpected-push; fi
      return 0
    }
    ${block}
  `], { cwd: dir, encoding: "utf8", env: { PATH: process.env.PATH, RUNNER_TEMP: dir, GITEE_REMOTE_URL: "fixture" } });
  assert.equal(result.status, 42);
  assert.doesNotMatch(result.stdout, /unexpected-push/);
});

test("手动恢复仅在显式开启 force_sync 时强推 main、develop 与 v* 标签", t => {
  const yaml = readFileSync(join(root, ".github/workflows/sync-gitee.yml"), "utf8");
  assert.match(yaml, /force_sync:\n[\s\S]*?type: boolean\n[\s\S]*?default: false/);
  const block = yaml.split("      - name: Push main branch and v* tags to Gitee")[1]
    .split("      - name:")[0].split("        run: |\n")[1].replace(/^ {10}/gm, "");
  const dir = mkdtempSync(join(tmpdir(), "fw-gitee-force-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));

  const runCase = (forceSync) => spawnSync("bash", ["-c", `
    git() {
      if [[ "$1" == rev-parse ]]; then echo "deadbeef"; return 0; fi
      if [[ "$1" == tag ]]; then echo "v0.2.2"; return 0; fi
      if [[ "$1" == push ]]; then echo "PUSH:$*"; return 0; fi
      return 0
    }
    ${block}
  `], {
    cwd: dir,
    encoding: "utf8",
    env: {
      PATH: process.env.PATH,
      RUNNER_TEMP: dir,
      GITHUB_SHA: "deadbeef",
      GITEE_USERNAME: "lshaofan",
      GITEE_ACCESS_TOKEN: "dummy-token",
      GITEE_REMOTE_URL: "fixture",
      FORCE_SYNC: forceSync,
    },
  });

  const normal = runCase("false");
  assert.equal(normal.status, 0, normal.stderr);
  assert.doesNotMatch(normal.stdout, /--force/);
  assert.match(normal.stdout, /PUSH:push fixture refs\/remotes\/origin\/main:refs\/heads\/main/);
  assert.match(normal.stdout, /PUSH:push fixture refs\/tags\/v\*:refs\/tags\/v\*/);

  const forced = runCase("true");
  assert.equal(forced.status, 0, forced.stderr);
  assert.match(forced.stdout, /PUSH:push --force fixture refs\/remotes\/origin\/main:refs\/heads\/main/);
  assert.match(forced.stdout, /PUSH:push --force fixture refs\/remotes\/origin\/develop:refs\/heads\/develop/);
  assert.match(forced.stdout, /PUSH:push --force fixture refs\/tags\/v\*:refs\/tags\/v\*/);
});
