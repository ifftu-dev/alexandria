// SPDX-License-Identifier: AGPL-3.0-or-later
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SharingAuthority {
    RecipientOnly,
    HiringPanel,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GrantTerms {
    pub days: u16,
    pub authority: SharingAuthority,
}

impl GrantTerms {
    // The opaque ID is covered by the existing holder signature and stays
    // fixed across narrowing, snapshot refresh and revocation.
    pub fn grant_id(
        &self,
        request_id: &str,
        purpose: &str,
        created: i64,
    ) -> Result<String, String> {
        if !(1..=365).contains(&self.days) {
            return Err("invalid grant duration".into());
        }
        let expiry = created
            .checked_add(i64::from(self.days) * 86400)
            .ok_or("invalid grant expiry")?;
        let payload = serde_json::to_vec(&(
            "alexandria-grant-terms/1",
            request_id,
            purpose,
            self.days,
            &self.authority,
            expiry,
        ))
        .map_err(|e| e.to_string())?;
        Ok(format!(
            "agt1-{expiry}-{}",
            hex::encode(Sha256::digest(payload))
        ))
    }
}

pub fn expiry(id: &str) -> Option<i64> {
    id.strip_prefix("agt1-")
        .and_then(|v| v.split_once('-'))
        .and_then(|(s, _)| s.parse::<i64>().ok())
}

pub fn expired(id: &str, now: i64) -> bool {
    expiry(id).is_some_and(|until| now >= until)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_grant_has_a_fixed_expiry() {
        let mut terms = GrantTerms {
            days: 1,
            authority: SharingAuthority::HiringPanel,
        };
        let id = terms.grant_id("req", "Purpose", 100).unwrap();
        assert!(!expired(&id, 86499));
        assert!(expired(&id, 86500));
        assert!(!expired("legacy", 86500));
        terms.authority = SharingAuthority::RecipientOnly;
        assert_ne!(terms.grant_id("req", "Purpose", 100).unwrap(), id);
        terms.days = 366;
        assert!(terms.grant_id("req", "Purpose", 100).is_err());
    }
}
