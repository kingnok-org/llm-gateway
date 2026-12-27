<script setup lang="ts">
import { computed, nextTick, reactive, ref, watch } from 'vue'
import { ElMessage } from 'element-plus'
import type { FormInstance, FormRules } from 'element-plus'
import { EditPen, Plus } from '@element-plus/icons-vue'

import { getErrorMessage } from '@/api/client'
import type {
  CreateOrganizationRequest,
  OrganizationResponse,
  ProviderResponse,
  UpdateOrganizationRequest,
} from '@/api/types'
import { useOrganizationStore } from '@/stores/directory'

interface OrganizationFormModel {
  name: string
  code: string
  description: string
  enabled: boolean
  provider_ids: string[]
}

type RuleCallback = (error?: string | Error) => void

const props = defineProps<{
  modelValue: boolean
  organization: OrganizationResponse | null
  providers: ProviderResponse[]
}>()

const emit = defineEmits<{
  'update:modelValue': [value: boolean]
  saved: [organization: OrganizationResponse]
}>()

const store = useOrganizationStore()
const formRef = ref<FormInstance>()
const submitting = ref(false)

const form = reactive<OrganizationFormModel>({
  name: '',
  code: '',
  description: '',
  enabled: true,
  provider_ids: [],
})

const visible = computed({
  get: () => props.modelValue,
  set: (value: boolean) => emit('update:modelValue', value),
})

const isEditing = computed(() => props.organization !== null)

function validateProviders(_rule: unknown, value: unknown, callback: RuleCallback): void {
  if (!Array.isArray(value) || value.length === 0) {
    callback(new Error('请至少关联 1 个供应商'))
    return
  }
  callback()
}

const rules: FormRules<OrganizationFormModel> = {
  name: [
    { required: true, message: '请输入组织名称', trigger: 'blur' },
    { max: 64, message: '名称不能超过 64 个字符', trigger: 'blur' },
  ],
  code: [
    { required: true, message: '请输入组织编码', trigger: 'blur' },
    { max: 32, message: '编码不能超过 32 个字符', trigger: 'blur' },
    {
      pattern: /^[A-Za-z0-9_-]+$/,
      message: '编码仅支持字母、数字、短横线和下划线',
      trigger: 'blur',
    },
  ],
  description: [{ max: 500, message: '描述不能超过 500 个字符', trigger: 'blur' }],
  provider_ids: [{ validator: validateProviders, trigger: 'change' }],
}

function resetForm(): void {
  form.name = ''
  form.code = ''
  form.description = ''
  form.enabled = true
  form.provider_ids = []
}

function fillFromOrganization(organization: OrganizationResponse): void {
  form.name = organization.name
  form.code = organization.code
  form.description = organization.description
  form.enabled = organization.enabled
  form.provider_ids = [...organization.provider_ids]
}

watch(
  () => props.modelValue,
  (open) => {
    if (!open) {
      return
    }
    submitting.value = false
    if (props.organization) {
      fillFromOrganization(props.organization)
    } else {
      resetForm()
    }
    void nextTick(() => {
      formRef.value?.clearValidate()
    })
  },
)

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
      code: form.code.trim(),
      description: form.description.trim(),
      enabled: form.enabled,
      provider_ids: [...form.provider_ids],
    }
    let saved: OrganizationResponse
    if (props.organization) {
      const payload: UpdateOrganizationRequest = common
      saved = await store.updateOrganization(props.organization.id, payload)
      ElMessage.success(`已更新组织「${saved.name}」`)
    } else {
      const payload: CreateOrganizationRequest = common
      saved = await store.createOrganization(payload)
      ElMessage.success(`已创建组织「${saved.name}」`)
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
    width="600px"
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
          <h3>{{ isEditing ? '编辑组织' : '添加组织' }}</h3>
          <p>
            {{
              isEditing
                ? '更新组织信息与关联供应商；删除组织时，关联的人员与应用会自动变为未分配。'
                : '创建一个新的组织，并关联其可使用的供应商。'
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
          <el-form-item label="组织名称" prop="name">
            <el-input
              v-model="form.name"
              maxlength="64"
              placeholder="例如：平台研发部"
              autocomplete="off"
            />
          </el-form-item>

          <el-form-item label="组织编码" prop="code">
            <el-input
              v-model="form.code"
              maxlength="32"
              placeholder="例如：RD-001"
              autocomplete="off"
              spellcheck="false"
            />
            <p class="dir-hint">仅支持字母、数字、短横线和下划线，不区分大小写唯一。</p>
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

          <el-form-item class="dir-span-2" label="组织描述" prop="description">
            <el-input
              v-model="form.description"
              type="textarea"
              :rows="3"
              maxlength="500"
              show-word-limit
              placeholder="可选：填写组织职责或备注信息"
            />
          </el-form-item>

          <el-form-item class="dir-span-2" label="启用状态">
            <div class="dir-switch-row">
              <el-switch v-model="form.enabled" />
              <span>{{ form.enabled ? '组织处于启用状态' : '组织已停用，仅保留记录' }}</span>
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
            {{ isEditing ? '保存修改' : '创建组织' }}
          </el-button>
        </div>
      </div>
    </template>
  </el-dialog>
</template>

<style scoped>
.dir-dialog-heading__icon :deep(.el-icon) {
  color: #4f46e5;
}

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
