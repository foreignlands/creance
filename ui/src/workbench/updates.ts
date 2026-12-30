import { apiPost } from '../api/client';
import type { HostUpdateResponse, DesktopInstaller, DesktopInstanceRequest } from '../api/types.gen';

const manual = '安装包升级前，请核对发布者签名与摘要，确认启动菜单和 CLI 指向同一版本。不要同时安装个人目录版和系统版。';
const apt = '此处只查看本机软件包索引。请在 Ubuntu 软件更新器中刷新软件列表，核对来源、版本和变更范围，再授权安装。';

export async function hostPreview() {
  const data = await apiPost<HostUpdateResponse>('/api/updates/preview', {});
  const version = data?.version;
  const plan = data?.plan;
  if (typeof version === 'string' && version) {
    const channel = 'Ubuntu · 系统安装包';
    switch (plan?.state) {
      case 'manual':
        return {version, channel:'独立安装', detail:'请通过原安装渠道检查更新。此入口不会更改系统软件源。', help:manual};
      case 'unconfirmed':
        return {version, channel, detail:'未确认更新计划。请在系统更新器中检查安装状态和软件来源。', help:apt};
      case 'unchanged':
        return {version, channel, detail:'本地索引未列出更高版本。刷新系统软件列表后可重新检查。', help:apt};
      case 'upgrade':
        if (typeof plan.candidate === 'string' && plan.candidate)
          return {version, channel, detail:`本地索引有 ${plan.candidate} 可用。请先在系统更新器中核对来源和版本。`, help:apt};
        break;
      case 'restart':
        if (typeof plan.installed === 'string' && plan.installed)
          return {version, channel, detail:`系统安装的是 ${plan.installed}，与运行版本不同。保存工作后退出并重开，核对启动入口。`, help:apt};
        break;
    }
  }
  throw Error('未能确认当前版本，请重新检查。');
}

export async function verifyInstaller(instance: string) {
  if (!instance) throw Error('请先确认运行中的来宾环境。');
  const service = await apiPost<DesktopInstaller, DesktopInstanceRequest>(
    '/api/desktop/verify-installer', {instance});
  if (service !== 'current' && service !== 'legacy') throw Error('未能确认服务状态，请保留原盘。');
  return service;
}
