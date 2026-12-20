import assert from "node:assert/strict";
import { mkdtemp, readFile, readdir, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { test } from "node:test";
import { inflateSync } from "node:zlib";
import { samples } from "./catalog.mjs";
import { materialize } from "./generate.mjs";

function zipMembers(bytes) {
  const members = new Map();
  let offset = 0;
  while (bytes.readUInt32LE(offset) === 0x04034b50) {
    const size = bytes.readUInt32LE(offset + 18);
    const nameSize = bytes.readUInt16LE(offset + 26);
    const start = offset + 30 + nameSize + bytes.readUInt16LE(offset + 28);
    const name = bytes.toString("utf8", offset + 30, offset + 30 + nameSize);
    assert.equal(members.has(name), false);
    members.set(name, bytes.toString("utf8", start, start + size));
    offset = start + size;
  }
  assert.equal(bytes.readUInt32LE(offset), 0x02014b50);
  assert.equal(bytes.readUInt32LE(bytes.length - 22), 0x06054b50);
  return members;
}

test("生成入口产生可重建且可核对的五类样本，仅写专用目录", async (t) => {
  const root = await mkdtemp(join(tmpdir(), "织档. 对照 "));
  t.after(() => rm(root, { recursive: true }));
  const first = await materialize(root);
  const second = await materialize(root);
  assert.deepEqual((await readdir(root)).sort(), [basename(first), basename(second)].sort());
  assert.deepEqual((await readdir(first)).sort(), samples.map(({ filename }) => filename).sort());
  const bytes = new Map();
  for (const { id, filename } of samples) {
    const input = await readFile(join(first, filename));
    assert.deepEqual(input, await readFile(join(second, filename)));
    bytes.set(id, input);
  }

  const document = zipMembers(bytes.get("office-doc")).get("word/document.xml");
  assert.match(document, /织档 01[\s\S]*w:type="page"[\s\S]*织档 02/u);
  const sheet = zipMembers(bytes.get("office-sheet")).get("xl/worksheets/sheet1.xml");
  assert.match(sheet, /r="A1"[\s\S]*织档[\s\S]*r="B1"><v>42<\/v>[\s\S]*r="B2"><v>7<\/v>/u);
  assert.throws(() => zipMembers(bytes.get("office-damaged")));

  const cad = bytes.get("cad-good").toString("ascii");
  assert.match(cad, /LINE\r?\n8\r?\nwalls\r?\n10\r?\n10\r?\n20\r?\n10\r?\n11\r?\n13\r?\n21\r?\n14/u);
  assert.match(cad, /CIRCLE[\s\S]*10\r?\n20\r?\n20\r?\n25\r?\n40\r?\n5[\s\S]*EOF\s*$/u);
  assert.doesNotMatch(bytes.get("cad-damaged").toString("ascii"), /EOF\s*$/u);

  const ofd = zipMembers(bytes.get("ofd-good"));
  assert.match(ofd.get("Doc_0/Pages/Page_0/Content.xml"), /FW 01/u);
  assert.match(ofd.get("Doc_0/Pages/Page_1/Content.xml"), /FW 02/u);
  assert.doesNotMatch(zipMembers(bytes.get("ofd-blank")).get("Doc_0/Pages/Page_0/Content.xml"), /TextObject/u);
  const overlap = zipMembers(bytes.get("ofd-overlap")).get("Doc_0/Pages/Page_0/Content.xml");
  assert.match(overlap, /DeltaX="0 0 0 0">FW 01/u);

  const audio = bytes.get("audio-good");
  assert.equal(audio.toString("ascii", 0, 4), "RIFF");
  assert.equal(audio.toString("ascii", 8, 12), "WAVE");
  assert.equal(audio.readUInt32LE(24), 8000);
  assert.equal(audio.readUInt32LE(40), 16000);
  assert.ok(audio.readInt16LE(46) > 1000);
  assert.ok(bytes.get("media-damaged").length < 44 + audio.readUInt32LE(40));
  const video = bytes.get("video-good");
  assert.equal(video.toString("ascii", 8, 12), "AVI ");
  const frames = video.indexOf("movi") + 4;
  assert.equal(video.toString("ascii", frames, frames + 4), "00db");
  const frameLength = video.readUInt32LE(frames + 4);
  assert.equal(frameLength, 32 * 24 * 3);
  assert.deepEqual([...video.subarray(frames + 8, frames + 11)], [0, 0, 255]);
  assert.deepEqual([...video.subarray(frames + 16 + frameLength, frames + 19 + frameLength)], [255, 0, 0]);

  for (const [id, expectedInk] of [["ocr-good", true], ["ocr-blank", false]]) {
    const png = bytes.get(id);
    assert.equal(png.readUInt32BE(16), 520);
    assert.equal(png.readUInt32BE(20), 112);
    const data = png.indexOf("IDAT");
    const pixels = inflateSync(png.subarray(data + 4, data + 4 + png.readUInt32BE(data - 4)));
    assert.equal(pixels.length, 521 * 112);
    const ink = pixels.some((value, index) => index % 521 !== 0 && value === 0);
    assert.equal(ink, expectedInk);
  }
});

test("每份合成输入均登记许可来源，项目许可未确定时须明确授权才能分发", () => {
  for (const { id, license } of samples) {
    assert.deepEqual(license, {
      origin: "project-synthetic",
      thirdPartyLicenseRequirements: [],
      projectLicense: "pending",
      redistribution: "explicit-authorization-required",
      reviewTask: "J02",
    }, id);
  }
});
