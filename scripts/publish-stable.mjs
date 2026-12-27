import { execFileSync } from "node:child_process";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { releaseFiles, digest } from "./verify-channel.mjs";
import { validateReleaseVersion } from "./check-release-version.mjs";

const { GITHUB_REF, GITHUB_SHA, GITHUB_EVENT_NAME, GITHUB_REPOSITORY } = process.env;
const { version, tag } = validateReleaseVersion();
const files = releaseFiles(version);
const dir = process.argv[2];
const gh = (...args) => execFileSync("gh", args, { encoding: "utf8" });
if (GITHUB_EVENT_NAME !== "push" || GITHUB_REF !== "refs/tags/" + tag || GITHUB_REPOSITORY !== "lshaofan/FolderWeave")
  throw Error("仅允许主仓库的正式标签发布");
function checkRef() {
  const main = gh("api", "repos/{owner}/{repo}/commits/main", "--jq", ".sha").trim();
  const ref = gh("api", "repos/{owner}/{repo}/commits/" + tag, "--jq", ".sha").trim();
  if (main !== GITHUB_SHA || ref !== main) throw Error("标签、构建与 main 不一致");
}
checkRef();
if (dir === "--check-ref") process.exit(0);
if (readdirSync(dir).sort().join() !== [...files].sort().join()) throw Error("附件不完整或存在额外文件");
const paths = files.map(name => join(dir, name));
function checkUpgrade() {
  const latest = JSON.parse(gh("api", "repos/{owner}/{repo}/releases/latest"));
  const parts = latest.tag_name.match(/^v(\d+)\.(\d+)\.(\d+)$/)?.slice(1).map(Number);
  const delta = version.split(".").map((part, i) => Number(part) - parts?.[i]).find(n => n !== 0);
  if (!parts || !(delta > 0)) throw Error("拒绝覆盖或回退稳定版本");
}
checkUpgrade();
gh("release", "create", tag, "--verify-tag", "--draft", "--title", "织档 FolderWeave " + version + " · Apple Silicon",
  "--notes-file", "docs/" + tag + ".md", ...paths);
const draft = JSON.parse(gh("release", "view", tag, "--json", "assets,isDraft,isPrerelease"));
if (!draft.isDraft || draft.isPrerelease || draft.assets.length !== files.length ||
    !files.every((name, i) => draft.assets.some(a => a.name === name && a.state === "uploaded" &&
      a.digest === "sha256:" + digest(readFileSync(paths[i]))))) throw Error("草稿附件校验失败");
checkRef();
checkUpgrade();
gh("release", "edit", tag, "--draft=false", "--latest");
