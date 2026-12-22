use alloy::primitives::{Address, B256, Signature};
use serde::{Deserialize, Serialize};

use crate::prelude::*;
use petal::sdk::{DispatchResponse, HostStatus, SdkError, SignBatchOutcome};

/// Every Polymarket payload is an EIP-712 digest the owner's EVM key signs.
const SUITE: petal::CryptoSuite = petal::CryptoSuite::Secp256k1Keccak256Recoverable;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PreparedSigning {
    pub operation: String,
    pub intent: String,
    pub owner: String,
    pub signing_hash: String,
    pub signing_preimage_hex: String,
    pub preimage: serde_json::Value,
}

impl PreparedSigning {
    pub fn new(
        operation: impl Into<String>,
        intent: impl Into<String>,
        owner: Address,
        signing_preimage: Vec<u8>,
        signing_hash: B256,
        preimage: serde_json::Value,
    ) -> Self {
        Self {
            operation: operation.into(),
            intent: intent.into(),
            owner: owner.to_checksum(None),
            signing_hash: format!("{signing_hash:#x}"),
            signing_preimage_hex: hex::encode(signing_preimage),
            preimage,
        }
    }

    pub fn hash(&self) -> Result<B256, DispatchResponse> {
        self.signing_hash
            .parse()
            .map_err(|err| error(-4, format!("corrupt prepared signing hash: {err}")))
    }

    pub fn signing_preimage(&self) -> Result<Vec<u8>, DispatchResponse> {
        let preimage = hex::decode(&self.signing_preimage_hex)
            .map_err(|err| error(-4, format!("corrupt prepared signing preimage: {err}")))?;
        if preimage.is_empty() || alloy::primitives::keccak256(&preimage) != self.hash()? {
            return Err(error(
                -4,
                "prepared payload does not match its claimed signing hash",
            ));
        }
        Ok(preimage)
    }

    fn owner(&self) -> Result<Address, DispatchResponse> {
        self.owner
            .parse()
            .map_err(|err| error(-4, format!("corrupt prepared owner: {err}")))
    }

    pub(crate) fn digest(&self) -> Result<String, DispatchResponse> {
        serde_json::to_vec(self)
            .map(|bytes| blake3_hex(&bytes))
            .map_err(|err| error(-4, format!("encode prepared signing: {err}")))
    }
}

/// Operation classes Broker reviews by rebuilding the signed payload itself.
///
/// `validate_petal_profile` in bloom-broker (landed in #103) refuses a claim
/// carrying any declared debit, destination or fee on these classes:
/// "Polymarket exact review derives its facts from signed fields, not
/// financial claim overrides". There, Broker's own rebuild is what the owner
/// is shown, so a claim that also declared value would be a second and
/// unverified source that could disagree with it.
///
/// Every class this Petal signs under is currently on that list, so declaring
/// effects would make every signature refused rather than merely unreviewed.
/// The cost is that the trading fee stays undeclared — it is the one thing the
/// signed order does not carry, so Broker's rebuild cannot see it either, and
/// nothing bounds it. Declaring it needs either a class off that list or a
/// Broker that cross-checks a claim against its rebuild instead of refusing
/// it outright.
const BROKER_REVIEWED_CLASSES: [&str; 3] = [
    "polymarket.order.poly1271",
    "polymarket.relayer_batch",
    "polymarket.onboard",
];

/// The effects a claim may declare for `operation_class`.
fn declarable_effects<'a>(
    operation_class: &str,
    effects: &'a petal::ClaimEffects,
    fallback: &'a petal::ClaimEffects,
) -> &'a petal::ClaimEffects {
    if BROKER_REVIEWED_CLASSES.contains(&operation_class) {
        return fallback;
    }
    effects
}

