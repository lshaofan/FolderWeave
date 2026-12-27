# 织档开发约定

本节调度工具由本机提供。未安装时直接按下文[开始工作](#开始工作)及公开并行计划执行，保留独立复核要求，缺少必要证据时说明阻塞。

## 模型调度与独立审查

编排统一引用 `codebird-orchestration`。先读本机 `.agents/skills/codebird-orchestration/SKILL.md` 和 `.agents/rules/agent-routing.md`，执行项目更严格的要求。

遵循 [并行计划](docs-dev/parallel.md) 的三个执行槽，两个客户端合计最多两项并发写入。原文件保护、身份与路径校验、权限、IPC、迁移和恢复至少 critical。禁止主动联网，验证只用隔离合成目录。

## 开始工作

1. 查看 Git 状态和已有改动。用[任务总表](docs-dev/tasks/README.md)定位当前行为，读取对应任务卡、直接前置证据和[冻结决策](docs-dev/decisions.md)。缺少真实能力时保留阻塞，不用占位结果放行。
2. 按[并行计划](docs-dev/parallel.md)确定一位写入负责人，明确独占路径、契约版本和验收入口。共享清单、锁文件、宿主注册、迁移和全局样式由指定作者串行更新。不要覆盖他人的改动。
3. 先用合成数据写一个会失败的行为测试，完成最小实现并复测，再处理下一个行为。交付时按[工程规范](docs-dev/engineering.md)和[风险分级](docs-dev/quality.md)记录实际命令、结果、未测平台与独立复核。

## 按需阅读

- 改身份、版本、恢复或授权时，读[术语](GLOSSARY.md)、[数据模型](docs-dev/data-model.md)及 [ADR](docs/adr/0001-file-identity.md) 与[恢复顺序](docs/adr/0002-commit-and-recover.md)。
- 改模块、进程或 IPC 时，读[架构](docs-dev/architecture.md)。改桌面交互时，按[设计标准](DESIGN.md)实测窄宽布局、主题、键盘和错误状态。
- 改专业格式时，按[预览矩阵](docs-dev/roadmap.md)验证真实内容。查[原型记录](docs-dev/prototypes.md)中的已知失败样例。

## 所有改动适用

织档只处理用户授权的本地数据。禁止主动联网、遥测、Git 写入和任意 Shell 接口。浏览不初始化项目。默认资料整理模式不改原件。自动快照与自动备份分别默认关闭。破坏性验证只用隔离合成目录，不在用户资料或真实共享卷上试写。

公开仓库保留共享规则、依赖锁和可复现的合成样例。个人配置、任务过程、缓存、截图、凭据及真实资料留在仓库外或已忽略的本地目录。未获授权不提交、推送、合并或发布。
