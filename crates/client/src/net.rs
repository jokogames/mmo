//! The connection to the galaxy server: a WebSocket, one JSON message per text frame. Natively a
//! thread holds the socket and exchanges messages with the game through channels; in the browser
//! the page's own `WebSocket` calls back into a queue. Either way no frame ever waits on the
//! network.
//!
//! The address is a `ws://` or `wss://` URL, or `host:port` (taken as `ws://host:port/ws`).

use bevy::prelude::*;
use mmo_protocol::{ClientMessage, PROTOCOL_VERSION, ServerMessage};

pub enum NetEvent {
    Message(ServerMessage),
    /// Could not connect, or the connection broke: what to tell the player.
    Lost(String),
}

/// The server's WebSocket URL, from what the player or the page gave.
pub fn url_of(address: &str) -> String {
    if address.starts_with("ws://") || address.starts_with("wss://") {
        address.to_string()
    } else {
        format!("ws://{address}/ws")
    }
}

fn hello(name: &str) -> String {
    mmo_protocol::encode(&ClientMessage::Hello {
        protocol: PROTOCOL_VERSION,
        name: name.to_string(),
        bot: false,
    })
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::Connection;
#[cfg(target_arch = "wasm32")]
pub use web::Connection;

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::net::TcpStream;
    use std::sync::Mutex;
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::time::Duration;

    use bevy::prelude::*;
    use mmo_protocol::{ClientMessage, ServerMessage, decode, encode};
    use tungstenite::stream::MaybeTlsStream;
    use tungstenite::{Message, WebSocket};

    use super::{NetEvent, hello, url_of};

    /// The live connection, while there is one.
    #[derive(Resource)]
    pub struct Connection {
        outgoing: Sender<ClientMessage>,
        incoming: Mutex<Receiver<NetEvent>>,
    }

    impl Connection {
        /// Starts connecting at once; the outcome arrives as a [`NetEvent`].
        pub fn open(address: String, name: String) -> Self {
            let (outgoing, to_send) = mpsc::channel::<ClientMessage>();
            let (events, incoming) = mpsc::channel::<NetEvent>();
            std::thread::spawn(move || {
                if let Err(error) = run(&address, &name, to_send, &events) {
                    events.send(NetEvent::Lost(error)).ok();
                }
            });
            Self {
                outgoing,
                incoming: Mutex::new(incoming),
            }
        }

        pub fn send(&self, message: ClientMessage) {
            self.outgoing.send(message).ok();
        }

        /// Everything that arrived since the last call.
        pub fn drain(&self) -> Vec<NetEvent> {
            let incoming = self.incoming.lock().expect("never poisoned");
            incoming.try_iter().collect()
        }
    }

    /// One thread does both ways: it sends what is waiting, then listens a moment, again and again.
    fn run(
        address: &str,
        name: &str,
        to_send: Receiver<ClientMessage>,
        events: &Sender<NetEvent>,
    ) -> Result<(), String> {
        let url = url_of(address);
        let (mut socket, _) = tungstenite::connect(&url).map_err(|e| {
            format!(
                "{} {url} ({e}). {}",
                crate::lang::t("No galaxy answers at", "Aucune galaxie ne répond à"),
                crate::lang::t("Is the server running?", "Le serveur tourne-t-il ?")
            )
        })?;
        // wss:// (jokogames.com) goes through rustls; either way the TCP stream underneath waits
        // only a moment for each read.
        let tcp = match socket.get_ref() {
            MaybeTlsStream::Plain(stream) => Some(stream),
            MaybeTlsStream::Rustls(tls) => Some(&tls.sock),
            _ => None,
        };
        if let Some(stream) = tcp {
            stream.set_nodelay(true).ok();
            stream
                .set_read_timeout(Some(Duration::from_millis(20)))
                .ok();
        }
        send(&mut socket, hello(name))?;
        loop {
            loop {
                match to_send.try_recv() {
                    Ok(message) => send(&mut socket, encode(&message))?,
                    Err(mpsc::TryRecvError::Empty) => break,
                    // The game let go of the connection: close it.
                    Err(mpsc::TryRecvError::Disconnected) => {
                        socket.close(None).ok();
                        return Ok(());
                    }
                }
            }
            match socket.read() {
                Ok(Message::Text(text)) => match decode::<ServerMessage>(&text) {
                    Ok(message) => {
                        if events.send(NetEvent::Message(message)).is_err() {
                            return Ok(());
                        }
                    }
                    Err(error) => warn!("unreadable message from the server: {error}"),
                },
                Ok(Message::Close(_)) => {
                    return Err(crate::lang::t(
                        "The server closed the connection",
                        "Le serveur a fermé la connexion",
                    )
                    .into());
                }
                Ok(_) => {}
                Err(tungstenite::Error::Io(e))
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) => {}
                Err(e) => {
                    return Err(format!(
                        "{} {e}",
                        crate::lang::t("Connection lost:", "Connexion perdue :")
                    ));
                }
            }
        }
    }

    fn send(socket: &mut WebSocket<MaybeTlsStream<TcpStream>>, text: String) -> Result<(), String> {
        socket.send(Message::text(text)).map_err(|e| {
            format!(
                "{} {e}",
                crate::lang::t("Connection lost:", "Connexion perdue :")
            )
        })
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    use std::cell::RefCell;
    use std::collections::VecDeque;

    use bevy::prelude::*;
    use mmo_protocol::{ClientMessage, ServerMessage, decode, encode};
    use wasm_bindgen::JsCast;
    use wasm_bindgen::closure::Closure;
    use web_sys::{CloseEvent, Event, MessageEvent, WebSocket};

    use super::{NetEvent, hello, url_of};

    // A page has one thread, and the browser's socket cannot leave it: it lives here, beside the
    // queue its callbacks fill, and the resource only stands for it.
    thread_local! {
        static SOCKET: RefCell<Option<WebSocket>> = const { RefCell::new(None) };
        static INCOMING: RefCell<VecDeque<NetEvent>> = const { RefCell::new(VecDeque::new()) };
    }

    fn push(event: NetEvent) {
        INCOMING.with(|q| q.borrow_mut().push_back(event));
    }

    /// The live connection, while there is one.
    #[derive(Resource)]
    pub struct Connection;

    impl Connection {
        /// Starts connecting at once; the outcome arrives as a [`NetEvent`].
        pub fn open(address: String, name: String) -> Self {
            INCOMING.with(|q| q.borrow_mut().clear());
            let url = url_of(&address);
            let socket = match WebSocket::new(&url) {
                Ok(socket) => socket,
                Err(_) => {
                    push(NetEvent::Lost(format!(
                        "{} {url}",
                        crate::lang::t("Bad server address", "Adresse de serveur invalide")
                    )));
                    return Self;
                }
            };
            let greeting = hello(&name);
            let opened = Closure::<dyn FnMut(Event)>::new(move |_| {
                SOCKET.with(|s| {
                    if let Some(socket) = s.borrow().as_ref() {
                        socket.send_with_str(&greeting).ok();
                    }
                });
            });
            let message = Closure::<dyn FnMut(MessageEvent)>::new(|event: MessageEvent| {
                if let Some(text) = event.data().as_string() {
                    match decode::<ServerMessage>(&text) {
                        Ok(message) => push(NetEvent::Message(message)),
                        Err(error) => warn!("unreadable message from the server: {error}"),
                    }
                }
            });
            let url_for_close = url.clone();
            let closed = Closure::<dyn FnMut(CloseEvent)>::new(move |event: CloseEvent| {
                push(NetEvent::Lost(if event.was_clean() {
                    crate::lang::t(
                        "The server closed the connection",
                        "Le serveur a fermé la connexion",
                    )
                    .into()
                } else {
                    format!(
                        "{} {url_for_close}",
                        crate::lang::t("No galaxy answers at", "Aucune galaxie ne répond à")
                    )
                }));
            });
            socket.set_onopen(Some(opened.as_ref().unchecked_ref()));
            socket.set_onmessage(Some(message.as_ref().unchecked_ref()));
            socket.set_onclose(Some(closed.as_ref().unchecked_ref()));
            // The callbacks live as long as the page: a connection is opened rarely.
            opened.forget();
            message.forget();
            closed.forget();
            SOCKET.with(|s| {
                if let Some(old) = s.borrow_mut().replace(socket) {
                    old.set_onclose(None);
                    old.close().ok();
                }
            });
            Self
        }

        pub fn send(&self, message: ClientMessage) {
            SOCKET.with(|s| {
                if let Some(socket) = s.borrow().as_ref() {
                    socket.send_with_str(&encode(&message)).ok();
                }
            });
        }

        /// Everything that arrived since the last call.
        pub fn drain(&self) -> Vec<NetEvent> {
            INCOMING.with(|q| q.borrow_mut().drain(..).collect())
        }
    }
}
