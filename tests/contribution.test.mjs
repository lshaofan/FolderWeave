import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { test } from 'node:test';
import { deflateSync } from 'node:zlib';

const script = new URL('../scripts/check-contribution.mjs', import.meta.url);
const ignore = new URL('../.gitignore', import.meta.url);

function fixture(t) {
  const root = mkdtempSync(join(tmpdir(), 'fw-contribution-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const write = (name, contents) => {
    const path = join(root, name);
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, contents);
  };
  // 只生成合成的 Git 元数据。检查及测试均不运行 Git 写命令。
  mkdirSync(join(root, '.git', 'refs', 'heads'), { recursive: true });
  mkdirSync(join(root, '.git', 'objects'), { recursive: true });
  write('.git/HEAD', 'ref: refs/heads/synthetic\n');
  copyFileSync(script, join(root, 'check.mjs'));
  copyFileSync(ignore, join(root, '.gitignore'));
  return { root, write };
}

function run(root) {
  const result = spawnSync(process.execPath, ['check.mjs'], { cwd: root, encoding: 'utf8' });
  assert.ifError(result.error);
  return { status: result.status, output: result.stdout + result.stderr };
}

function looseBlob({ write }, content) {
  const blob = Buffer.from(`blob ${Buffer.byteLength(content)}\0${content}`);
  const oid = createHash('sha1').update(blob).digest();
  const hex = oid.toString('hex');
  write(`.git/objects/${hex.slice(0, 2)}/${hex.slice(2)}`, deflateSync(blob));
  return oid;
}

function tracked(repo, path, content, stage = 0) {
  const oid = looseBlob(repo, content);
  const name = Buffer.from(path);
  const header = Buffer.alloc(12);
  header.write('DIRC');
  header.writeUInt32BE(2, 4);
  header.writeUInt32BE(1, 8);
  const entry = Buffer.alloc(Math.ceil((62 + name.length + 1) / 8) * 8);
  entry.writeUInt32BE(0o100644, 24);
  oid.copy(entry, 40);
  entry.writeUInt16BE((stage << 12) | name.length, 60);
  name.copy(entry, 62);
  const index = Buffer.concat([header, entry]);
  repo.write('.git/index', Buffer.concat([index, createHash('sha1').update(index).digest()]));
  return oid.toString('hex');
}

test('公开规则、锁文件、自建样本与占位配置通过，私有未跟踪项受忽略', (t) => {
  const { root, write } = fixture(t);
  write('AGENTS.md', 'Shared rules\n');
  write('pnpm-lock.yaml', 'lockfileVersion: 9.0\n');
  write('Cargo.lock', 'version = 4\n');
  write('tests/合成样例.txt', 'Generated data\n');
  write('.env.example', 'API_TOKEN=replace_me\n');
  write('sub/.folderweave/private.json', 'private project data');
  write('.local/private.json', 'local state');
  write('private.fwbackup', 'local backup');
  write('AGENTS.override.md', 'private instructions');
  const result = run(root);
  assert.equal(result.status, 0, result.output);
  assert.match(result.output, /Contribution check passed/);
});

test('未忽略的私有路径或凭据文字阻断，诊断不打印路径和值', (t) => {
  const { root, write } = fixture(t);
  const privateValue = 'synthetic-secret-example-08';
  write('.gitignore', '');
  write('sub/.codex/private-person-name.md', 'personal work');
  write('other.txt', ['API_', 'TOKEN=', privateValue].join('') + '\n');
  write('sub/.folderweave/private-index.json', 'private project data');
  const result = run(root);
  assert.equal(result.status, 1, result.output);
  assert.match(result.output, /private-path: 2/);
  assert.match(result.output, /credential-text: 1/);
  assert.doesNotMatch(result.output, /private-person-name|private-index|other\.txt|synthetic-secret-example/);
});

test('强制跟踪的忽略路径仍受范围检查', (t) => {
  const repo = fixture(t);
  tracked(repo, '.local/private.txt', 'synthetic private state');
  const result = run(repo.root);
  assert.equal(result.status, 1, result.output);
  assert.match(result.output, /private-path: 1/);
  assert.doesNotMatch(result.output, /private\.txt/);
});

for (const directory of ['scratch', 'tmp']) {
  test(`根目录 ${directory}/ 的草稿被强制跟踪后仍阻断`, (t) => {
    const repo = fixture(t);
    const path = `${directory}/private-draft.md`;
    repo.write(path, 'synthetic draft');
    const ignored = run(repo.root);
    assert.equal(ignored.status, 0, ignored.output);
    tracked(repo, path, 'synthetic draft');
    const trackedResult = run(repo.root);
    assert.equal(trackedResult.status, 1, trackedResult.output);
    assert.match(trackedResult.output, /private-path: 1/);
    assert.doesNotMatch(trackedResult.output, /private-draft/);
  });
}

