import { crc32, deflateSync } from "node:zlib";

const xml = '<?xml version="1.0" encoding="UTF-8"?>';
const office = "http://schemas.openxmlformats.org";
const relationships = `${office}/officeDocument/2006/relationships`;

function zip(parts) {
  const entries = [];
  const directory = [];
  let offset = 0;
  for (const [path, content] of Object.entries(parts)) {
    const name = Buffer.from(path);
    const bytes = Buffer.from(xml + content);
    const header = Buffer.alloc(30);
    header.writeUInt32LE(0x04034b50);
    header.writeUInt16LE(20, 4);
    header.writeUInt16LE(33, 12); // DOS 日期 1980-01-01
    header.writeUInt32LE(crc32(bytes), 14);
    header.writeUInt32LE(bytes.length, 18);
    header.writeUInt32LE(bytes.length, 22);
    header.writeUInt16LE(name.length, 26);
    const central = Buffer.alloc(46);
    central.writeUInt32LE(0x02014b50);
    central.writeUInt16LE(20, 4);
    header.copy(central, 6, 4, 30);
    central.writeUInt32LE(offset, 42);
    entries.push(header, name, bytes);
    directory.push(central, name);
    offset += header.length + name.length + bytes.length;
  }
  const index = Buffer.concat(directory);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50);
  end.writeUInt16LE(directory.length / 2, 8);
  end.writeUInt16LE(directory.length / 2, 10);
  end.writeUInt32LE(index.length, 12);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...entries, index, end]);
}

function officePackage(main, parts) {
  const overrides = Object.entries(parts).map(([path, { type }]) =>
    `<Override PartName="/${path}" ContentType="application/vnd.openxmlformats-officedocument.${type}+xml"/>`);
  return zip({
    "[Content_Types].xml": `<Types xmlns="${office}/package/2006/content-types">
      <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
      ${overrides.join("")}</Types>`,
    "_rels/.rels": `<Relationships xmlns="${office}/package/2006/relationships">
      <Relationship Id="rId1" Type="${relationships}/officeDocument" Target="${main}"/>
      </Relationships>`,
    ...Object.fromEntries(Object.entries(parts).map(([path, { content }]) => [path, content])),
    ...(main === "xl/workbook.xml" ? {
      "xl/_rels/workbook.xml.rels": `<Relationships xmlns="${office}/package/2006/relationships">
        <Relationship Id="rId1" Type="${relationships}/worksheet" Target="worksheets/sheet1.xml"/>
        </Relationships>`,
    } : {}),
  });
}

function docx() {
  return officePackage("word/document.xml", {
    "word/document.xml": {
      type: "wordprocessingml.document.main",
      content: `<w:document xmlns:w="${office}/wordprocessingml/2006/main"><w:body>
        <w:p><w:r><w:t>织档 01</w:t></w:r></w:p>
        <w:p><w:r><w:br w:type="page"/></w:r><w:r><w:t>织档 02</w:t></w:r></w:p>
        <w:sectPr><w:pgSz w:w="11906" w:h="16838"/></w:sectPr>
        </w:body></w:document>`,
    },
  });
}

function xlsx() {
  const namespace = `${office}/spreadsheetml/2006/main`;
  return officePackage("xl/workbook.xml", {
    "xl/workbook.xml": {
      type: "spreadsheetml.sheet.main",
      content: `<workbook xmlns="${namespace}" xmlns:r="${relationships}">
        <sheets><sheet name="FW" sheetId="1" r:id="rId1"/></sheets></workbook>`,
    },
    "xl/worksheets/sheet1.xml": {
      type: "spreadsheetml.worksheet",
      content: `<worksheet xmlns="${namespace}"><sheetData>
        <row r="1"><c r="A1" t="inlineStr"><is><t>织档</t></is></c><c r="B1"><v>42</v></c></row>
        <row r="2"><c r="B2"><v>7</v></c></row></sheetData></worksheet>`,
    },
  });
}

