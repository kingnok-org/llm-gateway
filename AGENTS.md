# AGENTS.md

> 本文件为 AI 编码代理（如 Claude Code、Cursor、Copilot 等）提供项目上下文、架构约定与开发规范。任何代理在修改本仓库前**必须先完整阅读本文件**，并阅读 `docs/PROGRESS.md` 确认当前里程碑。社区版和企业版的文件一定要完全区分，不能夹杂在一起。

---

## 1. 项目概述

**项目名**：`ai-gateway`

**目标**：构建一个自托管、高性能的 AI 网关（AI Gateway），作为 OpenAI 兼容的统一入口，代理转发到 100+ LLM 供应商（OpenAI、Anthropic、Gemini、Azure、DeepSeek、Ollama 等），并提供成本追踪、虚拟密钥、限流、负载均衡、护栏、日志与管理后台。

**对标项目**：BerriAI/litellm（Python 实现 + Rust 核心）。本项目选择 **Rust 后端 + Vue 3 前端**，追求更低延迟（目标 P95 < 10ms @ 1k RPS）与更小的运行时资源占用。

**核心差异点**：
- 后端用 Rust（Axum）替代 Python，无 GIL、无解释器开销、单二进制部署。
- 前端用 Vue 3 + TypeScript，管理后台独立 SPA。
- 保持 **OpenAI API 100% 兼容**，客户端无需改动即可切换。

---

## 2. 技术栈约定

### 后端（Rust，edition 2024，workspace）

| 类别 | 当前选型 | 说明 |
|------|----------|------|
| Web 框架 | **Axum 0.8** | 基于 Tokio，中间件用 `from_fn_with_state` |
| 异步运行时 | **Tokio 1** | 全异步，禁止在请求路径使用阻塞调用 |
| HTTP 客户端 | **reqwest 0.12**（`rustls-tls` + `json` + `stream`） | 上游供应商调用；禁用自动重定向以防绕过 SSRF 校验 |
| 序列化 | **serde / serde_json** | 请求/响应模型；`/v1/chat/completions` 透传体使用 `serde_json::Value` |
| 数据库 | **SQLx 0.8（SQLite / MySQL / PostgreSQL）** | 由 `DATABASE_URL` 前缀（`sqlite://`、`mysql://`/`mariadb://`、`postgres://`/`postgresql://`）在启动时选择后端；运行时 `sqlx::query` + 显式列名（禁止 `SELECT *`），PostgreSQL 自动转换 `?` 占位符为 `$n`。迁移按后端分目录嵌入：`migrations/`（SQLite，已有历史迁移保持不动）、`migrations/mysql/`、`migrations/postgres/`，启动时自动执行 |
| 缓存 | 进程内 `RwLock<Vec<ProviderConfig>>` + `RwLock<Vec<McpServerConfig>>` + 进程内 A2A `RwLock<HashMap<String, A2aAgentEntry>>` | 供应商与 MCP 服务配置在启动/写入后解密加载（MCP 工具缓存一并存入数据库）；A2A 外部 Agent 注册表为易失的内存状态（后台任务按 TTL 清理）；Redis 缓存与限流尚未接入（计划 M3） |
| 配置 | **环境变量 + dotenvy**（`.env`） | 统一在 `gateway-server/src/config.rs` 读取；暂未引入 figment/config-rs |
| 日志/追踪 | **tracing + tracing-subscriber** | 默认紧凑文本，`GATEWAY_LOG_FORMAT=json` 输出 JSON |
| 错误处理 | **thiserror**（`gateway-core` 定义 `AppError` / `ProviderError` / `McpError`）/ **anyhow**（仅 `gateway-server` 启动层） | 对外统一 `ErrorEnvelope`（OpenAI 错误格式），HTTP 映射在 `gateway-proxy/src/error.rs` 的 `ApiError`；MCP 上游错误不泄露响应体 |
| 加密 | **aes-gcm 0.10**（AES-256-GCM） | 上游 API Key 静态加密；主密钥来自 `GATEWAY_MASTER_KEY`（32 字节 Base64） |
| 鉴权 | **目录资源 API Key** | 管理 API 用 `GATEWAY_ADMIN_TOKEN`（常数时间比较）。数据面 `/v1/*` 仅接受组织 / 人员 / 应用创建时生成的独立网关 API Key（`gw_` 前缀，32 字节随机），数据库仅存 SHA-256 哈希与末四位掩码，按关联供应商限制路由，停用或删除资源即失效；通用虚拟密钥管理（过期/预算/轮换）与 JWT 计划 M3 |
| 测试 | **cargo test + wiremock 0.6** | 上游 HTTP 全部使用本地 mock，禁止访问真实 LLM API |
| API 文档 | **utoipa 5** | `--dump-openapi` 生成 `docs/openapi.json`，前端用 `openapi-typescript` 生成类型 |

### 前端（Vue 3，`frontend/`）

| 类别 | 选型 |
|------|------|
| 框架 | **Vue 3.5**（`<script setup>` + Composition API）+ **TypeScript**（`strict: true`） |
| 构建 | **Vite 5** |
| 路由 | **Vue Router 4** |
| 状态 | **Pinia 2** |
| UI 库 | **Element Plus**（已选定，禁止混用其他 UI 库） |
| HTTP | **Axios**，请求拦截器从 localStorage 注入管理员 Bearer Token；响应 401 时触发令牌输入弹窗 |
| 图表 | ECharts（计划用于成本/用量仪表盘，尚未引入） |
| 包管理 | **pnpm**（禁止混用 npm/yarn；`frontend/pnpm-workspace.yaml` 显式允许 esbuild / vue-demi 构建脚本） |

---

## 3. 仓库结构（Monorepo）

