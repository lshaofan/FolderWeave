<p align="center">
  <img src="desktop/src-tauri/icons/128x128@2x.png" width="96" height="96" alt="织档应用图标">
</p>

<h1 align="center">织档 · FolderWeave</h1>

<p align="center"><strong>织档，让文件有序，让资料相连。</strong></p>

<p align="center">
  <a href="https://github.com/lshaofan/FolderWeave/releases">下载安装包</a> ·
  <a href="docs/user-guide.md">使用指南</a> ·
  <a href="CHANGELOG.md">更新日志</a> ·
  <a href="https://github.com/lshaofan/FolderWeave/issues">反馈问题</a>
</p>

织档是一款开源的本地文件管理工具。直接打开已有文件夹，就能在画布上把文件、笔记和待办连起来。无需注册账号，资料留在自己的电脑上。

比如准备一份项目交付，你可以把合同、修改意见和交付稿放在同一张画布上。下次打开时，沿着连线找到对应版本，点开批注就能回到原文。

## 可以做什么

| 你想做的事 | 在织档里 |
| --- | --- |
| 整理散落的文件 | 关联多个文件夹，用主题、标签和连线组织资料，保留原有目录结构 |
| 找回某次修改 | 将相关文件归入版本组，查看历史记录，对照不同版本 |
| 记录资料出处 | 从 PDF 页面、表格单元格、图片选区或视频片段创建摘录，保留回跳位置 |
| 跟进工作 | 给资料关联待办、联系人和日期，在工作台查看进度 |
| 准备交付 | 选择需要的资料，核对清单，再导出到本地目录 |

## 开始使用

1. 从[版本发布页](https://github.com/lshaofan/FolderWeave/releases)选择适合电脑的安装包。各版本支持的系统和架构以对应说明为准。
2. 点击「打开文件夹」，或按 `⌘ O` / `Ctrl O`。只想查看资料时，可以选择「完全只读」。
3. 在「资料整理」模式下新建主题，把相关文件连到画布上。保存后，重新打开原文件夹即可继续整理。

**Apple 芯片 Mac**（macOS 13.3 及以上）可下载 v0.2.1 [国内安装包](https://cnb.cool/code-bird/FolderWeave/-/releases/download/v0.2.1/FolderWeave-0.2.1-macos-arm64.dmg) 或 [GitHub 安装包](https://github.com/lshaofan/FolderWeave/releases/download/v0.2.1/FolderWeave-0.2.1-macos-arm64.dmg)。升级前请阅读[备份与回退说明](docs/v0.2.1.md)。

Intel Mac 和 Windows 请使用 v0.1.2（[国内下载](https://cnb.cool/code-bird/FolderWeave/-/releases/tag/v0.1.2) · [GitHub 下载](https://github.com/lshaofan/FolderWeave/releases/tag/v0.1.2)）。

## 文件和隐私

- 单纯浏览不会创建项目。首次保存时，普通项目默认把管理数据写入文件夹里的 `.folderweave/`，也可以选择「仅保存在本机」。
- 「资料整理」模式保留原件。识别到 Git 仓库时，管理数据默认保存在本机，织档只读取 Git 状态。
- 自动备份默认关闭，可在设置中开启。项目原件和管理数据应一起备份。详见[本地数据格式与离线读取](docs/formats.md)。

## 参与项目

欢迎[报告问题或提出建议](https://github.com/lshaofan/FolderWeave/issues/new)。请附上应用版本、系统版本、复现步骤和预期结果，使用脱敏截图或示例文件。提交代码前请阅读[贡献指南](CONTRIBUTING.md)。

## 开源许可与致谢

织档采用 [Apache License 2.0](LICENSE) 开源。桌面应用基于 [Tauri](https://github.com/tauri-apps/tauri)、[Rust](https://github.com/rust-lang/rust) 和 [React](https://github.com/facebook/react) 构建，使用 [SQLite](https://www.sqlite.org/) 存储本地数据，界面图标来自 [Lucide](https://github.com/lucide-icons/lucide)。

感谢这些项目的维护者和贡献者。第三方组件保留各自的许可与版权声明，详见[项目声明](NOTICE)和[第三方组件许可](THIRD_PARTY_NOTICES.md)。
