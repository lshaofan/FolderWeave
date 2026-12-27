import { standardLibrary, compiler, validateInputs, currentInputs, compareNotices, verifyBundle } from "./legal-policy.mjs";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, lstatSync, mkdirSync, readdirSync, readFileSync, realpathSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
const release = JSON.parse(readFileSync(join(root, "package.json"), "utf8")).version;
const target = "aarch64-apple-darwin";
const mplCrates = ["cssparser", "cssparser-macros", "dtoa-short", "option-ext", "selectors"];
// 这五个固定发布修订的 LICENSE.md 已从同一上游逐字节核对，内容相同。
const objc2LicenseRevisions = new Set([
  "7b1abfd750a2cacaea71d6a56ecfb83cb7de560b",
  "8852b424193ca41602281b3d7540d7c8ed51e49a",
  "8d214f5477365ffcbcbb7de058c86ed9a518efb7",
  "b4167b582b2f75f9a1be75495c41b765344fd03c",
  "d7d2fa23ceaa5e6096c923b081040e5d81b3b9df",
]);
const objc2LicenseDigest = "7f976f7e9cb2d87df7230606feb932c3f21ac0e664045a775b600046ff850c54";
const cargoFeatures = ["--features", "folderweave/custom-protocol"];
const localPath = /(?:\/(?:Users|home|private\/var)\/|file:\/\/|[A-Z]:\\Users\\)/i;
const legalFile = /^(?:licen[cs]e|copying|copyright|notice|unlicense|authors|third[-_]party(?:[-_]notices)?)(?:[._-].*)?$/i;
const sourceFile = /\.(?:rs|c|cc|cpp|h|s|S|asm|go|js|mjs|cjs|ts|java|py|pl|txt|md|toml)$/;
const codeFile = /\.(?:rs|c|cc|cpp|h|s|S|asm|go|js|mjs|cjs|ts|java|py|pl)$/;
const compare = (a, b) => a < b ? -1 : Number(a > b);

function requireEvidence(condition, message) {
  if (!condition) throw new Error(message);
}

function sha256(data) {
  return createHash("sha256").update(data).digest("hex");
}

function cargo(args) {
  return execFileSync("cargo", args, {
    cwd: root,
    env: { ...process.env, CARGO_NET_OFFLINE: "true" },
    encoding: "utf8",
    maxBuffer: 16 * 1024 * 1024,
  });
}

