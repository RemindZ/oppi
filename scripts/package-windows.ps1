#Requires -Version 7.0
[CmdletBinding()]
param(
    [switch] $RequireSignPath,
    [string] $OutputDirectory = 'output'
)
$previousSkipBuild = $env:OPPI_NATIVE_SKIP_CARGO_BUILD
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
    $out = [IO.Path]::GetFullPath($OutputDirectory, $PWD.Path)
    $bin = 'packages/native/bin/win32-x64'
    $executables = @("$bin/oppi-shell.exe", "$bin/oppi-server.exe")
    if ($RequireSignPath) {
        # Verify the original files before prepack can run either binary.
        $signed = @{}
        $thumbprint = $null
        foreach ($exe in $executables) {
            $signature = Get-AuthenticodeSignature -LiteralPath $exe
            if ($signature.Status -ne 'Valid' -or $signature.SignatureType -ne 'Authenticode' -or
                -not $signature.TimeStamperCertificate -or
                $signature.SignerCertificate.GetNameInfo('SimpleName', $false) -cne 'SignPath Foundation') {
                throw "Expected a valid timestamped SignPath Foundation signature on $exe"
            }
            $thumbprint ??= $signature.SignerCertificate.Thumbprint
            if ($signature.SignerCertificate.Thumbprint -ne $thumbprint) { throw 'Windows signers differ.' }
            $signed[$exe] = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
        }
        $env:OPPI_NATIVE_SKIP_CARGO_BUILD = '1'
    } else {
        Write-Warning 'Building without an Authenticode signature requirement.'
    }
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
        if ($package -eq 'cli' -and $packed.dependencies.$dependency -cne $version) {
            throw "$package must depend on $dependency@$version"
        }
        $dependency = $packed.name
        if ($package -eq 'native') {
            if ($packed.dependencies -or $packed.optionalDependencies -or $packed.peerDependencies) {
                throw 'The Rust package must install without a JavaScript dependency tree'
            }
            if (($packed.os -join ',') -ne 'win32' -or ($packed.cpu -join ',') -ne 'x64') {
                throw 'Expected a Windows x64 native package'
            }
        }
    }
    pnpm --filter @oppiai/native verify:pack
    if ($LASTEXITCODE -ne 0) { throw 'Native package verification failed' }

    $sources = [ordered]@{
        'oppi.exe' = "$bin/oppi-shell.exe"
        'oppi-server.exe' = "$bin/oppi-server.exe"
        'START-HERE.md' = 'docs/windows-portable.md'
        'memory.md' = 'docs/memory.md'
        'providers.md' = 'docs/providers.md'
        'provider-parity.md' = 'docs/provider-parity.md'
        'privacy.md' = 'docs/privacy.md'
        'LICENSE' = 'LICENSE'
        'THIRD-PARTY-NOTICES.txt' = "$bin/THIRD-PARTY-NOTICES.txt"
    }
    foreach ($image in 'oppi-account-setup','oppi-claude','oppi-accounts','oppi-usage','oppi-subscription','oppi-claude-plan','oppi-copilot') {
        $sources["images/$image.png"] = "docs/images/$image.png"
    }
    New-Item -ItemType Directory -Force -Path "$app/images" | Out-Null
    node scripts/build-provider-guide.mjs "$app/providers.html"
    if ($LASTEXITCODE -ne 0) { throw 'Offline provider guide generation failed' }
    foreach ($file in $sources.Keys) {
        Copy-Item -LiteralPath $sources[$file] -Destination (Join-Path $app $file) -Force
    }
    $files = @($sources.Keys) + 'providers.html'
    $checksums = foreach ($file in $files) {
        $hash = (Get-FileHash -LiteralPath (Join-Path $app $file) -Algorithm SHA256).Hash.ToLowerInvariant()
        "$hash  $file"
    }
    $checksums | Set-Content -LiteralPath "$app/SHA256SUMS.txt" -Encoding ascii
    if ((& "$app/oppi.exe" --version) -ne "OPPi $version" -or (& "$app/oppi-server.exe" --version) -ne $version) {
        throw 'Portable binary version mismatch'
    }
    # Only include the selected files, even if the build folder contains older output.
    $zip = [IO.Compression.ZipArchive]::new([IO.File]::Create($archive), [IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($file in $files + 'SHA256SUMS.txt') {
            [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, (Join-Path $app $file), $file) | Out-Null
        }
    } finally {
        $zip.Dispose()
    }
    if ($RequireSignPath) {
        $inspect = Join-Path $out 'verify-signed'
        New-Item -ItemType Directory -Force -Path $inspect | Out-Null
        tar -xf $artifacts[-1] -C $inspect package/bin/win32-x64/oppi-shell.exe package/bin/win32-x64/oppi-server.exe
        if ($LASTEXITCODE -ne 0) { throw 'Could not verify the native npm archive' }
        Expand-Archive -LiteralPath $archive -DestinationPath $inspect -Force
        foreach ($name in 'oppi.exe', 'oppi-server.exe') {
            $exe = $sources[$name]
            $npmExe = Split-Path -Leaf $exe
            foreach ($path in "$inspect/$name", "$inspect/package/bin/win32-x64/$npmExe") {
                if ((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -ne $signed[$exe]) {
                    throw "Archive does not contain the verified signed binary $path"
                }
            }
        }
    }
    $hashes = foreach ($file in $artifacts) {
        $hash = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
        $relative = [IO.Path]::GetRelativePath($out, $file).Replace('\','/')
        "$hash  $relative"
    }
    $hashes | Set-Content -LiteralPath "$out/SHA256SUMS.txt" -Encoding ascii
    Write-Output "Built $archive"
} finally {
    $env:OPPI_NATIVE_SKIP_CARGO_BUILD = $previousSkipBuild
    Pop-Location
}
