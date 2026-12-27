# AI Gateway

自托管、高性能的 AI 网关：对外提供 **OpenAI 兼容统一入口**，把请求路由到 OpenAI、Anthropic、Gemini、Ollama 或任意 OpenAI 兼容上游，并提供供应商管理后台、上游密钥静态加密与 SSRF 防护。

- 后端：Rust（Axum 0.8 + Tokio + SQLx（SQLite / MySQL / PostgreSQL）+ reqwest）
- 前端：Vue 3 + TypeScript（strict）+ Vite 5 + Pinia + Element Plus
- 当前进度与后续里程碑见 [`docs/PROGRESS.md`](docs/PROGRESS.md)

## 功能一览

| 能力 | 说明 |
|------|------|
| 数据面 | `GET /v1/models`、`POST /v1/chat/completions`（非流式 + SSE 流式） |
| 协议适配 | OpenAI / OpenAI 兼容 / Ollama 原样透传；Anthropic Messages 与 Gemini `generateContent` 协议转换（文本对话） |
| 管理面 | 供应商 CRUD、连通性测试、启用/停用；组织 / 人员 / 应用 CRUD 与供应商关联；MCP 服务注册、测试、刷新工具与工具目录；A2A 注册中心状态与 Agent 管理；修改即时生效，无需重启 |
| MCP 统一注册 | 按 URL 登记提供 MCP 服务的 Streamable HTTP 端点，自动完成 `initialize` 握手并发现 `tools/list` 工具；数据面提供 `GET /v1/mcp/servers`、`GET /v1/mcp/tools` 目录与统一 JSON-RPC 端点 `POST /v1/mcp`（`initialize`、`ping`、`tools/list`、`tools/call`） |
| A2A 注册中心 | 公共端点供外部 Agent 注册 / 续约 / 心跳 / 注销与发现（`POST /registry/register`、`/registry/heartbeat`、`/registry/unregister`、`GET /registry/agents`，兼容 `/a2a/agents`、`/.well-known/agent.json` 等）；进程内注册表 + 后台 TTL 清理；管理后台「A2A 服务」页查看在线状态、Agent Card / 技能详情并移除；点击 Agent 详情弹窗的「调用测试」标签页可直接向该 Agent 发送文本消息测试 |
| 安全 | 上游 API Key 与 MCP 访问令牌使用 AES-256-GCM 加密存储，仅返回脱敏提示；目录资源创建时生成独立网关 API Key（仅展示一次，按关联供应商限制路由）；Base URL / MCP URL 形态 + DNS 解析后 SSRF 校验；统一脱敏错误格式 |
| 管理后台 | 供应商概览、搜索/筛选、快速模板、模型编辑、测试连接通知；MCP 服务页（统计、搜索/筛选、MCP 服务与工具目录前端分页 10/20/50 行、工具预览、测试/刷新/编辑/删除、添加/编辑对话框与连接测试、点击服务打开工具详情弹窗：按 inputSchema 生成参数表单与 JSON 预览并测试调用、工具目录与 JSON Schema 预览、数据面接入说明）；A2A 服务页（统计、搜索/在线状态筛选、分页、Agent 详情 JSON 与技能查看、手动移除、公共接入说明）；组织 / 人员 / 应用页面支持关联供应商与创建后一次性 API Key 弹窗；401 令牌弹窗 |

## 界面截图

> 以下为管理后台实际页面；点击图片可查看原图。

<table>
  <tr>
    <td align="center" width="50%">
      <a href="images/1.png"><img src="images/1.png" alt="供应商管理：供应商列表、模型、API Key 脱敏与连通性测试" width="100%"></a><br>
      <sub><b>供应商管理</b>：供应商概览、模型列表、连通性测试、启用 / 停用，API Key 仅显示末四位</sub>
    </td>
    <td align="center" width="50%">
      <a href="images/2.png"><img src="images/2.png" alt="MCP 服务：MCP 服务列表与工具目录" width="100%"></a><br>
      <sub><b>MCP 服务</b>：登记 Streamable HTTP 服务并自动发现工具，下方为聚合的 MCP 工具目录</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <a href="images/3.png"><img src="images/3.png" alt="A2A 服务：已注册 Agent 列表与在线状态" width="100%"></a><br>
      <sub><b>A2A 服务</b>：已注册 Agent 列表、在线 / 待清理状态与续约窗口，底部为对外接入说明</sub>
    </td>
    <td align="center" width="50%">
      <a href="images/4.png"><img src="images/4.png" alt="组织管理：组织列表与关联供应商" width="100%"></a><br>
      <sub><b>组织管理</b>：组织列表、关联供应商 / API Key 脱敏展示与启用 / 停用</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <a href="images/5.png"><img src="images/5.png" alt="人员管理：人员列表、所属组织与角色" width="100%"></a><br>
      <sub><b>人员管理</b>：人员列表、所属组织、角色与关联供应商</sub>
    </td>
    <td align="center" width="50%">
      <a href="images/6.png"><img src="images/6.png" alt="应用管理：应用列表、所属组织与负责人" width="100%"></a><br>
      <sub><b>应用管理</b>：应用列表、所属组织、负责人与关联供应商</sub>
    </td>
  </tr>
