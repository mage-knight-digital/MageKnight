---
id: client-and-shared
name: Client & Shared TypeScript
paths:
  - "packages/client/src/**"
  - "packages/shared/src/**"
---
Focus on client and shared TypeScript integrity:

- Rust WebSocket protocol contract parity and state synchronization across `packages/shared` and `packages/client`.
- Pixi and React lifecycle cleanup (listeners, textures, subscriptions, animation loops).
- Idiomatic TypeScript: flag unnecessary `any`, unsafe casts, redundant runtime guards for statically guaranteed types, and hollow wrapper hooks/components.
- Leave formatting and static lint checks to `oxlint` and `tsc`.
