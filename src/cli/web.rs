//! The `web` command: play the engine in a web browser.

use std::net::{IpAddr, SocketAddr};
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{Context, Result};
use chess::board::Board;
use chess::board::fen::STARTING_POSITION_FEN;
use chess::web::protocol::SideChoice;
use chess::web::server::WebServer;
use chess::web::session::{WebConfig, WebSession};

/// Search depth of the engine when the player does not set `--depth`. The same as `play`.
const DEFAULT_WEB_DEPTH: u8 = 6;

// Options for `web`.
#[derive(clap::Args)]
pub(crate) struct WebArgs {
    /// Search depth of the engine, in plies.
    #[arg(
        short,
        long,
        default_value_t = DEFAULT_WEB_DEPTH,
        value_parser = clap::value_parser!(u8).range(1..)
    )]
    depth: u8,
    /// Search time of the engine for each move, in milliseconds. Replaces `--depth`.
    #[arg(
        long,
        value_name = "MS",
        conflicts_with = "depth",
        value_parser = clap::value_parser!(u64).range(1..)
    )]
    movetime: Option<u64>,
    /// Your side: white, black, or random. Random selects again for each new game.
    #[arg(short, long, default_value = "random")]
    color: SideChoice,
    /// Start position, in FEN notation.
    #[arg(long = "fen", value_name = "FEN", default_value = STARTING_POSITION_FEN)]
    starting_position: Board,
    /// Port of the server. 0 selects a free port.
    #[arg(short, long, default_value_t = 0)]
    port: u16,
    /// Address of the server. Only this computer can connect to the default address.
    #[arg(long, default_value = "127.0.0.1")]
    host: IpAddr,
    /// Do not open the page in a browser.
    #[arg(long)]
    no_open: bool,
    /// Do not use the opening book.
    #[arg(long)]
    no_book: bool,
}

impl WebArgs {
    pub(crate) fn run(self) -> Result<()> {
        let session = WebSession::start(WebConfig {
            depth: self.depth,
            movetime: self.movetime.map(Duration::from_millis),
            player: self.color,
            start: self.starting_position,
            use_book: !self.no_book,
        })
        .context("failed to start the engine thread")?;
        let address = SocketAddr::new(self.host, self.port);
        let server = WebServer::bind(address, session)
            .with_context(|| format!("failed to listen on {address}"))?;

        let url = server.url();
        println!("Play the engine at {url}");
        if !self.host.is_loopback() {
            println!("Other computers on your network can also connect to this server.");
        }
        println!("Press Ctrl-C to stop the server.");
        if !self.no_open {
            open_browser(&url);
        }
        server.run();
        Ok(())
    }
}

/// Opens `url` in the default browser. If that fails, the player can open the printed URL.
fn open_browser(url: &str) {
    let mut command = if cfg!(target_os = "macos") {
        Command::new("open")
    } else if cfg!(target_os = "windows") {
        let mut command = Command::new("cmd");
        command.args(["/C", "start", ""]);
        command
    } else {
        Command::new("xdg-open")
    };
    let result = command
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if !matches!(result, Ok(status) if status.success()) {
        eprintln!("Cannot open a browser. Open {url} yourself.");
    }
}