```
ai-gateway/
├── AGENTS.md                  # 本文件
├── README.md                  # 快速开始、环境变量、API 示例
├── Makefile                   # 统一命令入口（见第 7 节）
├── Cargo.toml                 # Rust workspace 根
├── Cargo.lock
├── .env.example               # 环境变量示例（不含真实密钥）
├── crates/
│   ├── gateway-core/          # 领域模型、错误类型、配置结构、加密、SSRF 工具（无 IO）
│   ├── gateway-auth/          # Bearer Token 校验、目录资源 API Key 生成与哈希（虚拟密钥/JWT 计划 M3）
│   ├── gateway-storage/       # 可配置数据库仓储层（SQLite / MySQL / PostgreSQL；ProviderRecord CRUD、目录资源与供应商关联、网关 API Key 哈希）
│   ├── gateway-providers/     # Provider trait、registry、OpenAI/Anthropic/Gemini 适配器与 SSE 解析
│   ├── gateway-mcp/           # MCP Streamable HTTP 客户端（initialize / notifications/initialized / tools/list / tools/call）
│   ├── gateway-a2a/           # A2A 调用客户端（tasks/send 与 message/send 回退、文本回复提取、脱敏错误）
│   ├── gateway-proxy/         # Axum 路由、中间件、DTO、handler、AppState、OpenAPI
│   ├── gateway-server/        # 可执行入口：环境配置、tracing、迁移、优雅退出、--dump-openapi
│   └── (gateway-billing/)     # 计划 M2：成本计算与用量统计，尚未创建
├── migrations/                # sqlx migrations（SQLite 根目录；mysql/ 与 postgres/ 为对应后端初始迁移，时间戳命名）
├── frontend/                  # Vue 3 管理后台
│   ├── src/
│   │   ├── api/               # 社区 Axios 封装、OpenAPI 生成类型（schema.d.ts）与类型别名
│   │   ├── components/        # ProviderDialog、McpServerDialog、McpServerDetailDialog、A2aAgentDetailDialog、AdminTokenDialog 等
│   │   ├── constants/         # 供应商类型元数据与快速模板
│   │   ├── layouts/           # AdminLayout（深色侧边栏 + 顶栏）
│   │   ├── router/            # Vue Router
│   │   ├── stores/            # Pinia（admin、providers、mcp、a2a、directory）
│   │   ├── styles/            # 全局样式与 Element Plus 主题变量
│   │   ├── utils/             # 格式化工具
│   │   ├── views/             # ProvidersView、McpView、A2aView、目录资源管理页
│   └── package.json
├── scripts/                   # PowerShell 开发脚本（bootstrap / dev / generate-api）
└── docs/
    ├── openapi.json           # 由 utoipa 生成的 OpenAPI 3.1 文档（提交）
    └── PROGRESS.md            # 当前里程碑与待办
```

**依赖方向（严格单向，禁止循环依赖）**：
```
gateway-server → gateway-proxy → gateway-providers
                               → gateway-mcp
                               → gateway-a2a
                               → gateway-auth
                               → gateway-storage
所有 crate → gateway-core

gateway-providers / gateway-mcp / gateway-a2a / gateway-storage / gateway-auth → gateway-core
```
`gateway-core` 不得依赖任何 IO crate（axum、sqlx、reqwest、tokio 运行时应保持在其它 crate）。代理引入依赖时须检查 `cargo tree`。

---

## 4. 核心架构与请求流程

### 4.1 管理面：供应商配置（已实现）

```
管理后台 / API 客户端
  │  Authorization: Bearer <GATEWAY_ADMIN_TOKEN>
  ▼
[Axum 中间件] TraceLayer → request-id → CORS → body limit → require_admin
  ▼
/api/v1/providers (GET/POST)、/{id} (GET/PUT/DELETE)、/{id}/test (POST)
  - 校验名称（1–64 字符、不区分大小写唯一）、模型列表（去重、1–200 个、无空白）、超时（1–600s）
  - 校验 Base URL 形态 → DNS 解析 → SSRF 校验（仅 Ollama 允许回环；私网默认拒绝，除非 GATEWAY_ALLOW_PRIVATE_UPSTREAMS=true）
  - API Key 用 AES-256-GCM 加密后写入数据库；对外仅返回 api_key_masked（如 ••••••••5678）
  - 更新时 api_key 省略或为空字符串 => 保留原密钥；传入新值 => 替换并重新加密
  - 写入成功后重新加载进程内供应商缓存（按创建时间倒序）
  - /{id}/test 使用已保存配置探测上游：始终返回 200 + { ok, latency_ms, model_count, models, message }，
    失败消息为脱敏中文提示，不包含上游响应体
```

目录资源（组织 / 人员 / 应用）管理接口 `/api/v1/{organizations,users,applications}`：
- 所有写接口校验 `provider_ids` 至少 1 个且均为已配置供应商（多对多关联表，供应商删除时级联清理）。
- 创建时生成独立网关 API Key（`gw_` + 32 字节随机 Base64URL），明文仅在创建响应返回一次；
  数据库仅保存 SHA-256 哈希与末四位掩码，后续接口不返回明文。
- 创建 / 更新 / 删除及供应商删除后刷新进程内网关 Key 缓存；仅启用资源的 Key 生效。

### 4.2 数据面：`/v1/*`（已实现）

```
Client (OpenAI SDK / curl)
  │  Authorization: Bearer <目录资源生成的 API Key>
  ▼
[Axum 中间件] TraceLayer → request-id → CORS → body limit → require_gateway
  - 计算 SHA-256 哈希后查进程内缓存 => GatewayAccess::scoped(provider_ids)
  - 缺失 / 无效 / 已停用 / 已删除资源的 Key => 401
  ▼
/v1/models            → 汇总所有已启用且被 GatewayAccess 允许的供应商的模型
                        （同名模型由最新创建的已启用供应商拥有）
/v1/chat/completions  → 校验 JSON 对象、model（非空字符串）、messages（数组）、stream（可选布尔）
  ▼
AppState::resolve_route(model, access)
  - 在缓存的供应商中查找第一个 enabled、被 access 允许且 models 包含 model 的供应商（按创建时间倒序）
  - 找不到 => 404 model_not_found（OpenAI 错误格式）
  - registry.for_kind(provider.kind) 取得适配器（不在 handler 中 match 供应商名）
  ▼
Provider Adapter（ProviderContext = base_url + 解密后的 api_key + timeout）
  - openai / openai_compatible / ollama：OpenAI 兼容协议；请求 JSON 原样转发到 {base}/chat/completions；
    流式响应零缓冲逐块透传 SSE
  - anthropic：/v1/messages；文本消息/系统提示/常用采样参数转换；响应转回 OpenAI 格式；
    流式把 Anthropic 事件翻译为 OpenAI chat.completion.chunk + [DONE]
  - gemini：/v1beta/models/{model}:generateContent 或 :streamGenerateContent?alt=sse；
    请求/响应/流式事件转换为 OpenAI 格式
  ▼
响应处理
  - 非流式：返回 OpenAI 兼容 JSON（透传供应商原样 JSON；转换型供应商输出 OpenAI 格式）
  - 流式：Content-Type: text/event-stream，Cache-Control: no-cache，x-accel-buffering: no；
    流开始后上游出错时输出脱敏 SSE error 事件 + data: [DONE]
  - 所有错误统一为 {"error":{"message","type","code","param"}}，不泄露上游原始错误体/内部 URL/堆栈
```

### 4.3 统一 MCP 注册与目录（已实现）

