# 织档分发许可核对

项目使用 [Apache-2.0](../LICENSE)，另见 [NOTICE](../NOTICE) 和 [AI-POLICY.md](../AI-POLICY.md)。后者不改变项目许可证。本页记录随包材料、分发范围及可复现检查，不构成法律意见。

## v0.2.0 · Apple Silicon

### 维护方法

用户入口见[第三方软件声明](../THIRD_PARTY_NOTICES.md)。本轮 Apple 芯片目标使用 Rust 1.101.0，编译器修订和每个输入的摘要见[审核基线](../resources/legal/reviewed/inputs.json)。清单含 337 项，其中标准库及相关组件占五项。

1. 使用锁定的 pnpm 软件包和已缓存的 Cargo 目标依赖。执行 `pnpm legal:check` 做离线输入核对，执行 `node scripts/beta-legal.mjs <全新目录>` 生成正式材料并与已审核内容比对。正式生成不更新基线。
2. 改动依赖、版本、工具链、图标或授权时，在仓库外或忽略的临时目录执行 `pnpm legal:propose <全新目录>`。提议目录仅供比对，不能用作签名输入。逐项核对来源、版本、许可证选择、版权、同版源码和新增义务，检查 SBOM 增删及来源。根据运行平台与功能特性，更新 `scripts/legal-policy.mjs` 的标准库映射及原始许可。不得把新增条目直接视作已授权。
3. 经复核再把候选目录的 `inputs.json`、`sbom.sha256`、`THIRD-PARTY-NOTICES.txt` 一起更新到 `resources/legal/reviewed/`。保留上游文本的原始字节和换行。执行 `FOLDERWEAVE_BETA_LEGAL_TEST_DIR="$PWD/.local/legal-test" node --test tests/beta-legal.test.mjs tests/legal-policy.test.mjs`，确认源码摘要、损坏拒绝及新旧文本一致。临时目录由执行者清理。
4. GitHub 预检核对输入，arm64 签名任务另外锁定 rustc 修订，先运行生成测试，再核对实际应用的动态库、二进制内的 Rust 来源标记、前端资源和离线许可分块。未审核输入或缺失材料将阻断签名。公证后还要核对安装镜像内的签名、票据和整个 Legal 目录。上述检查不代替人工核实授权或完整链接图。未覆盖的平台需另建对应材料。
5. 每次发布都要核实材料与成品。Evidence gaps 记录清单与最终链接范围的区别，以及 selectors 原包缺少顶层许可文件的情况。后者已按源码头补入 MPL 原文和对应源码。

### 复核记录

