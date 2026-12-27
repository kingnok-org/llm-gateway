# 开发进度（PROGRESS）

> 最后更新：2026-12-27

## 当前里程碑

**M1 已完成**，M2 / M4 部分完成。当前可交付能力：

- OpenAI 兼容数据面：
  - `GET /v1/models`：汇总所有已启用供应商的模型（同名模型由最新创建的已启用供应商拥有）。
  - `POST /v1/chat/completions`：非流式与 SSE 流式；按模型名精确路由到已启用的供应商。
- 供应商类型与协议适配：
  - `openai` / `openai_compatible` / `ollama`：OpenAI 兼容协议，请求原样转发，流式 SSE 零缓冲透传。
  - `anthropic`：Messages API 文本对话，请求/响应转换与 SSE → OpenAI chunk 翻译。
  - `gemini`：`generateContent` / `streamGenerateContent?alt=sse` 文本对话，请求/响应/流式转换。
- 管理面：
  - 供应商 CRUD、连通性测试（始终 HTTP 200 + `{ ok, latency_ms, model_count, models, message }`，失败消息脱敏）。
  - 未保存配置探测：`POST /api/v1/providers/test` 返回上游模型名列表，支持编辑时复用已保存密钥。
  - 名称/模型/超时/Base URL 形态校验；DNS 解析后 SSRF 校验（仅 Ollama 允许回环，私网默认拒绝）。
  - 上游 API Key 使用 AES-256-GCM 加密存储，对外仅返回末四位脱敏提示；更新时留空保留原密钥。
  - 写入后立即刷新进程内供应商缓存，无需重启。
  - 组织管理 `/api/v1/organizations`、人员管理 `/api/v1/users`、应用管理 `/api/v1/applications` 全套 CRUD；校验名称唯一、组织编码、邮箱格式与关联引用；删除组织/人员时通过外键 `ON DELETE SET NULL` 自动解除关联。
  - 组织 / 人员 / 应用创建与编辑必须关联至少 1 个已配置供应商（多选，多对多关联表）；供应商删除时自动清理关联。
  - 创建组织 / 人员 / 应用时自动生成独立网关 API Key（`gw_` + 32 字节随机）：明文仅出现在创建响应中一次，数据库仅保存 SHA-256 哈希与末四位掩码；写入 / 更新 / 删除后立即刷新进程内 Key 缓存。
  - MCP 统一注册（`/api/v1/mcp/*`）：
    - MCP 服务 CRUD：按 Streamable HTTP 端点 URL 登记上游，可选 Bearer 访问令牌使用 AES-256-GCM 加密存储，对外仅返回 `auth_token_masked` 末四位；更新时留空保留原令牌，URL 或令牌变化会清空工具缓存并重新发现；名称校验为小写 slug 且不区分大小写唯一（对应工具命名空间前缀）。
    - 新建 / 更新自动尝试 `initialize` → `notifications/initialized` → `tools/list` 发现工具；发现失败仅记录告警、不阻断保存；`POST /api/v1/mcp/servers/{id}/refresh` 手动刷新并持久化工具，失败返回脱敏 `ErrorEnvelope`。
    - 连通性测试 `POST /api/v1/mcp/servers/{id}/test` 与草稿测试 `POST /api/v1/mcp/test`（可复用已保存令牌）始终返回 200 + `{ ok, latency_ms, tool_count, tools, message }`，消息脱敏。
    - 工具测试调用 `POST /api/v1/mcp/servers/{id}/tools/call`（`{ name, arguments? }`）使用已保存端点与解密令牌向已发现工具发起 `tools/call`；始终返回 200 + `{ ok, latency_ms, result, message }`，未知工具 / 非对象参数 400，上游失败 `ok:false` 且消息脱敏，不泄露上游错误体、真实 URL 或令牌；`arguments` 省略或为 null 时按 `{}` 发送。
    - MCP URL 复用 URL 形态校验与 DNS 解析后 SSRF 校验，回环地址对 MCP 服务豁免，私网仍默认拒绝；工具列表 `GET /api/v1/mcp/tools` 支持按 `server_id` 过滤。
  - MCP 数据面（`/v1/mcp*`，需目录资源生成的网关 API Key）：
    - `GET /v1/mcp/servers` 仅返回已启用的 MCP 服务（不含上游 URL 与令牌）；`GET /v1/mcp/tools` 返回 namespaced 为 `{服务名}__{工具名}` 的工具目录。
    - `POST /v1/mcp` 提供无状态统一 Streamable HTTP / JSON-RPC 2.0 入口：`initialize`、通知（202 无响应体）、`ping`、`tools/list`（聚合所有已启用服务）与 `tools/call`（按 `{服务名}__{工具名}` 路由到所属上游并携带其解密令牌）。
    - 未知工具/参数返回 `-32602`、未知方法 `-32601`、解析/批量等非法请求 `-32700`/`-32600`（HTTP 400/200）；上游失败仅返回脱敏 JSON-RPC 错误（`-32603`），不泄露原始响应体、内部 URL 或令牌；停用或删除 MCP 服务后其工具立即隐藏且不可调用。
  - A2A 注册中心（参考 `F:\mya2a\registry\registry_server.py` 与 `python_a2a`）：
    - 公共端点（无需管理员令牌 / 网关 API Key）：`POST /registry/register`（`url` 必填且为 http(s) 地址，同 URL 重复提交覆盖 Agent Card 并刷新 `last_seen`，未提供 `skills[].id` 自动生成 UUID）、`POST /registry/heartbeat`（缺 URL 400、未注册 404）、`POST /registry/unregister`（不存在仍 200 + `success:false`）、`GET /registry/agents`（Agent Card 数组）与 `GET /registry/agents/{url}`（URL 解码后查询，404 `Agent not found`）；兼容端点 `GET /a2a/agents`（`{"agents":[...]}`）、`GET /a2a/health`、`GET /a2a/metadata`、`GET /.well-known/agent.json`、`GET /a2a/agent.json`、`GET /agent.json`（注册中心自身 Agent Card）。
    - 管理面（`GATEWAY_ADMIN_TOKEN`）：`GET /api/v1/a2a/agents`（含 `online`、`last_seen`、`expires_in_secs` 等运行状态）、`GET/DELETE /api/v1/a2a/agents/{url}`、`POST /api/v1/a2a/agents/{url}`（测试调用）、`GET /api/v1/a2a/status`（注册中心卡片、续约窗口、清理周期与在线/待清理数量）。
    - A2A 测试调用：`POST /api/v1/a2a/agents/{url}` 请求 `{ message, timeout_secs? }`（消息非空、超时 1–600 秒默认 60、未注册 404），调用前复用 URL 形态与 DNS 解析后的 SSRF 校验（允许回环、私网默认拒绝）；始终返回 HTTP 200 + `{ ok, latency_ms, state, reply, result, message }`，上游失败 `ok:false`、消息脱敏且不泄露上游响应体或 URL。`gateway-a2a` crate 的 `A2aClient`（reqwest 禁用重定向、响应体上限 4 MiB、`gateway-core::error::A2aError`）依次尝试 `{url}/tasks/send`、`{url}/a2a/tasks/send`，失败时回退到 `{url}` 的 `message/send`（`kind` 与 legacy `type` 两种 part 格式），支持直接以 `/tasks/send` 或 `/a2a/tasks/send` 结尾的端点 URL；从 `artifacts[].parts[]`、`status.message`、agent `message` 或裸 Message `parts` 提取文本回复与 `status.state`。
    - 注册表保存在 `AppState` 进程内 `RwLock<HashMap<String, A2aAgentEntry>>`；后台 Tokio 任务按 `GATEWAY_A2A_PRUNE_INTERVAL_SECS`（默认 15）扫描并清理超过 `GATEWAY_A2A_MAX_AGE_SECS`（默认 45）未续约的 Agent；环境变量必须 > 0。
    - `gateway-core::a2a` 提供兼容 `python_a2a` JSON 字段的 `AgentCard` / `AgentSkill` 模型与默认值（`protocolVersion=0.3.0`、`preferredTransport=JSONRPC`、`version=1.0.0`、`inputModes/outputModes=["text/plain"]`）。
