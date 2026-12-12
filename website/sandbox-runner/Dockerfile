# Build this directory with Vercel Container Registry (VCR).
# The runtime image is deliberately prepared ahead of user execution so the
# sandbox can run with networkPolicy="deny-all".
FROM vcr.vercel.com/vercel/sandbox/universal:latest

USER root
ENV RUSTUP_HOME=/opt/rustup
ENV CARGO_HOME=/opt/cargo
ENV PATH=/opt/cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
ARG RUST_VERSION=1.100.1

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl build-essential \
    && rm -rf /var/lib/apt/lists/*

# Install the stable Rust toolchain at image-build time. No toolchain downloads
# or package installation happen while an untrusted Qorvexa program is running.
RUN mkdir -p /opt/rustup /opt/cargo \
    && curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
       | sh -s -- -y --profile minimal --default-toolchain ${RUST_VERSION} \
    && chmod -R a+rX /opt/rustup /opt/cargo

USER ubuntu
WORKDIR /vercel/sandbox