- Rust 标准库采用 [Rust 编译器固定修订](https://github.com/rust-lang/rust/blob/4fe83d837d4fb63f0c49e9bf5c74ea07cb8ced25/library/Cargo.lock)对应的锁文件。rust-std 采用对应修订 LICENSE-MIT，addr2line 0.27.1、gimli 0.34.0、hashbrown 0.17.1 采用各自同版上游 LICENSE-MIT，rustc-demangle 0.1.28 采用本机 Rust 1.100.1 COPYRIGHT-library.html 中同组件同版本的 MIT 文本。更新版本须重新比对来源和文件。

- selectors 0.41.0 的 Cargo 归档与 [Stylo 锁定修订的源码头](https://github.com/servo/stylo/blob/34d25f741765a0bdb894f8271852e633299352d8/selectors/lib.rs)均指向 MPL 2.0。生成器检查版本、修订和源码头，随包附完整许可与同版源码归档。
- 中文搜索从 [Unicode 16.0.0 归档](https://www.unicode.org/Public/16.0.0/ucd/Unihan.zip)的 Unihan_Readings.txt 提取五个字段，保留 [Unicode License v3](../resources/legal/pinyin-data/UNICODE-LICENSE.txt)。[生成方法](../crates/weave-app/data/README.md)记录输入摘要和转换步骤。生成器和输出同时锁定，已移除旧混合读音表及其 Rust 依赖。
- 本版按 [Xcode 协议第 2.2.A(ii) 节](https://www.apple.com/legal/sla/docs/xcode.pdf)使用 macOS SDK 开发，按 [Apple 开发者计划协议](https://developer.apple.com/support/terms/apple-developer-program-license-agreement/)的 Mac 应用商店外分发路径交付编译应用。第 2.2.A 节对其他 SDK 的分发限制明确排除 macOS SDK。此判断仅适用于本应用，不能据此单独散发 SDK 或生成绑定源码。
- 现用图标可追溯到 Git 提交 `75b4b52`，拖拽安装背景可追溯到 `4411f1d`。7 个图标已匹配项目的 A 方案设计交付件。2026-12-27 项目方确认安装镜像背景为项目制作或生成，可随项目分发。

### 清单与随包材料

- 离线入口为 `node scripts/beta-legal.mjs <尚不存在的输出目录>`。使用最终锁、目标平台、custom-protocol 特性及缓存。普通依赖和构建依赖合并统计，共 322 个外部 Rust 包、两个工作区库，另列主程序。另有 5 项标准库来源补充记录。这个范围大于最终链接进可执行文件的代码范围。
- 前端生产依赖包括 @tauri-apps/api、React、React DOM、scheduler、lucide-react，另列 Vite 注入的 modulepreload 运行时代码。保留 Lucide ISC 和 Feather MIT。分别记录 SQLite 3.50.2、Unihan 16.0.0。
- 应用内 `Contents/Resources/Legal/` 提供 LICENSE、NOTICE、THIRD-PARTY-NOTICES.txt、CycloneDX 格式 sbom.json 和 sources/。后者提供 option-ext、cssparser、cssparser-macros、dtoa-short、selectors 的同版 Cargo 源码包，可用 tar 解开，散列按 Cargo.lock 核验。覆盖构建期依赖不代表五个包全部链接进成品。
- 13 个 objc2 系列包的五个锁定修订采用相同的[上游声明](../resources/legal/objc2/LICENSE.md)。逐包核对许可选项，统一选择 MIT，附上游原文、[署名和 MIT 条款](../resources/legal/objc2/ATTRIBUTION.txt)。保留作者对 SDK 派生源码再分发的疑问，未取得 Apple 对第三方绑定源码的专项授权。应用只链接系统框架，发布校验在签名前后检查应用文件白名单和依赖路径，拒绝额外 SDK、绑定源码和库。不得将此结论扩展到分发绑定库、源码打包或其他平台。
- 成品中五份源码归档均由锁文件摘要固定。版本标签中的项目源码只包含依赖声明和锁文件，不含 objc2 源码或 Apple SDK。公证不作为授权依据。
- 复核采用配套许可文本的项目，以发布 SBOM 和通知中的 Evidence gaps 及固定上游修订为准。项目图标沿用原资源，DMG 背景来自 `resources/macos/dmg-background.png`，来源记录见上文。品牌评审稿不进入发布包。
- 若打包范围、许可或 SDK 条款变化，重新审查并生成安装包、摘要和通知。

<details>
<summary>早期版本核对记录，仅供追溯，以下统计和结论不适用于本候选</summary>

## 1. 审核范围与证据来源

- Rust 锁文件：`Cargo.lock`（通过 `cargo tree --locked --offline --target aarch64-apple-darwin` 与本地 `$CARGO_HOME/registry/src` 离线核验）
- 前端锁文件：`pnpm-lock.yaml`、`desktop/package.json` 及 `node_modules/.pnpm`
- 字体、图标、解析器、样例、离线组件与本地 AI 运行时

## 2. Rust 依赖（`Cargo.lock`）

### 2.1 旧版目标平台（`aarch64-apple-darwin` 活跃依赖闭包）

通过 `cargo tree --locked --offline --target aarch64-apple-darwin -e normal,build` 统计（298 个本地已缓存外部 Crate，全部参与当前 Apple Silicon Mac 构建或构建脚本）：

| 许可表达式 | 数量（去重 Crate） | GPL-3.0-or-later 兼容性 | 分发义务 |
| --- | ---: | --- | --- |
| `MIT OR Apache-2.0` / `Apache-2.0 OR MIT` / `MIT/Apache-2.0` / `Apache-2.0 / MIT` / `Apache-2.0 AND MIT` | 180 | 兼容（可选 MIT 或 Apache-2.0） | 保留版权声明、许可文本及 Apache-2.0 `NOTICE`（如有） |
| `MIT` | 50 | 兼容 | 保留版权与 MIT 许可声明 |
| `Unicode-3.0` / `(MIT OR Apache-2.0) AND Unicode-3.0` | 20 | 兼容（FSF 认可的 GPL 兼容许可） | 保留 Unicode 许可声明 |
| `Zlib OR Apache-2.0 OR MIT` / `MIT OR Apache-2.0 OR Zlib` / `MIT OR Zlib OR Apache-2.0` / `Zlib` | 17 | 兼容 | 保留 zlib / MIT 许可声明 |
| `Apache-2.0 WITH LLVM-exception`（含多许可组合） | 9 | 兼容 | 保留版权与 Apache-2.0 / LLVM 例外声明 |
| `Unlicense OR MIT` / `Unlicense/MIT` | 8 | 兼容 | 可选 MIT 或 Unlicense |
| `MPL-2.0` | 5 | 兼容（MPL-2.0 §3.3 明确允许与 GPL-3.0+ 组合） | 本次按实际版本提供对应源码及声明，含未修改包 |
| `BSD-3-Clause`（含 `AND MIT` / `/MIT`） | 4 | 兼容 | 保留三条款 BSD 声明 |
| `Apache-2.0` | 2 | 兼容（GPLv3 与 Apache-2.0 兼容） | 保留 Apache-2.0 文本及 `NOTICE` |
| `CC0-1.0` / `CC0-1.0 OR MIT-0 OR Apache-2.0` / `0BSD OR MIT OR Apache-2.0` | 3 | 兼容 | 极简或无额外声明义务 |

**结论（Apple Silicon Mac 闭包）**：`aarch64-apple-darwin` 构建路径下 **0 个 GPL-3.0-or-later 不兼容依赖**，**0 个专有或未知许可依赖**。

### 2.2 跨平台条件依赖（待目标平台构建机核验，当前禁止跨平台分发）

`Cargo.lock` 中另包含 **194 个**仅面向 Windows 或 Linux 目标平台的条件 Crate（例如 `ashpd@0.11.1`、`windows-*` 等），因本机仅在离线 Apple Silicon Mac 环境下构建，未下载至本地注册表缓存。

- **阻断约束**：在未于 Windows / Linux 目标构建机离线校验上述 194 个 Crate 的 `Cargo.toml` 许可字段前，**禁止分发 Windows 或 Linux 安装包**。

## 3. 前端与构建脚本依赖（`desktop/package.json` & `pnpm-lock.yaml`）

### 3.1 打包进入桌面运行时的生产依赖（4 项）

| 包名 | 版本范围 | 许可 | GPL-3.0-or-later 兼容性 |
| --- | --- | --- | --- |
| `react` | `^19.2.0` | MIT | 兼容 |
| `react-dom` | `^19.2.0` | MIT | 兼容 |
| `@tauri-apps/api` | `^2.9.0` | MIT OR Apache-2.0 | 兼容 |
| `lucide-react` | `^0.577.0` | ISC | 兼容 |

### 3.2 仅用于开发与测试的依赖（`node_modules/.pnpm` 全量 153 项）

- 151 项为 `MIT`（128）、`ISC`（8）、`Apache-2.0`（5）、`Apache-2.0 OR MIT`（3）、`BSD-2-Clause`（2）、`BSD-3-Clause`（2）、`MIT-0`（2）、`CC0-1.0`（1），全部兼容。
- 2 项特殊开发工具依赖（**不打入桌面运行时产物**）：
  - `caniuse-lite@1.0.30001835`：`CC-BY-4.0`（构建期浏览器数据表，仅 devDependency）。
  - `lru-cache@11.6.3`：`BlueOak-1.0.0`（测试/工具链内部依赖，仅 devDependency）。
- **结论**：运行时前端产物 100% 仅含宽松开源许可，无 GPL 冲突。

## 4. 非代码资产审核

| 资产类别 | 当前状态 | 许可与来源义务 |
| --- | --- | --- |
| 字体 | 仅使用操作系统原生系统字体栈（见 `DESIGN.md`），未随包捆绑第三方字体文件 | 无第三方字体分发义务 |
| 品牌图标 | `desktop/src-tauri/icons/*` 为仓库原创图标资产；界面线框图标来自 `lucide-react`（ISC） | 保留 `lucide-react` ISC 声明 |
| 专业解析器 | `crates/weave-preview` 与 `crates/weave-app` 内置解析器（ZIP/DXF/EXIF/WAV/MP4/PDF-OFD/Office 只读结构分析等）均为本项目纯 Rust 实现，复用上述已审 Crate | 随主仓库源码同许可分发 |
| 离线增强组件（D01） | 运行时按清单元数据校验 `license` 与 SHA-256；当前安装包未捆绑任何第三方闭源或未审组件二进制 | 新增官方离线组件前须单独走 J02 审核 |
| 本地 AI 模型（J03） | 仅保留脱网适配接口，仓库与安装包内 **0 个模型权重文件**，禁止静默下载 | 无模型分发义务 |
| 测试样例 | `tests/` 下全部为可复现合成样例与契约 JSON，不含任何真实用户数据或受版权保护文档 | 无外部版权限制 |

## 5. 总评与待人工确认项

1. **许可正式生效（Apache-2.0）**：经维护者明确授权，已创建根目录 `LICENSE`（Apache-2.0）、`NOTICE` 与独立反未授权 AI 训练声明 `AI-POLICY.md`。当前活跃依赖闭包（含 5 个未修改 `MPL-2.0` 传递 Crate，按 MPL-2.0 §3.3 组合）及非代码资产全部与 `Apache-2.0` 兼容，无已知冲突。
2. **持续合规项**：
   - Windows / Linux 条件依赖须随 CI 构建记录持续核查。
   - 后续如引入可选离线组件包（如 PDFium/LibreOffice/OCR 引擎），须逐件核对 Apache-2.0 兼容性与声明义务。

</details>
