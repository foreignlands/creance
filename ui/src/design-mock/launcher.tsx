// Workbench direction. Sample layout only, no service connections.
import { AppWindow, Boxes, Terminal, Globe, Settings, Bot, UserRound } from '../ui/icons';
import '../workbench/launcher.css';
import '../workbench/updates.css';
import guide from '../workbench/updates.html?raw';

import { agentRows, launcherTiles } from '../workbench/launcher';
import type { AgentInfo } from '../api/types.gen';

const samples: AgentInfo[] = [
  ['claude-desktop','Claude Desktop'],['chatgpt','ChatGPT (Codex)'],
  ['opencode-desktop','OpenCode Desktop'],['antigravity','Antigravity'],
  ['browser','浏览器'],['codex','Codex CLI'],['claude-code','Claude Code CLI'],
].map(([id,name],i) => ({
  id, name, kind: i < 4 ? 'desktop' : i === 4 ? 'web' : 'cli',
  note: ['Linux 测试版 · 不沿用 CLI 隐私设置','在应用内选择 Codex','签名发布','需要手动安装','浏览网页和完成登录授权','独立安装器','模型请求仍会外发'][i], installable: i !== 3 && i !== 4, updatable: i > 4,
}));
const fixed = (s: string) => s;

export function UpdateSample() {
  return <Launcher updates />;
}

export function Launcher({updates=false}={}) {
  return <div className="wb">
    <aside className="rail">
      <div className="wordmark">Creance</div>
      <h3>工作区</h3>
      <button aria-current={updates?undefined:"page"}><Boxes size={18}/>应用</button>
      <button><AppWindow size={18}/>来宾桌面</button>
      <button><Terminal size={18}/>来宾终端</button>
      <h3>管理</h3>
      <button><Globe size={18}/>网络与环境</button>
      <button><Bot size={18}/>MCP 工具</button>
      <button><UserRound size={18}/>用量与额度</button>
      <button><Settings size={18}/>操作记录</button>
      <button aria-current={updates?"page":undefined}><Settings size={18}/>版本与更新</button>
      <div className="rail-foot">界面预览 · 示例环境</div>
    </aside>
    <main>{updates && <section className="pane updates" dangerouslySetInnerHTML={{__html:guide
      .replace('正在读取版本…','Ubuntu · 系统安装包')
      .replace('正在检查本地安装记录…','本地索引中有 0.10.1 可用。请通过系统更新器核对来源与版本。')
      .replace('id="running-version">','id="running-version">0.10.0')
      .replace(' disabled','')}}/>}<section className="pane" hidden={updates}>
      <div className="apps-heading">
        <h1>应用</h1>
        <div className="search-box"><input type="search" aria-label="搜索应用" placeholder="搜索应用" /></div>
        <div className="views"><button aria-pressed="true">启动台</button><button aria-pressed="false">列表</button></div></div>
      <div className="environment-strip"><strong>环境已就绪</strong><button>查看环境 ›</button></div>
      <div id="shortcuts" dangerouslySetInnerHTML={{__html:launcherTiles(samples,['claude-desktop','codex'],fixed)}}/>
      <div className="guest-components">
        <div role="status"><strong>来宾显示组件</strong><span id="component-state">有更新</span><p id="component-detail">更新仅对新连接生效。</p></div>
        <div className="component-actions"><button className="ghost">重新检查</button><button>更新组件</button></div>
      </div>
      <div className="local-models">
        <button className="models-toggle" aria-expanded="false">
          <strong>本地模型</strong><span>OpenCode</span><span className="model-summary">按需下载</span>
        </button>
        <fieldset id="models-controls" hidden>
          <p className="models-caption">默认对话使用来宾内的模型和计算资源。</p>
        </fieldset>
        <details id="code-trial">
          <summary>GPU 编程试用 <span>OpenCode CLI · Python · Qwen2.5 7B</span></summary>
          <div className="host-setup">
            <div className="models-actions">
              <strong>主机 GPU <span id="host-memory">可用显存 9554 / 12227 MiB</span></strong>
              <button className="ghost">检查主机</button>
              <button className="ghost">下载缺少的组件</button>
            </div>
            <div className="host-assets"><span>Ollama 运行时 · 已找到</span><span>Qwen2.5 7B · 待下载</span></div>
            <p className="models-caption">主机可运行 Qwen2.5 7B。下载需要单独授权。</p>
          </div>
          <fieldset id="code-controls">
            <p className="models-caption">来宾需安装 OpenCode CLI 2.6.7。授权后，任务和代码经 SSH 发给 Linux 主机的 NVIDIA GPU 推理。只生成副本，不覆盖原件或运行代码。</p>
            <label htmlFor="code-files">来宾文件（可选，每行一个文件名）</label>
            <textarea id="code-files" rows={2} placeholder={'cart.py\norders.py'} />
            <p className="models-caption">取自 ~/Creance，最多 4 个 .py 文件，单个 8 KiB，合计 16 KiB。留空新建 solution.py。</p>
            <label htmlFor="code-task">编程任务（必填，最多 1500 字）</label>
            <textarea id="code-task" rows={3} placeholder="例如，修复合计金额并同步调整订单校验。" />
            <div className="models-actions"><button disabled>授权本次 GPU 编程</button></div>
          </fieldset>
        </details>
      </div>
      <div id="agent-list" dangerouslySetInnerHTML={{__html:agentRows(samples,fixed)}}/>
    </section></main>
  </div>;
}
