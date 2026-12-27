import test from "node:test";
import assert from "node:assert/strict";
import { requireReviewedCompiler, compareInputs, currentInputs, validateInputs, compareNotices, compiler, reviewed } from "../scripts/legal-policy.mjs";
import { readFileSync } from "node:fs";
import { join } from "node:path";

test("锁文件、图标、授权、工具链变动必须触发人工复核", () => {
  validateInputs();
  const before = currentInputs();
  for (const key of ["Cargo.lock", "pnpm-lock.yaml", "desktop/src-tauri/icons/icon.icns",
    "resources/legal/rust/gimli-MIT.txt", "resources/macos/dmg-background.png", "NOTICE", "LICENSE"]) {
    assert.ok(before.files[key]);
    assert.throws(() => compareInputs({ ...before, files: { ...before.files, [key]: "changed" } }, before), /审核/);
  }
  const added = { ...before, files: { ...before.files, "new.png": "new" } };
  assert.throws(() => compareInputs(added, before), /审核/);
  assert.throws(() => compareInputs(before, added), /审核/);
  assert.throws(() => compareInputs({ ...before, compiler: { ...compiler, commit: "wrong" } }, before), /工具链/);
  const notice = readFileSync(join(reviewed, "THIRD-PARTY-NOTICES.txt"), "utf8");
  compareNotices(notice);
  assert.throws(() => compareNotices(notice.slice(1)), /关于页/);
});

test("受审候选在交给签名步骤前核对完整包，并固定 Rust 版本", () => {
  const workflow = readFileSync(new URL("../.github/workflows/release.yml", import.meta.url), "utf8");
  const job = workflow.split("\n  signed-arm64:\n")[1].split("\n  build-macos:")[0];
  assert.match(job, /rustup toolchain install "\$version"/);
  assert.match(job, /inputs.json'\).compiler.commit/);
  assert.match(job, /RUSTUP_TOOLCHAIN=\$version/);
  const steps = ["FOLDERWEAVE_BETA_LEGAL_TEST_DIR", "tauri build", "scripts/beta-legal.mjs", "scripts/check-legal-bundle.mjs", "scripts/sign-notarize-macos.mjs"];
  let position = -1;
  for (const step of steps) {
    assert.ok(job.indexOf(step) > position, step);
    position = job.indexOf(step);
  }
  assert.doesNotMatch(job, /--propose/);
  const regular = workflow.split("\n  build-macos:\n")[1].split("\n  build-windows:")[0];
  assert.match(regular, /if: matrix.arch == 'arm64'[\s\S]*scripts\/beta-legal.mjs[\s\S]*scripts\/check-legal-bundle.mjs[\s\S]*scripts\/sign-notarize-macos.mjs/);
});

test("实际程序出现未登记的 Rust 来源、缺失前端资产或编译器变化时阻断签名", async () => {
  const { inspectEmbedded } = await import("../scripts/check-legal-bundle.mjs");
  const binary = Buffer.from(compiler.commit + "/sample-1.0.0/src/lib.rs\0assets/app.js");
  const sbom = { components: [{ name: "sample", version: "1.0.0" }] };
  assert.deepEqual(inspectEmbedded(binary, ["app.js"], sbom), { observed: 1, assets: 1 });
  assert.throws(() => inspectEmbedded(binary, ["missing.js"], sbom), /资源/);
  assert.throws(() => inspectEmbedded(binary, ["app.js"], { components: [] }), /SBOM/);
  assert.throws(() => inspectEmbedded(binary.subarray(1), ["app.js"], sbom), /编译器/);
});

test("本机发布候选拒绝同版本不同修订、旧工具链及缺失版本", () => {
  const id = "commit-hash: " + compiler.commit + "\nrelease: " + compiler.version;
  requireReviewedCompiler(id);
  for (const bad of ["", id.replace(compiler.commit, "abc"), id.replace(compiler.version, "1.100.1")])
    assert.throws(() => requireReviewedCompiler(bad), /RUSTUP_TOOLCHAIN/);
});

test("关于页的编译产物必须导出完整原文，拒绝替换、截断与动态代码", async () => {
  const { verifyNoticeChunk } = await import("../scripts/check-legal-bundle.mjs");
  const source = readFileSync(join(reviewed, "THIRD-PARTY-NOTICES.txt"), "utf8");
  const chunk = text => "const e=" + JSON.stringify(text) + ";export{e as default};";
  await verifyNoticeChunk(chunk(source));
  await assert.rejects(verifyNoticeChunk(chunk(source.slice(1))), /关于页/);
  await assert.rejects(verifyNoticeChunk(chunk(source).replace(/export{e as default};$/, "export{z as default};")), /静态/);
  await assert.rejects(verifyNoticeChunk(chunk(source).replace(/};$/, "} from './other.js';")), /静态/);
  await assert.rejects(verifyNoticeChunk(chunk(source).replace(/;export\{e as default};$/, ",x=fn();export{e as default};")), /静态/);
  await assert.rejects(verifyNoticeChunk("const e=fn();export{e as default};"), /静态/);
});

test("分发仅允许应用资源，拒绝 SDK、绑定源码及多余动态库", async () => {
  const { checkDistributionPath } = await import("../scripts/check-legal-bundle.mjs");
  for (const name of ["Resources/en.lproj/InfoPlist.strings", "MacOS/folderweave", "Resources/Legal/LICENSE"])
    checkDistributionPath(name);
  for (const name of ["Resources/MacOSX.sdk/foo.h", "Resources/Legal/objc2.rs", "Frameworks/Other.dylib", "Resources/Legal/sources/objc2-1.0.crate"])
    assert.throws(() => checkDistributionPath(name), /分发/);
});
