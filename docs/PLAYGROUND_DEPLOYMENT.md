# Hosted Qorvexa Playground Deployment

The public execution endpoint is deliberately fail-closed. Do not enable it until every prerequisite below is complete and verified.

## Already connected

- The Vercel project has an Upstash Redis database on the free plan in `eu-west-1`.
- `UPSTASH_REDIS_REST_URL` and `UPSTASH_REDIS_REST_TOKEN` are stored in the Vercel project as encrypted/sensitive environment variables for Production, Preview, and Development.
- `website/api/execute.js` applies a shared sliding-window limit of 20 requests per minute per hashed client IP. If the Redis service is unavailable, the request is rejected; there is no in-memory fallback.
- Each execution uses a fresh Vercel Sandbox with `networkPolicy: "deny-all"` and a 45-second execution timeout.

## Remaining prerequisites

1. **Build and push the custom VCR runner image** from an authenticated, Docker-capable environment:

   ```sh
   cd website
   vercel link
   vercel vcr login docker
   vercel vcr build docker sandbox-runner qorvexa-runner:stable --push
   ```

   Configure `QORVEXA_SANDBOX_IMAGE` in the Vercel project to the resulting image reference. Prefer an immutable digest instead of a mutable tag for production.

2. **Add a read-only GitHub token.** Create a fine-grained token restricted to `Tajudeen001-security/Qorvexa` with repository Contents: Read-only. Store it in Vercel as sensitive `GITHUB_TOKEN`. Never commit or paste the token into source code or chat. The gateway uses it only to clone the pinned source revision into the isolated sandbox.

3. **Configure Vercel Firewall protections.** Reconnect the Vercel integration with a team-owner/admin account that has Firewall access. Apply a rate limit and bot/abuse protections to `POST /api/execute` (in addition to the shared Redis limiter), then verify the active firewall configuration. The current integration returned an authorization/not-found response for the Firewall configuration endpoint, so this repository cannot truthfully mark that prerequisite complete.

4. **Verify the deployment gates.** Only after the image, token, and active Firewall rules are confirmed, set `QORVEXA_FIREWALL_READY=true`. Test the endpoint in Preview first. Set `QORVEXA_PLAYGROUND_ENABLED=true` only after those tests pass and production monitoring is ready.

## Fail-closed behavior

The endpoint returns HTTP 503 when the playground feature flag, Firewall readiness, Redis credentials, runner image, or GitHub token is missing. Rate-limit exhaustion returns HTTP 429 with `Retry-After`. Redis errors never allow execution. The runner is pinned to a tested source commit and cannot access the network while executing user programs.

Do not use a local process, shared interpreter, WebAssembly/browser execution, or a long-lived sandbox as a substitute for the isolated per-request worker. The compiler's local CLI and this hosted execution gateway are separate trust boundaries.
