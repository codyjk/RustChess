//! The HTTP server of the web UI.
//!
//! Routes:
//! - `GET /`: the page.
//! - `GET /api/state`: the game state.
//! - `POST /api/move`, `/api/undo`, `/api/new`, `/api/stop`: change the game. Each returns the new
//!   state, or an error with the current state.
//!
//! The server is for one local player. It rejects a request whose `Host` or `Origin` header names
//! another site, so a web page on another site cannot use it (DNS rebinding or cross-site
//! requests). A `POST` must have the `application/json` content type, so a cross-site HTML form
//! cannot send it.

use std::io::{self, Read};
use std::net::{IpAddr, SocketAddr};
use std::thread;

use serde::Serialize;
use serde::de::{DeserializeOwned, IgnoredAny};
use tiny_http::{Header, Method, Request, Response, Server};

use crate::web::protocol::{ErrorReply, GameState, MoveRequest, NewGameRequest, UndoRequest};
use crate::web::session::{ApiError, WebSession};

/// The page, built into the binary.
const PAGE: &str = include_str!("index.html");

/// The largest request body that the server reads.
const MAX_BODY_BYTES: u64 = 64 * 1024;

/// The number of threads that handle requests. A request waits for the engine thread only
/// briefly, so a few threads are enough for some browser tabs.
const HANDLER_THREADS: usize = 4;

/// The web server and the game that it serves.
pub struct WebServer {
    server: Server,
    session: WebSession,
    address: SocketAddr,
}

/// A reply: the HTTP status and the body.
struct Reply {
    status: u16,
    content_type: &'static str,
    body: Vec<u8>,
}

impl WebServer {
    /// Listens on `address`. Port 0 selects a free port.
    ///
    /// # Errors
    ///
    /// Returns an error if the server cannot listen on the address.
    pub fn bind(address: SocketAddr, session: WebSession) -> io::Result<Self> {
        let server = Server::http(address).map_err(io::Error::other)?;
        let address = server
            .server_addr()
            .to_ip()
            .ok_or_else(|| io::Error::other("the server does not listen on an IP address"))?;
        Ok(Self {
            server,
            session,
            address,
        })
    }

    /// Returns the address that the server listens on.
    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// Returns the URL of the page.
    pub fn url(&self) -> String {
        let host = match self.address.ip() {
            ip if ip.is_unspecified() => "localhost".to_string(),
            IpAddr::V6(ip) => format!("[{ip}]"),
            IpAddr::V4(ip) => ip.to_string(),
        };
        format!("http://{host}:{}/", self.address.port())
    }

    /// Handles requests until the process ends.
    pub fn run(&self) {
        thread::scope(|scope| {
            for _ in 0..HANDLER_THREADS {
                scope.spawn(|| {
                    while let Ok(request) = self.server.recv() {
                        self.handle(request);
                    }
                });
            }
        });
    }

    fn handle(&self, mut request: Request) {
        let reply = self.reply(&mut request);
        log::info!("{} {} {}", request.method(), request.url(), reply.status);
        let response = Response::from_data(reply.body)
            .with_status_code(reply.status)
            .with_header(header("Content-Type", reply.content_type))
            .with_header(header("Cache-Control", "no-store"))
            .with_header(header("X-Content-Type-Options", "nosniff"))
            .with_header(header("Referrer-Policy", "no-referrer"));
        if let Err(error) = request.respond(response) {
            log::warn!("cannot send the reply: {error}");
        }
    }

    fn reply(&self, request: &mut Request) -> Reply {
        if !self.is_allowed_origin(request) {
            return text(403, "this server accepts requests only from its own page");
        }
        let method = request.method().clone();
        // The path without a query.
        let path = request
            .url()
            .split('?')
            .next()
            .unwrap_or_default()
            .to_string();
        match (method, path.as_str()) {
            (Method::Get, "/") => Reply {
                status: 200,
                content_type: "text/html; charset=utf-8",
                body: PAGE.as_bytes().to_vec(),
            },
            (Method::Get, "/api/state") => json(200, &self.session.state()),
            (Method::Post, "/api/move") => {
                self.post(request, |body: MoveRequest| self.session.make_move(body))
            }
            (Method::Post, "/api/undo") => {
                self.post(request, |body: UndoRequest| self.session.undo(body))
            }
            (Method::Post, "/api/new") => {
                self.post(request, |body: NewGameRequest| self.session.new_game(body))
            }
            // The body is not used, but the JSON check blocks cross-site forms.
            (Method::Post, "/api/stop") => {
                self.post(request, |_: IgnoredAny| Ok(self.session.stop()))
            }
            (_, "/" | "/api/state" | "/api/move" | "/api/undo" | "/api/new" | "/api/stop") => {
                text(405, "method not allowed")
            }
            _ => text(404, "not found"),
        }
    }