test('暂存内容与工作树内容同时检查，以免其中一份掩盖另一份', (t) => {
  const repo = fixture(t);
  tracked(repo, 'docs/example.txt', ['API_', 'TOKEN=synthetic-staged-example-08\n'].join(''));
  repo.write('docs/example.txt', 'safe worktree version');
  assert.match(run(repo.root).output, /credential-text: 1/);
  tracked(repo, 'docs/example.txt', 'safe staged version');
  repo.write('docs/example.txt', ['API_', 'TOKEN=synthetic-worktree-example-08\n'].join(''));
  assert.match(run(repo.root).output, /credential-text: 1/);
});

test('使用索引指向的原始对象，忽略本地 Git 替换引用', (t) => {
  const repo = fixture(t);
  const path = 'docs/example.txt';
  const actual = tracked(repo, path, ['API_', 'TOKEN=synthetic-original-example-08\n'].join(''));
  const safeText = 'safe replacement version';
  const replacement = looseBlob(repo, safeText).toString('hex');
  repo.write(`.git/refs/replace/${actual}`, `${replacement}\n`);
  repo.write(path, safeText);
  const result = run(repo.root);
  assert.equal(result.status, 1, result.output);
  assert.match(result.output, /credential-text: 1/);
  assert.doesNotMatch(result.output, /synthetic-original-example|example\.txt/);
});

test('未解决的 Git 索引冲突阻断', (t) => {
  const repo = fixture(t);
  tracked(repo, 'docs/example.txt', 'synthetic conflict', 2);
  const result = run(repo.root);
  assert.equal(result.status, 1, result.output);
  assert.match(result.output, /unmerged-index: 1/);
});

test('二进制样本进入人工检查，目录链接不被跟随', (t) => {
  const repo = fixture(t);
  repo.write('generated.bin', Buffer.from([0, 1, 2]));
  repo.write('.local/source/note.txt', ['API_', 'TOKEN=synthetic-linked-example-08\n'].join(''));
  const binary = run(repo.root);
  assert.equal(binary.status, 0, binary.output);
  assert.match(binary.output, /manual-content-review: 1/);
  symlinkSync(join(repo.root, '.local', 'source'), join(repo.root, 'linked'), 'junction');
  const linked = run(repo.root);
  assert.equal(linked.status, 1, linked.output);
  assert.match(linked.output, /unsupported-file: 1/);
  assert.doesNotMatch(linked.output, /credential-text|synthetic-linked-example/);
});

test('首次保存的暂存清单默认忽略，强制跟踪时阻断', (t) => {
  const repo = fixture(t);
  const path = '资料/.folderweave-init-4411b172-7ebb-4dd2-8fa0-27813406c899/project.json';
  repo.write(path, 'synthetic');
  assert.equal(spawnSync('git', ['check-ignore', '--quiet', '--', path], { cwd: repo.root }).status, 0);
  tracked(repo, path, 'synthetic');
  const result = run(repo.root);
  assert.equal(result.status, 1, result.output);
  assert.match(result.output, /private-path: 1/);
});

test('迁移恢复目录和两级忽略规则不进入公开贡献', (t) => {
  const repo = fixture(t);
  const paths = [
    '资料/.folderweave-recovery-4411b172-7ebb-4dd2-8fa0-27813406c899/project.json',
    '资料/.folderweaveignore',
    '资料/.folderweave-init-' + 'a'.repeat(64) + '-4411b172-7ebb-4dd2-8fa0-27813406c899/project.json',
    '资料/migration.lock',
    '资料/handoff-' + 'f'.repeat(64) + '/marker',
    'ignore-4411b172-7ebb-4dd2-8fa0-27813406c899.jsonl',
    'ignore-4411b172-7ebb-4dd2-8fa0-27813406c899-0123-4411b172-7ebb-4dd2-8fa0-27813406c899.jsonl',
  ];
  for (const path of paths) {
    repo.write(path, 'synthetic');
    assert.equal(spawnSync('git', ['check-ignore', '--quiet', '--', path], { cwd: repo.root }).status, 0);
    tracked(repo, path, 'synthetic');
    const result = run(repo.root);
    assert.equal(result.status, 1, result.output);
    assert.match(result.output, /private-path: 1/);
  }
});
