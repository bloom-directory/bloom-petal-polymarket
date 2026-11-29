petal::route_file!(spec: petal::store_read_spec(), read: |ctx: &petal::Ctx| {
    let wallet = match petal::wallet_param(ctx) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let id = match petal::param(ctx, "id") {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let id = match crate::trade_flow_parts::storage::resolve_draft_id(wallet, id) {
        Ok(resolved) => resolved,
        Err(resp) => return resp,
    };
    crate::infra_parts::store::read_store(&format!("trade/{wallet}/drafts/{id}/review_intent.json"))
});