</table>

## 快速开始

### 前置要求

- Rust（edition 2024，建议 1.85+；开发环境使用 1.100）
- Node.js 20+ 与 **pnpm**（开发环境使用 pnpm 12）
- Windows PowerShell（仓库脚本为 `.ps1`；也可在 macOS/Linux 上手动执行等价命令）

### 1. 生成 `.env`

```powershell
pwsh -File scripts/bootstrap.ps1
```

脚本会随机生成 `GATEWAY_MASTER_KEY`（32 字节 Base64）、`GATEWAY_ADMIN_TOKEN` 并写入根目录 `.env`（已被 git 忽略）。已存在 `.env` 时默认不覆盖；`-Force` 会重新生成（**更换主密钥后，数据库中已加密的上游 API Key 将无法解密**）。

脚本结束时会在终端打印管理员令牌，请保存：

- **Admin token**：登录管理后台时粘贴；调用数据面 `/v1/*` 时使用在组织 / 人员 / 应用创建后生成的一次性网关 API Key。

### 2. 启动后端

```powershell
cargo run -p gateway-server
# 或：pwsh -File scripts/dev-backend.ps1
```

启动时会根据 `DATABASE_URL` 自动选择数据库后端并执行对应迁移，默认使用 SQLite 文件 `data/gateway.db`（文件与目录自动创建），监听 `http://127.0.0.1:8080`。

### 3. 启动管理后台

```powershell
cd frontend
pnpm install
pnpm dev
```

打开 `http://localhost:5173`，首次加载会提示输入管理员令牌（`GATEWAY_ADMIN_TOKEN`）。令牌仅保存在当前浏览器的 `localStorage` 中。

在「供应商管理」页点击「添加供应商」：

1. 选择快速模板（OpenAI / DeepSeek / Anthropic / Gemini / Ollama / 自定义兼容接口），或手动填写；
2. 填写上游 Base URL、API Key（Ollama 等本地服务可留空）；
3. 添加模型名（支持直接输入自定义模型名）；
4. 保存后，在「组织管理 / 人员管理 / 应用管理」中创建资源并关联该供应商，获取一次性生成的 API Key 后即可通过 `/v1` 调用；
5. 在「MCP 服务」页登记上游 MCP Streamable HTTP 端点（可填写 Bearer 访问令牌），保存后自动发现工具；其他用户使用上一步的网关 API Key 即可通过 `/v1/mcp/servers`、`/v1/mcp/tools` 与 `/v1/mcp` 查看和调用已启用的 MCP 服务；
6. 在「A2A 服务」页查看外部 Agent 的注册情况：外部 Agent 通过公共端点 `POST /registry/register` 自动注册并周期续约（心跳），后台按续约窗口清理离线 Agent；点击 Agent 可查看完整 Agent Card、技能列表与原始 JSON，在「调用测试」标签页可直接向该 Agent 发送文本消息测试并获得回复，也可手动移除。

## 一键 curl 冒烟测试

在后端已启动的前提下，可直接运行脚本（自动读取 `.env` 中的管理员令牌，并创建临时供应商与临时组织生成 API Key，全部请求均通过 `curl.exe` 发出）：

```powershell
# 默认针对本机 Ollama：http://localhost:11434/v1 + llama3.2
pwsh -File scripts/smoke-curl.ps1

# 也可测试任意上游，例如 OpenAI 兼容接口
pwsh -File scripts/smoke-curl.ps1 `
  -ProviderKind openai_compatible `
  -UpstreamBaseUrl https://api.deepseek.com/v1 `
  -ApiKey '<上游 API Key>' `
  -Model deepseek-chat
```