fn sign_prepared_items(
    ctx: &petal::Ctx,
    prepared: &[&PreparedSigning],
    operation_class: &str,
    effects: &petal::ClaimEffects,
    approval_key: &str,
    selector: petal::SignSelector,
) -> Result<Vec<Signature>, DispatchResponse> {
    let selector_label = selector_label(&selector);
    let request = batch_sign_request(ctx, prepared, operation_class, effects, selector.clone())?;
    match petal::sdk::sign_payload_batch(&request) {
        Ok(SignBatchOutcome::Signatures(signatures)) if signatures.len() == prepared.len() => {
            // alloy checks the length and recovery byte; only signatures that
            // recover to the prepared owner are returned.
            let signatures = signatures
                .iter()
                .zip(prepared)
                .map(|(signature, item)| {
                    let signature = Signature::from_raw(signature)
                        .map_err(|err| error(-4, format!("host signature: {err}")))?;
                    if signature
                        .recover_address_from_prehash(&item.hash()?)
                        .map_err(|err| error(-4, format!("recover host signature: {err}")))?
                        != item.owner()?
                    {
                        return Err(error(
                            -4,
                            "host batch signature does not match prepared owner",
                        ));
                    }
                    Ok(signature)
                })
                .collect::<Result<Vec<_>, DispatchResponse>>()?;
            let _ = petal::sdk::store_del(approval_key);
            Ok(signatures)
        }
        Ok(SignBatchOutcome::Signatures(_)) => Err(error(
            -4,
            "payload batch returned the wrong signature count",
        )),
        Ok(SignBatchOutcome::ApprovalPending {
            action_id,
            expires_ms,
        }) => {
            let artifact = serde_json::json!({
                "action_id": action_id,
                "status_path": format!("/petal-signing-requests/{action_id}.json"),
                "expires_ms": expires_ms,
                "retry_state": "approval_required",
                "next": "Check status_path for the owner approval link and status, then retry the exact write.",
                "operation": "signing_batch",
                "selector": selector_label,
                "request_count": prepared.len(),
            });
            match store_put_json(approval_key, &artifact, false) {
                DispatchResponse::Write => Err(error(
                    -3,
                    format!(
                        "approval required for action {}",
                        artifact["action_id"].as_str().unwrap_or_default(),
                    ),
                )),
                response => Err(response),
            }
        }
        Err(SdkError::Host(HostStatus::Denied)) => Err(signing_denied(&selector)),
        Err(err) => Err(sdk_error_with_context("sign prepared batch", err)),
    }
}

/// The batch request Bloom signs for `prepared`.
fn batch_sign_request(
    ctx: &petal::Ctx,
    prepared: &[&PreparedSigning],
    operation_class: &str,
    effects: &petal::ClaimEffects,
    selector: petal::SignSelector,
) -> Result<petal::PayloadBatchSignRequest, DispatchResponse> {
    if prepared.is_empty() {
        return Err(error(-3, "prepared signing batch is empty"));
    }
    let payloads = prepared
        .iter()
        .map(|item| {
            Ok(petal::PayloadSignItem {
                preimage: item.signing_preimage()?,
                claimed_hash: item.hash()?.into(),
            })
        })
        .collect::<Result<Vec<_>, DispatchResponse>>()?;
    let prepared_bytes = serde_json::to_vec(prepared)
        .map_err(|err| error(-4, format!("encode signing batch: {err}")))?;
    // The derived nonce depends only on the route, class and payloads, and the
    // action is the persisted prepared record, so a retry presents the same
    // claim and the owner's approval still matches it.
    let nothing = petal::ClaimEffects::moves_nothing();
    let claim = petal::petal_use_claim(
        ctx,
        operation_class,
        SUITE,
        &payloads,
        declarable_effects(operation_class, effects, &nothing),
        petal::ClaimNonce::Derived,
    )?;
    let account = petal::wallet_account(ctx)?;
    // No approval hint: for either selector Bloom derives the request id
    // itself, finds the approval by it, and refuses a hint that differs. A
    // stored action id can differ, after a package upgrade or when it named a
    // wallet policy update, so sending one would block every retry.
    let mut request = claim.batch_request(&account, selector);
    request.action = Some(prepared_bytes);
    Ok(request)
}

/// Refusals the agent must read go out as -3: Bloom drops the message of -2.
fn signing_denied(selector: &petal::SignSelector) -> DispatchResponse {
    error(
        -3,
        match selector {
            petal::SignSelector::Exact => {
                "signing denied: the owner may have rejected the ceremony, the wallet policy may not allow this Petal, or the Broker may be unavailable"
            }
            // A single-use approval is consumed when it signs. If the step
            // after signing failed, the retry reaches the host with the
            // same consumed approval until it expires.
            petal::SignSelector::Reusable => {
                "signing denied: the owner may have rejected the ceremony, the Broker may be unavailable, or an earlier attempt signed but failed afterwards and its single-use approval is spent (wait up to 5 minutes, then retry the exact write)"
            }
        },
    )
}