- 存储与多后端：
  - `DATABASE_URL` 按前缀自动选择 SQLite / MySQL(MariaDB) / PostgreSQL（SQLx `Any` 驱动），启动时在对应目录执行嵌入迁移（`migrations/`、`migrations/mysql/`、`migrations/postgres/`）。
  - PostgreSQL 占位符自动转换；各后端大小写不敏感唯一约束、布尔/时间字段与唯一/外键冲突映射统一。
- 安全与错误处理：
  - 管理 API 使用 `GATEWAY_ADMIN_TOKEN` 常数时间比较；数据面仅接受目录资源生成的独立 API Key。
  - 目录资源 API Key 按关联供应商限制 `/v1/models` 与 `/v1/chat/completions` 路由；停用或删除对应资源后密钥立即失效（401），关联供应商被删除后相应模型不可再访问。
  - 所有错误统一为 OpenAI `ErrorEnvelope`；上游原始错误体、内部 URL、堆栈不外泄；流式错误同样脱敏。
- 前端（Vue 3 + Element Plus 管理后台）：
  - 深色侧边栏布局 + 供应商管理页：统计卡片、搜索、状态筛选、骨架屏/空态/错误态、表格、启用开关、测试连接通知、删除确认。
  - 添加/编辑对话框：快速模板（OpenAI / DeepSeek / Anthropic / Gemini / Ollama / 自定义兼容接口）、表单校验、模型标签输入、请求超时、启用状态。
  - 对话框底部「连接测试」按钮：使用当前表单配置探测上游，将获取的模型名自动加入模型列表下拉选项（保留模板建议与手动输入）。
  - 侧边栏「组织与权限」分组：组织管理（`/organizations`）、人员管理（`/users`）、应用管理（`/applications`）页面，均支持统计卡片、搜索、状态筛选、启用开关、添加/编辑对话框与删除确认；应用与人员页面联动选择组织/负责人。
  - 组织 / 人员 / 应用添加与编辑对话框提供供应商多选（至少 1 个）；列表展示关联供应商与脱敏 API Key；创建成功后弹出一次性 API Key 弹窗，支持一键复制并提示密钥仅展示一次。
  - 侧边栏「MCP 服务」页（`/mcp`）：MCP 服务概览统计（总数、已启用、已发现工具、最近发现时间）、搜索与启停筛选、工具数量悬浮预览、令牌脱敏展示、启用开关、测试连接通知、刷新工具、编辑与删除确认、MCP 服务与工具目录前端分页（可选 10 / 20 / 50 行，筛选或每页条数变化自动回到第 1 页）。
  - MCP 服务添加/编辑对话框：名称（slug）/端点 URL/访问令牌（编辑时留空保留）/描述/超时/启用状态校验，支持「连接测试」预览上游握手与发现到的工具；下方「MCP 工具目录」支持按服务筛选与搜索、查看 namespaced 暴露名、只读/破坏性标注、输入参数数量与 JSON Schema 弹窗预览，并提供数据面 `/v1/mcp*` 接入示例。
  - MCP 服务详情弹窗（点击服务行 / 服务名，或点击 MCP 工具目录中的工具行打开并自动激活被点选的工具）：左侧工具列表（搜索、工具名、描述、只读/破坏性标注、手动刷新工具），右侧展示选中工具详情与按 `inputSchema` 动态生成的参数表单（string / enum / number / integer / boolean / 复杂类型 JSON 回退；无 `properties` 时直接编辑 JSON 参数对象）、必填与格式校验、实时 JSON 参数预览与复制；点击「测试工具调用」调用 `POST /api/v1/mcp/servers/{id}/tools/call`（自动附带已存访问令牌，浏览器不接触令牌），展示成功/失败状态、耗时、脱敏消息与可复制的返回结果 JSON。
  - 侧边栏「A2A 服务」页（`/a2a`，位于「MCP 服务」下方）：A2A 注册中心概览（已注册 / 在线 / 待清理数量与续约窗口 / 清理周期）、搜索与状态筛选（全部 / 在线 / 待清理）、前端分页（10 / 20 / 50 行）、点击行或名称打开 `A2aAgentDetailDialog` 详情弹窗、带确认的手动移除；页面内提供外部 Agent 公共接入端点说明与 curl 示例。
  - `A2aAgentDetailDialog` 详情弹窗包含两个标签页：「基础信息」保留 Agent 端点 URL、版本 / 协议 / 传输 / 技能数量 / 首次注册 / 最近心跳 / 续约剩余时间 / 默认模态信息格与技能列表，Agent Card 支持「卡片视图」/「JSON」切换（卡片视图展示能力声明、模态、提供方、文档、认证与技能一览，JSON 可复制）；「调用测试」提供测试消息输入框（支持点击 Agent Card 技能 `examples` 快捷填充）、超时时间（1–600 秒，默认 60）与调用按钮，展示调用状态（成功 / 失败）、`status.state`、耗时、脱敏消息、Agent 文本回复，以及调用的「美观视图」（任务 ID / 状态 / 会话 / 上下文 / 时间、状态消息、产物、消息与元数据）和「JSON」双模式（JSON 可复制）；切换 Agent 或关闭弹窗时重置测试状态并忽略过期响应。
  - 401 自动弹出管理员令牌对话框，令牌保存在 `localStorage` 的 `ai-gateway.admin-token`。
  - API 类型由 `docs/openapi.json` 经 `openapi-typescript` 生成。