脚本会依次验证：`/healthz`、管理 API 未授权 401 / 授权 200、创建临时供应商、创建临时组织并获取一次性 API Key、连通性测试、`/v1/models` 鉴权与模型列表、非流式对话、流式 SSE、更新并停用、自动清理临时组织与临时供应商。加 `-KeepProvider` 可保留临时供应商与组织用于手动调试。

## 环境变量

完整示例见 [`.env.example`](.env.example)。所有变量都在启动时由 `gateway-server` 读取，真实环境变量优先于 `.env`。

| 变量 | 默认值 | 说明 |
|------|--------|------|
| `GATEWAY_HOST` | `127.0.0.1` | 监听地址 |
| `GATEWAY_PORT` | `8080` | 监听端口 |
| `DATABASE_URL` | `sqlite://data/gateway.db` | 数据库连接串，按前缀自动选择后端：`sqlite://`、`mysql://`（或 `mariadb://`）、`postgres://`（或 `postgresql://`）；迁移按后端自动执行。SQLite 文件与父目录自动创建；远程数据库需提前创建，推荐使用 TLS 连接参数 |
| `GATEWAY_MASTER_KEY` | **必填** | 32 字节随机数的标准 Base64，用于 AES-256-GCM 加密上游 API Key |
| `GATEWAY_ADMIN_TOKEN` | 空 | 管理 API `/api/v1/*` 的 Bearer Token；为空则不鉴权（仅本地开发） |
| — | — | `/v1/*` 仅接受在组织 / 人员 / 应用创建时生成的独立 API Key（创建响应一次性返回，按关联供应商限制范围） |
| `GATEWAY_ALLOW_PRIVATE_UPSTREAMS` | `false` | 是否允许上游指向内网/回环地址；`true` 会关闭 SSRF 私网防护，仅限本地开发 |
| `GATEWAY_CORS_ORIGINS` | `http://localhost:5173,http://127.0.0.1:5173` | 允许跨域的管理 API 来源，逗号分隔；`*` 表示任意来源 |
| `GATEWAY_MAX_BODY_BYTES` | `10485760`（10 MiB） | 请求体大小上限 |
| `GATEWAY_A2A_MAX_AGE_SECS` | `45` | A2A Agent 超过该秒数未重新注册或心跳即视为离线，并由后台清理（必须 > 0） |
| `GATEWAY_A2A_PRUNE_INTERVAL_SECS` | `15` | A2A 注册中心后台清理任务的扫描间隔秒数（必须 > 0） |
| `GATEWAY_LOG_FORMAT` | `pretty` | 设为 `json` 输出 JSON 日志 |

> 说明：默认拒绝指向私网/链路本地/CGNAT/保留地址的上游 Base URL；回环地址仅 `ollama` 类型与 MCP 服务端点允许。

### 数据库后端切换

仓库支持 SQLite、MySQL 8+（含 MariaDB）与 PostgreSQL，使用 SQLx 运行时通用驱动，无需重新编译：

```dotenv
# 默认：嵌入式 SQLite，适合单实例与本地开发
DATABASE_URL=sqlite://data/gateway.db

# MySQL / MariaDB
# DATABASE_URL=mysql://gateway:password@127.0.0.1:3306/ai_gateway

# PostgreSQL
# DATABASE_URL=postgres://gateway:password@127.0.0.1:5432/ai_gateway
```

- 启动时按 `DATABASE_URL` 前缀选择后端并执行对应目录的嵌入迁移：SQLite 为 `migrations/`，MySQL 为 `migrations/mysql/`，PostgreSQL 为 `migrations/postgres/`。
- 不同后端是彼此独立的数据库；切换后端前请通过管理 API 或前端重新录入供应商与目录配置。
- MySQL 建议使用 `utf8mb4` 数据库与 `utf8mb4_unicode_ci` 排序规则；远程数据库连接请按部署环境在 URL 中配置 TLS 参数，不要把密码提交到仓库。
- 自动测试默认使用内存 SQLite；MySQL / PostgreSQL 需要准备可达实例后通过对应 `DATABASE_URL` 启动验证。

## API 示例

以下示例假设后端运行在 `http://127.0.0.1:8080`。

### 查看可用模型

```bash
curl http://127.0.0.1:8080/v1/models \
  -H "Authorization: Bearer <你的网关 API Key>"
```

