#Requires -Version 7.0
$ErrorActionPreference = 'Stop'
Push-Location (Resolve-Path (Join-Path $PSScriptRoot '..'))
try {
    if (-not $IsWindows -or (node -p "process.arch") -ne 'x64') {
        throw 'Build the portable Windows release on Windows with x64 Node.js.'
    }
    $version = (Get-Content -LiteralPath 'package.json' -Raw | ConvertFrom-Json).version
    if (-not $version -or [string]($version -as [semver]) -cne $version) { throw 'Expected a semantic version' }
    $entry = Get-Content -LiteralPath 'CHANGELOG.md' | Where-Object { $_ -match '^## [0-9]' } | Select-Object -First 1
    if ($entry -cnotmatch "^## $([regex]::Escape($version)) - \d{4}-\d{2}-\d{2}$") {
        throw "Add a dated entry for $version at the top of CHANGELOG.md before packaging"
    }
    $name = "OPPi-$version-win32-x64"
    $out = Join-Path $PWD 'output'
    $archive = Join-Path $out "$name.zip"
    $app = Join-Path $out $name
    $npm = Join-Path $out 'npm'
    New-Item -ItemType Directory -Force -Path $app,$npm | Out-Null
    $artifacts = @($archive)
    $dependency = $null
    foreach ($package in 'pi-package','cli','native') {
        $manifest = Get-Content -LiteralPath "packages/$package/package.json" -Raw | ConvertFrom-Json
        if ($manifest.version -cne $version) { throw "Inconsistent version in $package" }
        pnpm --dir "packages/$package" pack --pack-destination $npm
        if ($LASTEXITCODE -ne 0) { throw "Packaging $package failed" }
        $artifacts += Join-Path $npm "oppiai-$package-$version.tgz"
        $packed = tar -xOf $artifacts[-1] package/package.json | ConvertFrom-Json
        if ($LASTEXITCODE -ne 0 -or $packed.name -cne "@oppiai/$package" -or $packed.version -cne $version) {
            throw "Unexpected package or version in $package archive"
        }
        if ($dependency -and $packed.dependencies.$dependency -cne $version) {
            throw "$package must depend on $dependency@$version"
        }
        $dependency = $packed.name
        if ($package -eq 'native') {
            if (($packed.os -join ',') -ne 'win32' -or ($packed.cpu -join ',') -ne 'x64') {
                throw 'Expected a Windows x64 native package'
            }
        }
    }
    pnpm --filter @oppiai/native verify:pack
    if ($LASTEXITCODE -ne 0) { throw 'Native package verification failed' }

    $bin = 'packages/native/bin/win32-x64'
    $sources = [ordered]@{
        'oppi.exe' = "$bin/oppi-shell.exe"
        'oppi-server.exe' = "$bin/oppi-server.exe"
        'START-HERE.md' = 'docs/windows-portable.md'
        'memory.md' = 'docs/memory.md'
        'LICENSE' = 'LICENSE'
        'THIRD-PARTY-NOTICES.txt' = "$bin/THIRD-PARTY-NOTICES.txt"
    }
    $files = foreach ($file in $sources.Keys) {
        $target = Join-Path $app $file
        Copy-Item -LiteralPath $sources[$file] -Destination $target -Force
        $target
    }
    if ((& "$app/oppi.exe" --version) -ne "OPPi $version" -or (& "$app/oppi-server.exe" --version) -ne $version) {
        throw 'Portable binary version mismatch'
    }
    Compress-Archive -LiteralPath $files -DestinationPath $archive -Force
    $hashes = foreach ($file in $artifacts) {
        $hash = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
        $relative = [IO.Path]::GetRelativePath($out, $file).Replace('\','/')
        "$hash  $relative"
    }
    $hashes | Set-Content -LiteralPath "$out/SHA256SUMS.txt" -Encoding ascii
    Write-Output "Built $archive"
} finally {
    Pop-Location
}
