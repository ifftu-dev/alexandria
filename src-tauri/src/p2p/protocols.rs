//! Network-scoped wire protocol identifiers derived from a [`crate::network_profile::NetworkProfile`]'s
//! `protocol_namespace` (e.g. `/alexandria/<network_id>`).
//!
//! Every libp2p GossipSub topic, Kademlia protocol name, Identify protocol
//! version, request-response protocol, and Alexandria-owned iroh overlay
//! identifier is constructed here so no unscoped `/alexandria/...` string or
//! hardcoded network name can drift across modules.

use std::sync::LazyLock;

use libp2p::StreamProtocol;

use crate::network_profile::embedded_preprod;

/// Static GossipSub topics subscribed by every Alexandria node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TopicKind {
    Catalog,
    Taxonomy,
    Governance,
    Profiles,
    Opinions,
    PeerExchange,
    VcDid,
    VcStatus,
    VcPresentation,
    Pinboard,
    Plugins,
    PluginAttestations,
    SentinelPriors,
    GoalTemplates,
    QuestionBanks,
    /// Online status from people who let everyone see their dot.
    Presence,
}

impl TopicKind {
    /// All 16 static GossipSub topics in canonical order.
    pub const ALL: [TopicKind; 16] = [
        Self::Catalog,
        Self::Taxonomy,
        Self::Governance,
        Self::Profiles,
        Self::Opinions,
        Self::PeerExchange,
        Self::VcDid,
        Self::VcStatus,
        Self::VcPresentation,
        Self::Pinboard,
        Self::Plugins,
        Self::PluginAttestations,
        Self::SentinelPriors,
        Self::GoalTemplates,
        Self::QuestionBanks,
        Self::Presence,
    ];

    /// Short topic name inserted between `{protocol_namespace}/` and `/1.0`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Catalog => "catalog",
            Self::Taxonomy => "taxonomy",
            Self::Governance => "governance",
            Self::Profiles => "profiles",
            Self::Opinions => "opinions",
            Self::PeerExchange => "peer-exchange",
            Self::VcDid => "vc-did",
            Self::VcStatus => "vc-status",
            Self::VcPresentation => "vc-presentation",
            Self::Pinboard => "pinboard",
            Self::Plugins => "plugins",
            Self::PluginAttestations => "plugin-attestations",
            Self::SentinelPriors => "sentinel-priors",
            Self::GoalTemplates => "goal-templates",
            Self::QuestionBanks => "question-banks",
            Self::Presence => "presence",
        }
    }

    /// Parse a short topic name into a [`TopicKind`].
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "catalog" => Some(Self::Catalog),
            "taxonomy" => Some(Self::Taxonomy),
            "governance" => Some(Self::Governance),
            "profiles" => Some(Self::Profiles),
            "opinions" => Some(Self::Opinions),
            "peer-exchange" => Some(Self::PeerExchange),
            "vc-did" => Some(Self::VcDid),
            "vc-status" => Some(Self::VcStatus),
            "vc-presentation" => Some(Self::VcPresentation),
            "pinboard" => Some(Self::Pinboard),
            "plugins" => Some(Self::Plugins),
            "plugin-attestations" => Some(Self::PluginAttestations),
            "sentinel-priors" => Some(Self::SentinelPriors),
            "goal-templates" => Some(Self::GoalTemplates),
            "question-banks" => Some(Self::QuestionBanks),
            "presence" => Some(Self::Presence),
            _ => None,
        }
    }

    /// Format this topic under `namespace` (`{namespace}/{name}/1.0`).
    pub fn scoped(self, namespace: &str) -> String {
        format!("{namespace}/{}/1.0", self.name())
    }
}

