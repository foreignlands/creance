// xterm 单轨（npm 打包）：legacy workbench 以 script-tag 时代的全局名引用
// Terminal 与 FitAddon.FitAddon——在此桥接，页面里不再有 /static/xterm* 路由。
import { Terminal } from '@xterm/xterm';
import { FitAddon } from '@xterm/addon-fit';

(window as unknown as Record<string, unknown>).Terminal = Terminal;
(window as unknown as Record<string, unknown>).FitAddon = { FitAddon };