返回汇总自已启用供应商的模型列表。若多个已启用供应商包含同名模型，由最新创建的供应商接管。使用组织 / 人员 / 应用生成的 API Key 时，仅返回其关联供应商下的模型，且只能路由到这些供应商中已启用的模型。

### 非流式对话

```bash
curl http://127.0.0.1:8080/v1/chat/completions \
  -H "Authorization: Bearer <你的网关 API Key>" \
  -H "Content-Type: application/json" \
  -d '{
    "model": "deepseek-chat",
    "messages": [{"role": "user", "content": "你好"}]
  }'
```

### 流式对话（SSE）

```bash
curl -N http://127.0.0.1:8080/v1/chat/completions \
  -H "Authorization: Bearer <你的网关 API Key>" \
  -H "Content-Type: application/json" \
  -d '{
    "model": "deepseek-chat",
    "stream": true,
    "messages": [{"role": "user", "content": "写一首关于秋天的短诗"}]
  }'
```

OpenAI 兼容上游的 SSE 数据块会零缓冲原样透传；Anthropic / Gemini 的流式事件会翻译为 OpenAI `chat.completion.chunk` 并以 `data: [DONE]` 结束。

### 管理 API

管理 API 使用 `Authorization: Bearer <GATEWAY_ADMIN_TOKEN>`：

| 方法 | 路径 | 说明 |
|------|------|------|
| `GET` | `/api/v1/providers` | 列出所有供应商（按创建时间倒序） |
| `POST` | `/api/v1/providers` | 创建供应商 |
| `GET` | `/api/v1/providers/{id}` | 获取单个供应商 |
| `PUT` | `/api/v1/providers/{id}` | 更新供应商；`api_key` 省略或为空字符串时保留原密钥 |
| `DELETE` | `/api/v1/providers/{id}` | 删除供应商 |
| `POST` | `/api/v1/providers/test` | 用未保存的表单配置探测上游，返回 `{ ok, latency_ms, model_count, models, message }`（编辑时可传 `provider_id` 复用已保存密钥） |
| `POST` | `/api/v1/providers/{id}/test` | 探测已保存供应商的连通性，始终返回 HTTP 200 + `{ ok, latency_ms, model_count, models, message }` |
| `GET` / `POST` | `/api/v1/organizations` | 列出 / 创建组织（名称与编码不区分大小写唯一；`provider_ids` 至少 1 个） |
| `GET` / `PUT` / `DELETE` | `/api/v1/organizations/{id}` | 查看 / 更新（含关联供应商）/ 删除组织；删除后关联人员与应用的组织引用自动置空 |
| `GET` / `POST` | `/api/v1/users` | 列出 / 创建人员（邮箱不区分大小写唯一，可关联 `organization_id`；`provider_ids` 至少 1 个） |
| `GET` / `PUT` / `DELETE` | `/api/v1/users/{id}` | 查看 / 更新（含关联供应商）/ 删除人员；删除后其负责的应用 `owner_id` 自动置空 |
| `GET` / `POST` | `/api/v1/applications` | 列出 / 创建应用（名称不区分大小写唯一，可关联组织与负责人；`provider_ids` 至少 1 个） |
| `GET` / `PUT` / `DELETE` | `/api/v1/applications/{id}` | 查看 / 更新（含关联供应商）/ 删除应用 |
| `GET` / `POST` | `/api/v1/mcp/servers` | 列出 / 登记 MCP 服务（名称是小写 slug 且不区分大小写唯一；`url` 为 Streamable HTTP 端点；`auth_token` 加密存储，仅返回末四位脱敏提示） |
| `GET` / `PUT` / `DELETE` | `/api/v1/mcp/servers/{id}` | 查看 / 更新 / 删除 MCP 服务；更新时 `auth_token` 省略或为空字符串保留原令牌，URL 或令牌变化会清空缓存工具并重新发现 |
| `POST` | `/api/v1/mcp/servers/{id}/refresh` | 重新调用上游 `initialize` + `tools/list` 并持久化工具列表；失败返回脱敏 `ErrorEnvelope`（502/504/429/400） |
| `POST` | `/api/v1/mcp/servers/{id}/test` | 用已保存配置探测 MCP 服务连通性，始终返回 HTTP 200 + `{ ok, latency_ms, tool_count, tools, message }` |
| `POST` | `/api/v1/mcp/servers/{id}/tools/call` | 用已保存配置测试调用某个已发现工具（`{ name, arguments? }`），自动附带已存访问令牌；始终返回 HTTP 200 + `{ ok, latency_ms, result, message }`，上游失败 `ok:false` 且消息脱敏 |
| `POST` | `/api/v1/mcp/test` | 用未保存的表单配置探测 MCP 服务；`mcp_server_id` 可在未填 `auth_token` 时复用已保存令牌 |
| `GET` | `/api/v1/mcp/tools` | 列出所有已登记 MCP 服务发现的工具，可按 `server_id` 过滤 |
| `GET` | `/api/v1/a2a/agents` | 列出已注册 A2A Agent，含 `online`、`last_seen`、`expires_in_secs` 与完整 `card` |
| `GET` / `DELETE` | `/api/v1/a2a/agents/{url}` | 查看单个已注册 Agent / 立即移除（`url` 需 URL 编码） |
| `POST` | `/api/v1/a2a/agents/{url}` | 测试调用已注册 Agent（`{ message, timeout_secs? }`，`url` 需 URL 编码，超时 1–600 秒默认 60）；始终返回 HTTP 200 + `{ ok, latency_ms, state, reply, result, message }`，上游失败 `ok:false` 且消息脱敏 |
| `GET` | `/api/v1/a2a/status` | 查看注册中心自身 Agent Card、续约窗口、清理周期与在线 / 待清理数量 |