    /// Reads a JSON body, runs `action`, and makes the reply.
    fn post<T: DeserializeOwned>(
        &self,
        request: &mut Request,
        action: impl FnOnce(T) -> Result<GameState, ApiError>,
    ) -> Reply {
        if !has_header(request, "Content-Type", |value| {
            value.split(';').next().unwrap_or_default().trim() == "application/json"
        }) {
            return text(415, "the content type must be application/json");
        }
        let mut body = Vec::new();
        if let Err(error) = request
            .as_reader()
            .take(MAX_BODY_BYTES + 1)
            .read_to_end(&mut body)
        {
            return text(400, &format!("cannot read the body: {error}"));
        }
        if body.len() as u64 > MAX_BODY_BYTES {
            return text(413, "the body is too large");
        }
        let parsed = match serde_json::from_slice::<T>(&body) {
            Ok(parsed) => parsed,
            Err(error) => return self.error(400, format!("bad JSON: {error}")),
        };
        match action(parsed) {
            Ok(state) => json(200, &state),
            Err(ApiError::BadRequest(message)) => self.error(400, message),
            Err(ApiError::Conflict(message)) => self.error(409, message),
            Err(ApiError::Unavailable) => self.error(503, "the engine stopped".to_string()),
        }
    }

    /// An error reply with the current state.
    fn error(&self, status: u16, message: String) -> Reply {
        json(
            status,
            &ErrorReply {
                error: message,
                state: Some(self.session.state()),
            },
        )
    }

    /// True if the `Host` header names this server, and the `Origin` header, if any, names it too.
    /// A server that listens on all addresses accepts any host, because other computers use
    /// names that the server cannot know.
    fn is_allowed_origin(&self, request: &Request) -> bool {
        if self.address.ip().is_unspecified() {
            return true;
        }
        let allowed = self.allowed_hosts();
        let host_ok = has_header(request, "Host", |value| {
            allowed.iter().any(|host| host == value)
        });
        let origin_ok = !request
            .headers()
            .iter()
            .any(|header| header.field.equiv("Origin"))
            || has_header(request, "Origin", |value| {
                allowed.iter().any(|host| value == format!("http://{host}"))
            });
        host_ok && origin_ok
    }

    /// The `host:port` names of this server.
    fn allowed_hosts(&self) -> Vec<String> {
        let port = self.address.port();
        let mut hosts = vec![
            format!("localhost:{port}"),
            format!("127.0.0.1:{port}"),
            format!("[::1]:{port}"),
        ];
        let own = match self.address.ip() {
            IpAddr::V6(ip) => format!("[{ip}]:{port}"),
            IpAddr::V4(ip) => format!("{ip}:{port}"),
        };
        if !hosts.contains(&own) {
            hosts.push(own);
        }
        hosts
    }
}

/// True if the request has the header `name` and `accept` accepts its value.
fn has_header(request: &Request, name: &'static str, accept: impl Fn(&str) -> bool) -> bool {
    request
        .headers()
        .iter()
        .any(|header| header.field.equiv(name) && accept(header.value.as_str()))
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("the header should be ASCII")
}

fn json(status: u16, value: &impl Serialize) -> Reply {
    Reply {
        status,
        content_type: "application/json",
        body: serde_json::to_vec(value).expect("the protocol types should serialize"),
    }
}

fn text(status: u16, message: &str) -> Reply {
    Reply {
        status,
        content_type: "text/plain; charset=utf-8",
        body: message.as_bytes().to_vec(),
    }
}
