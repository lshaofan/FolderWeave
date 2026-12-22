# 织档 · FolderWeave

织档是一款面向通用文件管理的开源桌面应用，目标是让你直接打开已有文件夹，在画布上整理资料、查找原件、对照版本并完成交付。**一期 v1.0.0 冻结范围核心模块、全套 7 大功能中心、四套全局主题与 C06 方案 B（改名前强制 C04 受保护快照 + APFS 风险确认）已落地本地验收（Windows/Intel 实机与正式签名公证待补），本地安装包为 Apple Silicon Mac 候选包。**

## 本地开发

当前开发版可以离线启动。通过顶部菜单新建或切换本地工作空间，每个工作空间分别保存访问模式。新空间默认「资料整理」，另可选择「完全只读」或「完整管理」。选择「打开文件夹」或按 ⌘O / Ctrl+O，选择目录后默认打开思维导图。点「浏览文件」进入文件列表，每页最多 100 项，进入子目录、翻页和退出均不修改原件，也不创建项目。目录链接暂不跟随。

打开 Git 仓库后，目录列表会显示当前分支、已修改、新增和未跟踪等状态。可以临时显示忽略项。关联工作树需要再选择一次主仓库，取消后仍可浏览文件。织档不执行 Git 写操作，无法可靠判断的状态会标为「未确定」。[支持范围和验证方法](docs-dev/engineering.md#git-只读识别与贡献检查)

在「资料整理」模式下，打开可写的本地文件夹，在文件列表选择「新建主题」，输入名称后保存。普通项目默认写入当前文件夹的 `.folderweave/`，也可勾选「仅保存在本机」。识别到 Git 仓库时，首次保存默认使用当前工作空间的本机私有存储。如果直接选中仓库里的子文件夹，织档不会检查上级目录。需要避免写入子文件夹时，请勾选「仅保存在本机」。取消不建档。重启后通过「打开文件夹」重新选择原目录，即可读回首个主题。

- **版本组**。在已建档的「目录与属性」中选择「版本组」。勾选至少两份文件手动组版，也可核对命名相似的建议再确认。文件可来自不同目录、格式。支持追加成员、切换或取消定稿。原件失联时仍保留原定稿指向。此处只保存关联和定稿变更，原件内容需另行保护。
- **文件改名（C06 方案 B）**。在工作空间菜单选择「完整管理」，重新打开项目，在「目录与属性」选择「文件改名」。可核对路径、扩展名、版本组和定稿引用。在 Apple Silicon macOS 上，正向执行改名前会自动创建一条受保护的 C04 内容快照留底（逐字节 SHA-256 核验），并要求用户显式勾选确认 macOS APFS 并发替换边界后方可执行改名与撤销；仅支持本机已验证卷中同目录的单链接普通文件（64 MiB 以内）。
- **项目副本**。打开与本机登记身份相同的另一份项目时，可先临时只读。要分别维护两份资料，选择「创建独立副本」。原目录已迁走时，核实后选择「确认迁址」。只有满足本机验证条件时才显示相应操作。新副本保留项目和画布，无法确认的文件引用可在复核页手动重连。
- **任务中心**。打开目录后，从工具栏查看扫描进度和速度，暂停、继续、调整优先级、取消或重试。默认均衡，低电量或磁盘紧张时自动降载。关闭窗口和退出整个应用分别确认。
- **命令面板**。按 ⌘⇧P / Ctrl+Shift+P 查找命令、页面和收藏。⌘P 快速打开，⌘⇧J 切页，⌘⇧T 恢复关闭页。在「快捷键设置」改键、检查冲突或恢复默认值。
- **收集箱**。主动粘贴或拖入资料，检查来源后批量归类、忽略，或引用到已打开项目的画布和主题。自动收集默认关闭。手动授权后只收集该目录中新增的文件，关闭对应标签或退出后需重新授权。
- **从搜索回到画布**。按 ⌘K / Ctrl+K 搜索已打开项目的画布、主题、节点和关系。选择结果后可在属性面板查看反向引用。从画布工具栏的「智能文件夹」拖入或点选已保存的查询，打开节点时按现有权限重新搜索。
- **体验示例**。在首页试用装修、软件、论文、合同客户和个人整理五组虚构资料。切换示例会保留各自的便笺，重置只影响当前示例。
- **目录总览**。在思维导图、文件树、缩略图、详细列表和时间线之间切换。齿轮可设置工作空间默认视图或复位当前目录的记忆。已保存项目可新建、切换和重开多张独立画布。
- **从文件查引用**。选中文件后按空格可开合详情，查看属性、直接附件、标签和反向引用。点反向引用可回到已打开项目中的画布节点。在画布中选中主题后打开收集箱，可将资料引用到该主题，再从文件节点定位回文件树。
- **画布引用**。在独立画布中选择「添加节点」，可从当前窗口已打开的目录选择文件、文件夹或另一张画布，也可直接写主题和说明。选择节点后可定位来源、添加关系或移除引用。移除只影响本图。失联来源隐藏名称，待办等尚未接入的主体显示占位。
- **画布布局**。在自动树、双向导图、横排、竖排、自由画布和时间线间切换。布局设置里可以锁定位置、调整快捷键和开启节点编辑模式。⌘F / Ctrl+F 查当前图，⌘K / Ctrl+K 搜索工作空间。目录导图可按类型、日期、标签或已填写的「版本」或 `Version` 字段聚合。
- **关系与样式**。选中节点，在右侧属性中编辑关系、改接端点或隐藏连线，在样式中调整外观与分支继承。空格切换预览，Esc 返回。拖动节点只改变布局。
- **收集到画布**。把内容拖到独立画布或主题上，也可主动粘贴或使用工具栏的收集按钮。文件和目录须确认授权来源，截图作为本地附件保存，富文本保留常用标记，网址不会自动访问。当前不执行磁盘复制或移动。写入附件后请使用本批或更新版本打开项目。
- **本机搜索**。按 ⌘K / Ctrl+K 搜索当前窗口已打开的文件夹。试试 `cq ext:txt !旧版` 或 `重庆 type:file size:>=2KB`。打开「筛选」可直接修改查询条件。支持简繁、拼音全拼和首字母，按方向键选择，回车定位。
- **智能文件夹**。用 `tag:交付 attr:"负责人=李 明" status:present !旧版` 组合筛选，点「保存为智能文件夹」。下次从搜索栏下方选择名称，按当前窗口的可用目录与权限重新查询。可更新条件、改名和移除。保存查询不会开启正文索引。
- **索引设置**。原件正文默认关闭。可对一个已打开文件夹或当前子目录按类型授权。仅处理不超过 1 MiB 的 UTF-8 文本（txt、md、csv、log、json）。关闭授权、暂停或清除索引后旧结果不可见。暂停整个工作空间会撤销所有窗口的正文授权，恢复后需要重新授权。退出后授权失效。
- **复核文件变化**。在已建档的本机项目中点「浏览文件」→「目录与属性」→「复核文件变化」。外部改名会保留可核验的记录。文件失联或被同名替换时，选择新位置、核对两条路径再确认重连。也可主动比较两份文件的内容，每份最多 64 MiB，比较不会合并文件。
- **目录与属性**。在文件夹根目录查看文件记录，按相对路径或标签筛选。保存主题或创建项目后，可按项目或工作空间编辑标签、字段和模板。批量修改前可核对清单，合并标签前可查看影响范围。属性保存在织档的管理数据中。知识引用暂不可用。
- **项目管理**。在首页选择「新建项目」并指定主目录，或打开已有项目后在根目录进入「项目管理」。可添加其他目录、设置项目编号、类型、字段、状态和阶段，或选择另一个已打开的项目作为上级。继承时按选择复制属性，拆出项目不会移动文件。未验证的共享卷只读。
- **工作区文件**。打开多个目录，进入「工作区文件」设置关联，另存为新的 `.fwspace`。通过系统文件关联或应用内重新打开。工作区不指定主目录，真实路径只留在本机。换机器、复制文件或移动目录后，逐个重新连接离线目录。分享前注意文件包含目录显示名。
- **安装样机**。日常仅构建和测试 Apple Silicon。参见 [各平台的构建和离线验收](docs-dev/installation.md)。样机为未签名的本地制品，Windows 需预装 WebView2。
- **存储与恢复**。在项目根目录查看迁移方向、预计占用和可用空间。确认后可以在项目内和本机私有存储间迁移，原位置保留恢复副本。确认是 Git 工作树后才可选择迁入。Git 仓库的忽略建议可复制，织档不会改写 Git 配置或忽略文件。
- **忽略规则**。按文件名、扩展名或目录名设置当前工作空间和项目的规则。可临时显示隐藏项。项目内的 `.folderweaveignore` 需要单独允许写入。
- **多页与分屏**。单击查看文件信息，双击固定，使用标签页菜单切换分屏、恢复关闭页或另开窗口。重启后重新选择同一文件夹，织档会复核并恢复可用标签与布局。

完整项目管理、原件编辑和专业预览尚未开放。示例便笺只在当前会话内保留。下方一期范围为产品目标，平台验证进度见[工程记录](docs-dev/engineering.md)。

准备 Node.js 24、pnpm 11、Rust stable 和 Tauri 2 系统构建环境，然后从仓库根目录运行。

```sh
pnpm install --frozen-lockfile
pnpm check
pnpm dev
```

[工程规范与测试入口](docs-dev/engineering.md) · [Agent 协作](AGENTS.md) · [Contributing](CONTRIBUTING.md)

## 一期范围

- 文件夹直接打开、跨项目引用、画布、搜索、版本与可恢复快照、批量整理与撤销。
- 离线专业预览与批注，覆盖 PDF、Office、二维 CAD、OFD 等。各格式的兼容目标和验收条件见[预览矩阵](docs-dev/roadmap.md)。
- 工作台、收集箱、通讯录、项目计划、待办、审查、模板、知识库、资料库、打包交付和离线迁移。

无需账号、云服务或主动联网。可使用用户已挂载的共享目录。浏览不会在源目录写入数据，普通项目首次保存时创建 `.folderweave/`。Git 集成永久只读，仓库默认使用应用私有存储。自动快照和自动备份均默认关闭，由用户分别开启。

桌面端采用 Tauri 2、Rust、React、TypeScript 和 Vite。首批验证 Windows 11 x64 与 macOS 13.3 及以上的 Apple Silicon、Intel 两种架构，Windows 10 22H2 x64 尽力兼容。Android 和原生鸿蒙一期只预留适配接口。

## 文档导航

| 要查的内容 | 入口 |
| --- | --- |
| 一期做什么、默认如何工作 | [产品需求](docs-dev/prd.md) · [Q1–Q150 冻结清单](docs-dev/decisions.md) |
| 每项需求在哪个版本验收 | [开发计划与退出条件](docs-dev/roadmap.md) |
| 每项工作由谁负责、如何并行 | [开发任务](docs-dev/tasks/README.md) · [Q 覆盖表](docs-dev/tasks/coverage.md) · [依赖与协作](docs-dev/parallel.md) |
| 使用哪些术语、页面如何交互 | [领域术语](GLOSSARY.md) · [桌面设计标准](DESIGN.md) |
| 模块如何划分、数据如何保存和恢复 | [技术架构与目录](docs-dev/architecture.md) · [数据模型](docs-dev/data-model.md) |
| 哪些假设已有实测 | [六项技术原型与限制](docs-dev/prototypes.md) |
| 如何测试、协作和发布 | [质量与开源协作](docs-dev/quality.md) · [用户手册与安全说明](docs/user-guide.md) |
| 公开数据格式与许可审核 | [公开格式与离线读取](docs/formats.md) · [开源分发许可预审](docs/license-audit.md) |

历史调研包括[案序功能](docs/research/anxu.md)、[案序界面](docs/research/anxu-ui.md)和[平台选型](docs/research/platforms.md)。如有差异，以冻结清单为准。

本项目采用标准 **[Apache License 2.0](LICENSE)** 开源（参见 [NOTICE](NOTICE) 与[开源分发许可审核报告](docs/license-audit.md)），并附带独立的反未授权大模型训练与 TDM 权利保留声明（参见 [AI-POLICY.md](AI-POLICY.md)）。个人 Agent 配置、会话、截图、真实资料和凭据请留在仓库外或已忽略的本地目录。提交前检查未跟踪文件和暂存差异。

## English

FolderWeave is a planned open-source desktop app for organizing local files. Open an existing folder, map related documents on a canvas, preview professional formats offline, track versions and prepare deliveries. No account or cloud service is required. Git integration is read-only. Automatic snapshots and backups are opt-in.

The [v1.0 requirements](docs-dev/decisions.md) are frozen and core modules, all 7 feature suites, global 4-theme support, and C06 Plan B (mandatory pre-rename protected C04 snapshot + explicit macOS APFS risk acknowledgment) are implemented and verified locally on Apple Silicon Mac (Windows/Intel hardware verification and formal signing/notarization in progress). See the [user guide](docs/user-guide.md), [public offline data formats](docs/formats.md), [open-source license audit](docs/license-audit.md), and [engineering guide](docs-dev/engineering.md). FolderWeave is licensed under the standard [Apache License 2.0](LICENSE) (see [NOTICE](NOTICE)), alongside a standalone AI training / TDM opt-out notice in [AI-POLICY.md](AI-POLICY.md).
