import { createHash, randomUUID } from "node:crypto";
import { lstatSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join, resolve } from "node:path";
import { DatabaseSync } from "node:sqlite";

const cases = ["资料", "新建", "旧版", "代码", "只读", "根甲", "根乙", "中断", "拒权", "新格式"];
const temporary = resolve(tmpdir());

// 直接按 A08 的公开 v1 格式生成，不依赖当前版本的保存实现。
function legacy(directory, topic, formatVersion = 1) {
  mkdirSync(directory);
  const id = randomUUID();
  writeFileSync(join(directory, "project.json"), JSON.stringify({ id, formatVersion }), { flag: "wx" });
  const db = new DatabaseSync(join(directory, "project.db"));
  try {
    db.exec("PRAGMA user_version = 1; CREATE TABLE project (id TEXT, format_version INTEGER, topic TEXT)");
    db.prepare("INSERT INTO project VALUES (?, 1, ?)").run(id, topic);
  } finally {
    db.close();
  }
}

function prepare() {
  const root = mkdtempSync(join(temporary, "FolderWeave-A17-"));
  for (const name of cases) {
    mkdirSync(join(root, name));
    writeFileSync(join(root, name, "记录.txt"), `织档合成资料 · ${name}\n`, { flag: "wx" });
  }
  legacy(join(root, "旧版", ".folderweave"), "旧版主题");
  legacy(join(root, "中断", `.folderweave-init-${randomUUID()}`), "中断主题");
  legacy(join(root, "新格式", ".folderweave"), "待升级", 2);
  const code = join(root, "代码");
  mkdirSync(join(code, ".git", "refs", "heads"), { recursive: true });
  mkdirSync(join(code, ".git", "objects"));
  writeFileSync(join(code, ".git", "HEAD"), "ref: refs/heads/main\n", { flag: "wx" });
  writeFileSync(join(code, ".gitignore"), "output/\n", { flag: "wx" });
  writeFileSync(join(code, "main.js"), "export const demo = true;\n", { flag: "wx" });
  const before = Object.fromEntries(cases.map(name => [name, snapshot(join(root, name))]));
  writeFileSync(join(root, "before.json"), JSON.stringify(before), { flag: "wx" });
  return root;
}

// 清单只在新生成的临时目录内采集。复核时不使用清单中的字符串拼装路径。
function snapshot(directory, depth = 0) {
  const meta = lstatSync(directory, { bigint: true });
  if (meta.isFile() && meta.nlink === 1n && meta.size <= 65536n) {
    return { modified: String(meta.mtimeNs), sha256: createHash("sha256").update(readFileSync(directory)).digest("hex") };
  }
  if (!meta.isDirectory() || depth > 4) throw new Error(`不接受链接、超限或特殊文件 ${directory}`);
  const names = readdirSync(directory).sort();
  if (names.length > 32) throw new Error("样本条目超限");
  return {
    modified: String(meta.mtimeNs),
    entries: Object.fromEntries(names.map(name => [name, snapshot(join(directory, name), depth + 1)])),
  };
}

function same(actual, expected, name) {
  if (JSON.stringify(actual) !== JSON.stringify(expected)) throw new Error(`${name} 与初始清单不一致`);
}

function audit(path, mode) {
  const root = resolve(path);
  if (dirname(root) !== temporary || !/^FolderWeave-A17-[A-Za-z0-9]{6}$/.test(basename(root)) ||
      !lstatSync(root).isDirectory()) throw new Error("仅接受本机临时样本目录");
  const file = join(root, "before.json");
  const meta = lstatSync(file);
  if (!meta.isFile() || meta.nlink !== 1 || meta.size > 65536) throw new Error("初始清单无效");
  const before = JSON.parse(readFileSync(file, "utf8"));
  const ids = new Set();
  function verifyIdentity(directory, managed) {
    const id = checkProject(join(directory, ".folderweave"), managed);
    if (ids.has(id)) throw new Error("项目身份重复");
    ids.add(id);
  }
  for (const name of cases) {
    const directory = join(root, name);
    const after = snapshot(directory);
    if (mode === "pristine" || !["资料", "新建", "中断"].includes(name)) {
      same(after, before[name], name);
      if (name === "旧版") verifyIdentity(directory, after.entries[".folderweave"]);
      continue;
    }
    const managed = after.entries[".folderweave"];
    if (!managed) {
      same(after, before[name], name);
      if (mode === "verify") throw new Error(`${name} 未完成保存或恢复`);
      continue;
    }
    delete after.entries[".folderweave"];
    if (name === "中断") {
      const staged = Object.keys(before[name].entries).find(key => key.startsWith(".folderweave-init-"));
      const copies = Object.keys(after.entries).filter(key => /^\.folderweave-recovery-[a-f0-9-]{36}$/.test(key));
      if (copies.length !== 1) throw new Error("未保留唯一恢复副本");
      const pending = before[name].entries[staged];
      same(after.entries[copies[0]].entries, pending.entries, name);
      for (const file of ["project.db", "project.json"]) {
        same(managed.entries[file].sha256, pending.entries[file].sha256, name);
      }
      delete before[name].entries[staged];
      delete after.entries[copies[0]];
    }
    same(after.entries, before[name].entries, name);
    verifyIdentity(directory, managed);
  }
}

function checkProject(path, managed) {
  same(Object.keys(managed.entries), ["project.db", "project.json"], "管理数据");
  const manifest = JSON.parse(readFileSync(join(path, "project.json"), "utf8"));
  const db = new DatabaseSync(join(path, "project.db"), { readOnly: true });
  try {
    db.exec("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON; PRAGMA temp_store=MEMORY");
    const rows = db.prepare("SELECT id, format_version, topic FROM project LIMIT 2").all();
    if (!/^[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}$/.test(manifest.id) ||
        db.prepare("PRAGMA user_version").get().user_version !== 1 ||
        manifest.formatVersion !== 1 || rows.length !== 1 || rows[0].format_version !== 1 ||
        rows[0].id !== manifest.id || !rows[0].topic.trim() ||
        db.prepare("PRAGMA quick_check(1)").get().quick_check !== "ok") throw new Error("项目记录不完整");
    return manifest.id;
  } finally {
    db.close();
  }
}

const [command, ...args] = process.argv.slice(2);
const reports = {
  pristine: "首次保存前的十个样本根与初始清单一致",
  audit: "原件与写入范围核对通过",
  verify: "保存、恢复与原件清单核对通过",
};
try {
  if (command === "prepare" && !args.length) {
    console.log(prepare());
  } else if (Object.hasOwn(reports, command) && args.length === 1) {
    audit(args[0], command);
    console.log(reports[command]);
  } else {
    throw new Error("用法  node scripts/first-use.mjs prepare | pristine <样本目录> | audit <样本目录> | verify <样本目录>");
  }
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
}