fn selector_label(selector: &petal::SignSelector) -> &'static str {
    match selector {
        petal::SignSelector::Exact => "exact",
        petal::SignSelector::Reusable => "reusable",
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct ApprovalArtifact {
    action_id: String,
    expires_ms: u64,
    retry_state: String,
    operation: String,
    /// Absent on artifacts written before the selector was recorded; those
    /// were always exact.
    #[serde(default)]
    selector: Option<String>,
}

impl ApprovalArtifact {
    fn selector_label(&self) -> &str {
        self.selector.as_deref().unwrap_or("exact")
    }
}

/// Which kind of owner approval, if any, a stored approval artifact is waiting
/// on: `Some("exact")`, `Some("reusable")`, `Some("unreadable")` for an
/// artifact that no longer parses, or `None` when nothing is pending.
pub fn pending_approval_selector(key: &str) -> Result<Option<String>, DispatchResponse> {
    let bytes = match petal::sdk::store_get(key, MAX_STORE_BYTES) {
        Ok(bytes) => bytes,
        Err(SdkError::Host(HostStatus::NotFound)) => return Ok(None),
        Err(error) => return Err(sdk_error(error)),
    };
    Ok(pending_selector(&bytes, now_millis() as u64))
}

fn pending_selector(bytes: &[u8], now_ms: u64) -> Option<String> {
    match serde_json::from_slice::<ApprovalArtifact>(bytes) {
        Ok(existing) if existing.expires_ms <= now_ms => None,
        Ok(existing) => Some(existing.selector_label().to_string()),
        Err(_) => Some("unreadable".to_string()),
    }
}

pub fn store_prepared_signing(
    key: &str,
    prepared: &PreparedSigning,
) -> Result<String, DispatchResponse> {
    let digest = prepared.digest()?;
    match store_put_json(key, prepared, false) {
        DispatchResponse::Write => Ok(digest),
        response => Err(response),
    }
}

pub fn load_prepared_signing(key: &str) -> Result<Option<PreparedSigning>, DispatchResponse> {
    let bytes = match petal::sdk::store_get(key, MAX_STORE_BYTES) {
        Ok(bytes) => bytes,
        Err(SdkError::Host(HostStatus::NotFound)) => return Ok(None),
        Err(error) => return Err(sdk_error(error)),
    };
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|err| error(-4, format!("corrupt prepared signing artifact: {err}")))
}

pub fn store_review_intent(
    key: &str,
    review_intent: &serde_json::Value,
) -> Result<String, DispatchResponse> {
    let bytes = serde_json::to_vec(review_intent)
        .map_err(|err| error(-4, format!("encode review intent: {err}")))?;
    petal::sdk::store_put(key, &bytes, false).map_err(sdk_error)?;
    Ok(blake3_hex(&bytes))
}

pub fn verify_review_intent(key: &str, expected_hash: &str) -> Result<(), DispatchResponse> {
    let bytes = petal::sdk::store_get(key, MAX_STORE_BYTES)
        .map_err(|error| sdk_error_with_context("read review intent", error))?;
    if blake3_hex(&bytes) != expected_hash {
        return Err(error(
            -4,
            "review intent does not match the prepared operation",
        ));
    }
    Ok(())
}

/// Sign one prepared payload under an owner approval bound to its exact bytes.
/// `effects` is what the payload moves, declared in its Petal use claim; it
/// must be fixed by what the prepared record pins (its bytes, or the final
/// review whose hash it carries) so a retry declares the same.
pub fn sign_prepared(
    ctx: &petal::Ctx,
    prepared: &PreparedSigning,
    effects: &petal::ClaimEffects,
    approval_key: &str,
) -> Result<Signature, DispatchResponse> {
    sign_prepared_items(
        ctx,
        &[prepared],
        &prepared.intent,
        effects,
        approval_key,
        petal::SignSelector::Exact,
    )?
    .into_iter()
    .next()
    .ok_or_else(|| error(-4, "payload batch returned no signature"))
}

/// Sign one prepared payload under a single-use owner approval that is not
/// bound to its bytes. Use this only for payloads carrying a short-lived venue
/// field (such as a server timestamp) that must be rebuilt after the owner
/// approves; the approval stays bound to this Petal, route, wallet, operation
/// class and signature count. Every rebuild must declare the same `effects`.
pub fn sign_prepared_reusable(
    ctx: &petal::Ctx,
    prepared: &PreparedSigning,
    effects: &petal::ClaimEffects,
    approval_key: &str,
) -> Result<Signature, DispatchResponse> {
    sign_prepared_items(
        ctx,
        &[prepared],
        &prepared.intent,
        effects,
        approval_key,
        petal::SignSelector::Reusable,
    )?
    .into_iter()
    .next()
    .ok_or_else(|| error(-4, "payload batch returned no signature"))
}

