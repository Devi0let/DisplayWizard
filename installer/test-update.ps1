$ErrorActionPreference = 'Stop'
$testRoot = Join-Path ([IO.Path]::GetTempPath()) ('DisplayWizard update test & ' + [guid]::NewGuid().ToString('N'))
[IO.Directory]::CreateDirectory($testRoot) | Out-Null
$app = Join-Path $testRoot 'app'
[IO.Directory]::CreateDirectory($app) | Out-Null
$env:DWU_EXE = Join-Path $app 'DisplayWizard.exe'
$env:DWU_VERSION = '1.0.0'
$env:DWU_WORKSPACE = Join-Path $testRoot 'work'
Remove-Item Env:DWU_PACKAGE -ErrorAction SilentlyContinue
. "$PSScriptRoot/update.ps1"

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
    Assert ($Uri -ceq "https://github.com/example/DisplayWizard/releases/download/v2.0.0/$zipName" -and $OutFile) "Unexpected asset URI: $Uri"
    [IO.File]::Copy($fixtureZip, $OutFile, $true)
    if ($script:corruptArchive) { [IO.File]::AppendAllText($OutFile, 'corrupt') }
}

function New-TestUpdateRecord($kind, $bytes, $signature) {
    $encoded = [Convert]::ToBase64String($bytes)
    $proof = [Convert]::ToBase64String($signature)
    return "<!-- displaywizard-update-v1 $kind`n$encoded`n$proof`n-->"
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
    $record = New-TestUpdateRecord 'portable' $manifestBytes $signature
    $releaseResponse = @{
        tag_name = 'v2.0.0'; draft = $false; prerelease = $false
        body = "Unsigned release description`n`n$record`n"
        assets = @(
            @{ name = 'DisplayWizard-2.0.0-setup.exe'; state = 'uploaded'; size = 1 }
            @{ name = $zipName; state = 'uploaded'; size = (Get-Item -LiteralPath $fixtureZip).Length }
        )
    }
    $feed = Get-Feed $app
    $release = Get-Release $feed ''
    Assert ($release.Manifest.notes -eq 'Update notes') 'Could not verify or read the approved manifest'
    $releaseResponse.prerelease = $true
    Assert (!(Get-Release $feed '')) 'Offered a prerelease'
    $releaseResponse.prerelease = $false
    $releaseResponse.body = "$record`n`n$record`n"
    Assert-Rejected { Get-Release $feed '' } 'duplicate update records'
    $signature[0] = $signature[0] -bxor 1
    $releaseResponse.body = New-TestUpdateRecord 'portable' $manifestBytes $signature
    Assert-Rejected { Get-Release $feed '' } 'signature is invalid'

    [IO.Directory]::CreateDirectory($work) | Out-Null
    [IO.File]::WriteAllText((Join-Path $work 'go'), '')
    $fakeParent = [pscustomobject]@{ HasExited = $false }
    $fakeParent | Add-Member -MemberType ScriptMethod -Name WaitForExit -Value { return $true }
    [IO.Directory]::CreateDirectory((Join-Path $app 'tools')) | Out-Null
    foreach ($file in 'DisplayWizard.exe', 'tools/DisplayWizard-cli.exe') {
        [IO.File]::WriteAllText((Join-Path $app $file), 'old')
    }

    $corruptArchive = $true
    Assert-Rejected { Install-PortableRelease $feed $release $fakeParent } 'integrity check'
    Assert (![IO.File]::Exists((Join-Path $work 'prepared'))) 'Prepared a corrupt archive'
    Assert ([IO.File]::ReadAllText($env:DWU_EXE) -eq 'old') 'Changed the executable before verification'
    $corruptArchive = $false

    $failStartup = $true
    $rolledBack = $false
    Install-PortableRelease $feed $release $fakeParent
    Assert $rolledBack 'Failed to restart the previous version'
    foreach ($file in 'DisplayWizard.exe', 'tools/DisplayWizard-cli.exe') {
        Assert ([IO.File]::ReadAllText((Join-Path $app $file)) -eq 'old') "Failed to restore $file"
    }
    Assert (![IO.File]::Exists((Join-Path $app 'docs/README.md'))) 'Failed to remove a newly created file on rollback'

    $failStartup = $false
    $rolledBack = $false
    $locked = [IO.File]::Open($env:DWU_EXE, 'Open', 'Read', 'Read')
    try { Install-PortableRelease $feed $release $fakeParent }
    finally { $locked.Dispose() }
    Assert $rolledBack 'Failed to restart after a file replacement error'
    Assert ([IO.File]::ReadAllText((Join-Path $app 'tools/DisplayWizard-cli.exe')) -eq 'old') 'Left the CLI partly updated'

    Install-PortableRelease $feed $release $fakeParent
    Assert ([IO.File]::ReadAllText((Join-Path $app 'tools/DisplayWizard-cli.exe')) -eq 'new') 'Failed to update the CLI'
    Assert ([IO.File]::ReadAllText((Join-Path $app 'config.toml')) -eq 'keep my settings') 'Modified a user file'
    Assert ([IO.File]::ReadAllText((Join-Path $app 'config-folder.txt')) -eq 'keep my config pointer') 'Modified the config folder pointer'
    Assert (!(Get-ChildItem -LiteralPath $app -Force -Filter '.displaywizard-update*')) 'Left transaction files behind'
    Write-Output 'Portable update verification, installation and rollback passed.'

    & {
        $env:DWU_PACKAGE = 'setup'
        $env:DWU_LOCK = Join-Path $testRoot 'installed.lock'
        . "$PSScriptRoot/update.ps1"
        function New-SetupFixture($version) {
            $name = "DisplayWizard-$version-setup.exe"
            $fixture = Join-Path $testRoot $name
            [IO.File]::WriteAllText($fixture, $version)
            $json = @{
                schema = 1; repository = $feed.repository; version = $version; archive = $name
                size = (Get-Item -LiteralPath $fixture).Length
                sha256 = (Get-FileHash -LiteralPath $fixture -Algorithm SHA256).Hash.ToLowerInvariant()
            } | ConvertTo-Json -Compress
            $bytes = [Text.Encoding]::UTF8.GetBytes($json)
            $record = New-TestUpdateRecord 'setup' $bytes ($rsa.SignData($bytes, 'SHA256'))
            $description = "$record`n`n$($script:record)`n".Replace("`n", "`r`n")
            $manifest = Get-EmbeddedReleaseManifest $feed $description $version
            Assert ($manifest.version -ceq $version) 'Could not verify the embedded Setup record'
            return @{ Uri = $fixture; Manifest = $manifest }
        }

        $previousSetup = New-SetupFixture '1.0.0'
        $nextSetup = New-SetupFixture '2.0.0'
        $runs = [Collections.Generic.List[string]]::new()

        function Get-RegisteredInstallScope { return '/ALLUSERS' }
        function Invoke-WebRequest($Uri, [switch] $UseBasicParsing, $TimeoutSec, $OutFile) {
            [IO.File]::Copy($Uri, $OutFile, $true)
            if ($corruptPrevious -and $Uri -eq $previousSetup.Uri) {
                [IO.File]::AppendAllText($OutFile, 'corrupt')
            }
        }
        function Get-Release($feed, [string] $target, [switch] $AllowCurrent) {
            Assert ($AllowCurrent -and $target -eq '1.0.0') 'Requested the wrong recovery version'
            return $previousSetup
        }
        function Invoke-VerifiedSetup($path, $manifest, $scope) {
            Assert ($scope -eq '/ALLUSERS') 'Changed installation scope'
            Assert ([IO.File]::Exists((Join-Path $work 'prepared'))) 'Ran Setup before preparation'
            $runs.Add($manifest.version)
            if ($manifest.version -eq '2.0.0' -and $setupExit -eq 2) { return 2 }
            [IO.File]::WriteAllText($env:DWU_EXE, $manifest.version)
            if ($manifest.version -eq '2.0.0') { return $setupExit }
            return 0
        }
        function Start-DisplayWizard($ready, $rollback) {
            $version = [IO.File]::ReadAllText($env:DWU_EXE)
            Assert ($version -eq $(if ($rollback) { '1.0.0' } else { '2.0.0' })) 'Restarted the wrong installed version'
            $process = [pscustomobject]@{ HasExited = $false }
            $process | Add-Member -MemberType ScriptMethod -Name Dispose -Value {}
            if (!$rollback -and $badSetupStartup) {
                $process.HasExited = $true
            } else {
                [IO.File]::WriteAllText($ready, $version)
            }
            return $process
        }

        [IO.File]::WriteAllText($env:DWU_EXE, '1.0.0')
        [IO.File]::Delete((Join-Path $work 'prepared'))
        $corruptPrevious = $true
        Assert-Rejected { Install-SetupRelease $feed $nextSetup $fakeParent } 'integrity check'
        Assert (![IO.File]::Exists((Join-Path $work 'prepared'))) 'Closed the app without a verified recovery installer'
        $corruptPrevious = $false

        $setupExit = 2
        $badSetupStartup = $false
        Install-SetupRelease $feed $nextSetup $fakeParent
        Assert (($runs -join ',') -eq '2.0.0') 'Reran Setup after cancellation before installation'
        $runs.Clear()

        $setupExit = 5
        Install-SetupRelease $feed $nextSetup $fakeParent
        Assert (($runs -join ',') -eq '2.0.0,1.0.0') 'Failed to recover after Setup failed'
        $runs.Clear()

        $setupExit = 0
        $badSetupStartup = $true
        Install-SetupRelease $feed $nextSetup $fakeParent
        Assert (($runs -join ',') -eq '2.0.0,1.0.0') 'Failed to recover after the installed app failed to start'
        $runs.Clear()

        $badSetupStartup = $false
        Install-SetupRelease $feed $nextSetup $fakeParent
        Assert (($runs -join ',') -eq '2.0.0') 'Failed to install the approved Setup'
        Assert ([IO.File]::ReadAllText((Join-Path $app 'config.toml')) -eq 'keep my settings') 'Modified a user file'
        Write-Output 'Installed update verification, cancellation, installation and rollback passed.'
    }
}
finally {
    $rsa.Dispose()
    Remove-Item -LiteralPath $testRoot -Recurse -Force
}
