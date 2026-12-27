#Requires -Version 5.1
<#
.SYNOPSIS
    从后端代码重新生成 docs/openapi.json，再生成前端 TypeScript 类型。
#>
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

cargo run -q -p gateway-server -- --dump-openapi docs/openapi.json
if ($LASTEXITCODE -ne 0) {
    exit $LASTEXITCODE
}

Set-Location (Join-Path $root 'frontend')
pnpm generate:api
