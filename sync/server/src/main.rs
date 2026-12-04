use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use chrono::{Local, TimeZone};
use clap::{Parser, Subcommand};
use grindlog_sync_server::http::{AppState, serve};
use grindlog_sync_server::store::{CODE_TTL_MS, Store};
use tracing_subscriber::EnvFilter;

type AnyResult<T> = Result<T, Box<dyn std::error::Error>>;

#[derive(Parser)]
#[command(
    name = "grindlog-sync",
    version,
    about = "Grindlog end-to-end encrypted sync server"
)]
struct Cli {
    /// Server database path.
    #[arg(
        long,
        global = true,
        env = "GRINDLOG_SYNC_DB",
        default_value = "/var/lib/grindlog-sync/sync.db"
    )]
    db: PathBuf,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Run the HTTP server (behind Nginx).
    Serve {
        #[arg(long, env = "GRINDLOG_SYNC_LISTEN", default_value = "127.0.0.1:8787")]
        listen: SocketAddr,
    },
    /// Create a vault or issue a new enroll code.
    Vault {
        #[command(subcommand)]
        cmd: VaultCmd,
    },
    /// List or revoke devices.
    Devices {
        #[command(subcommand)]
        cmd: DevicesCmd,
    },
    /// Show recent access records.
    Audit {
        #[command(subcommand)]
        cmd: AuditCmd,
    },
    /// Online backup (VACUUM INTO); keeps the newest `--keep` files in `backups/`.
    Backup {
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long, default_value_t = 14)]
        keep: usize,
    },
    /// Row counts, sizes and last sync time per device.
    Stats,
}

#[derive(Subcommand)]
enum VaultCmd {
    /// New vault and a one-time enroll code for its first device.
    Create,
    /// New enroll code for an existing vault.
    Code { vault: String },
}

#[derive(Subcommand)]
enum DevicesCmd {
    List,
    Revoke { id: String },
}

#[derive(Subcommand)]
enum AuditCmd {
    Tail {
        #[arg(short, default_value_t = 50)]
        n: usize,
    },
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn when(ms: Option<i64>) -> String {
    ms.and_then(|ms| Local.timestamp_millis_opt(ms).single())
        .map(|d| d.format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_else(|| "-".into())
}

fn run(cli: Cli) -> AnyResult<()> {
    match cli.cmd {
        Cmd::Serve { listen } => {
            tracing_subscriber::fmt()
                .with_env_filter(
                    EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
                )
                .init();
            let store = Store::open(&cli.db)?;
            let rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()?;
            rt.block_on(serve(AppState::new(store), listen))?;
        }
        Cmd::Vault {
            cmd: VaultCmd::Create,
        } => {
            let (id, code) = Store::open(&cli.db)?.create_vault()?;
            println!("vault  {id}");
            println!("code   {code}");
            println!("single use, expires in {} minutes", CODE_TTL_MS / 60_000);
        }
        Cmd::Vault {
            cmd: VaultCmd::Code { vault },
        } => {
            let (code, expires) = Store::open(&cli.db)?.issue_enroll_code(&vault)?;
            println!("code   {code}");
            println!("single use, expires {}", when(Some(expires)));
        }
        Cmd::Devices {
            cmd: DevicesCmd::List,
        } => {
            let devices = Store::open(&cli.db)?.devices()?;
            println!(
                "{:<36}  {:<20}  {:<19}  {:<19}  STATUS",
                "ID", "NAME", "CREATED", "LAST SEEN"
            );
            for d in devices {
                let status = d.revoked_at.map_or_else(
                    || "active".to_string(),
                    |t| format!("revoked {}", when(Some(t))),
                );
                println!(
                    "{:<36}  {:<20}  {:<19}  {:<19}  {status}",
                    d.id,
                    d.name,
                    when(Some(d.created_at)),
                    when(d.last_seen_at)
                );
            }
        }
        Cmd::Devices {
            cmd: DevicesCmd::Revoke { id },
        } => {
            if Store::open(&cli.db)?.revoke(&id)? {
                println!("revoked {id}");
            } else {
                return Err(format!("no active device {id}").into());
            }
        }
        Cmd::Audit {
            cmd: AuditCmd::Tail { n },
        } => {
            for a in Store::open(&cli.db)?.audit_tail(n)? {
                println!(
                    "{}  {:<12} {:<12} rows={:<4} bytes={:<8} device={} ip={}",
                    when(Some(a.ts)),
                    a.action,
                    a.status,
                    a.rows,
                    a.bytes,
                    a.device_id.as_deref().unwrap_or("-"),
                    a.ip.as_deref().unwrap_or("-")
                );
            }
        }
        Cmd::Backup { out, keep } => {
            let store = Store::open(&cli.db)?;
            let (target, dir) = match out {
                Some(p) => (p, None),
                None => {
                    let dir = cli.db.parent().unwrap_or(Path::new(".")).join("backups");
                    std::fs::create_dir_all(&dir)?;
                    let name = format!("sync-{}.db", Local::now().format("%Y%m%d-%H%M%S"));
                    (dir.join(name), Some(dir))
                }
            };
            store.backup(&target)?;
            println!("backup {}", target.display());
            if let Some(dir) = dir {
                let removed = prune(&dir, keep.max(1))?;
                if removed > 0 {
                    println!("pruned {removed} old backup(s)");
                }
            }
        }
        Cmd::Stats => {
            let store = Store::open(&cli.db)?;
            let s = store.stats()?;
            println!("vaults          {}", s.vaults);
            println!("active devices  {}", s.active_devices);
            println!("rows            {}", s.rows);
            println!("ciphertext      {} KiB", s.ct_bytes / 1024);
            println!("database        {} KiB", s.db_bytes / 1024);
            for d in store
                .devices()?
                .into_iter()
                .filter(|d| d.revoked_at.is_none())
            {
                println!("  {:<20} last seen {}", d.name, when(d.last_seen_at));
            }
        }
    }
    Ok(())
}

fn prune(dir: &Path, keep: usize) -> std::io::Result<usize> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("sync-") && n.ends_with(".db"))
        })
        .collect();
    files.sort();
    let extra = files.len().saturating_sub(keep);
    for p in &files[..extra] {
        std::fs::remove_file(p)?;
    }
    Ok(extra)
}
