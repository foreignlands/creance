//! Static assistant entry points. Neither command constructs an Environment
//! or attempts to read a profile, inspect a guest or contact a provider.

#[derive(clap::Subcommand)]
pub enum Command {
    /// Print the installer protocol and supported CLI operations as one JSON object.
    Capabilities,
    /// Print the same setup request as the first-run copy button.
    Prompt,
}

pub fn run(command: Command) -> i32 {
    match command {
        Command::Capabilities => {
            let capabilities = serde_json::json!({
                "protocol": 1,
                "status": "completed",
                "data": {
                    "product": env!("CARGO_PKG_NAME"),
                    "version": env!("CARGO_PKG_VERSION"),
                    "os": std::env::consts::OS,
                    "arch": std::env::consts::ARCH,
                    // Native CLI spellings, not a grant to run the commands.
                    "operations": [
                        "agent capabilities", "agent prompt", "version", "doctor", "list",
                        "proxy-import", "proxy-status", "proxy-select", "check", "setup", "up"
                    ]
                }
            });
            println!("{capabilities}");
        }
        Command::Prompt => print!(
            "{}",
            include_str!("../../../ui/src/next/install-prompt.txt")
        ),
    }
    0
}
