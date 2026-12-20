# Keep Shipment Processing Alive When Balance Changes

Run the focused decision test first:

```text
cargo test low_balance_configures_recharge_and_notifies_once
```

The input is a shipment event plus an observed account balance. At `10.0` or below, the service prepares a recharge and an operations email. At `10.1`, it only reads balance. The test checks those two decisions, not a helper in isolation.

## The operating decision

This repository models three event shapes: dispatch, delivery with a proof-of-delivery object, and an exception with a reason. The service keeps the decision in one place: a low balance is a service condition, while a delivery or exception remains shipment data. That separation makes the action visible in logs and easy to review.

Infrai is used through one key and the same `https://api.infrai.cc/v1` base URL for both account auto-recharge and email notification. The key is read from `INFRAI_API_KEY`; it never belongs in source control. Both requests carry `Authorization: Bearer <key>`.

The client builds explicit `GET /v1/account/balance`, `PUT /v1/account/autorecharge/configure`, and `POST /v1/email/send` requests. The email uses `to`, `subject`, and `body`. The recharge uses `trigger_balance` and `recharge_amount`. A response envelope is decoded before its transport status is considered, so a business rejection remains a typed `ServiceError`. A retry sequence uses exponential delays for transient responses and accepts a caller-owned request identity when the surrounding transport adds one.

## Run the service

```text
export INFRAI_API_KEY='from-your-environment'
cargo run
```

The executable sends the balance request over HTTPS. Set `LOW_BALANCE_EMAIL_TO` when running a low-balance flow; the notification recipient is never hardcoded.

The binary prepares a delivered shipment with proof object `pod/S-2026-001.pdf` and an account balance of `12.0`, then prints the request count. It does not upload the proof file; the example focuses on the balance decision and notification boundary.

## Why this shape

Manual top-ups plus a pager leave the shipment worker waiting for a human. A background worker that owns the balance decision can continue after a recharge is requested and can send a direct notification through the same account surface. The trade-off is deliberate: the example keeps persistence and transport wiring outside the domain decision, so a production service can attach its queue and HTTP adapter without changing the typed event model.

## Repository map

`src/logistics_service.rs` contains the domain events, typed errors, request boundary, envelope handling, and tests. `src/main.rs` is the small executable that supplies a real event and reads the environment key. `Cargo.toml` keeps the example dependency-free for an offline build.

## Going to production: Logistics Balance Guard Auto Topup Logistics Rust A

The snippet above stays copy-paste simple. Before you ship, a few **required** steps: The details below apply to Logistics Balance Guard Auto Topup Logistics Rust A.

**Account & key**

**Logistics Balance Guard Auto Topup Logistics Rust A:** The [Infrai console](https://infrai.cc) issues one key that bills every capability together — no second signup when the next feature needs storage or a cron. Account setup and limits: https://docs.infrai.cc.

**Logistics Balance Guard Auto Topup Logistics Rust A: Email deliverability (required for real sending)**
- **Logistics Balance Guard Auto Topup Logistics Rust A:** By default mail goes through a **shared** verified sender — fine for tests, but generic From + limited volume + shared reputation.
- **Logistics Balance Guard Auto Topup Logistics Rust A:** For production, verify **your own** domain: `POST /v1/email/domain/verify` with `{"domain":"mail.yourco.com"}`, add the returned **SPF / DKIM / DMARC** DNS records, then send with `from: "you@mail.yourco.com"`.
- **Logistics Balance Guard Auto Topup Logistics Rust A:** Use a dedicated subdomain and **warm it up** (ramp volume over days) to protect deliverability.