管理面 `/api/v1/mcp/*`（`GATEWAY_ADMIN_TOKEN`）：
- `GET /api/v1/mcp/servers`、`POST /api/v1/mcp/servers`：列出 / 登记 MCP 服务。`name` 为小写 slug（`[a-z0-9][a-z0-9-]{0,62}[a-z0-9]`，输入大写会规范为小写，不区分大小写唯一），作为数据面工具命名空间；`url` 必须是 Streamable HTTP 端点（复用 Base URL 形态校验 + DNS 解析后 SSRF 校验，回环地址对 MCP 允许，私网默认拒绝）；`auth_token` 可选，使用 AES-256-GCM 加密存储；`description` ≤ 500 字符；`timeout_secs` 1–600（默认 30）。
- `GET/PUT/DELETE /api/v1/mcp/servers/{id}`：查看 / 更新 / 删除；更新时 `auth_token` 省略或空字符串保留已存令牌；`url` 或令牌变化会清空已缓存工具并重新发现。
- 创建 / 更新后自动执行工具发现（`initialize` → `notifications/initialized` → `tools/list`，支持 `nextCursor` 分页）；发现失败仅 `tracing::warn!` 不阻断保存；成功则持久化工具列表与 `tools_refreshed_at` 并刷新内存缓存。
- `POST /api/v1/mcp/servers/{id}/refresh`：重新发现并持久化工具；失败返回脱敏 `ErrorEnvelope`（`AppError::Mcp` 映射：Auth/Upstream/Network/InvalidResponse/Rpc → 502、RateLimited → 429、BadRequest/Unsupported → 400、Timeout → 504）。
- `POST /api/v1/mcp/servers/{id}/test` 与 `POST /api/v1/mcp/test`：始终 200 + `{ ok, latency_ms, tool_count, tools, message }`；草稿测试可通过 `mcp_server_id` 在未填令牌时复用已存令牌。
- `POST /api/v1/mcp/servers/{id}/tools/call`：管理面工具测试调用（`{ name, arguments? }`，`arguments` 省略/null 视为 `{}`，非对象返回 400）。校验服务存在（404）且工具名属于该服务已缓存工具（否则 400）；上游 `tools/call` 始终附带已保存的解密令牌（如有），`result` 为 MCP `tools/call` 结果对象。始终 200 + `{ ok, latency_ms, result, message }`；上游失败 `ok:false`、`result:null` 且返回脱敏中文消息（`describe_mcp_call_error_zh`），不泄露上游错误体、真实 URL 与令牌；`result.isError=true` 时 `ok:true` 但消息提示工具返回错误结果。
- `GET /api/v1/mcp/tools`（可选 `server_id` 查询）：返回 `McpToolView`，含 `exposed_name = {server_name}__{tool_name}`。
- 管理后台 MCP 服务页点击服务行 / 服务名打开「MCP 服务详情」弹窗：左列工具列表（搜索、刷新工具），右列按所选工具 `inputSchema` 生成参数表单（string / enum / number / integer / boolean / 复杂类型 JSON 回退；无 `properties` 时直接编辑 JSON 参数对象）与实时 JSON 参数预览，点击「测试工具调用」调用上述接口，展示成功/失败、耗时、消息与结果 JSON。访问令牌只保存在服务端，测试时自动附带。

数据面 `/v1/mcp*`（`require_gateway`，目录资源生成的 `gw_` API Key）：
- `GET /v1/mcp/servers`：仅返回已启用 MCP 服务（`McpServerPublicResponse`，不含上游 URL / 令牌）；`GET /v1/mcp/tools`：仅返回已启用服务的工具视图。
- `POST /v1/mcp`：无状态统一 Streamable HTTP / JSON-RPC 2.0 端点（JSON 请求/响应），支持 `initialize`（返回协议版本 `2025-03-26` 与 capabilities）、通知类消息（无 `id` → 202 无响应体）、`ping`、`tools/list`（聚合已启用服务工具，上限 2000，工具名 `{server}__{tool}`）与 `tools/call`（按 `__` 拆分并路由到所属已启用上游）。未知工具 / 非法参数 -32602，未知方法 -32601，解析失败 -32700（HTTP 400），非法请求/批量/版本非 2.0 -32600（HTTP 400）；上游失败 -32603 且仅返回脱敏英文消息。
- MCP 服务当前对所有有效网关 API Key 可见，暂未按目录资源关联供应商隔离；停用或删除服务后数据面立即隐藏；未实现 MCP resources/prompts 与 LLM 工具调用桥接。

### 4.4 A2A Agent 注册中心（已实现）

参考 `F:\mya2a\registry\registry_server.py`（`python_a2a` Registry）提供外部 Agent 注册与发现能力，状态为进程内内存注册表（不落库）：
- `gateway-core::a2a` 定义 `AgentCard` / `AgentSkill`（兼容 `python_a2a` JSON 字段：`protocolVersion` 默认 `0.3.0`、`preferredTransport` 默认 `JSONRPC`、`version` 默认 `1.0.0`、`defaultInputModes` / `defaultOutputModes` 默认 `["text/plain"]`、`skills[].inputModes` / `outputModes` 默认 `["text/plain"]`；未知字段忽略，缺失字段填默认值）。
- 公共端点（无鉴权，供外部 Agent 与发现方使用）：
  - `POST /registry/register`：请求体为 Agent Card；`url` 必填、去空白、≤ 2048 字符且为合法 http(s) URL 形态（`validate_base_url_shape`，不做 DNS/SSRF 解析）；同一 URL 重复注册覆盖卡片并刷新 `last_seen`、保留首次 `registered_at`，未提供 `skills[].id` 时生成 UUID。成功 200 `{"success":true}`，非法请求 400 `{"success":false,"error":"..."}`（`URL is required` / `Invalid JSON payload` 等）。
  - `POST /registry/heartbeat`：`{"url":"..."}` 刷新 `last_seen`；缺少 URL 400；未注册 404 `Agent not registered`。
  - `POST /registry/unregister`：`{"url":"..."}` 移除；缺少 URL 400；URL 不存在仍 200 `{"success":false}`。
  - `GET /registry/agents`：返回 Agent Card JSON 数组（按 `last_seen` 倒序）；`GET /registry/agents/{*url}`：路径通配（URL 需编码）按 URL 查询，未找到 404 `{"error":"Agent not found"}`。
  - 兼容端点：`GET /a2a/agents` → `{"agents":[...]}`；`GET /a2a/health` → `{"status":"ok"}`；`GET /a2a/metadata` → `{"agent_type":"A2aRegistry","capabilities":[...],"version":...}`；`GET /.well-known/agent.json`、`/a2a/agent.json`、`/agent.json` → 注册中心自身 Agent Card（`Central Agent Registry`，`url=http://{host}:{port}`，capabilities 含 `agent_discovery`、`registry`、`google_a2a_compatible`、`parts_array_format`）。
