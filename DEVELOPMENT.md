# Polymarket Petal

Onboarding has two authority routes: write `onboard/<wallet>/<index>/begin`
to obtain CLOB credentials, then write `onboard/<wallet>/<index>/continue`
to deploy the deposit wallet. `continue` does not fund it: while the wallet
holds no pUSD it stops at stage `fund`. Fund it with
`fund/<wallet>/<index>/new`, then write `continue` again to approve.
`status.json` names the next action at every stage. With existing
credentials, `begin` acknowledges without another authentication signature.

This package implements the Polymarket Petal at `petals/polymarket/...` using the
`bloom:route@0.1.0` component ABI.

## Layout

- `petal-build.toml` pins the canonical Bloom Petal SDK and configures the
  canonical route builder.
- `route/files/` contains the route controllers. Each `*.rs` file maps to one
  Bloom route component and is compiled by the canonical `petal` CLI.
- `route/src/` contains Polymarket-specific domain code used by those route
  controllers: HTTP/store/signing infrastructure, onboarding, funding, trading,
  venue preferences, order construction, EIP-712, wallet calls, and typed DTOs.
- `scripts/build.sh` resolves the exact canonical builder revision and installs
  the complete generated route tree only after every component succeeds.

Directory endpoints use
`$index.rs`; `$list.rs` is intentionally unsupported because the Bloom Guest
world already has a separate `list` export.

## Runtime Boundaries

This petal owns the Polymarket behavior. It performs Polymarket HTTP calls
directly through the HTTP import, persists petal-owned state through the
private store import, uses signing intents for CLOB and relayer signatures,
reads mediated wallet/chain state through generic Bloom interfaces, and stages
funding through the generic EVM outbox. Funding sends the owner's pUSD to the
deposit wallet, or wraps the owner's USDC.e into pUSD there through Polymarket's
Collateral Onramp (1:1, no swap). Other tokens must be swapped to USDC.e first,
for example with the Enso Petal.

Per-account venue preferences are read at `settings/venue.toml` below the
selected account directory and stored in the Petal's own state. They are advisory application configuration only. The Petal
does not read or replace Broker/Signer-authoritative wallet policy, approval
budgets, or signing limits.

CLOB login uses `polymarket.clob_auth.v1`, a one-signature permission distinct
from exact wallet approvals. The matching Broker verifies the actual EIP-712
domain, selected owner, fixed wallet attestation, nonce zero and fresh timestamp
at signing. Polymarket's server timestamp can refresh after the owner approves.
An old pending login approval is replaced because the permission profile changed.
Install this package with the matching clear-signing Broker/Machine release;
older services cannot enforce this profile. API credentials can authorize
account API actions and are kept in the Petal's secret store. Orders and
deposit-wallet batches still need their own exact approvals.

The Petal is wallet-scoped and supports **numbered accounts**. `[wallet]` route
parameters are Bloom wallet ids, and the owner EOA is read from
`wallets/<wallet>/<account>/address.evm`. The retired wallet-root `address`,
`public_key`, and `addresses.json` leaves are never read. A missing address
leaf fails with an error that names the path.

It uses only the Petal route ABI and does not delegate to the legacy native
`polymarket/...` VFS handler.

Generated `petal/polymarket/**/*.wasm` files are ignored build output and should
not be committed.

Generate the route components with:

```sh
scripts/build.sh
```

Run tests with:

```sh
cargo test --manifest-path route/Cargo.toml
```

After changing `route/files/`, `route/src/`, or `petal-build.toml`, run both
commands before opening or updating a PR.

## Code rules

- Stay on `bloom:route@0.1.0`; do not add legacy or compat route artifacts.
- Take the WIT, SDK, and builder from `bloom-directory/petal` at the revision
  pinned in `route/Cargo.toml` and `petal-build.toml`. Do not copy them here.
- Do not commit `.wasm` files, `target/`, or generated `petal/polymarket/`
  output.

## Route/controller/module shape

- Treat `route/files/**/*.rs` as the route controllers. A route file should own
  the endpoint-level composition: route params, list/read/write selection, small
  response assembly, and any simple endpoint behavior.
- There is no service layer. Do not add `route/src/services/`, `route/src/app.rs`,
  or another catch-all module that centralizes route behavior under a new name.
- Keep simple business behavior in the route file: static hints, static child
  lists, one-off store keys, direct store reads, small JSON/text responses, and
  straightforward calls to Bloom host wrappers.
- Route-local facts belong in the route file. The exact backing store key for an
  endpoint, static read hint, static child list, and one-off
  `read_store(format!(...))` call should be visible in `route/files/**`, not
  hidden behind a shared helper whose name mirrors the route.
- Add a Rust module only when it contains substantial reusable logic or a clear
  domain boundary. Good module candidates are protocol code, typed DTOs, policy
  evaluation, trade/fund/onboarding workflows, relayer orchestration,
  HTTP/store/signing infrastructure, and other multi-step behavior reused by
  more than one route.
