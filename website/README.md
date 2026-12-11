# Qorvexa Academy & Playground

This is the public learning and experimentation website for Qorvexa.

## Deployment

The site is a static website in this directory. Configure the Vercel project's root directory as \`website\`. No build command or environment variables are required.

## Playground scope

The first playground milestone is explicitly a **component preview lab**, not the Qorvexa compiler/runtime. It recognises a deliberately narrow component example: one component, one integer state value, one click handler that increments the value, and a text binding to that state. The preview is rendered locally in the visitor's browser.

Do not describe this preview as executing arbitrary Qorvexa programs. The next integration milestone is to expose the real Qorvexa parser/compiler/interpreter through a safe execution service and replace the subset preview with actual diagnostics and execution. Native Android/iOS/desktop previews must wait for their respective real backends.

## Design

Responsive dark interface, no external frontend framework. Google Fonts are optional; system fallbacks remain available.
