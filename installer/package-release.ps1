param(
    [string] $Iscc,
    [string] $RepositoryUrl,
    [string] $ReleaseTag
)

$ErrorActionPreference = 'Stop'
$updateKey = $env:DISPLAYWIZARD_UPDATE_KEY
# Keep the signing key out of the environment passed to compilers and other child processes.
if ($updateKey) { Remove-Item Env:DISPLAYWIZARD_UPDATE_KEY }
if ($ReleaseTag -and !$updateKey) {
    throw 'Set the DISPLAYWIZARD_UPDATE_KEY repository secret before building a tagged release.'
}
if ($updateKey -and $RepositoryUrl -cnotmatch '^https://github\.com/([A-Za-z0-9][A-Za-z0-9-]*/[A-Za-z0-9_.-]+)/?$') {
    throw 'Signed updates require a public GitHub repository URL.'
}
$repository = if ($updateKey) { $Matches[1] }
$root = Split-Path $PSScriptRoot -Parent
$originalEncodedFlags = $env:CARGO_ENCODED_RUSTFLAGS
$rsa = $null
$utf8 = [Text.UTF8Encoding]::new($false)

function Write-UpdateManifest($artifact, $variant) {
    $manifestPath = Join-Path $output "DisplayWizard-$variant-update.json"
    $manifest = [ordered]@{
        schema = 1
        repository = $repository
        version = $version
        archive = Split-Path $artifact -Leaf
        size = (Get-Item -LiteralPath $artifact).Length
        sha256 = (Get-FileHash -LiteralPath $artifact -Algorithm SHA256).Hash.ToLowerInvariant()
        notes = ([IO.File]::ReadAllText((Join-Path $root 'RELEASE-NOTES.md'))).Trim()
    } | ConvertTo-Json
    $bytes = $utf8.GetBytes($manifest)
    [IO.File]::WriteAllBytes($manifestPath, $bytes)
    [IO.File]::WriteAllBytes("$manifestPath.sig", $rsa.SignData($bytes, 'SHA256'))
    return @($manifestPath, "$manifestPath.sig")
}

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
    if ($updateKey -and $version -cnotmatch '^\d+\.\d+\.\d+$') {
        throw 'Updates require a stable major.minor.patch version.'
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
    $assets = @($portable)
    $markerPath = Join-Path $payload 'DisplayWizard.portable.json'
    $marker = '{}'
    if ($updateKey) {
        $rsa = [Security.Cryptography.RSACryptoServiceProvider]::new()
        $rsa.PersistKeyInCsp = $false
        $rsa.FromXmlString($updateKey)
        if ($rsa.KeySize -lt 2048 -or $rsa.PublicOnly) {
            throw 'The update signing secret must contain an RSA private key of at least 2048 bits.'
        }
        $marker = @{ repository = $repository; publicKey = $rsa.ToXmlString($false) } | ConvertTo-Json -Compress
    }
    [IO.File]::WriteAllText($markerPath, $marker, $utf8)
    Compress-Archive -LiteralPath $payload -DestinationPath $portable
    if ($rsa) { $assets += Write-UpdateManifest $portable 'portable' }
    Remove-Item -LiteralPath $markerPath

    if ($Iscc) {
        Build-PayloadExecutables -Binaries $binaries -Payload $payload -Version $version
        [IO.File]::WriteAllText((Join-Path $payload 'DisplayWizard.installed.json'), $marker, $utf8)
        $defines = @("/DAppVersion=$version", "/DPayload=$payload", "/DOutputDir=$output")
        if ($RepositoryUrl) { $defines += "/DAppUrl=$RepositoryUrl" }
        & $Iscc @defines (Join-Path $PSScriptRoot 'DisplayWizard.iss')
        if ($LASTEXITCODE -ne 0) { throw 'Installer build failed' }
        $setup = Join-Path $output "DisplayWizard-$version-setup.exe"
        $assets += $setup
        if ($rsa) { $assets += Write-UpdateManifest $setup 'setup' }
    }

    New-Item -ItemType Directory -Force $dist | Out-Null
    foreach ($variant in 'portable', 'setup') {
        $manifestName = "DisplayWizard-$variant-update.json"
        foreach ($name in $manifestName, "$manifestName.sig") {
            $destination = Join-Path $dist $name
            if ($assets -notcontains (Join-Path $output $name) -and [IO.File]::Exists($destination)) {
                [IO.File]::Delete($destination)
            }
        }
    }
    Copy-Item -LiteralPath $assets -Destination $dist -Force
}
finally {
    if ($rsa) { $rsa.Dispose() }
    $env:CARGO_ENCODED_RUSTFLAGS = $originalEncodedFlags
    Pop-Location
}
