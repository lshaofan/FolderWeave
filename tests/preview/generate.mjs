import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { samples } from "./catalog.mjs";
import { buildFixtures } from "./formats.mjs";

export async function materialize(parent = tmpdir()) {
  const directory = await mkdtemp(join(parent, "folderweave. 预览 "));
  try {
    const contents = buildFixtures();
    for (const { id, filename } of samples) {
      await writeFile(join(directory, filename), contents.get(id), { flag: "wx" });
    }
    return directory;
  } catch (error) {
    await rm(directory, { recursive: true });
    throw error;
  }
}

if (process.argv[1] && pathToFileURL(process.argv[1]).href === import.meta.url) {
  console.log(await materialize());
}
