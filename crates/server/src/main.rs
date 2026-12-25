//! A galaxy server: one running instance is one galaxy.
//!
//! It accepts players over WebSocket (one JSON message per text frame; the native game and the
//! browser speak it alike), tells each who else is aboard and where they walk, and remembers, in `data/<galaxy id>.json`, where each one stands aboard
//! Everlasting Encounter and which quests they have done.
//!
//!     mmo-server [--host 0.0.0.0] [--port 7777] [--galaxy-id milky-0] [--seed 1234] [--data data]
//!                [--bots 72]
//!
//! It runs its own bots (72 by default, `--bots 0` for none): players that play by themselves,
//! connecting to it over its WebSocket like anyone else and held to the same rules (`mmo-bots`).
//!
//! Deployed, it listens on the loopback only (`--host 127.0.0.1`), behind Apache, which carries
//! `wss://<host>/mmo/play/ws` to it (docs/deploy.md).

mod galaxy;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use futures_util::{SinkExt, StreamExt};
use mmo_protocol::{
    ClientMessage, DEFAULT_PORT, PROTOCOL_VERSION, ServerMessage, Welcome, decode, encode,
    is_valid_name,
};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Mutex, broadcast};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use galaxy::{Galaxy, ShipEdit};

/// News from no connection: told to everyone, whoever caused it (presences start at 1).
const EVERYONE: u64 = 0;

struct Options {
    host: String,
    port: u16,
    galaxy_id: String,
    seed: u64,
    data: PathBuf,
    bots: usize,
}

fn options() -> Result<Options> {
    let mut options = Options {
        host: "0.0.0.0".into(),
        port: DEFAULT_PORT,
        galaxy_id: "galaxy-0".into(),
        seed: 0x5EED_0001,
        data: PathBuf::from("data"),
        bots: 72,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().with_context(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--host" => options.host = value()?,
            "--port" => options.port = value()?.parse()?,
            "--galaxy-id" => options.galaxy_id = value()?,
            "--seed" => options.seed = value()?.parse()?,
            "--data" => options.data = value()?.into(),
            "--bots" => options.bots = value()?.parse()?,
            other => anyhow::bail!("unknown option {other}"),
        }
    }
    Ok(options)
}

#[tokio::main]
async fn main() -> Result<()> {
    let options = options()?;
    let galaxy = Galaxy::load_or_create(&options.data, &options.galaxy_id, options.seed)?;
    println!(
        "galaxy {} ({}), {} player(s) known",
        galaxy.info.name,
        galaxy.info.id,
        galaxy.player_count()
    );
    let galaxy = Arc::new(Mutex::new(galaxy));
    // What is passed on to everyone connected (changes to the station, who comes, moves and
    // goes): from which connection, and the message.
    let (news, _) = broadcast::channel::<News>(4096);

    // Saved every few seconds when something changed, and once more on Ctrl+C.
    let saver = galaxy.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(5));
        loop {
            tick.tick().await;
            if let Err(error) = saver.lock().await.save_if_dirty() {
                eprintln!("saving the galaxy failed: {error:#}");
            }
        }
    });

    // The logic of every grid, ten ticks a second.
    let ticker = (galaxy.clone(), news.clone());
    tokio::spawn(async move {
        let (galaxy, news) = ticker;
        let mut tick =
            tokio::time::interval(Duration::from_secs_f64(1.0 / mmo_protocol::logic::RATE));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            let mut galaxy = galaxy.lock().await;
            galaxy.tick_senses();
            for told in galaxy.tick_logic() {
                news.send((EVERYONE, told)).ok();
            }
            for told in galaxy.tick_moves() {
                news.send((EVERYONE, told)).ok();
            }
        }
    });

    let listener = TcpListener::bind((options.host.as_str(), options.port))
        .await
        .with_context(|| format!("listening on {}:{}", options.host, options.port))?;
    println!("listening on {}:{} (WebSocket)", options.host, options.port);
    if options.bots > 0 {
        println!("{} bot(s) coming aboard", options.bots);
        let url = format!("ws://127.0.0.1:{}/ws", options.port);
        tokio::spawn(mmo_bots::fleet(url, options.bots));
    }

    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let (stream, address) = accepted?;
                spawn_connection(stream, address, galaxy.clone(), news.clone());
            }
            _ = tokio::signal::ctrl_c() => {
                galaxy.lock().await.save()?;
                println!("saved, stopping");
                return Ok(());
            }
        }
    }
}