#[cfg(test)]
mod tests {
    struct Onboard;
    impl petal::RouteIdentity for Onboard {
        const PATH: &'static str = "onboard/[wallet]/[index]";
        const CANONICAL_PATH: &'static str = "onboard/[wallet]/[index]";
        const PARAMS: &'static [(&'static str, usize)] = &[("wallet", 1), ("index", 2)];
    }

    /// Bloom finds the owner approval by the request id it derives and refuses
    /// a hint that differs, as a stored action id would after a package
    /// upgrade. So under either selector a retry names no hint and rebuilds
    /// the request the owner approved.
    #[test]
    fn a_retry_names_no_approval_hint() {
        let ctx = petal::testing::RouteCtx::new("onboard/main/0")
            .account("main", 0)
            .bind::<Onboard>();
        let preimage = b"clob auth".to_vec();
        let prepared = super::PreparedSigning::new(
            "clob_auth",
            "polymarket.clob_auth.v1",
            alloy::primitives::Address::ZERO,
            preimage.clone(),
            alloy::primitives::keccak256(&preimage),
            serde_json::json!({}),
        );
        let effects = petal::ClaimEffects::moves_nothing();
        for selector in [petal::SignSelector::Exact, petal::SignSelector::Reusable] {
            let build = || {
                super::batch_sign_request(
                    &ctx,
                    &[&prepared],
                    &prepared.intent,
                    &effects,
                    selector.clone(),
                )
                .unwrap()
            };
            let first = build();
            assert_eq!(first.approval_hint, None);
            assert_eq!(first, build());
        }
    }

    /// Every class this Petal signs under is one Broker rebuilds, so a claim
    /// that declared value would be refused outright rather than merely
    /// unreviewed. If a class is ever added off that list, its effects must
    /// still reach the host — that is where the fee declaration goes back.
    #[test]
    fn effects_are_withheld_only_from_classes_broker_rebuilds() {
        let effects = petal::ClaimEffects::moves_value()
            .debit(&crate::polymarket::claim::pusd_asset("polygon"), "1");
        let nothing = petal::ClaimEffects::moves_nothing();

        for class in super::BROKER_REVIEWED_CLASSES {
            assert_eq!(
                super::declarable_effects(class, &effects, &nothing),
                &nothing,
                "{class} refuses a declaring claim"
            );
        }
        // Anything off that list keeps its effects.
        assert_eq!(
            super::declarable_effects("polymarket.clob_auth.v1", &effects, &nothing),
            &effects
        );
    }

    use super::*;

    #[test]
    fn prepared_digest_binds_preimage() {
        let signing_preimage = vec![1, 2, 3];
        let signing_hash = alloy::primitives::keccak256(&signing_preimage);
        let first = PreparedSigning::new(
            "order",
            "polymarket.order.poly1271",
            Address::ZERO,
            signing_preimage.clone(),
            signing_hash,
            serde_json::json!({"amount": "1"}),
        );
        let second = PreparedSigning::new(
            "order",
            "polymarket.order.poly1271",
            Address::ZERO,
            signing_preimage,
            signing_hash,
            serde_json::json!({"amount": "2"}),
        );
        assert_ne!(first.digest().unwrap(), second.digest().unwrap());
    }

    #[test]
    fn approval_artifact_without_selector_reads_as_exact() {
        let legacy: ApprovalArtifact = serde_json::from_value(serde_json::json!({
            "action_id": "a",
            "expires_ms": 1,
            "prepared_artifact_digest": "d",
            "retry_state": "approval_required",
            "operation": "signing_batch",
        }))
        .unwrap();
        assert_eq!(legacy.selector_label(), "exact");
        let reusable: ApprovalArtifact = serde_json::from_value(serde_json::json!({
            "action_id": "a",
            "expires_ms": 1,
            "prepared_artifact_digest": "d",
            "retry_state": "approval_required",
            "operation": "signing_batch",
            "selector": "reusable",
        }))
        .unwrap();
        assert_eq!(reusable.selector_label(), "reusable");
    }

    #[test]
    fn pending_selector_ignores_expired_artifacts() {
        let artifact = |expires_ms: u64| {
            serde_json::to_vec(&serde_json::json!({
                "action_id": "a",
                "expires_ms": expires_ms,
                "prepared_artifact_digest": "d",
                "retry_state": "approval_required",
                "operation": "signing_batch",
                "selector": "reusable",
            }))
            .unwrap()
        };
        assert_eq!(
            pending_selector(&artifact(2_000), 1_000).as_deref(),
            Some("reusable")
        );
        assert_eq!(pending_selector(&artifact(1_000), 1_000), None);
        assert_eq!(pending_selector(b"{", 1_000).as_deref(), Some("unreadable"));
    }

    #[test]
    fn signing_denials_reach_the_agent() {
        for selector in [petal::SignSelector::Exact, petal::SignSelector::Reusable] {
            let DispatchResponse::Error { code, message } = signing_denied(&selector) else {
                panic!("denial must be an error");
            };
            assert_eq!(code, -3, "-2 messages are dropped by Bloom");
            assert!(message.starts_with("signing denied"));
        }
        let DispatchResponse::Error { message, .. } =
            signing_denied(&petal::SignSelector::Reusable)
        else {
            unreachable!()
        };
        assert!(message.contains("wait up to 5 minutes"));
    }
}
