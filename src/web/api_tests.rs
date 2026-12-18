//! Tests of the HTTP API. Each test starts a server on a free port and sends raw HTTP requests.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::thread;
use std::time::{Duration, Instant};

use crate::board::fen::STARTING_POSITION_FEN;
use crate::web::protocol::{ErrorReply, GameState, Side, SideChoice, Status};
use crate::web::server::WebServer;
use crate::web::session::{WebConfig, WebSession};

/// The engine cannot complete this depth during a test.
const ENDLESS_DEPTH: u8 = 60;
const TIMEOUT: Duration = Duration::from_secs(30);

fn start_server(fen: &str, player: SideChoice, depth: u8) -> SocketAddr {
    let session = WebSession::start(WebConfig {
        depth,
        movetime: None,
        player,
        start: fen.parse().unwrap(),
        use_book: false,
    })
    .unwrap();
    let server = WebServer::bind("127.0.0.1:0".parse().unwrap(), session).unwrap();
    let address = server.address();
    thread::spawn(move || server.run());
    address
}

/// A raw HTTP request.
struct Call<'a> {
    method: &'a str,
    path: &'a str,
    host: Option<String>,
    headers: Vec<(&'a str, &'a str)>,
    body: Option<String>,
}

impl<'a> Call<'a> {
    fn new(address: SocketAddr, method: &'a str, path: &'a str) -> Self {
        Self {
            method,
            path,
            host: Some(address.to_string()),
            headers: Vec::new(),
            body: None,
        }
    }

    fn json(mut self, body: &str) -> Self {
        self.headers.push(("Content-Type", "application/json"));
        self.body = Some(body.to_string());
        self
    }

