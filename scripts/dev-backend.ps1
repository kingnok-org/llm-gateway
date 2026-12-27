#Requires -Version 5.1
<#
.SYNOPSIS
    启动 AI Gateway 后端（自动读取仓库根目录的 .env，并执行所配置数据库的迁移）。
#>
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

if (-not (Test-Path (Join-Path $root '.env'))) {
    Write-Host '.env not found. Run "pwsh -File scripts/bootstrap.ps1" first.' -ForegroundColor Yellow
    exit 1
}

cargo run -p gateway-server
