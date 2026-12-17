$ErrorActionPreference = "Stop"
$Repo = "nio-labs/nio-lens"

Write-Host "Fetching latest NioLens release..."
$Release = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/latest"
$Asset = $Release.assets | Where-Object { $_.name -match '\.(msi|exe)$' } | Select-Object -First 1

if (-not $Asset) {
    throw "No Windows installer (.msi/.exe) found in latest release: https://github.com/$Repo/releases"
}

$OutFile = Join-Path $env:TEMP $Asset.name
Write-Host "Downloading $($Asset.name)..."
Invoke-WebRequest -Uri $Asset.browser_download_url -OutFile $OutFile

Write-Host "Launching installer..."
Start-Process -FilePath $OutFile -Wait
