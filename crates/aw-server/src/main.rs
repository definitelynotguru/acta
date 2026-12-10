#![forbid(unsafe_code)]

use aw_server::{ServerState, spawn_server};
use aw_store::Store;
use clap::Parser;
use std::net::SocketAddr;
use std::sync::Arc;

#[derive(Parser, Debug)]
#[command(about = "ActivityWatch-compatible Rust API server")]
struct Args {
    #[arg(long, default_value = "127.0.0.1:5600")]
    listen: SocketAddr,
    #[arg(long, default_value = "activitywatch-rune.db")]
    database: String,
    #[arg(long)]
    testing: bool,
}

fn main() -> std::io::Result<()> {
    let args = Args::parse();
    let store = if args.testing {
        Arc::new(Store::in_memory().expect("memory store"))
    } else {
        Arc::new(Store::open(&args.database).expect("open datastore"))
    };
    let bound = spawn_server(ServerState::new(store, args.testing), args.listen)?;
    println!("aw-server listening on http://{bound}");
    loop {
        std::thread::park();
    }
}