- 管理面（`GATEWAY_ADMIN_TOKEN`）：`GET /api/v1/a2a/agents`（返回 `A2aAgentListResponse`：`items` / `total` / `online` / `offline`，每项含 `card`、`registered_at`、`last_seen`、`last_seen_secs_ago`、`expires_in_secs`、`online`）；`GET /api/v1/a2a/agents/{*url}`（404 为 `ErrorEnvelope`）；`DELETE /api/v1/a2a/agents/{*url}`（204 / 404）；`POST /api/v1/a2a/agents/{*url}`（测试调用，请求体 `A2aInvokeRequest { message, timeout_secs? }`，响应 `A2aInvokeResponse { ok, latency_ms, state, reply, result, message }`）；`GET /api/v1/a2a/status`（注册中心自身卡片、配置与统计）。
- 测试调用细节：handler 查注册表（404）、校验消息非空（400）与超时 1–600 秒默认 60（400），调用前对 `card.url` 复用 `validate_base_url_shape` + DNS 解析后 `validate_resolved_targets_for_mcp`（允许回环，私网默认拒绝，除非 `GATEWAY_ALLOW_PRIVATE_UPSTREAMS=true`）。`gateway-a2a::A2aClient` 禁用重定向、限制响应体 4 MiB，按顺序尝试 `{base}/tasks/send`（JSON-RPC `tasks/send`，参数 `{id, sessionId, message:{role:"user", content:{type:"text",text}}}`）、`{base}/a2a/tasks/send`、`{base}` 的 Google A2A `message/send`（`params.message = {role:"user", kind:"message", messageId, parts:[{kind:"text",text}]}`）与 legacy `type` 形式；若 URL 已以 `/tasks/send` 或 `/a2a/tasks/send` 结尾则直接调用；404/405/400/422 或可重试 JSON-RPC 错误（`-32601`/`-32602`）触发下一次尝试；从 `artifacts[].parts[]`、`status.message`、agent `message` 或裸 Message 提取文本回复与 `status.state`。调用失败（`A2aError` 经 `describe_a2a_call_error_zh`）仍返回 HTTP 200 + `ok:false`、`reply:null`、`result:null`，不泄露上游响应体或 URL；业务错误码映射在 `gateway-proxy/src/error.rs`（`envelope_for_a2a` / `status_code`）。
- 状态与清理：`AppState` 持有 `a2a_agents: RwLock<HashMap<String, A2aAgentEntry>>` 与共享 `a2a_client: A2aClient`，并提供 `register_a2a_agent` / `heartbeat_a2a_agent` / `unregister_a2a_agent` / `list_a2a_agents` / `find_a2a_agent` / `prune_inactive_a2a_agents` / `prune_inactive_a2a_agents_at`；`AppState::new` 启动弱引用后台 Tokio 任务，按 `GATEWAY_A2A_PRUNE_INTERVAL_SECS`（默认 15）扫描并移除 `now - last_seen > GATEWAY_A2A_MAX_AGE_SECS`（默认 45）的条目（两个变量必须 > 0，在 `gateway-server/src/config.rs` 校验）。`online` 判定与清理阈值一致（`<= max_age` 视为在线）。
- 管理后台「A2A 服务」页（`/a2a`，左侧栏位于「MCP 服务」下方）：统计卡（总数 / 在线 / 待清理 / 续约窗口与清理周期）、搜索与服务端无分页的本地筛选、分页、`A2aAgentDetailDialog` 详情弹窗、移除确认与外部接入 curl 说明。详情弹窗含「基础信息」与「调用测试」两个标签页：前者保留 Agent 端点 URL、8 格运行/卡片信息、技能列表与 Agent Card（默认「卡片视图」展示能力声明、模态、提供方、文档、认证与技能一览，可切换 JSON 并复制）；后者提供测试消息输入（可用技能 `examples` 快捷填充）、超时选择与「调用 Agent 测试」按钮，展示成功/失败、`state`、耗时、脱敏消息、Agent 文本回复，以及结果的美观视图（任务状态、产物、消息、元数据）与原始 JSON 双模式（JSON 可复制）（`invokeA2aAgent` → `POST /api/v1/a2a/agents/{encodeURIComponent(url)}`）；切换 Agent 或关闭弹窗时重置状态并用请求序号忽略过期响应。
- 限制：注册表重启清空，多实例不共享；公共端点无鉴权（与原 Registry 一致，生产需反向代理 / 网络策略）；当前仅管理面支持文本消息测试调用，数据面 `/v1/*` 尚无统一 A2A 调用入口，也不支持流式 / 多模态 / 文件任务。

### 4.5 关键设计决策

- **流式响应必须零缓冲透传**：SSE 场景下不得等上游结束再返回；使用 `futures::Stream` / `async_stream` 逐块转发。社区版 usage 统计与成本落库尚未实现（M2 待办）。
- **供应商适配器用 trait 抽象**：
  ```rust
  #[async_trait]
  pub trait Provider: Send + Sync {
      fn name(&self) -> &'static str;
      async fn chat_completion(
          &self,
          ctx: &ProviderContext<'_>,
          request: ChatRequest,
      ) -> Result<Value, ProviderError>;
      async fn chat_completion_stream(
          &self,
          ctx: &ProviderContext<'_>,
          request: ChatRequest,
      ) -> Result<ByteStream, ProviderError>;
      async fn test_connection(&self, ctx: &ProviderContext<'_>) -> Result<ConnectionTest, ProviderError>;
  }
  ```
  新增供应商 = 新建模块实现 trait + 在 `gateway-providers/src/registry.rs` 注册，**不得在 handler 中写 `match provider_name`**。
