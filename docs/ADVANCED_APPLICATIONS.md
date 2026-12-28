# Building advanced applications with Qorvexa

**Status: experimental framework capability guide.** This guide separates implemented compiler/runtime features from host integration work still required for a production social platform, AI application or realtime product.

Qorvexa is being developed as a language and framework—not a thin syntax wrapper around a JavaScript framework. A Qorvexa project can own its application declarations, typed models, component source, state/events, server handlers and shared business rules. The compiler then emits the selected target. A browser build still contains generated browser assets; those are target output, not the source language.

## 1. UI capabilities added to the framework

The declarative component parser, platform-neutral UI tree, semantic render frame, browser adapter and CPU raster renderer now include:

| Area | Implemented primitives |
|---|---|
| Layout | `surface`, `row`, `column`, `overlay`, `card`, `grid`, `scroll` |
| Content | `text`, `image`, `badge`, `avatar`, `divider`, `link`, `progress` |
| Interaction | `button`, `text_input`, `checkbox`, typed state bindings and click/input/change/submit handlers |
| Forms | required, length and other field validation metadata |
| Accessibility | semantic roles, labels, focusable controls and render-frame accessibility nodes |

The grid currently uses a deterministic two-column layout in the platform-neutral layout engine; the browser adapter uses responsive CSS auto-fit columns. Card and scroll have first-party browser styles. These are useful primitives for dashboards, admin tools, chat panes, profile pages and feed cards. The browser adapter now also exposes a keyed, fixed-height virtual-list controller for large collections. This is still not a complete component system: slots, reusable component properties, variable-height/native virtual-list integration, runtime collection bindings in `.qvx` source, rich text editing, animation timelines and production-grade browser integration tests remain to be implemented.

## 2. Reusable component contracts

The public Rust library now exports the reactive state and ui_library modules. The standard component catalogue includes typed prop/default/slot contracts for:

- Social products: QxAvatar, QxBadge, QxTabs, QxFeedCard.
- Messaging: QxChatMessage, QxMessageComposer.
- Application shells: QxSidebar, QxTopBar, QxStatCard, QxDataTable.
- AI workspaces: QxModelSelector, QxPromptComposer, QxToolCallCard, QxCodeBlock.

These definitions validate property names and types, apply defaults and validate named slots. They let platform adapters and application frameworks share component contracts. They are not yet a complete visual renderer or a component-invocation syntax in .qvx source. The rich primitive components described above are the ones currently parsed and emitted by the experimental browser/raster pipeline. A component catalogue entry must not be mistaken for a working native/browser widget until a renderer and tests are added.

## 3. Social application example

The repository includes [`examples/social_feed.qvx`](../examples/social_feed.qvx) and a [multi-route social platform project](../examples/social-platform/README.md). The project declares five page routes (Feed, Explore, Messages, Profile and Settings) plus separate API handler declarations. The feed component demonstrates search state, post cards, avatars, verification badges, like state, comments, responsive statistic cards and profile links.

The UI source is a starting point for a social product, not a working social network. A real social platform still needs authenticated users, authorization policies, durable post/comment/reaction storage, media upload, cursor pagination, abuse reporting, moderation, notification delivery, realtime transport and an API deployment adapter. The visual sample does not persist the like or comment to a server.

Run the component check with:

```sh
qorvexa ui-check examples/social_feed.qvx
qorvexa ui-manifest examples/social_feed.qvx
```

## 4. AI application contracts

The new `src/ai.rs` module provides a provider-neutral AI boundary:

- Chat messages with explicit system, user and assistant roles.
- Model selection through an explicit allowlist.
- Tool declarations with structured JSON schemas.
- Optional structured-response schema.
- Output-token, prompt-byte, response-byte and schema-size limits.
- Provider adapter trait for hosted or local model runtimes.
- Tool calls are returned as data. The client does **not** execute tools automatically.
- Returned tool calls must belong to the requested tool list and configured policy.
- Optional incremental streaming returns request-bound text chunks and enforces cumulative output-byte and token budgets; providers that do not implement streaming fail explicitly.

A host implements `QxAiProvider` to connect an approved model endpoint. The provider implementation is responsible for HTTPS/TLS, API credentials from a secret store, request deadlines, cancellation, provider retries, streaming and model-specific wire formats. No hosted model provider or model weights are bundled with Qorvexa yet.

Minimal adapter shape:

