petal::route_file!(spec: petal::account_read_spec().caps(&["bloom:http", "bloom:store", "bloom:chain", "bloom:vfs.read"]), read: |ctx: &petal::Ctx| {
    let wallet = match petal::wallet_param(ctx) { Ok(value) => value, Err(resp) => return resp };
    let account = match petal::wallet_account(ctx) { Ok(value) => value, Err(resp) => return resp };
    use crate::prelude::*;

    let legacy_eoa = match crate::relayer_config::load_relayer_config() {
        Ok(config) => config.legacy_eoa_mode,
        Err(resp) => return resp,
    };
    let (owner, status) = match crate::account_views::wallet_status(wallet, &account) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let approval_pending = match crate::approval::pending_approval_selector(&crate::onboarding::approval_key(wallet)) {
        Ok(selector) => selector.is_some(),
        Err(resp) => return resp,
    };
    let next_required_action = crate::account_views::next_required_action(
        &status,
        wallet,
        account.number(),
        approval_pending,
        crate::onboarding::login_retry_after_ms(wallet),
    );
    let stage = status
        .get("stage")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("not_started");
    let onboarded = legacy_eoa || stage == "complete";
    let creds = match crate::infra_parts::credentials::try_load_creds(wallet) {
        Ok(creds) => creds,
        Err(resp) => return resp,
    };
    if legacy_eoa && creds.is_none() {
        return error(
            -3,
            format!(
                "wallet '{wallet}' is not onboarded; begin onboarding for the selected account first"
            ),
        );
    }
    let deposit_wallet = fundable_deposit_wallet_from_status(&status);
    let (raw_balance, spendable) = if onboarded && let Some(creds) = creds.as_ref() {
        let balance_allowance = match clob_l2_get_json(
            owner,
            creds,
            "/balance-allowance",
            &[
                ("asset_type", "COLLATERAL"),
                ("signature_type", if legacy_eoa { "0" } else { "3" }),
            ],
        ) {
            Ok(value) => value,
            Err(resp) => return resp,
        };
        let raw_balance = balance_allowance.get("balance").and_then(parse_json_u256);
        let human = raw_balance
            .and_then(|balance| u64::try_from(balance).ok())
            .map(crate::polymarket::order::format_micro);
        (
            raw_balance,
            serde_json::json!({
                "asset": "pUSD",
                "raw": balance_allowance.get("balance").cloned().unwrap_or(serde_json::Value::Null),
                "human": human,
                "source": "clob_balance_allowance",
                "clob_balance_allowance": balance_allowance,
            }),
        )
    } else {
        let target = match deposit_wallet.map_or_else(|| predict_deposit_wallet(owner), Ok) {
            Ok(addr) => addr,
            Err(petal::DispatchResponse::Error { message: why, .. }) => {
                return error(-3, format!("wallet '{wallet}' is not onboarded; pUSD balance unknown: {why}"));
            }
            Err(resp) => return resp,
        };
        let pusd_balance = match read_chain_erc20_balance(crate::polymarket::eip712::PUSD, target) {
            Ok(balance) => balance,
            Err(petal::DispatchResponse::Error { message: why, .. }) => {
                return error(-3, format!("wallet '{wallet}' is not onboarded; pUSD balance unknown: {why}"));
            }
            Err(resp) => return resp,
        };
        let human = u64::try_from(pusd_balance)
            .ok()
            .map(crate::polymarket::order::format_micro);
        (
            Some(pusd_balance),
            serde_json::json!({
                "asset": "pUSD",
                "raw": pusd_balance.to_string(),
                "human": human,
                "source": "onchain_deposit_wallet",
            }),
        )
    };
    let has_balance = raw_balance.is_some_and(|balance| !balance.is_zero());
    let tradeable = status
        .get("tradeable")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let can_trade_now = !legacy_eoa && onboarded && tradeable && has_balance;
    let deposit_wallet_json = deposit_wallet
        .map(|addr| serde_json::Value::String(addr.to_checksum(None)))
        .unwrap_or(serde_json::Value::Null);
    petal::read_json_value(&serde_json::json!({
        "wallet": wallet,
        "onboarded": onboarded,
        "deposit_wallet": deposit_wallet_json,
        "spendable": spendable,
        "can_trade_now": can_trade_now,
        "credentials_read_only": legacy_eoa,
        "funding_needed": !has_balance,
        "next_required_action": next_required_action,
        "funding_options_ref": format!("account/{wallet}/{}/funding_options.json", account.number()),
    }))

});
