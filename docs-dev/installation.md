# A16 离线安装样机

从仓库根目录执行。构建前按 [桌面工程](engineering.md)准备锁定的 pnpm 和 Cargo 依赖。以下构建只输出本地制品，使用预先准备的工具，关闭发布签名步骤。制品的默认输出目录是 `target/installer/`。输出目录已有同名制品时拒绝覆盖。在不同目录保存新候选，便于比较和复验。

## macOS Apple Silicon 与 Intel

安装路径保持 `FolderWeave.app`，应用标识保持 `org.folderweave.desktop`，原位拖拽升级仍能替换同名应用。中英文系统通过包内 `en.lproj`、`zh-Hans.lproj` 的 `InfoPlist.strings` 显示「织档 FolderWeave」。构建后在独立目录复制 DMG 内的应用，核对 `mdls -name kMDItemDisplayName -name kMDItemFSName`，再分别用 `mdfind -onlyin "$目录" "织档"` 与 `mdfind -onlyin "$目录" "FolderWeave"` 验证命中同一个路径。等待系统完成索引，不重置整盘索引。仅依据文件名的工具仍只读到英文。

当前日常验证只构建 Apple Silicon。准备 Xcode 命令行工具和 Rust 的 `aarch64-apple-darwin` 目标。

```sh
node scripts/installer-macos.mjs build
```

这条命令只构建 arm64 应用，直接复用本机 Cargo 的 `target/release`，再用系统 `hdiutil` 生成和校验 DMG。构建前后检查至少 45 GiB 可用空间。恢复 Intel 验证时另装 `x86_64-apple-darwin` 目标，显式传入 `build --arch=x64` 或 `build --arch=all`。Windows 独立构建，暂不执行。从已构建的候选应用重做映像可使用 `pack`。在 Apple Silicon 构建机上的默认输入如下。

```sh
node scripts/installer-macos.mjs pack arm64 target/release/bundle/macos/FolderWeave.app
node scripts/installer-macos.mjs pack x64 target/x86_64-apple-darwin/release/bundle/macos/FolderWeave.app
```

开发期间使用静默核验，避免测试窗口抢占当前桌面。构建时跳过 Finder 布局，核验时只读挂载、检查架构和包内资源、复制到隔离目录并复查，成功后清理副本。

```sh
FOLDERWEAVE_DMG_SKIP_FINDER_LAYOUT=1 node scripts/installer-macos.mjs build --arch=arm64 target/installer/quiet
version=$(node -p "require('./package.json').version")
node scripts/installer-macos.mjs verify arm64 "target/installer/quiet/FolderWeave-${version}-macos-arm64.dmg" --static
```

静默核验用系统 Spotlight 导入器的测试模式读取隔离副本，英文和简体中文的显示名都应为「织档 FolderWeave」。此检查不注册应用、不写索引，不能证明实际搜索命中。静默核验不启动应用，不能证明启动、窗口交互或数据库正常。不带选项的 `verify` 和 `--interactive` 都会启动应用，可能切换桌面。需要前台实测时，分别在匹配架构的桌面会话验收。Intel 使用 `x64` 和对应映像。

```sh
node scripts/installer-macos.mjs verify arm64 target/installer/FolderWeave-0.1.0-alpha.1-macos-arm64.dmg --interactive
```

验证入口校验映像，挂载为只读，将应用复制到隔离安装目录后卸载映像。脚本核对 Mach-O 架构、应用标识、13.3 最低版本声明和包内图标。将应用进程的 Home 和临时目录指向隔离目录，使用系统沙箱拒绝应用进程的 IP 出站，从独立工作目录启动。工作空间库落盘表明嵌入前端已完成工作空间 IPC。指定 `--interactive` 时，通过界面新建工作空间，输入 `离线 样机 é 64`，通过应用菜单退出，脚本随后核对存入的名称和数据库完整性。可用 `FOLDERWEAVE_INSTALLER_WORK_DIR` 指定证据目录，默认保存在仓库忽略区 `.local/installer/`。