```rust
use qorvexa::ai::{QxAiProvider, QxAiRequest, QxAiResponse, QxAiError};
use qorvexa::network::QxFuture;

struct ApprovedModelHost {
    // Keep credentials in the host's secret manager.
}

impl QxAiProvider for ApprovedModelHost {
    fn complete<'a>(
        &'a self,
        request: QxAiRequest,
    ) -> QxFuture<'a, Result<QxAiResponse, QxAiError>> {
        Box::pin(async move {
            // Convert the validated request to your selected provider API.
            // Enforce TLS, timeout, cancellation and output limits here.
            let _ = request;
            Err(QxAiError("connect a real provider adapter here".into()))
        })
    }
}
```

This example intentionally returns an error. It is an adapter contract, not a functioning model connection. See [`examples/ai_workspace.qvx`](../examples/ai_workspace.qvx) for the Qorvexa-authored UI side of an AI workspace. The page is a visual example and does not perform inference.

A production AI app still needs provider adapters, stream transport, tool permission grants, per-user quotas, audit logs, prompt-injection defenses, data-retention rules, evaluations and safe handling of untrusted model output.

## 5. Realtime application contracts

The new `src/realtime.rs` module defines event and transport contracts for use cases such as feeds, chat, presence, collaboration and background notifications:

- Explicit topic-prefix allowlists; no topics are permitted by default.
- Bounded topic names, event names, payload sizes and receive batches.
- Event IDs and cursors for resumable reads.
- Verification that a received event belongs to the requested topic.
- Host-provided transport for publish and receive operations.

A concrete WebSocket, server-sent-events or broker adapter is **not** included yet. The host must provide authentication, TLS, reconnect policy, heartbeat, ordering and delivery guarantees, backpressure and cancellation. Do not describe the interface as live chat until an adapter has been connected and tested.

## 6. Data, backend and deployment boundaries

Qorvexa already contains storage-neutral data model and migration APIs, PostgreSQL sync/async adapter foundations, HTTP request/response and server contracts, named route parameters, and a local project server. For example, a route declared as `GET /users/:user_id` exposes the captured segment through `request.params.user_id`. Exact static routes take precedence, parameter names are validated, and ambiguous parameterized patterns are rejected. Captured path values remain percent-encoded. Those foundations are not equivalent to a complete social-platform backend.

For production, the project still needs a deployed server/worker adapter, authentication and authorization, tenant isolation, rate limits, abuse controls, durable schema migrations, file storage, database pooling/observability, secrets, backups and integration tests. Cloudflare Pages currently publishes static files; it does not automatically run `.qvx` backend handlers as serverless functions. The local `qorvexa project-serve` workflow is a development server, not a production serverless adapter.

## 7. Capability matrix

| Capability | Current status |
|---|---|
| Qorvexa language compiler, interpreter, IR, package graph | Implemented subset; experimental |
| Declarative UI and typed component state | Implemented subset; experimental |
| Rich UI primitives and raster/browser render output | Added; experimental |
| Static web project build | Working experimental target |
| Shared application routes, named path parameters and handler declarations | Implemented vertical slice; path-parameter tests added |
| Local HTTP project server | Experimental |
| PostgreSQL adapters and model/migration contracts | Implemented foundations; validate for each workload |
| AI request/policy/provider interface | Contract and tests added; provider not bundled |
| Realtime event/policy/transport interface | Contract and tests added; concrete transport not bundled |
| Browser keyed virtual lists | Fixed-height, keyed DOM windowing and collection update API; experimental |
| OAuth, passkeys, full identity/session runtime | Not complete |
| Production WebSocket/SSE adapter | Not complete |
| Serverless/edge deployment of `.qvx` handlers | Not complete |
| Android/iOS native application compiler and packaging | Planned; native FFI foundations are not a complete target |
| Windows/macOS/Linux desktop compiler | Planned |

## 8. Engineering rule for a production claim

A feature is not supported just because the syntax parses or its UI appears in a screenshot. Each capability must pass compiler tests, adapter contract tests, integration tests against the real provider/database/transport, security review, representative load tests and deploy-and-rollback checks. Until then, label it experimental or a contract.

The aim is to make Qorvexa capable of building complex products through a consistent language and extensible framework. The next engineering priorities are reusable component composition, compiler-level data-driven collection bindings, route-aware UI navigation, streaming AI output, concrete realtime transport adapters, production identity, a deployable backend target, and native platform backends.


### Collection composition

The declarative UI DSL also supports bounded compile-time collection expansion with `repeat(["First post", "Second post"]) as post { card { text(post) } }`. The compiler expands each item into a normal typed UI subtree, so repeated cards participate in the same HTML and semantic UI pipelines. This first version accepts up to 100 string items and expands them at compile time; runtime API-backed collection bindings and keyed reconciliation are still future work. The platform-neutral UI runtime now also exposes `QxVirtualList`, which computes a bounded visible row window with configurable overscan, clamped scrolling, and finite geometry checks for large feeds, inboxes and tables.