function dxf() {
  const header = [0, "SECTION", 2, "HEADER", 9, "$ACADVER", 1, "AC1009", 0, "ENDSEC"];
  const layers = [0, "SECTION", 2, "TABLES",
    0, "TABLE", 2, "LTYPE", 70, 1, 0, "LTYPE", 2, "CONTINUOUS", 70, 0,
    3, "Solid line", 72, 65, 73, 0, 40, 0, 0, "ENDTAB",
    0, "TABLE", 2, "LAYER", 70, 1,
    0, "LAYER", 2, "walls", 70, 0, 62, 7, 6, "CONTINUOUS", 0, "ENDTAB", 0, "ENDSEC"];
  const entities = [0, "SECTION", 2, "ENTITIES",
    0, "LINE", 8, "walls", 10, 10, 20, 10, 11, 13, 21, 14,
    0, "CIRCLE", 8, "walls", 10, 20, 20, 25, 40, 5, 0, "ENDSEC", 0, "EOF"];
  return Buffer.from([...header, ...layers, ...entities, ""].join("\r\n"), "ascii");
}

const ofdNamespace = 'xmlns:ofd="http://www.ofdspec.org/2016"';

function ofdPages(mode) {
  const page = (index) => {
    const delta = mode === "overlap" && index === 1 ? "0 0 0 0" : "5 5 5 5";
    const object = mode === "blank" && index === 1 ? "" :
      `<ofd:TextObject ID="${index + 4}" Boundary="15 20 40 14" Font="3" Size="5">
        <ofd:TextCode X="0" Y="6" DeltaX="${delta}">FW 0${index}</ofd:TextCode>
      </ofd:TextObject>`;
    return `<ofd:Page ${ofdNamespace}><ofd:Content>
      <ofd:Layer ID="${index + 6}">${object}</ofd:Layer></ofd:Content></ofd:Page>`;
  };
  return zip({
    "OFD.xml": `<ofd:OFD ${ofdNamespace} Version="1.0" DocType="OFD"><ofd:DocBody>
      <ofd:DocInfo><ofd:DocID>6e07aec154ac4fa5a0319a2cf5a80382</ofd:DocID></ofd:DocInfo>
      <ofd:DocRoot>Doc_0/Document.xml</ofd:DocRoot></ofd:DocBody></ofd:OFD>`,
    "Doc_0/Document.xml": `<ofd:Document ${ofdNamespace}><ofd:CommonData><ofd:MaxUnitID>8</ofd:MaxUnitID>
      <ofd:PageArea><ofd:PhysicalBox>0 0 120 80</ofd:PhysicalBox></ofd:PageArea>
      <ofd:PublicRes>PublicRes.xml</ofd:PublicRes></ofd:CommonData><ofd:Pages>
      <ofd:Page ID="1" BaseLoc="Pages/Page_0/Content.xml"/>
      <ofd:Page ID="2" BaseLoc="Pages/Page_1/Content.xml"/></ofd:Pages></ofd:Document>`,
    "Doc_0/PublicRes.xml": `<ofd:Res ${ofdNamespace} BaseLoc="Res"><ofd:Fonts>
      <ofd:Font ID="3" FontName="Helvetica" FamilyName="Helvetica"/></ofd:Fonts></ofd:Res>`,
    "Doc_0/Pages/Page_0/Content.xml": page(1),
    "Doc_0/Pages/Page_1/Content.xml": page(2),
  });
}

function le32(value) {
  const bytes = Buffer.alloc(4);
  bytes.writeUInt32LE(value);
  return bytes;
}

function riffChunk(type, content) {
  const padding = Buffer.alloc(content.length % 2);
  return Buffer.concat([Buffer.from(type), le32(content.length), content, padding]);
}

function riffList(type, form, chunks) {
  return riffChunk(type, Buffer.concat([Buffer.from(form), ...chunks]));
}

function wav() {
  const format = Buffer.alloc(16);
  format.writeUInt16LE(1); // PCM
  format.writeUInt16LE(1, 2);
  format.writeUInt32LE(8000, 4);
  format.writeUInt32LE(16000, 8);
  format.writeUInt16LE(2, 12);
  format.writeUInt16LE(16, 14);
  const pcm = Buffer.alloc(16000);
  for (let sample = 0; sample < 8000; sample += 1) {
    pcm.writeInt16LE(Math.round(10000 * Math.sin(2 * Math.PI * sample * 440 / 8000)), 2 * sample);
  }
  return riffList("RIFF", "WAVE", [riffChunk("fmt ", format), riffChunk("data", pcm)]);
}