/// Complete set of wire protocol IDs for a single Alexandria network namespace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireProtocols {
    pub namespace: String,
    // Identify & Kademlia
    pub identify: String,
    pub kademlia: StreamProtocol,
    // Request-Response protocols (7)
    pub private_review: StreamProtocol,
    pub vc_fetch: StreamProtocol,
    pub sync: StreamProtocol,
    pub guardian: StreamProtocol,
    pub graph_fetch: StreamProtocol,
    pub username_reg: StreamProtocol,
    pub content_peer: StreamProtocol,
    pub profile_fetch: StreamProtocol,
    // Static GossipSub topics (16)
    pub topic_catalog: String,
    pub topic_taxonomy: String,
    pub topic_governance: String,
    pub topic_profiles: String,
    pub topic_opinions: String,
    pub topic_peer_exchange: String,
    pub topic_vc_did: String,
    pub topic_vc_status: String,
    pub topic_vc_presentation: String,
    pub topic_pinboard: String,
    pub topic_plugins: String,
    pub topic_plugin_attestations: String,
    pub topic_sentinel_priors: String,
    pub topic_goal_templates: String,
    pub topic_question_banks: String,
    pub topic_presence: String,
    // Dynamic classroom topic prefix (`{namespace}/classroom/`)
    pub classroom_topic_prefix: String,
    // iroh overlay identifiers
    pub content_discovery_seed: String,
    pub sentinel_companion_alpn: Vec<u8>,
}

static ACTIVE_WIRE_PROTOCOLS: LazyLock<WireProtocols> = LazyLock::new(|| {
    embedded_preprod()
        .expect("embedded network profile is validated during app setup")
        .wire_protocols()
});

