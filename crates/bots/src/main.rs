//! Bots on a galaxy server, from outside it (the server can also run its own: `--bots`).
//!
//!     mmo-bots [--server ws://127.0.0.1:7777/ws] [--count 24]

use anyhow::{Context, Result};

#[tokio::main]
async fn main() -> Result<()> {
    let mut url = format!("ws://127.0.0.1:{}/ws", mmo_protocol::DEFAULT_PORT);
    let mut count = 24;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().with_context(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--server" => url = value()?,
            "--count" => count = value()?.parse()?,
            other => anyhow::bail!("unknown option {other}"),
        }
    }
    println!("{count} bot(s) playing on {url}");
    mmo_bots::fleet(url, count).await;
    tokio::signal::ctrl_c().await?;
    Ok(())
}
