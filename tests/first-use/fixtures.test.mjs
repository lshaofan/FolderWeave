import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { cpSync, mkdirSync, readFileSync, readdirSync, renameSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { randomUUID } from "node:crypto";
import { tmpdir } from "node:os";
import { basename, dirname, join, resolve } from "node:path";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";
import { fileURLToPath } from "node:url";

const script = fileURLToPath(new URL("../../scripts/first-use.mjs", import.meta.url));

function run(...args) {
  const result = spawnSync(process.execPath, [script, ...args], { encoding: "utf8" });
  if (result.error) throw result.error;
  return result;
}

function prepare(t) {
  const result = run("prepare");
  assert.equal(result.status, 0, result.stderr);
  const path = result.stdout.trim();
  assert.equal(dirname(path), resolve(tmpdir()));
  assert.match(basename(path), /^FolderWeave-A17-[A-Za-z0-9]{6}$/);
  t.after(() => rmSync(path, { recursive: true }));
  return path;
}

test("每轮生成独立的 A08 首存库和原件，拒绝在指定位置生成", (t) => {
  const a = prepare(t);
  const b = prepare(t);
  assert.notEqual(a, b);
  const folder = join(a, "旧版", ".folderweave");
  const manifest = JSON.parse(readFileSync(join(folder, "project.json"), "utf8"));
  const db = new DatabaseSync(join(folder, "project.db"), { readOnly: true });
  try {
    assert.equal(manifest.formatVersion, 1);
    assert.deepEqual({ ...db.prepare("SELECT * FROM project").get() },
      { id: manifest.id, format_version: 1, topic: "旧版主题" });
    assert.equal(db.prepare("SELECT name FROM sqlite_schema WHERE name='organization'").get(), undefined);
  } finally {
    db.close();
  }
  assert.notEqual(run("prepare", a).status, 0);
});

test("取消后拒绝提前建档，即使是身份独立的合法主题库", (t) => {
  for (const name of ["资料", "新建"]) {
    const root = prepare(t);
    const source = join(prepare(t), "旧版", ".folderweave");
    cpSync(source, join(root, name, ".folderweave"), { recursive: true });
    const audit = run("audit", root);
    assert.equal(audit.status, 0, audit.stderr);
    const cancelled = run("pristine", root);
    assert.equal(cancelled.status, 1);
    assert.match(cancelled.stderr, new RegExp(name + " 与初始清单不一致"));
  }
});

test("只读对照拒绝 Git 元数据、无主根或原件被改写，未首存不算完成", (t) => {
  const root = prepare(t);
  assert.equal(run("pristine", root).status, 0);
  assert.equal(run("audit", root).status, 0);
  assert.match(run("verify", root).stderr, /未完成/);
  writeFileSync(join(root, "代码", ".git", "HEAD"), "ref: refs/heads/other\n");
  assert.match(run("audit", root).stderr, /代码/);
  const second = prepare(t);
  mkdirSync(join(second, "根甲", ".folderweave"));
  assert.match(run("audit", second).stderr, /根甲/);
  const third = prepare(t);
  writeFileSync(join(third, "新建", "记录.txt"), "已替换");
  assert.match(run("audit", third).stderr, /新建/);
});

test("核对完整落盘、独立项目身份和恢复副本，确认核对过程只读", (t) => {
  const root = prepare(t);
  for (const name of ["资料", "新建"]) {
    cpSync(join(prepare(t), "旧版", ".folderweave"), join(root, name, ".folderweave"), { recursive: true });
  }
  const interrupted = join(root, "中断");
  const staged = join(interrupted, readdirSync(interrupted).find(name => name.startsWith(".folderweave-init-")));
  const copy = join(interrupted, `.folderweave-recovery-${randomUUID()}`);
  cpSync(staged, join(interrupted, ".folderweave"), { recursive: true });
  renameSync(staged, copy);
  for (let i = 0; i < 2; i++) {
    const verified = run("verify", root);
    assert.equal(verified.status, 0, verified.stderr);
  }
  cpSync(join(root, "资料", ".folderweave"), join(root, "新建", ".folderweave"), { recursive: true });
  assert.match(run("verify", root).stderr, /身份重复/);
});

test("不接受样本之外的路径或指向其他目录的链接", (t) => {
  const root = prepare(t);
  assert.notEqual(run("audit", join(root, "旧版")).status, 0);
  symlinkSync(join(root, "旧版"), join(root, "资料", "链接"), process.platform === "win32" ? "junction" : "dir");
  assert.match(run("audit", root).stderr, /链接/);
});
