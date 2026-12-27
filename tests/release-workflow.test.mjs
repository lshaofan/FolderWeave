import { spawnSync } from "node:child_process";
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import { validateReleaseVersion } from "../scripts/check-release-version.mjs";
import { buildUpdaterManifest } from "../scripts/generate-updater-manifest.mjs";
import { resolveSigningConfig } from "../scripts/sign-notarize-macos.mjs";
import {
  buildCnbDownloadUrl,
  buildCnbReleasePayload,
  rewriteUpdaterManifestForCnb,
} from "../scripts/sync-cnb-release.mjs";
import { buildGiteeReleaseNotesWithMirrors, buildGiteeReleasePayload } from "../scripts/sync-gitee-release.mjs";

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

test("Gitee 镜像工作流与 Release 负载校验：同步源码与指向 CNB/GitHub 直链的发行说明", () => {
  const mirrorYaml = readFileSync(join(root, ".github", "workflows", "mirror-gitee.yml"), "utf8");
  assert.match(mirrorYaml, /GITEE_ACCESS_TOKEN/);
  assert.match(mirrorYaml, /gitee\.com/);
  assert.match(mirrorYaml, /scripts\/sync-gitee-release\.mjs/);
  assert.match(mirrorYaml, /GITEE_SYNC_ATTACHMENTS:\s*"false"/);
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
  assert.match(payload.body, /https:\/\/cnb\.cool\/code-bird\/FolderWeave\/-\/releases\/tag\/v0\.1\.0-alpha\.1/);
  assert.match(payload.body, /https:\/\/github\.com\/lshaofan\/FolderWeave\/releases\/tag\/v0\.1\.0-alpha\.1/);
  assert.equal(
    buildGiteeReleaseNotesWithMirrors({ tag: "v0.1.0-alpha.1", body: payload.body }),
    payload.body,
  );
  assert.throws(() => buildGiteeReleasePayload({ tag: "0.1.0" }), /无效的发布标签/);
});

test("CNB 镜像工作流、Release 负载与国内自动更新清单重写校验", () => {
  const mirrorYaml = readFileSync(join(root, ".github", "workflows", "mirror-cnb.yml"), "utf8");
  assert.match(mirrorYaml, /CNB_TOKEN/);
  assert.match(mirrorYaml, /cnb\.cool/);
  assert.match(mirrorYaml, /code-bird\/FolderWeave/);
  assert.match(mirrorYaml, /scripts\/sync-cnb-release\.mjs/);
  assert.match(mirrorYaml, /types:\s*\n\s*- published/);

  const alphaPayload = buildCnbReleasePayload({
    tag: "v0.1.0-alpha.1",
    title: "FolderWeave 0.1.0-alpha.1",
    body: "测试版说明",
    prerelease: true,
    targetCommitish: "main",
  });
  assert.equal(alphaPayload.tag_name, "v0.1.0-alpha.1");
  assert.equal(alphaPayload.draft, false);
  assert.equal(alphaPayload.prerelease, true);
  assert.equal(alphaPayload.make_latest, "false");

  const stablePayload = buildCnbReleasePayload({
    tag: "v0.1.0",
    title: "FolderWeave 0.1.0",
    body: "正式版说明",
    prerelease: false,
    targetCommitish: "main",
  });
  assert.equal(stablePayload.make_latest, "true");
  assert.throws(() => buildCnbReleasePayload({ tag: "0.1.0" }), /无效的发布标签/);

  assert.equal(
    buildCnbDownloadUrl({
      repoSlug: "code-bird/FolderWeave",
      tag: "v0.1.0-alpha.1",
      fileName: "FolderWeave-0.1.0-alpha.1-macos-arm64.dmg",
    }),
    "https://cnb.cool/code-bird/FolderWeave/-/releases/download/v0.1.0-alpha.1/FolderWeave-0.1.0-alpha.1-macos-arm64.dmg",
  );

  const rewritten = rewriteUpdaterManifestForCnb(
    {
      version: "0.1.0",
      notes: "发布说明",
      pub_date: "2026-12-22T15:00:00Z",
      platforms: {
        "darwin-aarch64": {
          signature: "sig-arm64",
          url: "https://github.com/lshaofan/FolderWeave/releases/download/v0.1.0/FolderWeave-0.1.0-macos-arm64.app.tar.gz",
        },
        "windows-x86_64": {
          signature: "sig-win",
          url: "https://github.com/lshaofan/FolderWeave/releases/download/v0.1.0/FolderWeave-0.1.0-windows-x64-setup.exe",
        },
      },
    },
    { repoSlug: "code-bird/FolderWeave", tag: "v0.1.0" },
  );
  assert.equal(
    rewritten.platforms["darwin-aarch64"].url,
    "https://cnb.cool/code-bird/FolderWeave/-/releases/download/v0.1.0/FolderWeave-0.1.0-macos-arm64.app.tar.gz",
  );
  assert.equal(
    rewritten.platforms["windows-x86_64"].url,
    "https://cnb.cool/code-bird/FolderWeave/-/releases/download/v0.1.0/FolderWeave-0.1.0-windows-x64-setup.exe",
  );
  assert.equal(rewritten.platforms["darwin-aarch64"].signature, "sig-arm64");
});

