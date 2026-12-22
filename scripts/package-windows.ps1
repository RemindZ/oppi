#Requires -Version 7.0
$ErrorActionPreference = 'Stop'
Push-Location (Resolve-Path (Join-Path $PSScriptRoot '..'))
try {
    if (-not $IsWindows -or (node -p "process.arch") -ne 'x64') {
        throw 'Build the portable Windows release on Windows with x64 Node.js.'
    }
    $version = (Get-Content -LiteralPath 'package.json' -Raw | ConvertFrom-Json).version
    if ($version -notmatch '^\d+\.\d+\.\d+(-[a-z]+\.\d+)?$') { throw 'Unexpected release version' }
    $name = "OPPi-$version-win32-x64"
    $out = Join-Path $PWD 'output'
    $archive = Join-Path $out "$name.zip"
    $app = Join-Path $out $name
    $npm = Join-Path $out 'npm'
    New-Item -ItemType Directory -Force -Path $app,$npm | Out-Null
    $artifacts = @($archive)
    foreach ($package in 'pi-package','cli','native') {
        $manifest = Get-Content -LiteralPath "packages/$package/package.json" -Raw | ConvertFrom-Json
        if ($manifest.version -ne $version) { throw "Inconsistent version in $package" }
        pnpm --dir "packages/$package" pack --pack-destination $npm
        if ($LASTEXITCODE -ne 0) { throw "Packaging $package failed" }
        $artifacts += Join-Path $npm "oppiai-$package-$version.tgz"
        if ($package -eq 'native') {
            $packed = tar -xOf $artifacts[-1] package/package.json | ConvertFrom-Json
            if ($LASTEXITCODE -ne 0 -or ($packed.os -join ',') -ne 'win32' -or ($packed.cpu -join ',') -ne 'x64') {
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
