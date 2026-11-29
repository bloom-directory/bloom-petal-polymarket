petal::route_file!(spec: petal::store_dir_spec().caps(&["bloom:store"]), ctx_list: |ctx: &petal::Ctx| {
    let wallet = petal::wallet_param(ctx)?;
    let mut ids = crate::infra_parts::lists::store_ids(
        &format!("trade/{wallet}/drafts/"),
        "/order.json",
    );
    if !ids.is_empty() {
        ids.push("latest".to_string());
    }
    Ok(petal::dirs(ids))
});