function avi() {
  const width = 32;
  const height = 24;
  const frameBytes = width * height * 3;
  const main = Buffer.alloc(56);
  main.writeUInt32LE(500000); // 每帧微秒数
  main.writeUInt32LE(frameBytes * 2, 4);
  main.writeUInt32LE(2, 16);
  main.writeUInt32LE(1, 24);
  main.writeUInt32LE(frameBytes, 28);
  main.writeUInt32LE(width, 32);
  main.writeUInt32LE(height, 36);

  const stream = Buffer.alloc(56);
  stream.write("vidsDIB ");
  stream.writeUInt32LE(1, 20); // 时间刻度
  stream.writeUInt32LE(2, 24); // 每秒刻度数
  stream.writeUInt32LE(2, 32);
  stream.writeUInt32LE(frameBytes, 36);
  stream.writeUInt32LE(0xffffffff, 40);
  stream.writeUInt16LE(width, 52);
  stream.writeUInt16LE(height, 54);

  const bitmap = Buffer.alloc(40);
  bitmap.writeUInt32LE(bitmap.length);
  bitmap.writeUInt32LE(width, 4);
  bitmap.writeUInt32LE(height, 8);
  bitmap.writeUInt16LE(1, 12);
  bitmap.writeUInt16LE(24, 14);
  bitmap.writeUInt32LE(frameBytes, 20);

  const info = riffList("LIST", "hdrl", [
    riffChunk("avih", main),
    riffList("LIST", "strl", [riffChunk("strh", stream), riffChunk("strf", bitmap)]),
  ]);
  const red = Buffer.alloc(frameBytes).fill(Buffer.from([0, 0, 255]));
  const blue = Buffer.alloc(frameBytes).fill(Buffer.from([255, 0, 0]));
  return riffList("RIFF", "AVI ", [
    info,
    riffList("LIST", "movi", [riffChunk("00db", red), riffChunk("00db", blue)]),
  ]);
}

const glyphs = {
  T: [31, 4, 4, 4, 4, 4, 4],
  S: [15, 16, 16, 14, 1, 1, 30],
  E: [31, 16, 16, 30, 16, 16, 31],
  1: [4, 12, 4, 4, 4, 4, 14],
  2: [14, 17, 1, 2, 4, 8, 31],
  3: [30, 1, 1, 14, 1, 1, 30],
  " ": [0, 0, 0, 0, 0, 0, 0],
};

function pngChunk(type, data) {
  const payload = Buffer.concat([Buffer.from(type), data]);
  const length = Buffer.alloc(4);
  length.writeUInt32BE(data.length);
  const checksum = Buffer.alloc(4);
  checksum.writeUInt32BE(crc32(payload));
  return Buffer.concat([length, payload, checksum]);
}

function png(text) {
  const width = 520;
  const height = 112;
  const stride = width + 1;
  const scanlines = Buffer.alloc(stride * height, 255);
  for (let y = 0; y < height; y += 1) scanlines[y * stride] = 0; // 不应用 PNG 行滤波
  const scale = 8;
  for (const [letter, character] of [...text].entries()) {
    for (const [y, row] of glyphs[character].entries()) {
      for (let x = 0; x < 5; x += 1) {
        if ((row & (16 >> x)) === 0) continue;
        const left = 25 + (letter * 7 + x) * scale;
        for (let dy = 0; dy < scale; dy += 1) {
          const start = (28 + y * scale + dy) * stride + 1 + left;
          scanlines.fill(0, start, start + scale);
        }
      }
    }
  }
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width);
  header.writeUInt32BE(height, 4);
  header[8] = 8; // 每像素 8 位灰度
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    pngChunk("IHDR", header), pngChunk("IDAT", deflateSync(scanlines)), pngChunk("IEND", Buffer.alloc(0)),
  ]);
}

export function buildFixtures() {
  const document = docx();
  const drawing = dxf();
  const audio = wav();
  return new Map([
    ["office-doc", document],
    ["office-sheet", xlsx()],
    ["office-damaged", document.subarray(0, 64)],
    ["cad-good", drawing],
    ["cad-damaged", drawing.subarray(0, -20)],
    ["ofd-good", ofdPages("normal")],
    ["ofd-blank", ofdPages("blank")],
    ["ofd-overlap", ofdPages("overlap")],
    ["video-good", avi()],
    ["audio-good", audio],
    ["media-damaged", audio.subarray(0, 44)],
    ["ocr-good", png("TEST 123")],
    ["ocr-blank", png("")],
  ]);
}
