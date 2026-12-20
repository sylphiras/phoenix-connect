FROM rust:1-bookworm AS build
WORKDIR /src
COPY . .
RUN cargo build --release --locked

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/* \
    && useradd --system phoenix \
    && mkdir -p /var/lib/phoenix/data/uploads && chown -R phoenix /var/lib/phoenix
COPY --from=build /src/target/release/phoenix-server /usr/local/bin/phoenix-server
USER phoenix
WORKDIR /var/lib/phoenix
EXPOSE 8080
CMD ["phoenix-server", "serve"]
