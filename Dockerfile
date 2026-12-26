FROM debian:bookworm-slim AS base

FROM base AS tgt-build
RUN apt-get update && apt-get install -y --no-install-recommends build-essential ca-certificates curl patch
WORKDIR /tgt
RUN curl -fsSL https://codeload.github.com/fujita/tgt/tar.gz/f2b6215a74280b5bd97da6a766cb0538579d48c8 -o tgt.tar.gz && \
    echo 'f84ad111ea6f20f36311469b42c4afd913f02fdd842ea2d7f5f1ff31d9da15be  tgt.tar.gz' | sha256sum -c - && \
    tar xzf tgt.tar.gz --strip-components=1
COPY docker/tgt.patch .
COPY docker/td_read_pulse.h docker/td_congestion.h docker/td_link.h usr/iscsi/
COPY docker/td_dirty.h docker/td_parts.h docker/td_gate.h docker/td_events.h docker/td_redo.h usr/
RUN patch --fuzz=0 -p1 < tgt.patch && make -C usr -j4 tgtd tgtadm

FROM base AS engine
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

FROM rust-build AS rust-notices
COPY docker/collect-rust.py .
RUN --mount=type=cache,target=/usr/local/cargo/registry python3 collect-rust.py

FROM engine AS api
COPY --from=rust-build /tgtdock /app/tgtdock
COPY docker/start.sh /app/start.sh
HEALTHCHECK --interval=10s --timeout=3s --start-period=15s --retries=2 CMD ["/app/tgtdock", "--health"]
ENTRYPOINT ["sh", "/app/start.sh"]

FROM api AS api-test
USER root
RUN apt-get update && apt-get install -y --no-install-recommends python3 libiscsi-bin qemu-utils qemu-block-extra iproute2
RUN install -d -o 99 -g 100 /config /disks /disks/extra
COPY docker/test_support.py docker/mount-test.py docker/read-pulse-test.py docker/events-test.py docker/capacity-test.py docker/link-test.py /
COPY docker/api-test.py /test.py
USER 99:100
ENTRYPOINT ["python3", "-u", "/test.py"]

FROM node:24-bookworm-slim AS web-build
WORKDIR /web
COPY web/package*.json ./
RUN npm ci --ignore-scripts --no-fund --no-audit
COPY web/ ./
RUN npm run build

FROM tgt-build AS boundary-fault
COPY docker/boundary-fault.c .
RUN cc -O2 -Wall -Werror -shared -fPIC boundary-fault.c -o /boundary-fault.so

FROM api-test AS boundary-test
COPY --from=boundary-fault /boundary-fault.so /
COPY docker/boundary-test.py docker/restart-test.py docker/engine-health-test.py docker/integrity-test.py docker/snapshot-test.py /
ENTRYPOINT ["python3", "-u", "/boundary-test.py"]

FROM base AS debian-sources
WORKDIR /sources
RUN dpkg-query -W -f='${source:Package}=${source:Version}\n' | sort -u > packages.txt && \
    sed -i 's/^Types: deb$/Types: deb-src/' /etc/apt/sources.list.d/debian.sources && \
    chown _apt /sources && apt-get update && \
    xargs -a packages.txt apt-get source --only-source --download-only && \
    test "$(find . -name '*.dsc' | wc -l)" -eq "$(wc -l < packages.txt)" && \
    sha256sum -- * > /SHA256SUMS

# A data-only companion tag keeps Debian and Cargo sources out of the runtime.
FROM scratch AS sources
COPY --from=debian-sources /sources/ /debian/
COPY --from=debian-sources /SHA256SUMS /debian/
COPY --from=rust-notices /crates/ /crates/
COPY --from=tgt-build /tgt/tgt.tar.gz /tgtdock/
COPY Cargo.toml Cargo.lock Dockerfile .dockerignore LICENSE THIRD_PARTY_NOTICES.md /tgtdock/
COPY LICENSES/ /tgtdock/LICENSES/
COPY src/ /tgtdock/src/
COPY docker/ /tgtdock/docker/
COPY web/ /tgtdock/web/
COPY client/ /tgtdock/client/

FROM base AS client-files
RUN --mount=type=bind,target=/input sh /input/docker/bundle-windows.sh /input/dist /downloads

FROM api AS runtime
COPY --from=client-files /downloads/ /app/web/downloads/windows/
COPY --from=rust-notices /notices/ /usr/share/doc/tgtdock/rust/
COPY --from=web-build /web/dist /app/web
COPY --from=tgt-build /tgt/tgt.tar.gz /usr/share/doc/tgtdock/
COPY LICENSE THIRD_PARTY_NOTICES.md Dockerfile /usr/share/doc/tgtdock/
COPY LICENSES/ /usr/share/doc/tgtdock/LICENSES/
COPY docker/tgt.patch docker/td_*.h docker/collect-rust.py /usr/share/doc/tgtdock/docker/
EXPOSE 8326 3260
