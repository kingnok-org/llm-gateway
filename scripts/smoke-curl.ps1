#Requires -Version 5.1
<#
.SYNOPSIS
    使用 curl.exe 对运行中的 AI Gateway 做端到端冒烟测试。

.DESCRIPTION
    脚本会读取仓库根目录的 .env 获取管理员令牌，并创建临时供应商与临时组织（获取一次性 API Key），然后用 curl.exe 依次验证：
      1. GET  /healthz
      2. 管理 API 未授权 401 / 授权 200
      3. POST /api/v1/providers 创建临时供应商
      4. POST /api/v1/providers/{id}/test 连通性测试
      5. POST /api/v1/organizations 创建临时组织并获取生成的 API Key
      6. GET  /v1/models 鉴权与模型列表
      7. POST /v1/chat/completions 非流式对话
      8. POST /v1/chat/completions 流式 SSE（stream=true）
      9. PUT  /api/v1/providers/{id} 更新并停用
     10. DELETE 临时组织与临时供应商（默认总是清理）

    默认使用本机 Ollama（http://localhost:11434/v1 + llama3.2）。也可以指向任意
    OpenAI 兼容 / Anthropic / Gemini 上游。

.EXAMPLE
    # 针对本机 Ollama（需先启动 Ollama 并拉取模型）
    pwsh -File scripts/smoke-curl.ps1

