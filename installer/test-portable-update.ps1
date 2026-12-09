$ErrorActionPreference = 'Stop'
$testRoot = Join-Path ([IO.Path]::GetTempPath()) ('DisplayWizard update test & ' + [guid]::NewGuid().ToString('N'))
[IO.Directory]::CreateDirectory($testRoot) | Out-Null
$app = Join-Path $testRoot 'app'
[IO.Directory]::CreateDirectory($app) | Out-Null
$env:DWU_EXE = Join-Path $app 'DisplayWizard.exe'
$env:DWU_VERSION = '1.0.0'
$env:DWU_WORKSPACE = Join-Path $testRoot 'work'
. "$PSScriptRoot/portable-update.ps1"

function Assert($condition, [string] $message) {
    if (!$condition) { throw $message }
}

function Assert-Rejected([scriptblock] $operation, [string] $expectedError) {
    try { & $operation }
    catch {
        Assert ($_.Exception.Message -like "*$expectedError*") "Unexpected error: $_"
        return
    }
    throw "Expected error: $expectedError"
}

function Invoke-RestMethod($Uri, [switch] $UseBasicParsing, $TimeoutSec, $Headers) {
    Assert ($Uri -like 'https://api.github.com/repos/example/DisplayWizard/releases/*') "Unexpected API URI: $Uri"
    return $releaseResponse
}

function Invoke-WebRequest($Uri, [switch] $UseBasicParsing, $TimeoutSec, $OutFile) {
    Assert ($Uri -like "https://github.com/example/DisplayWizard/releases/download/v2.0.0/*") "Unexpected asset URI: $Uri"
    if ($OutFile) {
        [IO.File]::Copy($fixtureZip, $OutFile, $true)
        if ($script:corruptArchive) { [IO.File]::AppendAllText($OutFile, 'corrupt') }
        return
    }
    $bytes = if ($Uri.EndsWith('.sig')) { $script:signature } else { $manifestBytes }
    return @{ RawContentStream = [IO.MemoryStream]::new([byte[]]$bytes) }
}

function Start-DisplayWizard($ready, $rollback) {
    Assert ([IO.File]::Exists((Join-Path $work 'prepared'))) 'Restarted before staging'
    $process = [pscustomobject]@{ HasExited = $false }
    $process | Add-Member -MemberType ScriptMethod -Name Dispose -Value {}
    if ($rollback) {
        $script:rolledBack = $true
        Assert ([IO.File]::ReadAllText($env:DWU_EXE) -eq 'old') 'Started before restore completed'
    } elseif ($script:failStartup) {
        $process.HasExited = $true
    } else {
        Assert ([IO.File]::ReadAllText($env:DWU_EXE) -eq 'new') 'Started before install completed'
        [IO.File]::WriteAllText($ready, '2.0.0')
    }
    return $process
}

