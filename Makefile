.PHONY: bootstrap dev-backend dev-frontend fmt fmt-check clippy test check openapi generate-api build-backend build-frontend

# 首次初始化：生成 .env（随机主密钥/管理令牌/API Key），不覆盖已有 .env
bootstrap:
	pwsh -File scripts/bootstrap.ps1

dev-backend:
	cargo run -p gateway-server

dev-frontend:
	cd frontend && pnpm dev

fmt:
	cargo fmt --all

fmt-check:
	cargo fmt --all -- --check

clippy:
	cargo clippy --workspace --all-targets -- -D warnings

test:
	cargo test --workspace

check: fmt-check clippy test
	cd frontend && pnpm lint && pnpm typecheck && pnpm build

openapi:
	cargo run -p gateway-server -- --dump-openapi docs/openapi.json

generate-api:
	pwsh -File scripts/generate-api.ps1

build-backend:
	cargo build --release -p gateway-server

build-frontend:
	cd frontend && pnpm build