impl WireProtocols {
    /// Wire protocol identifiers for the active embedded network profile.
    pub fn active() -> &'static Self {
        &ACTIVE_WIRE_PROTOCOLS
    }

    /// Derive all wire protocol identifiers from `namespace` (must be of the
    /// form `/alexandria/<network_id>` with no trailing slash).
    pub fn for_namespace(namespace: &str) -> Result<Self, String> {
        let Some(network_id) = namespace.strip_prefix("/alexandria/") else {
            return Err(format!(
                "protocol_namespace {namespace:?} must start with \"/alexandria/\""
            ));
        };
        if network_id.is_empty()
            || network_id.len() > 64
            || !network_id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
        {
            return Err(format!(
                "protocol_namespace {namespace:?} has invalid network_id {network_id:?}"
            ));
        }

        let stream = |suffix: &str| {
            StreamProtocol::try_from_owned(format!("{namespace}/{suffix}"))
                .map_err(|e| format!("invalid stream protocol {namespace}/{suffix}: {e}"))
        };

        Ok(Self {
            namespace: namespace.to_string(),
            identify: format!("{namespace}/id/1.0"),
            kademlia: stream("kad/1.0")?,
            private_review: stream("private-review/1.0")?,
            vc_fetch: stream("vc-fetch/1.0")?,
            sync: stream("sync/1.0")?,
            guardian: stream("guardian/1.0")?,
            graph_fetch: stream("graph-fetch/1.0")?,
            username_reg: stream("username-reg/1.0")?,
            content_peer: stream("content-peer/1.0")?,
            profile_fetch: stream("profile-fetch/1.0")?,
            topic_catalog: TopicKind::Catalog.scoped(namespace),
            topic_taxonomy: TopicKind::Taxonomy.scoped(namespace),
            topic_governance: TopicKind::Governance.scoped(namespace),
            topic_profiles: TopicKind::Profiles.scoped(namespace),
            topic_opinions: TopicKind::Opinions.scoped(namespace),
            topic_peer_exchange: TopicKind::PeerExchange.scoped(namespace),
            topic_vc_did: TopicKind::VcDid.scoped(namespace),
            topic_vc_status: TopicKind::VcStatus.scoped(namespace),
            topic_vc_presentation: TopicKind::VcPresentation.scoped(namespace),
            topic_pinboard: TopicKind::Pinboard.scoped(namespace),
            topic_plugins: TopicKind::Plugins.scoped(namespace),
            topic_plugin_attestations: TopicKind::PluginAttestations.scoped(namespace),
            topic_sentinel_priors: TopicKind::SentinelPriors.scoped(namespace),
            topic_goal_templates: TopicKind::GoalTemplates.scoped(namespace),
            topic_question_banks: TopicKind::QuestionBanks.scoped(namespace),
            topic_presence: TopicKind::Presence.scoped(namespace),
            classroom_topic_prefix: format!("{namespace}/classroom/"),
            content_discovery_seed: format!("{namespace}/content-discovery/v1"),
            sentinel_companion_alpn: format!("{namespace}/sentinel-companion/1").into_bytes(),
        })
    }

    /// Scoped GossipSub topic string for `kind`.
    pub fn topic(&self, kind: TopicKind) -> &str {
        match kind {
            TopicKind::Catalog => &self.topic_catalog,
            TopicKind::Taxonomy => &self.topic_taxonomy,
            TopicKind::Governance => &self.topic_governance,
            TopicKind::Profiles => &self.topic_profiles,
            TopicKind::Opinions => &self.topic_opinions,
            TopicKind::PeerExchange => &self.topic_peer_exchange,
            TopicKind::VcDid => &self.topic_vc_did,
            TopicKind::VcStatus => &self.topic_vc_status,
            TopicKind::VcPresentation => &self.topic_vc_presentation,
            TopicKind::Pinboard => &self.topic_pinboard,
            TopicKind::Plugins => &self.topic_plugins,
            TopicKind::PluginAttestations => &self.topic_plugin_attestations,
            TopicKind::SentinelPriors => &self.topic_sentinel_priors,
            TopicKind::GoalTemplates => &self.topic_goal_templates,
            TopicKind::QuestionBanks => &self.topic_question_banks,
            TopicKind::Presence => &self.topic_presence,
        }
    }

    /// All 16 static GossipSub topics in canonical order.
    pub fn all_topics(&self) -> [&str; 16] {
        [
            &self.topic_catalog,
            &self.topic_taxonomy,
            &self.topic_governance,
            &self.topic_profiles,
            &self.topic_opinions,
            &self.topic_peer_exchange,
            &self.topic_vc_did,
            &self.topic_vc_status,
            &self.topic_vc_presentation,
            &self.topic_pinboard,
            &self.topic_plugins,
            &self.topic_plugin_attestations,
            &self.topic_sentinel_priors,
            &self.topic_goal_templates,
            &self.topic_question_banks,
            &self.topic_presence,
        ]
    }

    /// Classify a topic string if and only if it belongs to this network's
    /// `protocol_namespace` (`{namespace}/{name}/1.0`). Unscoped topics and
    /// topics from any other namespace return `None`.
    pub fn parse_topic(&self, topic: &str) -> Option<TopicKind> {
        let rest = topic.strip_prefix(&self.namespace)?.strip_prefix('/')?;
        let name = rest.strip_suffix("/1.0")?;
        TopicKind::from_name(name)
    }

    /// Scoped GossipSub topic for text messages in `classroom_id`.
    pub fn classroom_message_topic(&self, classroom_id: &str) -> String {
        format!("{}{classroom_id}/1.0", self.classroom_topic_prefix)
    }

    /// Scoped GossipSub topic for meta/control events in `classroom_id`.
    pub fn classroom_meta_topic(&self, classroom_id: &str) -> String {
        format!("{}{classroom_id}/meta/1.0", self.classroom_topic_prefix)
    }

    /// True if `topic` is a classroom topic in this network's namespace.
    pub fn is_classroom_topic(&self, topic: &str) -> bool {
        topic.starts_with(&self.classroom_topic_prefix)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn active_protocols_derive_from_embedded_profile_without_unscoped_names() {
        let profile = embedded_preprod().expect("embedded profile is valid");
        let active = WireProtocols::active();
        assert_eq!(active.namespace, profile.protocol_namespace);

        let ns = &profile.protocol_namespace;
        assert_eq!(active.identify, format!("{ns}/id/1.0"));
        assert_eq!(active.kademlia.as_ref(), format!("{ns}/kad/1.0"));
        assert_eq!(
            active.private_review.as_ref(),
            format!("{ns}/private-review/1.0")
        );
        assert_eq!(active.vc_fetch.as_ref(), format!("{ns}/vc-fetch/1.0"));
        assert_eq!(active.sync.as_ref(), format!("{ns}/sync/1.0"));
        assert_eq!(active.guardian.as_ref(), format!("{ns}/guardian/1.0"));
        assert_eq!(active.graph_fetch.as_ref(), format!("{ns}/graph-fetch/1.0"));
        assert_eq!(
            active.username_reg.as_ref(),
            format!("{ns}/username-reg/1.0")
        );
        assert_eq!(
            active.profile_fetch.as_ref(),
            format!("{ns}/profile-fetch/1.0")
        );
        assert_eq!(
            active.classroom_message_topic("room-1"),
            format!("{ns}/classroom/room-1/1.0")
        );
        assert_eq!(
            active.classroom_meta_topic("room-1"),
            format!("{ns}/classroom/room-1/meta/1.0")
        );
        assert_eq!(
            active.content_discovery_seed,
            format!("{ns}/content-discovery/v1")
        );
        assert_eq!(
            active.sentinel_companion_alpn,
            format!("{ns}/sentinel-companion/1").into_bytes()
        );

        let all = active.all_topics();
        assert_eq!(all.len(), 16);
        for (kind, topic) in TopicKind::ALL.iter().zip(all.iter()) {
            assert_eq!(*topic, format!("{ns}/{}/1.0", kind.name()));
            assert_eq!(active.parse_topic(topic), Some(*kind));
            // Unscoped legacy topic must never match.
            assert_eq!(
                active.parse_topic(&format!("/alexandria/{}/1.0", kind.name())),
                None
            );
        }
    }

    #[test]
    fn distinct_networks_produce_completely_disjoint_wire_protocols() {
        let preprod = WireProtocols::active();
        let mainnet = WireProtocols::for_namespace("/alexandria/mainnet").unwrap();

        let collect = |p: &WireProtocols| -> HashSet<String> {
            let mut set: HashSet<String> = p.all_topics().into_iter().map(str::to_string).collect();
            set.insert(p.classroom_message_topic("cls"));
            set.insert(p.classroom_meta_topic("cls"));
            set.insert(p.identify.clone());
            set.insert(p.kademlia.as_ref().to_string());
            set.insert(p.private_review.as_ref().to_string());
            set.insert(p.vc_fetch.as_ref().to_string());
            set.insert(p.sync.as_ref().to_string());
            set.insert(p.guardian.as_ref().to_string());
            set.insert(p.graph_fetch.as_ref().to_string());
            set.insert(p.username_reg.as_ref().to_string());
            set.insert(p.content_peer.as_ref().to_string());
            set.insert(p.profile_fetch.as_ref().to_string());
            set.insert(p.content_discovery_seed.clone());
            set.insert(String::from_utf8(p.sentinel_companion_alpn.clone()).unwrap());
            set
        };

        let a = collect(preprod);
        let b = collect(&mainnet);
        assert_eq!(a.len(), 30);
        assert_eq!(b.len(), 30);
        assert!(
            a.is_disjoint(&b),
            "wire protocols overlapped across networks: {:?}",
            a.intersection(&b).collect::<Vec<_>>()
        );
        // Cross-namespace topic parsing rejects foreign topics.
        for topic in mainnet.all_topics() {
            assert_eq!(preprod.parse_topic(topic), None);
        }
        assert!(!preprod.is_classroom_topic(&mainnet.classroom_message_topic("cls")));
        assert!(!preprod.is_classroom_topic("/alexandria/classroom/cls/1.0"));
    }

    #[test]
    fn invalid_namespaces_are_rejected() {
        for bad in [
            "/alexandria/",
            "/alexandria/Preprod",
            "/other/preprod",
            "alexandria/preprod",
            "/alexandria/a/b",
        ] {
            assert!(WireProtocols::for_namespace(bad).is_err(), "{bad:?}");
        }
    }
}
