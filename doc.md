# 项目说明

## 网关转发层级分析：L7 应用层转发

**结论：当前 Rust 后端网关做的是应用层转发（L7，HTTP 反向代理 / API 网关），不是网络层转发（L3），也不是简单的传输层 TCP 转发（L4）。**

### 代码依据

- `gateway-server` 使用 `tokio::net::TcpListener` 与 `axum::serve` 监听端口，接收并解析 HTTP 请求。
- 请求经过 Axum 路由与中间件：管理面鉴权、`request-id`、CORS、请求体大小限制等。
- handler 在应用层处理业务语义：
  - 校验管理员令牌或目录资源生成的网关 API Key；
  - 读取并校验 JSON 中的 `model`、`messages`、`stream` 等字段；
  - 按模型名在供应商缓存中解析路由；
  - 在 Anthropic / Gemini 适配器中进行请求、响应与 SSE 事件协议转换；
  - 对 OpenAI 兼容上游原样转发载荷并逐块透传 SSE；
  - MCP 部分解析 JSON-RPC 2.0，处理 `initialize`、`notifications/initialized`、`tools/list`、`tools/call`。
- 上游调用由 `reqwest::Client` 重新发起独立的 HTTP 请求，并附带解密后的上游 API Key 或 MCP 访问令牌。

因此，客户端到网关、网关到上游是**两条独立的 HTTP 连接**；网关接收、处理、改造并重新发送 HTTP 请求与响应，并不会转发原始 IP 数据包或透传 TCP 连接。

### 与 L3 / L4 / L7 的对比

| 类型 | 行为 | 当前网关 |
|------|------|----------|
| L3 网络层转发 | IP 路由、NAT、原始数据包转发 | ❌ 不支持 |
| L4 传输层代理 | 按 TCP/UDP 端口透传连接，不解析 HTTP | ❌ 不是这种模式 |
| L7 应用层转发 | 解析 HTTP、JSON、SSE，按内容路由并改造协议 | ✅ 当前模式 |

### 补充说明

- 即使 `openai` 适配器将请求 JSON“原样透传”、SSE“零缓冲逐块透传”，也只是 **HTTP 应用层载荷的直接转发**，仍然属于 L7。
- 当前 `gateway-server` 直接监听明文 HTTP；生产环境如果在前方使用 Nginx、Ingress、ALB 做 TLS 终止，整条链路依然是 L7。
- 如果未来需要 L3 / L4 转发，需要采用完全不同的实现机制（如 eBPF/XDP、TPROXY、NAT、TUN 或四层代理）；这类转发无法直接实现按模型路由、协议转换、密钥注入、MCP JSON-RPC 处理等应用层能力。
