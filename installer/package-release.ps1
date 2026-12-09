param(
    [string] $Iscc,
    [string] $RepositoryUrl,
    [string] $ReleaseTag
)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$originalEncodedFlags = $env:CARGO_ENCODED_RUSTFLAGS

function Build-PayloadExecutables {
    param([string] $Binaries, [string] $Payload, [string] $Version, [switch] $Portable)

    $features = @()
    if ($Portable) { $features = @('--features', 'portable') }
    cargo build --release --locked @features
    if ($LASTEXITCODE -ne 0) { throw 'Release build failed' }

    $cli = Join-Path $Binaries 'DisplayWizard-cli.exe'
    $cliVersion = & $cli --version
    if ($LASTEXITCODE -ne 0 -or $cliVersion -ne "DisplayWizard-cli $Version") {
        throw "Unexpected CLI version: $cliVersion"
    }

    Copy-Item -LiteralPath (Join-Path $Binaries 'DisplayWizard.exe') -Destination $Payload
    Copy-Item -LiteralPath $cli, (Join-Path $Binaries 'DisplayWizard.ico') -Destination (Join-Path $Payload 'tools')
}

Push-Location $root
try {
    $metadata = cargo metadata --format-version 1 --no-deps --locked | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'cargo metadata failed' }
    $package = $metadata.packages | Where-Object name -eq 'displaywizard'
    $version = $package.version
    if ($ReleaseTag -and $ReleaseTag -cne "v$version") {
        throw "Tag $ReleaseTag must match manifest version v$version"
    }

    $rustRoot = rustc --print sysroot
    if ($LASTEXITCODE -ne 0) { throw 'Could not locate the Rust sysroot' }
    $cargoHome = if ($env:CARGO_HOME) {
        [IO.Path]::GetFullPath($env:CARGO_HOME)
    } else {
        Join-Path ([Environment]::GetFolderPath('UserProfile')) '.cargo'
    }

    # Keep workstation paths out of panic messages in the distributed executables.
    $encodedSeparator = [char]0x1f
    $flags = if ($originalEncodedFlags) {
        $originalEncodedFlags.Split($encodedSeparator)
    } elseif ($env:RUSTFLAGS) {
        $env:RUSTFLAGS -split '\s+' | Where-Object { $_ }
    }
    $env:CARGO_ENCODED_RUSTFLAGS = (@($flags | Where-Object { $_ }) + @(
        "--remap-path-prefix=$root=/DisplayWizard"
        "--remap-path-prefix=$cargoHome=/cargo"
        "--remap-path-prefix=$rustRoot=/rust"
    )) -join $encodedSeparator
    $binaries = Join-Path $metadata.target_directory 'release'
    $dist = Join-Path $root 'dist'
    $staging = Join-Path $metadata.target_directory "package/$([guid]::NewGuid())"
    $payload = Join-Path $staging 'DisplayWizard'
    $output = Join-Path $staging 'release'
    $docs = Join-Path $payload 'docs'
    $rustNotices = Join-Path $docs 'Rust-Licenses'
    New-Item -ItemType Directory -Force $output, (Join-Path $payload 'tools'), $rustNotices | Out-Null
    Copy-Item -LiteralPath README.md, README.ru.md, legal/NOTICE.txt -Destination $docs
    Copy-Item -LiteralPath media -Destination $docs -Recurse

    $rustDocs = Join-Path $rustRoot 'share/doc/rust'
    Copy-Item -LiteralPath (Join-Path $rustDocs 'COPYRIGHT-library.html'), (Join-Path $rustDocs 'licenses') -Destination $rustNotices -Recurse

    Build-PayloadExecutables -Binaries $binaries -Payload $payload -Version $version -Portable
    $portable = Join-Path $output "DisplayWizard-$version-portable.zip"
    Compress-Archive -LiteralPath $payload -DestinationPath $portable
    $assets = @($portable)

    if ($Iscc) {
        Build-PayloadExecutables -Binaries $binaries -Payload $payload -Version $version
        $defines = @("/DAppVersion=$version", "/DPayload=$payload", "/DOutputDir=$output")
        if ($RepositoryUrl) { $defines += "/DAppUrl=$RepositoryUrl" }
        & $Iscc @defines (Join-Path $PSScriptRoot 'DisplayWizard.iss')
        if ($LASTEXITCODE -ne 0) { throw 'Installer build failed' }
        $assets += Join-Path $output "DisplayWizard-$version-setup.exe"
    }

    $hashes = Get-FileHash -LiteralPath $assets -Algorithm SHA256 | ForEach-Object {
        "$($_.Hash.ToLowerInvariant())  $(Split-Path $_.Path -Leaf)"
    }
    $checksumFile = Join-Path $output 'SHA256SUMS.txt'
    Set-Content -LiteralPath $checksumFile -Value $hashes -Encoding ascii
    New-Item -ItemType Directory -Force $dist | Out-Null
    Copy-Item -LiteralPath ($assets + $checksumFile) -Destination $dist -Force
}
finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $originalEncodedFlags
    Pop-Location
}
