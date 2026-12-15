//! The packaged CLI's first-run contract, with no VM, external service or credentials.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(10);

struct Profile(PathBuf);

impl Profile {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("creance-cli-smoke-{}", creance_vm::token()));
        fs::create_dir(&dir).expect("create isolated profile");
        Self(dir)
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_creance"));
        command
            .current_dir(&self.0)
            .env("CREANCE_CONFIG", self.0.join("config.json"));
        command
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Server(Child);

impl Server {
    fn start(profile: &Profile) -> (Self, SocketAddr) {
        let mut server = Self(
            profile
                .command()
                .args(["serve", "--port", "0"])
                .stderr(Stdio::piped())
                .stdout(Stdio::null())
                .spawn()
                .expect("start creance serve"),
        );
        let stderr = server.0.stderr.take().expect("serve stderr");
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                if let Some(addr) = line
                    .strip_prefix("creance workbench on http://")
                    .and_then(|line| line.split_whitespace().next())
                    .and_then(|addr| addr.parse::<SocketAddr>().ok())
                {
                    let _ = tx.send(addr);
                }
            }
        });
        let addr = rx
            .recv_timeout(TIMEOUT)
            .expect("serve reports bound address");
        assert!(addr.ip().is_loopback());
        (server, addr)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn get(addr: SocketAddr, path: &str) -> (String, Vec<u8>) {
    let mut stream = TcpStream::connect_timeout(&addr, TIMEOUT).expect("connect to CLI");
    stream.set_read_timeout(Some(TIMEOUT)).unwrap();
    stream.set_write_timeout(Some(TIMEOUT)).unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
    let end = response
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("HTTP headers");
    let head = String::from_utf8(response[..end].to_vec()).unwrap();
    assert_eq!(head.split_whitespace().nth(1), Some("200"), "GET {path}");
    (head, response.split_off(end + 4))
}

fn status(addr: SocketAddr) -> serde_json::Value {
    serde_json::from_slice(&get(addr, "/api/status").1).expect("decode status JSON")
}

#[test]
fn cli_first_run_serves_its_bundled_ui_and_tracks_initialization() {
    let profile = Profile::new();
    let (_server, addr) = Server::start(&profile);

    let empty = status(addr);
    assert_eq!(empty["configured"], false);
    assert_eq!(empty["onboarding_complete"], false);
    assert_eq!(empty["first_run"]["resume_step"], "welcome");
    assert_eq!(empty["first_run"]["after_proxy_step"], "setup");
    assert!(!profile.path().join("config.json").exists());

    let (head, bytes) = get(addr, "/");
    assert!(
        head.to_ascii_lowercase()
            .contains("content-type: text/html")
    );
    let html = String::from_utf8(bytes).unwrap();
    let asset = html
        .split('<')
        .filter(|tag| tag.starts_with("script ") && tag.contains("type=\"module\""))
        .find_map(|tag| tag.split_once("src=\"")?.1.split('"').next())
        .expect("first-run bundle entry");
    let path = format!(
        "/{}",
        asset.trim_start_matches("./").trim_start_matches('/')
    );
    assert!(path.starts_with("/assets/next-"));
    let (head, js) = get(addr, &path);
    assert!(
        head.to_ascii_lowercase()
            .contains("content-type: text/javascript")
    );
    assert!(!js.is_empty());

    let init = profile
        .command()
        .arg("init")
        .output()
        .expect("run creance init");
    assert!(
        init.status.success(),
        "creance init failed: {}",
        String::from_utf8_lossy(&init.stderr)
    );
    let configured = status(addr);
    assert_eq!(configured["configured"], true);
    assert_eq!(configured["setup_completed"], false);
    assert_eq!(configured["onboarding_complete"], false);
}

#[test]
fn proxy_readiness_only_output_omits_route_and_node_details() {
    let profile = Profile::new();
    fs::write(profile.path().join("config.json"), b"{broken").unwrap();
    let status = profile
        .command()
        .args(["proxy-status", "--readiness-only"])
        .output()
        .unwrap();
    assert_eq!(status.status.code(), Some(2));
    assert_eq!(status.stdout, b"core readiness: profile_unavailable\n");
    assert!(status.stderr.is_empty());

    fs::remove_file(profile.path().join("config.json")).unwrap();
    assert!(
        profile
            .command()
            .arg("init")
            .output()
            .unwrap()
            .status
            .success()
    );
    let status = profile
        .command()
        .args(["proxy-status", "--readiness-only"])
        .output()
        .unwrap();
    assert_eq!(status.status.code(), Some(2));
    assert_eq!(status.stdout, b"core readiness: no_matching_applied_node\n");
    assert!(status.stderr.is_empty());
}
