# Polymarket Petal

All paths are under `petals/polymarket/`. Replace `<w>/<i>` with your wallet and account index (e.g. `main/0`).

## 1. Check account and balance

- `account/<w>/<i>/buying_power.json` — spendable `pUSD`, `onboarded` (true once onboarding completes), `can_trade_now`, `funding_needed`, and `next_required_action` (the path to write next, or null). Before onboarding completes, it reads the deposit wallet's `pUSD` on chain.
- `account/<w>/<i>/status.json` — onboarding stage and deposit wallet. Send funds to that address only when its `fundable` is true.

## 2. Onboard or fund (follow `next_required_action`)

`begin` and `continue` each ask the owner to approve; write the same path again to wait for approval and finish the step.

1. Write `begin` to `onboard/<w>/<i>/begin` — creates CLOB credentials.
2. Write `continue` to `onboard/<w>/<i>/continue` — deploys the deposit wallet and sets approvals. It stops at stage `fund` while the deposit wallet holds no `pUSD`.
3. To fund, write `{"target_pusd":"10","max_spend":"10"}` to `fund/<w>/<i>/new` (`target_pusd` is the deposit wallet's target total, not the amount to add; wraps USDC.e or sends pUSD). `ls fund/<w>/<i>/` shows its `<id>`.
4. Write `y` to `fund/<w>/<i>/<id>/confirm` again and again until `fund/<w>/<i>/<id>/status.json` has `"status": "complete"`. Each write does one step. When `status` is `approval_required`, the owner's approval link is in `/wallets/<w>/<i>/chains/polygon/outbox/pending/<outbox id>/approval_challenge.json` (the last of `outbox_ids`). Confirm through this Petal, not through that outbox entry.
5. Write `continue` again.

## 3. Inspect a market

- `search/<query>` — find market slugs.
- `markets/<slug>/market.json`, `book.json`, `prices.json` — outcomes, tick size, and live bids/asks.

## 4. Place a trade

1. Draft by writing JSON to `trade/<w>/<i>/new`:
   - Immediate buy (FAK, fills up to `max_price`):
     `{"slug":"<slug>","outcome":"Yes","side":"buy","amount":"50","max_price":"0.80"}`
   - Resting limit order (GTC):
     `{"slug":"<slug>","outcome":"Yes","side":"buy","amount":"50","limit_price":"0.55","order_type":"GTC"}`
   - `amount` is `pUSD` to spend before fees on buy (leave room for `fee_cap`) or shares to sell, as a JSON string.
2. Read `trade/<w>/<i>/drafts/latest/plan.md`. Its title names the draft `<id>`; show the plan to the owner.
3. Revalidate: write `{"revalidate":true}` to `trade/<w>/<i>/drafts/<id>/revalidate`.
4. Post: write `{"post":true}` to `trade/<w>/<i>/drafts/<id>/post` (asks the owner to sign, then posts to the CLOB). Writes refuse `latest`.
5. Inspect the result: `trade/<w>/<i>/drafts/<id>/plan.md`, `trade/<w>/<i>/receipts/`, or `positions/<w>/<i>/positions.json`.
6. Cancel a resting order: write `{"cancel":true}` to `trade/<w>/<i>/receipts/<id>/cancel`.

Withdraw, redeem and revoke-approvals routes are listed in `meta/route-contract.json`.
