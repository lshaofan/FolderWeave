import { createHash } from "node:crypto";
import { readFileSync, readdirSync, lstatSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
export const reviewed = join(root, "resources/legal/reviewed");
export const compiler = { version: "1.101.0", commit: "4fe83d837d4fb63f0c49e9bf5c74ea07cb8ced25" };
const hash = bytes => createHash("sha256").update(bytes).digest("hex");
const read = name => readFileSync(join(root, name));
const rust = file => read("resources/legal/rust/" + file).toString("utf8");

// 应用清单不包含 Rust 标准库自身的依赖。以下版本来自同一编译器修订的 library/Cargo.lock。
export function standardLibrary(lock) {
  const rows = [
    ["rust-std", compiler.version, "https://github.com/rust-lang/rust/tree/" + compiler.commit + "/library"],
    ["addr2line", "0.27.1", "https://github.com/gimli-rs/addr2line/blob/v0.27.1/LICENSE-MIT"],
    ["gimli", "0.34.0", "https://github.com/gimli-rs/gimli/blob/v0.34.0/LICENSE-MIT"],
    ["hashbrown", "0.17.1", "https://github.com/rust-lang/hashbrown/blob/v0.17.1/LICENSE-MIT"],
    ["rustc-demangle", "0.1.28", "https://crates.io/crates/rustc-demangle/0.1.28"],
  ];
  return rows.map(([name, version, repository]) => {
    const checksum = lock.get(name + "@" + version + "|registry+https://github.com/rust-lang/crates.io-index");
    if (name !== "rust-std" && !/^[0-9a-f]{64}$/.test(checksum)) throw Error("标准库来源未核对 " + name);
    const text = rust(name + "-MIT.txt");
    if (!text.includes("Copyright") || !text.includes("Permission is hereby granted")) throw Error("缺少许可 " + name);
    return { ecosystem: name === "rust-std" ? "generic" : "cargo", name, version, repository, license: "MIT",
      checksum, standardLibrary: true, documents: new Map([["LICENSE-MIT", text]]), sourceNotices: new Map() };
  });
}

function inventoryFiles(dir) {
  return readdirSync(join(root, dir), { withFileTypes: true }).flatMap(entry => {
    const path = dir + "/" + entry.name;
    if (path === "resources/legal/reviewed") return [];
    if (entry.isDirectory()) return inventoryFiles(path);
    if (!entry.isFile()) throw Error("不接受间接资源 " + path);
    return [path];
  });
}

export function currentInputs() {
  const paths = ["crates/weave-app/data/unihan-pinyin-16.0.0.bin",
    "crates/weave-app/tools/generate-unihan-pinyin.py", "Cargo.lock", "pnpm-lock.yaml", "LICENSE", "NOTICE",
    ...inventoryFiles("desktop/src-tauri/icons"), ...inventoryFiles("desktop/public"), "desktop/src/mark.svg", ...inventoryFiles("resources/macos"),
    ...inventoryFiles("resources/legal")].sort();
  return { compiler, files: Object.fromEntries(paths.map(path => [path, hash(read(path))])) };
}

export function compareInputs(actual, expected) {
  for (const path of new Set([...Object.keys(expected.files), ...Object.keys(actual.files)])) {
    if (actual.files[path] !== expected.files[path]) throw Error("许可审核输入已变化 " + path);
  }
  if (actual.compiler.commit !== expected.compiler.commit || actual.compiler.version !== expected.compiler.version)
    throw Error("Rust 工具链需要重新审核");
}

export function validateInputs() {
  compareInputs(currentInputs(), JSON.parse(readFileSync(join(reviewed, "inputs.json"), "utf8")));
}

export function compareNotices(text) {
  if (text !== readFileSync(join(reviewed, "THIRD-PARTY-NOTICES.txt"), "utf8"))
    throw Error("实际声明与关于页审核版本不符，请生成候选并复核差异");
}

export function verifyBundle(legal) {
  validateInputs();
  for (const path of ["LICENSE", "NOTICE"]) {
    if (!readFileSync(join(legal, path)).equals(read(path))) throw Error("随包声明不符 " + path);
  }
  compareNotices(readFileSync(join(legal, "THIRD-PARTY-NOTICES.txt"), "utf8"));
  const sbom = readFileSync(join(legal, "sbom.json"));
  if (!lstatSync(join(legal, "sbom.json")).isFile() ||
      hash(sbom) !== readFileSync(join(reviewed, "sbom.sha256"), "utf8").trim())
    throw Error("随包 SBOM 与审核摘要不符");
}

export function requireReviewedCompiler(rustc) {
  if (/^commit-hash: (\S+)$/m.exec(rustc)?.[1] !== compiler.commit ||
      /^release: (\S+)$/m.exec(rustc)?.[1] !== compiler.version) {
    throw Error("本机签名候选需使用已审核 Rust " + compiler.version + "，请在构建进程设置 RUSTUP_TOOLCHAIN");
  }
}