创建示例：

```bash
curl http://127.0.0.1:8080/api/v1/providers \
  -H "Authorization: Bearer <你的管理员令牌>" \
  -H "Content-Type: application/json" \
  -d '{
    "name": "DeepSeek 生产",
    "kind": "openai_compatible",
    "base_url": "https://api.deepseek.com/v1",
    "api_key": "<上游 API Key>",
    "models": ["deepseek-chat", "deepseek-reasoner"],
    "timeout_secs": 60,
    "enabled": true
  }'
```

响应中的 `api_key_masked` 仅显示末四位（例如 `••••••••5678`），不会返回明文。

创建组织 / 人员 / 应用时，除 `provider_ids`（至少 1 个已配置供应商）外无需传入密钥；创建成功响应会一次性返回自动生成的独立 `api_key`（`gw_` 前缀）。该密钥仅在创建响应中出现，后续列表 / 详情 / 更新仅返回 `api_key_masked`。密钥可用于 `/v1/models` 与 `/v1/chat/completions`，访问范围限定为所关联供应商；停用或删除对应资源后密钥立即失效。

- 完整 OpenAPI 文档：`docs/openapi.json`，或运行后访问 `GET /api-docs/openapi.json`。
- 健康检查：`GET /healthz`。

### MCP 统一注册与调用

管理员登记一个上游 MCP 服务（Streamable HTTP 端点）：

```bash
curl http://127.0.0.1:8080/api/v1/mcp/servers \
  -H "Authorization: Bearer <你的管理员令牌>" \
  -H "Content-Type: application/json" \
  -d '{
    "name": "docs-hub",
    "description": "内部文档检索工具",
    "url": "https://mcp.example.com/mcp",
    "auth_token": "<上游 MCP 访问令牌>",
    "timeout_secs": 30,
    "enabled": true
  }'
```

响应返回脱敏后的 `auth_token_masked` 与自动发现的 `tools`；工具名在数据面统一按 `{服务名}__{工具名}` 暴露。上游不可达时登记仍会成功（`tools` 为空），之后可点击「刷新」或调用 `POST /api/v1/mcp/servers/{id}/refresh` 重试。

其他用户使用目录资源生成的网关 API Key 查看目录并调用工具：

```bash
# 已启用的 MCP 服务（不返回上游 URL 与访问令牌）
curl http://127.0.0.1:8080/v1/mcp/servers \
  -H "Authorization: Bearer <你的网关 API Key>"

# 已发现的 MCP 工具（namespaced 暴露名）
curl http://127.0.0.1:8080/v1/mcp/tools \
  -H "Authorization: Bearer <你的网关 API Key>"

# 统一 MCP Streamable HTTP / JSON-RPC 2.0 端点
curl http://127.0.0.1:8080/v1/mcp \
  -H "Authorization: Bearer <你的网关 API Key>" \
  -H "Content-Type: application/json" \
  -d '{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}'

curl http://127.0.0.1:8080/v1/mcp \
  -H "Authorization: Bearer <你的网关 API Key>" \
  -H "Content-Type: application/json" \
  -d '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"docs-hub__search","arguments":{"query":"部署说明"}}}'
```

