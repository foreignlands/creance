# 文档索引

## 使用与开发

| 任务 | 入口 |
|---|---|
| 安装、首启、恢复与核对上次操作 | [快速上手](QUICKSTART.md) 和 [命令概览](../README.md) |
| 本地开发、平台验收和迁移规则 | [Linux 开发](LINUX-FIRST.md) 和 [仓库须知](../AGENTS.md) |
| 确定产品验收目标与界面规格 | [产品要求](PRODUCT-PROMPT-0.10.md) 和 [设计规格](DESIGN-SPEC-0.10.md) |
| 理解风险与审查范围 | [威胁模型](THREAT-MODEL.md) 和 [专项评审](REVIEW-PROMPTS-0.10.md) |
| 核对探针清单和发布流程 | [历史路线与探针清单](../ROADMAP.md) 和 [发布流程](../RELEASES.md) |

当前源码清单版本为 0.10.0。版本号不代表已发布或通过跨平台实机验收。带日期的评审、走查和交接只描述当时的分支和环境，引用其中结论前要复核。

[待办清单](OPEN-ITEMS-2026-12-13.md)开头列出遗留问题、竞品对照和跨平台验收范围。Claude 面板启动的[隐私选项](QUICKSTART.md#claude-code-隐私边界)与手动终端不同。

## 历史与恢复

- [12 月 15 日交接](HANDOFF-2026-12-15.md) 和 [当时的待办与各轮结论](OPEN-ITEMS-2026-12-13.md) 记录了审计分支、发现编号和剩余事项。交接时[第 14 轮任务书](NIGHT-AUDIT-BRIEF-2026-12-15-R14.md)尚待执行，基线为 `2531c6a`。
- 第 4 至 13 轮一次性任务书已从工作目录移除。要核对原始指令，可在仓库根目录执行下列只读命令。第二条中的路径替换成第一条列出的文件。历史走查中与 01 原图相同的三份截图也可在该提交查看。
- 保留带实施结论的 `BRIEF-*`、架构决策、原始走查和 `harness` 的审计证据。文件名表示写作目的，是否仍有待办以具体结论和当前实现为准。

```sh
git ls-tree -r --name-only 1870f18 -- docs | grep 'NIGHT-AUDIT-BRIEF'
git show '1870f18:docs/文件名'
```

### 已完成的原型实验

原生 Rust 界面和 macOS 虚拟化各有独立实验报告。当前工作台仍用 Tauri，macOS 默认后端仍用 Lima。原生虚拟化的后续验证见[生产化任务书](BRIEF-2026-12-07-vznative-supervisor.md)。

在包含两个实验分支历史的仓库中，以下命令依次显示各自的原任务书和报告。也可在线查看[原生界面报告](https://github.com/foreignlands/creance/blob/11004203e838c824c4e1013f8ebdc7bdd757c0ff/docs/SPIKE-2026-11-30-native-ui.md)和[虚拟化报告](https://github.com/foreignlands/creance/blob/a904534f7320370d37ab4db37b26465e118c8142/docs/SPIKE-2026-12-06-vz-native.md)。

```sh
git show 'cbe761e:docs/SPIKE-BRIEF-2026-11-29-native-ui.md'
git show '1100420:docs/SPIKE-2026-11-30-native-ui.md'
git show 'cbe761e:docs/BRIEF-2026-12-02-vz-native.md'
git show 'a904534:docs/SPIKE-2026-12-06-vz-native.md'
```

### 旧清理记录和发布计划

12 月 7 日的清理记录和发布草案已归档。现行[发布流程](../RELEASES.md)要求手动触发[安装包构建检查](../.github/workflows/release.yml)，工作流不会上传安装包或创建发布。后续仍需评估软件物料清单、构建来源证明、Agent 安装源的版本固定、旧工作台迁移和跨机器视觉基线。

```sh
git show 'cbe761e:docs/CLEANUP-REVIEW-2026-12-07.md'
git show 'cbe761e:docs/RELEASE-PLAN-2026-12-07.md'
```
