# poe.dagthom.as: the web craft check (the craft crate compiled to WebAssembly, the page, its
# fonts and the game icons) and update/latest.json, which the app's updater reads.
# Built from the repo root by .github/workflows/halyard-image.yml; halyard deploys it.

FROM rust:1-bookworm AS wasm
WORKDIR /src
COPY rust-toolchain.toml ./
RUN rustup toolchain install && rustup target add wasm32-unknown-unknown
# The CLI must be the wasm-bindgen version in rust/craft-web/Cargo.lock.
RUN cargo install wasm-bindgen-cli --version 0.2.130 --locked
COPY rust/craft rust/craft
COPY rust/craft-web/Cargo.toml rust/craft-web/Cargo.lock rust/craft-web/
COPY rust/craft-web/src rust/craft-web/src
WORKDIR /src/rust/craft-web
RUN cargo build --release --target wasm32-unknown-unknown \
 && wasm-bindgen --target web --no-typescript --out-dir /pkg target/wasm32-unknown-unknown/release/craft_web.wasm

FROM nginx:stable-alpine
COPY rust/craft-web/nginx.conf /etc/nginx/conf.d/default.conf
COPY rust/craft-web/web/ /usr/share/nginx/html/
COPY --from=wasm /pkg/craft_web.js /pkg/craft_web_bg.wasm /usr/share/nginx/html/pkg/
COPY rust/price-ui/assets/fonts/archivoblack/ArchivoBlack-Regular.ttf \
     rust/price-ui/assets/fonts/instrumentserif/InstrumentSerif-Italic.ttf \
     rust/price-ui/assets/fonts/spacemono/SpaceMono-Regular.ttf \
     rust/price-ui/assets/fonts/spacemono/SpaceMono-Bold.ttf \
     rust/price-ui/assets/fonts/spacemono/OFL.txt /usr/share/nginx/html/fonts/
COPY rust/price-ui/assets/icons/ /usr/share/nginx/html/icons/
COPY rust/assets/exiluator.png /usr/share/nginx/html/
EXPOSE 80