- **协议能力边界**：Anthropic / Gemini 适配器当前仅支持文本对话、普通/流式响应；遇到 `tools`/`functions`、非文本多模态内容、`n > 1`、工具消息等会返回 `ProviderError::Unsupported`（HTTP 400，`unsupported_feature`）。OpenAI 兼容类供应商原样透传请求，能力取决于上游。
- **MCP 客户端抽象**：`gateway-mcp` crate 提供 `McpClient`（`new`、`discover_tools`、`call_tool`），使用 `McpServerContext { url, auth_token, timeout }`；通过 Streamable HTTP JSON-RPC 2.0 POST 完成 `initialize`（带 `MCP_PROTOCOL_VERSION = "2025-03-26"`）→ `notifications/initialized` → `tools/list`（`nextCursor` 分页、JSON 或 SSE 响应）→ `tools/call`；会话头仅在握手后发送，未配置令牌时不发 `Authorization`。`McpError` 分类为 `Authentication / RateLimited / BadRequest / Upstream(u16) / Timeout / Network / InvalidResponse / Rpc / Unsupported(String)`，错误文本不包含上游响应体；reqwest 客户端禁用自动重定向。数据面统一端点由 handler 按 `{server}__{tool}` 解析路由，后续协议扩展继续在 `gateway-mcp` 内封装。
- **A2A 客户端抽象**：`gateway-a2a` crate 提供 `A2aClient::invoke`（`A2aInvokeContext { url, timeout }` → `A2aInvokeResult { result, reply, state }`），reqwest 禁用自动重定向、限制响应体大小，错误以 `gateway-core::error::A2aError` 分类（`Authentication / RateLimited / BadRequest / Upstream(u16) / Timeout / Network / InvalidResponse / Rpc`）且不携带上游响应体或 URL；协议回退与回复提取封装在 crate 内，handler 只负责注册表查询、校验、SSRF 检查与脱敏输出。
- **错误格式统一**：所有对外错误必须是 OpenAI 错误 JSON 结构。`gateway-core` 的 `AppError` / `ProviderError` / `McpError` / `A2aError` 不包含上游响应体；`gateway-proxy` 的 `ApiError` 负责 `IntoResponse` 映射（newtype 以满足 orphan rule）；统一 `/v1/mcp` 入口的错误使用 JSON-RPC `error` 结构，消息仅返回脱敏后的固定描述。
- **安全**：上游 API Key 与 MCP 上游访问令牌使用 AES-256-GCM 加密存储；`SecretString` 的 `Debug` 输出始终脱敏；reqwest 客户端禁用重定向；Base URL / MCP URL 形态校验 + DNS 解析后 SSRF 校验（MCP 允许回环、私网默认拒绝）；SSE 错误帧与 MCP 上游错误同样经过脱敏。
- **目录资源 API Key**：每个组织 / 人员 / 应用创建时各自生成独立 `gw_` Key（32 字节随机），创建响应是唯一一次明文返回；数据库保存 SHA-256 哈希 + 末四位掩码。数据面按 Key 关联的供应商限制模型列表与路由；资源停用或删除即从缓存移除，供应商删除时关联自动清理。该 Key 为高熵随机值，使用快速哈希适合数据面热路径；通用虚拟密钥管理（轮换、过期、预算、argon2）仍计划 M3。
- **配置不硬编码**：所有供应商凭证、数据库 URL、主密钥通过环境变量或数据库注入；代码中禁止出现真实/示例 API Key 字面量。
- **数据库后端与迁移**：`gateway-storage::DatabaseStore::connect` 根据 `DATABASE_URL` 前缀选择 SQLite / MySQL(MariaDB) / PostgreSQL（SQLx `Any` 驱动），启动时在对应目录执行嵌入迁移：SQLite 为 `migrations/`，MySQL 为 `migrations/mysql/`，PostgreSQL 为 `migrations/postgres/`。禁止修改已提交的迁移文件；新增结构变更时需同时为三个后端追加新迁移（或使用 `sqlx migrate add <name>`）。查询使用 `sqlx::query` + 显式列名并禁止 `SELECT *`；SQLite 使用 `?` 占位符，PostgreSQL 由适配器自动转换为 `$n`。大小写不敏感唯一约束由各后端 schema 实现（SQLite `COLLATE NOCASE`、MySQL `utf8mb4_unicode_ci`、PostgreSQL `LOWER(...)` 唯一索引）；MySQL 的 `TEXT` 列经 `Any` 驱动以字节读出后再转 UTF-8。

---

## 5. API 契约

- **数据面（OpenAI 兼容）**：
  - `POST /v1/chat/completions`（非流式 + 流式 SSE）
  - `GET /v1/models`
  - `GET /v1/mcp/servers`、`GET /v1/mcp/tools`（已启用 MCP 服务 / 工具目录，不暴露上游 URL 与令牌）
  - `POST /v1/mcp`（统一无状态 Streamable HTTP / JSON-RPC 2.0 入口：`initialize`、通知 202、`ping`、`tools/list`、`tools/call`）
  - 后续：`/v1/embeddings`、`/v1/images/generations`、`/v1/audio/*` 等，严格对齐 OpenAI 规范。
- **管理 API**：`/api/v1/*`，当前由 `GATEWAY_ADMIN_TOKEN` 保护：
  - `GET /api/v1/providers`、`POST /api/v1/providers`
  - `GET /api/v1/providers/{id}`、`PUT /api/v1/providers/{id}`、`DELETE /api/v1/providers/{id}`
  - `POST /api/v1/providers/{id}/test`、`POST /api/v1/providers/test`
  - `GET/POST /api/v1/organizations`、`GET/PUT/DELETE /api/v1/organizations/{id}`（`provider_ids` 至少 1 个；创建响应含一次性 `api_key`）
  - `GET/POST /api/v1/users`、`GET/PUT/DELETE /api/v1/users/{id}`（同上）
  - `GET/POST /api/v1/applications`、`GET/PUT/DELETE /api/v1/applications/{id}`（同上）
  - `GET/POST /api/v1/mcp/servers`、`GET/PUT/DELETE /api/v1/mcp/servers/{id}`
  - `POST /api/v1/mcp/servers/{id}/refresh`、`POST /api/v1/mcp/servers/{id}/test`、`POST /api/v1/mcp/servers/{id}/tools/call`、`POST /api/v1/mcp/test`
  - `GET /api/v1/mcp/tools`（可选 `server_id`）
  - `GET /api/v1/a2a/agents`、`GET/POST/DELETE /api/v1/a2a/agents/{url}`（URL 需编码；`POST` 用于测试调用已注册 Agent）、`GET /api/v1/a2a/status`
  - 后续资源：`keys`、`models`、`usage`、`logs`、`guardrails`（JWT 保护，M3+）。
- **公共 A2A 注册与发现**（无需管理员令牌 / 网关 API Key）：
  - `POST /registry/register`、`POST /registry/heartbeat`、`POST /registry/unregister`、`GET /registry/agents`、`GET /registry/agents/{url}`
  - `GET /a2a/agents`、`GET /a2a/health`、`GET /a2a/metadata`
  - `GET /.well-known/agent.json`、`GET /a2a/agent.json`、`GET /agent.json`
