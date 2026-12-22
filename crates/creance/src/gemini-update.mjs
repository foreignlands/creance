// Guest-only updater for the bundle installed by Creance. Registry metadata
// and the tarball are separate, HTTPS-only downloads. Do not run npm hooks.
// A SHA-512 mismatch or incomplete bundle never replaces the live symlink.
import { readFileSync, lstatSync, readlinkSync, realpathSync, mkdtempSync,
  symlinkSync, renameSync, rmSync, accessSync, constants } from 'node:fs';
import { createHash, timingSafeEqual } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import path from 'node:path';

const home = process.env.HOME;
const link = path.join(home, '.local/bin/gemini');
const root = path.join(home, '.local/share/creance');
const registry = 'https://registry.npmjs.org';
const name = '@google/gemini-cli';
const versionPattern = /^(0|[1-9][0-9]{0,7})\.(0|[1-9][0-9]{0,7})\.(0|[1-9][0-9]{0,7})$/;
const bundleEntry = 'package/bundle/gemini.js';
function requireThat(ok, message) { if (!ok) throw new Error(message); }
function run(cmd, args, timeout) {
  const r = spawnSync(cmd, args, {timeout, stdio: ['ignore','pipe','pipe'], encoding: 'utf8'});
  requireThat(r.status === 0, 'Gemini 下载、解包或版本检查失败: ' + cmd);
  return r.stdout;
}
function download(url, file, maxBytes) {
  // Do not accept a redirect to a different registry, even over HTTPS.
  run('curl', ['-q','--noproxy','*','-fsS','--proto','=https','--max-filesize',
    String(maxBytes),'--connect-timeout','30','-m','120','-o',file,url], 130000);
  requireThat(lstatSync(file).size <= maxBytes, 'Gemini 下载超过大小限制');
}
function compare(a,b) {
  requireThat(versionPattern.test(a) && versionPattern.test(b), 'Gemini 版本格式无效');
  const aa=a.split('.').map(Number), bb=b.split('.').map(Number);
  for(let i=0;i<3;i++) if(aa[i]!==bb[i]) return aa[i]-bb[i];
  return 0;
}
function manifest(dir) {
  const m=JSON.parse(readFileSync(path.join(dir,'package/package.json'),'utf8'));
  requireThat(m.name===name && versionPattern.test(m.version), 'Gemini 包清单无效');
  return m;
}
let staged, swapDir;
try {
  requireThat(Number(process.versions.node.split('.')[0]) >= 20, 'Gemini 需要 Node.js 20+');
  requireThat(lstatSync(link).isSymbolicLink(), '拒绝覆盖非 Creance Gemini 安装');
  const original=readlinkSync(link);
  const oldDir=path.resolve(path.dirname(link),original,'../../..');
  const resolved=realpathSync(link);
  // The initial installer created a direct, absolute link into the private
  // gemini.<random>/package/bundle directory. Never replace other layouts.
  requireThat(path.isAbsolute(original) && path.dirname(oldDir)===root &&
    /^gemini\.[A-Za-z0-9]+$/.test(path.basename(oldDir)) &&
    original===path.join(oldDir,bundleEntry) && resolved===original &&
    realpathSync(root)===root, '拒绝覆盖非 Creance Gemini 安装');
  const current=manifest(oldDir).version;
  download(registry+'/@google%2fgemini-cli/latest','metadata.json',1024*1024);
  const meta=JSON.parse(readFileSync('metadata.json','utf8'));
  requireThat(meta.name===name && typeof meta.version==='string' &&
    versionPattern.test(meta.version), 'Gemini registry 元数据无效');
  const expectedUrl=registry+'/@google/gemini-cli/-/gemini-cli-'+meta.version+'.tgz';
  requireThat(meta.dist?.tarball===expectedUrl, 'Gemini 下载地址不属于固定官方包');
  const sri=meta.dist?.integrity;
  requireThat(typeof sri==='string' && /^sha512-[A-Za-z0-9+/]{86}==$/.test(sri),
    'Gemini 缺少有效 SHA-512 完整性摘要');
  const expected=Buffer.from(sri.slice(7),'base64');
  requireThat(expected.length===64 && expected.toString('base64')===sri.slice(7),
    'Gemini 摘要编码无效');
  // Current/newer installs are kept, including when latest moves backward.
  if(compare(meta.version,current)<=0) {
    console.log('Gemini 当前版本已不低于官方 latest');
  } else {
    download(expectedUrl,'bundle.tgz',64*1024*1024);
    const actual=createHash('sha512').update(readFileSync('bundle.tgz')).digest();
    requireThat(timingSafeEqual(actual,expected),'Gemini 下载 SHA-512 校验失败');
    staged=mkdtempSync(path.join(root,'gemini.'));
    run('tar',['--no-same-owner','-xzf','bundle.tgz','-C',staged],60000);
    const entry=path.join(staged,bundleEntry);
    requireThat(manifest(staged).version===meta.version &&
      lstatSync(entry).isFile() && realpathSync(entry)===entry, 'Gemini 解包版本或入口不一致');
    accessSync(entry,constants.X_OK);
    const version=run('node',[entry,'--version'],30000).trim();
    requireThat(version===meta.version,'Gemini 新版本运行检查失败');
    // Publish only a verified bundle. Atomic replacement; retain the old
    // bundle for recovery; refuse an observed independent link change.
    // The shared install/update flock serializes cooperating Creance calls;
    // it is not a compare-and-swap against arbitrary manual writes.
    swapDir=mkdtempSync(path.join(path.dirname(link),'.gemini-update.'));
    const swap=path.join(swapDir,'link');
    symlinkSync(entry,swap);
    requireThat(lstatSync(link).isSymbolicLink() && readlinkSync(link)===original,
      'Gemini 入口已变更，请重新检查');
    renameSync(swap,link);
    staged=undefined;
    console.log('Gemini 已更新至 '+meta.version);
  }
} catch (err) {
  console.error('creance: '+(err instanceof Error ? err.message : 'Gemini 更新失败'));
  process.exitCode=1;
} finally {
  if(swapDir) rmSync(swapDir,{recursive:true,force:true});
  if(staged) rmSync(staged,{recursive:true,force:true});
}