### Browser keyed virtual lists

The browser runtime exports `QorvexaWeb.mountVirtualList(root, options)`. It creates a scroll viewport and inserts only the visible fixed-height rows plus configurable overscan. Items must be records with unique string or finite-number keys. The `renderItem` callback must return a DOM node or scalar text; the runtime never interprets returned strings as HTML.

```javascript
const feed = QorvexaWeb.mountVirtualList(
  document.querySelector("#feed"),
  {
    items: initialPosts,
    key: "id",
    rowHeight: 112,
    overscan: 5,
    label: "Home feed",
    renderItem(post) {
      const card = document.createElement("article");
      const author = document.createElement("strong");
      author.textContent = post.author;
      const body = document.createElement("p");
      body.textContent = post.body;
      card.append(author, body);
      return card;
    }
  }
);

feed.appendItem({ id: "post-501", author: "Ava", body: "A new post" });
feed.updateItem("post-501", { body: "Edited post" });
feed.removeItem("post-12");
feed.scrollToIndex(250, "center");
```

The controller also provides `setItems`, `prependItem`, `insertItem`, `getItems`, `getRenderedRange`, `render` and `destroy`. It preserves the existing row element when the key and item object are unchanged, and re-renders a row when its item object is replaced. The collection is host-fed: applications still fetch or subscribe to backend data themselves and pass updates into this API. The item limit is one million; row height is fixed per list and overscan is capped at 100. It is an experimental browser adapter, not a `.qvx` collection-binding syntax or a native virtual-list implementation.

The runtime behavior is covered by `website/runtime/qorvexa-web.test.cjs`, which is run by the hosted build script.

### Typed reactive collections

The public Rust library now exports `qorvexa::collection::QxCollection<T>`, an ordered, keyed collection for typed application records. It is deliberately storage- and UI-host-neutral: it does not make network requests or persist data by itself.

```rust
use qorvexa::collection::QxCollection;

#[derive(Clone, PartialEq)]
struct Post { title: String, likes: u32 }

let mut posts = QxCollection::<Post>::new();
let changes = posts.subscribe();
posts.push("post-1", Post { title: "Hello".into(), likes: 0 })?;
posts.update("post-1", Post { title: "Hello".into(), likes: 1 })?;
let list = qorvexa::qx_ui::QxVirtualList::new(500, 56.0, 560.0, 4)?;
let visible = posts.visible_window(&list)?;
let change = changes.try_recv()?;
```

Collections expose stable string keys backed by a key-to-position hash index, ordered snapshots, bounded range reads and a monotonic revision. Key lookup is constant-time on average; order-changing mutations maintain the index as rows move. Single-operation updates use an in-place commit path, while multi-operation transactions stage a private copy before commit to preserve all-or-nothing behavior. They support insert, push, typed update, remove, move and clear operations. `apply` executes a bounded batch transactionally: if any operation is invalid, no data or revision is committed and no subscriber is notified. A successful batch increments the revision once and sends one change event containing the operations that actually changed data. No-op updates and moves do not increment the revision.

The default limits are one million records, 256 UTF-8 bytes per key and 10,000 operations per batch. The store is in-memory and uses Rust's standard-channel notifications. `visible_window(&QxVirtualList)` connects the collection's typed range read directly to the UI list's calculated viewport window. Applications still need to connect it to an authenticated backend/data source and marshal notifications to their UI thread. It is not a database, a durable event log, or automatic `.qvx` source-level collection binding. A browser host can use the emitted changes to update `QorvexaWeb.mountVirtualList` and call `window(start, end)` for the active viewport.

The transactional collection behavior, subscriber notifications, no-op handling, range reads and validation limits are covered by focused Rust tests in `src/collection.rs`.

### Core type-checker safety

The static type checker now requires `if` and `while` conditions to resolve to booleans. It rejects non-boolean conditions such as `if (1)` and `while ("yes")`, while leaving conditions based on unannotated parameters as `unknown` until their type can be resolved. Unary logical negation (`!`) also requires a boolean operand. Equality and inequality operators require compatible operand types, including the supported integer-to-decimal compatibility; unrelated types such as `integer` and `string` are rejected before execution. The type checker also tracks function nesting independently from return annotations, so `return` outside a function is rejected even when using the type checker directly without the separate semantic checker.

These checks complement the existing rules for typed function return values, complete return paths, structure fields and nested list element types. Focused regression tests are in `src/type_checker.rs` and are run by the hosted application build.
