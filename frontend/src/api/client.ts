import axios from 'axios'

const TOKEN_STORAGE_KEY = 'ai-gateway.admin-token'

/** Normalized, UI-friendly view of an API failure. */
export interface ApiErrorInfo {
  /** HTTP status, or `null` when the request never reached the gateway. */
  status: number | null
  /** Human readable, sanitized message safe to show to the operator. */
  message: string
  /** Gateway error code, when the response used the OpenAI error envelope. */
  code: string | null
  /** Gateway error type, when available. */
  type: string | null
}

/** Error thrown by every API helper in `src/api`. */
export class ApiRequestError extends Error {
  readonly info: ApiErrorInfo

  constructor(info: ApiErrorInfo) {
    super(info.message)
    this.name = 'ApiRequestError'
    this.info = info
  }
}

/** Read the persisted admin token. */
export function readAdminToken(): string {
  try {
    return window.localStorage.getItem(TOKEN_STORAGE_KEY)?.trim() ?? ''
  } catch {
    return ''
  }
}

/** Persist the admin token; an empty value removes it. */
export function writeAdminToken(token: string): void {
  const trimmed = token.trim()
  try {
    if (trimmed) {
      window.localStorage.setItem(TOKEN_STORAGE_KEY, trimmed)
    } else {
      window.localStorage.removeItem(TOKEN_STORAGE_KEY)
    }
  } catch {
    // Storage can be unavailable in private browsing; the in-memory store still works.
  }
}

type UnauthorizedHandler = () => void
let unauthorizedHandler: UnauthorizedHandler | null = null

/** Register the callback invoked whenever the admin API answers 401. */
export function setUnauthorizedHandler(handler: UnauthorizedHandler): void {
  unauthorizedHandler = handler
}

export const http = axios.create({
  baseURL: '',
  timeout: 30000,
  headers: {
    Accept: 'application/json',
  },
})

http.interceptors.request.use((config) => {
  const token = readAdminToken()
  if (token) {
    config.headers.set('Authorization', `Bearer ${token}`)
  }
  return config
})

http.interceptors.response.use(
  (response) => response,
  (error: unknown) => {
    const info = normalizeAxiosError(error)
    if (info.status === 401) {
      unauthorizedHandler?.()
    }
    return Promise.reject(new ApiRequestError(info))
  },
)

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null
}

function readEnvelope(data: unknown): { message: string; code: string | null; type: string | null } | null {
  if (!isRecord(data) || !isRecord(data.error)) {
    return null
  }
  const { message, code, type } = data.error
  if (typeof message !== 'string' || message.length === 0) {
    return null
  }
  return {
    message,
    code: typeof code === 'string' ? code : null,
    type: typeof type === 'string' ? type : null,
  }
}

function normalizeAxiosError(error: unknown): ApiErrorInfo {
  if (error instanceof ApiRequestError) {
    return error.info
  }
  if (axios.isAxiosError(error)) {
    const status = error.response?.status ?? null
    const envelope = readEnvelope(error.response?.data)
    if (envelope) {
      return { status, ...envelope }
    }
    if (status !== null) {
      return {
        status,
        message: `请求失败（HTTP ${status}）`,
        code: null,
        type: null,
      }
    }
    if (error.code === 'ECONNABORTED') {
      return { status: null, message: '请求超时，请确认网关服务是否正常运行', code: 'timeout', type: null }
    }
    return {
      status: null,
      message: '无法连接网关服务，请确认后端已启动（默认 http://127.0.0.1:8080）',
      code: 'network_error',
      type: null,
    }
  }
  return {
    status: null,
    message: error instanceof Error ? error.message : '发生未知错误',
    code: null,
    type: null,
  }
}

/** Convert any thrown value into a concise, user-facing message. */
export function getErrorMessage(error: unknown): string {
  return normalizeAxiosError(error).message
}

/** Convert any thrown value into a normalized API error view. */
export function getApiError(error: unknown): ApiErrorInfo {
  return normalizeAxiosError(error)
}
