//! 插件命令面：`plugin-list`（打印注册表）/ `plugin-call`（经 gate
//! 通道执行一次白名单调用=微型 gate-open）。

use super::*;

pub fn cmd_plugin_list(profile: String) -> i32 {
    let path = creance_vm::paths::join(&profile, "plugins.json");
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            println!("{text}");
            0
        }
        Err(e) => fail(format!("无插件注册表 {path}：{e}")),
    }
}

pub fn cmd_plugin_call(name: String, args: Vec<String>) -> i32 {
    let env = Environment::current();
    if let Err(e) = require_settled(env.profile()) {
        return fail(e);
    }
    let dir = crate::serve::gate_instance_dir(env.profile());
    let client = match creance_gate::gate::active_daemon(env.profile(), env.config_path(), &dir) {
        Ok(Some(client)) => client,
        Ok(None) => return fail("请先启动当前环境。".into()),
        Err(e) => return fail(e),
    };
    match client.plugin_call(&name, &args) {
        Ok(v) => {
            if let Some(s) = v.get("stdout").and_then(|x| x.as_str()) {
                print!("{s}");
            }
            if let Some(s) = v.get("stderr").and_then(|x| x.as_str())
                && !s.is_empty()
            {
                eprint!("{s}");
            }
            v.get("exit").and_then(|x| x.as_i64()).unwrap_or(1) as i32
        }
        Err(e) => fail(format!("插件调用被拒：{e}")),
    }
}
