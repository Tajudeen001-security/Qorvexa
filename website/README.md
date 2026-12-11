# Qorvexa Academy & Playground

This is the public learning and experimentation website for Qorvexa.

## Deployment

The Vercel project root is `website/`. The static pages are served from this directory, and `api/execute.js` is a Node.js Vercel Function. The function uses `@vercel/sandbox` to create a fresh Firecracker microVM for each execution request.

## Execution gateway

The browser submits JSON `{ "source": "..." }` to `POST /api/execute`. The gateway:
- Accepts UTF-8 source text up to 256 KiB.
- Pins the source checkout to a known Qorvexa commit.
- Creates a fresh, non-persistent Vercel Sandbox with one vCPU, a 45-second session timeout and `networkPolicy: "deny-all"`.
- Checks for the Rust toolchain, writes the submitted source to a dedicated file, and invokes `qorvexa playground-stdin`.
- Validates the worker's JSON response, returns compiler/runtime diagnostics, and stops the sandbox in a `finally` block.

The worker command runs the actual Qorvexa lexer, parser, semantic checker, type checker and interpreter. A fresh sandbox is created for every request; no user program shares a persistent interpreter.

## Fail-closed activation

The endpoint intentionally returns HTTP 503 unless all of these deployment settings are explicitly configured:
- `QORVEXA_PLAYGROUND_ENABLED=true`
- `QORVEXA_PLAYGROUND_RATE_LIMIT_READY=true` only after a shared rate limiter and Vercel Firewall protections have actually been configured.
- The Vercel project must have Vercel Sandbox enabled for its team.
- The sandbox image must contain `cargo` and `rustc`. The endpoint checks this and refuses execution if either is absent.
- If the GitHub repository is private, configure a narrowly scoped read-only `GITHUB_TOKEN` for source checkout. Never expose it to the browser or pass it into the sandbox environment.

Do not set the activation flags until the team has configured shared rate limiting, firewall rules, sandbox entitlement, a reproducible Rust toolchain image, and runtime verification. A successful Vercel static deployment alone does not mean code execution is live.

## Security boundaries and remaining work

Sandbox egress is denied. Each run is isolated in an ephemeral Firecracker microVM with a strict session timeout and one vCPU. The endpoint does not grant user programs credentials, network access, or persistent storage. The platform still needs a shared per-IP rate limiter, request concurrency quotas, WAF rules, monitoring and abuse controls before public activation. Vercel plan quotas and Sandbox usage costs apply.

The default Vercel Sandbox image is not assumed to contain Rust. Toolchain availability is checked at runtime rather than silently falling back to browser-side interpretation. Build and pin a dedicated Rust runner image before enabling the public gateway.

## Design

Responsive dark interface, no external frontend framework. Google Fonts are optional; system fallbacks remain available.
