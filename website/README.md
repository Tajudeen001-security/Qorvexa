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
- `QORVEXA_PLAYGROUND_ENABLED=true`.
- `QORVEXA_FIREWALL_READY=true` only after Vercel Firewall rules for the execution endpoint have actually been enabled and verified.
- `UPSTASH_REDIS_REST_URL` and `UPSTASH_REDIS_REST_TOKEN` for the shared sliding-window rate limiter (20 requests per minute per hashed client IP). There is no separate rate-limit-ready flag; Redis failures reject execution.
- `QORVEXA_SANDBOX_IMAGE` must name the prepared Rust runner image; the endpoint checks that the image contains `cargo` and `rustc`.
- The Vercel project must have Vercel Sandbox enabled for its team.
- If the GitHub repository is private, configure a narrowly scoped read-only `GITHUB_TOKEN` for source checkout. Never expose it to the browser or pass it into the sandbox environment.

Do not set the activation flags until the team has configured shared rate limiting, verified firewall rules, sandbox entitlement, a reproducible Rust toolchain image, private-source access where required, and runtime verification. A successful Vercel static deployment alone does not mean code execution is live.

## Security boundaries and remaining work

Sandbox egress is denied. Each run is isolated in an ephemeral Firecracker microVM with a strict session timeout and one vCPU. The endpoint does not grant user programs credentials, network access, or persistent storage. The endpoint uses the configured shared per-IP rate limiter. Request concurrency quotas, WAF/firewall rules, monitoring and abuse controls must also be verified before public activation. Vercel plan quotas and Sandbox usage costs apply.

The default Vercel Sandbox image is not assumed to contain Rust. Toolchain availability is checked at runtime rather than silently falling back to browser-side interpretation. Build and pin a dedicated Rust runner image before enabling the public gateway.

## Design

Responsive dark interface, no external frontend framework. Google Fonts are optional; system fallbacks remain available.

## Building the Rust Sandbox image

The runner image definition is in `sandbox-runner/Dockerfile`. Build and push it to Vercel Container Registry (VCR) from the `website/` directory using a Vercel-linked local checkout:

```bash
cd website
vercel link
vercel vcr login docker
vercel vcr build docker sandbox-runner qorvexa-runner:stable --push
```

For the linked project, the expected VCR reference is `vcr.vercel.com/jagxs-projects/qorvexa-academy/qorvexa-runner:stable`. Set the Vercel project environment variable `QORVEXA_SANDBOX_IMAGE` to that image reference (prefer its immutable digest for production). Also set `GITHUB_TOKEN` to a narrowly scoped, read-only token with repository Contents read permission so the Sandbox can clone this private repository. Never expose either value to browser code.

The image is built with the Rust toolchain in advance; user programs execute later with sandbox egress denied. The endpoint deliberately returns HTTP 503 until the runner image, read-only GitHub token, shared rate limiter and Vercel Firewall protections are configured.

The gateway remains disabled until the sandbox image exists, the team has Sandbox entitlement, the repository can be checked out (public source or a narrowly scoped read-only `GITHUB_TOKEN`), and shared rate limiting plus Vercel Firewall rules are operational. The current endpoint does not claim those account-level prerequisites have been provisioned.

## Compiler verification

The source snapshot pinned by the current playground API is `d4024cb2f0056ad9735e8c2c3fc1a297a3e87b9d` (December 20, 2026). That snapshot was compiled and tested in a temporary Vercel Sandbox using Rust 1.100.1 and the system C build toolchain. It completed:
- `cargo test`: **215 passed, 0 failed**.
- `cargo build --release`: successful optimized build.
- `playground-stdin`: accepted a typed function program and returned JSON output `42`.
- `playground-run examples/hello.qvx`: returned the expected greeting and loop output.

These checks apply to the pinned December 20 snapshot only; they do not certify later changes on `main`. They were run directly in a temporary Vercel Sandbox; no GitHub Actions workflow was invoked. The temporary verification sandbox is not the production execution image. The production image still needs to be built and pushed to VCR, then configured with `QORVEXA_SANDBOX_IMAGE` before the API can be enabled.
