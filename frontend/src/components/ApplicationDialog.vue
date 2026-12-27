<script setup lang="ts">
import { computed, nextTick, reactive, ref, watch } from 'vue'
import { ElMessage } from 'element-plus'
import type { FormInstance, FormRules } from 'element-plus'
import { EditPen, Plus } from '@element-plus/icons-vue'

import { getErrorMessage } from '@/api/client'
import type {
  ApplicationResponse,
  CreateApplicationRequest,
  OrganizationResponse,
  ProviderResponse,
  UpdateApplicationRequest,
  UserResponse,
} from '@/api/types'
import { useApplicationStore } from '@/stores/directory'

interface ApplicationFormModel {
  name: string
  description: string
  organization_id: string | null
  owner_id: string | null
  enabled: boolean
  provider_ids: string[]
}

type RuleCallback = (error?: string | Error) => void

const props = defineProps<{
  modelValue: boolean
  application: ApplicationResponse | null
  organizations: OrganizationResponse[]
  users: UserResponse[]
  providers: ProviderResponse[]
}>()

const emit = defineEmits<{
  'update:modelValue': [value: boolean]
  saved: [application: ApplicationResponse]
}>()

const store = useApplicationStore()
const formRef = ref<FormInstance>()
const submitting = ref(false)

const form = reactive<ApplicationFormModel>({
  name: '',
  description: '',
  organization_id: null,
  owner_id: null,
  enabled: true,
  provider_ids: [],
})

const visible = computed({
  get: () => props.modelValue,
  set: (value: boolean) => emit('update:modelValue', value),
})

const isEditing = computed(() => props.application !== null)

function validateProviders(_rule: unknown, value: unknown, callback: RuleCallback): void {
  if (!Array.isArray(value) || value.length === 0) {
    callback(new Error('请至少关联 1 个供应商'))
    return
  }
  callback()
}

const rules: FormRules<ApplicationFormModel> = {
  name: [
    { required: true, message: '请输入应用名称', trigger: 'blur' },
    { max: 64, message: '名称不能超过 64 个字符', trigger: 'blur' },
  ],
  description: [{ max: 500, message: '描述不能超过 500 个字符', trigger: 'blur' }],
  provider_ids: [{ validator: validateProviders, trigger: 'change' }],
}

function resetForm(): void {
  form.name = ''
  form.description = ''
  form.organization_id = null
  form.owner_id = null
  form.enabled = true
  form.provider_ids = []
}

function fillFromApplication(application: ApplicationResponse): void {
  form.name = application.name
  form.description = application.description
  form.organization_id = application.organization_id ?? null
  form.owner_id = application.owner_id ?? null
  form.enabled = application.enabled
  form.provider_ids = [...application.provider_ids]
}

watch(
  () => props.modelValue,
  (open) => {
    if (!open) {
      return
    }
    submitting.value = false
    if (props.application) {
      fillFromApplication(props.application)
    } else {
      resetForm()
    }
    void nextTick(() => {
      formRef.value?.clearValidate()
    })
  },
)

function normalizeId(value: string | null): string | null {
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
      description: form.description.trim(),
      organization_id: normalizeId(form.organization_id),
      owner_id: normalizeId(form.owner_id),
      enabled: form.enabled,
      provider_ids: [...form.provider_ids],
    }
    let saved: ApplicationResponse
    if (props.application) {
      const payload: UpdateApplicationRequest = common
      saved = await store.updateApplication(props.application.id, payload)
      ElMessage.success(`已更新应用「${saved.name}」`)
    } else {
      const payload: CreateApplicationRequest = common
      saved = await store.createApplication(payload)
      ElMessage.success(`已创建应用「${saved.name}」`)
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
          <h3>{{ isEditing ? '编辑应用' : '添加应用' }}</h3>
          <p>
            {{
              isEditing
                ? '更新应用信息、所属组织、负责人、关联供应商与启用状态。'
                : '登记一个新应用，可关联所属组织、负责人与供应商。'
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
          <el-form-item class="dir-span-2" label="应用名称" prop="name">
            <el-input
              v-model="form.name"
              maxlength="64"
              placeholder="例如：智能客服"
              autocomplete="off"
            />
          </el-form-item>

          <el-form-item label="所属组织" prop="organization_id">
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
          </el-form-item>

          <el-form-item label="负责人" prop="owner_id">
            <el-select
              v-model="form.owner_id"
              class="w-full"
              clearable
              filterable
              placeholder="未指定负责人"
              no-data-text="暂无人员，请先在「人员管理」中添加"
            >
              <el-option
                v-for="user in users"
                :key="user.id"
                :label="user.name"
                :value="user.id"
              >
                <span class="dir-option">
                  <span>{{ user.name }}</span>
                  <small>{{ user.email }}</small>
                </span>
              </el-option>
            </el-select>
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

          <el-form-item class="dir-span-2" label="应用描述" prop="description">
            <el-input
              v-model="form.description"
              type="textarea"
              :rows="3"
              maxlength="500"
              show-word-limit
              placeholder="可选：填写应用用途或备注信息"
            />
          </el-form-item>

          <el-form-item class="dir-span-2" label="启用状态">
            <div class="dir-switch-row">
              <el-switch v-model="form.enabled" />
              <span>{{ form.enabled ? '应用处于启用状态' : '应用已停用，仅保留记录' }}</span>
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
            {{ isEditing ? '保存修改' : '创建应用' }}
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
