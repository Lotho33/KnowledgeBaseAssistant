FROM ubuntu:24.04

ENV DEBIAN_FRONTEND=noninteractive

# I primi strati sono identici a quelli degli altri devcontainer Flutter della
# macchina (stessi comandi = stessa cache Docker): non vengono riscaricati né
# duplicati su disco.
RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates curl git unzip xz-utils zip \
    build-essential clang cmake ninja-build pkg-config \
    libgtk-3-dev liblzma-dev libglu1-mesa \
    libasound2-dev libmpv-dev libasound2-plugins \
    libgl1-mesa-dri mesa-vulkan-drivers \
    libegl-mesa0 libglx-mesa0 libgbm1 libgl1 libegl1 libgles2 \
    potrace \
    && rm -rf /var/lib/apt/lists/*

RUN printf 'pcm.!default {\n  type pulse\n}\nctl.!default {\n  type pulse\n}\n' > /etc/asound.conf

RUN git clone -b 3.50.1 --depth 1 https://github.com/flutter/flutter.git /opt/flutter

ENV PATH="/opt/flutter/bin:${PATH}"
ENV FLUTTER_ROOT="/opt/flutter"

RUN git config --global --add safe.directory /opt/flutter \
    && flutter config --no-analytics

# --- Da qui in poi: specifico di KnowledgeBaseAssistant ---------------------

# Secret Service (portachiavi per la chiave API) e dbus per provarlo in sviluppo.
RUN apt-get update && apt-get install -y --no-install-recommends \
    libsecret-1-dev libdbus-1-dev dbus-x11 gnome-keyring \
    && rm -rf /var/lib/apt/lists/*

ENV RUSTUP_HOME=/opt/rustup \
    CARGO_HOME=/opt/cargo \
    PATH="/opt/cargo/bin:${PATH}"

RUN curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal \
       --default-toolchain stable --component clippy,rustfmt \
    && chmod -R a+w /opt/rustup /opt/cargo

ARG FRB_VERSION=2.13.0
RUN cargo install flutter_rust_bridge_codegen --version ${FRB_VERSION} --locked \
    && rm -rf /opt/cargo/registry /opt/cargo/git

# PDFium precompilato (lo stesso che verrà distribuito con l'app).
ARG PDFIUM_TAG=chromium/8193
RUN mkdir -p /opt/pdfium \
    && curl -fsSL "https://github.com/bblanchon/pdfium-binaries/releases/download/${PDFIUM_TAG}/pdfium-linux-x64.tgz" \
       | tar -xz -C /opt/pdfium
ENV PDFIUM_DYNAMIC_LIB_PATH=/opt/pdfium/lib

# Utente non root con uid 1000 (l'utente "ubuntu" dell'immagine base), così i
# file creati nel progetto appartengono all'utente dell'host.
RUN chown -R ubuntu:ubuntu /opt/flutter /opt/cargo /opt/rustup \
    && mkdir -p /home/ubuntu/.local/share/pub-cache /opt/cargo/registry \
    && chown -R ubuntu:ubuntu /home/ubuntu/.local /opt/cargo/registry

USER ubuntu
RUN git config --global --add safe.directory /opt/flutter \
    && flutter config --no-analytics \
    && flutter precache --linux

ENV GDK_BACKEND="x11"