test("Tauri 双源自动更新清单生成与 release.yml 签名产物校验", () => {
  const manifest = buildUpdaterManifest({
    version: "0.1.0-alpha.2",
    tag: "v0.1.0-alpha.2",
    notes: "更新说明",
    pubDate: "2026-12-23T00:00:00Z",
    signatures: {
      "darwin-aarch64": "sig-mac-arm64",
      "darwin-x86_64": "sig-mac-x64",
      "windows-x86_64": "sig-win-x64",
    },
  });
  assert.equal(manifest.version, "0.1.0-alpha.2");
  assert.equal(
    manifest.platforms["darwin-aarch64"].url,
    "https://github.com/lshaofan/FolderWeave/releases/download/v0.1.0-alpha.2/FolderWeave-0.1.0-alpha.2-macos-arm64.app.tar.gz",
  );
  assert.equal(
    manifest.platforms["windows-x86_64"].url,
    "https://github.com/lshaofan/FolderWeave/releases/download/v0.1.0-alpha.2/FolderWeave-0.1.0-alpha.2-windows-x64-setup.exe",
  );

  const rewritten = rewriteUpdaterManifestForCnb(manifest, {
    repoSlug: "code-bird/FolderWeave",
    tag: "v0.1.0-alpha.2",
  });
  assert.equal(
    rewritten.platforms["darwin-aarch64"].url,
    "https://cnb.cool/code-bird/FolderWeave/-/releases/download/v0.1.0-alpha.2/FolderWeave-0.1.0-alpha.2-macos-arm64.app.tar.gz",
  );
  assert.equal(
    rewritten.platforms["windows-x86_64"].url,
    "https://cnb.cool/code-bird/FolderWeave/-/releases/download/v0.1.0-alpha.2/FolderWeave-0.1.0-alpha.2-windows-x64-setup.exe",
  );

  const releaseYaml = readFileSync(join(root, ".github", "workflows", "release.yml"), "utf8");
  assert.match(releaseYaml, /CREATE_UPDATER_TARBALL:\s*"1"/);
  assert.match(releaseYaml, /TAURI_SIGNING_PRIVATE_KEY/);
  assert.match(releaseYaml, /scripts\/generate-updater-manifest\.mjs/);

  const tauriConf = JSON.parse(readFileSync(join(root, "desktop", "src-tauri", "tauri.conf.json"), "utf8"));
  assert.ok(tauriConf.plugins?.updater?.pubkey?.length > 40);
  assert.equal(
    tauriConf.plugins?.updater?.endpoints?.[0],
    "https://cnb.cool/code-bird/FolderWeave/-/releases/latest/download/latest-cn.json",
  );
  assert.equal(
    tauriConf.plugins?.updater?.endpoints?.[1],
    "https://github.com/lshaofan/FolderWeave/releases/latest/download/latest.json",
  );
});

