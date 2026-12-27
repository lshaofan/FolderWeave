import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { setTimeout as delay } from "node:timers/promises";

export function releaseFiles(version, cn = false) {
  if (!/^\d+\.\d+\.\d+$/.test(version)) throw Error("需要稳定版本号");
  const stem = "FolderWeave-" + version + "-macos-arm64";
  return [stem + ".dmg", stem + ".app.tar.gz", stem + ".app.tar.gz.sig",
    "sbom.json", "THIRD-PARTY-NOTICES.txt", cn ? "latest-cn.json" : "latest.json", "SHA256SUMS.txt"];
}

export function digest(bytes) {
  return createHash("sha256").update(bytes).digest("hex");
}

export async function verifyChannel(site, dir, version, download = fetch) {
  if (!["gh", "cn"].includes(site)) throw Error("未知渠道");
  const cn = site === "cn";
  const base = cn ? "https://cnb.cool/code-bird/FolderWeave/-/releases/" : "https://github.com/lshaofan/FolderWeave/releases/";
  const prefix = base + "download/v" + version + "/";
  const files = releaseFiles(version, cn);
  const manifest = JSON.parse(readFileSync(join(dir, files[5])));
  const target = manifest.platforms["darwin-aarch64"];
  if (manifest.version !== version || Object.keys(manifest.platforms).length !== 1 ||
      target?.url !== prefix + files[1] || !target.signature ||
      target.signature !== readFileSync(join(dir, files[2]), "utf8").trim()) throw Error("更新清单与签名或平台不符");
  for (const file of [files[5], ...files.filter(name => name !== files[5])]) {
    const url = (file === files[5] ? base + "latest/download/" : prefix) + file;
    const response = await download(url, { signal: AbortSignal.timeout(180000) });
    if (!response.ok || digest(Buffer.from(await response.arrayBuffer())) !== digest(readFileSync(join(dir, file))))
      throw Error(site + " 公开下载校验失败 " + file + " HTTP " + response.status);
  }
  console.log(site, version, "公开清单和全部附件已核对");
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  for (const wait of [0, 10000, 30000, 60000]) {
    await delay(wait);
    try {
      await verifyChannel(...process.argv.slice(2, 5));
      break;
    } catch (error) {
      if (wait === 60000) throw error;
      console.warn(error.message);
    }
  }
}
