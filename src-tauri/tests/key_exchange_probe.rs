//! Transport key-exchange baseline probe.
//!
//! Exercises the application's actual transport and client configurations across
//! all five network paths and records the key-exchange group negotiated on each
//! live connection:
//!
//! 1. **libp2p QUIC** — `P2pNode` dialing a local libp2p relay over QUIC.
//! 2. **libp2p TCP** — `P2pNode` dialing a local libp2p relay over TCP.
//! 3. **libp2p relay circuit** — `P2pNode` dialing a peer through a local
//!    circuit relay v2 reservation using the app's `with_relay_client` upgrade.
//! 4. **iroh** — two `ContentNode` endpoints built with the app's iroh preset.
//! 5. **HTTPS (`reqwest`)** — `reqwest::Client` built with the crate's default
//!    TLS provider connecting to a local TLS 1.3 server offering `aws_lc_rs`
//!    default groups (which prefer `X25519MLKEM768`).
//!
//! Every row is observed directly from wire handshakes (QUIC Initial decryption
//! per RFC 9001 section 5.2, multistream-select + TLS `ServerHello` parsing,
//! and the TLS server's negotiated group) rather than derived from config.
//! Each row is asserted against the recorded baseline below so any change to a
//! transport's negotiated key exchange is caught immediately.

use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use app_lib::content_store::node::ContentNode;
use app_lib::p2p::network::start_loopback_node_with_db;
use app_lib::p2p::types::P2pEvent;
use futures::{AsyncRead, AsyncWrite, StreamExt};
use iroh::EndpointAddr;
use libp2p::core::muxing::StreamMuxerBox;
use libp2p::core::upgrade;
use libp2p::identity::Keypair;
use libp2p::multiaddr::Protocol;
use libp2p::swarm::{NetworkBehaviour, SwarmEvent};
use libp2p::{identify, relay, tcp, tls, yamux, Multiaddr, PeerId, SwarmBuilder, Transport};
use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair};
use rustls::pki_types::PrivateKeyDer;
use rustls::quic::{DirectionalKeys, Keys, Version};
use rustls::{NamedGroup, Side};
use tempfile::TempDir;
use tokio::io::{
    AsyncRead as TokioAsyncRead, AsyncReadExt, AsyncWrite as TokioAsyncWrite, AsyncWriteExt,
};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio_rustls::TlsAcceptor;

/// Per-step timeout for loopback handshakes and connections.
const STEP_TIMEOUT: Duration = Duration::from_secs(15);

// ── Recorded baseline expectations ───────────────────────────────────

const EXPECTED_LIBP2P_QUIC: KeyExchange = KeyExchange::Group(NamedGroup::X25519MLKEM768);
const EXPECTED_LIBP2P_TCP: KeyExchange = KeyExchange::Group(NamedGroup::X25519MLKEM768);
const EXPECTED_LIBP2P_RELAY_CIRCUIT: KeyExchange = KeyExchange::Group(NamedGroup::X25519MLKEM768);
const EXPECTED_IROH: KeyExchange = KeyExchange::Group(NamedGroup::X25519MLKEM768);
const EXPECTED_HTTPS: KeyExchange = KeyExchange::Group(NamedGroup::X25519MLKEM768);

/// What a connection negotiated on the wire.
#[derive(Debug, Clone, PartialEq, Eq)]
enum KeyExchange {
    /// A TLS 1.3 key-exchange named group.
    Group(NamedGroup),
    /// libp2p Noise (X25519 only).
    Noise,
    /// A libp2p security protocol not decoded further.
    Protocol(String),
}

impl fmt::Display for KeyExchange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KeyExchange::Group(group) => write!(f, "{group:?}"),
            KeyExchange::Noise => f.write_str("noise (X25519)"),
            KeyExchange::Protocol(protocol) => f.write_str(protocol),
        }
    }
}

struct ProbeRow {
    path: &'static str,
    observed: KeyExchange,
    expected: KeyExchange,
}

fn format_table(rows: &[ProbeRow]) -> String {
    let mut lines = vec![
        "Key exchange negotiated:".to_string(),
        format!(
            "  {:<22} {:<18} {:<18} status",
            "path", "key exchange", "baseline"
        ),
    ];
    for row in rows {
        let status = if row.observed == row.expected {
            "ok"
        } else {
            "CHANGED"
        };
        lines.push(format!(
            "  {:<22} {:<18} {:<18} {status}",
            row.path,
            row.observed.to_string(),
            row.expected.to_string(),
        ));
    }
    lines.join("\n")
}

// ── Main baseline test ───────────────────────────────────────────────

#[tokio::test]
async fn transport_key_exchange_baseline() {
    app_lib::install_tls_provider();

    let relay = LocalRelay::start().await;

    let quic = probe_libp2p_quic(&relay).await;
    let tcp = probe_libp2p_tcp(&relay).await;
    let circuit = probe_libp2p_relay_circuit(&relay).await;
    let iroh = probe_iroh().await;
    let https = probe_https().await;

    relay.shutdown().await;

    let rows = vec![
        ProbeRow {
            path: "libp2p QUIC",
            observed: quic,
            expected: EXPECTED_LIBP2P_QUIC,
        },
        ProbeRow {
            path: "libp2p TCP",
            observed: tcp,
            expected: EXPECTED_LIBP2P_TCP,
        },
        ProbeRow {
            path: "libp2p relay circuit",
            observed: circuit,
            expected: EXPECTED_LIBP2P_RELAY_CIRCUIT,
        },
        ProbeRow {
            path: "iroh",
            observed: iroh,
            expected: EXPECTED_IROH,
        },
        ProbeRow {
            path: "HTTPS (reqwest)",
            observed: https,
            expected: EXPECTED_HTTPS,
        },
    ];

    let table = format_table(&rows);
    println!("\n{table}\n");

    let mismatches: Vec<&ProbeRow> = rows
        .iter()
        .filter(|row| row.observed != row.expected)
        .collect();
    assert!(
        mismatches.is_empty(),
        "negotiated key exchange drifted from recorded baseline:\n{table}"
    );
}

