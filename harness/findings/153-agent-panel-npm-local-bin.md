# FINDING-153: Agent 面板的承诺有一半兑现不了——codex/gemini 的安装命令依赖客体里不存在的 npm；claude-code 装到任何 shell 的 PATH 都没有的 ~/.local/bin，检测永远「未安装」、启动永远找不到

- **编号**: 153
- **严重度**: S4
- **攻击面**: H1/D 面（工作台 Agent 面板，agents.rs 注册表 × 真实客体 PATH 实况）
- **发现时间**: 2026-12-13T15:50Z
- **发现者会话**: r6 夜审（任务书 B 节点名要我独立判断；实况证据来自主会话 agent-path.log）
- **状态**: 待修复

## 复现（必须）

```sh
# 客体实况（主会话 /tmp/creance-j1-1213/evidence/agent-path.log，22:59 实测）：
#   非交互/交互/登录三种 shell 的 PATH 均无 ~/.local/bin
#   npm: none；node: /usr/local/bin/node；user-local bin: none
grep -n "npm install -g" crates/creance/src/agents.rs   # codex、gemini-cli
grep -n "detect: \"which"  crates/creance/src/agents.rs
```

- **期望**: 面板里标为 `installable: true` 的每一项，其安装-检测-启动三步在真实客体上闭环。
- **实际**:
  1. **codex**（`npm install -g @openai/codex`）与 **gemini-cli**（`npm install -g @google/gemini-cli`）：客体没有 npm（供给的 apt nodejs npm 回退腿因 node 已在而跳过，provision.rs:434）——安装必然失败。错误呈现倒还诚实（serve 的错误行取 stderr 末行，正是 `bash: npm: command not found`），但这条 409 是**结构性的**，任何出口连通性都救不了它。
  2. **claude-code**：claude.ai/install.sh 装到 `~/.local/bin/claude`；三种 shell 的 PATH 都不含它——安装成功（200）之后 `which claude`（serve 的 detect 与 launch 都跑在通道 PATH 上）永远失败。面板呈现：装了等于没装；用户会反复安装。serve-smoke.log 里那次安装因 DNS 失败没能走到这一步，故「装成功→检测仍 false」的端到端链条是**推断＋PATH 实况**，未实机走完（未验证）。
  3. **aider**（`pip install …`）：客体 pip 有无未核实——agent-path.log 没测 pip；若同样缺失则同 1。
  4. opencode/goose/kiro 用自装脚本落 ~/.local/bin 或 ~/.opencode 等用户目录——启动同样受 PATH 限制（不同安装器落点各异，未逐一核实）。

## 根因猜测

`crates/creance/src/agents.rs` 的注册表命令按「通用 Linux 假设」书写；客体是精简镜像（node 是 tarball 装的，npm/pip 不随），且 serve 通道（`bash -s` 非交互）与检测/启动共用通道 PATH。注册表条目没有「依赖声明」概念，`installable` 只看 install 串非空。

## 未验证想法

- claude.ai/install.sh 在 Linux 上是否支持装到别的目录/是否顺带改 .bashrc（改了也只救交互终端，救不了 detect）。
- 把 PATH preamble 加到 serve 的 guest_exec 前面解决不了 153（问题不是 PATH 劫持而是落点不在 PATH）；修法是注册表加依赖检查（detect npm/pip）+ 落点感知（detect 也查 ~/.local/bin）。

## 建议修复方向（供第二天的人参考，非结论）

① codex/gemini 的 install 改成 `node <npm-equivalent>` 或先装 npm（apt）并如实报告依赖缺失；② detect 对每个 agent 查全落点（`command -v X || [ -x "$HOME/.local/bin/X" ]`）；③ 面板 note 标注依赖。
