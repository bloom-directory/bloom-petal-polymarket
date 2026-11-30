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
    let creds = match load_creds(wallet) {
        Ok(creds) => creds,
        Err(petal::DispatchResponse::Error { code: -3, message }) if !legacy_eoa => {
            let balance = fundable_deposit_wallet_from_status(&status)
                .map_or_else(|| predict_deposit_wallet(owner), Ok)
                .and_then(|deposit| {
                    read_chain_erc20_balance(crate::polymarket::eip712::PUSD, deposit)
                        .map(|balance| (deposit, balance))
                });
            return match balance {
                Ok((deposit, pusd_balance)) => petal::read_json_value(
                    &crate::account_views::unonboarded_buying_power_json(
                        wallet,
                        account.number(),
                        deposit,
                        pusd_balance,
                        next_required_action,
                    ),
                ),
                Err(petal::DispatchResponse::Error { message: why, .. }) => {
                    error(-3, format!("{message}; pUSD balance unknown: {why}"))
                }
                Err(resp) => resp,
            };
        }
        Err(resp) => return resp,
    };
    let balance_allowance = match clob_l2_get_json(
        owner,
        &creds,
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
    let has_balance = raw_balance.is_some_and(|balance| !balance.is_zero());
    let human = raw_balance
        .and_then(|balance| u64::try_from(balance).ok())
        .map(crate::polymarket::order::format_micro);
    let tradeable = status
        .get("tradeable")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let can_trade_now = !legacy_eoa && tradeable && has_balance;
    let deposit_wallet = fundable_deposit_wallet_from_status(&status)
        .map(|addr| serde_json::Value::String(addr.to_checksum(None)))
        .unwrap_or(serde_json::Value::Null);
    petal::read_json_value(&serde_json::json!({
        "wallet": wallet,
        "onboarded": true,
        "deposit_wallet": deposit_wallet,
        "spendable": {
            "asset": "pUSD",
            "raw": balance_allowance.get("balance").cloned().unwrap_or(serde_json::Value::Null),
            "human": human,
            "source": "clob_balance_allowance",
            "clob_balance_allowance": balance_allowance,
        },
        "can_trade_now": can_trade_now,
        "credentials_read_only": legacy_eoa,
        "funding_needed": !has_balance,
        "next_required_action": next_required_action,
        "funding_options_ref": format!("account/{wallet}/{}/funding_options.json", account.number()),
    }))

});
