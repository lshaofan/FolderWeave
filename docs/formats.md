# 织档（FolderWeave）公开数据格式与离线读取说明（J05 / H11 / Q105 / Q117）

织档遵循**数据主权原则（Q117）**：您的原件始终以普通文件形式保存在您自己的目录中，不绑定专有云服务或私有二进制数据库。即使卸载织档，您也可以直接访问全部原件，并依据本文档离线读取所有管理数据与导出文件。

## 1. 七种专属扩展名总览（H11 / Q105）

织档仅声明以下七种专属扩展名，**绝不抢占** `.pdf`、`.docx`、`.dwg`、`.md`、`.png` 等通用文件关联。每类文件均包含显式 `format` 与 `schemaVersion` 字段：遇到未知高版本时只读拒写，遇到损坏或超界包时拒绝加载并保留原文件无损。

| 扩展名 | 用途 | 底层封装 | 当前格式版本 | 离线读取方式 |
| --- | --- | --- | --- | --- |
| `.fwspace` | 跨目录工作区入口与路径映射 | UTF-8 JSON | `1` | 任意文本编辑器 / `jq` / Python `json` |
| `.fwproject` | 项目完整包或增量交换包 | UTF-8 JSON / 标准 ZIP（含 `manifest.json` 与 SHA-256 清单） | `1` | 解压 ZIP 后读取 `manifest.json` 与原件目录 |
| `.fwcanvas` | 画布视图结构、分组、连线与相对布局 | UTF-8 JSON | `1` | 任意文本编辑器或 JSON 解析器 |
| `.fwtemplate` | 脱敏项目模板与目录结构模板 | UTF-8 JSON | `1` | 任意文本编辑器或 JSON 解析器 |
| `.fwbackup` | 项目管理数据校验备份包 | UTF-8 JSON / 校验清单（加密项目保持密文封装） | `1` | 未加密可直接读 JSON；加密包需使用离线恢复密钥解封 |
| `.fwtheme` | 声明式主题配色与密度变量包 | UTF-8 JSON（纯 CSS Token，严禁脚本与外链） | `1` | 任意文本编辑器或 JSON 解析器 |
| `.fwplugin` | 声明式离线扩展清单（预留） | UTF-8 JSON | `1` | 任意文本编辑器或 JSON 解析器 |

## 2. 项目目录内管理数据（`.folderweave/`）

当且仅当用户显式建档或首次保存管理数据时，项目根目录才会创建 `.folderweave/`：

- `.folderweave/manifest.json`：项目身份（`projectId`）、格式版本（`schemaVersion`）、校验摘要与配置开关（自动快照、自动备份、加密默认关闭）。
- `.folderweave/index.db`：标准 SQLite 3 数据库（可使用 `sqlite3`、DB Browser for SQLite 或 Python `sqlite3` 直接只读查询），记录文件身份、版本组（`version_groups_v1`）、快照元数据（`snapshots_v1`）、标签、节点与历史。
- `.folderweave/snapshots/<sha256前2位>/<sha256>`：内容寻址去重快照原字节，文件名即完整 SHA-256 摘要，可直接复制并还原为普通文件。

## 3. 导出与离线读取样例（零依赖复现）

以下全部为合成示例数据（不含任何个人隐私信息）。

### 3.1 `.fwspace` 最小样例

```json
{
  "format": "folderweave.space",
  "schemaVersion": 1,
  "spaceId": "space-demo-001",
  "name": "示例工作区",
  "roots": [
    { "id": "root-1", "label": "设计资料", "relativePath": "./design-docs" }
  ]
}
```

### 3.2 `.fwproject` 交付/交换清单样例

```json
{
  "format": "folderweave.project",
  "schemaVersion": 1,
  "packageKind": "full",
  "packageId": "pkg-demo-2026-001",
  "projectId": "proj-demo-001",
  "baselineId": "base-001",
  "files": [
    { "relativePath": "specs/overview.md", "sha256": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855", "size": 0 }
  ]
}
```

### 3.3 使用 Python 标准库离线核验导出包（无需安装织档）

```python
import hashlib, json, pathlib

manifest = json.loads(pathlib.Path("manifest.json").read_text(encoding="utf-8"))
for item in manifest["files"]:
    data = pathlib.Path(item["relativePath"]).read_bytes()
    actual = hashlib.sha256(data).hexdigest()
    assert actual == item["sha256"], f"Checksum mismatch: {item['relativePath']}"
print(f"Verified {len(manifest['files'])} files offline.")
```

## 4. 卸载与原件独立可用性

1. 卸载织档应用程序**不会删除**任何项目原件文件夹或 `.folderweave/` 中的快照与 SQLite 数据。
2. 所有 Markdown、CSV、HTML、SVG、ZIP、ICS（RFC 5545）和 vCard 导出均为标准通用格式，可在任意系统自带工具或浏览器中离线打开。
3. 所有导出均通过输出边界守卫（C15）剥离私密来源与未授权路径，不含真实个人凭据。
