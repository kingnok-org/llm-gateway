<script setup lang="ts">
import { computed, nextTick, reactive, ref, watch } from 'vue'
import { ElMessage } from 'element-plus'
import type { FormInstance, FormRules } from 'element-plus'
import { EditPen, Plus } from '@element-plus/icons-vue'

import { getErrorMessage } from '@/api/client'
import type {
  CreateUserRequest,
  OrganizationResponse,
  ProviderResponse,
  UpdateUserRequest,
  UserResponse,
} from '@/api/types'
import { useUserStore } from '@/stores/directory'

interface UserFormModel {
  name: string
  email: string
  phone: string
  role: string
  organization_id: string | null
  enabled: boolean
  provider_ids: string[]
}

type RuleCallback = (error?: string | Error) => void

const ROLE_OPTIONS = ['管理员', '成员', '访客'] as const

const props = defineProps<{
  modelValue: boolean
  user: UserResponse | null
  organizations: OrganizationResponse[]
  providers: ProviderResponse[]
}>()

const emit = defineEmits<{
  'update:modelValue': [value: boolean]
  saved: [user: UserResponse]
}>()

const store = useUserStore()
const formRef = ref<FormInstance>()
const submitting = ref(false)

const form = reactive<UserFormModel>({
  name: '',
  email: '',
  phone: '',
  role: '成员',
  organization_id: null,
  enabled: true,
  provider_ids: [],
})

const visible = computed({
  get: () => props.modelValue,
  set: (value: boolean) => emit('update:modelValue', value),
})

const isEditing = computed(() => props.user !== null)

function validateEmail(_rule: unknown, value: unknown, callback: RuleCallback): void {
  const email = typeof value === 'string' ? value.trim() : ''
  if (!email) {
    callback(new Error('请输入邮箱'))
    return
  }
  if (email.length > 128) {
    callback(new Error('邮箱不能超过 128 个字符'))
    return
  }
  const parts = email.split('@')
  const local = parts[0] ?? ''
  const domain = parts[1] ?? ''
  if (
    parts.length !== 2 ||
    !local ||
    !domain ||
    !domain.includes('.') ||
    domain.startsWith('.') ||
    domain.endsWith('.') ||
    /\s/.test(email)
  ) {
    callback(new Error('邮箱格式不正确'))
    return
  }
  callback()
}

function validateProviders(_rule: unknown, value: unknown, callback: RuleCallback): void {
  if (!Array.isArray(value) || value.length === 0) {
    callback(new Error('请至少关联 1 个供应商'))
    return
  }
  callback()
}

const rules: FormRules<UserFormModel> = {
  name: [
    { required: true, message: '请输入人员姓名', trigger: 'blur' },
    { max: 64, message: '姓名不能超过 64 个字符', trigger: 'blur' },
  ],
  email: [{ validator: validateEmail, trigger: 'blur' }],
  phone: [{ max: 32, message: '手机号不能超过 32 个字符', trigger: 'blur' }],
  role: [
    { required: true, message: '请选择或输入角色', trigger: 'change' },
    { max: 32, message: '角色不能超过 32 个字符', trigger: 'blur' },
  ],
  provider_ids: [{ validator: validateProviders, trigger: 'change' }],
}

function resetForm(): void {
  form.name = ''
  form.email = ''
  form.phone = ''
  form.role = '成员'
  form.organization_id = null
  form.enabled = true
  form.provider_ids = []
}

function fillFromUser(user: UserResponse): void {
  form.name = user.name
  form.email = user.email
  form.phone = user.phone
  form.role = user.role
  form.organization_id = user.organization_id ?? null
  form.enabled = user.enabled
  form.provider_ids = [...user.provider_ids]
}

watch(
  () => props.modelValue,
  (open) => {
    if (!open) {
      return
    }
    submitting.value = false
    if (props.user) {
      fillFromUser(props.user)
    } else {
      resetForm()
    }
    void nextTick(() => {
      formRef.value?.clearValidate()
    })
  },
)

function normalizeOrganizationId(): string | null {
  const value = form.organization_id
  return typeof value === 'string' && value.trim() ? value : null
}

async function handleSubmit(): Promise<void> {
  const instance = formRef.value
  if (!instance || submitting.value) {
    return
  }
  try {
    await instance.validate()
  } catch {
    return
  }

  submitting.value = true
  try {
    const common = {
      name: form.name.trim(),
      email: form.email.trim(),
      phone: form.phone.trim(),
      role: form.role.trim() || '成员',
      organization_id: normalizeOrganizationId(),
      enabled: form.enabled,
      provider_ids: [...form.provider_ids],
    }
    let saved: UserResponse
    if (props.user) {
      const payload: UpdateUserRequest = common
      saved = await store.updateUser(props.user.id, payload)
      ElMessage.success(`已更新人员「${saved.name}」`)
    } else {
      const payload: CreateUserRequest = common
      saved = await store.createUser(payload)
      ElMessage.success(`已添加人员「${saved.name}」`)
    }
    emit('saved', saved)
    visible.value = false
  } catch (error: unknown) {
    ElMessage.error(getErrorMessage(error))
  } finally {
    submitting.value = false
  }
}
</script>

