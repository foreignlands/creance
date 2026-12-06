# 全仓质量清理审查（2026-12-07）

范围：代码、脚本、文档、仓库体积、长期计划一致性。原则：确定且低风险的问题直接修；
影响产品语义或需要业主取舍的问题列入审查，不擅自扩大改动。

## 已修复 / 已执行

1. **测试环境竞态**：`creance-vm` 的凭据剥离测试不再用 unsafe 修改进程环境；
   抽出纯函数 `sanitize_env_pairs` 注入输入，避免并行测试互相污染。
2. **VmRuntime R1 落地**：新增 `creance-vm/src/runtime.rs` 静态能力描述，并经
   `/api/status.runtime` 以生成类型暴露。它只声明当前事实（macOS=`lima-vz`，
   Linux=`qemu-kvm`），不改变后端选择或安全判定。
3. **Kiro CLI 注册表修正**：官方 Linux 安装器已核实，接入命令更新为
   `curl -fsSL https://cli.kiro.dev/install | bash`，检测/启动统一为 `kiro-cli`。
   同步移除 agent note 中会快速过期的 star 数。
4. **本地 .app 版本漂移**：`scripts/build-local-app.sh` 从 `app/Cargo.toml`
   读取版本写入 `CFBundleVersion` / `CFBundleShortVersionString`，并修正注释拼写。
5. **markdown 清理**：删除两份已无引用的早期会话交接：
   `HANDOFF-2026-11-21-ubuntu-session.md`、`HANDOFF-2026-11-22-main-session.md`。
   内容仍可从 git 历史恢复。
6. **仓库体积治理**：`docs/design` 从 43MB 降至约 8.6MB。删除的是过程评审截图
   归档，保留视觉回归实际依赖的 `baseline/`；过程截图可从 git 历史恢复。
   `AGENTS.md` 与 `DESIGN-SPEC-0.10.md` 已改为：过程截图默认在 `/tmp` 或会话附件，
   不再长期入库。
7. **重复工具链风险下降**：上述改动不引入新依赖、新运行时或新构建步骤。

## 审查项（未擅自处理）

1. **过程截图删除的产品取舍**：我判断它们是一次性评审证据，且 git 历史可恢复，
   所以执行了删除；若你希望保留视觉演进档案，应恢复到独立 artifact/release 附件，
   而不是重新堆在 main 工作树。
2. **agent 安装供应链**：多个 agent 仍使用 `curl | bash` 或 `npm install -g`，
   都运行在 guest 内，主机风险受控，但 guest 供应链仍无哈希/版本固定。建议后续
   做“安装源信任级别 + 可固定版本”机制，而不是逐个硬编码版本。
3. **跨进程生命周期互斥**：同进程 setup/up 已原子互斥，serve 重启或 CLI 并发
   仍可能绕过；需要状态目录锁或单控制面守护进程，属于架构改动。
4. **legacy 工作台双轨**：`ui/src/legacy` 与 `ui/src/next` 并存仍有维护成本；
   React 迁移是已知中期项，本轮不做大爆炸替换。
5. **视觉 baseline 机器绑定**：`docs/design/baseline` 仍绑定 macOS/WebKit 版本；
   这是当前脚本设计，不是新 bug。多机 CI 需要容器化或接受环境门禁。
6. **release 工作流尚未实现**：`RELEASE-PLAN-2026-12-07.md` 是计划，不等于已经
   有 GitHub Actions 发版。
7. **vz-native spike 未合并**：Mac spike 分支仍是本地验证产物；主线只预备了
   VmRuntime 描述，未声称 vz-native 生产可用。
