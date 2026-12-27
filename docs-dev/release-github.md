# GitHub Actions 跨平台自动打包、签名公证与发布指南

## 当前稳定版发布

**推送正式版本标签会自动公开发布。** 只同步代码时，明确推送 `develop` 和 `main` 两个分支，不推送新标签。分支推送触发源码镜像，不创建 Release。

1. 统一根目录及桌面端 `package.json`、工作区 `Cargo.toml` 和 `Cargo.lock` 的应用版本，复核第三方声明与 SBOM，准备 `docs/v<版本>.md`、更新日志和下载链接。
2. 运行 `node scripts/check-release-version.mjs --tag v<版本>`（替换版本占位符）、`pnpm test:release` 和 `pnpm legal:check`。在明确获得发布授权后，核对远端 main 与发布提交完全一致，才可从 main 创建并推送稳定标签。发布完成前保持 main 不变。
3. [发布工作流](../.github/workflows/release.yml)只构建 Apple 芯片 Mac，强制签名、公证和更新包验签。流水线核验草稿附件后自动设为最新正式版，再校验 GitHub 下载、同步到 CNB 并校验国内下载。两站都通过才算完成。

以下为历史候选及旧版操作记录，不适用于当前稳定版。

## v0.2.0-beta.1 专用流程

本轮只做 Apple 芯片 Mac 候选。下文常规三端流程不适用于本标签。Actions 的 preflight 保留版本、贡献和前端检查，build-macos、build-windows、publish 三项按版本跳过。不要为本次生成 latest.json、latest-cn.json 或将预发布设为 Latest。

### 仅签名公证

在 `feature/beta-1-arm64` 分支确认提交后，手动运行 release.yml，启用 require_macos_signing，关闭 skip_macos_notarization 和 create_draft_release。使用仓库已有的 Apple 凭据。只从同一提交成功运行的 notarized-beta-arm64 取回四个文件，验证摘要、签名、票据和包内声明。制品保留七天，不能视为正式发布。

### 本地准备

在 Apple 芯片 Mac 使用项目已有 Node、pnpm、Rust 和锁定的离线依赖。确认磁盘有充足空间，输出目录全新。下面的环境变量会跳过 Finder 布局，静态校验不会启动应用。安装器为本次 Rust 编译重映射本机路径，切换编译参数会使原来的编译缓存失效。可为该命令临时指定全新的 CARGO_TARGET_DIR，避免污染常用缓存，打包后只回收本次创建的目录。

```sh
set -eu
export CARGO_NET_OFFLINE=true FOLDERWEAVE_DMG_SKIP_FINDER_LAYOUT=1
out="$PWD/target/installer/v0.2.0-beta.1"
test ! -e "$out"
node scripts/check-release-version.mjs --tag v0.2.0-beta.1
node scripts/check-contribution.mjs
node scripts/installer-macos.mjs build --arch=arm64 "$out"
node scripts/installer-macos.mjs verify arm64 "$out/FolderWeave-0.2.0-beta.1-macos-arm64.dmg" --static
```

从应用包 Contents/Resources/Legal 取出 sbom.json、THIRD-PARTY-NOTICES.txt，和 DMG 放在一起。以测试版说明为公告底稿，审核后补上最终签名与公证事实。对最终 DMG 和两个附件运行 `shasum -a 256 *.dmg sbom.json THIRD-PARTY-NOTICES.txt > SHA256SUMS.txt` 及 `shasum -a 256 -c SHA256SUMS.txt`。签名、公证、装订、内容或布局任何一项变化都需重新验包、计算摘要并更新公告。

### 放行前逐项核对

- [ ] 复核候选与最终授权提交的目录清单，排除开发客户端文件、品牌评审稿、私有路径和校验日志。当前工作树产生的包只供内部验收。核对版本、两个锁文件、实际目标和提交来源，重新构建最终包。
- [ ] 按[许可清单](../docs/license-audit.md)补齐上游版权与许可证据，独立复核实际链接范围和非代码素材。
- [ ] 在独立图形会话用测试账户走UX15 前台清单。补测从旧版副本升级、授权和附件保留、拒绝旧版回写、还原完整副本、重启后重新打开、双语搜索、菜单栏与真实文件操作。不得用唯一原件试验降级。
- [ ] 对外分发前完成 Developer ID 签名、公证、装订和干净 Mac 首启检查。当前本地 --no-sign 包不满足此项。使用同一套 Legal 资源，在签名后用 pack 封装并验证最终制品。
- [ ] 取得提交、合并、标签及发布授权后才进入发布流程。GitHub 手动建立 Draft 并标为 Pre-release，附件仅限最终 arm64 DMG、摘要和随附声明。核对 Draft 后再授权公开。发布事件将触发 CNB、Gitee 镜像。Gitee 仅放公告和源码，手动恢复入口不与自动发布并发。
- [ ] 发布后核对下面两个预期地址的实际下载内容和 SHA-256，再发布宣传链接。当前地址是模板，尚未验证上线。

```text
https://github.com/lshaofan/FolderWeave/releases/download/v0.2.0-beta.1/FolderWeave-0.2.0-beta.1-macos-arm64.dmg
https://cnb.cool/code-bird/FolderWeave/-/releases/download/v0.2.0-beta.1/FolderWeave-0.2.0-beta.1-macos-arm64.dmg
```

## v0.1.x 预发布多平台流程（历史）

织档通过 [release.yml](../.github/workflows/release.yml) 在 GitHub Actions 上一键产出三端安装包、校验清单并发布为 **Draft（草稿）Release**：