    /// Sends the request and returns the status and the body.
    fn send(self, address: SocketAddr) -> (u16, String) {
        let mut stream = TcpStream::connect(address).unwrap();
        let body = self.body.unwrap_or_default();
        write!(
            stream,
            "{} {} HTTP/1.1\r\nConnection: close\r\n",
            self.method, self.path
        )
        .unwrap();
        if let Some(host) = &self.host {
            write!(stream, "Host: {host}\r\n").unwrap();
        }
        for (name, value) in &self.headers {
            write!(stream, "{name}: {value}\r\n").unwrap();
        }
        write!(stream, "Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();

        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        let status = response[9..12].parse().unwrap();
        let body = response
            .split_once("\r\n\r\n")
            .map(|(_, body)| body.to_string())
            .unwrap_or_default();
        (status, body)
    }
}

fn state(address: SocketAddr) -> GameState {
    let (status, body) = Call::new(address, "GET", "/api/state").send(address);
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

fn idle(address: SocketAddr) -> GameState {
    let start = Instant::now();
    loop {
        let state = state(address);
        if !state.thinking {
            return state;
        }
        assert!(
            start.elapsed() < TIMEOUT,
            "the engine should finish its move"
        );
        thread::sleep(Duration::from_millis(20));
    }
}

fn post(address: SocketAddr, path: &str, body: &str) -> (u16, String) {
    Call::new(address, "POST", path).json(body).send(address)
}

fn play(address: SocketAddr, uci: &str) -> (u16, String) {
    let version = state(address).version;
    post(
        address,
        "/api/move",
        &format!(r#"{{"uci":"{uci}","version":{version}}}"#),
    )
}

fn error_reply(body: &str) -> ErrorReply {
    serde_json::from_str(body).unwrap()
}

#[test]
fn test_page_is_html() {
    let address = start_server(STARTING_POSITION_FEN, SideChoice::White, 1);
    let (status, body) = Call::new(address, "GET", "/").send(address);
    assert_eq!(status, 200);
    assert!(body.starts_with("<!DOCTYPE html>"), "{body}");
}

#[test]
fn test_state_and_refresh() {
    let address = start_server(STARTING_POSITION_FEN, SideChoice::White, 1);
    let first = state(address);
    assert_eq!(first.player, Side::White);
    assert_eq!(first.fen, STARTING_POSITION_FEN);
    assert_eq!(first.legal_moves.len(), 20);
    // A page refresh reads the same game.
    assert_eq!(state(address), first);
}

#[test]
fn test_player_move_and_engine_reply() {
    let address = start_server(STARTING_POSITION_FEN, SideChoice::White, 1);
    let (status, body) = play(address, "e2e4");
    assert_eq!(status, 200, "{body}");
    let reply: GameState = serde_json::from_str(&body).unwrap();
    assert!(reply.thinking);

    let state = idle(address);
    assert_eq!(state.history.len(), 2);
    assert_eq!(state.history[0].played.san, "e4");
    assert_eq!(state.turn, Side::White);
}

#[test]
fn test_illegal_move_is_400_with_the_state() {
    let address = start_server(STARTING_POSITION_FEN, SideChoice::White, 1);
    let (status, body) = play(address, "e2e5");
    assert_eq!(status, 400, "{body}");
    let reply = error_reply(&body);
    assert!(reply.error.contains("e2e5"), "{}", reply.error);
    assert_eq!(reply.state.unwrap().version, state(address).version);
}

#[test]
fn test_old_version_is_409() {
    let address = start_server(STARTING_POSITION_FEN, SideChoice::White, 1);
    let old = state(address).version;
    assert_eq!(play(address, "e2e4").0, 200);
    idle(address);
    let (status, body) = post(
        address,
        "/api/move",
        &format!(r#"{{"uci":"d2d4","version":{old}}}"#),
    );
    assert_eq!(status, 409, "{body}");
    assert!(error_reply(&body).state.is_some());
}

#[test]
fn test_undo_new_game_and_stop() {
    let address = start_server(STARTING_POSITION_FEN, SideChoice::White, ENDLESS_DEPTH);
    assert_eq!(play(address, "e2e4").0, 200);

    // Stop: the engine plays at once.
    let (status, body) = post(address, "/api/stop", "{}");
    assert_eq!(status, 200, "{body}");
    let state = idle(address);
    assert_eq!(state.history.len(), 2);

    // Undo: back to the start position.
    let (status, body) = post(
        address,
        "/api/undo",
        &format!(r#"{{"version":{}}}"#, state.version),
    );
    assert_eq!(status, 200, "{body}");
    let state: GameState = serde_json::from_str(&body).unwrap();
    assert!(state.history.is_empty());

    // New game from a FEN, as Black: the engine (White) thinks at once.
    let fen = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1";
    let (status, body) = post(
        address,
        "/api/new",
        &format!(r#"{{"player":"black","fen":"{fen}"}}"#),
    );
    assert_eq!(status, 200, "{body}");
    let state: GameState = serde_json::from_str(&body).unwrap();
    assert_eq!(state.start_fen, fen);
    assert_eq!(state.player, Side::Black);
    assert!(state.thinking);
    assert_eq!(post(address, "/api/stop", "{}").0, 200);
    assert_eq!(idle(address).history.len(), 1);
}

#[test]
fn test_bad_fen_is_400() {
    let address = start_server(STARTING_POSITION_FEN, SideChoice::White, 1);
    let (status, body) = post(address, "/api/new", r#"{"fen":"not a fen"}"#);
    assert_eq!(status, 400, "{body}");
}

#[test]
fn test_checkmate_over_http() {
    let address = start_server(
        "rnbqkbnr/pppp1ppp/8/4p3/8/5P2/PPPPP1PP/RNBQKBNR w KQkq - 0 2",
        SideChoice::White,
        2,
    );
    assert_eq!(play(address, "g2g4").0, 200);
    let state = idle(address);
    assert_eq!(state.status, Status::Checkmate);
    assert_eq!(state.winner, Some(Side::Black));
    assert_eq!(play(address, "a2a3").0, 409);
}

#[test]
fn test_requests_from_other_sites_are_403() {
    let address = start_server(STARTING_POSITION_FEN, SideChoice::White, 1);
    let port = address.port();

    let mut call = Call::new(address, "GET", "/api/state");
    call.host = Some(format!("evil.example:{port}"));
    assert_eq!(call.send(address).0, 403, "DNS rebinding");

    let mut call = Call::new(address, "GET", "/api/state");
    call.host = None;
    assert_eq!(call.send(address).0, 403, "no Host header");

    let mut call = Call::new(address, "POST", "/api/stop").json("{}");
    call.headers.push(("Origin", "http://evil.example"));
    assert_eq!(call.send(address).0, 403, "cross-site request");

    let origin = format!("http://localhost:{port}");
    let mut call = Call::new(address, "POST", "/api/stop").json("{}");
    call.host = Some(format!("localhost:{port}"));
    call.headers.push(("Origin", &origin));
    assert_eq!(call.send(address).0, 200, "own page");
}

#[test]
fn test_bad_requests() {
    let address = start_server(STARTING_POSITION_FEN, SideChoice::White, 1);

    let mut call = Call::new(address, "POST", "/api/stop");
    call.headers.push(("Content-Type", "text/plain"));
    call.body = Some("{}".to_string());
    assert_eq!(call.send(address).0, 415, "an HTML form cannot send JSON");

    assert_eq!(post(address, "/api/move", "{not json").0, 400);
    assert_eq!(post(address, "/api/move", &"x".repeat(70_000)).0, 413);
    assert_eq!(Call::new(address, "GET", "/api/move").send(address).0, 405);
    assert_eq!(Call::new(address, "GET", "/nothing").send(address).0, 404);
    assert_eq!(
        Call::new(address, "GET", "/api/state?after=3")
            .send(address)
            .0,
        200
    );
}
