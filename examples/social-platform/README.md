# JagX Social — Qorvexa application starter

This is a multi-route Qorvexa source project that exercises a larger application shape.

## Included

- Feed, explore, messages, profile and settings page components in .qvx.
- Application route declarations in src/social_app.qvx.
- Separate API handler source in src/social_handlers.qvx.
- Typed local UI state, form validation metadata, responsive cards/grids, avatars, badges and links.
- A project manifest for compiler validation and the experimental static web target.

## Check and build

From the Qorvexa repository root:

```sh
qorvexa project-check examples/social-platform/qorvexa.project.json
qorvexa project-build-web examples/social-platform/qorvexa.project.json dist/social-platform
```

Run backend handlers locally only after starting the development server from this project directory:

```sh
cd examples/social-platform
qorvexa project-serve qorvexa.project.json 127.0.0.1:3000
```

## Not yet production-ready

This starter is not a functioning social network. The page controls currently demonstrate local UI state; there is no sign-in, server authorization, persistent post/comment/message storage, media upload, delivery pipeline, moderation system or realtime WebSocket/SSE adapter. The API responses are explicit placeholders. Add and test real database, identity, storage, realtime and deployment adapters before using real user data.
