//! A temporary, outgoing-only transport for the blank help page when the
//! ordinary profile network is off. It listens on no address and has no
//! discovery, gossip, sync or inbound application protocols.
use super::guardian::{GuardianRequest, GuardianResponse};
use super::network::{NetworkError, P2pNode, SwarmCommand};
use super::protocols::WireProtocols;
use futures::StreamExt;
use libp2p::{
    identity::Keypair,
    relay, request_response,
    swarm::{NetworkBehaviour, SwarmEvent},
    tls, yamux, SwarmBuilder,
};
use std::collections::HashMap;
use tokio::sync::mpsc;

#[derive(NetworkBehaviour)]
struct Outgoing {
    relay: relay::client::Behaviour,
    guardian: request_response::cbor::Behaviour<GuardianRequest, GuardianResponse>,
}

impl P2pNode {
    pub fn safety_sender(keypair: Keypair) -> Result<Self, NetworkError> {
        let peer_id = keypair.public().to_peer_id();
        let builder = SwarmBuilder::with_existing_identity(keypair)
            .with_tokio()
            .with_tcp(
                libp2p::tcp::Config::default(),
                tls::Config::new,
                yamux::Config::default,
            )
            .map_err(|e| NetworkError::SwarmBuild(e.to_string()))?;
        #[cfg(not(target_os = "ios"))]
        let builder = builder.with_quic();
        let mut swarm = builder
            .with_relay_client(tls::Config::new, yamux::Config::default)
            .map_err(|e| NetworkError::SwarmBuild(e.to_string()))?
            .with_behaviour(|_, relay| Outgoing {
                relay,
                guardian: request_response::cbor::Behaviour::new(
                    [(
                        WireProtocols::active().guardian.clone(),
                        request_response::ProtocolSupport::Outbound,
                    )],
                    request_response::Config::default()
                        .with_request_timeout(std::time::Duration::from_secs(12)),
                ),
            })
            .map_err(|e| NetworkError::SwarmBuild(e.to_string()))?
            .build();
        let (commands, mut receive) = mpsc::channel(4);
        let task = tokio::spawn(async move {
            let mut pending = HashMap::new();
            loop {
                tokio::select! {
                    command = receive.recv() => match command {
                        Some(SwarmCommand::SendGuardianRequest { peer, addresses, request: request @ GuardianRequest::Safety(_), reply }) => {
                            let id = swarm.behaviour_mut().guardian.send_request_with_addresses(&peer, request, addresses);
                            pending.insert(id, reply);
                        }
                        _ => break,
                    },
                    event = swarm.select_next_some() => {
                        if let SwarmEvent::Behaviour(OutgoingEvent::Guardian(event)) = event {
                            let (id, result) = match event {
                                request_response::Event::Message {message: request_response::Message::Response{request_id,response},..} => (request_id,Ok(response)),
                                request_response::Event::OutboundFailure {request_id,error,..} => (request_id,Err(NetworkError::Publish(error.to_string()))),
                                _ => continue,
                            };
                            if let Some(reply) = pending.remove(&id) { let _ = reply.send(result); }
                        }
                    }
                }
            }
        });
        Ok(Self::from_safety_transport(peer_id, commands, task))
    }
}