- **系统**：`GET /healthz`、`GET /api-docs/openapi.json`。
- **版本化**：路径带版本；破坏性变更需新增版本并保留旧版至少一个大版本。
- **OpenAPI**：用 `utoipa` 从 handler/DTO 生成，社区文档提交到 `docs/openapi.json`，前端 `src/api/schema.d.ts` 由其生成并提交。修改社区 API 后必须执行：
  `cargo run -p gateway-server -- --dump-openapi docs/openapi.json`，再在 `frontend/` 执行 `pnpm generate:api`。

---

## 6. 编码规范

### Rust
- 遵循 `rustfmt` 默认 + `cargo clippy --workspace --all-targets -- -D warnings`，**clippy 警告视为错误**。
- `unsafe` 一律禁止，除非在 PR 中书面说明并获批准。
- 错误用 `thiserror` 定义具体类型；跨 crate 边界禁止返回 `anyhow::Error`（`anyhow` 仅用于 `gateway-server` 启动/配置层）。
- 异步函数中禁止调用阻塞 API（`std::fs`、`std::sync::Mutex` 跨 await）；必要时用 `tokio::task::spawn_blocking`。
- 公开 API 必须有文档注释（`///`），crate 级加 `#![warn(missing_docs)]`。
- 新增依赖前检查：许可证（MIT/Apache-2.0 兼容）、维护活跃度、是否引入 `openssl`（优先 `rustls`）。
- 已使用 Rust edition 2024 的 let-chain 语法（`if let ... && ...`），clippy 要求合并嵌套 `if` 时按建议处理。

### Vue / TypeScript
- 严格模式 `"strict": true`，开启 `noUncheckedIndexedAccess`、`verbatimModuleSyntax`、`noUnusedLocals`；禁止 `any`（用 `unknown` + 类型守卫），ESLint 以 `@typescript-eslint/no-explicit-any: error` 阻断。
- API 类型只能从 `src/api/schema.d.ts` 派生（`src/api/types.ts` 中仅做类型别名），**手写 API 请求/响应接口禁止**；本地表单/UI 状态类型可以手写。
- 组件文件名 PascalCase，单文件组件顺序：`<script setup lang="ts">` → `<template>` → `<style scoped>`。
- 状态只放 Pinia（跨页面）或组件内 `ref`（局部），禁止 Vuex。
- 样式以原生 CSS + Element Plus CSS 变量为主；避免引入第二套 UI 库或 CSS 框架。
- 页面文案当前为中文；错误信息由后端返回脱敏中文或统一英文 OpenAI 错误消息。

### 通用
- 提交信息遵循 Conventional Commits（`feat:`、`fix:`、`refactor:`…），PR 标题同理。
- 每个 PR 必须通过 `make check`（或等价命令，见第 7 节）。
- 禁止提交 `.env`、`*.key`、真实凭证、`data/` 数据库文件；`.env.example` 必须同步更新。
- 前端生成文件 `src/api/schema.d.ts` 由脚本生成，不手工编辑。

---

## 7. 常用命令

仓库提供 `Makefile`（需要 GNU make；Windows 上也可直接执行等价命令或 `scripts/*.ps1`）。

```bash
# 初始化（首次）：生成 .env（随机主密钥/管理令牌/API Key），不覆盖已有 .env
pwsh -File scripts/bootstrap.ps1        # make bootstrap

# 开发
cargo run -p gateway-server             # make dev-backend  (自动加载 .env、自动连接并迁移所配置的数据库)
cd frontend && pnpm dev                 # make dev-frontend (http://localhost:5173，代理到 :8080)
cd frontend && pnpm install             # pnpm 12 需使用 frontend/pnpm-workspace.yaml 的 allowBuilds

# 校验（CI 同款）
make check                              # fmt check + clippy -D warnings + cargo test + 前端 lint/typecheck/build
make fmt                                # cargo fmt --all
make test                               # cargo test --workspace（单元 + wiremock 集成测试）
cd frontend && pnpm lint                # eslint . --max-warnings 0
cd frontend && pnpm typecheck           # vue-tsc --noEmit

# 重新生成 OpenAPI 与前端类型
pwsh -File scripts/generate-api.ps1     # make generate-api
make openapi                            # 仅重新生成 docs/openapi.json
cd frontend && pnpm generate:api        # 仅重新生成 src/api/schema.d.ts

# 构建
cargo build --release -p gateway-server # make build-backend
cd frontend && pnpm build               # make build-frontend
```

当前未提供 Docker Compose / 容器镜像与 `sqlx-cli` 迁移命令（启动时自动迁移；如需新建迁移，可用 `sqlx migrate add <name> -D <backend>` 或手工按时间戳命名并在 `migrations/`、`migrations/mysql/`、`migrations/postgres/` 对应目录新增文件，但禁止修改已提交迁移）。

---

## 8. 测试要求

