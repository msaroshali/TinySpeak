<#
.SYNOPSIS
    Downloads the TinyASR language pack (.tzf) and Silero VAD (.onnx) from Hugging Face
    (TelegramMessenger/TinyASR) directly into models/.
#>
param(
    [string]$Pack = "en-ru-uk.tzf.gz"
)

$ErrorActionPreference = "Stop"
$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$ModelsDir = Join-Path $RepoRoot "models"
New-Item -ItemType Directory -Force -Path $ModelsDir | Out-Null

$BaseUrl = "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models"
foreach ($name in @($Pack, "silero_vad.onnx.gz")) {
    $gzPath = Join-Path $ModelsDir $name
    $outPath = Join-Path $ModelsDir ($name -replace '\.gz$', '')
    $url = "$BaseUrl/$name"
    Write-Host "Downloading $url ..." -ForegroundColor Cyan
    Invoke-WebRequest -Uri $url -OutFile $gzPath

    Write-Host "Decompressing -> $outPath ..." -ForegroundColor Cyan
    $inStream = [System.IO.File]::OpenRead($gzPath)
    $gzStream = New-Object System.IO.Compression.GzipStream($inStream, [System.IO.Compression.CompressionMode]::Decompress)
    $outStream = [System.IO.File]::Create($outPath)
    $gzStream.CopyTo($outStream)
    $outStream.Close(); $gzStream.Close(); $inStream.Close()
    Remove-Item $gzPath -Force
}

Write-Host "Models ready in $ModelsDir" -ForegroundColor Green
