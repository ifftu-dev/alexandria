//! Plutus cost models extracted from chain protocol parameters.
//!
//! Both `script_data_hash` (`blake2b-256(redeemers || datums || language_views)`)
//! and local UPLC evaluation MUST use the active epoch's cost models from
//! `/epochs/latest/parameters` (`cost_models_raw`) rather than a hard-coded
//! array, so hard-fork updates take effect without shipping a new build.

use pallas_primitives::conway::CostModels;
use thiserror::Error;

use super::types::ProtocolParameters;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum CostModelError {
    #[error("protocol parameters are missing cost_models_raw")]
    MissingCostModels,
    #[error("protocol parameters are missing the {0} cost model")]
    MissingLanguage(&'static str),
}

/// Extract all available Plutus cost models from chain protocol parameters.
pub fn from_protocol_params(params: &ProtocolParameters) -> Result<CostModels, CostModelError> {
    let raw = params
        .cost_models_raw
        .as_ref()
        .ok_or(CostModelError::MissingCostModels)?;
    if raw.plutus_v1.is_none() && raw.plutus_v2.is_none() && raw.plutus_v3.is_none() {
        return Err(CostModelError::MissingCostModels);
    }
    Ok(CostModels {
        plutus_v1: raw.plutus_v1.clone(),
        plutus_v2: raw.plutus_v2.clone(),
        plutus_v3: raw.plutus_v3.clone(),
    })
}

/// Extract the canonical PlutusV3 cost-model vector from chain protocol
/// parameters (used for `language_view` / `script_data_hash`).
pub fn plutus_v3(params: &ProtocolParameters) -> Result<&[i64], CostModelError> {
    let raw = params
        .cost_models_raw
        .as_ref()
        .ok_or(CostModelError::MissingCostModels)?;
    let model = raw
        .plutus_v3
        .as_deref()
        .filter(|m| !m.is_empty())
        .ok_or(CostModelError::MissingLanguage("PlutusV3"))?;
    Ok(model)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cardano::types::ProtocolCostModels;

    fn empty_params() -> ProtocolParameters {
        ProtocolParameters {
            min_fee_a: 44,
            min_fee_b: 155_381,
            max_tx_size: 16_384,
            coins_per_utxo_size: Some("4310".into()),
            coins_per_utxo_word: None,
            key_deposit: None,
            protocol_major_ver: None,
            max_tx_ex_mem: None,
            max_tx_ex_steps: None,
            cost_models_raw: None,
        }
    }

    #[test]
    fn missing_cost_models_returns_error() {
        let params = empty_params();
        assert_eq!(
            from_protocol_params(&params),
            Err(CostModelError::MissingCostModels)
        );
        assert_eq!(plutus_v3(&params), Err(CostModelError::MissingCostModels));
    }

    #[test]
    fn missing_plutus_v3_returns_error() {
        let mut params = empty_params();
        params.cost_models_raw = Some(ProtocolCostModels {
            plutus_v1: Some(vec![1, 2, 3]),
            plutus_v2: None,
            plutus_v3: None,
        });
        assert!(from_protocol_params(&params).is_ok());
        assert_eq!(
            plutus_v3(&params),
            Err(CostModelError::MissingLanguage("PlutusV3"))
        );
    }

    #[test]
    fn recorded_protocol_params_contain_plutus_v3_model() {
        let json = include_str!("../../tests/fixtures/chain/epochs-latest-parameters.json");
        let params: ProtocolParameters = serde_json::from_str(json).unwrap();
        let v3 = plutus_v3(&params).unwrap();
        assert_eq!(v3.len(), 350);
        let all = from_protocol_params(&params).unwrap();
        assert!(all.plutus_v1.is_some());
        assert!(all.plutus_v2.is_some());
        assert_eq!(all.plutus_v3.as_deref(), Some(v3));
    }
}