- **单元测试**：`gateway-core`（加密、URL/SSRF、错误映射）、`gateway-providers`（SSE 解析、请求/响应转换与流式翻译）、`gateway-mcp`（`wiremock` 集成测试：握手、Bearer 鉴权与会话头、`nextCursor` 分页、SSE 响应、工具调用、缺省令牌、HTTP/RPC/超时失败脱敏；内部单元测试覆盖工具解析、JSON-RPC 匹配与 SSE 解析）、`gateway-a2a`（内部单元测试覆盖 artifacts / status.message / 裸 Message 回复提取、JSON-RPC 错误与裸结果解码；`wiremock` 集成测试覆盖 `python_a2a` `tasks/send`、Google `message/send` 回退、任务端点 URL 直连、401 / RPC 错误 / 拒绝重定向 302 / 非法 JSON 的脱敏错误）、`gateway-storage`（SQLite 内存/文件连接、数据库 URL 后端识别、CRUD 与唯一约束）、`gateway-auth`（Bearer 策略与 Key 哈希/生成）。
- **供应商 fixture 测试**：`crates/gateway-providers/tests/providers.rs` 使用 `wiremock` + `tests/fixtures/{openai,anthropic,gemini}/{response.json,stream.txt,error.json}`，覆盖普通响应、流式响应、错误响应（至少 3 个 fixture/家）。新增协议适配器必须附带同等覆盖。
- **代理集成测试**：`crates/gateway-proxy/tests/api.rs` 使用内存 SQLite（默认 `sqlite::memory:`）+ wiremock，覆盖：管理 API 鉴权、CRUD/脱敏/更新保留密钥/轮换、连通性测试成功与脱敏失败、重复名称 409、参数校验 400、Base URL/SSRF 校验、`/v1` 鉴权失败 401、目录资源供应商关联校验与生成 Key 的一次性返回、生成 Key 的模型/路由范围隔离与停用吊销、模型列表、非流式转发、流式 SSE 透传、上游错误脱敏、模型不存在 404、非法 JSON/stream 字段；MCP 管理面工具测试调用（使用已保存令牌成功调用、省略参数默认 `{}`、令牌轮换后新令牌生效且不泄露、工具 `isError`、未知工具/空名/非对象参数 400、缺失服务 404、管理鉴权 401、上游失败 200 + `ok:false` 脱敏不含泄漏标记与上游 URL）；MCP 部分覆盖管理面 CRUD/令牌脱敏与轮换保留/自动发现与刷新/测试成功与脱敏失败/草稿复用令牌/重名 409/URL 与参数校验/404、数据面鉴权、`/v1/mcp/servers` 与 `/v1/mcp/tools` 仅暴露已启用服务且不含 URL 与令牌、统一 `/v1/mcp` 的 `initialize`/通知 202/`ping`/`tools/list`/`tools/call`/未知工具与服务/停用隐藏/上游失败脱敏及 JSON-RPC 解析错误；A2A 部分覆盖公共无鉴权注册 / 重复注册覆盖卡片与续约 / 缺失与非法 URL 400 / 非法 JSON 400 / 心跳成功与 404 与缺失 400 / 注销存在与不存在 / `/registry/agents` 数组与 `/a2a/agents` 对象 / URL 编码查询与 404 / 自动补齐 skill id 与默认字段 / 注册中心自身卡片、健康与元数据 / TTL 清理（`prune_inactive_a2a_agents_at`） / 管理面 401、列表在线状态、详情、移除 204 与 404；A2A 测试调用覆盖 `POST /api/v1/a2a/agents/{url}` 管理鉴权 401 / 未注册 404 / 空消息与超时越界 400 / 畸形 JSON 400 / 未开启私网上游时拒绝私网目标 400 / `python_a2a` `tasks/send` 成功解析 artifacts 回复与 state / Google A2A `message/send` 回退 / 上游失败 HTTP 200 + `ok:false` 脱敏不含泄漏标记与上游 URL。
- **禁止**在测试中访问真实 LLM API；如需凭证，用环境变量 `TEST_*` 且 CI 默认跳过。
- 覆盖率目标：`gateway-core` + `gateway-providers` ≥ 70%（`cargo tarpaulin`，尚未纳入强制检查）。

---

## 9. 安全红线

1. **上游 API Key / MCP 访问令牌必须静态加密**（AES-256-GCM），密钥来自 KMS 或环境变量，禁止进日志；接口仅返回脱敏提示（末尾四位掩码），更新时省略或空字符串保留原值。
2. **日志脱敏**：不记录 `authorization`、`api_key`、`auth_token`、完整请求体或上游响应体；`GATEWAY_LOG_FORMAT=json` 仅用于生产日志采集，生产环境禁止 debug 级别记录请求体。
3. **SSRF 防护**：用户自定义 provider base_url 与 MCP URL 必须校验 URL 形态（仅 http/https、无内嵌凭证/查询/锚点）；DNS 解析后拒绝私网、链路本地、CGNAT、保留/多播等地址；回环地址仅 Ollama 类型与 MCP 服务允许；reqwest 禁用自动重定向；`GATEWAY_ALLOW_PRIVATE_UPSTREAMS=true` 会关闭私网防护，仅限本地开发。
4. **虚拟密钥 / 目录 Key**：目录资源创建时生成的 API Key 仅创建响应返回一次，数据库只存 SHA-256 哈希与末四位掩码，禁止明文落库或写入日志；停用或删除资源必须立即使在数据面失效。通用虚拟密钥（M3，含 argon2、过期时间与预算上限）复用同一原则。
5. **限流（M3）**：默认开启，按虚拟密钥维度；管理 API 单独限流。
6. **鉴权**：生产环境必须设置 `GATEWAY_ADMIN_TOKEN`；启动时若为空会记录 warning，但仅建议本地开发使用。数据面 `/v1/*` 不存在静态 Key，必须使用目录资源生成的 API Key。
7. 依赖更新用 `cargo audit` / `pnpm audit`，CI 阻断高危漏洞。

---

## 10. 性能目标（非功能需求）

- 网关自身开销 P95 < 10ms（不含上游耗时）。
- 流式首字节延迟（TTFB）与直连上游相差 < 5ms。
- 单实例支撑 ≥ 1000 RPS（基准测试脚本放 `benches/`，用 `criterion` 或 `oha`，尚未建立）。
- 内存：空闲 < 50MB；长连接流式场景无泄漏（用 `tokio-console` 抽查）。

---

## 11. 明确的「禁止」清单（代理必读）

- ❌ 不在 handler 里直接 `match` 供应商名或 `ProviderKind` 做协议分发（用 trait + registry）。
- ❌ 不把上游原始错误 / 堆栈 / 内部 URL 返回给客户端；流式错误也必须脱敏。
- ❌ 不在请求路径做同步 DB 查询（全部 `sqlx` 异步）或阻塞文件 IO。
- ❌ 不用 `String` 拼接 SQL；一律参数化，禁止 `SELECT *`。
- ❌ 不手写前端 API 请求/响应类型（从 OpenAPI 生成）；不使用 `any`。
- ❌ 不引入第二套 UI 库、HTTP 客户端或状态管理库。
- ❌ 不修改已提交的数据库迁移文件（新增迁移代替）。
- ❌ 不在代码、测试、fixture、脚本或文档中出现真实 API Key、真实令牌或 `sk-` 开头的真实密钥字面量；测试统一使用无前缀的假字符串（如 `test-openai-key`）。
- ❌ 不提交 `.env`、数据库文件（`data/`）、真实凭证。

---

## 12. 交付里程碑（供代理判断当前所处阶段）