系统沙箱用于本地启动检查。正式离线复验在断网的匹配原生机器上运行同一入口，并记录系统版本、实际架构以及通过系统 WebKit 打开的界面。Apple Silicon 上启动 x64 制品时记录 Rosetta；无法启动时保留失败日志。13.3 是制品最低版本要求，需要用相应系统复验。

## Windows x64

在 Windows x64 的原生 PowerShell 中使用原生 MSVC、Windows SDK、`x86_64-pc-windows-msvc` Rust 目标和已准备的 NSIS 构建工具。NSIS 如需外部构建工具，由 Tauri 在构建阶段准备，其缓存落在项目 target 下。

```powershell
.\scripts\installer-windows.ps1 -Build
```

生成每用户 NSIS 安装程序。应用依赖系统 Evergreen Microsoft Edge WebView2 Runtime。验证系统必须预装此运行时，或使用微软的独立离线安装程序在隔离环境中预先准备。织档安装程序不启动运行时下载。

使用全新的 Windows x64 测试账户或一次性 x64 来宾，断开其网卡后执行。验证会写入当前测试账户的安装记录及 WebView2、织档的本地应用数据。保留验证日志和事件记录后丢弃测试账户或回滚来宾环境。

```powershell
.\scripts\installer-windows.ps1 -DisposableGuest -Installer .\target\installer\FolderWeave-0.1.0-alpha.1-windows-x64-setup.exe
```

脚本记录 Windows 和 WebView2 版本及安装包 SHA-256，检测 WebView2 是否缺失，安装到隔离目录并核对已安装 EXE 的 PE 架构。启动后应出现工作空间页面，按提示新建指定名称并退出。重启后确认同名空间仍为当前空间。独立留存运行时缺失、安装失败或应用启动失败的日志。缺失用例使用没有安装运行时的隔离来宾。

## 复验记录

`pnpm test:installer` 检查 Windows 安装策略。macOS 上同时使用合成包测试错架构、映像可校验和同名制品冲突。

每次记录制品 SHA-256、包体、系统版本、架构、原生或转译、WebView 运行时和结果。Windows 交叉生成的 NSIS 制品还需 Windows 安装和交互证据。Intel 实机和最低 macOS 版本的结果分别记录。签名、公证、正式升级回退、卸载保留数据及发行许可由后续任务验证。

## 左侧常驻工作台框架、无目录项目、五大页面与数据包校验的 Apple Silicon 安装样机（batch19）

Apple M1 Max、macOS 27.3（26C62）、系统 WebKit 22626.1.17.11.6。运行 `node scripts/installer-macos.mjs build --arch=arm64 target/installer/batch19`（保留 `batch15`–`batch18`）。仅含 arm64，本地候选包 `FolderWeave-0.1.0-alpha.1-macos-arm64.dmg` 为 11,248,693 字节，SHA-256 为 `4069edeb78889105a0e4b98a90c8c1fa93432a0eb301d0d93673241c2f5d04c7`。

`verify arm64` 已核验单一 arm64 架构、映像校验、摘要、只读挂载与隔离安装，拒绝 IP 出站后原生启动，加载新版常驻左侧导航、工作台与离线农历/微图表/随手记便签、无目录建项目与安全新建/关联本地文件夹、项目 4 视图、待办列表/日历双视图、知识库与资料库双栏、本地设置中心 11 分区及严格 `folderweave-package.json` 数据包校验（同时完整保留 C04 快照与 C06 方案 B 护栏），创建隔离工作空间并通过 SQLite 完整性检查；验证临时目录已清理。该构建未做发行签名与公证，未构建 Windows 或 Intel 安装包。

## C06 方案 B（改名前受保护快照 + APFS 风险确认）的 Apple Silicon 安装样机（batch18）

Apple M1 Max、macOS 27.3（26C62）、系统 WebKit 22626.1.17.11.6。运行 `node scripts/installer-macos.mjs build --arch=arm64 target/installer/batch18`（保留 `batch15`、`batch16` 与 `batch17`）。仅含 arm64，本地候选包 `FolderWeave-0.1.0-alpha.1-macos-arm64.dmg` 为 10,459,063 字节，SHA-256 为 `f92033be351537bb97f9120d2304e0c302ea103cf76bc6f559d8428bf2ea6ff2`。

