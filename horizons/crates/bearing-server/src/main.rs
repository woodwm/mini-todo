use bearing_server::{Error, Server, key, new_key};
use clap::Parser;
use std::{net::SocketAddr, path::PathBuf, process::ExitCode};

/// Keep a copy of a Bearing planner that your devices sync with.
#[derive(Parser)]
#[command(name = "bearing-server", version)]
struct Args {
    /// Folder for the server's own copy. It is created if needed.
    #[arg(long, value_name = "FOLDER")]
    data: PathBuf,

    /// Address to listen on.
    #[arg(long, default_value = "127.0.0.1:7717")]
    listen: SocketAddr,

    /// Accept connections from other computers. The server speaks plain HTTP,
    /// so put it behind something that adds HTTPS.
    #[arg(long)]
    allow_network: bool,

    /// Print the key to enter on each device, then exit.
    #[arg(long)]
    show_key: bool,

    /// Replace the key and print the new one, then exit. Every device and
    /// browser needs it after the server restarts.
    #[arg(long, conflicts_with = "show_key")]
    new_key: bool,
}

fn main() -> ExitCode {
    match run(Args::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: Args) -> Result<(), Box<dyn std::error::Error>> {
    if args.show_key {
        println!("{}", key(&args.data)?);
        return Ok(());
    }
    if args.new_key {
        println!("{}", new_key(&args.data)?);
        eprintln!("Restart the server if it is running. Until then the old key still works.");
        return Ok(());
    }
    if !args.listen.ip().is_loopback() && !args.allow_network {
        return Err(
            "Other computers could reach this address. Add --allow-network if that is intended."
                .into(),
        );
    }
    let server = Server::start(&args.data, args.listen)?;
    println!("Listening on http://{}", server.address());
    println!("Run with --show-key to see the key that devices need.");
    wait()?;
    println!("Stopping.");
    drop(server);
    Ok(())
}

/// Until Ctrl-C, or a service manager's request to stop.
fn wait() -> Result<(), Error> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    let runtime = runtime.map_err(|e| Error::from(e.to_string()))?;
    runtime
        .block_on(async {
            #[cfg(unix)]
            {
                use tokio::signal::unix::{SignalKind, signal};
                let mut terminate = signal(SignalKind::terminate())?;
                tokio::select! {
                    result = tokio::signal::ctrl_c() => result,
                    _ = terminate.recv() => Ok(()),
                }
            }
            #[cfg(not(unix))]
            tokio::signal::ctrl_c().await
        })
        .map_err(|e| Error::from(e.to_string()))
}
