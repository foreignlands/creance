// 管线入口（阶段 0 legacy 迁移壳）：样式 → xterm 桥 → legacy 应用逻辑。
// 顺序敏感：legacy 顶层代码在 import 时立即执行（refresh/refreshAgents），
// xterm 桥必须先就位。
import './legacy/workbench.css';
import '@xterm/xterm/css/xterm.css';
import './xterm-globals';
import './legacy/workbench-app.js';