`verify arm64` 已核验单一 arm64 架构、映像校验、摘要、只读挂载与隔离安装，拒绝 IP 出站后原生启动，加载含 C06 方案 B 护栏（macOS APFS 单项改名前强制捕获并校验受保护 C04 快照 + 未默认勾选的 APFS 并发替换风险确认）的打包界面，创建隔离工作空间并通过 SQLite 完整性检查；验证临时目录已清理。该构建未做发行签名与公证，未构建 Windows 或 Intel 安装包。

## 全套功能中心、30 项宿主命令与四套主题的 Apple Silicon 安装样机（batch17）

Apple M1 Max、macOS 27.3（26C62）、系统 WebKit 22626.1.17.11.6。运行 `node scripts/installer-macos.mjs build --arch=arm64 target/installer/batch17`（保留 `batch15` 与 `batch16`）。仅含 arm64，本地候选包 `FolderWeave-0.1.0-alpha.1-macos-arm64.dmg` 为 10,411,967 字节，SHA-256 为 `dfb546dc8e6adedd4c3098d9106e5a7a1b9e1a1dfda699183e96ff014b80133f`。

`verify arm64` 已核验单一 arm64 架构、映像校验、摘要、只读挂载与隔离安装，拒绝 IP 出站后原生启动，加载含 7 大功能中心、30 项新 Tauri 宿主持久化命令与四套全局主题的打包界面，创建隔离工作空间并通过 SQLite 完整性检查；验证临时目录已清理。该构建维持 C06 原件改名只读预演，未做发行签名与公证，未构建 Windows 或 Intel 安装包。

## C04–J07 一期本地候选的 Apple Silicon 安装样机（batch16）

Apple M1 Max、macOS 27.0.1（26A434）、系统 WebKit 22625.1.29.11.28。运行 `node scripts/installer-macos.mjs build --arch=arm64 target/installer/batch16`（完整保留 `target/installer/batch15`）。仅含 arm64，本地候选包 `FolderWeave-0.1.0-alpha.1-macos-arm64.dmg` 为 9,004,867 字节，SHA-256 为 `66aadc61878fbbe26e8cef504a159647de70b50ee3e12883038348aef5a302a7`。

`verify arm64` 已核验单一 arm64 架构、映像校验、摘要、只读挂载与隔离安装，拒绝 IP 出站后原生启动，加载打包界面、创建隔离工作空间并通过 SQLite 完整性检查；验证临时目录已清理。该构建保持 C06 原件改名只读预演（禁用原件破坏性改名和撤销），未做发行签名和公证，未构建 Windows 或 Intel 安装包。

## C03 的 Apple Silicon 安装样机

Apple M1 Max、macOS 27.0.1（26A434）、系统 WebKit 22625.1.29.11.28。运行 `node scripts/installer-macos.mjs build --arch=arm64 target/installer/batch15`。仅 arm64，本地测试包 `FolderWeave-0.1.0-alpha.1-macos-arm64.dmg` 为 8,786,941 字节，SHA-256 为 `228e9d2fdf870ced8bfc2865f8d627d9668550c484fc864747154af7c089ae16`。