.EXAMPLE
    # 针对 OpenAI 兼容上游
    pwsh -File scripts/smoke-curl.ps1 `
      -ProviderKind openai_compatible `
      -UpstreamBaseUrl https://api.deepseek.com/v1 `
      -ApiKey '<上游 API Key>' `
      -Model deepseek-chat
#>
param(
    [string]$BaseUrl = 'http://127.0.0.1:8080',
    [ValidateSet('openai', 'openai_compatible', 'anthropic', 'gemini', 'ollama')]
    [string]$ProviderKind = 'ollama',
    [string]$UpstreamBaseUrl = 'http://localhost:11434/v1',
    [string]$ApiKey = '',
    [string]$Model = 'llama3.2',
    [int]$TimeoutSecs = 30,
    [switch]$KeepProvider
)

$ErrorActionPreference = 'Stop'

if (-not (Get-Command curl.exe -ErrorAction SilentlyContinue)) {
    Write-Host 'curl.exe not found. Windows 10/11 通常自带 curl.exe。' -ForegroundColor Red
    exit 1
}

$root = Split-Path -Parent $PSScriptRoot
$envPath = Join-Path $root '.env'
$dotenv = @{}
if (Test-Path $envPath) {
    foreach ($line in Get-Content -Path $envPath -Encoding UTF8) {
        if ($line -match '^\s*([A-Za-z_][A-Za-z0-9_]*)\s*=\s*(.*)$') {
            $dotenv[$Matches[1]] = $Matches[2].Trim()
        }
    }
}

$adminToken = $dotenv['GATEWAY_ADMIN_TOKEN']
$gatewayKey = ''

$tempDir = Join-Path ([System.IO.Path]::GetTempPath()) ("gateway-smoke-" + [System.Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $tempDir -Force | Out-Null

$script:passed = 0
$script:failed = 0
$script:skipped = 0

function Write-JsonFile {
    param([string]$Path, [string]$Json)
    [System.IO.File]::WriteAllText($Path, $Json, (New-Object System.Text.UTF8Encoding($false)))
}

function Invoke-Curl {
    param(
        [string]$Method = 'GET',
        [string]$Url,
        [hashtable]$Headers = @{},
        [string]$Body
    )

    $bodyPath = Join-Path $tempDir 'request.json'
    $outPath = Join-Path $tempDir 'response.body'
    if (Test-Path $outPath) {
        Remove-Item -Force $outPath
    }

    $curlArgs = @('-sS', '-X', $Method, '-o', $outPath, '-w', '%{http_code}')
    $hasContentType = $false
    foreach ($key in $Headers.Keys) {
        if ($key -eq 'Content-Type') {
            $hasContentType = $true
        }
        $curlArgs += @('-H', ("{0}: {1}" -f $key, $Headers[$key]))
    }
    if ($null -ne $Body) {
        Write-JsonFile -Path $bodyPath -Json $Body
        if (-not $hasContentType) {
            $curlArgs += @('-H', 'Content-Type: application/json')
        }
        $curlArgs += @('--data-binary', "@$bodyPath")
    }
    $curlArgs += $Url

    $statusText = (& curl.exe @curlArgs) -join ''
    if ($LASTEXITCODE -ne 0) {
        throw "curl.exe 调用失败（exit=$LASTEXITCODE）：$Method $Url"
    }
    $status = 0
    [void][int]::TryParse($statusText.Trim(), [ref]$status)
    $responseBody = ''
    if (Test-Path $outPath) {
        $responseBody = [System.IO.File]::ReadAllText($outPath)
    }
    return [pscustomobject]@{
        Status = $status
        Body   = $responseBody
        Json   = if ($responseBody) { try { $responseBody | ConvertFrom-Json } catch { $null } } else { $null }
    }
}

function Add-Result {
    param([string]$Name, [bool]$Condition, [string]$Detail = '')
    if ($Condition) {
        $script:passed++
        Write-Host ("  [PASS] {0}{1}" -f $Name, $(if ($Detail) { " - $Detail" } else { '' })) -ForegroundColor Green
    } else {
        $script:failed++
        Write-Host ("  [FAIL] {0}{1}" -f $Name, $(if ($Detail) { " - $Detail" } else { '' })) -ForegroundColor Red
    }
}

function Add-Skip {
    param([string]$Name, [string]$Reason)
    $script:skipped++
    Write-Host ("  [SKIP] {0} - {1}" -f $Name, $Reason) -ForegroundColor Yellow
}

function Show-BodyPreview {
    param([string]$Body, [int]$MaxChars = 260)
    if (-not $Body) {
        return
    }
    $singleLine = ($Body -replace '\s+', ' ').Trim()
    if ($singleLine.Length -gt $MaxChars) {
        $singleLine = $singleLine.Substring(0, $MaxChars) + '...'
    }
    Write-Host ("         body: {0}" -f $singleLine) -ForegroundColor DarkGray
}

$adminHeaders = @{ Authorization = "Bearer $adminToken" }
$gatewayHeaders = @{}
$providerId = $null
$orgId = $null
$orgName = "curl-smoke-org-$([DateTimeOffset]::UtcNow.ToUnixTimeSeconds())"
$orgCode = "smoke-$([DateTimeOffset]::UtcNow.ToUnixTimeSeconds())"
$providerName = "curl-smoke-$([DateTimeOffset]::UtcNow.ToUnixTimeSeconds())"

Write-Host ''
Write-Host 'AI Gateway curl smoke test' -ForegroundColor Cyan
Write-Host ("  gateway : {0}" -f $BaseUrl)
Write-Host ("  provider: kind={0}, base_url={1}, model={2}" -f $ProviderKind, $UpstreamBaseUrl, $Model)
Write-Host ''

try {
    # 1. 健康检查
    Write-Host '1) 健康检查'
    $res = Invoke-Curl -Method GET -Url "$BaseUrl/healthz"
    Add-Result 'GET /healthz -> 200' ($res.Status -eq 200) ("HTTP $($res.Status), status=$($res.Json.status)")
    if ($res.Status -ne 200) {
        Show-BodyPreview $res.Body
    }

    # 2. 管理 API 鉴权
    Write-Host '2) 管理 API 鉴权'
    if ($adminToken) {
        $res = Invoke-Curl -Method GET -Url "$BaseUrl/api/v1/providers"
        Add-Result '未携带管理员令牌 -> 401' ($res.Status -eq 401) ("HTTP $($res.Status)")

        $res = Invoke-Curl -Method GET -Url "$BaseUrl/api/v1/providers" -Headers $adminHeaders
        Add-Result '携带管理员令牌 -> 200' ($res.Status -eq 200) ("HTTP $($res.Status), total=$($res.Json.total)")
    } else {
        Add-Skip '管理 API 鉴权' '.env 中未设置 GATEWAY_ADMIN_TOKEN'
    }

    # 3. 创建临时供应商
    Write-Host '3) 创建临时供应商'
    $createPayload = @{
        name         = $providerName
        kind         = $ProviderKind
        base_url     = $UpstreamBaseUrl
        api_key      = $ApiKey
        models       = @($Model)
        timeout_secs = $TimeoutSecs
        enabled      = $true
    } | ConvertTo-Json -Depth 5

    $res = Invoke-Curl -Method POST -Url "$BaseUrl/api/v1/providers" -Headers $adminHeaders -Body $createPayload
    $createdOk = ($res.Status -eq 200 -or $res.Status -eq 201) -and $null -ne $res.Json -and $res.Json.id
    Add-Result 'POST /api/v1/providers' $createdOk ("HTTP $($res.Status)")
    if (-not $createdOk) {
        Show-BodyPreview $res.Body 500
        throw '创建供应商失败，终止后续测试'
    }
    $providerId = $res.Json.id
    Write-Host ("         id={0}, name={1}, api_key_masked='{2}'" -f $providerId, $res.Json.name, $res.Json.api_key_masked) -ForegroundColor DarkGray

    # 4. 创建临时组织并生成数据面 API Key
    Write-Host '4) 创建临时组织并生成 API Key'
    $orgPayload = @{
        name         = $orgName
        code         = $orgCode
        provider_ids = @($providerId)
    } | ConvertTo-Json -Depth 5
    $res = Invoke-Curl -Method POST -Url "$BaseUrl/api/v1/organizations" -Headers $adminHeaders -Body $orgPayload
    $orgOk = ($res.Status -eq 200 -or $res.Status -eq 201) -and $null -ne $res.Json -and $res.Json.api_key
    Add-Result 'POST /api/v1/organizations' $orgOk ("HTTP $($res.Status)")
    if (-not $orgOk) {
        Show-BodyPreview $res.Body 500
        throw '创建临时组织失败，终止后续测试'
    }
    $orgId = $res.Json.id
    $gatewayKey = [string]$res.Json.api_key
    $gatewayHeaders = @{ Authorization = "Bearer $gatewayKey" }
    Add-Result '创建响应返回一次性 api_key' ($gatewayKey.StartsWith('gw_')) ("masked=$($res.Json.api_key_masked)")

    # 5. 连通性测试
    Write-Host '5) 连通性测试'
    $res = Invoke-Curl -Method POST -Url "$BaseUrl/api/v1/providers/$providerId/test" -Headers $adminHeaders
    $testOk = ($res.Status -eq 200) -and $null -ne $res.Json
    Add-Result 'POST /api/v1/providers/{id}/test -> 200' $testOk ("HTTP $($res.Status)")
    if ($testOk) {
        Add-Result '上游连通（ok=true）' ([bool]$res.Json.ok) ("message=$($res.Json.message), latency_ms=$($res.Json.latency_ms), model_count=$($res.Json.model_count)")
    } else {
        Show-BodyPreview $res.Body 500
    }

    # 6. 数据面鉴权与模型列表
    Write-Host '6) 数据面鉴权与模型列表'
    $res = Invoke-Curl -Method GET -Url "$BaseUrl/v1/models"
    Add-Result '未携带网关 Key -> 401' ($res.Status -eq 401) ("HTTP $($res.Status)")
    $res = Invoke-Curl -Method GET -Url "$BaseUrl/v1/models" -Headers @{ Authorization = 'Bearer gw_invalid' }
    Add-Result '无效网关 Key -> 401' ($res.Status -eq 401) ("HTTP $($res.Status)")
    $res = Invoke-Curl -Method GET -Url "$BaseUrl/v1/models" -Headers $gatewayHeaders
    $modelIds = @()
    if ($res.Json -and $res.Json.data) {
        $modelIds = @($res.Json.data | ForEach-Object { $_.id })
    }
    Add-Result 'GET /v1/models -> 200' ($res.Status -eq 200) ("HTTP $($res.Status), models=[$($modelIds -join ', ')]")
    Add-Result '模型列表包含测试模型' ($modelIds -contains $Model) ("期望包含 $Model")
    if ($res.Status -ne 200) {
        Show-BodyPreview $res.Body 500
    }

    # 7. 非流式对话
    Write-Host '7) 非流式对话'
    $chatPayload = @{
        model      = $Model
        max_tokens = 32
        messages   = @(@{ role = 'user'; content = '请只回复 OK' })
    } | ConvertTo-Json -Depth 6
    $res = Invoke-Curl -Method POST -Url "$BaseUrl/v1/chat/completions" -Headers $gatewayHeaders -Body $chatPayload
    $chatOk = ($res.Status -eq 200) -and $null -ne $res.Json -and $res.Json.choices
    Add-Result 'POST /v1/chat/completions -> 200' $chatOk ("HTTP $($res.Status)")
    if ($chatOk) {
        $content = [string]$res.Json.choices[0].message.content
        Add-Result '响应包含 choices[0].message.content' ($content.Length -gt 0) ("content='$content'")
    } else {
        Show-BodyPreview $res.Body 500
    }

    # 8. 流式 SSE
    Write-Host '8) 流式 SSE（stream=true）'
    $streamPayload = @{
        model      = $Model
        stream     = $true
        max_tokens = 32
        messages   = @(@{ role = 'user'; content = '请只回复 OK' })
    } | ConvertTo-Json -Depth 6
    $streamBodyPath = Join-Path $tempDir 'stream-request.json'
    Write-JsonFile -Path $streamBodyPath -Json $streamPayload

    $streamArgs = @('-sS', '-N', '-X', 'POST',
        '-H', ("Authorization: Bearer {0}" -f $gatewayKey),
        '-H', 'Content-Type: application/json',
        '--data-binary', "@$streamBodyPath",
        "$BaseUrl/v1/chat/completions")
    $streamOutput = (& curl.exe @streamArgs) -join "`n"
    $streamExit = $LASTEXITCODE
    $chunkCount = ([regex]::Matches($streamOutput, 'data:\s*\{')).Count
    $hasDone = $streamOutput -match 'data:\s*\[DONE\]'
    Add-Result 'SSE 请求成功（curl exit=0）' ($streamExit -eq 0) ("exit=$streamExit")
    Add-Result '收到 data: {...} 数据块' ($chunkCount -gt 0) ("chunks=$chunkCount")
    Add-Result '收到 data: [DONE] 结束标记' $hasDone
    if (-not ($streamExit -eq 0 -and $chunkCount -gt 0 -and $hasDone)) {
        Show-BodyPreview $streamOutput 500
    }

    # 9. 更新（停用）
    Write-Host '9) 更新并停用供应商'
    $updatePayload = @{
        name         = $providerName
        kind         = $ProviderKind
        base_url     = $UpstreamBaseUrl
        models       = @($Model)
        timeout_secs = $TimeoutSecs + 5
        enabled      = $false
    } | ConvertTo-Json -Depth 5
    $res = Invoke-Curl -Method PUT -Url "$BaseUrl/api/v1/providers/$providerId" -Headers $adminHeaders -Body $updatePayload
    $updateOk = ($res.Status -eq 200) -and $null -ne $res.Json -and ($res.Json.enabled -eq $false)
    Add-Result 'PUT /api/v1/providers/{id} 停用成功' $updateOk ("HTTP $($res.Status), enabled=$($res.Json.enabled), timeout_secs=$($res.Json.timeout_secs)")
    if (-not $updateOk) {
        Show-BodyPreview $res.Body 500
    }
} catch {
    $script:failed++
    Write-Host ("  [FAIL] 脚本异常: {0}" -f $_.Exception.Message) -ForegroundColor Red
} finally {
    if ($orgId) {
        Write-Host '10) 删除临时组织'
        if ($KeepProvider) {
            Add-Skip 'DELETE /api/v1/organizations/{id}' ("-KeepProvider 已指定，请手动清理 id=$orgId")
        } else {
            $res = Invoke-Curl -Method DELETE -Url "$BaseUrl/api/v1/organizations/$orgId" -Headers $adminHeaders
            $deleteOrgOk = ($res.Status -eq 200 -or $res.Status -eq 204)
            Add-Result 'DELETE /api/v1/organizations/{id}' $deleteOrgOk ("HTTP $($res.Status)")
            if (-not $deleteOrgOk) {
                Show-BodyPreview $res.Body 500
            }
        }
    }
    if ($providerId) {
        Write-Host '11) 删除临时供应商'
        if ($KeepProvider) {
            Add-Skip 'DELETE /api/v1/providers/{id}' ("-KeepProvider 已指定，请手动清理 id=$providerId")
        } else {
            $res = Invoke-Curl -Method DELETE -Url "$BaseUrl/api/v1/providers/$providerId" -Headers $adminHeaders
            $deleteOk = ($res.Status -eq 200 -or $res.Status -eq 204)
            Add-Result 'DELETE /api/v1/providers/{id}' $deleteOk ("HTTP $($res.Status)")
            if (-not $deleteOk) {
                Show-BodyPreview $res.Body 500
            }
        }
    }
    Remove-Item -Recurse -Force $tempDir -ErrorAction SilentlyContinue
}

Write-Host ''
Write-Host ("Result: {0} passed, {1} failed, {2} skipped" -f $script:passed, $script:failed, $script:skipped) -ForegroundColor $(if ($script:failed -gt 0) { 'Red' } else { 'Green' })
if ($script:failed -gt 0) {
    exit 1
}
exit 0