// ── Noise refusal test ───────────────────────────────────────────────

/// Minimal security upgrade that proposes only `/noise`, without pulling
/// `libp2p-noise` or `snow` into the dependency tree.
#[derive(Clone, Debug, Default)]
struct NoiseOnlyOffer;

impl libp2p::core::UpgradeInfo for NoiseOnlyOffer {
    type Info = &'static str;
    type InfoIter = std::iter::Once<Self::Info>;

    fn protocol_info(&self) -> Self::InfoIter {
        std::iter::once("/noise")
    }
}

impl<C> libp2p::core::upgrade::OutboundConnectionUpgrade<C> for NoiseOnlyOffer
where
    C: Send + 'static,
{
    type Output = (PeerId, C);
    type Error = io::Error;
    type Future = std::future::Ready<Result<Self::Output, Self::Error>>;

    fn upgrade_outbound(self, _socket: C, _info: Self::Info) -> Self::Future {
        std::future::ready(Err(io::Error::other(
            "listener unexpectedly accepted /noise security upgrade",
        )))
    }
}

impl<C> libp2p::core::upgrade::InboundConnectionUpgrade<C> for NoiseOnlyOffer
where
    C: Send + 'static,
{
    type Output = (PeerId, C);
    type Error = io::Error;
    type Future = std::future::Ready<Result<Self::Output, Self::Error>>;

    fn upgrade_inbound(self, _socket: C, _info: Self::Info) -> Self::Future {
        std::future::ready(Err(io::Error::other(
            "dialer unexpectedly accepted /noise security upgrade",
        )))
    }
}

#[tokio::test]
async fn noise_only_peer_is_refused() {
    use libp2p::core::transport::upgrade::Version;
    use libp2p::swarm::dial_opts::DialOpts;
    use libp2p::swarm::{dummy, DialError};

    let (event_tx, _event_rx) = mpsc::channel(64);
    let mut app_node = start_loopback_node_with_db(Keypair::generate_ed25519(), event_tx, None)
        .await
        .expect("start app P2pNode");
    let app_peer_id = *app_node.peer_id();

    let listen_addr: Multiaddr = tokio::time::timeout(STEP_TIMEOUT, async {
        loop {
            let status = app_node.status().await.expect("node status");
            if let Some(addr) = status
                .listening_addresses
                .iter()
                .filter_map(|s| s.parse::<Multiaddr>().ok())
                .find(|a| a.iter().any(|p| matches!(p, Protocol::Tcp(_))))
            {
                return addr;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("app P2pNode failed to report TCP listen address");

    let noise_transport = tcp::tokio::Transport::new(tcp::Config::default())
        .upgrade(Version::V1)
        .authenticate(NoiseOnlyOffer)
        .multiplex(yamux::Config::default())
        .map(|(peer, muxer), _| (peer, StreamMuxerBox::new(muxer)));

    let mut dialer = SwarmBuilder::with_new_identity()
        .with_tokio()
        .with_other_transport(|_| noise_transport)
        .expect("noise-only dialer transport")
        .with_behaviour(|_| dummy::Behaviour)
        .expect("dummy behaviour")
        .with_swarm_config(|c| c.with_idle_connection_timeout(STEP_TIMEOUT))
        .build();

    dialer
        .dial(
            DialOpts::peer_id(app_peer_id)
                .addresses(vec![listen_addr])
                .build(),
        )
        .expect("start noise-only dial");

    let error = tokio::time::timeout(STEP_TIMEOUT, async {
        loop {
            match dialer.select_next_some().await {
                SwarmEvent::ConnectionEstablished { peer_id, .. } => {
                    panic!("noise-only peer unexpectedly connected to {peer_id}");
                }
                SwarmEvent::OutgoingConnectionError { error, .. } => return error,
                _ => {}
            }
        }
    })
    .await
    .expect("noise-only dial did not fail in time");

    let error_text = format!("{error:?}");
    assert!(
        matches!(error, DialError::Transport(_)) && error_text.contains("Select(Failed)"),
        "expected multistream-select negotiation failure refusing /noise, got: {error_text}"
    );
    assert!(
        app_node
            .connected_peers()
            .await
            .expect("connected_peers")
            .is_empty(),
        "app P2pNode should have no connected peers after refusing a Noise-only dialer"
    );

    app_node.shutdown().await;
}

// ── Local libp2p relay fixture ───────────────────────────────────────

#[derive(NetworkBehaviour)]
struct RelayBehaviour {
    relay: relay::Behaviour,
    identify: identify::Behaviour,
}

struct LocalRelay {
    peer_id: PeerId,
    tcp_addr: Multiaddr,
    tcp_socket: SocketAddr,
    quic_socket: SocketAddr,
    shutdown: oneshot::Sender<()>,
    task: JoinHandle<()>,
}

impl LocalRelay {
    async fn start() -> Self {
        let mut swarm = SwarmBuilder::with_new_identity()
            .with_tokio()
            .with_tcp(
                tcp::Config::default(),
                tls::Config::new,
                yamux::Config::default,
            )
            .expect("relay tcp transport")
            .with_quic()
            .with_behaviour(|key| RelayBehaviour {
                relay: relay::Behaviour::new(key.public().to_peer_id(), relay::Config::default()),
                identify: identify::Behaviour::new(identify::Config::new(
                    "/alexandria-probe-relay/1.0.0".into(),
                    key.public(),
                )),
            })
            .expect("relay behaviour")
            .with_swarm_config(|c| c.with_idle_connection_timeout(STEP_TIMEOUT))
            .build();

        let peer_id = *swarm.local_peer_id();
        swarm
            .listen_on("/ip4/127.0.0.1/tcp/0".parse().expect("tcp multiaddr"))
            .expect("relay tcp listen");
        swarm
            .listen_on(
                "/ip4/127.0.0.1/udp/0/quic-v1"
                    .parse()
                    .expect("quic multiaddr"),
            )
            .expect("relay quic listen");

        let mut tcp_addr: Option<Multiaddr> = None;
        let mut quic_addr: Option<Multiaddr> = None;

        tokio::time::timeout(STEP_TIMEOUT, async {
            while tcp_addr.is_none() || quic_addr.is_none() {
                if let SwarmEvent::NewListenAddr { address, .. } = swarm.select_next_some().await {
                    if address.iter().any(|p| matches!(p, Protocol::QuicV1)) {
                        quic_addr = Some(address);
                    } else if address.iter().any(|p| matches!(p, Protocol::Tcp(_))) {
                        tcp_addr = Some(address);
                    }
                }
            }
        })
        .await
        .expect("local relay failed to bind TCP and QUIC listeners");

        let tcp_addr = tcp_addr.expect("tcp listen addr");
        let quic_addr = quic_addr.expect("quic listen addr");
        let (tcp_socket, is_quic) = socket_addr(&tcp_addr).expect("tcp socket addr");
        assert!(!is_quic);
        let (quic_socket, is_quic) = socket_addr(&quic_addr).expect("quic socket addr");
        assert!(is_quic);

        // Advertise loopback addresses as external so `relay::Behaviour` accepts
        // circuit reservations.
        swarm.add_external_address(tcp_addr.clone());
        swarm.add_external_address(quic_addr.clone());

        let (shutdown_tx, mut shutdown_rx) = oneshot::channel();
        let task = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut shutdown_rx => break,
                    _ = swarm.select_next_some() => {}
                }
            }
        });

        LocalRelay {
            peer_id,
            tcp_addr,
            tcp_socket,
            quic_socket,
            shutdown: shutdown_tx,
            task,
        }
    }

    async fn shutdown(self) {
        let _ = self.shutdown.send(());
        let _ = self.task.await;
    }
}

