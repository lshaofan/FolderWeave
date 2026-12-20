const source = Object.freeze({
  origin: "tests/preview/formats.mjs",
  assets: "仓库内原创测试标记、数值、几何与位图，没有第三方文件或嵌入资产",
});

const syntheticLicense = Object.freeze({
  origin: "project-synthetic",
  thirdPartyLicenseRequirements: Object.freeze([]),
  projectLicense: "pending",
  redistribution: "explicit-authorization-required",
  reviewTask: "J02",
});

function sample(id, format, filename, expected) {
  return Object.freeze({ id, format, filename, source, license: syntheticLicense, expected: Object.freeze(expected) });
}

export const samples = Object.freeze([
  sample("office-doc", "DOCX", "Office. 合成 文档.docx", { pages: ["织档 01", "织档 02"] }),
  sample("office-sheet", "XLSX", "Office. 合成 表格.xlsx", { cells: { A1: "织档", B1: 42, B2: 7 } }),
  sample("office-damaged", "DOCX", "Office. 截断.docx", { error: "invalid-input" }),
  sample("cad-good", "DXF", "CAD. 双图元.dxf", { bounds: [10, 10, 25, 30], length: 5, layer: "walls", radius: 5 }),
  sample("cad-damaged", "DXF", "CAD. 截断.dxf", { error: "invalid-input" }),
  sample("ofd-good", "OFD", "OFD. 合成 两页.ofd", { pages: ["FW 01", "FW 02"] }),
  sample("ofd-blank", "OFD", "OFD. 白页.ofd", { invalidRender: "blank-page" }),
  sample("ofd-overlap", "OFD", "OFD. 叠字.ofd", { invalidRender: "overlapping-text" }),
  sample("video-good", "AVI", "影音. 两帧.avi", { size: [32, 24], fps: 2, colors: ["red", "blue"] }),
  sample("audio-good", "WAV", "影音. 正弦.wav", { sampleRate: 8000, frames: 8000, toneHz: 440 }),
  sample("media-damaged", "WAV", "影音. 截断.wav", { error: "invalid-input" }),
  sample("ocr-good", "PNG", "OCR. 合成 图像.png", { size: [520, 112], text: "TEST 123" }),
  sample("ocr-blank", "PNG", "OCR. 白图.png", { invalidRender: "blank-page" }),
]);