统一端点支持 `initialize`、`ping`、`tools/list`（聚合所有已启用 MCP 服务的工具）与 `tools/call`（按 `{服务名}__{工具名}` 路由到对应上游）；通知类请求返回 `202` 无响应体，未知方法/参数返回标准 JSON-RPC 错误，上游失败仅返回脱敏错误消息。

MCP 服务页点击服务行 / 服务名，或点击 MCP 工具目录中的工具行，会打开「MCP 服务详情」弹窗并自动激活被点选的工具：左侧列出并搜索该服务的工具，选择工具后右侧按其 `inputSchema` 生成参数表单、实时展示请求参数 JSON，并可点击「测试工具调用」直接测试（查看 JSON Schema 的按钮不会触发弹窗）。测试调用走 `POST /api/v1/mcp/servers/{id}/tools/call`，由网关自动附带该服务登记时保存的访问令牌（如已配置），令牌不会暴露给浏览器：

```bash
curl http://127.0.0.1:8080/api/v1/mcp/servers/<id>/tools/call \
  -H "Authorization: Bearer <你的管理员令牌>" \
  -H "Content-Type: application/json" \
  -d '{"name":"search","arguments":{"query":"部署说明"}}'
```

### A2A Agent 注册中心

参考 `python_a2a` 的 Registry 行为，网关提供公共的 A2A 注册与发现端点（**无需管理员令牌或网关 API Key**），供外部 Agent 注册和互相发现：

| 方法 | 路径 | 说明 |
|------|------|------|
| `POST` | `/registry/register` | 提交 Agent Card 注册或续约；`url` 必填且须为 http(s) 地址，同一 URL 重复提交会覆盖卡片并刷新 `last_seen`（返回 `{"success":true}` 或 400 + `error`） |
| `POST` | `/registry/heartbeat` | `{"url":"..."}` 刷新心跳；缺少 URL 返回 400，未注册返回 404 |
| `POST` | `/registry/unregister` | `{"url":"..."}` 注销 Agent；URL 不存在时返回 200 且 `success:false` |
| `GET` | `/registry/agents` | 返回已注册 Agent Card 的 JSON 数组（按最近心跳倒序） |
| `GET` | `/registry/agents/{url}` | 将 Agent URL 编码后按端点查询单个卡片；未找到返回 404 `{"error":"Agent not found"}` |
| `GET` | `/a2a/agents` | Google A2A 兼容的 `{"agents":[...]}` 列表 |
| `GET` | `/a2a/health`、`/a2a/metadata` | 健康检查 `{"status":"ok"}` 与注册中心元数据 |
| `GET` | `/.well-known/agent.json`、`/a2a/agent.json`、`/agent.json` | 返回注册中心自身的 Agent Card（`Central Agent Registry`） |

注册示例（`python_a2a` 的 `DiscoveryClient` 会自动周期注册与续约，也可用 curl 手动接入）：

```bash
# 注册或续约
curl -X POST http://127.0.0.1:8080/registry/register \
  -H "Content-Type: application/json" \
  -d '{
    "name": "MathAgent",
    "description": "数学计算 Agent",
    "url": "http://localhost:5001",
    "skills": [{ "name": "add", "description": "计算两个整数之和" }]
  }'

# 心跳续约
curl -X POST http://127.0.0.1:8080/registry/heartbeat \
  -H "Content-Type: application/json" \
  -d '{"url":"http://localhost:5001"}'

# 发现所有已注册 Agent
curl http://127.0.0.1:8080/registry/agents

# 注销
curl -X POST http://127.0.0.1:8080/registry/unregister \
  -H "Content-Type: application/json" \
  -d '{"url":"http://localhost:5001"}'
```