test("beta.1 不触发三端构建、稳定更新或自动发布", () => {
  const yaml = readFileSync(join(root, ".github/workflows/release.yml"), "utf8");
  for (const name of ["build-macos", "build-windows", "publish"]) {
    assert.match(yaml.split("  " + name + ":\n")[1].split("    name:")[0],
      /if: needs.preflight.outputs.version != '0\.2\.0-beta\.1'/);
  }
});

test("两个国内镜像都拒绝草稿，beta.1 不能成为稳定更新", () => {
  const input = { tag: "v0.2.0-beta.1", prerelease: false };
  assert.equal(buildGiteeReleasePayload(input).prerelease, true);
  const cnb = buildCnbReleasePayload(input);
  assert.equal(cnb.prerelease, true);
  assert.equal(cnb.make_latest, "false");
  for (const site of ["cnb", "gitee"]) {
    const yaml = readFileSync(join(root, ".github/workflows/mirror-" + site + ".yml"), "utf8");
    assert.match(yaml, /gh release view .*--json .*isDraft/);
    assert.match(yaml, /meta\.isDraft !== false/);
    assert.match(yaml, /v0\.2\.0-beta\.1" && !meta\.isPrerelease/);
    assert.ok(yaml.indexOf("meta.isDraft") < yaml.indexOf("node scripts/sync-"));
  }
});

test("beta.1 只在指定分支手动送审 arm64，不生成更新包或 Release", () => {
  const yaml = readFileSync(join(root, ".github/workflows/release.yml"), "utf8");
  const job = yaml.split("\n  signed-arm64:\n")[1]?.split("\n  build-macos:")[0];
  assert.ok(job);
  for (const guard of ["github.event_name == 'workflow_dispatch'", "github.ref == 'refs/heads/feature/beta-1-arm64'",
    "needs.preflight.outputs.version == '0.2.0-beta.1'", "inputs.require_macos_signing", "!inputs.skip_macos_notarization",
    "!inputs.create_draft_release", "contents: read", "--require-signing", "beta-legal.mjs", "aarch64-apple-darwin",
    "SHA256SUMS.txt", "stapler validate", "--static"]) assert.ok(job.includes(guard), guard);
  assert.ok(job.includes("CREATE_UPDATER_TARBALL: ${{ needs.preflight.outputs.prerelease == 'false' && '1' || '0' }}"));
  assert.ok(job.includes("if: needs.preflight.outputs.prerelease == 'false'"));
  const exact = job.match(/run: (test "\$GITHUB_REF" = [^\n]+)/)[1];
  for (const branch of ["feature/beta-1-arm64", "feature/BETA-1-arm64", "main"]) {
    const result = spawnSync("bash", ["-c", exact], { env: { GITHUB_REF: "refs/heads/" + branch } });
    assert.equal(result.status, branch === "feature/beta-1-arm64" ? 0 : 1);
  }
  assert.doesNotMatch(job, /gh release|x86_64|APPLE_SKIP_NOTARIZATION/);
});

test("v0.2.0 仅在精确标签上生成经公证和更新签名的 arm64 包", () => {
  const yaml = readFileSync(join(root, ".github/workflows/release.yml"), "utf8");
  for (const name of ["build-macos", "build-windows", "publish"]) {
    assert.ok(yaml.split("  " + name + ":\n")[1].split("    name:")[0].includes("needs.preflight.outputs.prerelease == 'true'"));
  }
  const job = yaml.split("\n  signed-arm64:\n")[1].split("\n  build-macos:")[0];
  assert.ok(job.includes("github.ref == format('refs/tags/{0}', needs.preflight.outputs.tag)"));
  assert.ok(job.includes("needs.preflight.outputs.prerelease == 'false'"));
  assert.match(job, /--require-signing[\s\S]*stapler validate[\s\S]*tauri signer sign[\s\S]*generate-updater-manifest[\s\S]*shasum -a 256 -c/);
  assert.match(job, /test -n "\$TAURI_SIGNING_PRIVATE_KEY"/);
  assert.doesNotMatch(job, /APPLE_SKIP_NOTARIZATION|x86_64|gh release create/);
});

test("CNB 替换清单后校验和只对应实际下载的国内清单", async () => {
  const { cnbChecksums } = await import("../scripts/sync-cnb-release.mjs");
  const fixture = "a".repeat(64) + "  installer.dmg\n" + "b".repeat(64) + "  latest.json\n";
  const expected = "a".repeat(64) + "  installer.dmg\nba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  latest-cn.json\n";
  assert.equal(cnbChecksums(fixture, "abc"), expected);
  assert.equal(cnbChecksums(fixture.split("\n")[0], "abc"), expected);
});

test("CNB 正式版全部附件确认后才切换 Latest，上传失败保留草稿", async () => {
  const { stageStableRelease } = await import("../scripts/sync-cnb-release.mjs");
  const payload = buildCnbReleasePayload({ tag: "v0.2.0" });
  for (const fail of [false, true]) {
    const events = [];
    const attempt = stageStableRelease(payload, async draft => {
      assert.equal(draft.draft, true);
      assert.equal(draft.make_latest, "false");
      events.push("draft");
      return { id: "42" };
    }, async id => {
      assert.equal(id, "42");
      events.push("upload");
      if (fail) throw Error("upload failed");
    }, async (id, final) => {
      assert.equal(id, "42");
      assert.equal(final.draft, false);
      assert.equal(final.make_latest, "true");
      events.push("publish");
    });
    if (fail) await assert.rejects(attempt, /upload failed/);
    else await attempt;
    assert.deepEqual(events, fail ? ["draft", "upload"] : ["draft", "upload", "publish"]);
  }
});

test("稳定标签自动验签、公开、调用国内镜像并回读两源", () => {
  const workflow = readFileSync(join(root, ".github/workflows/release.yml"), "utf8");
  assert.match(workflow, /verify-updater.sh[\s\S]*publish-stable:[\s\S]*mirror-stable:[\s\S]*uses: .\/\.github\/workflows\/mirror-cnb.yml/);
  assert.match(workflow, /publish-stable:[\s\S]*github.event_name == 'push' && github.ref_type == 'tag'/);
  const mirror = readFileSync(join(root, ".github/workflows/mirror-cnb.yml"), "utf8");
  assert.match(mirror, /workflow_call:/);
  assert.match(mirror, /verify-channel.mjs cn/);
  assert.ok(!mirror.includes("git fetch origin main develop --tags"));
});

test("两源回读全部附件，拒绝错误平台和被替换的远端文件", async t => {
  const { releaseFiles, verifyChannel } = await import("../scripts/verify-channel.mjs");
  const dir = mkdtempSync(join(tmpdir(), "fw-check-release-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  for (const site of ["cn", "gh"]) {
    const cn = site === "cn";
    const prefix = cn ? "https://cnb.cool/code-bird/FolderWeave/-/releases/" : "https://github.com/lshaofan/FolderWeave/releases/";
    const files = releaseFiles("0.2.1", cn);
    const target = {signature:"ok", url:prefix + "download/v0.2.1/" + files[1]};
    for (const f of files) writeFileSync(join(dir, f), "ok");
    const manifest = {version:"0.2.1", platforms:{"darwin-aarch64":target}};
    writeFileSync(join(dir, files[5]), JSON.stringify(manifest));
    const seen = [];
    const download = async url => {
      seen.push(url);
      return new Response(readFileSync(join(dir, url.split("/").pop())));
    };
    await verifyChannel(site, dir, "0.2.1", download);
    assert.equal(new Set(seen).size, 7);
    assert.equal(seen[0], prefix + "latest/download/" + files[5]);
    await assert.rejects(verifyChannel(site, dir, "0.2.1", async () => new Response("bad")), /校验失败/);
    manifest.platforms["windows-x86_64"] = target;
    writeFileSync(join(dir, files[5]), JSON.stringify(manifest));
    await assert.rejects(verifyChannel(site, dir, "0.2.1", download), /平台/);
  }
});

test("正式标签发布检查 main、草稿摘要与重复发布，失败时不公开", {skip: process.platform === "win32"}, async t => {
  const { releaseFiles, digest } = await import("../scripts/verify-channel.mjs");
  const version = "0.2.1", tag = "v0.2.1";
  const dir = mkdtempSync(join(tmpdir(), "fw-publish-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  mkdirSync(join(dir, "scripts"));
  mkdirSync(join(dir, "desktop"));
  for (const name of ["publish-stable", "verify-channel", "check-release-version"]) {
    const script = "scripts/" + name + ".mjs";
    writeFileSync(join(dir, script), readFileSync(join(root, script)));
  }
  for (const name of ["package.json", "desktop/package.json"]) writeFileSync(join(dir, name), JSON.stringify({version}));
  writeFileSync(join(dir, "Cargo.toml"), '[workspace.package]\nversion = "' + version + '"\n');
  const files = releaseFiles(version);
  const pkg = join(dir, "pkg");
  mkdirSync(pkg);
  for (const file of files) writeFileSync(join(pkg, file), "fixture");
  const assets = files.map(name => ({ name, state: "uploaded", digest: "sha256:" + digest("fixture") }));
  const ghPath = join(dir, "gh");
  writeFileSync(ghPath, [
    "#!/bin/sh",
    'case "$1 $2" in',
    '  "api repos/{owner}/{repo}/commits/main") echo "$MAIN_SHA" ;;',
    '  "api repos/{owner}/{repo}/commits/"*) echo tagsha ;;',
    '  "api repos/{owner}/{repo}/releases/latest") if [ -s "$LOG" ]; then echo "$AFTER"; else echo "$LATEST"; fi ;;',
    '  "release create") echo create >> "$LOG" ;;',
    '  "release view") echo "$DRAFT" ;;',
    '  "release edit") echo edit >> "$LOG" ;;',
    '  *) exit 1 ;;',
    "esac", "",
  ].join("\n"), {mode:0o700});
  for (const mode of ["ok","stale","wrong","missing","same","manual","newer"]) {
    const log = join(dir, "log");
    writeFileSync(log, "");
    const env = { PATH:dir, LOG:log, MAIN_SHA:mode === "stale" ? "other" : "tagsha",
      GITHUB_SHA:"tagsha", GITHUB_REF:"refs/tags/" + tag, GITHUB_REPOSITORY:"lshaofan/FolderWeave",
      GITHUB_EVENT_NAME: mode === "manual" ? "workflow_dispatch" : "push",
      LATEST: JSON.stringify({tag_name:mode === "same" ? tag : "v0.1.2"}),
      AFTER: JSON.stringify({tag_name:mode === "newer" ? "v99.0.0" : "v0.1.2"}),
      DRAFT: JSON.stringify({isDraft:true,isPrerelease:false,assets:mode === "missing" ? [] :
        mode === "wrong" ? assets.map(a => ({...a,digest:"bad"})) : assets}) };
    const run = arg => spawnSync(process.execPath, ["scripts/publish-stable.mjs", arg], {cwd:dir,env,encoding:"utf8"});
    assert.equal(run("--check-ref").status === 0, !["stale","manual"].includes(mode));
    const result = run(pkg);
    assert.equal(result.status === 0, mode === "ok", mode + result.stderr);
    assert.equal(readFileSync(log, "utf8"), mode === "ok" ? "create\nedit\n" : ["wrong","missing","newer"].includes(mode) ? "create\n" : "");
  }
});