<template>
  <el-dialog
    v-model="visible"
    width="640px"
    align-center
    append-to-body
    :close-on-click-modal="false"
    :close-on-press-escape="!submitting"
    :show-close="!submitting"
    class="dir-dialog"
  >
    <template #header>
      <div class="dir-dialog-heading">
        <span class="dir-dialog-heading__icon">
          <el-icon :size="19">
            <EditPen v-if="isEditing" />
            <Plus v-else />
          </el-icon>
        </span>
        <div>
          <h3>{{ isEditing ? '编辑人员' : '添加人员' }}</h3>
          <p>
            {{
              isEditing
                ? '更新人员资料、所属组织、关联供应商与启用状态。'
                : '录入人员信息，可选择所属组织与角色，并关联供应商。'
            }}
          </p>
        </div>
      </div>
    </template>

    <div class="dir-dialog-body">
      <el-form
        ref="formRef"
        :model="form"
        :rules="rules"
        label-position="top"
        class="dir-form"
        @submit.prevent
      >
        <div class="dir-form-grid">
          <el-form-item label="姓名" prop="name">
            <el-input
              v-model="form.name"
              maxlength="64"
              placeholder="例如：张三"
              autocomplete="off"
            />
          </el-form-item>

          <el-form-item label="邮箱" prop="email">
            <el-input
              v-model="form.email"
              maxlength="128"
              placeholder="例如：zhangsan@example.com"
              autocomplete="off"
              spellcheck="false"
            />
            <p class="dir-hint">邮箱不区分大小写唯一，用于标识人员。</p>
          </el-form-item>

          <el-form-item label="手机号" prop="phone">
            <el-input
              v-model="form.phone"
              maxlength="32"
              placeholder="可选：例如 13800000000"
              autocomplete="off"
            />
          </el-form-item>

          <el-form-item label="角色" prop="role">
            <el-select
              v-model="form.role"
              class="w-full"
              filterable
              allow-create
              default-first-option
              placeholder="选择或输入角色"
            >
              <el-option v-for="role in ROLE_OPTIONS" :key="role" :label="role" :value="role" />
            </el-select>
          </el-form-item>

          <el-form-item class="dir-span-2" label="所属组织" prop="organization_id">
            <el-select
              v-model="form.organization_id"
              class="w-full"
              clearable
              filterable
              placeholder="未分配组织"
              no-data-text="暂无组织，请先在「组织管理」中创建"
            >
              <el-option
                v-for="organization in organizations"
                :key="organization.id"
                :label="organization.name"
                :value="organization.id"
              >
                <span class="dir-option">
                  <span>{{ organization.name }}</span>
                  <small>{{ organization.code }}</small>
                </span>
              </el-option>
            </el-select>
            <p class="dir-hint">可留空；组织被删除后人员会自动变为未分配。</p>
          </el-form-item>

          <el-form-item class="dir-span-2" label="关联供应商" prop="provider_ids">
            <el-select
              v-model="form.provider_ids"
              class="w-full"
              multiple
              filterable
              placeholder="请至少选择 1 个供应商"
              :no-data-text="
                providers.length > 0
                  ? '没有匹配的供应商'
                  : '暂无供应商，请先在「供应商管理」中创建'
              "
            >
              <el-option
                v-for="provider in providers"
                :key="provider.id"
                :label="provider.name"
                :value="provider.id"
              >
                <span class="dir-option">
                  <span>{{ provider.name }}</span>
                  <small>
                    {{ provider.kind }} · {{ provider.models.length }} 个模型{{
                      provider.enabled ? '' : ' · 已停用'
                    }}
                  </small>
                </span>
              </el-option>
            </el-select>
            <p class="dir-hint">
              至少关联 1 个供应商；生成的 API Key 仅可访问这些供应商下的模型。
            </p>
          </el-form-item>

          <el-form-item class="dir-span-2" label="启用状态">
            <div class="dir-switch-row">
              <el-switch v-model="form.enabled" />
              <span>{{ form.enabled ? '人员处于启用状态' : '人员已停用，仅保留记录' }}</span>
            </div>
          </el-form-item>
        </div>
      </el-form>
    </div>

    <template #footer>
      <div class="dir-dialog-footer">
        <span class="dir-dialog-footer__note">
          {{
            isEditing
              ? '修改后立即生效'
              : '创建后将生成独立 API Key，仅展示一次'
          }}
        </span>
        <div class="dir-dialog-footer__actions">
          <el-button :disabled="submitting" @click="visible = false">取消</el-button>
          <el-button type="primary" :loading="submitting" @click="handleSubmit">
            {{ isEditing ? '保存修改' : '添加人员' }}
          </el-button>
        </div>
      </div>
    </template>
  </el-dialog>
</template>

<style scoped>
.dir-option {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

.dir-option small {
  font-family: 'JetBrains Mono', 'Cascadia Code', Consolas, monospace;
  font-size: 10.5px;
  color: #94a3b8;
}
</style>
