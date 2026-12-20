# 织档 FolderWeave 跨平台可行性

> 历史调研。阶段标记与备选方案不构成产品承诺。当前范围以[一期冻结清单](../../docs-dev/decisions.md)为准。

> 前期研究记录。织档已确定使用 Tauri 2 + Rust，纯本地运行。现行范围见[技术架构](../../docs-dev/architecture.md)和[开发计划](../../docs-dev/roadmap.md)。

查证日期为 2026 年 12 月 20 日。本文以官方文档、上游源码和产品官网为依据，给出选型与验证计划。

## 首选 Tauri 2 + Rust

案序官网展示了按实际项目文件夹生成思维导图、跨项目按名搜索、版本归组、文件预览和文件夹模板。织档可用「选择目录 → 浏览目录树和关系图 → 检索 → 预演整理 → 执行 → 安全撤销」验证选型。关系图和预演由前端渲染，文件读取、变更计划校验和执行留在本机核心。首轮文件预览可验证文本、图片与用系统默认应用打开，Office/CAD 预览作为单独的兼容性工作。 [案序官网](https://anxuapp.com/)

| 栈 | 对织档的影响 | 建议 |
| --- | --- | --- |
| **Tauri 2 + Rust + TypeScript/Vite** | 系统 WebView 渲染自有界面，Windows 使用 WebView2，macOS 使用 WKWebView。Rust 核心可独立验证规则与文件操作，官方工具链可生成 Windows 安装程序及 Apple Silicon、Intel 目标制品。系统 WebView 的主要代价是跨引擎验证，尤其是关系图、滚动、拖拽、键盘和中文输入。 | 首选，前端先实现目录、搜索和计划预览，文件操作走窄接口。 [进程模型](https://v2.tauri.app/concept/process-model/) · [WebView 版本](https://v2.tauri.app/reference/webview-versions/) · [官方构建矩阵](https://github.com/tauri-apps/tauri-action) |
| **Electron + TypeScript + Forge** | 自带 Chromium 和 Node.js，适合优先统一渲染能力、以 TypeScript 快速验证桌面交互。主进程保留文件权限，渲染进程开启沙箱，用隔离的 preload 暴露少量 IPC。Forge 可构建 macOS Universal。安装体积和冷启动用相同垂直切片实测，运行时安全更新跟随 Electron 版本支持窗口。 | 如果系统 WebView 使核心交互在目标版本上反复失效，可保留 Web 前端并对比 Electron；文件写入安全门槛相同。 [Electron 进程模型](https://www.electronjs.org/docs/latest/tutorial/process-model) · [沙箱](https://www.electronjs.org/docs/latest/tutorial/sandbox) · [Forge](https://www.electronforge.io/core-concepts/why-electron-forge) · [发布支持](https://www.electronjs.org/docs/latest/tutorial/electron-timelines) |
| **Avalonia + .NET** | 官方支持 Windows 与 macOS arm64/x64，Windows 用 Win32，macOS 有自己的原生后端。界面可以走 XAML 与 .NET，需另行验证关系图控件、辅助功能及平台交付。 | 团队已有 C# 和 XAML 积累时可评估。 [支持矩阵](https://docs.avaloniaui.net/docs/supported-platforms) · [Windows 集成](https://docs.avaloniaui.net/docs/platform-specific-guides/windows) |

把规则匹配和操作计划做成脱离 Tauri 的 Rust 模块。平台适配器负责目录选择、授权、路径、监控和执行，前端只提交目录标识和用户确认的计划标识。Tauri capabilities 约束窗口及 WebView 可调用的命令，显式收紧自注册命令的访问范围，同时在 Rust 入口独立校验授权根目录、文件状态和计划一致性。 [Tauri capabilities](https://v2.tauri.app/security/capabilities/) · [命令 scope](https://v2.tauri.app/security/scope/)

## 文件操作与故障恢复

- **从用户选择的根目录工作。** 扫描时默认跳过符号链接、Windows junction 等可能跳出根目录的重解析点、macOS 应用包和不可读取条目。写入前复核目录授权、源身份及目标的实际父目录，在平台支持时用文件句柄固定身份。对大目录分批返回元数据，提供取消和逐项错误。macOS 的 Desktop、Documents、Downloads、外置和网络卷都可能涉及系统隐私控制，授权被拒时提示对应目录。 [Windows 重解析点](https://learn.microsoft.com/en-us/windows/win32/fileio/reparse-points) · [Apple 目录隐私控制](https://developer.apple.com/documentation/devicemanagement/privacypreferencespolicycontrol/services-data.dictionary) · [Apple 沙箱文件访问](https://developer.apple.com/documentation/security/accessing-files-from-the-macos-app-sandbox)
- **预演与执行共用条件。** 预演展示源、目标、动作及冲突。Windows 使用 Unicode 路径 API，验证保留名称、末尾空格或点、深路径和系统设置依赖。macOS 同时验证默认 APFS 和大小写敏感卷。用真实磁盘验证中文、emoji、组合字符、仅大小写变化及目标重名，保留原始文件名，把碰撞交给目标文件系统和拒绝覆盖的底层操作判定。 [Windows 文件命名](https://learn.microsoft.com/en-us/windows/win32/fileio/naming-a-file) · [Windows 长路径](https://learn.microsoft.com/en-us/windows/win32/fileio/maximum-file-path-limitation) · [Apple 文件系统格式](https://support.apple.com/guide/disk-utility/file-system-formats-dsku19ed921c/mac)
- **先做同卷普通文件移动和改名。** Rust `std::fs::rename` 可覆盖目标且跨挂载点会失败，不能承担无覆盖操作。macOS 验证 `RENAME_EXCL` 与卷能力，Windows 验证同卷 `MoveFileExW` 的无替换用法并处理文件被占用。源被替换或目标在预演后被占用时按冲突跳过。跨卷、网络共享和仅云端占位文件先显示范围外原因。跨卷后续需验证目标临时文件写入、持久化、必要的内容和元数据核对、无覆盖确认和源删除前的身份复核。磁盘满、拔盘、进程退出时保留可恢复状态。 [Rust rename](https://doc.rust-lang.org/std/fs/fn.rename.html) · [Apple 独占重命名](https://developer.apple.com/documentation/foundation/urlresourcevalues/volumesupportsexclusiverenaming) · [Windows MoveFileExW](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-movefileexw) · [Apple 文件占位机制](https://developer.apple.com/documentation/fileprovider/nonreplicated-file-provider-extension)
- **记录变更与恢复。** 每条操作执行前持久化意图、操作后记录结果，重启后按实际磁盘状态核对未完成项。撤销前复核当前文件身份、原位置及授权，有冲突再由用户处理。索引从磁盘重建，监控事件只触发增量刷新。Apple FSEvents 与 Windows 目录通知均有需要重新枚举目录的情形，事件积压、丢失或根目录移动时应触发范围重扫。 [Apple FSEvents](https://developer.apple.com/library/archive/documentation/Darwin/Conceptual/FSEvents_ProgGuide/UsingtheFSEventsFramework/UsingtheFSEventsFramework.html) · [Windows ReadDirectoryChangesW](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-readdirectorychangesw)

## 分发与验收矩阵

| 目标 | 建议制品与渠道 | 发布前实测 |
| --- | --- | --- |
| Windows 11 x64 | Windows 上构建 NSIS `-setup.exe`。签署应用和安装包并加受信时间戳，证书方案按项目实体可用性选 Microsoft Artifact Signing 或受信 CA。英文与中文安装、WebView2 引导、离线部署分别验证，确认有离线安装需求再提供内嵌 Runtime 的制品。 | 干净 Windows 11 x64、标准账户、浏览器下载、安装及升级卸载，覆盖 SmartScreen、Smart App Control、WebView2 缺失场景和 NTFS 文件占用。Windows 10 22H2 常规服务已结束，仅在明确有用户需求时单独约定并验证兼容。Windows ARM64 留作后续原生制品。 [Tauri Windows 安装器](https://v2.tauri.app/distribute/windows-installer/) · [Microsoft 应用签名](https://learn.microsoft.com/en-us/windows/apps/develop/smart-app-control/code-signing-for-smart-app-control) · [SignTool 时间戳](https://learn.microsoft.com/en-gb/windows/win32/seccrypto/using-signtool-to-sign-a-file) · [Windows 生命周期](https://learn.microsoft.com/en-us/windows/release-health/supported-versions-windows-client) |
| macOS Apple Silicon | 先生成 `aarch64-apple-darwin` `.dmg`。采用 Developer ID Application、Hardened Runtime、`notarytool` 公证和票据装订。 | Apple Silicon 真机覆盖当前 macOS 27 及计划兼容的最低版本，验证 Finder 安装、在线与离线 Gatekeeper、目录授权拒绝和重启后的表现。 [Tauri DMG](https://v2.tauri.app/distribute/dmg/) · [Apple 公证](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution) · [macOS 27 设备清单](https://support.apple.com/en-us/127255) |
| macOS Intel | 先生成 `x86_64-apple-darwin` `.dmg`，采用相同签名公证流程。后续可试 `universal-apple-darwin`，用 `lipo -archs` 检查主程序及内嵌二进制。 | 用 Intel 真机覆盖 Sequoia 15，以及支持升级的设备上的 Tahoe 26。Rosetta 用于补充调试。最低 macOS 版本在固定 Tauri、依赖和构建 SDK 后，以真机通过的 WKWebView 和文件能力确定。 [Tauri 官方构建矩阵](https://github.com/tauri-apps/tauri-action) · [Apple Universal 二进制](https://developer.apple.com/documentation/apple-silicon/building-a-universal-macos-binary) · [Tahoe 设备清单](https://support.apple.com/en-us/122867) · [Apple 系统兼容入口](https://support.apple.com/en-us/102662) |

CI 固定 Rust、Node、Tauri、锁文件和 Runner 版本，按 Windows x64、macOS arm64/x86_64 分别构建。发行物验证发布者身份、实际 CPU 架构、包签名、公证和安装后版本。主路径用同一套源目录和预期结果覆盖三类真机，包括大目录、长文件名、并发改动、目标冲突、撤销以及执行后进程中断恢复。性能记录同一树规模下的首次出结果、索引完成、搜索响应和峰值内存。CI 编译成功与签名校验分别记录，支持承诺由对应硬件上的安装和文件行为决定。 [GitHub Runner 镜像与架构](https://docs.github.com/en/actions/how-tos/write-workflows/choose-where-workflows-run/choose-the-runner-for-a-job)

首版可通过项目的 Release 页面提供下载。织档不主动检查更新，手动导入离线包时，配置独立的更新包签名、公钥与密钥恢复策略，同时维护平台代码签名和公证。Mac App Store 如纳入范围，另行验证 App Sandbox、用户选择文件权限及跨启动使用的 security-scoped bookmark。 [Tauri Updater](https://v2.tauri.app/plugin/updater/) · [Apple 分发渠道](https://developer.apple.com/macos/distribution) · [Apple 沙箱文件访问](https://developer.apple.com/documentation/security/accessing-files-from-the-macos-app-sandbox)

## 开源许可和移动端边界

- 织档的开源许可证待选。Tauri 代码采用 MIT 或 Apache-2.0 的许可选择，Electron 与 Avalonia 核心为 MIT。出包前按锁文件为实际分发的 crates、npm 包、图标、字体、运行时和示例素材核对许可与通知，保留对应版权和许可文件；WebView2 如随包分发，再按选定的 Microsoft 分发方式核对条款。案序仅提供产品功能参考，织档自行设计界面、文案与素材。 [Tauri 许可](https://github.com/tauri-apps/tauri#licenses) · [Electron 许可证](https://github.com/electron/electron/blob/main/LICENSE) · [Avalonia 许可证](https://github.com/AvaloniaUI/Avalonia/blob/main/licence.md) · [Microsoft WebView2 运行时分发](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution)
- **Android** 可使用 Tauri 2 的 Android 宿主，文件层用 Android Storage Access Framework。用 `ACTION_OPEN_DOCUMENT_TREE` 取得用户选定目录的 URI 并处理持久授权、授权撤销、provider 支持的操作和长目录扫描性能。Android 11 起禁止通过该接口选择内置存储根目录、部分 SD 卡根目录和系统 Download 目录，另有限制 `Android/data` 和 `Android/obb`。适合先验证用户授权范围内的浏览、搜索、导入与预演，再评估实际移动及撤销能力。 [Tauri 前置环境](https://v2.tauri.app/start/prerequisites/#android) · [Android SAF](https://developer.android.com/training/data-storage/shared/documents-files)
- **HarmonyOS 原生** 需要单独验证 ArkTS/ArkUI 宿主。华为文档提供 `DocumentViewPicker` 的选取和临时权限，持久授权需要单独处理，文件夹选择应探测设备能力。Tauri 官方平台清单未列 HarmonyOS，Rust 官方有 OpenHarmony 编译目标，可把纯规则模块的复用当作单独原型。先验证目标真机、SDK、URI 授权、读写及重启后访问，再决定文件操作覆盖和应用市场上架路线。 [华为文件选择器](https://developer.huawei.com/consumer/cn/doc/harmonyOS-guides/select-user-file/) · [华为持久授权](https://developer.huawei.com/consumer/en/doc/harmonyos-guides-V5/file-persistpermission-V5/) · [Tauri 上游平台清单](https://github.com/tauri-apps/tauri#platforms) · [Rust OpenHarmony 目标](https://doc.rust-lang.org/rustc/platform-support/openharmony.html)

移动端和桌面优先共享可版本化的规则格式、匹配逻辑与测试样例。项目规则用相对目录和逻辑标识表达，设备路径、目录 URI、权限及执行日志由平台各自管理。后台常驻、目录监听及全盘整理需要单独定义各端产品能力。

## 进入实现前的验证

1. 固定 Tauri 2 与前端依赖，做一个包含原生目录选择、关系图浏览、异步索引、整理预演和一条可撤销同卷操作的切片。对三类目标执行同一数据集，至少覆盖二次执行、目标抢占、源改变、拒绝授权和中断恢复。
2. 由各目标硬件跑实际打包产物，记录构建版本、操作系统、WebView、卷格式、签名状态和运行结果。确认最低 macOS 版本、NTFS 与大小写敏感 APFS 行为、未授权及磁盘错误的提示，再对外声明支持范围。
3. 若 macOS WKWebView 与 Windows WebView2 均通过核心交互、数据完整性和分发验收，确定 Tauri 2。存在无法在支持范围内解决的渲染障碍时，用 Electron 跑同一切片，比较启动、安装体积、检索延迟和交付成本。

本次完成文档和官网核查。尚未构建任何平台制品、执行真机安装或测量性能。签名主体与凭据、最低 OS、离线 WebView2、文件夹授权持久化、可支持的卷及移动 API 都需后续实测确认。