fn spawn_connection(
    stream: TcpStream,
    address: SocketAddr,
    galaxy: Arc<Mutex<Galaxy>>,
    news: broadcast::Sender<News>,
) {
    tokio::spawn(async move {
        if let Err(error) = serve(stream, address, galaxy, news).await {
            println!("{address}: {error:#}");
        }
    });
}

/// A message for everyone connected but the one it comes from (by its presence number).
type News = (u64, ServerMessage);

/// One player's connection: a WebSocket, whatever path it was asked on (Apache forwards `/ws`).
async fn serve(
    stream: TcpStream,
    address: SocketAddr,
    galaxy: Arc<Mutex<Galaxy>>,
    news: broadcast::Sender<News>,
) -> Result<()> {
    stream.set_nodelay(true)?;
    let socket = tokio::time::timeout(
        Duration::from_secs(10),
        // (Its buffer is cleared at each read: the library's 128 KB took a fifth of the server.)
        tokio_tungstenite::accept_async_with_config(
            stream,
            Some(WebSocketConfig::default().read_buffer_size(4096)),
        ),
    )
    .await
    .context("no WebSocket handshake in time")?
    .context("not a WebSocket")?;
    let (mut write, mut read) = socket.split();

    // The first text frame says who is there.
    let hello = loop {
        let frame = tokio::time::timeout(Duration::from_secs(10), read.next())
            .await
            .context("no hello in time")?
            .context("closed before hello")??;
        if let Message::Text(text) = frame {
            break text;
        }
    };
    let (name, bot) = match decode::<ClientMessage>(&hello)? {
        ClientMessage::Hello {
            protocol,
            name,
            bot,
        } => {
            let refusal = if protocol != PROTOCOL_VERSION {
                Some(format!(
                    "this galaxy speaks protocol {PROTOCOL_VERSION}, the game speaks {protocol}: update the game"
                ))
            } else if !is_valid_name(&name) {
                Some("names are 3 to 24 letters, digits, - or _".to_string())
            } else if galaxy.lock().await.name_taken(&name, bot) {
                Some(format!("{name} is someone else's name here: pick another"))
            } else {
                None
            };
            if let Some(reason) = refusal {
                write
                    .send(Message::text(encode(&ServerMessage::Rejected { reason })))
                    .await?;
                return Ok(());
            }
            (name, bot)
        }
        other => anyhow::bail!("expected hello, got {other:?}"),
    };

    // Coming aboard, under the galaxy's lock: what is heard from now on is what happens after
    // the welcome and the list of who is there, so nothing is missed or told twice.
    let (mut heard, presence, welcome, others) = {
        let mut galaxy = galaxy.lock().await;
        let heard = news.subscribe();
        let (welcome, out, told) = galaxy.arrive(&name, bot);
        let (presence, others) = galaxy.come_aboard(&name, bot);
        news.send((
            presence,
            ServerMessage::Joined {
                presence,
                name: name.clone(),
                place: welcome.place,
                bot,
            },
        ))
        .ok();
        // Their ship out, for the others (it is in their own welcome).
        if let Some(ship) = out {
            let ship = Box::new(ship);
            news.send((presence, ServerMessage::ShipAdded { ship }))
                .ok();
        }
        for message in told {
            news.send((presence, message)).ok();
        }
        // Back at the controls they held.
        for ship in welcome
            .ships
            .iter()
            .filter(|s| s.pilot.as_deref() == Some(name.as_str()))
        {
            println!(
                "{address}: {name}: back at the controls of ship {}",
                ship.id
            );
            let (ship, pilot) = (ship.id, ship.pilot.clone());
            news.send((presence, ServerMessage::Piloted { ship, pilot }))
                .ok();
        }
        (heard, presence, welcome, others)
    };
    println!(
        "{address}: {name} comes aboard {}{}",
        mmo_protocol::sol::STATION_NAME,
        if welcome.place.is_none() {
            ", first arrival"
        } else {
            ""
        }
    );
    let result = aboard(
        &mut write, &mut read, &mut heard, welcome, others, presence, bot, &name, address, &galaxy,
        &news,
    )
    .await;
    // However the connection ended, the others see them go.
    {
        let mut galaxy = galaxy.lock().await;
        // Whatever ship they piloted, they leave, until they return.
        for (ship, pilot) in galaxy.let_go(presence, &name) {
            news.send((EVERYONE, ServerMessage::Piloted { ship, pilot }))
                .ok();
        }
        let stowed = galaxy.leave(presence);
        news.send((presence, ServerMessage::Left { presence })).ok();
        if let Some(ship) = stowed {
            news.send((EVERYONE, ServerMessage::ShipRemoved { ship }))
                .ok();
        }
    }
    println!("{address}: {name} disconnected");
    result
}

