import { execFileSync } from "node:child_process";
import { readdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { compiler, compareNotices, verifyBundle } from "./legal-policy.mjs";
import { verifyBetaSources } from "./installer-macos.mjs";

export function inspectEmbedded(bytes, assets, sbom) {
  const binary = bytes.toString("latin1");
  if (!binary.includes(compiler.commit)) throw Error("程序未匹配已审核的 Rust 编译器");
  const versions = new Set(sbom.components.map(c => c.name + "-" + c.version));
  // 源路径是补充证据，不能替代依赖闭包或链接图。
  const observed = new Set(Array.from(binary.matchAll(/\/([\w-]+-\d+\.\d+\.\d+[a-zA-Z0-9+.-]*)\/src\//g), m => m[1]));
  if (!observed.size) throw Error("未找到可核对的 Rust 来源标记");
  for (const id of observed) if (!versions.has(id)) throw Error("SBOM 缺少程序来源 " + id);
  if (!assets.length) throw Error("缺少前端产物");
  for (const name of assets) if (!binary.includes("assets/" + name)) throw Error("缺少前端资源 " + name);
  return { observed: observed.size, assets: assets.length };
}

// 读取 Vite 静态字符串的真实转义结果，不执行前端生成的 JavaScript。
export async function verifyNoticeChunk(source) {
  const { default: ts } = await import("../desktop/node_modules/typescript/lib/typescript.js");
  const file = ts.createSourceFile("notice.js", source, ts.ScriptTarget.Latest, false, ts.ScriptKind.JS);
  const [statement, exported] = file.statements;
  const declaration = statement && ts.isVariableStatement(statement) && statement.declarationList.declarations[0];
  const specifier = exported && ts.isExportDeclaration(exported) && exported.exportClause?.elements?.[0];
  if (file.parseDiagnostics.length || file.statements.length !== 2 || !declaration || !specifier ||
      statement.declarationList.declarations.length !== 1 || !(statement.declarationList.flags & ts.NodeFlags.Const) ||
      exported.moduleSpecifier || !ts.isNamedExports(exported.exportClause) || exported.exportClause.elements.length !== 1 ||
      !ts.isIdentifier(declaration.name) || specifier.name.text !== "default" ||
      specifier.propertyName?.text !== declaration.name.text || !declaration.initializer ||
      !ts.isStringLiteralLike(declaration.initializer)) throw Error("离线许可分块不是静态文本导出");
  compareNotices(declaration.initializer.text);
}

async function check(app) {
  const contents = join(app, "Contents");
  const legal = join(contents, "Resources/Legal");
  verifyBundle(legal);
  const version = JSON.parse(readFileSync(new URL("../package.json", import.meta.url))).version;
  verifyBetaSources(legal, version);
  const sbom = JSON.parse(readFileSync(join(legal, "sbom.json")));
  const exe = join(contents, "MacOS/folderweave");
  const deps = execFileSync("/usr/bin/otool", ["-L", exe], { encoding: "utf8" }).trim().split("\n").slice(1);
  if (!deps.length || deps.some(d => !/^\s*\/(usr\/lib|System\/Library)\//.test(d))) throw Error("需要审核新增动态库");
  const dist = fileURLToPath(new URL("../desktop/dist/assets/", import.meta.url));
  const assets = readdirSync(dist).filter(name => /\.(js|css|svg|png|woff2?)$/.test(name));
  const chunks = assets.filter(name => name.endsWith(".js") && readFileSync(join(dist, name)).includes("cargo/rustc-demangle@0.1.28"));
  if (chunks.length !== 1) throw Error("关于页未嵌入唯一的离线声明资源");
  await verifyNoticeChunk(readFileSync(join(dist, chunks[0]), "utf8"));
  const result = inspectEmbedded(readFileSync(exe), assets, sbom);
  console.log("实际程序的 Rust 来源标记、前端资源与系统动态库已核对", result, deps.length);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  if (process.argv.length !== 3) throw Error("需要指定已构建的 .app");
  await check(resolve(process.argv[2]));
}
