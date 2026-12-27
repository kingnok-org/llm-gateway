import type { ProviderKind } from '@/api/types'

export interface KindMeta {
  label: string
  monogram: string
  color: string
  soft: string
}

/** Display metadata for every provider family defined by the backend. */
export const KIND_META: Record<ProviderKind, KindMeta> = {
  openai: {
    label: 'OpenAI',
    monogram: 'OA',
    color: '#0f766e',
    soft: '#e6f7f3',
  },
  openai_compatible: {
    label: 'OpenAI 兼容',
    monogram: 'API',
    color: '#4338ca',
    soft: '#eef2ff',
  },
  anthropic: {
    label: 'Anthropic',
    monogram: 'AN',
    color: '#b45309',
    soft: '#fdf3e8',
  },
  gemini: {
    label: 'Google Gemini',
    monogram: 'GM',
    color: '#1d4ed8',
    soft: '#eaf2ff',
  },
  ollama: {
    label: 'Ollama',
    monogram: 'OL',
    color: '#334155',
    soft: '#eef2f6',
  },
}

export interface KindOption {
  value: ProviderKind
  label: string
  monogram: string
}

/** Ordered options for the provider kind select. */
export const KIND_OPTIONS: readonly KindOption[] = (Object.keys(KIND_META) as ProviderKind[]).map((value) => ({
  value,
  label: KIND_META[value].label,
  monogram: KIND_META[value].monogram,
}))

export type PresetId = 'openai' | 'deepseek' | 'anthropic' | 'gemini' | 'ollama' | 'custom'

export interface ProviderPreset {
  id: PresetId
  label: string
  tagline: string
  defaultName: string
  kind: ProviderKind
  baseUrl: string
  models: readonly string[]
  requiresKey: boolean
  color: string
  soft: string
  monogram: string
}

/** Presets shown in the add-provider dialog. Values are editable after applying. */
export const PROVIDER_PRESETS: readonly ProviderPreset[] = [
  {
    id: 'openai',
    label: 'OpenAI',
    tagline: '官方 Chat Completions',
    defaultName: 'OpenAI',
    kind: 'openai',
    baseUrl: 'https://api.openai.com/v1',
    models: ['gpt-4o', 'gpt-4o-mini'],
    requiresKey: true,
    color: KIND_META.openai.color,
    soft: KIND_META.openai.soft,
    monogram: KIND_META.openai.monogram,
  },
  {
    id: 'deepseek',
    label: 'DeepSeek',
    tagline: '深度求索开放平台',
    defaultName: 'DeepSeek',
    kind: 'openai_compatible',
    baseUrl: 'https://api.deepseek.com/v1',
    models: ['deepseek-chat', 'deepseek-reasoner'],
    requiresKey: true,
    color: '#1d4ed8',
    soft: '#e8f0ff',
    monogram: 'DS',
  },
  {
    id: 'anthropic',
    label: 'Anthropic Claude',
    tagline: 'Messages API 协议转换',
    defaultName: 'Anthropic Claude',
    kind: 'anthropic',
    baseUrl: 'https://api.anthropic.com',
    models: ['claude-sonnet-4-20250514', 'claude-3-5-haiku-latest'],
    requiresKey: true,
    color: KIND_META.anthropic.color,
    soft: KIND_META.anthropic.soft,
    monogram: KIND_META.anthropic.monogram,
  },
  {
    id: 'gemini',
    label: 'Google Gemini',
    tagline: 'generateContent 协议转换',
    defaultName: 'Google Gemini',
    kind: 'gemini',
    baseUrl: 'https://generativelanguage.googleapis.com',
    models: ['gemini-2.5-flash', 'gemini-2.5-pro'],
    requiresKey: true,
    color: KIND_META.gemini.color,
    soft: KIND_META.gemini.soft,
    monogram: KIND_META.gemini.monogram,
  },
  {
    id: 'ollama',
    label: 'Ollama',
    tagline: '本机或内网模型服务',
    defaultName: 'Ollama 本地',
    kind: 'ollama',
    baseUrl: 'http://localhost:11434/v1',
    models: ['llama3.2', 'qwen2.5:7b'],
    requiresKey: false,
    color: KIND_META.ollama.color,
    soft: KIND_META.ollama.soft,
    monogram: KIND_META.ollama.monogram,
  },
  {
    id: 'custom',
    label: '自定义兼容接口',
    tagline: '任意 OpenAI 兼容上游',
    defaultName: '自定义供应商',
    kind: 'openai_compatible',
    baseUrl: '',
    models: [],
    requiresKey: false,
    color: '#475569',
    soft: '#f1f5f9',
    monogram: '＋',
  },
]

/** Suggested model ids per provider family; the model select allows free input too. */
export const KIND_MODEL_SUGGESTIONS: Record<ProviderKind, readonly string[]> = {
  openai: ['gpt-4o', 'gpt-4o-mini', 'gpt-4.1', 'o3-mini'],
  openai_compatible: [],
  anthropic: ['claude-sonnet-4-20250514', 'claude-3-5-haiku-latest', 'claude-3-7-sonnet-latest'],
  gemini: ['gemini-2.5-flash', 'gemini-2.5-pro', 'gemini-2.0-flash'],
  ollama: ['llama3.2', 'qwen2.5:7b', 'deepseek-r1:8b', 'mistral:7b'],
}

export const DEFAULT_PRESET_ID: PresetId = 'openai'

export function findPreset(id: PresetId): ProviderPreset | undefined {
  return PROVIDER_PRESETS.find((preset) => preset.id === id)
}
