//! One durable, recipient-bound destination. Reading does not consume it;
//! only the matching admitted profile may acknowledge successful navigation.
//!
//! Pending tap destinations are sealed to a profile-bound X-Wing hybrid
//! encapsulation key (`notification_open.pub`, 1,216 bytes) derived from the
//! profile's unlocked vault, so notifications received while the vault is
//! locked are protected by ML-KEM-768 + X25519.
use super::recipients;
use super::NotificationError;
use super::NotificationOpen;
use crate::crypto::{keystore::Keystore, seal};
use crate::profile::{ProfileId, ProfilePaths};
use crate::{profile::scope::ProfileLease, AppState};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::Mutex;
use x_wing::{DecapsulationKey, Decapsulator as _, KeyExport as _};
use zeroize::Zeroizing;

const PUBLIC_KEY: &str = "notification_open.pub";
const NOTIFICATION_OPEN_SEAL_DOMAIN: &[u8] = b"alexandria:seal:notification-open:v1";

fn secret(keystore: &Keystore, profile: &str) -> Result<DecapsulationKey, NotificationError> {
    let db_key = Zeroizing::new(keystore.derive_db_key());
    let mut bytes = Zeroizing::new([0u8; seal::XWING_DECAPSULATION_KEY_LEN]);
    hkdf::Hkdf::<Sha256>::new(Some(profile.as_bytes()), db_key.as_ref())
        .expand(b"alexandria-notification-open-xwing-v1", bytes.as_mut())
        .map_err(|_| NotificationError::KeyDerivation)?;
    Ok(DecapsulationKey::from(*bytes))
}

