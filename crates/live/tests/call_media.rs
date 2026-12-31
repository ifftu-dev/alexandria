// Copyright 2026 Pratyush Pundir <pratyush@alexandria.ifftu.dev>
// Licensed under the Apache License, Version 2.0 — see LICENSE-APACHE.
//
// Original Alexandria work, not derived from n0-computer/iroh-live.
// See crates/VENDORING.md.

//! Who receives a call's media. Every node is bound to loopback and every
//! frame is synthetic bytes; no device or outside network is used.

use std::time::Duration;

use bytes::Bytes;
use iroh::address_lookup::MemoryLookup;
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr, RelayMode, TransportAddr};
use iroh_gossip::Gossip;
use live::Live;
use live::media::publish::PublishBroadcast;
use live::moq::{CallSecret, MoqSession};
use live::rooms::{Room, RoomEvent, RoomTicket};
use moq_lite::{Broadcast, BroadcastProducer, Client, Origin, Track};

const NAME: &str = "cam";
const TRACK: &str = "synthetic";
const FRAME: &[u8] = b"synthetic frame";

struct Node {
    endpoint: Endpoint,
    gossip: Gossip,
    live: Live,
    _router: Router,
}

impl Node {
    async fn bind(book: &MemoryLookup) -> Self {
        let endpoint = Endpoint::builder(iroh::endpoint::presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .address_lookup(book.clone())
            .bind_addr("127.0.0.1:0")
            .unwrap()
            .bind()
            .await
            .unwrap();
        let socket = endpoint
            .bound_sockets()
            .into_iter()
            .find(|s| s.is_ipv4())
            .unwrap();
        book.add_endpoint_info(EndpointAddr::from_parts(
            endpoint.id(),
            [TransportAddr::Ip(socket)],
        ));
        let gossip = Gossip::builder().spawn(endpoint.clone());
        let live = Live::new(endpoint.clone());
        let router = Router::builder(endpoint.clone())
            .accept(iroh_gossip::ALPN, gossip.clone())
            .accept(live::ALPN, live.protocol_handler())
            .spawn();
        Self {
            endpoint,
            gossip,
            live,
            _router: router,
        }
    }

    async fn open(&self, ticket: RoomTicket) -> Room {
        Room::new(
            &self.endpoint,
            self.gossip.clone(),
            self.live.clone(),
            ticket,
        )
        .await
        .unwrap()
    }
}

/// A broadcast that writes `frame` every 20 ms while its producer lives.
fn synthetic(frame: &'static [u8]) -> BroadcastProducer {
    let mut producer = BroadcastProducer::new(Broadcast::new());
    let mut track = producer.create_track(Track::new(TRACK)).unwrap();
    tokio::spawn(async move {
        while track.write_frame(frame).is_ok() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });
    producer
}

/// The first frame of `session`'s camera broadcast, or `None` if it is not
/// offered one. Borrows the session: dropping any clone of one closes it.
async fn read(session: &mut MoqSession) -> Option<Bytes> {
    let read = async {
        let broadcast = session.subscribe(NAME).await.ok()?;
        let mut track = broadcast.subscribe_track(&Track::new(TRACK)).ok()?;
        track.read_frame().await.ok()?
    };
    tokio::time::timeout(Duration::from_secs(4), read)
        .await
        .unwrap_or(None)
}

async fn within<T>(what: &str, wait: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(40), wait)
        .await
        .unwrap_or_else(|_| panic!("timed out: {what}"))
}

/// Speak plain MoQ to `host`, as a peer holding only its endpoint id, and
/// return the first frame of its camera broadcast if one arrives.
async fn read_uninvited(guest: &Endpoint, host: iroh::EndpointId) -> Option<Bytes> {
    let read = async {
        let connection = guest.connect(host, live::ALPN).await.ok()?;
        let origin = Origin::random().produce();
        let announced = origin.consume();
        let _session = Client::new()
            .with_consume(origin)
            .connect(web_transport_iroh::Session::raw(connection))
            .await
            .ok()?;
        let broadcast = announced.announced_broadcast(NAME).await?;
        let mut track = broadcast.subscribe_track(&Track::new(TRACK)).ok()?;
        track.read_frame().await.ok()?
    };
    tokio::time::timeout(Duration::from_secs(4), read)
        .await
        .unwrap_or(None)
}

