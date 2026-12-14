FROM debian:bookworm-slim AS tgt-build
RUN apt-get update && apt-get install -y --no-install-recommends build-essential ca-certificates curl patch
WORKDIR /tgt
RUN curl -fsSL https://codeload.github.com/fujita/tgt/tar.gz/f2b6215a74280b5bd97da6a766cb0538579d48c8 -o tgt.tar.gz && \
    echo 'f84ad111ea6f20f36311469b42c4afd913f02fdd842ea2d7f5f1ff31d9da15be  tgt.tar.gz' | sha256sum -c - && \
    tar xzf tgt.tar.gz --strip-components=1
COPY docker/tgt.patch .
COPY docker/td_dirty.h docker/td_parts.h docker/td_gate.h usr/
RUN patch --fuzz=0 -p1 < tgt.patch && make -C usr -j4 tgtd tgtadm

FROM debian:bookworm-slim AS engine
COPY --from=tgt-build /tgt/usr/tgtd /tgt/usr/tgtadm /usr/local/sbin/
ENV TGT_IPC_SOCKET=/tmp/tgtd-control
USER 99:100

FROM engine AS engine-test
USER root
RUN apt-get update && apt-get install -y --no-install-recommends libiscsi-bin
COPY docker/engine-test.sh /test.sh
USER 99:100
ENTRYPOINT ["sh", "/test.sh"]

FROM rust:1.91-bookworm AS rust-build
WORKDIR /build
COPY Cargo.toml Cargo.lock ./
COPY src/ src/
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/build/target \
    cargo build --release --locked && cp target/release/tgtdock /tgtdock

FROM engine AS api
COPY --from=rust-build /tgtdock /app/tgtdock
COPY docker/start.sh /app/start.sh
ENTRYPOINT ["sh", "/app/start.sh"]

FROM api AS api-test
USER root
RUN apt-get update && apt-get install -y --no-install-recommends python3 libiscsi-bin qemu-utils qemu-block-extra
RUN install -d -o 99 -g 100 /config /disks /disks/extra
COPY docker/test_support.py docker/mount-test.py /
COPY docker/api-test.py /test.py
USER 99:100
ENTRYPOINT ["python3", "-u", "/test.py"]

FROM node:24-bookworm-slim AS web-build
WORKDIR /web
COPY web/package*.json ./
RUN npm ci --ignore-scripts --no-fund --no-audit
COPY web/ ./
RUN npm run build

FROM api AS runtime
COPY --from=web-build /web/dist /app/web
COPY --from=tgt-build /tgt/tgt.tar.gz /usr/share/doc/tgtdock/
COPY LICENSE THIRD_PARTY_NOTICES.md Dockerfile /usr/share/doc/tgtdock/
COPY LICENSES/ /usr/share/doc/tgtdock/LICENSES/
COPY docker/tgt.patch docker/td_dirty.h docker/td_gate.h docker/td_parts.h /usr/share/doc/tgtdock/docker/
EXPOSE 8326 3260