// ── Path 1: libp2p QUIC ──────────────────────────────────────────────

async fn probe_libp2p_quic(relay: &LocalRelay) -> KeyExchange {
    let mut tap = Tap::udp(relay.quic_socket)
        .await
        .expect("UDP loopback forwarder");
    let local_addr = Multiaddr::empty()
        .with(Protocol::Ip4(Ipv4Addr::LOCALHOST))
        .with(Protocol::Udp(tap.addr.port()))
        .with(Protocol::QuicV1);

    let (event_tx, mut event_rx) = mpsc::channel(64);
    let mut app_node = start_loopback_node_with_db(Keypair::generate_ed25519(), event_tx, None)
        .await
        .expect("start app P2pNode for QUIC probe");

    app_node
        .connect_peer(relay.peer_id, vec![local_addr])
        .await
        .expect("app P2pNode dial relay over QUIC");
    wait_for_peer_connected(&mut event_rx, relay.peer_id).await;

    let (client, server) = tap.finish();
    app_node.shutdown().await;

    let group =
        quic_group(&client, &server).expect("no ServerHello found in libp2p QUIC Initial packets");
    KeyExchange::Group(group)
}

// ── Path 2: libp2p TCP ───────────────────────────────────────────────

async fn probe_libp2p_tcp(relay: &LocalRelay) -> KeyExchange {
    let mut tap = Tap::tcp(relay.tcp_socket)
        .await
        .expect("TCP loopback forwarder");
    let local_addr = Multiaddr::empty()
        .with(Protocol::Ip4(Ipv4Addr::LOCALHOST))
        .with(Protocol::Tcp(tap.addr.port()));

    let (event_tx, mut event_rx) = mpsc::channel(64);
    let mut app_node = start_loopback_node_with_db(Keypair::generate_ed25519(), event_tx, None)
        .await
        .expect("start app P2pNode for TCP probe");

    app_node
        .connect_peer(relay.peer_id, vec![local_addr])
        .await
        .expect("app P2pNode dial relay over TCP");
    wait_for_peer_connected(&mut event_rx, relay.peer_id).await;

    let (_client, server) = tap.finish();
    app_node.shutdown().await;

    tcp_security(&server.concat()).expect("failed to parse libp2p TCP security negotiation")
}

// ── Path 3: libp2p relay circuit ─────────────────────────────────────

