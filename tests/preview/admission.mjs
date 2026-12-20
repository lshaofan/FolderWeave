import { samples } from "./catalog.mjs";

// 这里只核对外部观测记录。调用方需从候选引擎的输出和独立的隔离观测取得证据。
export function assessPreview(observation) {
  const sample = samples.find(({ id }) => id === observation.inputId);
  const failures = [];
  if (!sample) failures.push("unregistered-input");
  if (sample && observation.sourceVerified !== true) failures.push("unverified-input");

  if (sample?.expected.error) {
    if (observation.status !== "rejected" || observation.error !== sample.expected.error) {
      failures.push("expected-input-error");
    }
  } else {
    if (observation.status !== "rendered") failures.push("missing-render");
    if (observation.contentMatches !== true) failures.push("content-mismatch");
    const { blankPage, overlappingText, expectedViewport } = observation;
    if ([blankPage, overlappingText, expectedViewport].some((value) => typeof value !== "boolean")) {
      failures.push("unverified-render");
    }
    if (blankPage === true) failures.push("blank-page");
    if (overlappingText === true) failures.push("overlapping-text");
    if (expectedViewport === false) failures.push("invalid-viewport");
    if (sample?.expected.invalidRender && !failures.includes(sample.expected.invalidRender)) {
      failures.push("expected-invalid-render");
    }
  }
  if (observation.writeScopeVerified !== true || !Array.isArray(observation.outsideWrites)) {
    failures.push("unverified-write-scope");
  }
  if (Array.isArray(observation.outsideWrites) && observation.outsideWrites.length > 0) {
    failures.push("outside-write");
  }
  return failures;
}
