mod netstack;
mod qcow;
mod vm;

use std::path::PathBuf;

use clap::{Parser, Subcommand, ValueEnum};
use vm::{BootOptions, NetworkMode};

#[derive(Parser)]
#[command(name = "vz-spike", about = "creance macOS Virtualization.framework spike")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    ConvertQcow2 {
        input: PathBuf,
        output: PathBuf,
    },
    Boot {
        #[arg(long)]
        disk: PathBuf,
        #[arg(long)]
        seed: PathBuf,
        #[arg(long, default_value = "work/vm")]
        work_dir: PathBuf,
        #[arg(long, value_enum, default_value_t = NetworkModeArg::HostHeld)]
        network: NetworkModeArg,
        #[arg(long, default_value = "02:76:73:70:69:6b")]
        guest_mac: String,
        #[arg(long, default_value = "02:76:73:70:69:01")]
        host_mac: String,
        #[arg(long, default_value = "10.20.30.2")]
        guest_ip: String,
        #[arg(long, default_value = "10.20.30.1")]
        gateway_ip: String,
        #[arg(long, default_value_t = 17896)]
        mihomo_port: u16,
        #[arg(long, default_value_t = 0)]
        duration_secs: u64,
        #[arg(long, default_value_t = 2)]
        cpus: usize,
        #[arg(long, default_value_t = 2048)]
        memory_mib: u64,
        #[arg(long, default_value_t = 1024)]
        vsock_port: u32,
        #[arg(long, default_value = "work/console.log")]
        console_log: PathBuf,
        #[arg(long, default_value = "work/netstack.log")]
        net_log: PathBuf,
    },
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum NetworkModeArg {
    Nat,
    HostHeld,
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    let cli = Cli::parse();
    match cli.command {
        Command::ConvertQcow2 { input, output } => {
            if let Err(e) = qcow::convert_qcow2_to_raw(input, output) {
                eprintln!("convert failed: {e:#}");
                std::process::exit(1);
            }
        }
        Command::Boot {
            disk,
            seed,
            work_dir,
            network,
            guest_mac,
            host_mac,
            guest_ip,
            gateway_ip,
            mihomo_port,
            duration_secs,
            cpus,
            memory_mib,
            vsock_port,
            console_log,
            net_log,
        } => {
            let opts = BootOptions {
                disk,
                seed,
                work_dir,
                network_mode: match network {
                    NetworkModeArg::Nat => NetworkMode::Nat,
                    NetworkModeArg::HostHeld => NetworkMode::HostHeld,
                },
                guest_mac,
                host_mac: parse_mac(&host_mac).unwrap_or_else(|| panic!("invalid host MAC {host_mac}")),
                guest_ip: parse_ipv4(&guest_ip).unwrap_or_else(|| panic!("invalid guest IPv4 {guest_ip}")),
                gateway_ip: parse_ipv4(&gateway_ip).unwrap_or_else(|| panic!("invalid gateway IPv4 {gateway_ip}")),
                mihomo_port,
                duration_secs,
                cpus,
                memory_mib,
                vsock_port,
                console_log,
                net_log,
            };
            std::thread::spawn(move || {
                if let Err(e) = vm::run_boot(opts) {
                    eprintln!("boot failed: {e:#}");
                    std::process::exit(1);
                }
                if duration_secs > 0 {
                    std::process::exit(0);
                }
            });

            extern "C" {
                fn dispatch_main();
            }
            unsafe { dispatch_main() };
        }
    }
}

fn parse_ipv4(s: &str) -> Option<[u8; 4]> {
    let mut out = [0u8; 4];
    let parts: Vec<&str> = s.split('.').collect();
    if parts.len() != 4 {
        return None;
    }
    for (i, part) in parts.iter().enumerate() {
        out[i] = part.parse().ok()?;
    }
    Some(out)
}

fn parse_mac(s: &str) -> Option<[u8; 6]> {
    let mut out = [0u8; 6];
    let parts: Vec<&str> = s.split(':').collect();
    if parts.len() != 6 {
        return None;
    }
    for (i, part) in parts.iter().enumerate() {
        out[i] = u8::from_str_radix(part, 16).ok()?;
    }
    Some(out)
}
