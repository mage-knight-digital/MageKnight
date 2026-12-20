FROM oven/bun:1 AS builder
WORKDIR /build

# Install step — cache this layer separately from source
COPY package.json bun.lock tsconfig.json ./
COPY packages/client/package.json packages/client/
COPY packages/shared/package.json packages/shared/
COPY packages/mage-dev/package.json packages/mage-dev/
RUN bun install

# Source
COPY packages/client/ packages/client/
COPY packages/shared/ packages/shared/
COPY packages/mage-dev/ packages/mage-dev/

ARG MK_ASSETS_BASE_URL=/assets
ARG MK_RUST_SERVER_URL=wss://api.mageknightdigital.app/ws
ENV MK_ASSETS_BASE_URL=$MK_ASSETS_BASE_URL
ENV MK_RUST_SERVER_URL=$MK_RUST_SERVER_URL

# Forward legacy build args into RUN so build.ts fails fast instead of Docker silently ignoring them.
ARG VITE_ASSETS_BASE_URL
ARG VITE_RUST_SERVER_URL

RUN bun run --filter @mage-knight/shared build && \
    bun run --filter @mage-knight/client build

FROM caddy:2-alpine
COPY --from=builder /build/packages/client/dist /srv
COPY packages/client/Caddyfile /etc/caddy/Caddyfile
EXPOSE 80 443
