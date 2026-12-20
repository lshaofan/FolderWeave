import { spawnSync } from 'node:child_process';
import { lstatSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

const maxTextBytes = 2 * 1024 * 1024;
const decoder = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true });
const privateDirectory = /^(?:\.(?:codex|claude|cursor|gemini|antigravity|opencode|orca|agent|agents|serena|worktrees|local|local-data|secrets|review-reports|folderweave(?:-(?:init-(?:[a-f0-9]{64}-)?|recovery-)[a-f0-9-]{36})?|tmp(?:-.*)?|cache|idea|vscode|vs|playwright-cli|playwright-mcp|pnpm-store|vite|build|venv|pytest_cache|nyc_output)|handoff-[a-f0-9]{64}|__pycache__|node_modules|artifacts|backups|logs|recordings|screenshots|playwright-report|test-results|coverage|xcuserdata)$/i;
const privateRootDirectory = /^(?:scratch|tmp)$/i;
const privateFilename = /^(?:\.folderweaveignore|migration\.lock|ignore-[a-f0-9-]{36}.*\.jsonl|agents\.override\.md|\.mcp\.json|mcp\.local\.json|\.envrc|\.aider.*|credentials(?:\..*)?|id_(?:rsa|ecdsa|ed25519)(?:\.pub)?)$/i;
const privateSuffix = /\.(?:local\.md|log|sqlite3?|db|(?:sqlite3?|db)-(?:wal|shm|journal)|p8|p12|pfx|key|pem|mobileprovision|keystore|jks|fwbackup|fwproject|fwspace)$/i;
const environmentSample = /^\.env\.(?:example|sample|template)$/i;
const credentialAssignment = /^\s*(?:export\s+)?["']?(?:[\w]+_)?(?:API[_-]?KEY|(?:ACCESS|AUTH|API|GITHUB|CNB|NPM|REFRESH)[_-]?TOKEN|PASSWORD|CLIENT[_-]?SECRET|SECRET[_-]?KEY)["']?\s*[:=]\s*["']?([\w./+@!~%-]{8,})/gim;
const placeholder = /^(?:example|sample|dummy|placeholder|replace|change|your)(?:[_-]|$)/i;
const credentialMarker = /(?:-----BEGIN [A-Z ]*PRIVATE KEY-----|\b(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{30,}|AKIA[A-Z0-9]{16})\b|\b[a-z][a-z0-9+.-]*:\/\/[^\s/:@]+:[^\s/@]+@[^\s/]+)/i;

function isPrivate(path) {
  const parts = path.split('/');
  const name = parts.pop();
  return privateRootDirectory.test(parts[0] ?? '')
    || parts.some((part) => privateDirectory.test(part))
    || privateFilename.test(name)
    || privateSuffix.test(name)
    || (/^\.env(?:\.|$)/i.test(name) && !environmentSample.test(name));
}

function git(...args) {
  const result = spawnSync('git', args, {
    env: {
      ...process.env,
      GIT_NO_REPLACE_OBJECTS: '1',
      GIT_NO_LAZY_FETCH: '1',
      GIT_ALLOW_PROTOCOL: '', // 旧版 Git 也禁止通过任何协议补取对象。
      GIT_OPTIONAL_LOCKS: '0',
    },
    maxBuffer: 16 * 1024 * 1024,
  });
  if (result.status !== 0) throw Error('Git read failed');
  return result.stdout;
}

function records(buffer) {
  return decoder.decode(buffer).split('\0').filter(Boolean);
}

function worktreeFile(path) {
  let current = '.';
  const parts = path.split('/');
  for (const [index, part] of parts.entries()) {
    if (!part || part === '.' || part === '..' || part.includes('\\')) {
      return { unsupported: true };
    }
    current = join(current, part);
    const stat = lstatSync(current, { throwIfNoEntry: false });
    if (!stat) return {};
    if (stat.isSymbolicLink()) return { unsupported: true };
    if (!stat.isDirectory() && !stat.isFile()) return { unsupported: true };
    if (index === parts.length - 1 && stat.isFile()) {
      return { contents: stat.size <= maxTextBytes ? readFileSync(current) : null };
    }
    if (!stat.isDirectory()) return { unsupported: true };
  }
  return { unsupported: true };
}

function indexContents(oid) {
  const size = Number(git('cat-file', '-s', oid).toString());
  if (!Number.isSafeInteger(size) || size < 0) throw Error('Invalid object size');
  return size <= maxTextBytes ? git('cat-file', 'blob', oid) : null;
}

function inspect(contents) {
  if (contents === undefined) return;
  if (contents === null || contents.includes(0)) return 'manual-content-review';
  let value;
  try {
    value = decoder.decode(contents).replace(/^\uFEFF/, '');
  } catch {
    return 'manual-content-review';
  }
  if (credentialMarker.test(value)
      || [...value.matchAll(credentialAssignment)].some((match) => !placeholder.test(match[1]))) {
    return 'credential-text';
  }
}

function check() {
  if (git('rev-parse', '--show-prefix').toString().trim() !== '') throw Error('Run from repository root');
  const files = new Map();
  for (const record of records(git('ls-files', '--stage', '-z'))) {
    const tab = record.indexOf('\t');
    const [mode, oid, stage] = record.slice(0, tab).split(' ');
    const path = record.slice(tab + 1);
    if (tab < 0 || !/^(?:[a-f0-9]{40}|[a-f0-9]{64})$/.test(oid)) throw Error('Invalid index record');
    const entry = files.get(path) ?? { mode, oid, conflicted: false };
    entry.conflicted ||= stage !== '0';
    files.set(path, entry);
  }
  for (const path of records(git('ls-files', '--others', '--exclude-standard', '-z'))) {
    if (!files.has(path)) files.set(path, {});
  }

  const totals = new Map();
  for (const [path, entry] of files) {
    const issues = new Set();
    if (entry.conflicted) issues.add('unmerged-index');
    if (isPrivate(path)) issues.add('private-path');
    if (issues.size === 0) {
      if (entry.mode && !['100644', '100755'].includes(entry.mode)) {
        issues.add('unsupported-file');
      } else {
        const worktree = worktreeFile(path);
        if (worktree.unsupported) issues.add('unsupported-file');
        issues.add(inspect(worktree.contents));
        if (entry.oid) issues.add(inspect(indexContents(entry.oid)));
        issues.delete(undefined);
      }
    }
    for (const issue of issues) totals.set(issue, (totals.get(issue) ?? 0) + 1);
  }

  const hasBlockers = [...totals.keys()].some((issue) => issue !== 'manual-content-review');
  console.log(`Contribution check ${hasBlockers ? 'failed' : 'passed'} (${files.size} paths)`);
  for (const [issue, count] of [...totals].sort()) console.log(`${issue}: ${count}`);
  if (hasBlockers) process.exitCode = 1;
}

try {
  check();
} catch {
  // 不回显 Git 或文件系统错误，其中可能包含本地路径或敏感内容。
  console.error('Contribution check could not finish. Run from the repository root and verify local file and Git access.');
  process.exitCode = 2;
}
