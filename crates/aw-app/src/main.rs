#![forbid(unsafe_code)]

use aw_app::{AppState, free_port, server, spec};
use rune::App;

struct Args {
    server: Option<String>,
    listen: std::net::SocketAddr,
    rune_args: Vec<String>,
}

fn parse_args() -> Args {
    let mut server = None;
    let mut listen = "127.0.0.1:5600".parse().expect("default listen address");
    let mut rune_args = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--server" => server = args.next(),
            "--listen" => {
                if let Some(value) = args.next() {
                    listen = value.parse().expect("invalid --listen address");
                }
            }
            _ => rune_args.push(arg),
        }
    }
    Args {
        server,
        listen,
        rune_args,
    }
}

fn main() {
    let Args {
        server,
        listen,
        rune_args,
    } = parse_args();
    let server_url = if let Some(server) = server {
        server
    } else {
        let host = listen.ip().to_string();
        let port = if listen.port() == 0 {
            free_port(&host)
        } else {
            listen.port()
        };
        server::spawn_embedded("default", &host, port).expect("start embedded server")
    };

    let app = App::new(spec()).args(rune_args);
    let handle = app.handle();
    app.init(move || AppState::new(server_url))
        .on_ready(move |_| {
            handle.update(|s, tx| {
                tx.instant();
                s.begin_refresh(0.0);
            });
        })
        .run();
}