- Agent Card 字段兼容 `python_a2a`：`name`、`description`、`url`、`version`、`protocolVersion`（默认 `0.3.0`）、`preferredTransport`（默认 `JSONRPC`）、`capabilities`、`defaultInputModes` / `defaultOutputModes`（默认 `text/plain`）、`skills`（未提供 `id` 时自动生成 UUID）、`provider`、`documentationUrl`、`authentication`。
- 注册表保存在网关进程内存中，重启后需要外部 Agent 重新注册（`python_a2a` 客户端会自动周期注册）；超过 `GATEWAY_A2A_MAX_AGE_SECS` 未续约的 Agent 会在下一次后台清理（间隔 `GATEWAY_A2A_PRUNE_INTERVAL_SECS`）时移除。
- 管理后台「A2A 服务」页（`/a2a`，位于左侧栏「MCP 服务」下方）展示统计、在线 / 待清理状态、搜索与筛选、分页；点击 Agent 行或名称打开详情弹窗，包含「基础信息」（Agent Card 卡片视图 / JSON 双模式、技能列表）与「调用测试」两个标签页；「调用测试」可输入消息或点击技能示例快捷填充，调用 `POST /api/v1/a2a/agents/{url}` 经网关向 Agent 发送文本消息，展示调用状态、耗时、脱敏消息、Agent 文本回复与结果的美观视图 / JSON 双模式（JSON 可复制）；弹窗底部也可手动移除 Agent。
- A2A 测试调用由 `gateway-a2a` crate 的 `A2aClient` 发起（禁用自动重定向、限制响应体大小、错误不携带上游响应体或 URL）：依次尝试 `python_a2a` 兼容端点 `{url}/tasks/send` 与 `{url}/a2a/tasks/send`，返回 404/405/400/422 或可重试 JSON-RPC 错误（`-32601`/`-32602`）时回退到 `{url}` 的 Google A2A `message/send` JSON-RPC 请求；若登记的 URL 本身以 `/tasks/send` 或 `/a2a/tasks/send` 结尾则直接调用。调用前复用 URL 形态校验与 DNS 解析后 SSRF 校验（回环地址允许，私网默认拒绝，`GATEWAY_ALLOW_PRIVATE_UPSTREAMS=true` 时跳过），空消息 / 超时越界 / 未注册 Agent 分别返回 400 / 400 / 404。

## 协议能力边界

- `openai` / `openai_compatible` / `ollama`：请求 JSON 原样转发到 `{Base URL}/chat/completions`（连通性测试调用 `{Base URL}/models`），能力取决于上游。
- `anthropic`：调用 `{Base URL}/v1/messages`，支持文本消息、`system` 提示、常用采样参数、非流式与流式。遇到 `tools`/`functions`、工具消息、非文本多模态内容、`n > 1` 时返回 HTTP 400（`unsupported_feature`）。
- `gemini`：调用 `{Base URL}/v1beta/models/{model}:generateContent` 或 `:streamGenerateContent?alt=sse`，能力边界同上。
- MCP：仅支持 **Streamable HTTP**（JSON-RPC 2.0 over HTTP POST，JSON 或 SSE 响应）；客户端流程为 `initialize` → `notifications/initialized` → `tools/list`（支持 `nextCursor` 分页）→ `tools/call`。统一数据面端点 `/v1/mcp` 为无状态聚合入口，不代理 MCP resources/prompts；所有已启用 MCP 服务对任何有效网关 API Key 可见（暂未按目录资源关联范围隔离）。
- A2A：实现**进程内 Agent 注册与发现中心**（注册 / 心跳 / 注销 / 发现及兼容的 Agent Card 端点）与**管理面测试调用**（`POST /api/v1/a2a/agents/{url}`，支持 `python_a2a` `tasks/send` 与 Google A2A `message/send`，仅支持文本消息测试）；数据面 `/v1/*` 暂未开放统一 A2A 调用入口，重启后注册表清空。

## 错误格式

所有对外错误统一为 OpenAI 错误结构：

```json
{
  "error": {
    "message": "上游服务暂时不可用，请稍后重试",
    "type": "upstream_error",
    "code": "upstream_unavailable",
    "param": null
  }
}
```

不会向客户端返回上游原始错误体、内部 URL 或堆栈信息。流开始后上游出错时，会返回脱敏的 SSE `error` 事件并以 `data: [DONE]` 结束。

## 开发与校验

```bash
# 后端校验
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 前端校验
cd frontend
pnpm lint
pnpm typecheck
pnpm build
```

使用 GNU make 时可执行 `make check` 一次运行全部校验。

### 重新生成 OpenAPI 与前端类型

后端 API 变更后：

```powershell
pwsh -File scripts/generate-api.ps1
# 等价于：
cargo run -p gateway-server -- --dump-openapi docs/openapi.json
cd frontend && pnpm generate:api
```

`frontend/src/api/schema.d.ts` 由脚本生成，请勿手工编辑。

### 测试说明