## 待办 / 后续里程碑

| 里程碑 | 待办 | 状态 |
|--------|------|------|
| M2 | usage 统计与成本落库；`gateway-billing` crate；流式 usage 汇总 | 未开始 |
| M3 | 虚拟密钥（argon2 哈希、过期、预算）、JWT 管理登录、速率限制（Redis 或进程内） | 部分：目录资源独立 API Key（哈希存储、范围隔离、停用即失效）已实现；通用虚拟密钥管理/JWT/限流未实现 |
| M4 | 模型别名路由、工具调用（tools/functions）、多模态消息、MCP 工具与 LLM 调用打通 | 部分：四类适配器 + 精确模型名路由、MCP 统一注册/目录/统一 JSON-RPC 端点、A2A 注册与发现中心及管理面 Agent 调用测试已实现；别名、LLM 工具调用/多模态、MCP→OpenAI 工具桥接未实现 |
| M5 | 密钥管理页、用量/成本仪表盘（ECharts）、请求日志页 | 部分：供应商、MCP 服务、A2A 服务、组织、人员、应用管理页已完成；密钥管理页与请求日志页未开始 |
| M6 | 负载均衡、重试/降级、护栏、健康检查主动摘除 | 未开始 |

## 已知限制

- 自动测试覆盖 SQLite；MySQL / PostgreSQL 迁移与驱动已接入，但尚未在 CI 中连接真实实例做集成验证。
- 进程内缓存与路由，多实例部署需要共享存储/缓存（Redis 计划 M3）。
- Anthropic / Gemini 适配器尚不支持工具调用、非文本多模态内容、`n > 1`，会返回 400 `unsupported_feature`。
- 尚无 Docker/Compose、CI 配置与基准测试脚本。
- 目录资源 API Key 仅在创建时生成一次，暂不支持查看明文、轮换或重新生成；停用对应资源即可吊销。
- MCP 仅支持 Streamable HTTP 上游（不支持旧版 HTTP+SSE 传输）；统一数据面 `/v1/mcp` 为无状态聚合入口，不支持 resources/prompts，且已启用 MCP 服务对任意有效网关 API Key 可见，暂未按目录资源关联范围隔离；MCP 工具尚未自动注入 `/v1/chat/completions` 的 LLM 工具调用。
- A2A 注册表仅保存在进程内存中，网关重启后清空，多实例部署不共享；公共注册 / 发现端点参照原 Registry 未加鉴权，生产环境需借助反向代理或网络策略限制访问；当前测试调用仅支持管理面文本消息（`POST /api/v1/a2a/agents/{url}`），未在数据面 `/v1/*` 暴露统一 A2A 调用入口，也未代理流式 / 多模态 / 文件任务。

## 验证方式

```bash
# 后端
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 前端
cd frontend
pnpm lint
pnpm typecheck
pnpm build
```

OpenAPI 变更后需重新生成并提交：

```bash
cargo run -p gateway-server -- --dump-openapi docs/openapi.json
cd frontend && pnpm generate:api
```

`docs/openapi.json` 与 `frontend/src/api/schema.d.ts` 需保持同步。