/// Publish only an X-Wing encapsulation key during the existing profile
/// startup. The decapsulation key remains derivable only from this profile's
/// unlocked vault.
pub(crate) fn prepare(paths: &ProfilePaths, keystore: &Keystore) -> Result<(), NotificationError> {
    let key = secret(keystore, paths.id.as_str())?;
    let temp = paths.root.join(format!("{PUBLIC_KEY}.tmp"));
    std::fs::write(&temp, key.encapsulation_key().to_bytes().as_slice())?;
    Ok(std::fs::rename(temp, paths.root.join(PUBLIC_KEY))?)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SealedOpen {
    routing: NotificationOpen,
    sealed_intent: Vec<u8>,
}

static FILE_LOCK: Mutex<()> = Mutex::new(());
const FILE: &str = "notification_open.json";
/// Version 3 seals pending intents with X-Wing (`AXW1`). Earlier files
/// (v2 classical X25519, camelCase v1, or unversioned plaintext) are rejected
/// or discarded unread.
const FORMAT_VERSION: u8 = 3;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenState {
    format_version: u8,
    pending: Option<SealedOpen>,
    consumed: Vec<String>,
}

impl Default for OpenState {
    fn default() -> Self {
        Self {
            format_version: FORMAT_VERSION,
            pending: None,
            consumed: Vec::new(),
        }
    }
}

fn routing_aad(routing: &NotificationOpen) -> Result<Vec<u8>, NotificationError> {
    Ok(serde_json::to_vec(routing)?)
}

fn load(state: &AppState) -> Result<OpenState, NotificationError> {
    match std::fs::read(state.app_data_dir.join(FILE)) {
        Ok(bytes) => {
            let value: serde_json::Value = serde_json::from_slice(&bytes)?;
            if value.get("format_version").is_none() {
                // Pre-launch data is incompatible. Do not preserve its
                // activity history or guess a locked vault key.
                std::fs::remove_file(state.app_data_dir.join(FILE))?;
                let _ = std::fs::remove_file(state.app_data_dir.join(format!("{FILE}.tmp")));
                return Ok(OpenState::default());
            }
            let version = value.get("format_version").and_then(|v| v.as_u64());
            if version != Some(u64::from(FORMAT_VERSION)) {
                return Err(NotificationError::UnsupportedOpenFormat);
            }
            let opens: OpenState = serde_json::from_value(value)?;
            Ok(opens)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(OpenState::default()),
        Err(e) => Err(e.into()),
    }
}

fn save(state: &AppState, opens: &OpenState) -> Result<(), NotificationError> {
    use std::io::Write;
    let path = state.app_data_dir.join(FILE);
    let tmp = state.app_data_dir.join(format!("{FILE}.tmp"));
    let mut file = std::fs::File::create(&tmp)?;
    file.write_all(&serde_json::to_vec(opens)?)?;
    file.sync_all()?;
    Ok(std::fs::rename(tmp, path)?)
}

fn valid_routing(state: &AppState, intent: &NotificationOpen) -> bool {
    recipients::valid_profile(state, &intent.profile_id, &intent.network_id)
        && intent.recipient.as_ref().is_none_or(|recipient| {
            recipients::resolve(state, recipient).is_some_and(|binding| {
                binding.profile_id == intent.profile_id && binding.network_id == intent.network_id
            })
        })
}

fn valid(state: &AppState, intent: &NotificationOpen) -> bool {
    valid_routing(state, intent)
        && intent.route.starts_with('/')
        && !intent.route.starts_with("//")
        && !intent.route.contains('\\')
        && !intent.route.chars().any(char::is_control)
}

pub fn hold(
    state: &AppState,
    mut intent: NotificationOpen,
) -> Result<Option<NotificationOpen>, NotificationError> {
    if !valid(state, &intent) {
        return Ok(None);
    }
    // The event contains random notification/recipient UUIDs. Retain only an
    // opaque digest for duplicate suppression, never event kinds or reference IDs.
    intent.id = hex::encode(Sha256::digest(intent.id.as_bytes()));
    let _guard = FILE_LOCK.lock()?;
    let mut opens = load(state)?;
    if opens.consumed.contains(&intent.id) {
        return Ok(None);
    }
    if opens
        .pending
        .as_ref()
        .is_some_and(|p| p.routing.id == intent.id)
    {
        return Ok(None);
    }
    let paths = state.profile_manager.paths_for(
        &ProfileId::parse(&intent.profile_id)
            .map_err(|e| NotificationError::Profile(e.to_string()))?,
    );
    let key_bytes = std::fs::read(paths.root.join(PUBLIC_KEY))?;
    let recipient_pk =
        seal::parse_encapsulation_key(&key_bytes).map_err(|_| NotificationError::InvalidKey)?;
    let mut routing = intent.clone();
    routing.route.clear();
    let aad = routing_aad(&routing)?;
    let plaintext = Zeroizing::new(serde_json::to_vec(&intent)?);
    let sealed_intent = seal::seal(
        &recipient_pk,
        NOTIFICATION_OPEN_SEAL_DOMAIN,
        &aad,
        &plaintext,
    )
    .map_err(|e| NotificationError::Crypto(e.to_string()))?;
    opens.pending = Some(SealedOpen {
        routing,
        sealed_intent,
    });
    save(state, &opens)?;
    Ok(Some(intent))
}

pub async fn pending(state: &AppState) -> Result<Option<NotificationOpen>, NotificationError> {
    let sealed = {
        let _guard = FILE_LOCK.lock()?;
        load(state)?.pending
    };
    let Some(sealed) = sealed else {
        return Ok(None);
    };
    if !valid_routing(state, &sealed.routing) {
        return Ok(None);
    }
    let Some(session) = state.profile_operations.session() else {
        return Ok(Some(sealed.routing));
    };
    let lease = state
        .profile_operations
        .admit(&session)
        .map_err(NotificationError::Profile)?;
    if state.active_id().as_ref().map(|p| p.as_str()) != Some(sealed.routing.profile_id.as_str()) {
        return Ok(Some(sealed.routing));
    }
    let keystore = state.keystore.lock().await;
    let private = secret(
        keystore.as_ref().ok_or(NotificationError::VaultLocked)?,
        &sealed.routing.profile_id,
    )?;
    let aad = routing_aad(&sealed.routing)?;
    let plaintext = Zeroizing::new(
        seal::open(
            &private,
            NOTIFICATION_OPEN_SEAL_DOMAIN,
            &aad,
            &sealed.sealed_intent,
        )
        .map_err(|e| NotificationError::Crypto(e.to_string()))?,
    );
    let intent: NotificationOpen = serde_json::from_slice(&plaintext)?;
    let mut routing = intent.clone();
    routing.route.clear();
    if routing != sealed.routing || !valid(state, &intent) {
        return Err(NotificationError::InvalidEnvelope);
    }
    lease
        .with_current(|| Ok(Some(intent)))
        .map_err(NotificationError::Profile)
}

pub fn consume(state: &AppState, lease: &ProfileLease, id: &str) -> Result<(), NotificationError> {
    lease
        .with_current(|| Ok(consume_current(state, id)))
        .map_err(NotificationError::Profile)?
}

/// [`consume`] while its lease is held current.
fn consume_current(state: &AppState, id: &str) -> Result<(), NotificationError> {
    let _guard = FILE_LOCK.lock()?;
    let mut opens = load(state)?;
    let Some(sealed) = &opens.pending else {
        return Ok(());
    };
    let intent = &sealed.routing;
    if intent.id != id {
        return Ok(());
    }
    if !valid_routing(state, intent)
        || state.active_id().as_ref().map(|p| p.as_str()) != Some(intent.profile_id.as_str())
    {
        return Err(NotificationError::OtherProfile);
    }
    opens.pending = None;
    opens.consumed.push(id.into());
    if opens.consumed.len() > 256 {
        opens.consumed.remove(0);
    }
    save(state, &opens)
}

/// Local banner extras are produced by this app; remote data cannot use this adapter.
pub fn local_tap(
    state: &AppState,
    extra: &serde_json::Map<String, serde_json::Value>,
) -> Result<Option<NotificationOpen>, NotificationError> {
    let text = |key: &str| extra.get(key).and_then(serde_json::Value::as_str);
    let (Some(profile), Some(network), Some(notification), Some(route)) = (
        text("profileId"),
        text("networkId"),
        text("notificationId"),
        text("route"),
    ) else {
        return Ok(None);
    };
    if !super::push::canonical_uuid(notification) {
        return Ok(None);
    }
    hold(
        state,
        NotificationOpen {
            id: format!("local:{profile}:{notification}"),
            profile_id: profile.into(),
            recipient: None,
            route: route.into(),
            network_id: network.into(),
        },
    )
}
