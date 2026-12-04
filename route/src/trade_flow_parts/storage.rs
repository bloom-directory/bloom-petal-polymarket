use crate::prelude::*;

use crate::polymarket::{Result, validate_wallet_name};
use petal::sdk::DispatchResponse;

fn is_valid_draft_id(id: &str) -> bool {
    is_safe_segment(id) && !id.contains('/') && !id.contains('\\') && !id.contains("..")
}

pub fn resolve_draft_id_from_ids(id: &str, ids: &[String]) -> Result<String, DispatchResponse> {
    if id == "latest" {
        return ids
            .iter()
            .filter_map(|candidate| candidate.parse::<u64>().ok().map(|n| (n, candidate)))
            .max_by_key(|(n, _)| *n)
            .map(|(_, candidate)| candidate.clone())
            .ok_or_else(|| error(-1, "draft not found"));
    }
    if !is_valid_draft_id(id) {
        return Err(error(-3, "invalid draft id"));
    }
    Ok(id.to_string())
}

/// Writes name the draft the owner reviewed; `latest` can move to another draft.
pub fn draft_id_for_write(id: &str) -> Result<&str, DispatchResponse> {
    if id == "latest" {
        return Err(error(
            -3,
            "write to the draft's id, not latest; drafts/latest/plan.md names it",
        ));
    }
    if !is_valid_draft_id(id) {
        return Err(error(-3, "invalid draft id"));
    }
    Ok(id)
}

pub fn resolve_draft_id(wallet: &str, id: &str) -> Result<String, DispatchResponse> {
    if let Err(e) = validate_wallet_name(wallet) {
        return Err(error(-3, e.to_string()));
    }
    if id == "latest" {
        let ids = store_ids(&format!("trade/{wallet}/drafts/"), "/order.json");
        return resolve_draft_id_from_ids(id, &ids);
    }
    resolve_draft_id_from_ids(id, &[])
}

pub fn load_trade_draft(wallet: &str, id: &str) -> Result<StoreTradeDraft, DispatchResponse> {
    let resolved = resolve_draft_id(wallet, id)?;
    let Some(bytes) = store_get(&format!("trade/{wallet}/drafts/{resolved}/order.json")) else {
        return Err(error(-1, "draft not found"));
    };
    let draft: StoreTradeDraft =
        serde_json::from_slice(&bytes).map_err(|e| error(-4, format!("corrupt draft: {e}")))?;
    if draft.wallet != wallet || draft.id != resolved {
        return Err(error(-4, "draft identity mismatch"));
    }
    Ok(draft)
}
