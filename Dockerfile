# Binam Data: build once, run anywhere Docker runs.   docker build -t binam .   docker run --rm -p 8787:8787 binam
FROM rust:1 AS build
WORKDIR /src
COPY Cargo.toml ./
COPY crates ./crates
COPY LICENSE PRIVACY.md PRIVACY_ES.md TRADEMARKS.md THIRD_PARTY_NOTICES.md ./
RUN cargo build --release -p binam

FROM debian:bookworm-slim
COPY --from=build /src/target/release/binam /usr/local/bin/binam
EXPOSE 8787
ENTRYPOINT ["binam", "--host", "0.0.0.0", "--port", "8787"]