- Keep foundational Petal contract and SDK behavior in the canonical `petal`
  repository. This repository owns only Polymarket route and domain behavior.
- Route files should use `petal::route_file!`, `petal::Ctx`, `petal::param`,
  `petal::files`, `petal::dirs`, `petal::read_json_value`, and related generic
  framework helpers directly. Domain modules should use `petal::sdk` for Bloom
  host imports instead of WIT bindings directly.
- Keep Polymarket protocol/domain helpers in `route/src/polymarket/`: order
  construction, signing, typed API structs, wallet calls, EIP-712, and credential
  types.
- Avoid stringly typed dispatch. Do not add generic helpers like
  `read_trade(kind, file)`, `read_fund(file)`, `read_market(file)`, or facades
  that only pass route/file names into a central dispatcher.
- Do not add route-facing helpers that only format endpoint paths or wrap static
  responses. Avoid helpers such as `trade_draft_policy_check_key(wallet, id)`,
  `trade_post_hint()`, or `account_orders_json(wallet)` when the route can
  directly express the path, hint, or small response.
- Do not extract single-endpoint render helpers. If only
  `route/files/trade/[wallet]/drafts/[id]/plan.md.rs` needs a Markdown body,
  the `format!(...)` for that body belongs in that route file, not in
  `render_trade_plan(draft)`. Extract rendering only when multiple routes share
  the same non-trivial representation or the renderer is a domain formatter with
  independent tests.
- Do not pass arbitrary context labels such as `"trade plan"` through helper
  APIs. Error/context text should be owned by the function that creates the
  error.
- File names may appear at the storage/path boundary. Prefer inline route-local
  paths for one-off endpoint reads. Use named constants, typed enums, or
  key-builder helpers only for real shared invariants inside multi-step
  workflows, not to make route files thinner.
- Do not introduce route-param convenience wrappers unless they remove real
  duplication across complex controllers. Straightforward `petal::param(ctx,
  "...")` extraction in a route file is fine.
- A good boundary is: route controllers compose endpoint-specific behavior;
  focused modules implement reusable workflows or infrastructure; Polymarket
  modules implement protocol details. If a module starts looking like an index
  of route handlers, move that behavior back into the corresponding route files.

## Releases

Installable Petal archives are built and published by the reusable release
workflow in [`bloom-directory/petal`](https://github.com/bloom-directory/petal).
This repository owns only the thin tag-triggered caller in
`.github/workflows/release.yml`; it must pin that workflow to a full commit SHA.
The caller also passes that exact commit as `petal-tooling-ref`, so the workflow
implementation and the CLI that creates the package come from one reviewed
revision.

Release tags use Semantic Versioning with a `v` prefix. The first release that
publishes an installable archive is `v0.1.3`; the existing `v0.1.0` through
`v0.1.2` source tags remain unchanged. For a tag such as `v0.1.3`, the canonical
release files are:

- `polymarket-v0.1.3.petal.tar.gz`
- `SHA256SUMS`
- `petal-release.json`

The archive is platform-neutral: it contains WebAssembly route components and
Petal package metadata, not host-native executables. Bloom pins a release tag,
its resolved source commit, the asset filename, and its checksum; setup then
downloads and validates that immutable asset from this repository instead of
compiling the Petal locally.

To publish a release:

1. Ensure CI passes on `main` and choose the next Semantic Versioning tag.
2. Create the tag from the exact reviewed commit and push it.
3. Confirm the release workflow publishes all three files and that the source
   commit in `petal-release.json` matches the tagged commit.
4. Update Bloom's built-in Petal catalog in a separate reviewed change.

Do not retag or replace an existing release asset. Publish a new patch release
for packaging-only corrections.

## Account-scoped routes

Wallet features keep their root subtrees: `/petals/polymarket/{onboard,settings,account,positions,fund,trade,builder-keys,redeem,withdraw,revoke-approvals}/<wallet>/<index>/`. Obligations use `/petals/polymarket/obligations/<wallet>/<index>/status.json`.

`[wallet]` and adjacent `[index]` are explicit route captures. Bloom resolves them against the live core wallet projection and supplies trusted `bloom.wallet` and `bloom.account` context. Every numbered account, including 0, has a separate private store for account state. Nothing is shared between accounts through the package-global store. Legacy unnumbered settings and sessions are not carried into account 0. The core wallet tree remains `/wallets/<wallet>/<index>/`.


Before upgrading from routes without `[index]`, finish and reconcile pending operations using the installed build. Retain its package and private records until recovery is complete; do not delete them. A new route/package cannot inspect outbox entries staged by the old route/package. Core wallet custody and outbox entries remain intact. Modern numbered account stores are carried through signed package lineage; the legacy unnumbered store is not automatically imported.
Retain deposit-wallet onboarding identity, credentials, funding and relayer receipts, and trade records from the installed build until pending funds and positions have been reconciled. Externally funded deposit wallets and venue orders survive local route upgrades; use the old build to inspect their identity and recovery state.