async fn probe_libp2p_relay_circuit(relay: &LocalRelay) -> KeyExchange {
    // Responder peer B reserves a circuit slot on the local relay and records
    // the raw inner circuit byte stream right before the security upgrade.
    let peer_b_key = Keypair::generate_ed25519();
    let peer_b_id = peer_b_key.public().to_peer_id();
    let (circuit_tx, mut circuit_rx) = mpsc::unbounded_channel();

    let (relay_transport, relay_client_behaviour) = relay::client::new(peer_b_id);
    let tapped_relay_transport = relay_transport
        .map(move |conn, _| TapAsyncStream::new(conn, circuit_tx.clone()))
        .upgrade(upgrade::Version::V1Lazy)
        .authenticate(tls::Config::new(&peer_b_key).expect("peer B tls config"))
        .multiplex(yamux::Config::default())
        .map(|(peer, muxer), _| (peer, StreamMuxerBox::new(muxer)));

    let mut peer_b = SwarmBuilder::with_existing_identity(peer_b_key)
        .with_tokio()
        .with_tcp(
            tcp::Config::default(),
            tls::Config::new,
            yamux::Config::default,
        )
        .expect("peer B tcp transport")
        .with_other_transport(|_| tapped_relay_transport)
        .expect("peer B tapped relay transport")
        .with_behaviour(|_| relay_client_behaviour)
        .expect("peer B relay client behaviour")
        .with_swarm_config(|c| c.with_idle_connection_timeout(STEP_TIMEOUT))
        .build();

    let circuit_listen_addr = relay
        .tcp_addr
        .clone()
        .with(Protocol::P2p(relay.peer_id))
        .with(Protocol::P2pCircuit);
    peer_b
        .listen_on(circuit_listen_addr.clone())
        .expect("peer B listen on relay circuit");

    tokio::time::timeout(STEP_TIMEOUT, async {
        loop {
            match peer_b.select_next_some().await {
                SwarmEvent::Behaviour(relay::client::Event::ReservationReqAccepted { .. }) => {
                    break;
                }
                SwarmEvent::ListenerClosed { reason, .. } => {
                    panic!("peer B relay reservation closed unexpectedly: {reason:?}");
                }
                _ => {}
            }
        }
    })
    .await
    .expect("peer B relay reservation timed out");

    let (peer_b_stop_tx, mut peer_b_stop_rx) = oneshot::channel();
    let peer_b_task = tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = &mut peer_b_stop_rx => break,
                _ = peer_b.select_next_some() => {}
            }
        }
    });

    // App peer A uses the real production P2pNode (including `with_relay_client`).
    let (event_tx, mut event_rx) = mpsc::channel(64);
    let mut app_node = start_loopback_node_with_db(Keypair::generate_ed25519(), event_tx, None)
        .await
        .expect("start app P2pNode for relay circuit probe");

    app_node
        .connect_peer(relay.peer_id, vec![relay.tcp_addr.clone()])
        .await
        .expect("app P2pNode connect to local relay");
    wait_for_peer_connected(&mut event_rx, relay.peer_id).await;

    app_node
        .connect_peer(peer_b_id, vec![circuit_listen_addr])
        .await
        .expect("app P2pNode dial peer B via relay circuit");
    wait_for_peer_connected(&mut event_rx, peer_b_id).await;

    app_node.shutdown().await;
    let _ = peer_b_stop_tx.send(());
    let _ = peer_b_task.await;

    let mut server_bytes = Vec::new();
    while let Ok((sender, chunk)) = circuit_rx.try_recv() {
        if matches!(sender, Sender::Server) {
            server_bytes.extend_from_slice(&chunk);
        }
    }

    tcp_security(&server_bytes).expect("failed to parse relay circuit security negotiation")
}

// ── Path 4: iroh ─────────────────────────────────────────────────────

async fn probe_iroh() -> KeyExchange {
    let server_dir = TempDir::new().expect("iroh server temp dir");
    let server_node = ContentNode::new(server_dir.path());
    server_node
        .start_on_loopback_for_test()
        .await
        .expect("start iroh server ContentNode");
    let server_ep = server_node.endpoint().await.expect("iroh server endpoint");
    let server_socket = server_ep
        .bound_sockets()
        .into_iter()
        .find(|addr| addr.ip().is_loopback())
        .expect("iroh server loopback socket");

    let mut tap = Tap::udp(server_socket)
        .await
        .expect("iroh UDP loopback forwarder");
    let tap_endpoint_addr = EndpointAddr::new(server_ep.id()).with_ip_addr(tap.addr);

    let client_dir = TempDir::new().expect("iroh client temp dir");
    let client_node = ContentNode::new(client_dir.path());
    client_node
        .start_on_loopback_for_test()
        .await
        .expect("start iroh client ContentNode");
    let client_ep = client_node.endpoint().await.expect("iroh client endpoint");

    let conn = tokio::time::timeout(
        STEP_TIMEOUT,
        client_ep.connect(tap_endpoint_addr, iroh_blobs::ALPN),
    )
    .await
    .expect("iroh connect timed out")
    .expect("iroh connect failed");
    conn.close(0u32.into(), b"probe");

    let (client, server) = tap.finish();
    client_node
        .shutdown()
        .await
        .expect("shutdown iroh client ContentNode");
    server_node
        .shutdown()
        .await
        .expect("shutdown iroh server ContentNode");

    let group =
        quic_group(&client, &server).expect("no ServerHello found in iroh QUIC Initial packets");
    KeyExchange::Group(group)
}

// ── Path 5: HTTPS (reqwest) ──────────────────────────────────────────

async fn probe_https() -> KeyExchange {
    let server_provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    assert_eq!(
        server_provider.kx_groups.first().map(|g| g.name()),
        Some(NamedGroup::X25519MLKEM768),
        "test TLS server must offer X25519MLKEM768 first so the probe reflects client support"
    );

    // Build a minimal CA -> localhost leaf chain so webpki accepts the local cert.
    let ca_key = KeyPair::generate().expect("CA key");
    let mut ca_params = CertificateParams::new(Vec::<String>::new()).expect("CA params");
    ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let ca_cert = ca_params.self_signed(&ca_key).expect("CA cert");
    let issuer = Issuer::new(ca_params, ca_key);

    let leaf_key = KeyPair::generate().expect("leaf key");
    let leaf_params = CertificateParams::new(vec!["localhost".into()]).expect("leaf params");
    let leaf_cert = leaf_params
        .signed_by(&leaf_key, &issuer)
        .expect("leaf cert");

    let server_config = rustls::ServerConfig::builder_with_provider(server_provider)
        .with_safe_default_protocol_versions()
        .expect("TLS protocol versions")
        .with_no_client_auth()
        .with_single_cert(
            vec![leaf_cert.der().clone()],
            PrivateKeyDer::Pkcs8(leaf_key.serialize_der().into()),
        )
        .expect("TLS server config");

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .expect("bind local HTTPS listener");
    let server_addr = listener.local_addr().expect("HTTPS listener addr");
    let acceptor = TlsAcceptor::from(Arc::new(server_config));

    let server_task = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("accept HTTPS TCP");
        let mut tls = acceptor
            .accept(stream)
            .await
            .expect("accept HTTPS TLS handshake");
        let group = tls
            .get_ref()
            .1
            .negotiated_key_exchange_group()
            .map(|g| g.name())
            .expect("server recorded negotiated key-exchange group");

        let mut req_buf = Vec::new();
        let mut chunk = [0u8; 1024];
        while !req_buf.windows(4).any(|w| w == b"\r\n\r\n") {
            let n = tls.read(&mut chunk).await.expect("read HTTPS request");
            if n == 0 {
                break;
            }
            req_buf.extend_from_slice(&chunk[..n]);
        }

        tls.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
            .await
            .expect("write HTTPS response");
        tls.flush().await.expect("flush HTTPS response");
        let _ = tls.shutdown().await;
        group
    });

    let mut tap = Tap::tcp(server_addr)
        .await
        .expect("HTTPS TCP loopback forwarder");

    // Matches the app's `reqwest::Client::builder()` call sites (e.g.
    // `app_lib::cloud::client`): no custom TLS provider override, only adding
    // the local test CA root and pinning `localhost` to the loopback forwarder.
    let ca_root = reqwest::Certificate::from_der(ca_cert.der()).expect("reqwest CA root cert");
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(STEP_TIMEOUT)
        .add_root_certificate(ca_root)
        .resolve("localhost", tap.addr)
        .build()
        .expect("build reqwest client");

    let url = format!("https://localhost:{}/", tap.addr.port());
    let resp = tokio::time::timeout(STEP_TIMEOUT, client.get(&url).send())
        .await
        .expect("HTTPS request timed out")
        .expect("HTTPS request failed");
    assert_eq!(resp.status(), reqwest::StatusCode::OK);
    let body = resp.text().await.expect("HTTPS response body");
    assert_eq!(body, "ok");

    let server_group = tokio::time::timeout(STEP_TIMEOUT, server_task)
        .await
        .expect("HTTPS server task timed out")
        .expect("HTTPS server task panicked");
    let (_client, server) = tap.finish();

    let wire_group =
        tls_records_group(&server.concat()).expect("no ServerHello found in HTTPS TLS records");
    assert_eq!(
        wire_group, server_group,
        "wire ServerHello group must match TLS server's negotiated group"
    );
    KeyExchange::Group(wire_group)
}