- 所有上游 HTTP 测试使用 `wiremock` 本地 mock，**禁止**在测试中访问真实 LLM API。
- 后端集成测试覆盖管理 API 鉴权、CRUD/脱敏/密钥保留与轮换、连通性测试、SSRF 校验、`/v1` 鉴权、目录资源关联供应商与生成的 Key 权限隔离、模型列表、非流式/流式转发、上游错误脱敏、MCP 服务登记/令牌脱敏与保留/工具发现与刷新/管理面工具测试调用（自动附带已存令牌、轮换生效、失败脱敏与参数校验）/统一 JSON-RPC 端点及错误脱敏与参数校验；A2A 注册中心公共注册 / 重复注册续约 / 心跳 / 注销 / 发现 / 404 与 400 校验 / TTL 清理，管理面鉴权、列表、详情、移除与状态接口，以及 A2A Agent 测试调用（`python_a2a` `tasks/send` 成功解析 artifacts 回复、Google A2A `message/send` 回退、空消息 / 超时 / 畸形 JSON 校验、未开启私网上游时拒绝私网目标 400、未注册 Agent 404、上游失败 HTTP 200 + `ok:false` 且脱敏不含泄漏标记与上游 URL）。
- 供应商 fixture 位于 `crates/gateway-providers/tests/fixtures/{openai,anthropic,gemini}/`；MCP 客户端测试使用 `wiremock` 覆盖握手、Bearer 鉴权、会话头、分页、SSE 响应、工具调用与失败脱敏。

## 仓库结构

```
crates/
  gateway-core/        领域模型、错误、配置结构、加密、URL/SSRF 工具（无 IO）
  gateway-auth/        Bearer Token 校验、目录资源 API Key 生成与哈希
  gateway-mcp/         MCP Streamable HTTP 客户端（握手、工具发现、工具调用、脱敏错误）
  gateway-a2a/         A2A 调用客户端（tasks/send 与 message/send 回退、文本回复提取、脱敏错误）
  gateway-storage/     可配置数据库仓储层（SQLite / MySQL / PostgreSQL）与迁移
  gateway-providers/   Provider trait、registry、各协议适配器与 SSE 解析
  gateway-proxy/       Axum 路由、中间件、DTO、handler、AppState、OpenAPI
  gateway-server/      可执行入口：环境配置、tracing、迁移、优雅退出、--dump-openapi
migrations/            SQLx 迁移（根目录 SQLite；mysql/ 与 postgres/ 为对应后端，启动时自动执行）
frontend/              Vue 3 管理后台
scripts/               PowerShell 开发脚本
docs/                  OpenAPI 文档与开发进度
```

依赖方向严格单向：`gateway-server → gateway-proxy → {gateway-providers, gateway-mcp, gateway-auth, gateway-storage}`，所有 crate 依赖 `gateway-core`；`gateway-core` 不依赖任何 IO crate。详细规范见 [`AGENTS.md`](AGENTS.md)。

## 安全提示

- 不要提交 `.env`、`data/` 数据库文件或任何真实密钥。
- 生产环境必须设置 `GATEWAY_ADMIN_TOKEN`，并保持 `GATEWAY_ALLOW_PRIVATE_UPSTREAMS=false`；`/v1/*` 仅接受目录资源生成的 API Key。
- A2A 公共注册与发现端点（`/registry/*`、`/a2a/*`、`/agent.json`、`/.well-known/agent.json`）参照原 Registry 设计无需鉴权；生产环境如需限制外部写入，应通过反向代理 / 网络策略进行访问控制，管理接口 `/api/v1/a2a/*` 仍受管理员令牌保护。
- MCP 上游访问令牌与供应商 API Key 一样使用 `GATEWAY_MASTER_KEY` 加密存储；对外仅返回末四位脱敏提示，上游错误体与真实端点不会泄露给数据面调用方。
- 妥善保管 `GATEWAY_MASTER_KEY`；更换主密钥会使已保存的上游 API Key 无法解密，需要重新录入。
- 组织 / 人员 / 应用创建时生成的 API Key 仅展示一次（数据库仅保存 SHA-256 哈希与末四位掩码）；请及时保存，遗失后目前需重新创建资源。
- 生产环境建议设置 `GATEWAY_LOG_FORMAT=json` 接入日志采集，且不要开启会记录请求体的 debug 级别日志。

## 后续计划

社区版 M2（usage/成本落库）、M3（虚拟密钥、JWT、限流）、M4（模型别名、工具调用、多模态）、M5（用量仪表盘）、M6（负载均衡、重试降级、护栏）详见 [`docs/PROGRESS.md`](docs/PROGRESS.md)。