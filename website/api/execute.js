import { Sandbox } from "@vercel/sandbox";
import { Ratelimit } from "@upstash/ratelimit";
import { Redis } from "@upstash/redis";
import { createHash } from "node:crypto";

const MAX_SOURCE_BYTES = 256 * 1024;
const EXECUTION_TIMEOUT_MS = 45_000;
const PINNED_REVISION = "7be54411d016787b99be05b4a2a12b45401c638a";

function reply(res, status, payload, headers = {}) {
  res.statusCode = status;
  res.setHeader("Content-Type", "application/json; charset=utf-8");
  res.setHeader("Cache-Control", "no-store, max-age=0");
  res.setHeader("X-Content-Type-Options", "nosniff");
  for (const [name, value] of Object.entries(headers)) res.setHeader(name, String(value));
  res.end(JSON.stringify(payload));
}

function clientIdentifier(req) {
  const direct = req.headers["x-real-ip"];
  const forwarded = req.headers["x-forwarded-for"];
  const ip = (typeof direct === "string" && direct.trim())
    ? direct.trim()
    : (typeof forwarded === "string" ? forwarded.split(",")[0].trim() : "");
  if (!ip) return null;
  return createHash("sha256").update(ip).digest("hex");
}

let limiterInstance;
function getLimiter() {
  if (!process.env.UPSTASH_REDIS_REST_URL || !process.env.UPSTASH_REDIS_REST_TOKEN) {
    throw new Error("Shared Upstash rate limiter credentials are not configured.");
  }
  if (!limiterInstance) {
    limiterInstance = new Ratelimit({
      redis: Redis.fromEnv(),
      limiter: Ratelimit.slidingWindow(20, "1 m"),
      analytics: true,
      prefix: "qorvexa:playground:execute"
    });
  }
  return limiterInstance;
}

export default async function handler(req, res) {
  if (req.method !== "POST") {
    res.setHeader("Allow", "POST");
    return reply(res, 405, { success: false, phase: "http", error: "Use POST for playground execution." });
  }

  if (process.env.QORVEXA_PLAYGROUND_ENABLED !== "true") {
    return reply(res, 503, {
      success: false,
      phase: "gateway",
      error: "The isolated Qorvexa execution gateway is not enabled yet."
    });
  }

  const body = req.body;
  if (!body || typeof body !== "object" || Array.isArray(body) || typeof body.source !== "string") {
    return reply(res, 400, { success: false, phase: "input", error: "Send JSON with a string source field." });
  }

  const sourceBytes = Buffer.byteLength(body.source, "utf8");
  if (sourceBytes === 0) {
    return reply(res, 400, { success: false, phase: "input", error: "Source cannot be empty." });
  }
  if (sourceBytes > MAX_SOURCE_BYTES) {
    return reply(res, 413, { success: false, phase: "input", error: "Source exceeds the 256 KiB limit." });
  }

  // The endpoint stays closed until platform firewall protections are enabled.
  if (process.env.QORVEXA_FIREWALL_READY !== "true") {
    return reply(res, 503, {
      success: false,
      phase: "gateway",
      error: "Execution is paused until Vercel Firewall protections are configured."
    });
  }

  const identifier = clientIdentifier(req);
  if (!identifier) {
    return reply(res, 503, { success: false, phase: "gateway", error: "A trusted client network identifier is unavailable." });
  }

  let rate;
  try {
    rate = await getLimiter().limit(identifier);
  } catch {
    return reply(res, 503, { success: false, phase: "gateway", error: "The shared rate limiter is unavailable; execution is fail-closed." });
  }
  const rateHeaders = {
    "X-RateLimit-Limit": rate.limit,
    "X-RateLimit-Remaining": rate.remaining,
    "X-RateLimit-Reset": rate.reset
  };
  if (!rate.success) {
    const retryAfter = Math.max(1, Math.ceil((rate.reset - Date.now()) / 1000));
    return reply(res, 429, { success: false, phase: "rate_limit", error: "Playground request limit reached. Try again shortly." }, { ...rateHeaders, "Retry-After": retryAfter });
  }

  const sandboxImage = process.env.QORVEXA_SANDBOX_IMAGE;
  if (!sandboxImage) {
    return reply(res, 503, {
      success: false,
      phase: "gateway",
      error: "The pinned Qorvexa Rust runner image has not been configured."
    }, rateHeaders);
  }

  if (!process.env.GITHUB_TOKEN) {
    return reply(res, 503, {
      success: false,
      phase: "gateway",
      error: "A read-only GitHub token is required to clone the private Qorvexa source into the isolated runner."
    }, rateHeaders);
  }

  let sandbox;
  try {
    const gitSource = {
      type: "git",
      url: "https://github.com/Tajudeen001-security/Qorvexa",
      depth: 1,
      revision: PINNED_REVISION,
      username: "x-access-token",
      password: process.env.GITHUB_TOKEN
    };

    sandbox = await Sandbox.create({
      image: sandboxImage,
      source: gitSource,
      resources: { vcpus: 1 },
      timeout: EXECUTION_TIMEOUT_MS,
      persistent: false,
      networkPolicy: "deny-all"
    });

    await sandbox.writeFiles([
      { path: "playground-request.qvx", content: Buffer.from(body.source, "utf8") }
    ]);

    const version = await sandbox.runCommand({
      cmd: "bash",
      args: ["-lc", "command -v cargo >/dev/null 2>&1 && cargo --version && rustc --version"],
    });
    if (version.exitCode !== 0) {
      return reply(res, 503, {
        success: false,
        phase: "gateway",
        error: "The isolated runner image does not contain the pinned Rust toolchain yet."
      }, rateHeaders);
    }

    const execution = await sandbox.runCommand({
      cmd: "bash",
      args: [
        "-lc",
        "cargo run --offline --quiet --manifest-path Cargo.toml -- playground-stdin < playground-request.qvx"
      ]
    });

    const stdout = (await execution.stdout()).trim();
    if (!stdout || stdout.length > 128 * 1024) {
      return reply(res, 502, {
        success: false,
        phase: "gateway",
        error: "The isolated runner returned an invalid or oversized response."
      }, rateHeaders);
    }

    let result;
    try {
      result = JSON.parse(stdout);
    } catch {
      return reply(res, 502, {
        success: false,
        phase: "gateway",
        error: "The isolated runner did not return valid JSON."
      }, rateHeaders);
    }

    if (typeof result.success !== "boolean" || typeof result.phase !== "string" || !Array.isArray(result.output)) {
      return reply(res, 502, {
        success: false,
        phase: "gateway",
        error: "The isolated runner response did not match the Qorvexa result contract."
      }, rateHeaders);
    }

    return reply(res, result.success ? 200 : 422, result, rateHeaders);
  } catch (error) {
    const message = String(error?.message || error);
    const timedOut = /timeout|timed out/i.test(message);
    return reply(res, timedOut ? 504 : 503, {
      success: false,
      phase: "gateway",
      error: timedOut
        ? "Execution exceeded the isolated runner time limit."
        : "The isolated runner could not be started. Check the sandbox project entitlement and source access."
    }, rateHeaders);
  } finally {
    if (sandbox) {
      try { await sandbox.stop(); } catch { /* Best-effort cleanup after every run. */ }
    }
  }
}

export const config = { maxDuration: 60, bodyParser: { sizeLimit: "300kb" } };