#[tokio::test(flavor = "multi_thread")]
async fn an_uninvited_peer_connecting_after_publishing_receives_nothing() {
    let book = MemoryLookup::new();
    let (host, guest) = (Node::bind(&book).await, Node::bind(&book).await);
    let room = host.open(RoomTicket::generate()).await;
    let producer = synthetic(FRAME);
    room.publish(NAME, producer.clone()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;

    assert_eq!(
        read_uninvited(&guest.endpoint, host.endpoint.id()).await,
        None
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_uninvited_peer_connecting_before_publishing_receives_nothing() {
    let book = MemoryLookup::new();
    let (host, guest) = (Node::bind(&book).await, Node::bind(&book).await);
    let (endpoint, id) = (guest.endpoint.clone(), host.endpoint.id());
    let waiting = tokio::spawn(async move { read_uninvited(&endpoint, id).await });
    tokio::time::sleep(Duration::from_millis(500)).await;

    let room = host.open(RoomTicket::generate()).await;
    let producer = synthetic(FRAME);
    room.publish(NAME, producer.clone()).await.unwrap();

    assert_eq!(waiting.await.unwrap(), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn members_receive_frames_whichever_side_dialed() {
    let book = MemoryLookup::new();
    let (host, guest) = (Node::bind(&book).await, Node::bind(&book).await);
    let secret = CallSecret::generate();
    let host_call = host.live.moq.join(secret.clone());
    let guest_call = guest.live.moq.join(secret);
    let (from_host, from_guest) = (synthetic(b"from host"), synthetic(b"from guest"));
    host_call.publish(NAME, from_host.clone()).await.unwrap();

    // One session carries both directions, and a broadcast published after it
    // opened still arrives.
    let mut dialed = guest_call.connect(host.endpoint.id()).await.unwrap();
    let mut accepted = host_call.connect(guest.endpoint.id()).await.unwrap();
    guest_call.publish(NAME, from_guest.clone()).await.unwrap();
    assert_eq!(read(&mut dialed).await.as_deref(), Some(&b"from host"[..]));
    assert_eq!(
        read(&mut accepted).await.as_deref(),
        Some(&b"from guest"[..])
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn each_call_offers_its_broadcasts_only_to_its_own_members() {
    let book = MemoryLookup::new();
    let (host, guest) = (Node::bind(&book).await, Node::bind(&book).await);
    let (first, second) = (CallSecret::generate(), CallSecret::generate());
    let first_call = host.live.moq.join(first.clone());
    let second_call = host.live.moq.join(second.clone());
    let producer = synthetic(b"second call");
    second_call.publish(NAME, producer.clone()).await.unwrap();

    let guest_first = guest.live.moq.join(first);
    let mut session = guest_first.connect(host.endpoint.id()).await.unwrap();
    assert_eq!(read(&mut session).await, None);

    // The same name in the first call is a different broadcast.
    let producer = synthetic(b"first call");
    first_call.publish(NAME, producer.clone()).await.unwrap();
    assert_eq!(
        read(&mut session).await.as_deref(),
        Some(&b"first call"[..])
    );

    let guest_second = guest.live.moq.join(second);
    let mut session = guest_second.connect(host.endpoint.id()).await.unwrap();
    assert_eq!(
        read(&mut session).await.as_deref(),
        Some(&b"second call"[..])
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_member_of_another_call_gets_no_session() {
    let book = MemoryLookup::new();
    let (host, guest) = (Node::bind(&book).await, Node::bind(&book).await);
    let host_call = host.live.moq.join(CallSecret::generate());
    let guest_call = guest.live.moq.join(CallSecret::generate());
    assert!(guest_call.connect(host.endpoint.id()).await.is_err());
    assert!(host_call.connect(guest.endpoint.id()).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn leaving_a_room_closes_its_sessions_and_admits_nobody() {
    let book = MemoryLookup::new();
    let (host, guest) = (Node::bind(&book).await, Node::bind(&book).await);
    let room = host.open(RoomTicket::generate()).await;
    let ticket = room.ticket();
    let producer = synthetic(FRAME);
    room.publish(NAME, producer.clone()).await.unwrap();
    let guest_call = guest.live.moq.join(ticket.secret.clone());
    let mut session = guest_call.connect(host.endpoint.id()).await.unwrap();
    assert_eq!(read(&mut session).await.as_deref(), Some(FRAME));

    // The events and another handle outlive leaving, as they may in the app.
    let (_events, handle) = room.split();
    let _other = handle.clone();
    handle.leave();
    within("the member's session closes", session.closed()).await;
    within("the room stops", handle.closed()).await;
    assert!(guest_call.connect(host.endpoint.id()).await.is_err());

    // Opening the room again admits its members again.
    let room = host.open(ticket).await;
    room.publish(NAME, producer.clone()).await.unwrap();
    let mut session = guest_call.connect(host.endpoint.id()).await.unwrap();
    assert_eq!(read(&mut session).await.as_deref(), Some(FRAME));
}

/// Wait until `room` subscribes to a broadcast of `to`. The event keeps the
/// subscription alive.
async fn subscribed(room: &mut Room, to: &Node) -> RoomEvent {
    let wait = async {
        loop {
            let event = room.recv().await.unwrap();
            if let RoomEvent::BroadcastSubscribed { session, .. } = &event
                && session.remote_id() == to.endpoint.id()
            {
                return event;
            }
        }
    };
    within("a subscription", wait).await
}

/// Open the room `ticket` names on `node`, offering a camera broadcast.
async fn open_with_camera(node: &Node, ticket: RoomTicket) -> (Room, PublishBroadcast) {
    let mut camera = PublishBroadcast::new();
    // Writes the catalog a subscriber waits for.
    camera.set_audio(None).unwrap();
    let room = node.open(ticket).await;
    room.publish(NAME, camera.producer()).await.unwrap();
    (room, camera)
}

#[tokio::test(flavor = "multi_thread")]
async fn members_subscribe_to_each_other_when_joining_late_or_again() {
    let book = MemoryLookup::new();
    let (host, guest) = (Node::bind(&book).await, Node::bind(&book).await);
    let (mut host_room, _camera) = open_with_camera(&host, RoomTicket::generate()).await;

    let (mut guest_room, camera) = open_with_camera(&guest, host_room.ticket()).await;
    let _first = tokio::join!(
        subscribed(&mut host_room, &guest),
        subscribed(&mut guest_room, &host)
    );

    drop((guest_room, camera));
    // Gossip needs a moment to notice that the guest left the topic.
    tokio::time::sleep(Duration::from_secs(5)).await;
    let (mut guest_room, _camera) = open_with_camera(&guest, host_room.ticket()).await;
    let _again = tokio::join!(
        subscribed(&mut host_room, &guest),
        subscribed(&mut guest_room, &host)
    );

    let late = Node::bind(&book).await;
    let (mut late_room, _camera) = open_with_camera(&late, host_room.ticket()).await;
    let _late = tokio::join!(
        subscribed(&mut host_room, &late),
        subscribed(&mut late_room, &host)
    );
}