function cargoLockEntries(source) {
  const packages = new Map();
  for (const entry of source.split(/^\[\[package\]\]$/m).slice(1)) {
    const fields = Object.fromEntries(Array.from(entry.matchAll(/^(name|version|source|checksum) = "([^"\n]+)"$/gm), match => match.slice(1)));
    packages.set(`${fields.name}@${fields.version}|${fields.source ?? ""}`, fields.checksum);
  }
  return packages;
}

function rustComponents(lock) {
  const metadata = JSON.parse(cargo(["metadata", "--locked", "--offline", "--format-version", "1", "--filter-platform", target, ...cargoFeatures]));
  const tree = cargo(["tree", "--locked", "--offline", "-p", "folderweave", "--target", target, ...cargoFeatures,
    "-e", "normal,build", "--prefix", "none", "--format", "{p}\t{f}"]);
  const closure = new Map();
  for (const line of tree.trimEnd().split("\n")) {
    const match = /^([\w-]+) v([^\s]+).*?\t(.*?)(?: \(\*\))?$/.exec(line);
    requireEvidence(match, "无法读取 Cargo 发布依赖树");
    const key = `${match[1]}@${match[2]}`;
    const features = closure.get(key) ?? new Set();
    for (const feature of match[3].split(",").filter(Boolean)) features.add(feature);
    closure.set(key, features);
  }

  const components = [];
  for (const [key, features] of closure) {
    const candidates = metadata.packages.filter((pkg) => key === `${pkg.name}@${pkg.version}`);
    requireEvidence(candidates.length === 1, `Cargo 发布依赖来源不明确：${key}`);
    const pkg = candidates[0];
    const { name, version, source, license, repository } = pkg;
    requireEvidence(license, `Cargo 依赖未声明许可证：${key}`);
    if (!source) {
      requireEvidence(metadata.workspace_members.includes(pkg.id) && version === release, `未经核对的本地 Cargo 依赖：${key}`);
      if (name === "folderweave") continue;
    }
    const checksum = lock.get(`${key}|${source ?? ""}`);
    requireEvidence(!source || /^[0-9a-f]{64}$/.test(checksum), `Cargo.lock 缺少 SHA-256：${key}`);
    components.push({ ecosystem: "cargo", name, version, license, repository, checksum, features,
      directory: dirname(pkg.manifest_path), licenseFile: pkg.license_file, internal: !source });
  }
  return components;
}

// 读取 pnpm v9 生成的映射，按缩进限定作用域。遇到不认识的引用格式时，由锁文件检查拒绝。
function lockSection(contents, indent, key) {
  const prefix = " ".repeat(indent);
  const lines = contents.split("\n");
  const start = lines.findIndex((line) => line.slice(0, indent) === prefix
    && [key + ":", "'" + key + "':"].some((header) => line.slice(indent).startsWith(header)));
  if (start < 0) return undefined;
  const body = [];
  for (const line of lines.slice(start + 1)) {
    if (line.trim() && line.search(/\S/) <= indent) break;
    body.push(line);
  }
  return body.join("\n");
}

function dependencyDirectory(from, name) {
  for (let dir = from; dir.startsWith(root); dir = dirname(dir)) {
    const modules = dir.endsWith(sep + "node_modules") ? dir : join(dir, "node_modules");
    const manifest = join(modules, name, "package.json");
    if (existsSync(manifest)) {
      const located = dirname(realpathSync(manifest));
      requireEvidence(located.startsWith(join(root, "node_modules", ".pnpm") + sep), `npm 依赖不在本地 pnpm 仓库：${name}`);
      return located;
    }
  }
  throw new Error(`本地 npm 依赖缺失：${name}`);
}

function npmComponents(contents) {
  requireEvidence(/^lockfileVersion: '9\.0'$/m.test(contents), "需要 pnpm v9 锁文件");
  const desktop = join(root, "desktop");
  const manifest = JSON.parse(readFileSync(join(desktop, "package.json"), "utf8"));
  requireEvidence(manifest.version === release, "前端版本与 Beta 发布版本不一致");
  const packages = lockSection(contents, 0, "packages");
  const snapshots = lockSection(contents, 0, "snapshots");
  const importers = lockSection(contents, 0, "importers");
  const desktopImporter = lockSection(importers, 2, "desktop");
  const dependencies = lockSection(desktopImporter, 4, "dependencies");
  const components = new Map();

  function visit(name, from, lockedRef, runtimeFragment) {
    requireEvidence(/^(?:@[\w.-]+\/)?[\w.-]+$/.test(name) && /^[\w.()+@/-]+$/.test(lockedRef ?? ""),
      `前端依赖锁文件引用不受支持：${name}`);
    const directory = dependencyDirectory(from, name);
    const pkg = JSON.parse(readFileSync(join(directory, "package.json"), "utf8"));
    const key = `${name}@${pkg.version}`;
    const lockPackage = lockSection(packages, 2, key);
    const integrity = lockPackage?.match(/^    resolution: \{integrity: sha512-([A-Za-z0-9+/]+={0,2})\}$/m)?.[1];
    requireEvidence(pkg.name === name && pkg.version === lockedRef.split("(")[0] && pkg.license && integrity,
      `前端依赖版本、许可或锁文件完整性记录不匹配：${name}`);
    const snapshot = lockSection(snapshots, 2, `${name}@${lockedRef}`);
    requireEvidence(snapshot !== undefined, `前端依赖缺少 pnpm snapshot：${key}`);
    if (components.has(key)) return;
    components.set(key, { ecosystem: "npm", name, version: pkg.version, license: pkg.license, directory,
      repository: pkg.repository?.url ?? pkg.repository, integrity, runtimeFragment });
    if (runtimeFragment) return;
    const snapshotDependencies = lockSection(snapshot, 4, "dependencies") ?? "";
    requireEvidence(!Object.keys(pkg.optionalDependencies ?? {}).length && lockSection(snapshot, 4, "optionalDependencies") === undefined,
      `前端新增可选依赖，需核对目标平台：${key}`);
    for (const dep of Object.keys({ ...pkg.dependencies, ...pkg.peerDependencies })) {
      const lines = snapshotDependencies.split("\n").filter(line => [`      ${dep}:`, `      '${dep}':`].some(prefix => line.startsWith(prefix)));
      requireEvidence(lines.length === 1, `前端依赖缺少传递锁定版本：${key} → ${dep}`);
      visit(dep, directory, lines[0].slice(lines[0].indexOf(":") + 1).trim().replace(/^'|'$/g, ""));
    }
  }

  for (const name of Object.keys(manifest.dependencies).sort(compare)) {
    const entry = lockSection(dependencies, 6, name);
    const specifier = entry?.match(/^        specifier: (\S+)$/m)?.[1];
    const locked = entry?.match(/^        version: (\S+)$/m)?.[1];
    requireEvidence(specifier === manifest.dependencies[name], `前端声明的版本范围与 pnpm 锁文件不匹配：${name}`);
    visit(name, desktop, locked);
  }
  const viteEntry = lockSection(lockSection(desktopImporter, 4, "devDependencies"), 6, "vite");
  requireEvidence(viteEntry?.match(/^        specifier: (\S+)$/m)?.[1] === manifest.devDependencies.vite,
    "Vite 声明的版本范围与 pnpm 锁文件不匹配");
  visit("vite", desktop, viteEntry?.match(/^        version: (\S+)$/m)?.[1], "vite/modulepreload-polyfill");
  return [...components.values()];
}

function packageFiles(directory) {
  const files = [];
  for (const entry of readdirSync(directory, { recursive: true, withFileTypes: true })) {
    if (!entry.isFile()) continue;
    const absolute = join(entry.parentPath, entry.name);
    const path = relative(directory, absolute);
    if (path.split(sep).some(part => part === "node_modules" || part === ".git")) continue;
    files.push(path);
  }
  return files.sort(compare);
}

function extractSourceNotices(contents) {
  const headers = new Set();
  for (const match of contents.matchAll(/^(?:[ \t]*(?:\/\/[!/]*|\/\*+|\*+|#|;|--|@license)[ \t]*)?(?:copyright\b|\(c\)\s+\d|©|SPDX-(?:FileCopyrightText|License-Identifier):|Licensed under\b|This Source Code Form\b).*$/gim)) {
    const line = match[0].trim().replace(/^(?:\/\/[!/]*|\/\*+|\*+|#|;|--|@license)[ \t]*/, "").replace(/\s*\*\/$/, "");
    if (line.length <= 500 && !localPath.test(line)) headers.add(line);
  }
  return [...headers];
}

function collectNotices(component) {
  const documents = new Map();
  const sourceNotices = new Map();
  for (const path of packageFiles(component.directory)) {
    // SQLCipher 的 bundled-sqlcipher 特性未启用。SQLite 单独记录实际使用的 amalgamation。
    if (component.name === "libsqlite3-sys" && /^(sqlite3|sqlcipher)\//.test(path)) continue;
    const absolute = join(component.directory, path);
    if ((legalFile.test(path.split(sep).at(-1)) && !codeFile.test(path)) || path === component.licenseFile) {
      const content = readFileSync(absolute, "utf8").trimEnd();
      requireEvidence(!localPath.test(content), `许可文本包含本机路径：${component.name}/${path}`);
      if (content) documents.set(path, content);
    } else if (sourceFile.test(path) && statSync(absolute).size < 1024 * 1024) {
      for (const line of extractSourceNotices(readFileSync(absolute, "utf8"))) {
        if (!sourceNotices.has(line)) sourceNotices.set(line, path);
      }
    }
  }
  if (component.licenseFile) {
    requireEvidence(documents.has(component.licenseFile), `声明的许可证文件缺失：${component.name}`);
  }
  return { documents, sourceNotices };
}

function viteRuntimeNotices(component) {
  const origin = "dist/node/chunks/config.js";
  const distributedSource = readFileSync(join(component.directory, origin), "utf8");
  const coreLicense = readFileSync(join(component.directory, "LICENSE.md"), "utf8")
    .match(/^# Vite core license\n[\s\S]+?(?=\n# Licenses of bundled dependencies)/)?.[0].trimEnd();
  requireEvidence(component.license === "MIT" && coreLicense?.includes("MIT License")
    && distributedSource.includes('const modulePreloadPolyfillId = "vite/modulepreload-polyfill"'),
    "Vite 运行时片段或 MIT 原文已变更，需重新核对");
  return { documents: new Map([["LICENSE.md (Vite core license)", coreLicense]]),
    sourceNotices: new Map([["Vite injects the modulepreload polyfill into the built frontend.", origin]]) };
}

function includeObjc2License(component) {
  const vcs = JSON.parse(readFileSync(join(component.directory, ".cargo_vcs_info.json"), "utf8"));
  const revision = vcs.git?.sha1;
  requireEvidence(objc2LicenseRevisions.has(revision) && vcs.git?.dirty !== true,
    `objc2 发布修订未核对上游许可：${component.name}`);
  const document = readFileSync(join(root, "resources", "legal", "objc2", "LICENSE.md"));
  requireEvidence(sha256(document) === objc2LicenseDigest, "objc2 上游许可文件与已核对的 SHA-256 不符");
  component.upstreamLicense = `${component.repository}/blob/${revision}/LICENSE.md`;
  component.documents.set("LICENSE.md", document.toString("utf8"));
  component.documents.set("ATTRIBUTION.txt", readFileSync(join(root, "resources/legal/objc2/ATTRIBUTION.txt"), "utf8"));
}

function includeCompanionNotices(rust) {
  // 这两个发布包省略了同一上游仓库内的顶层许可文件。
  const companions = [
    ["alloc-stdlib", "alloc-no-stdlib", ["LICENSE"]],
    ["tauri-plugin", "tauri", ["LICENSE-APACHE-2.0", "LICENSE-MIT"]],
  ];
  for (const [name, donorName, files] of companions) {
    const component = rust.find(item => item.name === name);
    const donor = rust.find(item => item.name === donorName);
    requireEvidence(component && donor && component.repository === donor.repository && component.license === donor.license,
      `同仓库许可来源已变更：${name}`);
    for (const file of files) {
      const text = donor.documents.get(file);
      requireEvidence(text, `同仓库许可文本缺失：${donorName}/${file}`);
      component.documents.set(`same upstream repository — ${donor.name}@${donor.version}/${file}`, text);
    }
  }
}

function addBundledComponents(rust) {
  const sqlite = rust.find(component => component.name === "libsqlite3-sys");
  requireEvidence(sqlite.features.has("bundled") && !sqlite.features.has("bundled-sqlcipher"),
    "SQLite 发布特性发生变化，需重新核对内置实现");
  const sqliteHeader = readFileSync(join(sqlite.directory, "sqlite3", "sqlite3.c"), "utf8");
  const sqliteVersion = sqliteHeader.match(/^\*\* version (\d+\.\d+\.\d+)\./m)?.[1];
  const sqliteLicense = sqliteHeader.match(/^\*\* The author disclaims copyright to this source code\.[\s\S]*?(?=\n\*{3,})/m)?.[0];
  requireEvidence(sqliteVersion && sqliteLicense, "SQLite 内置源码缺少版本或公有领域声明");
  const pinyin = rust.find(component => component.name === "pinyin");
  const pinyinData = readFileSync(join(pinyin.directory, "pinyin-data", "pinyin.txt"));
  const pinyinHeader = pinyinData.toString("utf8").match(/^# version: ([\d.]+)\n# source: (https:\/\/github\.com\/mozillazg\/pinyin-data)\n/);
  requireEvidence(pinyinHeader, "pinyin-data 内置数据缺少上游版本及来源声明");
  const pinyinDigest = sha256(pinyinData);
  const pinyinLegal = [...pinyin.documents].filter(([path]) => path.startsWith("pinyin-data/") && legalFile.test(path.split("/").at(-1)));
  const pinyinNotice = join(root, "resources", "legal", "pinyin-data", "NOTICE.txt");
  let pinyinLicense;
  requireEvidence(existsSync(pinyinNotice), "缺少已核对的 pinyin-data 许可原文");
  {
    const notice = readFileSync(pinyinNotice, "utf8");
    requireEvidence(notice.includes(pinyinHeader[1]) && notice.includes(pinyinHeader[2]),
      "本地 pinyin-data 声明未对应内置数据的版本与上游");
    pinyinLicense = notice.match(/^SPDX-License-Identifier:[ \t]+([A-Za-z0-9.-]+)$/m)?.[1];
    const declaredDataDigest = notice.match(/^Data SHA-256: ([0-9a-f]{64})$/m)?.[1];
    const declaredLicenseDigest = notice.match(/^LICENSE SHA-256: ([0-9a-f]{64})$/m)?.[1];
    const licenseBoundary = notice.indexOf("\n\n");
    requireEvidence(pinyinDigest === declaredDataDigest, "本地 pinyin-data 数据摘要与已核对的上游摘要不符");
    requireEvidence(pinyinLicense && licenseBoundary >= 0 && sha256(notice.slice(licenseBoundary + 2)) === declaredLicenseDigest,
      "pinyin-data 许可原文或 SHA-256 证据不完整");
    pinyinLegal.push(["NOTICE.txt (verified upstream evidence)", notice]);
    pinyinLegal.push(["SOURCES.txt", readFileSync(join(root, "resources/legal/pinyin-data/SOURCES.txt"), "utf8")]);
    const unicode = readFileSync(join(root, "resources/legal/pinyin-data/UNICODE-LICENSE.txt"), "utf8");
    requireEvidence(pinyinHeader[1] === "0.15.0" && sha256(unicode) === "e7a93b009565cfce55919a381437ac4db883e9da2126fa28b91d12732bc53d96",
      "需重新核对拼音数据与 Unicode 许可来源");
    pinyinLegal.push(["Unihan 16.0.0 (https://www.unicode.org/license.txt)", unicode]);
  }

  return [
    { ecosystem: "generic", name: "SQLite", version: sqliteVersion, license: "LicenseRef-Public-Domain", containedBy: sqlite.name,
      repository: "https://www.sqlite.org/copyright.html", checksum: sha256(sqliteHeader),
      documents: new Map([[`libsqlite3-sys@${sqlite.version}/sqlite3/sqlite3.c`, sqliteLicense]]), sourceNotices: new Map() },
    { ecosystem: "generic", name: "pinyin-data", version: pinyinHeader[1], license: pinyinLicense, containedBy: pinyin.name,
      repository: pinyinHeader[2], checksum: pinyinDigest,
      documents: new Map(pinyinLegal), sourceNotices: new Map([[pinyinHeader[0].trimEnd(), `pinyin@${pinyin.version}/pinyin-data/pinyin.txt`]]) },
  ];
}

function mplSources(rust) {
  const covered = rust.filter((component) => /\bMPL-2\.0\b/.test(component.license));
  requireEvidence(JSON.stringify(covered.map((component) => component.name).sort(compare)) === JSON.stringify(mplCrates),
    "MPL 组件集合已变更，需重新核对源码交付范围");
  return new Map(covered.map((component) => {
    const registrySource = dirname(component.directory);
    const archive = `${component.name}-${component.version}.crate`;
    const path = join(registrySource, "..", "..", "cache", registrySource.split(sep).at(-1), archive);
    requireEvidence(existsSync(path), `缺少本地归档：${archive}`);
    const data = readFileSync(path);
    requireEvidence(sha256(data) === component.checksum, `MPL 源码归档 SHA-256 与 Cargo.lock 不符：${archive}`);
    component.sourceArchive = `sources/${archive}`;
    return [archive, data];
  }));
}

function bomComponent(component) {
  const name = component.name.split("/").map(encodeURIComponent).join("/");
  const ref = `pkg:${component.ecosystem}/${name}@${component.version}`;
  const row = { type: "library", "bom-ref": ref, purl: ref, name: component.name, version: component.version };
  if (component.license) row.licenses = [{ expression: component.license.replace(/\s*\/\s*/g, " OR ") }];
  if (component.checksum) row.hashes = [{ alg: "SHA-256", content: component.checksum }];
  if (component.repository) row.externalReferences = [{ type: "website", url: component.repository.replace(/^git\+/, "") }];
  if (component.upstreamLicense) row.externalReferences.push({ type: "license", url: component.upstreamLicense });
  row.properties = [{ name: "folderweave:inventory-scope", value: component.standardLibrary ? "Rust standard library" : component.ecosystem === "cargo"
    ? "normal and build dependency closure" : component.runtimeFragment ? `runtime fragment: ${component.runtimeFragment}`
      : component.ecosystem === "npm" ? "production dependency closure" : "embedded source or data" }];
  if (component.integrity) row.properties.push({ name: "folderweave:pnpm-lock-integrity", value: `sha512-${component.integrity}` });
  if (component.sourceArchive) row.properties.push({ name: "folderweave:source-archive", value: component.sourceArchive });
  if (component.containedBy) row.properties.push({ name: "folderweave:contained-by", value: component.containedBy });
  return row;
}

function writeLegal(output, propose) {
  requireEvidence(!lstatSync(output, { throwIfNoEntry: false }), "Legal 输出路径已存在，须指定新目录");
  const read = (path) => readFileSync(join(root, path));
  if (!propose) validateInputs();
  const cargoLock = read("Cargo.lock");
  const pnpmLock = read("pnpm-lock.yaml");
  const rust = rustComponents(cargoLockEntries(cargoLock.toString("utf8")));
  const npm = npmComponents(pnpmLock.toString("utf8"));
  const archives = mplSources(rust);
  for (const component of [...rust, ...npm]) {
    if (component.internal) {
      Object.assign(component, { documents: new Map(), sourceNotices: new Map() });
    } else {
      Object.assign(component, component.runtimeFragment ? viteRuntimeNotices(component) : collectNotices(component));
    }
    if (component.repository === "https://github.com/madsmtm/objc2"
      && !component.documents.has("LICENSE.md") && !component.documents.has("LICENSE.txt")) {
      includeObjc2License(component);
    }
  }
  const selectors = rust.find(component => component.name === "selectors");
  const revision = "34d25f741765a0bdb894f8271852e633299352d8";
  const vcs = JSON.parse(readFileSync(join(selectors.directory, ".cargo_vcs_info.json"), "utf8"));
  requireEvidence(selectors.version === "0.41.0" && vcs.git?.sha1 === revision && !vcs.git.dirty &&
    vcs.path_in_vcs === "selectors" && readFileSync(join(selectors.directory, "lib.rs"), "utf8").slice(0, 300).includes("https://mozilla.org/MPL/2.0/"),
    "selectors 的源码许可或修订已变化");
  selectors.upstreamLicense = `https://github.com/servo/stylo/blob/${revision}/selectors/lib.rs`;
  includeCompanionNotices(rust);
  const toolchain = standardLibrary(cargoLockEntries(read("resources/legal/rust/library-Cargo.lock.txt").toString("utf8")));
  const components = [...rust, ...npm, ...toolchain, ...addBundledComponents(rust)].sort((a, b) =>
    compare(`${a.ecosystem}/${a.name}@${a.version}`, `${b.ecosystem}/${b.name}@${b.version}`));
  const mplText = rust.find(component => component.name === "cssparser").documents.get("LICENSE");
  requireEvidence(mplText?.startsWith("Mozilla Public License Version 2.0"), "缺少 MPL-2.0 正文");
  const gaps = [{ subject: "pinyin-data inputs", evidence: "The upstream MIT declaration is included. Unicode License v3 is supplied for the Unihan 16.0.0 inputs. Additional attribution for the other merged input tables remains under review. See pinyin-data/NOTICE.txt reproduced in these notices." },
    { subject: "inventory", evidence: "Cargo normal/build and npm production closures are resolved inputs. The Vite modulepreload polyfill is listed as a runtime fragment. The final Mach-O and bundled frontend were not inspected by this generator." }];
  if (rust.some(component => component.upstreamLicense && component.repository === "https://github.com/madsmtm/objc2")) {
    gaps.push({ subject: "objc2 and its related packages", evidence: "The accompanying upstream LICENSE.md identifies the license choices and links to their terms without listing per-crate copyright holders. It also records uncertainty about redistribution of Apple SDK-derived bindings." });
  }
  const contents = [
    `FolderWeave ${release} — third-party notices for ${target}`,
    read("resources/legal/ASSETS.txt").toString("utf8").trimEnd(),
    `Rust standard library ${compiler.version} — https://github.com/rust-lang/rust/blob/${compiler.commit}/library/Cargo.lock`,
    "MPL-2.0 source code is supplied in FolderWeave.app/Contents/Resources/Legal/sources/ as checksum-verified, unmodified Cargo registry archives. Each file name identifies the published component and version.",
  ];
  const texts = new Map([[mplText, { id: "MPL-2.0", origins: [], text: mplText }]]);
  for (const component of components) {
    if (component.internal) continue;
    const label = `${component.ecosystem}/${component.name}@${component.version}`;
    const evidence = [`${label} — ${component.license ?? "independent license unverified"}`];
    if (component.repository) evidence.push(`Upstream: ${component.repository}`);
    if (component.standardLibrary) evidence.push("Rust standard library · MIT option");
    if (component.runtimeFragment) evidence.push(`Runtime fragment: ${component.runtimeFragment}`);
    if (component.upstreamLicense) evidence.push(`Verified upstream license at crate revision: ${component.upstreamLicense}`);
    if (component.sourceArchive) evidence.push(`MPL-2.0 source: ${component.sourceArchive}`);
    for (const [path, text] of component.documents) {
      if (!texts.has(text)) texts.set(text, { id: `notice-${texts.size}`, origins: [], text });
      const notice = texts.get(text);
      notice.origins.push(`${label}/${path}`);
      evidence.push(`${path} → ${notice.id}`);
    }
    for (const [line, path] of component.sourceNotices) evidence.push(`[${path}] ${line}`);
    contents.push(evidence.join("\n"));
    const suppliedBundledLicense = component.containedBy && component.license && component.documents.size;
    if (!suppliedBundledLicense
      && ![...component.documents.keys()].some(path => /^(?:licen[cs]e|copying|unlicense)(?:[._-]|$)/i.test(path.split("/").at(-1)))) {
      const evidence = component.sourceArchive
        ? "This published crate omits a top-level license file. The MPL-2.0 text in this document and the exact crate source are supplied."
        : component.name === "pinyin-data"
          ? "The bundled dataset identifies its upstream and version. Its independent upstream licensing evidence is unavailable."
          : "The published package does not contain a top-level license text. See any attached source notices and upstream references.";
      gaps.push({ subject: label, evidence });
    }
  }
  contents.push("Evidence gaps\n" + gaps.map(({ subject, evidence }) => `- ${subject}: ${evidence}`).join("\n"));
  for (const { id, origins, text } of texts.values()) {
    contents.push([`===== ${id} =====`, ...origins, "", text].join("\n"));
  }
  const notices = contents.join("\n\n") + "\n";
  if (!propose) compareNotices(notices);
  const sbom = {
    bomFormat: "CycloneDX", specVersion: "1.6", version: 1,
    metadata: { component: { type: "application", name: "FolderWeave", version: release, licenses: [{ expression: "Apache-2.0" }] },
      properties: [
        { name: "folderweave:target", value: target },
        { name: "folderweave:rustc-commit", value: compiler.commit },
        { name: "folderweave:rust-library-lock:sha256", value: sha256(read("resources/legal/rust/library-Cargo.lock.txt")) },
        { name: "folderweave:Cargo.lock:sha256", value: sha256(cargoLock) },
        { name: "folderweave:pnpm-lock.yaml:sha256", value: sha256(pnpmLock) },
        ...gaps.map(({ subject, evidence }) => ({ name: "folderweave:evidence-gap", value: `${subject}: ${evidence}` })),
      ] },
    components: components.map(bomComponent),
  };
  const sbomText = JSON.stringify(sbom, null, 2) + "\n";
  requireEvidence(!localPath.test(notices + sbomText), "Legal 输出包含本机路径");
  const files = new Map([["LICENSE", read("LICENSE")], ["NOTICE", read("NOTICE")],
    ["THIRD-PARTY-NOTICES.txt", notices], ["sbom.json", sbomText]]);
  for (const [name, content] of files) requireEvidence(!localPath.test(content.toString()), `Legal 文件包含本机路径：${name}`);
  mkdirSync(output);
  mkdirSync(join(output, "sources"));
  for (const [name, contents] of files) writeFileSync(join(output, name), contents, { flag: "wx" });
  for (const [name, contents] of archives) writeFileSync(join(output, "sources", name), contents, { flag: "wx" });
  if (propose) {
    writeFileSync(join(output, "inputs.json"), JSON.stringify(currentInputs(), null, 2) + "\n", { flag: "wx" });
    writeFileSync(join(output, "sbom.sha256"), sha256(sbomText) + "\n", { flag: "wx" });
  } else {
    verifyBundle(output);
  }
  console.log(`Legal 已生成，Rust ${rust.length} 项，标准库 ${toolchain.length} 项，npm ${npm.length} 项，MPL 源码归档 ${archives.size} 项，证据缺口 ${gaps.length} 项`);
}

try {
  const propose = process.argv[2] === "--propose";
  requireEvidence(process.argv.length === (propose ? 4 : 3), "用法：node scripts/beta-legal.mjs [--propose] <全新输出目录>");
  writeLegal(resolve(process.argv.at(-1)), propose);
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
}