- `FolderWeave-<版本>-macos-arm64.dmg`（Apple Silicon，支持签名 + Apple 公证 + 离线装订）
- `FolderWeave-<版本>-macos-x64.dmg`（Intel Mac，支持签名 + Apple 公证 + 离线装订）
- `FolderWeave-<版本>-windows-x64-setup.exe`（Windows x64 NSIS 每用户安装包）
- `SHA256SUMS.txt`（三端安装包 SHA-256 校验值）

---

## 1. 一次性准备苹果签名与公证凭据

### 1.1 获取 `Developer ID Application` 证书（`.p12`）

公开分发 DMG 必须使用 **`Developer ID Application`** 证书（不能使用仅限本机调试的 `Apple Development`）：

1. 在本机打开「钥匙串访问」→ 顶部菜单 **钥匙串访问 → 证书助理 → 从证书颁发机构请求证书...**，勾选 **存储到磁盘**，得到 `.certSigningRequest`（CSR）文件。
2. 使用组织 **Account Holder** 账号登录 [Apple Developer Certificates](https://developer.apple.com/account/resources/certificates/add)（如页面顶部提示新版开发者协议，请先同意）。
3. 选择 **Developer ID Application**，上传 CSR 文件并下载生成的 `developerID_application.cer`。
4. 双击 `.cer` 导入本机「登录」钥匙串；在「我的证书」里展开它确认带有私钥，右键选择 **导出** 为 `.p12` 并设置导出密码。
5. 将 `.p12` 转为单行 Base64 复制到剪贴板（切勿将 `.p12` 放入仓库）：

```sh
base64 -i /path/to/DeveloperIDApplication.p12 | tr -d '\n' | pbcopy
```

6. 查看并复制签名身份全名（即引号内的完整名称）：

```sh
security find-identity -v -p codesigning
```

### 1.2 创建 App Store Connect API Key（用于全自动公证，推荐）

1. 登录 [App Store Connect → 集成 → App Store Connect API](https://appstoreconnect.apple.com/access/integrations/api)。
2. 生成新密钥（名称如 `FolderWeave-Notary`，角色选 `Developer` 或 `Admin`）。
3. 下载 `.p8` 文件（仅可下载一次，请妥善保管在仓库外），记录页面上的 **Key ID** 与 **Issuer ID**。
4. 将 `.p8` 转为 Base64 复制到剪贴板：

```sh
base64 -i /path/to/AuthKey_XXXXXXXXXX.p8 | tr -d '\n' | pbcopy
```

---

## 2. 在 GitHub 仓库配置 Actions Secrets

进入 GitHub 仓库的 **Settings → Secrets and variables → Actions → New repository secret**，添加以下 6 项：

| Secret 名称 | 填入内容 | 是否必填 |
| --- | --- | --- |
| `APPLE_SIGNING_IDENTITY` | 完整证书名，如 `Developer ID Application: Yili Green Bird Network Technology Co. Ltd (TEAMID)` | 正式签名必填 |
| `APPLE_CERTIFICATE` | `.p12` 文件的 Base64 字符串 | 正式签名必填 |
| `APPLE_CERTIFICATE_PASSWORD` | 导出 `.p12` 时设置的密码 | 正式签名必填 |
| `APPLE_API_KEY` | `.p8` 文件的 Base64 字符串 | 公证推荐（方案一） |
| `APPLE_API_KEY_ID` | App Store Connect API Key ID | 公证推荐（方案一） |
| `APPLE_API_ISSUER` | App Store Connect API Issuer ID（UUID） | 公证推荐（方案一） |

> 备用公证方案（方案二）：如果不使用 API Key，也可改填 `APPLE_ID`、`APPLE_APP_SPECIFIC_PASSWORD`、`APPLE_TEAM_ID` 三项；两者配置任意一套完整凭据即可。
>
> 未配置任何 Apple Secret 时，默认工作流会明确降级输出未签名测试 DMG；勾选 `require_macos_signing` 时则会直接阻断构建，避免误发未签名正式包。

---

## 3. 旧版预发布入口

三端构建和草稿发布仅限 v0.1.x 预发布流程。当前稳定版的手动运行不会代替正式标签触发发布。

## 4. 本地单机签名与公证（可选）

同一套脚本 [sign-notarize-macos.mjs](../scripts/sign-notarize-macos.mjs) 也支持在本机 macOS 直接使用本机登录钥匙串签名与公证（无需导 `.p12`）：

```sh
APPLE_SIGNING_IDENTITY="Developer ID Application: <团队名与 TeamID>" \
APPLE_API_KEY="<AuthKey_XXXXXXXXXX.p8 路径>" \
APPLE_API_KEY_ID="<你的 Key ID>" \
APPLE_API_ISSUER="<你的 Issuer ID>" \
node scripts/sign-notarize-macos.mjs arm64 target/release/bundle/macos/FolderWeave.app target/installer/signed --require-signing
```

---

## 5. 国内镜像

[mirror-gitee.yml](../.github/workflows/mirror-gitee.yml) 同步 main、develop 和版本标签至 [Gitee](https://gitee.com/lshaofan/folder-weave)。使用现有 GITEE_ACCESS_TOKEN 或 GITEE_TOKEN。收到符合条件的 release 事件时只同步公告，引导用户到 CNB 或 GitHub 获取安装包。[手动备用入口](../.github/workflows/sync-gitee.yml) 兼容这两种配置，仅在主仓库 main 分支手动执行并通过恢复测试后同步 main、版本标签和可选的已发布版本说明。两个入口共享并发组。

[mirror-cnb.yml](../.github/workflows/mirror-cnb.yml) 负责 [CNB](https://cnb.cool/code-bird/FolderWeave) 源码和附件。镜像只接受公开发行信息，拒绝草稿和标记错误的 beta.1。标签推送本身会触发代码镜像。勿将创建标签当作本地验收步骤。同步完成后逐渠道核验版本、预发布标识、文件名和摘要。
