import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import { validateReleaseVersion } from "../scripts/check-release-version.mjs";
import { resolveSigningConfig } from "../scripts/sign-notarize-macos.mjs";
import { buildGiteeReleasePayload } from "../scripts/sync-gitee-release.mjs";

const root = fileURLToPath(new URL("../", import.meta.url));

test("发布版本校验：当前仓库三处版本号一致且与对应标签匹配", () => {
  const result = validateReleaseVersion({ repoRoot: root });
  assert.match(result.version, /^\d+\.\d+\.\d+/);
  assert.equal(result.tag, `v${result.version}`);

  const matched = validateReleaseVersion({ repoRoot: root, tag: `v${result.version}` });
  assert.equal(matched.version, result.version);

  assert.throws(
    () => validateReleaseVersion({ repoRoot: root, tag: "v99.99.99" }),
    /发布标签.*不一致/,
  );
  assert.throws(
    () => validateReleaseVersion({ repoRoot: root, tag: result.version }),
    /必须以 v 开头/,
  );
});

test("发布版本校验：拒绝 package.json / desktop / Cargo.toml 版本不一致", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "fw-release-ver-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  mkdirSync(join(dir, "desktop"), { recursive: true });
  writeFileSync(join(dir, "package.json"), JSON.stringify({ version: "1.0.0" }));
  writeFileSync(join(dir, "desktop", "package.json"), JSON.stringify({ version: "1.0.1" }));
  writeFileSync(join(dir, "Cargo.toml"), '[workspace.package]\nversion = "1.0.0"\n');

  assert.throws(() => validateReleaseVersion({ repoRoot: dir }), /版本号不一致/);
});

test("macOS 签名配置解析：无配置时按 requireSigning 决定回退或阻断", () => {
  assert.deepEqual(resolveSigningConfig({}, { requireSigning: false }), { mode: "unsigned" });
  assert.throws(
    () => resolveSigningConfig({}, { requireSigning: true }),
    /未检测到 Apple Secrets/,
  );
});

test("macOS 签名配置解析：拒绝半套凭据，防止静默产出未签名包", () => {
  assert.throws(
    () => resolveSigningConfig({ APPLE_CERTIFICATE: "sample_base64_cert" }),
    /缺少 APPLE_SIGNING_IDENTITY/,
  );
  assert.throws(
    () =>
      resolveSigningConfig({
        APPLE_SIGNING_IDENTITY: "Developer ID Application: Example Team (TEAMID1234)",
        APPLE_CERTIFICATE: "sample_base64_cert",
      }),
    /必须成对配置/,
  );
  assert.throws(
    () =>
      resolveSigningConfig({
        APPLE_SIGNING_IDENTITY: "Developer ID Application: Example Team (TEAMID1234)",
        APPLE_CERTIFICATE: "sample_base64_cert",
        APPLE_CERTIFICATE_PASSWORD: "sample_cert_password",
        APPLE_API_KEY_ID: "ABC1234567",
      }),
    /公证凭据不完整/,
  );
});

test("macOS 签名配置解析：支持 API Key 与 Apple ID 两种完整公证配置", () => {
  const apiMode = resolveSigningConfig({
    APPLE_SIGNING_IDENTITY: "Developer ID Application: Example Team (TEAMID1234)",
    APPLE_CERTIFICATE: "sample_base64_cert",
    APPLE_CERTIFICATE_PASSWORD: "sample_cert_password",
    APPLE_API_KEY: "sample_base64_p8",
    APPLE_API_KEY_ID: "ABC1234567",
    APPLE_API_ISSUER: "00000000-0000-0000-0000-000000000000",
  });
  assert.equal(apiMode.mode, "sign-and-notarize");
  assert.equal(apiMode.notary.type, "api-key");

  const idMode = resolveSigningConfig({
    APPLE_SIGNING_IDENTITY: "Developer ID Application: Example Team (TEAMID1234)",
    APPLE_ID: "example@example.com",
    APPLE_APP_SPECIFIC_PASSWORD: "sample_app_password",
    APPLE_TEAM_ID: "TEAMID1234",
  });
  assert.equal(idMode.mode, "sign-and-notarize");
  assert.equal(idMode.notary.type, "apple-id");
});

test("GitHub Actions 发布工作流覆盖三端架构、签名公证、校验清单与草稿发布", () => {
  const yaml = readFileSync(join(root, ".github", "workflows", "release.yml"), "utf8");
  assert.match(yaml, /aarch64-apple-darwin/);
  assert.match(yaml, /x86_64-apple-darwin/);
  assert.match(yaml, /x86_64-pc-windows-msvc/);
  assert.match(yaml, /scripts\/sign-notarize-macos\.mjs/);
  assert.match(yaml, /scripts\/installer-windows\.ps1/);
  assert.match(yaml, /APPLE_SIGNING_IDENTITY/);
  assert.match(yaml, /APPLE_API_KEY_ID/);
  assert.match(yaml, /SHA256SUMS\.txt/);
  assert.match(yaml, /--draft/);
});

test("Gitee 镜像工作流与 Release 负载校验：自动同步主分支、标签与发行附件", () => {
  const mirrorYaml = readFileSync(join(root, ".github", "workflows", "mirror-gitee.yml"), "utf8");
  assert.match(mirrorYaml, /GITEE_ACCESS_TOKEN/);
  assert.match(mirrorYaml, /gitee\.com/);
  assert.match(mirrorYaml, /scripts\/sync-gitee-release\.mjs/);
  assert.match(mirrorYaml, /types:\s*\n\s*- published/);

  const payload = buildGiteeReleasePayload({
    tag: "v0.1.0-alpha.1",
    title: "FolderWeave 0.1.0-alpha.1",
    body: "测试版说明",
    prerelease: true,
    targetCommitish: "main",
  });
  assert.equal(payload.tag_name, "v0.1.0-alpha.1");
  assert.equal(payload.prerelease, true);
  assert.throws(() => buildGiteeReleasePayload({ tag: "0.1.0" }), /无效的发布标签/);
});
