import { appendFileSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
const semverPattern = /^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$/;

export function readWorkspaceVersions(repoRoot = root) {
  const rootPkg = JSON.parse(readFileSync(resolve(repoRoot, "package.json"), "utf8"));
  const desktopPkg = JSON.parse(readFileSync(resolve(repoRoot, "desktop", "package.json"), "utf8"));
  const cargoToml = readFileSync(resolve(repoRoot, "Cargo.toml"), "utf8");
  const workspaceSection = cargoToml.split(/^\[workspace\.package\]\s*$/m)[1]?.split(/^\[/m)[0] ?? "";
  const cargoMatch = /^\s*version\s*=\s*"([^"]+)"\s*$/m.exec(workspaceSection);
  return {
    rootPackage: rootPkg.version,
    desktopPackage: desktopPkg.version,
    cargoWorkspace: cargoMatch?.[1],
  };
}

export function validateReleaseVersion({ repoRoot = root, tag = "" } = {}) {
  const versions = readWorkspaceVersions(repoRoot);
  const { rootPackage, desktopPackage, cargoWorkspace } = versions;
  if (!rootPackage || !desktopPackage || !cargoWorkspace) {
    throw new Error("无法从 package.json、desktop/package.json 或 Cargo.toml 读取版本号。");
  }
  if (!semverPattern.test(rootPackage)) {
    throw new Error(`版本号格式无效：${rootPackage}`);
  }
  if (rootPackage !== desktopPackage || rootPackage !== cargoWorkspace) {
    throw new Error(
      `版本号不一致：package.json=${rootPackage}，desktop/package.json=${desktopPackage}，Cargo.toml=${cargoWorkspace}`,
    );
  }
  if (tag) {
    if (!tag.startsWith("v")) {
      throw new Error(`发布标签必须以 v 开头，实际为：${tag}`);
    }
    const tagVersion = tag.slice(1);
    if (tagVersion !== rootPackage) {
      throw new Error(`发布标签 ${tag} 与仓库版本 ${rootPackage} 不一致，请先统一更新版本号后再打标签。`);
    }
  }
  return {
    version: rootPackage,
    tag: tag || `v${rootPackage}`,
    prerelease: rootPackage.includes("-"),
  };
}

function parseTagArg(argv, env) {
  for (let i = 0; i < argv.length; i += 1) {
    if (argv[i] === "--tag" && argv[i + 1]) return argv[i + 1];
    if (argv[i].startsWith("--tag=")) return argv[i].slice(6);
  }
  if (env.GITHUB_REF_TYPE === "tag" && env.GITHUB_REF_NAME) {
    return env.GITHUB_REF_NAME;
  }
  return "";
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    const tag = parseTagArg(process.argv.slice(2), process.env);
    const result = validateReleaseVersion({ tag });
    console.log(`version=${result.version}`);
    console.log(`tag=${result.tag}`);
    console.log(`prerelease=${result.prerelease}`);
    if (process.env.GITHUB_OUTPUT) {
      appendFileSync(
        process.env.GITHUB_OUTPUT,
        `version=${result.version}\ntag=${result.tag}\nprerelease=${result.prerelease}\n`,
        "utf8",
      );
    }
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
