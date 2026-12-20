import assert from "node:assert/strict";
import { test } from "node:test";
import { assessPreview } from "./admission.mjs";

test("有已登记的合成输入、可读画面和隔离证据才接受样本结果", () => {
  const observation = {
    inputId: "ofd-good",
    status: "rendered",
    sourceVerified: true,
    contentMatches: true,
    blankPage: false,
    overlappingText: false,
    expectedViewport: true,
    writeScopeVerified: true,
    outsideWrites: [],
  };
  assert.deepEqual(assessPreview(observation), []);
});

test("即使进程报告成功，白页、叠字、错误视口、越界写也同时阻断", () => {
  assert.deepEqual(assessPreview({
    inputId: "ofd-good",
    status: "rendered",
    sourceVerified: true,
    contentMatches: false,
    blankPage: true,
    overlappingText: true,
    expectedViewport: false,
    writeScopeVerified: true,
    outsideWrites: ["原件/意外输出.xml"],
  }), ["content-mismatch", "blank-page", "overlapping-text", "invalid-viewport", "outside-write"]);
});

test("未知来源或缺少观测证据的结果保持阻塞", () => {
  assert.deepEqual(assessPreview({ inputId: "unknown-licence", status: "rendered" }), [
    "unregistered-input", "content-mismatch", "unverified-render", "unverified-write-scope",
  ]);
});

test("破损输入报告结构化失败，空白与叠字对照不能当作正常输入通过", () => {
  const isolated = { sourceVerified: true, writeScopeVerified: true, outsideWrites: [] };
  assert.deepEqual(assessPreview({
    ...isolated, inputId: "office-damaged", status: "rejected", error: "invalid-input",
  }), []);
  assert.deepEqual(assessPreview({
    ...isolated, inputId: "office-damaged", status: "rendered", error: "invalid-input",
  }), ["expected-input-error"]);

  const cleanRender = {
    ...isolated, status: "rendered", contentMatches: true, blankPage: false,
    overlappingText: false, expectedViewport: true,
  };
  assert.deepEqual(assessPreview({ ...cleanRender, inputId: "ofd-blank" }), ["expected-invalid-render"]);
  assert.deepEqual(assessPreview({ ...cleanRender, inputId: "ofd-overlap" }), ["expected-invalid-render"]);
});

test("登记名称相同也必须核对输入来源，缺少隔离观测时拒绝", () => {
  const observation = {
    inputId: "cad-good", status: "rendered", sourceVerified: false,
    contentMatches: true, blankPage: false, overlappingText: false,
    expectedViewport: true, outsideWrites: [],
  };
  assert.deepEqual(assessPreview(observation), ["unverified-input", "unverified-write-scope"]);
});

test("白页和叠字对照要求明确的失败观测，缺失字段不能充当证据", () => {
  const clean = { sourceVerified: true, writeScopeVerified: true, outsideWrites: [],
    status: "rendered", contentMatches: true, expectedViewport: true };
  assert.deepEqual(assessPreview({
    ...clean, inputId: "ofd-blank", overlappingText: false,
  }), ["unverified-render", "expected-invalid-render"]);
  assert.deepEqual(assessPreview({
    ...clean, inputId: "ofd-overlap", blankPage: false, overlappingText: true,
  }), ["overlapping-text"]);
});