| 阶段 | 交付物 | 验收标准 | 当前状态 |
|------|--------|----------|----------|
| M0 | Monorepo 骨架、配置脚本、Makefile | `make check` 通过 | 基本完成（Docker Compose 未提供） |
| M1 | `/v1/chat/completions` 代理 OpenAI 兼容上游（非流式）+ 供应商管理后台 | 客户端指向网关可拿到回复；后台可增删改查/测试连接 | 完成 |
| M2 | 流式 SSE 透传 + usage 统计 + 成本落库 | 流式与直连结果一致，成本记录正确 | 进行中：OpenAI 兼容透传 + Anthropic/Gemini SSE 翻译已实现；社区版 usage/成本落库未实现 |
| M3 | 虚拟密钥 + JWT 管理登录 + 限流 | 无密钥/超限返回标准 401/429 | 部分：目录资源独立 API Key（哈希存储/范围隔离/停用失效）已实现；通用虚拟密钥管理、JWT、限流未实现 |
| M4 | 多供应商（Anthropic、Gemini、Ollama）+ 模型别名路由 + MCP 统一注册 | 一个 model 名可路由到不同上游；MCP 服务可统一登记并发现工具 | 部分：四类适配器 + 精确模型名路由、MCP 统一注册/目录/`/v1/mcp` 统一入口、A2A 注册与发现中心及管理面 Agent 调用测试、MCP 管理页与 A2A 服务页已实现；模型别名、LLM 工具调用/多模态、MCP 工具桥接到对话未实现 |
| M5 | Vue 管理后台（密钥管理、用量仪表盘） | 可创建密钥、查看成本图表 | 进行中：供应商、MCP 服务、A2A 服务、组织、人员、应用管理页面已完成（含 MCP 工具目录、A2A 详情弹窗与一次性 Key 弹窗）；社区版密钥与用量页面未开始 |
| M6 | 负载均衡、重试/降级、护栏 | 上游故障自动切换，护栏可拦截 | 未开始 |

**当前阶段与详细进度由 `docs/PROGRESS.md` 维护，代理开始工作前须先读该文件确认当前里程碑。**

---

## 13. 参考

- LiteLLM（行为参考）：https://github.com/BerriAI/litellm
- OpenAI API 规范：https://platform.openai.com/docs/api-reference
- Axum 文档：https://docs.rs/axum
- sqlx 迁移：https://docs.rs/sqlx/latest/sqlx/macro.migrate.html
- Anthropic Messages API：https://docs.anthropic.com/en/api/messages
- Gemini generateContent API：https://ai.google.dev/api/generate-content

---

**修订记录**：
- 新建于项目初始化时。
- M1 实现后同步：SQLite 当前存储、环境变量配置、静态 Bearer 鉴权（虚拟密钥顺延至 M3）、gateway-billing 尚未创建、前端已选定 Element Plus 并实现供应商管理页、OpenAPI 代码生成流程、流式错误脱敏、Makefile/脚本实际命令。架构变更（新增 crate、更换核心依赖、修改请求流程）必须同步更新本文件相应章节，并在 PR 描述中注明「AGENTS.md 已更新」。
- 目录资源与独立 Key 同步：新增组织/人员/应用 CRUD 及供应商多对多关联、创建时一次性生成 `gw_` API Key（SHA-256 哈希 + 掩码存储）、数据面 `require_gateway` 按关联供应商限制 `/v1` 路由；更新鉴权/安全红线/里程碑/测试覆盖与前端一次性 Key 弹窗说明。
- 移除静态数据面密钥配置：启动加载、鉴权策略与冒烟脚本均已清理，`/v1/*` 仅接受目录资源生成的 API Key。
- 数据库后端可配置化：`gateway-storage` 引入 SQLx `Any` 驱动，支持 SQLite / MySQL(MariaDB) / PostgreSQL 按 `DATABASE_URL` 前缀自动切换并在对应目录执行嵌入迁移；新增 `migrations/mysql/`、`migrations/postgres/` 初始 schema，兼容各后端占位符、布尔值、大小写不敏感唯一约束与错误映射；SQLite 历史迁移保持不变。
- MCP 统一注册同步：新增 `gateway-mcp` crate（Streamable HTTP 客户端）；`gateway-core` 增加 `McpTool` / `McpServerConfig` / `McpError` / `AppError::Mcp` / MCP SSRF 校验；`gateway-storage` 增加 `mcp_servers` 表（三后端迁移 `20261225090000_create_mcp_servers.sql`）与工具缓存；`gateway-proxy` 增加 `/api/v1/mcp/*` 管理接口、`/v1/mcp*` 数据面目录与统一 JSON-RPC 端点、`AppState` MCP 缓存；前端新增 MCP 服务页、登记/编辑对话框（含连接测试与工具预览）、工具目录与 Schema 预览；更新 API 契约、测试要求、安全红线与里程碑。
- MCP 工具详情弹窗与测试调用同步：新增管理接口 `POST /api/v1/mcp/servers/{id}/tools/call`（`CallMcpToolRequest` / `McpToolCallResponse`，自动附带服务已存访问令牌，失败返回脱敏 200）；前端新增 `McpServerDetailDialog`（工具列表、inputSchema 动态参数表单、JSON 参数预览、调用测试与结果 JSON），MCP 服务页点击服务行 / 服务名打开；同步 OpenAPI、前端生成类型、集成测试与文档。
- A2A 注册中心同步：`gateway-core` 新增 `a2a` 模块（`AgentCard` / `AgentSkill`）与 `DEFAULT_A2A_MAX_AGE_SECS=45` / `DEFAULT_A2A_PRUNE_INTERVAL_SECS=15` 配置常量；`gateway-server` 读取并校验 `GATEWAY_A2A_MAX_AGE_SECS` / `GATEWAY_A2A_PRUNE_INTERVAL_SECS`；`gateway-proxy` 新增 `AppState` 进程内 A2A 注册表与后台 Tokio 清理任务、公共 `/registry/*`、`/a2a/*`、`/.well-known/agent.json`、`/agent.json` 端点（无鉴权）及管理面 `/api/v1/a2a/*`；前端新增 `A2aView`、`A2aAgentDetailDialog`、`api/a2a.ts`、`stores/a2a.ts`，左侧栏「MCP 服务」下新增「A2A 服务」入口；同步 OpenAPI、前端生成类型、`.env.example`、README、PROGRESS、测试覆盖与里程碑说明。
- A2A 调用测试同步：新增 `gateway-a2a` crate（`A2aClient::invoke`，`tasks/send` / `message/send` 回退、文本回复提取、禁用重定向、响应体上限与脱敏错误）；`gateway-core::error` 新增 `A2aError` 与 `AppError::A2a`，`gateway-proxy` 增加错误映射与 `describe_a2a_call_error_zh`、`AppState.a2a_client`、`POST /api/v1/a2a/agents/{*url}` 管理面测试调用接口（`A2aInvokeRequest` / `A2aInvokeResponse`，调用前 SSRF 校验，上游失败 200 + `ok:false` 脱敏）；`A2aAgentDetailDialog` 改为「基础信息」+「调用测试」两个标签页（保留全部既有信息，新增消息输入、技能示例快捷填充、超时设置、调用结果/回复/原始 JSON 展示与重置逻辑）；同步 OpenAPI、前端生成类型、`api/a2a.ts`、集成/单元测试、README、PROGRESS 与里程碑说明。
