//! Workbench service tests: loopback-only routing, CSRF guard, and API
//! responses against a real server. The same bound listener is used for the entire test.

use creance_net::testsupport::{MixedProxy, StaticServer};

mod util;

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

const SUB_YAML: &str = "proxies:\n  - name: US-Exit\n    type: ss\n    server: 192.0.2.10\n    port: 8388\n    cipher: aes-128-gcm\n    password: x\n";

fn start_server(profile: &str, config_path: &str) -> u16 {
    let environment = creance::lifecycle::Environment::from_config(config_path);
    assert_eq!(environment.profile(), profile);
    let server = creance::serve::Workbench::bind(environment, 0).unwrap();
    let port = server.port();
    std::thread::spawn(move || server.run().unwrap());
    // Wait until it answers an HTTP request, not merely accepts TCP: the
    // bind may still be settling when a bare connect succeeds.
    for _ in 0..100 {
        if let Ok(mut stream) = TcpStream::connect(("127.0.0.1", port)) {
            stream.set_read_timeout(Some(Duration::from_secs(2))).ok();
            if stream
                .write_all(b"GET /api/status HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
                .is_ok()
            {
                let mut buf = Vec::new();
                if stream.read_to_end(&mut buf).is_ok()
                    && String::from_utf8_lossy(&buf).contains("200")
                {
                    return port;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("workbench did not start");
}

fn raw(port: u16, request: &str) -> (String, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    stream.write_all(request.as_bytes()).unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap_or(0);
    let head = String::from_utf8_lossy(&raw[..split]).into_owned();
    let body = String::from_utf8_lossy(&raw[split + 4..]).into_owned();
    let status = head.lines().next().unwrap_or_default().to_owned();
    (status, body)
}

/// 变更令牌（STRICT-REVIEW §5.3 / F-140）：serve 启动即持久化到
/// <profile>/serve-token-<port>；调用方必须按端口读，不存在共享文件。
fn mutation_token(profile: &str, port: u16) -> String {
    let path = format!("{profile}/serve-token-{port}");
    for _ in 0..100 {
        if let Ok(t) = std::fs::read_to_string(&path) {
            let t = t.trim().to_owned();
            if !t.is_empty() {
                // F-135: the token is for this uid alone. The code said the
                // file is written 0600; this reads the mode off the disk.
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    assert_eq!(
                        std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                        0o600,
                        "the token file must not be readable beyond its owner"
                    );
                }
                return t;
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("serve-token never materialized");
}

fn post(port: u16, path: &str, body: &str, token: &str) -> (String, String) {
    raw(
        port,
        &format!(
            "POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nx-creance-token: {token}\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        ),
    )
}

#[test]
fn workbench_end_to_end() {
    // The loopback stub servers speak plaintext http; the https-only
    // subscription policy (FINDING-009) has its own unit coverage.
    // Test binary runs its cases on one thread; no env race.
    #[allow(unsafe_code)]
    unsafe {
        std::env::set_var("CREANCE_ALLOW_HTTP_SUB", "1")
    };
    let (profile, config_path) = util::fresh_profile();
    // Point the early /api/check at a port nothing can hold: a running
    // environment on this machine (limactl's forwarder) sits on the
    // default 17896 and turns the expected instant refusal into a hang.
    let mut closed_port = creance_vm::config::load(&config_path).unwrap();
    closed_port.proxy_url = "socks5://127.0.0.1:1".to_owned();
    creance_vm::config::write_private_config(&config_path, &closed_port).unwrap();
    let port = start_server(&profile, &config_path);
    let token = mutation_token(&profile, port);

    // ---- routing ----
    let (status, body) = raw(port, "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
    assert!(status.contains("200"), "{status}");
    assert!(body.contains("creance"));
    let (status, body) = raw(port, "GET /api/status HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
    assert!(status.contains("200"), "{status}");
    assert!(body.contains("\"applied\":false"), "{body}");
    let (status, _) = raw(port, "GET /api/none HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
    assert!(status.contains("404"), "{status}");

    // ---- mutation token gate + CSRF guard (STRICT-REVIEW §5.3) ----
    // 有令牌、无 Origin（curl/CLI 形态）：放行。
    let (status, _) = post(port, "/api/proxy/stop", "{}", &token);
    assert!(
        status.contains("200"),
        "valid token, no Origin: allowed {status}"
    );
    // 无令牌：403——无论有无 Origin。
    let (status, body) = raw(
        port,
        "POST /api/proxy/stop HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 2\r\n\r\n{}",
    );
    assert!(
        status.contains("403"),
        "no token must be refused {status}: {body}"
    );
    // 有令牌但 Origin 为远程站：403（跨站 CSRF 形态）。
    let (status, body) = raw(
        port,
        &format!(
            "POST /api/proxy/stop HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: http://evil.example\r\nx-creance-token: {token}\r\nContent-Length: 2\r\n\r\n{{}}"
        ),
    );
    assert!(status.contains("403"), "{status}: {body}");

    // Oversized bodies are rejected before parsing.
    let (status, _) = post(port, "/api/check", "x", &token);
    // (small body passes the size guard and reaches the handler; the check
    // itself fails closed against a dead proxy)
    assert!(status.contains("409"), "{status}");

    // ---- import over the loopback proxy, then select ----
    let proxy = MixedProxy::start(vec![]);
    let target = StaticServer::start(SUB_YAML.as_bytes().to_vec());
    let config = {
        let mut c = creance_vm::config::load(&config_path).unwrap();
        c.proxy_url = proxy.socks5_url();
        c
    };
    creance_vm::config::write_private_config(&config_path, &config).unwrap();

    let import = format!("{{\"name\":\"wb\",\"url\":\"http://{}/sub\"}}", target.addr);
    let (status, body) = post(port, "/api/proxy/import", &import, &token);
    assert!(status.contains("200"), "{status}: {body}");
    assert!(body.contains("\"nodes\":1"), "{body}");

    let select = "{\"node\":\"US-Exit\"}";
    let (status, _) = post(port, "/api/proxy/select", select, &token);
    assert!(status.contains("200"), "{status}");

    let (status, body) = raw(port, "GET /api/status HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
    assert!(status.contains("200"));
    assert!(body.contains("\"applied\":true"), "{body}");
}

#[test]
fn the_desktop_keeps_the_selected_port_reserved_until_the_accept_loop_runs() {
    let env = creance::lifecycle::Environment::from_config(
        std::env::temp_dir()
            .join(creance_vm::token())
            .join("config.json")
            .to_str()
            .unwrap(),
    );
    let server = creance::serve::Workbench::bind(env, 0).unwrap();
    let port = server.port();
    assert_ne!(port, 0);
    assert!(std::net::TcpListener::bind(("127.0.0.1", port)).is_err());
    drop(server);
}
