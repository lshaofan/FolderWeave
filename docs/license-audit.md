# 开源分发许可审核报告（J02 / Q9 / Q116）

> **状态声明**：本报告为基于当前本地锁文件与仓库资产的**预审核证据**，候选目标许可为 **GPL-3.0-or-later**（对应冻结决策 Q9、Q116）。**未经项目维护者明确授权，本仓库不创建 `LICENSE` 文件，不宣告任何开源许可生效，也不执行公开发布。** 任何处于“待目标构建机核验”或“存在冲突”状态的制品均禁止分发。

## 1. 审核范围与证据来源

- Rust 锁文件：`Cargo.lock`（通过 `cargo tree --locked --offline --target aarch64-apple-darwin` 与本地 `$CARGO_HOME/registry/src` 离线核验）
- 前端锁文件：`pnpm-lock.yaml`、`desktop/package.json` 及 `node_modules/.pnpm`
- 字体、图标、解析器、样例、离线组件与本地 AI 运行时

## 2. Rust 依赖（`Cargo.lock`）

### 2.1 当前目标平台（`aarch64-apple-darwin` 活跃依赖闭包）

通过 `cargo tree --locked --offline --target aarch64-apple-darwin -e normal,build` 统计（298 个本地已缓存外部 Crate，全部参与当前 Apple Silicon Mac 构建或构建脚本）：

| 许可表达式 | 数量（去重 Crate） | GPL-3.0-or-later 兼容性 | 分发义务 |
| --- | ---: | --- | --- |
| `MIT OR Apache-2.0` / `Apache-2.0 OR MIT` / `MIT/Apache-2.0` / `Apache-2.0 / MIT` / `Apache-2.0 AND MIT` | 180 | 兼容（可选 MIT 或 Apache-2.0） | 保留版权声明、许可文本及 Apache-2.0 `NOTICE`（如有） |
| `MIT` | 50 | 兼容 | 保留版权与 MIT 许可声明 |
| `Unicode-3.0` / `(MIT OR Apache-2.0) AND Unicode-3.0` | 20 | 兼容（FSF 认可的 GPL 兼容许可） | 保留 Unicode 许可声明 |
| `Zlib OR Apache-2.0 OR MIT` / `MIT OR Apache-2.0 OR Zlib` / `MIT OR Zlib OR Apache-2.0` / `Zlib` | 17 | 兼容 | 保留 zlib / MIT 许可声明 |
| `Apache-2.0 WITH LLVM-exception`（含多许可组合） | 9 | 兼容 | 保留版权与 Apache-2.0 / LLVM 例外声明 |
| `Unlicense OR MIT` / `Unlicense/MIT` | 8 | 兼容 | 可选 MIT 或 Unlicense |
| `MPL-2.0` | 5 | 兼容（MPL-2.0 §3.3 明确允许与 GPL-3.0+ 组合） | 涉及 MPL-2.0 修改文件需提供对应源码并保留 MPL 声明 |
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

1. **Apple Silicon Mac 本地候选包（arm64 DMG）**：当前活跃依赖闭包与非代码资产全部与 `GPL-3.0-or-later` 兼容，无已知许可冲突。
2. **尚未放行项**：
   - 未经人工最终授权，不创建 `LICENSE` 文件，不对外宣告许可正式生效。
   - Windows / Intel Mac / Linux 跨平台依赖（194 个未缓存 Crate）须在对应平台实机补审后再构建与分发。
   - 后续如引入可选离线组件包（如 PDFium/LibreOffice/OCR 引擎），须逐件核对 GPLv3 兼容性与对应源码提供义务。
