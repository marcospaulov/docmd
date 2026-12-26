<#
.SYNOPSIS
    Builds and packages a release archive for DocuMD on Windows.

.DESCRIPTION
    Compiles `documd-cli` in release mode, runs a smoke check on the produced binary,
    packages `documd.exe`, `README.md`, and `LICENSE` into a versioned `.zip` archive
    under `dist/`, and writes a `.sha256` checksum file.

.EXAMPLE
    .\scripts\release-windows.ps1
    .\scripts\release-windows.ps1 -WithOcr
    .\scripts\release-windows.ps1 -Target x86_64-pc-windows-msvc -OutDir .\dist
#>
[CmdletBinding()]
param(
    [string]$Target = "x86_64-pc-windows-msvc",
    [switch]$WithOcr,
    [string]$OutDir = "dist"
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
Push-Location $RepoRoot

try {
    $CargoToml = Get-Content -Path (Join-Path $RepoRoot "Cargo.toml") -Raw
    if ($CargoToml -notmatch '(?m)^version\s*=\s*"([^"]+)"') {
        throw "Could not extract workspace version from Cargo.toml"
    }
    $Version = $Matches[1]

    $BuildArgs = @("build", "--release", "-p", "documd-cli", "--target", $Target)
    $FeatureSuffix = ""
    if ($WithOcr) {
        $BuildArgs += @("--features", "ocr")
        $FeatureSuffix = "-ocr"
    }

    Write-Host "Building documd v$Version for $Target$FeatureSuffix..."
    & cargo @BuildArgs
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build failed with exit code $LASTEXITCODE"
    }

    $BinaryPath = Join-Path $RepoRoot "target\$Target\release\documd.exe"
    if (-not (Test-Path $BinaryPath)) {
        throw "Expected release binary not found at $BinaryPath"
    }

    $VersionOutput = & $BinaryPath version
    if ($LASTEXITCODE -ne 0) {
        throw "Smoke check failed for $BinaryPath"
    }
    Write-Host "Smoke check passed: $VersionOutput"

    $PackageName = "documd-v$Version-$Target$FeatureSuffix"
    $DistPath = if ([System.IO.Path]::IsPathRooted($OutDir)) { $OutDir } else { Join-Path $RepoRoot $OutDir }
    $StageDir = Join-Path $DistPath $PackageName
    $ArchivePath = Join-Path $DistPath "$PackageName.zip"
    $ChecksumPath = "$ArchivePath.sha256"

    if (Test-Path $StageDir) { Remove-Item -Recurse -Force $StageDir }
    if (Test-Path $ArchivePath) { Remove-Item -Force $ArchivePath }

    New-Item -ItemType Directory -Path $StageDir -Force | Out-Null
    Copy-Item -Path $BinaryPath -Destination (Join-Path $StageDir "documd.exe")
    Copy-Item -Path (Join-Path $RepoRoot "README.md") -Destination (Join-Path $StageDir "README.md")
    Copy-Item -Path (Join-Path $RepoRoot "LICENSE") -Destination (Join-Path $StageDir "LICENSE")

    Compress-Archive -Path (Join-Path $StageDir "*") -DestinationPath $ArchivePath -CompressionLevel Optimal
    Remove-Item -Recurse -Force $StageDir

    $Hash = (Get-FileHash -Path $ArchivePath -Algorithm SHA256).Hash.ToLowerInvariant()
    "$Hash  $PackageName.zip" | Set-Content -Path $ChecksumPath -Encoding ASCII

    $BinaryBytes = (Get-Item $BinaryPath).Length
    $ArchiveBytes = (Get-Item $ArchivePath).Length
    Write-Host ("Release binary:  {0} ({1:N2} MiB)" -f $BinaryPath, ($BinaryBytes / 1MB))
    Write-Host ("Release archive: {0} ({1:N2} MiB)" -f $ArchivePath, ($ArchiveBytes / 1MB))
    Write-Host "SHA-256:         $Hash"
}
finally {
    Pop-Location
}