已核验摘要、只读挂载与隔离安装，拒绝 IP 出站后原生启动，加载打包界面，创建工作空间并通过 SQLite 完整性检查。锁屏期间未操作安装副本的前台窗口。[版本组与改名预演联测](engineering.md#版本组与单项改名联测)使用相同代码的独立 WKWebView 样机。该构建禁用原件改名和撤销。未做发行签名和公证。

## C02 的 Apple Silicon 安装样机

Apple M1 Max、macOS 27.0.1（26A434）、系统 WebKit 22625.1.29.11.28。运行 `node scripts/installer-macos.mjs build --arch=arm64 target/installer/batch14`。本地测试包 `FolderWeave-0.1.0-alpha.1-macos-arm64.dmg` 为 8,610,175 字节，SHA-256 为 `f7147f0250f492b19e6766f73c6872c84b26e70ae207862403587e3767dc2ee1`。

仅含 arm64。校验映像与摘要后只读挂载，在隔离目录安装、禁用 IP 出站，原生启动加载打包界面并创建工作空间，SQLite 完整性检查通过。锁屏期间未在安装副本上实测前台交互与系统打开文档。[文件变化复核与重连联测](engineering.md#文件变化复核与重连联测)使用同一源码的独立 WKWebView 样机。未做发行签名和公证。

## C01、C05 的 Apple Silicon 安装样机

Apple M1 Max、macOS 27.0.1（26A434）、系统 WebKit 22625.1.29.11.28。运行 `node scripts/installer-macos.mjs build --arch=arm64 target/installer/batch13`。文件 `FolderWeave-0.1.0-alpha.1-macos-arm64.dmg` 为 8,434,775 字节，SHA-256 为 `085477327404e9c91a25f178b9d643b03baaa9d1c670331a063c3163bf31abb3`。

只含 arm64。映像校验、只读挂载、隔离安装、禁止 IP 出站的原生启动、工作空间创建和 SQLite 完整性检查通过。锁屏期间未在安装副本中点击前台或触发系统文档打开。[项目副本与任务中心联测](engineering.md#项目副本与任务中心联测)使用单独的原生测试副本。未做发行签名、公证、Windows 或 Intel 安装包。

## B14 的 Apple Silicon 安装样机

Apple M1 Max、macOS 27.0.1（26A434）、系统 WebKit 22625.1.29.11.28。运行 `node scripts/installer-macos.mjs build --arch=arm64 target/installer/batch12` 生成 `FolderWeave-0.1.0-alpha.1-macos-arm64.dmg`，8,124,103 字节，SHA-256 为 `6a740707e021a8b6351de8e175aab3528306cf5b4ba8e401659a520599ceafe2`。

`verify arm64` 确认应用只有 arm64 架构。映像校验、只读挂载、隔离安装、禁止 IP 出站的原生启动、工作空间创建和 SQLite 完整性检查通过。锁屏期间未在安装副本中实测前台点击与系统打开文档事件。[B14 功能联测](engineering.md#目录总览与导航联测)使用另行构建的隔离测试副本。本轮没有构建 Intel 或 Windows 安装包，未做发行签名和公证。

## B11、B12、B13 的 Apple Silicon 安装样机

在 Apple M1 Max、macOS 27.0.1（26A434）、系统 WebKit 22625.1.29.11.28 上运行 `node scripts/installer-macos.mjs build --arch=arm64 target/installer/batch11`。本轮只生成 `FolderWeave-0.1.0-alpha.1-macos-arm64.dmg`，7,058,007 字节，SHA-256 为 `7d253c718917f5a21fef8c32e48c7997554b35e72fa80df6d6d65c7b064981e7`。仅用于本地测试，未做发行签名或公证。

`verify arm64` 验证了单一 arm64 架构、映像校验、只读挂载、隔离安装、禁止 IP 出站的原生启动、工作空间创建和 SQLite 完整性。锁屏期间未在安装副本中验证前台点击和系统文档打开事件。隔离 WKWebView 的双项目与重启实测另见[本批工程记录](engineering.md#命令面板收集箱与画布搜索)。验证副本、临时探针和项目调试产物已清理，保留依赖缓存与发布构建缓存。

## B08、B09、B10 的 Apple Silicon 安装样机

在 M1 Max、macOS 27.0.1（26A434）、系统 WebKit 22625.1.29.11.28 上使用 `node scripts/installer-macos.mjs build --arch=arm64 target/installer/batch10`。沿用 0.1.0-alpha.1 开发版本，仅生成 `FolderWeave-0.1.0-alpha.1-macos-arm64.dmg`，6,828,581 字节。SHA-256 为 `2df801f672289d19333ad59a6c877584d53c6b88c4fbcadda0172440fdb13c40`。未做发行签名和公证。

`verify arm64` 配合 `--interactive` 校验单一 arm64 架构、映像、只读挂载、隔离安装及拒绝 IP 出站后的原生启动。实测打开和重置内置示例、新建含中文与重音字符的工作空间、通过系统文档打开事件载入合成工作区并显示离线目录。退出后核查输入落盘和 SQLite 完整性。验证副本已清理。独立画布功能和合成事件测试见[工程记录](engineering.md#大图布局关系与主动收集)。本次未构建 Intel 或 Windows 制品。

## B05、B07 的 Apple Silicon 安装样机

本批仅构建 `FolderWeave-0.1.0-alpha.1-macos-arm64.dmg`，6,688,441 字节。SHA-256 为 `e7f6420a4ece8c19de3a76eb663caaee248134530f8b861c1ee6a20107f4b66e`。沿用开发版本号，未做发行签名和公证。macOS 27.0.1（26A434）、系统 WebKit 22625.1.29.11.28 上检查到单一 arm64 架构。映像校验、只读挂载、隔离安装、拒绝 IP 出站后的原生启动和工作空间数据库完整性均通过。安装验证副本已清理。锁屏期间未在安装副本中操作真实键盘或文件选择器。功能交互另见[调试宿主与前端复验](engineering.md#智能文件夹与画布的-apple-silicon-复验)。

## B02、B03、B06 的 Apple Silicon 安装样机

只生成未签名、未公证的 arm64 DMG，沿用版本 0.1.0-alpha.1。包体 6,418,570 字节，SHA-256 为 `45e1c6234e7b7156ea76f962515fc84956818340bbe2f7f3344cb83e0c19f3f9`。在 macOS 27.0.1、WebKit 22625.1.29.11.28 上核对架构、映像校验、只读挂载、隔离安装、拒绝 IP 出站后的启动和空间库完整性。系统锁屏使辅助功能无法取得应用窗口，本次未复验安装副本的中文输入、示例重置和工作区文件打开。调试宿主的实际交互证据见[本机复验](engineering.md#apple-silicon-本机复验)。以下是早期样机的独立记录。

## v0.1.0-alpha.1 本地验证记录

以下指本批本地候选。包体按字节计算。制品与校验值在本机构建目录中保存，不进入源码仓库。

| 目标 | 大小 | SHA-256 | 实测范围 |
| --- | ---: | --- | --- |
| macOS arm64 | 5561346 | `442cc5eaa7d4e8c9a0ec8695a99c67da1af5fcb7db6e90941f9702b110384712` | 原生 |
| macOS x64 | 5815016 | `09488b3e8823bf43528abf7907f02d66eaa2da14429487ed2adb120beee56007` | Apple Silicon 上 Rosetta |
| Windows x64 | 5574122 | `826be03fe57d1eee6f375b985eefe03ee6f5ef9bf0d3001dd67bef7d8af55ff2` | LLVM-MinGW 交叉构建与 NSIS 解包验证 |

- macOS 27.0.1（26A434），系统 WebKit 22625.1.29.11.28。两份 DMG 均校验、只读挂载并复制到带中文的隔离路径。禁止主进程 IP 出站后启动，通过辅助功能向真实表单写入中文、空格及重音字符，创建并切换本地空间，退出后核对保存值和数据库完整性。未模拟输入法候选词选择。
- 用合成 JSON 的临时 `.fwspace` 副本验证两架构制品。运行中向对应进程发送 macOS 打开文档事件，冷启动通过 LaunchServices 指定安装副本打开。两次均能识别离线根并显示重新连接。未变更系统默认应用，未验证 Finder 默认应用选择。
- Windows 安装包完整性测试通过。核对 x64 GUI 可执行文件、WebView2Loader.dll 以及 NSIS 的 `.fwspace` 注册和卸载逻辑。尚未原生验证 Windows 安装、运行时缺失、双击和输入。Intel Mac、macOS 13.3 实机仍待验证。三份样机均未做发行签名与公证。
