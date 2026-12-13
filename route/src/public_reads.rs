use crate::prelude::*;

use crate::polymarket::{Market, Result};
use alloy::primitives::Address;
use petal::sdk::DispatchResponse;
pub fn market_by_slug(slug: &str) -> Result<Market, DispatchResponse> {
    get_json(&format!(
        "{}/markets/slug/{slug}",
        crate::runtime_config::gamma_url()
    ))
}

pub fn position_user(
    segment: &str,
    account: &petal::WalletAccount,
) -> Result<String, DispatchResponse> {
    if (segment.starts_with("0x") || segment.starts_with("0X"))
        && let Ok(address) = segment.parse::<Address>()
    {
        return Ok(address.to_checksum(None));
    }
    wallet_address(account).map(|address| address.to_checksum(None))
}

fn pick_fields(
    obj: &serde_json::Map<String, serde_json::Value>,
    keys: &[&str],
) -> serde_json::Map<String, serde_json::Value> {
    let mut out = serde_json::Map::new();
    for &key in keys {
        if let Some(val) = obj.get(key)
            && !val.is_null()
        {
            out.insert(key.to_owned(), val.clone());
        }
    }
    out
}

/// Strip verbose Gamma API metadata (descriptions, images, tags, series) from
/// `/public-search` so agents can read search results in one command without truncation.
pub fn compact_search_response(value: serde_json::Value) -> serde_json::Value {
    const EVENT_KEYS: &[&str] = &["title", "slug", "active", "closed", "endDate"];
    const MARKET_KEYS: &[&str] = &[
        "question",
        "slug",
        "outcomes",
        "outcomePrices",
        "active",
        "closed",
        "endDate",
        "liquidity",
        "volume",
        "bestBid",
        "bestAsk",
    ];
    let Some(events) = value.get("events").and_then(serde_json::Value::as_array) else {
        return value;
    };
    let compact_events: Vec<serde_json::Value> = events
        .iter()
        .filter_map(|event| {
            let obj = event.as_object()?;
            let mut out = pick_fields(obj, EVENT_KEYS);
            if let Some(markets) = obj.get("markets").and_then(serde_json::Value::as_array) {
                let compact_markets: Vec<serde_json::Value> = markets
                    .iter()
                    .filter_map(|m| {
                        m.as_object()
                            .map(|mo| serde_json::Value::Object(pick_fields(mo, MARKET_KEYS)))
                    })
                    .collect();
                out.insert(
                    "markets".to_owned(),
                    serde_json::Value::Array(compact_markets),
                );
            }
            Some(serde_json::Value::Object(out))
        })
        .collect();
    let mut root = serde_json::Map::new();
    root.insert(
        "events".to_owned(),
        serde_json::Value::Array(compact_events),
    );
    if let Some(pagination) = value.get("pagination") {
        root.insert("pagination".to_owned(), pagination.clone());
    }
    serde_json::Value::Object(root)
}
