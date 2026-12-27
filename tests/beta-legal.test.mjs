import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { verifyBetaSources } from "../scripts/installer-macos.mjs";
import { existsSync, writeFileSync, mkdtempSync, mkdirSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
const script = join(root, "scripts", "beta-legal.mjs");

test("Beta Legal 生成离线依赖清单、真实声明和精确 MPL 源码", {
  skip: !process.env.FOLDERWEAVE_BETA_LEGAL_TEST_DIR,
}, async () => {
  const trial = process.env.FOLDERWEAVE_BETA_LEGAL_TEST_DIR;
  mkdirSync(trial, { recursive: true });
  const output = join(mkdtempSync(join(trial, "test-")), "Legal");
  const run = () => spawnSync(process.execPath, [script, output], { cwd: root, encoding: "utf8" });
  const result = run();
  assert.equal(result.status, 0, result.stderr);
  assert.deepEqual(readdirSync(output).sort(), [
    "LICENSE", "NOTICE", "THIRD-PARTY-NOTICES.txt", "sbom.json", "sources",
  ]);
  assert.deepEqual(readFileSync(join(output, "LICENSE")), readFileSync(join(root, "LICENSE")));
  assert.deepEqual(readFileSync(join(output, "NOTICE")), readFileSync(join(root, "NOTICE")));
  const sbomText = readFileSync(join(output, "sbom.json"), "utf8");
  const sbom = JSON.parse(sbomText);
  assert.equal(sbom.metadata.component.version, JSON.parse(readFileSync(join(root, "package.json"))).version);
  const byName = new Map(sbom.components.map((component) => [component.name, component]));
  for (const name of ["@tauri-apps/api", "lucide-react", "react", "react-dom", "scheduler", "ring", "zopfli", "libsqlite3-sys", "pinyin-data", "SQLite"]) {
    assert.ok(byName.has(name), name);
  }
  for (const [name, version] of [["rust-std", "1.101.0"], ["addr2line", "0.27.1"], ["gimli", "0.34.0"],
    ["hashbrown", "0.17.1"], ["rustc-demangle", "0.1.28"]]) {
    const entry = sbom.components.find(c => c.name === name && c.version === version);
    assert.ok(entry, name);
    assert.equal(entry.licenses[0].expression, "MIT");
    assert.ok(entry.properties.some(p => p.value.includes("Rust standard library")));
  }
  const vite = byName.get("vite");
  assert.equal(vite.version, "7.3.8");
  assert.deepEqual(vite.licenses, [{ expression: "MIT" }]);
  assert.ok(vite.properties.some(({ value }) => value === "runtime fragment: vite/modulepreload-polyfill"));
  const objc2Licenses = sbom.components.filter(component =>
    component.externalReferences?.some(({ type, url }) =>
      type === "license" && /^https:\/\/github\.com\/madsmtm\/objc2\/blob\/[0-9a-f]{40}\/LICENSE\.md$/.test(url)));
  assert.equal(objc2Licenses.length, 13);
  assert.ok(byName.get("objc2").externalReferences.some(({ url }) =>
    url === "https://github.com/madsmtm/objc2/blob/d7d2fa23ceaa5e6096c923b081040e5d81b3b9df/LICENSE.md"));
  assert.ok(byName.get("objc2-encode").externalReferences.some(({ url }) =>
    url === "https://github.com/madsmtm/objc2/blob/8d214f5477365ffcbcbb7de058c86ed9a518efb7/LICENSE.md"));
  const archiveNames = readdirSync(join(output, "sources"));
  assert.equal(archiveNames.length, 5);
  const cargoLock = readFileSync(join(root, "Cargo.lock"), "utf8");
  for (const name of ["option-ext", "cssparser", "cssparser-macros", "dtoa-short", "selectors"]) {
    const { version, hashes } = byName.get(name);
    const archive = name + "-" + version + ".crate";
    assert.ok(archiveNames.includes(archive), archive);
    const digest = createHash("sha256").update(readFileSync(join(output, "sources", archive))).digest("hex");
    assert.deepEqual(hashes, [{ alg: "SHA-256", content: digest }]);
    assert.ok(cargoLock.includes(`name = "${name}"\nversion = "${version}"\nsource = "registry+https://github.com/rust-lang/crates.io-index"\nchecksum = "${digest}"`));
  }
  const notices = readFileSync(join(output, "THIRD-PARTY-NOTICES.txt"), "utf8");
  const viteLicense = readFileSync(join(root, "desktop", "node_modules", "vite", "LICENSE.md"), "utf8")
    .split("\n# Licenses of bundled dependencies")[0].trimEnd();
  assert.ok(notices.includes(viteLicense));
  assert.ok(notices.includes("Runtime fragment: vite/modulepreload-polyfill"));
  assert.doesNotMatch(notices, /src\/copying\.rs → notice-/);
  for (const component of objc2Licenses) {
    assert.ok(notices.includes(component.externalReferences.find(({ type }) => type === "license").url));
  }
  const objc2License = readFileSync(join(root, "resources", "legal", "objc2", "LICENSE.md"), "utf8");
  assert.ok(notices.includes(objc2License));
  for (const marker of ["Copyright (c) 2014 Alex Crichton", "Copyright (c) The Rust Project Contributors",
      "GBK_PUA.txt", "kanji.txt", "dmg-background.png", "kMandarin_8105.txt", "Rust standard library"]) {
    assert.ok(notices.includes(marker), marker);
  }
  assert.equal(notices, readFileSync(join(root, "resources/legal/reviewed/THIRD-PARTY-NOTICES.txt"), "utf8"));
  assert.equal(notices.split(objc2License).length, 2);
  const pinyinResource = join(root, "resources", "legal", "pinyin-data", "NOTICE.txt");
  assert.ok(existsSync(pinyinResource));
  assert.match(notices, /pinyin-data inputs: .*Unihan/);
  {
    const pinyinNotice = readFileSync(pinyinResource, "utf8");
    assert.ok(notices.includes(pinyinNotice));
    assert.ok(notices.includes("Unihan 16.0.0"));
    assert.ok(notices.includes(readFileSync(join(root, "resources/legal/pinyin-data/UNICODE-LICENSE.txt"), "utf8")));
    assert.ok(notices.includes("https://github.com/servo/stylo/blob/34d25f741765a0bdb894f8271852e633299352d8/selectors/lib.rs"));
    const license = pinyinNotice.match(/^SPDX-License-Identifier:[ \t]+([A-Za-z0-9.-]+)$/m)?.[1];
    assert.deepEqual(byName.get("pinyin-data").licenses, [{ expression: license }]);
    assert.deepEqual(byName.get("pinyin-data").hashes, [{ alg: "SHA-256",
      content: pinyinNotice.match(/^Data SHA-256: ([0-9a-f]{64})$/m)?.[1] }]);
    assert.doesNotMatch(notices, /^- generic\/pinyin-data@/m);
    assert.match(notices, /cargo\/pinyin@0\.11\.0\/LICENSE/);
  }
  for (const phrase of ["LICENSE-BoringSSL", "LICENSE-other-bits", "UNICODE LICENSE V3", "Mozilla Public License Version 2.0", "Copyright 2011 Google Inc.", "SQLite", "pinyin-data", "Evidence gaps"]) {
    assert.ok(notices.includes(phrase), phrase);
  }
  assert.doesNotMatch(notices + sbomText, /\/Users\/|\/home\/|\/private\/var\/|file:\/\/|[A-Za-z]:\\\\Users\\\\/);
  const repeated = run();
  assert.notEqual(repeated.status, 0);
  assert.match(repeated.stderr, /已存在/);
  assert.equal(readFileSync(join(output, "sbom.json"), "utf8"), sbomText);
  verifyBetaSources(output, sbom.metadata.component.version);
  const { verifyBundle } = await import("../scripts/legal-policy.mjs");
  for (const file of ["sbom.json", "THIRD-PARTY-NOTICES.txt", "NOTICE", "LICENSE"]) {
    const path = join(output, file);
    const bytes = readFileSync(path);
    writeFileSync(path, Buffer.concat([bytes, Buffer.from("x")]));
    assert.throws(() => verifyBundle(output), /声明|SBOM/);
    writeFileSync(path, bytes);
  }
  verifyBundle(output);
  const source = join(output, "sources", readdirSync(join(output, "sources"))[0]);
  const tampered = readFileSync(source);
  tampered[0] ^= 1;
  writeFileSync(source, tampered);
  assert.throws(() => verifyBetaSources(output, sbom.metadata.component.version), /摘要/);
  writeFileSync(source, "");
  assert.throws(() => verifyBetaSources(output, sbom.metadata.component.version), /为空/);
});