// ── Helpers & loopback taps ──────────────────────────────────────────

async fn wait_for_peer_connected(events: &mut mpsc::Receiver<P2pEvent>, target: PeerId) {
    let target_str = target.to_string();
    tokio::time::timeout(STEP_TIMEOUT, async {
        while let Some(event) = events.recv().await {
            if let P2pEvent::PeerConnected { peer_id } = event {
                if peer_id == target_str {
                    return;
                }
            }
        }
        panic!("P2pEvent channel closed before connecting to {target_str}");
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for PeerConnected({target_str})"));
}

#[derive(Clone, Copy)]
enum Sender {
    Client,
    Server,
}

/// A loopback TCP or UDP forwarder for one connection, capturing every chunk
/// sent by each side.
struct Tap {
    addr: SocketAddr,
    task: JoinHandle<()>,
    seen: mpsc::UnboundedReceiver<(Sender, Vec<u8>)>,
}

impl Tap {
    async fn tcp(upstream: SocketAddr) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let addr = listener.local_addr()?;
        let (tx, seen) = mpsc::unbounded_channel();
        let task = tokio::spawn(async move {
            let Ok((mut down, _)) = listener.accept().await else {
                return;
            };
            let Ok(mut up) = TcpStream::connect(upstream).await else {
                return;
            };
            let (mut down_read, mut down_write) = down.split();
            let (mut up_read, mut up_write) = up.split();
            let _ = tokio::join!(
                pipe(&mut down_read, &mut up_write, Sender::Client, &tx),
                pipe(&mut up_read, &mut down_write, Sender::Server, &tx),
            );
        });
        Ok(Tap { addr, task, seen })
    }

    async fn udp(upstream: SocketAddr) -> io::Result<Self> {
        let local = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let addr = local.local_addr()?;
        let unspecified = match upstream {
            SocketAddr::V4(_) => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
            SocketAddr::V6(_) => IpAddr::V6(Ipv6Addr::UNSPECIFIED),
        };
        let up = UdpSocket::bind((unspecified, 0)).await?;
        up.connect(upstream).await?;
        let (tx, seen) = mpsc::unbounded_channel();
        let task = tokio::spawn(async move {
            let mut client = None;
            let mut from_client = vec![0u8; 65535];
            let mut from_server = vec![0u8; 65535];
            loop {
                tokio::select! {
                    Ok((n, from)) = local.recv_from(&mut from_client) => {
                        client = Some(from);
                        let _ = tx.send((Sender::Client, from_client[..n].to_vec()));
                        let _ = up.send(&from_client[..n]).await;
                    }
                    Ok(n) = up.recv(&mut from_server) => {
                        let _ = tx.send((Sender::Server, from_server[..n].to_vec()));
                        if let Some(client) = client {
                            let _ = local.send_to(&from_server[..n], client).await;
                        }
                    }
                    else => break,
                }
            }
        });
        Ok(Tap { addr, task, seen })
    }

    fn finish(&mut self) -> (Vec<Vec<u8>>, Vec<Vec<u8>>) {
        self.task.abort();
        let (mut client, mut server) = (Vec::new(), Vec::new());
        while let Ok((sender, chunk)) = self.seen.try_recv() {
            match sender {
                Sender::Client => client.push(chunk),
                Sender::Server => server.push(chunk),
            }
        }
        (client, server)
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn pipe(
    from: &mut (impl TokioAsyncRead + Unpin),
    to: &mut (impl TokioAsyncWrite + Unpin),
    sender: Sender,
    seen: &mpsc::UnboundedSender<(Sender, Vec<u8>)>,
) -> io::Result<()> {
    let mut buf = vec![0u8; 16 * 1024];
    loop {
        let n = from.read(&mut buf).await?;
        if n == 0 {
            return to.shutdown().await;
        }
        let _ = seen.send((sender, buf[..n].to_vec()));
        to.write_all(&buf[..n]).await?;
    }
}

/// Wraps a `futures` async byte stream (such as `relay::client::Connection`)
/// and records every byte read from the dialer (`Client`) and written by the
/// listener (`Server`) before security upgrade negotiation.
struct TapAsyncStream<S> {
    inner: S,
    seen: mpsc::UnboundedSender<(Sender, Vec<u8>)>,
}

impl<S> TapAsyncStream<S> {
    fn new(inner: S, seen: mpsc::UnboundedSender<(Sender, Vec<u8>)>) -> Self {
        Self { inner, seen }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for TapAsyncStream<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut [u8],
    ) -> Poll<io::Result<usize>> {
        let poll = Pin::new(&mut self.inner).poll_read(cx, buf);
        if let Poll::Ready(Ok(n)) = &poll {
            if *n > 0 {
                let _ = self.seen.send((Sender::Client, buf[..*n].to_vec()));
            }
        }
        poll
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for TapAsyncStream<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let poll = Pin::new(&mut self.inner).poll_write(cx, buf);
        if let Poll::Ready(Ok(n)) = &poll {
            if *n > 0 {
                let _ = self.seen.send((Sender::Server, buf[..*n].to_vec()));
            }
        }
        poll
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_close(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_close(cx)
    }
}

fn socket_addr(addr: &Multiaddr) -> Option<(SocketAddr, bool)> {
    let mut ip = None;
    let mut port = None;
    let mut quic = false;
    for protocol in addr.iter() {
        match protocol {
            Protocol::Ip4(v4) => ip = Some(IpAddr::V4(v4)),
            Protocol::Ip6(v6) => ip = Some(IpAddr::V6(v6)),
            Protocol::Tcp(p) | Protocol::Udp(p) => port = Some(p),
            Protocol::QuicV1 => quic = true,
            _ => {}
        }
    }
    Some((SocketAddr::new(ip?, port?), quic))
}

// ── Wire parsers (multistream-select, TLS ServerHello, QUIC Initial) ─

/// The key exchange negotiated on a libp2p stream, from what the listener sent.
fn tcp_security(server: &[u8]) -> Result<KeyExchange, String> {
    let (protocol, rest) =
        multistream_protocol(server).ok_or("no multistream-select answer from listener")?;
    match protocol {
        "/noise" => Ok(KeyExchange::Noise),
        "/tls/1.0.0" => tls_records_group(rest)
            .map(KeyExchange::Group)
            .ok_or_else(|| "no ServerHello after /tls/1.0.0".to_string()),
        other => Ok(KeyExchange::Protocol(other.to_string())),
    }
}

/// The `random` sentinel of a TLS 1.3 HelloRetryRequest (RFC 8446, section 4.1.3).
const HRR_RANDOM: [u8; 32] = [
    0xcf, 0x21, 0xad, 0x74, 0xe5, 0x9a, 0x61, 0x11, 0xbe, 0x1d, 0x8c, 0x02, 0x1e, 0x65, 0xb8, 0x91,
    0xc2, 0xa2, 0x11, 0x16, 0x7a, 0xbb, 0x8c, 0x5e, 0x07, 0x9e, 0x09, 0xe2, 0xc8, 0xa8, 0x33, 0x9c,
];

/// The group in the first ServerHello of a TLS handshake-message stream that
/// is not a HelloRetryRequest.
fn server_hello_group(handshake: &[u8]) -> Option<NamedGroup> {
    let mut pos = 0;
    while let Some(header) = handshake.get(pos..pos + 4) {
        let len =
            usize::from(header[1]) << 16 | usize::from(header[2]) << 8 | usize::from(header[3]);
        let body = handshake.get(pos + 4..pos + 4 + len)?;
        pos += 4 + len;
        if header[0] != 2 {
            continue;
        }
        // version (2), random (32), session_id (1 + n), cipher_suite (2),
        // compression_method (1), extensions (2 + m).
        let random = body.get(2..34)?;
        let mut at = 35 + usize::from(*body.get(34)?) + 3;
        let ext_len = usize::from(u16::from_be_bytes(body.get(at..at + 2)?.try_into().ok()?));
        at += 2;
        let extensions = body.get(at..at + ext_len)?;
        let mut group = None;
        let mut e = 0;
        while let Some(ext) = extensions.get(e..e + 4) {
            let len = usize::from(u16::from_be_bytes([ext[2], ext[3]]));
            let data = extensions.get(e + 4..e + 4 + len)?;
            e += 4 + len;
            // key_share (0x0033): server's share starts with the NamedGroup.
            if ext[..2] == [0x00, 0x33] {
                group = Some(NamedGroup::from(u16::from_be_bytes(
                    data.get(..2)?.try_into().ok()?,
                )));
            }
        }
        if random != HRR_RANDOM {
            return group;
        }
    }
    None
}

/// The group in the ServerHello carried by a stream of TLS records.
fn tls_records_group(records: &[u8]) -> Option<NamedGroup> {
    let mut handshake = Vec::new();
    let mut pos = 0;
    while let Some(header) = records.get(pos..pos + 5) {
        let len = usize::from(u16::from_be_bytes([header[3], header[4]]));
        let body = records.get(pos + 5..pos + 5 + len)?;
        pos += 5 + len;
        match header[0] {
            // handshake
            22 => handshake.extend_from_slice(body),
            // change_cipher_spec (middlebox compatibility)
            20 => {}
            _ => break,
        }
    }
    server_hello_group(&handshake)
}

/// Unsigned LEB128 varint used by multistream-select.
fn uvarint(buf: &[u8], pos: &mut usize) -> Option<usize> {
    let mut value = 0usize;
    for shift in (0..35).step_by(7) {
        let b = *buf.get(*pos)?;
        *pos += 1;
        value |= usize::from(b & 0x7f) << shift;
        if b & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

/// The protocol a multistream-select listener accepted and the trailing bytes.
fn multistream_protocol(server: &[u8]) -> Option<(&str, &[u8])> {
    let mut pos = 0;
    loop {
        let len = uvarint(server, &mut pos)?;
        let message = std::str::from_utf8(server.get(pos..pos + len)?).ok()?;
        pos += len;
        let message = message.trim_end_matches('\n');
        if message != "/multistream/1.0.0" && message != "na" {
            return Some((message, &server[pos..]));
        }
    }
}

/// QUIC variable-length integer (RFC 9000, section 16).
fn quic_varint(buf: &[u8], pos: &mut usize) -> Option<u64> {
    let first = *buf.get(*pos)?;
    let len = 1usize << (first >> 6);
    let bytes = buf.get(*pos..*pos + len)?;
    *pos += len;
    Some(
        bytes[1..]
            .iter()
            .fold(u64::from(first & 0x3f), |v, b| (v << 8) | u64::from(*b)),
    )
}

struct LongPacket<'a> {
    /// 0 Initial, 1 0-RTT, 2 Handshake.
    kind: u8,
    dcid: &'a [u8],
    bytes: &'a [u8],
    pn_offset: usize,
}

fn long_packets(datagram: &[u8]) -> Vec<LongPacket<'_>> {
    let mut packets = Vec::new();
    let mut rest = datagram;
    while rest.first().is_some_and(|b| b & 0x80 != 0) {
        let Some(packet) = long_packet(rest) else {
            break;
        };
        rest = &rest[packet.bytes.len()..];
        packets.push(packet);
    }
    packets
}

fn long_packet(buf: &[u8]) -> Option<LongPacket<'_>> {
    if buf.get(1..5)? != [0, 0, 0, 1] {
        return None;
    }
    let kind = (buf[0] >> 4) & 0x03;
    let mut pos = 5;
    let dcid_len = usize::from(*buf.get(pos)?);
    let dcid = buf.get(pos + 1..pos + 1 + dcid_len)?;
    pos += 1 + dcid_len;
    pos += 1 + usize::from(*buf.get(pos)?);
    match kind {
        0 => pos += usize::try_from(quic_varint(buf, &mut pos)?).ok()?,
        1 | 2 => {}
        _ => return None,
    }
    let length = usize::try_from(quic_varint(buf, &mut pos)?).ok()?;
    Some(LongPacket {
        kind,
        dcid,
        bytes: buf.get(..pos + length)?,
        pn_offset: pos,
    })
}

/// Remove header protection and decrypt a QUIC Initial packet (RFC 9001, sections 5.3–5.4).
fn open(packet: &LongPacket<'_>, keys: &DirectionalKeys) -> Option<Vec<u8>> {
    let mut bytes = packet.bytes.to_vec();
    let pn = packet.pn_offset;
    let sample = bytes
        .get(pn + 4..pn + 4 + keys.header.sample_len())?
        .to_vec();
    let mut number = [0u8; 4];
    number.copy_from_slice(bytes.get(pn..pn + 4)?);
    keys.header
        .decrypt_in_place(&sample, &mut bytes[0], &mut number)
        .ok()?;
    let pn_len = usize::from(bytes[0] & 0x03) + 1;
    bytes[pn..pn + pn_len].copy_from_slice(&number[..pn_len]);
    let number = number[..pn_len]
        .iter()
        .fold(0u64, |n, b| (n << 8) | u64::from(*b));
    let (header, payload) = bytes.split_at_mut(pn + pn_len);
    Some(
        keys.packet
            .decrypt_in_place(number, header, payload)
            .ok()?
            .to_vec(),
    )
}

/// Extract CRYPTO frames from a decrypted QUIC Initial payload.
fn crypto_frames(plain: &[u8], stream: &mut BTreeMap<u64, Vec<u8>>) -> Option<()> {
    let mut pos = 0;
    while pos < plain.len() {
        match quic_varint(plain, &mut pos)? {
            0x00 | 0x01 => {}
            kind @ (0x02 | 0x03) => {
                for _ in 0..2 {
                    quic_varint(plain, &mut pos)?;
                }
                let ranges = quic_varint(plain, &mut pos)?;
                quic_varint(plain, &mut pos)?;
                for _ in 0..ranges * 2 {
                    quic_varint(plain, &mut pos)?;
                }
                if kind == 0x03 {
                    for _ in 0..3 {
                        quic_varint(plain, &mut pos)?;
                    }
                }
            }
            0x06 => {
                let offset = quic_varint(plain, &mut pos)?;
                let len = usize::try_from(quic_varint(plain, &mut pos)?).ok()?;
                stream.insert(offset, plain.get(pos..pos + len)?.to_vec());
                pos += len;
            }
            _ => return Some(()),
        }
    }
    Some(())
}

/// Reassemble contiguous CRYPTO stream bytes starting from offset 0.
fn contiguous(stream: &BTreeMap<u64, Vec<u8>>) -> Vec<u8> {
    let mut out = Vec::new();
    for (&offset, data) in stream {
        let Ok(offset) = usize::try_from(offset) else {
            break;
        };
        if offset > out.len() {
            break;
        }
        if offset + data.len() > out.len() {
            out.extend_from_slice(&data[out.len() - offset..]);
        }
    }
    out
}

/// Decrypt QUIC v1 Initial packets from `server` using the client's Initial
/// DCID (RFC 9001, section 5.2) and return the ServerHello's negotiated group.
fn quic_group(client: &[Vec<u8>], server: &[Vec<u8>]) -> Option<NamedGroup> {
    let suite = rustls::crypto::aws_lc_rs::cipher_suite::TLS13_AES_128_GCM_SHA256.tls13()?;
    let mut dcids: Vec<&[u8]> = Vec::new();
    for packet in client.iter().flat_map(|d| long_packets(d)) {
        if packet.kind == 0 && !dcids.contains(&packet.dcid) {
            dcids.push(packet.dcid);
        }
    }
    dcids.into_iter().find_map(|dcid| {
        let keys = Keys::initial(Version::V1, suite, suite.quic?, dcid, Side::Client);
        let mut stream = BTreeMap::new();
        for packet in server.iter().flat_map(|d| long_packets(d)) {
            if packet.kind == 0 {
                if let Some(plain) = open(&packet, &keys.remote) {
                    crypto_frames(&plain, &mut stream);
                }
            }
        }
        server_hello_group(&contiguous(&stream))
    })
}

// ── Wire-parser self-tests ───────────────────────────────────────────

mod parser_tests {
    use super::*;
    use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
    use rustls::crypto::{CryptoProvider, SupportedKxGroup};
    use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
    use rustls::{DigitallySignedStruct, SignatureScheme};

    #[derive(Debug)]
    struct AnyCert(Arc<CryptoProvider>);

    impl ServerCertVerifier for AnyCert {
        fn verify_server_cert(
            &self,
            _: &CertificateDer<'_>,
            _: &[CertificateDer<'_>],
            _: &ServerName<'_>,
            _: &[u8],
            _: UnixTime,
        ) -> Result<ServerCertVerified, rustls::Error> {
            Ok(ServerCertVerified::assertion())
        }

        fn verify_tls12_signature(
            &self,
            message: &[u8],
            cert: &CertificateDer<'_>,
            dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            rustls::crypto::verify_tls12_signature(
                message,
                cert,
                dss,
                &self.0.signature_verification_algorithms,
            )
        }

        fn verify_tls13_signature(
            &self,
            message: &[u8],
            cert: &CertificateDer<'_>,
            dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            rustls::crypto::verify_tls13_signature(
                message,
                cert,
                dss,
                &self.0.signature_verification_algorithms,
            )
        }

        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            self.0.signature_verification_algorithms.supported_schemes()
        }
    }

    fn in_memory_handshake(
        client_groups: Vec<&'static dyn SupportedKxGroup>,
        server_groups: Vec<&'static dyn SupportedKxGroup>,
    ) -> (Vec<u8>, Option<NamedGroup>) {
        let provider = |groups| {
            Arc::new(CryptoProvider {
                kx_groups: groups,
                ..rustls::crypto::aws_lc_rs::default_provider()
            })
        };
        let cert = rcgen::generate_simple_self_signed(vec!["probe.test".into()]).expect("cert");
        let key = PrivateKeyDer::Pkcs8(cert.signing_key.serialize_der().into());
        let server_config = rustls::ServerConfig::builder_with_provider(provider(server_groups))
            .with_safe_default_protocol_versions()
            .expect("versions")
            .with_no_client_auth()
            .with_single_cert(vec![cert.cert.der().clone()], key)
            .expect("server config");
        let client_provider = provider(client_groups);
        let client_config = rustls::ClientConfig::builder_with_provider(client_provider.clone())
            .with_safe_default_protocol_versions()
            .expect("versions")
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(AnyCert(client_provider)))
            .with_no_client_auth();
        let mut client = rustls::ClientConnection::new(
            Arc::new(client_config),
            ServerName::try_from("probe.test").expect("server name"),
        )
        .expect("client");
        let mut server = rustls::ServerConnection::new(Arc::new(server_config)).expect("server");
        let mut from_server = Vec::new();
        while client.is_handshaking() || server.is_handshaking() {
            let mut flight = Vec::new();
            while client.wants_write() {
                client.write_tls(&mut flight).expect("client write");
            }
            let mut rest = &flight[..];
            while !rest.is_empty() {
                server.read_tls(&mut rest).expect("server read");
            }
            server.process_new_packets().expect("server process");

            let mut flight = Vec::new();
            while server.wants_write() {
                server.write_tls(&mut flight).expect("server write");
            }
            from_server.extend_from_slice(&flight);
            let mut rest = &flight[..];
            while !rest.is_empty() {
                client.read_tls(&mut rest).expect("client read");
            }
            client.process_new_packets().expect("client process");
        }
        let read = client.negotiated_key_exchange_group().map(|g| g.name());
        (from_server, read)
    }

    #[test]
    fn server_hello_parser_extracts_hybrid_and_classical_groups() {
        use rustls::crypto::aws_lc_rs::kx_group::{X25519, X25519MLKEM768};

        let (sent, read) =
            in_memory_handshake(vec![X25519MLKEM768, X25519], vec![X25519MLKEM768, X25519]);
        assert_eq!(read, Some(NamedGroup::X25519MLKEM768));
        assert_eq!(tls_records_group(&sent), read);

        let (sent, read) = in_memory_handshake(vec![X25519], vec![X25519MLKEM768, X25519]);
        assert_eq!(read, Some(NamedGroup::X25519));
        assert_eq!(tls_records_group(&sent), read);
    }

    #[test]
    fn server_hello_parser_skips_hello_retry_request() {
        use rustls::crypto::aws_lc_rs::kx_group::{SECP256R1, X25519};

        let (sent, read) = in_memory_handshake(vec![X25519, SECP256R1], vec![SECP256R1]);
        assert!(sent.windows(32).any(|w| w == HRR_RANDOM));
        assert_eq!(read, Some(NamedGroup::secp256r1));
        assert_eq!(tls_records_group(&sent), read);
    }

    #[test]
    fn multistream_parser_reads_noise_and_tls_upgrades() {
        use rustls::crypto::aws_lc_rs::kx_group::{X25519, X25519MLKEM768};

        let frame = |s: &str| {
            let mut out = vec![u8::try_from(s.len()).expect("short frame")];
            out.extend_from_slice(s.as_bytes());
            out
        };

        let noise_bytes = [
            frame("/multistream/1.0.0\n"),
            frame("/noise\n"),
            vec![0, 32],
        ]
        .concat();
        assert_eq!(tcp_security(&noise_bytes), Ok(KeyExchange::Noise));

        let (tls_flight, _) =
            in_memory_handshake(vec![X25519MLKEM768, X25519], vec![X25519MLKEM768, X25519]);
        let tls_bytes = [
            frame("/multistream/1.0.0\n"),
            frame("na\n"),
            frame("/tls/1.0.0\n"),
            tls_flight,
        ]
        .concat();
        assert_eq!(
            tcp_security(&tls_bytes),
            Ok(KeyExchange::Group(NamedGroup::X25519MLKEM768))
        );
    }
}