$rsa = [Security.Cryptography.RSACryptoServiceProvider]::new(2048)
try {
    $rsa.PersistKeyInCsp = $false
    $feed = @{ repository = 'example/DisplayWizard'; publicKey = $rsa.ToXmlString($false) }
    $marker = $feed | ConvertTo-Json -Compress
    [IO.File]::WriteAllText((Join-Path $app $markerName), $marker)
    [IO.File]::WriteAllText((Join-Path $app 'config.toml'), 'keep my settings')
    [IO.File]::WriteAllText((Join-Path $app 'config-folder.txt'), 'keep my config pointer')

    $package = Join-Path $testRoot 'DisplayWizard'
    [IO.Directory]::CreateDirectory((Join-Path $package 'tools')) | Out-Null
    [IO.Directory]::CreateDirectory((Join-Path $package 'docs')) | Out-Null
    foreach ($file in 'DisplayWizard.exe', 'tools/DisplayWizard-cli.exe', 'docs/README.md') {
        [IO.File]::WriteAllText((Join-Path $package $file), 'new')
    }
    [IO.File]::WriteAllText((Join-Path $package $markerName), $marker)
    $fixtureZip = Join-Path $testRoot 'approved.zip'
    Compress-Archive -LiteralPath $package -DestinationPath $fixtureZip
    $zipName = 'DisplayWizard-2.0.0-portable.zip'
    $manifest = @{
        schema = 1; repository = $feed.repository; version = '2.0.0'; archive = $zipName
        sha256 = (Get-FileHash -LiteralPath $fixtureZip -Algorithm SHA256).Hash.ToLowerInvariant()
        size = (Get-Item -LiteralPath $fixtureZip).Length; notes = 'Update notes'
    } | ConvertTo-Json -Compress
    $manifestBytes = [Text.Encoding]::UTF8.GetBytes($manifest)
    $signature = $rsa.SignData($manifestBytes, 'SHA256')
    $releaseResponse = @{
        tag_name = 'v2.0.0'; draft = $false; prerelease = $false
        assets = @(
            @{ name = $manifestName; state = 'uploaded'; size = $manifestBytes.Length }
            @{ name = "$manifestName.sig"; state = 'uploaded'; size = $signature.Length }
            @{ name = $zipName; state = 'uploaded'; size = (Get-Item -LiteralPath $fixtureZip).Length }
        )
    }
    $feed = Get-Feed $app
    $release = Get-Release $feed ''
    Assert ($release.Manifest.notes -eq 'Update notes') 'Could not verify or read the approved manifest'
    $releaseResponse.prerelease = $true
    Assert (!(Get-Release $feed '')) 'Offered a prerelease'
    $releaseResponse.prerelease = $false
    $signature[0] = $signature[0] -bxor 1
    Assert-Rejected { Get-Release $feed '' } 'signature is invalid'
    $signature[0] = $signature[0] -bxor 1

    [IO.Directory]::CreateDirectory($work) | Out-Null
    [IO.File]::WriteAllText((Join-Path $work 'go'), '')
    $fakeParent = [pscustomobject]@{ HasExited = $false }
    $fakeParent | Add-Member -MemberType ScriptMethod -Name WaitForExit -Value { return $true }
    [IO.Directory]::CreateDirectory((Join-Path $app 'tools')) | Out-Null
    foreach ($file in 'DisplayWizard.exe', 'tools/DisplayWizard-cli.exe') {
        [IO.File]::WriteAllText((Join-Path $app $file), 'old')
    }

    $corruptArchive = $true
    Assert-Rejected { Install-Release $feed $release $fakeParent } 'integrity check'
    Assert (![IO.File]::Exists((Join-Path $work 'prepared'))) 'Prepared a corrupt archive'
    Assert ([IO.File]::ReadAllText($env:DWU_EXE) -eq 'old') 'Changed the executable before verification'
    $corruptArchive = $false

    $failStartup = $true
    $rolledBack = $false
    Install-Release $feed $release $fakeParent
    Assert $rolledBack 'Failed to restart the previous version'
    foreach ($file in 'DisplayWizard.exe', 'tools/DisplayWizard-cli.exe') {
        Assert ([IO.File]::ReadAllText((Join-Path $app $file)) -eq 'old') "Failed to restore $file"
    }
    Assert (![IO.File]::Exists((Join-Path $app 'docs/README.md'))) 'Failed to remove a newly created file on rollback'

    $failStartup = $false
    $rolledBack = $false
    $locked = [IO.File]::Open($env:DWU_EXE, 'Open', 'Read', 'Read')
    try { Install-Release $feed $release $fakeParent }
    finally { $locked.Dispose() }
    Assert $rolledBack 'Failed to restart after a file replacement error'
    Assert ([IO.File]::ReadAllText((Join-Path $app 'tools/DisplayWizard-cli.exe')) -eq 'old') 'Left the CLI partly updated'

    Install-Release $feed $release $fakeParent
    Assert ([IO.File]::ReadAllText((Join-Path $app 'tools/DisplayWizard-cli.exe')) -eq 'new') 'Failed to update the CLI'
    Assert ([IO.File]::ReadAllText((Join-Path $app 'config.toml')) -eq 'keep my settings') 'Modified a user file'
    Assert ([IO.File]::ReadAllText((Join-Path $app 'config-folder.txt')) -eq 'keep my config pointer') 'Modified the config folder pointer'
    Assert (!(Get-ChildItem -LiteralPath $app -Force -Filter '.displaywizard-update*')) 'Left transaction files behind'
    Write-Output 'Portable update verification, installation and rollback passed.'
}
finally {
    $rsa.Dispose()
    Remove-Item -LiteralPath $testRoot -Recurse -Force
}
