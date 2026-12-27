#Requires -Version 5.1
<#
.SYNOPSIS
    启动 Vue 3 管理后台开发服务器（http://localhost:5173）。
#>
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$frontend = Join-Path $root 'frontend'
Set-Location $frontend

if (-not (Test-Path (Join-Path $frontend 'node_modules'))) {
    pnpm install
}

pnpm dev
