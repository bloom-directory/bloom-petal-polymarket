# Polymarket Petal

All paths are under `petals/polymarket/`. Replace `<w>/<i>` with your wallet and account index (e.g. `main/0`).

## 1. Check account and balance

- `account/<w>/<i>/buying_power.json` — spendable `pUSD` balance (before onboarding, checks the factory-resolved deposit wallet on chain when RPC is reachable), `onboarded`, `can_trade_now`, `funding_needed`, and `next_required_action`.
- `account/<w>/<i>/status.json` — onboarding stage and deposit wallet address.

## 2. Onboard or fund (follow `next_required_action`)

1. If `onboarded` is false, write `begin` to `onboard/<w>/<i>/begin` — creates CLOB credentials (one owner approval).
2. Write `continue` to `onboard/<w>/<i>/continue` — deploys the deposit wallet and sets approvals.
   - If the deposit wallet already holds `pUSD`, onboarding finishes without funding.
   - If `funding_needed` is true or `onboard/<w>/<i>/status.json` stops at stage `fund`, write `fund/<w>/<i>/new` (wraps USDC.e or sends pUSD), confirm it, then write `onboard/<w>/<i>/continue` again.

## 3. Inspect a market

- `search/<query>` — find market slugs.
- `markets/<slug>/market.json`, `book.json`, `prices.json` — outcomes, tick size, and live bids/asks.

## 4. Place a trade

1. Draft by writing JSON to `trade/<w>/<i>/new`:
   - Immediate buy (FAK, fills up to `max_price`):
     `{"slug":"<slug>","outcome":"Yes","side":"buy","amount":"50","max_price":"0.80"}`
   - Resting limit order (GTC):
     `{"slug":"<slug>","outcome":"Yes","side":"buy","amount":"50","limit_price":"0.55","order_type":"GTC"}`
   - `amount` is `pUSD` to spend (buy) or shares to sell (sell), as a JSON string.
2. Revalidate: write `{"revalidate":true}` to `trade/<w>/<i>/drafts/latest/revalidate` (`latest` is an alias for the newest draft id).
3. Post: write `{"post":true}` to `trade/<w>/<i>/drafts/latest/post` (asks owner to sign, then posts to the CLOB).
4. Inspect result: `trade/<w>/<i>/drafts/latest/plan.md`, `trade/<w>/<i>/receipts/`, or `positions/<w>/<i>/positions.json`.
