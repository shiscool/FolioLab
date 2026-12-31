# Windows x64 / PowerShell 5.1+
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
$results = [ordered]@{}
function Invoke-FolioCheck([string]$Label, [string[]]$CargoArgs) {
    Write-Host ">> $Label"
    & cargo +stable @CargoArgs
    $results[$Label] = if ($LASTEXITCODE -eq 0) { '通过 / PASS' } else { '失败 / FAIL' }
}
function Install-FolioPdfium {
    $destination = 'runtime/windows-x64/pdfium.dll'
    if (Test-Path -LiteralPath $destination -PathType Leaf) {
        Write-Host "沿用现有 PDFium（未重新校验） / Using existing PDFium without re-verifying it."
        return
    }
    $tmp = Join-Path $env:TEMP ("folio-pdfium-" + [guid]::NewGuid())
    New-Item -ItemType Directory -Path $tmp | Out-Null
    try {
        $archive = Join-Path $tmp 'pdfium.tgz'
        $url = 'https://github.com/bblanchon/pdfium-binaries/releases/download/chromium/8244/pdfium-win-x64.tgz'
        Invoke-WebRequest $url -OutFile $archive -UseBasicParsing
        if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne '10b05c6add7e0cdc5d675321b794215356c3ec48bff410c673d62a83538b798b') {
            throw 'PDFium 校验失败 / PDFium checksum mismatch'
        }
        tar.exe -xzf $archive -C $tmp bin/pdfium.dll
        if ($LASTEXITCODE -ne 0) { throw '解压失败 / PDFium extraction failed' }
        New-Item -ItemType Directory -Force runtime/windows-x64 | Out-Null
        [IO.File]::Copy((Join-Path $tmp 'bin/pdfium.dll'), (Join-Path $PSScriptRoot $destination), $false)
    } finally {
        Remove-Item -LiteralPath $tmp -Recurse -Force
    }
}
Push-Location $PSScriptRoot
$previousDir = $env:LPV_DATA_DIR
$previousDll = $env:LPV_TEST_PDFIUM
$failed = $false
try {
    if ($env:OS -ne 'Windows_NT' -or ![Environment]::Is64BitOperatingSystem) {
        throw '请使用 Windows x64 / Requires Windows x64'
    }
    foreach ($tool in 'rustup','cargo','rustc','tar.exe') {
        if (!(Get-Command $tool -ErrorAction SilentlyContinue)) { throw "缺少 / Missing $tool. See CONTRIBUTING.md" }
    }
    $info = rustc +stable -vV
    if ($LASTEXITCODE -ne 0 -or $info -notcontains 'host: x86_64-pc-windows-msvc') {
        throw '请安装 / Install: rustup toolchain install stable-x86_64-pc-windows-msvc'
    }
    rustup component add clippy --toolchain stable
    if ($LASTEXITCODE -ne 0) { throw 'Clippy 安装失败 / Cannot install Clippy' }
    Install-FolioPdfium
    $env:LPV_TEST_PDFIUM = (Resolve-Path runtime/windows-x64/pdfium.dll).Path
    $env:LPV_DATA_DIR = Join-Path $env:TEMP ("FolioLab-check-" + [guid]::NewGuid())
    Invoke-FolioCheck '桌面端 / Desktop Clippy' @('clippy','--locked','--all-targets')
    Invoke-FolioCheck '服务端 / Server Clippy' @('clippy','--manifest-path','server/Cargo.toml','--locked','--all-targets')
    Invoke-FolioCheck '桌面端测试 / Desktop tests' @('test','--locked','--','--test-threads=2')
    Invoke-FolioCheck '服务端测试 / Server tests' @('test','--manifest-path','server/Cargo.toml','--locked')
    $failed = $results.Values -contains '失败 / FAIL'
} catch {
    $failed = $true
    Write-Warning "检查中止 / Check stopped: $_"
} finally {
    $env:LPV_DATA_DIR = $previousDir
    $env:LPV_TEST_PDFIUM = $previousDll
    Pop-Location
    Write-Host '检查结果 / Summary'
    foreach ($key in $results.Keys) { Write-Host "$key  $($results[$key])" }
}
if ($failed) { exit 1 }
exit 0
