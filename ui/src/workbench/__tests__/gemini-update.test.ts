import {afterEach, describe, expect, it} from 'vitest';
import {mkdtempSync, mkdirSync, writeFileSync, symlinkSync, readlinkSync, rmSync, readFileSync, chmodSync, realpathSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join, dirname} from 'node:path';
import {fileURLToPath} from 'node:url';
import {spawnSync} from 'node:child_process';
import {createHash} from 'node:crypto';
const updater=fileURLToPath(new URL('../../../../crates/creance/src/gemini-update.mjs', import.meta.url));
const roots:string[]=[];
afterEach(()=>{ for(const root of roots.splice(0)) rmSync(root,{recursive:true,force:true}); });
function fixture(latest='1.1.0', tamper: 'none'|'digest'|'name'|'url'|'bundleVersion'='none'){
  const root=realpathSync(mkdtempSync(join(tmpdir(),'creance-gemini-test-'))); roots.push(root);
  const home=join(root,'home'), managed=join(home,'.local/share/creance'), old=join(managed,'gemini.Old123');
  const bin=join(home,'.local/bin'), link=join(bin,'gemini'), work=join(root,'work'), fake=join(root,'fake');
  const archiveRoot=join(root,'archive');
  function bundle(dir:string,version:string) {
    const entry=join(dir,'package/bundle/gemini.js');
    mkdirSync(dirname(entry),{recursive:true});
    writeFileSync(join(dir,'package/package.json'),JSON.stringify({name:'@google/gemini-cli',version}));
    writeFileSync(entry,`#!/usr/bin/env node\nconsole.log('${version}')\n`,{mode:0o755});
    return entry;
  }
  const oldEntry=bundle(old,'1.0.0'); mkdirSync(bin,{recursive:true}); symlinkSync(oldEntry,link);
  bundle(archiveRoot,tamper==='bundleVersion'?'1.0.2':latest);
  mkdirSync(work); mkdirSync(fake);
  const tar=join(root,'bundle.tgz');
  expect(spawnSync('tar',['-czf',tar,'-C',archiveRoot,'package']).status).toBe(0);
  const hash=createHash('sha512').update(readFileSync(tar)).digest('base64');
  const meta=join(root,'meta.json');
  writeFileSync(meta,JSON.stringify({name:tamper==='name'?'other':'@google/gemini-cli',version:latest,dist:{
    tarball:tamper==='url'?'https://example.invalid/gemini.tgz':`https://registry.npmjs.org/@google/gemini-cli/-/gemini-cli-${latest}.tgz`,
    integrity:'sha512-'+(tamper==='digest'?Buffer.alloc(64).toString('base64'):hash)
  }}));
  const curl=join(fake,'curl');
  writeFileSync(curl,`#!/bin/sh
while [ "$#" -gt 0 ]; do
  case "$1" in -o) shift; out="$1";; https://*) url="$1";; esac
  shift
done
case "$url" in
  */latest) cp "$FIXTURE_META" "$out";;
  *.tgz) cp "$FIXTURE_TAR" "$out";;
  *) exit 1;;
esac
`);
  chmodSync(curl,0o755);
  return {link,oldEntry,run:()=>spawnSync(process.execPath,[updater],{cwd:work,
    env:{...process.env,HOME:home,PATH:fake+':'+dirname(process.execPath)+':/usr/bin:/bin',FIXTURE_META:meta,FIXTURE_TAR:tar},
    encoding:'utf8',timeout:30000})};
}
describe('verified Gemini updater',()=>{
  it('publishes a newer verified runnable bundle, preserving the old version',()=>{
    const f=fixture(); const r=f.run(); expect(r.status,r.stderr).toBe(0);
    expect(readlinkSync(f.link)).not.toBe(f.oldEntry);
    expect(readFileSync(f.oldEntry,'utf8')).toContain('1.0.0');
    expect(readFileSync(readlinkSync(f.link),'utf8')).toContain('1.1.0');
  });
  for(const condition of ['digest','url','name','bundleVersion'] as const) {
    it('preserves the installed entry on '+condition+' mismatch',()=>{
      const f=fixture('1.1.0',condition); const r=f.run(); expect(r.status).not.toBe(0);
      expect(r.stderr).toContain({digest:'校验失败',url:'下载地址',name:'元数据无效',bundleVersion:'解包版本'}[condition]);
      expect(readlinkSync(f.link)).toBe(f.oldEntry);
    });
  }
  it('does not downgrade',()=>{const f=fixture('0.9.9'); expect(f.run().status).toBe(0); expect(readlinkSync(f.link)).toBe(f.oldEntry);});
  it('does not replace a personal installation',()=>{
    const f=fixture(); rmSync(f.link); writeFileSync(f.link,'personal',{mode:0o755});
    expect(f.run().status).not.toBe(0); expect(readFileSync(f.link,'utf8')).toBe('personal');
  });
});
