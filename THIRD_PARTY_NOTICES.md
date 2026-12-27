# 织档第三方软件声明

织档采用 [Apache-2.0](LICENSE)，项目署名和商标说明见 [NOTICE](NOTICE)。第三方代码、数据和图标分别适用各自的许可。

在应用内进入「设置」的关于页面，展开「第三方许可与声明」，可离线按名称查找组件、版本和对应条款。完整材料也可直接阅读。

- [第三方组件与许可全文](resources/legal/reviewed/THIRD-PARTY-NOTICES.txt)
- [拼音数据及 11 份输入表的来源](resources/legal/pinyin-data/SOURCES.txt) · [上游 MIT 声明](resources/legal/pinyin-data/NOTICE.txt) · [Unicode 许可](resources/legal/pinyin-data/UNICODE-LICENSE.txt)
- [Apple 平台绑定的上游许可说明](resources/legal/objc2/LICENSE.md) · [项目署名](resources/legal/objc2/ATTRIBUTION.txt)
- [图标和安装背景](resources/legal/ASSETS.txt) · [Rust 标准库依赖版本](resources/legal/rust/library-Cargo.lock.txt)

在 Apple 芯片 Mac 上，右键点击应用并选择「显示包内容」，可打开 `Contents/Resources/Legal/`。其中有原始声明、CycloneDX 格式的 `sbom.json`、第三方许可全文和 `sources/`。五份 MPL 2.0 源码以未修改的 Cargo 归档提供，使用 `tar -xzf 文件名.crate` 可解压。

清单包含编译时依赖、标准库中已识别的组件及内嵌资源，范围和审核限制见[分发许可核对记录](docs/license-audit.md)。下载时请使用与安装包同一版本的附件。
