linesman := env("LINESMAN", "cargo run --release --quiet --bin linesman --")

check:
    bun run .github/check.ts

test:
    cargo fmt --check
    cargo clippy --all-targets --release -- -D warnings
    cargo test --release
    cargo run --release --quiet --bin linesman -- calibrate

models:
    bun run data/models.ts

licences:
    bun run .github/licences.ts

set key: models
    {{linesman}} build --key {{key}} --out out/dataset --corpus models
    bun run data/card.ts