/// The connection once aboard: what the player says, and what others do, passed on.
#[allow(clippy::too_many_arguments)]
async fn aboard(
    write: &mut (impl SinkExt<Message, Error = tokio_tungstenite::tungstenite::Error> + Unpin),
    read: &mut (impl StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin),
    heard: &mut broadcast::Receiver<News>,
    welcome: Welcome,
    others: Vec<ServerMessage>,
    presence: u64,
    bot: bool,
    name: &str,
    address: SocketAddr,
    galaxy: &Mutex<Galaxy>,
    news: &broadcast::Sender<News>,
) -> Result<()> {
    write
        .send(Message::text(encode(&ServerMessage::Welcome(Box::new(
            welcome,
        )))))
        .await?;
    for message in others {
        write.send(Message::text(encode(&message))).await?;
    }

    loop {
        let frame = tokio::select! {
            frame = read.next() => frame,
            message = heard.recv() => {
                match message {
                    // The bots do not look at how others move, nor at what they lay: with many of
                    // them, that is most of what there is to say.
                    Ok((
                        _,
                        ServerMessage::Walked { .. }
                        | ServerMessage::ShipMoved { .. }
                        | ServerMessage::Edited { .. },
                    )) if bot => {}
                    Ok((from, message)) if from != presence => {
                        write.send(Message::text(encode(&message))).await?;
                    }
                    Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => break,
                }
                continue;
            }
        };
        let Some(frame) = frame else {
            break;
        };
        let text = match frame {
            Ok(Message::Text(text)) => text,
            Ok(Message::Close(_)) | Err(_) => break,
            Ok(_) => continue,
        };
        match decode::<ClientMessage>(&text) {
            Ok(ClientMessage::Moved { place }) => {
                let mut galaxy = galaxy.lock().await;
                if galaxy.moved(presence, name, place) {
                    news.send((presence, ServerMessage::Walked { presence, place }))
                        .ok();
                } else if std::env::var_os("MMO_TRACE").is_some() {
                    println!("{address}: {name}: move refused {place:?}");
                }
            }
            Ok(ClientMessage::Lift { to }) => {
                let place = galaxy.lock().await.lift(presence, name, to);
                if let Some(place) = place {
                    news.send((presence, ServerMessage::Walked { presence, place }))
                        .ok();
                    write
                        .send(Message::text(encode(&ServerMessage::Lifted { place })))
                        .await?;
                }
            }
            Ok(ClientMessage::QuestDone { quest }) => {
                println!("{address}: {name} completed quest {quest}");
                galaxy.lock().await.quest_done(name, &quest);
            }
            Ok(ClientMessage::Edit { edit }) if edit.ship.is_none() => {
                if galaxy.lock().await.edit(edit) {
                    news.send((presence, ServerMessage::Edited { edit })).ok();
                }
            }
            Ok(ClientMessage::Edit { edit }) => {
                let outcome = galaxy.lock().await.edit_ship(edit);
                match (outcome, edit.ship) {
                    (ShipEdit::Taken, _) => {
                        news.send((presence, ServerMessage::Edited { edit })).ok();
                    }
                    (ShipEdit::Removed, Some(ship)) => {
                        println!("{address}: {name} took ship {ship} apart");
                        news.send((EVERYONE, ServerMessage::ShipRemoved { ship }))
                            .ok();
                    }
                    _ => {}
                }
            }
            Ok(ClientMessage::NewShip { place, drone }) => {
                let mut galaxy = galaxy.lock().await;
                let id = if drone {
                    galaxy.new_drone(name, place)
                } else {
                    galaxy.new_ship(name, place)
                };
                if let Some(ship) = id.and_then(|id| galaxy.ship(id)) {
                    println!("{address}: {name} starts {} (ship {})", ship.name, ship.id);
                    let ship = Box::new(ship);
                    news.send((EVERYONE, ServerMessage::ShipAdded { ship }))
                        .ok();
                }
            }
            Ok(ClientMessage::Redraw { design }) => {
                let mut galaxy = galaxy.lock().await;
                let id = galaxy.redraw(presence, name, design);
                if let Some(ship) = id.and_then(|id| galaxy.ship(id)) {
                    let ship = Box::new(ship);
                    news.send((EVERYONE, ServerMessage::Redrawn { ship })).ok();
                }
            }
            Ok(ClientMessage::Rebuild { design }) => {
                let mut galaxy = galaxy.lock().await;
                let id = galaxy.rebuild(presence, name, design);
                if let Some(ship) = id.and_then(|id| galaxy.ship(id)) {
                    println!("{address}: {name} has {} made anew", ship.name);
                    let ship = Box::new(ship);
                    news.send((EVERYONE, ServerMessage::Redrawn { ship })).ok();
                }
            }
            Ok(ClientMessage::Found { frame, voxel }) => {
                let mut galaxy = galaxy.lock().await;
                let id = galaxy.found(presence, name, frame, voxel);
                if let Some(base) = id.and_then(|id| galaxy.ship(id)) {
                    println!("{address}: {name} starts {} ({:?})", base.name, frame);
                    let ship = Box::new(base);
                    news.send((EVERYONE, ServerMessage::ShipAdded { ship }))
                        .ok();
                }
            }
            Ok(ClientMessage::Pilot { ship: None })
                if !galaxy.lock().await.may_leave_controls(name) => {}
            Ok(ClientMessage::Pilot { ship }) => {
                for (ship, pilot) in galaxy.lock().await.pilot(presence, name, ship) {
                    news.send((EVERYONE, ServerMessage::Piloted { ship, pilot }))
                        .ok();
                }
            }
            Ok(ClientMessage::ShipMoved { ship, place }) => {
                if galaxy.lock().await.ship_moved(name, ship, place) {
                    news.send((presence, ServerMessage::ShipMoved { ship, place }))
                        .ok();
                } else if std::env::var_os("MMO_TRACE").is_some() {
                    println!("{address}: {name}: ship move refused {place:?}");
                }
            }
            Ok(ClientMessage::Mine { ship }) => {
                let mined = galaxy.lock().await.mine(name, ship);
                if let Some((ore, mining)) = mined {
                    news.send((EVERYONE, ServerMessage::Hold { ship, ore, mining }))
                        .ok();
                }
            }
            Ok(ClientMessage::Unload { ship }) => {
                let account = galaxy.lock().await.unload(name, ship);
                if let Some(ore) = account {
                    news.send((
                        EVERYONE,
                        ServerMessage::Hold {
                            ship,
                            ore: 0,
                            mining: false,
                        },
                    ))
                    .ok();
                    write
                        .send(Message::text(encode(&ServerMessage::Account { ore })))
                        .await?;
                }
            }
            Ok(ClientMessage::Warp { ship, to }) => {
                let warp = galaxy.lock().await.warp(name, ship, to);
                match warp {
                    Some(warp) => {
                        println!(
                            "{address}: {name}: ship {ship} warps to beacon {to} ({:.0} s)",
                            warp.duration
                        );
                        news.send((EVERYONE, ServerMessage::ShipWarped { ship, warp }))
                            .ok();
                    }
                    None if std::env::var_os("MMO_TRACE").is_some() => {
                        println!("{address}: {name}: warp to {to} refused");
                    }
                    None => {}
                }
            }
            Ok(ClientMessage::Stop { ship }) => {
                let left = galaxy.lock().await.stop(name, ship);
                if let Some(place) = left {
                    println!("{address}: {name}: ship {ship} stops on the way");
                    news.send((EVERYONE, ServerMessage::ShipPlaced { ship, place }))
                        .ok();
                }
            }
            Ok(ClientMessage::Jump { ship }) => {
                let out = galaxy.lock().await.jump(name, ship);
                if let Some(place) = out {
                    println!("{address}: {name}: ship {ship} through the portal");
                    news.send((EVERYONE, ServerMessage::ShipPlaced { ship, place }))
                        .ok();
                }
            }
            Ok(ClientMessage::Leap { ship, to }) => {
                let out = galaxy.lock().await.leap(name, ship, to);
                if let Some(place) = out {
                    println!("{address}: {name}: ship {ship} leaps to beacon {to}");
                    news.send((EVERYONE, ServerMessage::ShipPlaced { ship, place }))
                        .ok();
                }
            }
            Ok(ClientMessage::Land {
                ship,
                body,
                base,
                spot,
            }) => {
                if let Some(warp) = galaxy.lock().await.land(name, ship, body, base, spot) {
                    println!("{address}: {name}: ship {ship} lands at beacon {body}");
                    news.send((EVERYONE, ServerMessage::ShipWarped { ship, warp }))
                        .ok();
                }
            }
            Ok(ClientMessage::Climb { ship }) => {
                if let Some(warp) = galaxy.lock().await.climb(name, ship) {
                    println!("{address}: {name}: ship {ship} climbs back to space");
                    news.send((EVERYONE, ServerMessage::ShipWarped { ship, warp }))
                        .ok();
                }
            }
            Ok(ClientMessage::Bookmark { beacon, kept }) => {
                galaxy.lock().await.bookmark(name, beacon, kept);
            }
            Ok(ClientMessage::Link { ship, from, to }) => {
                let made = galaxy.lock().await.link(presence, ship, from, to);
                if let Some(made) = made {
                    let told = ServerMessage::Linked {
                        ship,
                        from,
                        to,
                        made,
                    };
                    news.send((EVERYONE, told)).ok();
                }
            }
            Ok(ClientMessage::Press { ship, at }) => {
                galaxy.lock().await.press(presence, ship, at);
            }
            Ok(ClientMessage::Gather { cave, at }) => {
                let gathered = galaxy.lock().await.gather(presence, cave, at);
                if let Some((ore, account, by)) = gathered {
                    news.send((EVERYONE, ServerMessage::Gathered { cave, at, by, ore }))
                        .ok();
                    write
                        .send(Message::text(encode(&ServerMessage::Account {
                            ore: account,
                        })))
                        .await?;
                }
            }
            Ok(ClientMessage::Hello { .. }) => {}
            Err(error) => println!("{address}: unreadable message: {error}"),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmo_protocol::Place;

    type Client = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<TcpStream>>;

    async fn connect(port: u16, name: &str) -> Client {
        let (mut socket, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}/ws"))
            .await
            .unwrap();
        let hello = ClientMessage::Hello {
            protocol: PROTOCOL_VERSION,
            name: name.into(),
            bot: false,
        };
        socket.send(Message::text(encode(&hello))).await.unwrap();
        socket
    }

    async fn next(socket: &mut Client) -> ServerMessage {
        loop {
            let frame = tokio::time::timeout(Duration::from_secs(5), socket.next())
                .await
                .expect("a message in time")
                .unwrap()
                .unwrap();
            if let Message::Text(text) = frame {
                return decode(&text).unwrap();
            }
        }
    }

    #[tokio::test]
    async fn players_see_each_other_come_walk_and_go() {
        let dir = std::env::temp_dir().join(format!("mmo-presence-{}", std::process::id()));
        let galaxy = Arc::new(Mutex::new(Galaxy::load_or_create(&dir, "test", 1).unwrap()));
        let (news, _) = broadcast::channel::<News>(64);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (g, n) = (galaxy.clone(), news.clone());
        tokio::spawn(async move {
            loop {
                let (stream, address) = listener.accept().await.unwrap();
                spawn_connection(stream, address, g.clone(), n.clone());
            }
        });

        let mut alpha = connect(port, "Alpha").await;
        assert!(matches!(next(&mut alpha).await, ServerMessage::Welcome(_)));
        let place = Place {
            position: [5.0, 0.0, -78.0],
            heading: 1.0,
            frame: mmo_protocol::nav::Frame::Station,
        };
        alpha
            .send(Message::text(encode(&ClientMessage::Moved { place })))
            .await
            .unwrap();
        // Alpha's move is taken before Beta comes (the server reads in order; give it a moment).
        tokio::time::sleep(Duration::from_millis(100)).await;

        let mut beta = connect(port, "Beta").await;
        assert!(matches!(next(&mut beta).await, ServerMessage::Welcome(_)));
        let alpha_presence = match next(&mut beta).await {
            ServerMessage::Joined {
                presence,
                name,
                place: Some(p),
                ..
            } if name == "Alpha" && p == place => presence,
            other => panic!("expected Alpha where they stood, got {other:?}"),
        };
        let beta_presence = match next(&mut alpha).await {
            ServerMessage::Joined {
                presence,
                name,
                place: None,
                ..
            } if name == "Beta" => presence,
            other => panic!("expected Beta arriving, got {other:?}"),
        };
        // Then Beta's ship, out on its pad.
        assert!(
            matches!(next(&mut alpha).await, ServerMessage::ShipAdded { ship } if ship.owner == "Beta")
        );

        let moved = Place {
            position: [6.0, 0.0, -79.0],
            heading: 2.0,
            frame: mmo_protocol::nav::Frame::Station,
        };
        beta.send(Message::text(encode(&ClientMessage::Moved {
            place: moved,
        })))
        .await
        .unwrap();
        assert_eq!(
            next(&mut alpha).await,
            ServerMessage::Walked {
                presence: beta_presence,
                place: moved
            }
        );

        alpha.close(None).await.unwrap();
        assert_eq!(
            next(&mut beta).await,
            ServerMessage::Left {
                presence: alpha_presence
            }
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn a_ship_is_seen_flown_by_one_and_left_on_going() {
        let dir = std::env::temp_dir().join(format!("mmo-ships-{}", std::process::id()));
        let galaxy = Arc::new(Mutex::new(Galaxy::load_or_create(&dir, "test", 1).unwrap()));
        let (news, _) = broadcast::channel::<News>(64);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (g, n) = (galaxy.clone(), news.clone());
        tokio::spawn(async move {
            loop {
                let (stream, address) = listener.accept().await.unwrap();
                spawn_connection(stream, address, g.clone(), n.clone());
            }
        });
        let send = |message: ClientMessage| Message::text(encode(&message));

        let mut alpha = connect(port, "Alpha").await;
        assert!(matches!(next(&mut alpha).await, ServerMessage::Welcome(_)));
        let mut beta = connect(port, "Beta").await;
        assert!(matches!(next(&mut beta).await, ServerMessage::Welcome(_)));
        assert!(matches!(
            next(&mut beta).await,
            ServerMessage::Joined { .. }
        ));
        assert!(matches!(
            next(&mut alpha).await,
            ServerMessage::Joined { .. }
        ));
        assert!(matches!(
            next(&mut alpha).await,
            ServerMessage::ShipAdded { .. }
        ));

        // Started by where one arrives, within Alpha's reach.
        let place = mmo_protocol::ShipPlace {
            position: [6.125, 0.875, -80.125],
            rotation: [0.0, 0.0, 0.0, 1.0],
            frame: mmo_protocol::nav::Frame::Station,
        };
        alpha
            .send(send(ClientMessage::NewShip {
                place,
                drone: false,
            }))
            .await
            .unwrap();
        // Told to both, the builder too.
        let id = match next(&mut alpha).await {
            ServerMessage::ShipAdded { ship } if ship.owner == "Alpha" => ship.id,
            other => panic!("expected the new ship, got {other:?}"),
        };
        assert!(
            matches!(next(&mut beta).await, ServerMessage::ShipAdded { ship } if ship.id == id)
        );

        alpha
            .send(send(ClientMessage::Pilot { ship: Some(id) }))
            .await
            .unwrap();
        let piloted = ServerMessage::Piloted {
            ship: id,
            pilot: Some("Alpha".into()),
        };
        assert_eq!(next(&mut alpha).await, piloted);
        assert_eq!(next(&mut beta).await, piloted);
        // Beta asks too: told it is Alpha's, by itself and to Alpha alike.
        beta.send(send(ClientMessage::Pilot { ship: Some(id) }))
            .await
            .unwrap();
        assert_eq!(next(&mut beta).await, piloted);
        assert_eq!(next(&mut alpha).await, piloted);

        let moved = mmo_protocol::ShipPlace {
            position: [6.0, 12.0, -84.0],
            ..place
        };
        alpha
            .send(send(ClientMessage::ShipMoved {
                ship: id,
                place: moved,
            }))
            .await
            .unwrap();
        assert_eq!(
            next(&mut beta).await,
            ServerMessage::ShipMoved {
                ship: id,
                place: moved
            }
        );

        // Gone, Alpha leaves the controls, and their starter is stowed.
        alpha.close(None).await.unwrap();
        assert_eq!(
            next(&mut beta).await,
            ServerMessage::Piloted {
                ship: id,
                pilot: None
            }
        );
        assert!(matches!(next(&mut beta).await, ServerMessage::Left { .. }));
        assert!(matches!(next(&mut beta).await, ServerMessage::ShipRemoved { ship } if ship != id));
        std::fs::remove_dir_all(&dir).ok();
    }
}
