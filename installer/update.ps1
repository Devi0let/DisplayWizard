# Embedded in the Windows executable. Keep compatible with Windows PowerShell 5.1.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$root = [IO.Path]::GetDirectoryName($env:DWU_EXE)
$work = $env:DWU_WORKSPACE
$installed = $env:DWU_PACKAGE -eq 'setup'
$variant = if ($installed) { 'setup' } else { 'portable' }
$markerName = if ($installed) { 'DisplayWizard.installed.json' } else { 'DisplayWizard.portable.json' }
$requiredFiles = @('DisplayWizard.exe', 'tools/DisplayWizard-cli.exe', $markerName)
$packageFiles = $requiredFiles + @(
    'tools/DisplayWizard.ico', 'docs/README.md', 'docs/README.ru.md', 'docs/NOTICE.txt'
)

function Get-Feed($directory) {
    $feed = [IO.File]::ReadAllText((Join-Path $directory $markerName)) | ConvertFrom-Json
    if ($feed.repository -cnotmatch '^[A-Za-z0-9][A-Za-z0-9-]*/[A-Za-z0-9_.-]+$' -or
        ($feed.repository.Split('/')[-1] -in '.', '..') -or
        $feed.publicKey -cnotmatch '^<RSAKeyValue><Modulus>[A-Za-z0-9+/=]+</Modulus><Exponent>[A-Za-z0-9+/=]+</Exponent></RSAKeyValue>$') {
        throw 'Invalid update configuration.'
    }
    return $feed
}

function Get-SignedManifest($feed, [byte[]] $bytes, [byte[]] $signature, [string] $version) {
    $rsa = [Security.Cryptography.RSACryptoServiceProvider]::new()
    try {
        $rsa.PersistKeyInCsp = $false
        $rsa.FromXmlString($feed.publicKey)
        if ($rsa.KeySize -lt 2048 -or !$rsa.VerifyData($bytes, 'SHA256', $signature)) {
            throw 'The update signature is invalid.'
        }
    }
    finally { $rsa.Dispose() }
    $manifest = [Text.Encoding]::UTF8.GetString($bytes) | ConvertFrom-Json
    if ($manifest.schema -ne 1 -or $manifest.repository -cne $feed.repository -or
        $manifest.version -cne $version -or
        $manifest.archive -cne (Get-PackageName $version) -or
        $manifest.sha256 -cnotmatch '^[0-9a-f]{64}$' -or
        $manifest.size -le 0 -or $manifest.size -gt 100MB) {
        throw 'The signed update manifest does not describe the selected release.'
    }
    return $manifest
}

function Get-PackageName([string] $version) {
    if ($installed) { return "DisplayWizard-$version-setup.exe" }
    return "DisplayWizard-$version-portable.zip"
}

function Get-EmbeddedReleaseManifest($feed, [string] $body, [string] $version) {
    # Base64 preserves the exact signed bytes across GitHub's JSON and Markdown handling.
    $pattern = "(?m)^<!-- displaywizard-update-v1 $variant\r?\n([A-Za-z0-9+/=]+)\r?\n([A-Za-z0-9+/=]+)\r?\n-->\r?$"
    $records = [regex]::Matches($body, $pattern)
    if ($records.Count -eq 0) { return }
    if ($records.Count -ne 1) { throw 'The release contains duplicate update records.' }
    $encodedManifest = $records[0].Groups[1].Value
    $encodedSignature = $records[0].Groups[2].Value
    if ($encodedManifest.Length -gt 88KB -or $encodedSignature.Length -gt 3KB) {
        throw 'The update record is too large.'
    }
    $bytes = [Convert]::FromBase64String($encodedManifest)
    $signature = [Convert]::FromBase64String($encodedSignature)
    return Get-SignedManifest $feed $bytes $signature $version
}

function Get-Release($feed, [string] $target, [switch] $AllowCurrent) {
    $endpoint = if ($target) { "tags/v$target" } else { 'latest' }
    $headers = @{ Accept = 'application/vnd.github+json'; 'User-Agent' = 'DisplayWizard' }
    $release = Invoke-RestMethod -UseBasicParsing -TimeoutSec 20 -Headers $headers `
        -Uri "https://api.github.com/repos/$($feed.repository)/releases/$endpoint"
    if ($release.draft -or $release.prerelease -or $release.tag_name -cnotmatch '^v(\d+\.\d+\.\d+)$') {
        if ($target) { throw 'The selected stable release is unavailable.' }
        return
    }
    $version = $Matches[1]
    $current = [version]$env:DWU_VERSION
    if ([version]$version -lt $current -or
        ([version]$version -eq $current -and !$AllowCurrent) -or
        ($target -and $version -cne $target)) {
        if ($target) { throw 'The selected release is no longer an update.' }
        return
    }
    $packageName = Get-PackageName $version
    $asset = $release.assets | Where-Object { $_.state -eq 'uploaded' -and $_.name -ceq $packageName } | Select-Object -First 1
    if (!$asset) {
        if ($target) { throw 'The selected release is missing its update package.' }
        return
    }
    $manifest = Get-EmbeddedReleaseManifest $feed $release.body $version
    if (!$manifest) {
        if ($target) { throw 'The selected release is missing its signed update record.' }
        return
    }
    $uri = "https://github.com/$($feed.repository)/releases/download/v$version"
    if ($manifest.size -ne $asset.size) { throw 'The reported package size changed.' }
    return @{ Manifest = $manifest; Uri = "$uri/$packageName" }
}

function Expand-Package($archive, $directory) {
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip = [IO.Compression.ZipFile]::OpenRead($archive)
    try {
        $files = @{}
        $size = 0L
        foreach ($entry in $zip.Entries) {
            $name = $entry.FullName.Replace('\', '/')
            if ($name.EndsWith('/')) { continue }
            if (!$name.StartsWith('DisplayWizard/', [StringComparison]::Ordinal)) {
                throw "Unexpected package entry: $name"
            }
            $relative = $name.Substring('DisplayWizard/'.Length)
            if ($relative -cnotin $packageFiles -and
                $relative -cnotmatch '^docs/(media/[a-zA-Z0-9_-]+\.png|Rust-Licenses/(COPYRIGHT-library\.html|licenses/[a-zA-Z0-9_+.-]+\.txt))$') {
                throw "Unexpected package entry: $name"
            }
            if ($relative.Split('/')[-1] -in '.', '..' -or $files.ContainsKey($relative)) {
                throw "Invalid package entry: $name"
            }
            $size += $entry.Length
            if ($size -gt 150MB) { throw 'The uncompressed package is too large.' }
            $path = Join-Path $directory $relative
            [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($path)) | Out-Null
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $path)
            $files[$relative] = $true
        }
        foreach ($required in $requiredFiles) {
            if (!$files.ContainsKey($required)) { throw "The package is missing $required." }
        }
        # Replace the main executable last. All staged file names have passed the package allowlist.
        return @($files.Keys | Where-Object { $_ -ne 'DisplayWizard.exe' } | Sort-Object) + @('DisplayWizard.exe')
    }
    finally { $zip.Dispose() }
}

function Get-SafeItem($path) {
    $item = Get-Item -LiteralPath $path -Force -ErrorAction SilentlyContinue
    if ($item -and ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "The update cannot replace or follow a link: $path"
    }
    return $item
}

function Get-SafeDestination($relative) {
    $path = $root
    $parts = $relative.Split('/')
    for ($i = 0; $i -lt $parts.Length; $i++) {
        $path = Join-Path $path $parts[$i]
        $item = Get-SafeItem $path
        if ($item -and $item.PSIsContainer -ne ($i -lt $parts.Length - 1)) {
            throw "Unexpected file or directory at $path"
        }
    }
    if ($item -and $item.IsReadOnly) { throw "The file is read-only: $path" }
    return $path
}

function Move-IntoPlace($source, $destination) {
    if ([IO.File]::Exists($destination)) {
        [IO.File]::Replace($source, $destination, [NullString]::Value)
    } else {
        [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($destination)) | Out-Null
        [IO.File]::Move($source, $destination)
    }
}

function Start-DisplayWizard($ready, $rollback) {
    $info = [Diagnostics.ProcessStartInfo]::new($env:DWU_EXE, '--show')
    $info.WorkingDirectory = $root
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardInput = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    foreach ($key in @($info.EnvironmentVariables.Keys)) {
        if ($key.StartsWith('DWU_')) { $info.EnvironmentVariables.Remove($key) }
    }
    if ($ready) { $info.EnvironmentVariables['DWU_READY'] = $ready }
    if ($rollback) { $info.EnvironmentVariables['DWU_ROLLBACK'] = $rollback }
    return [Diagnostics.Process]::Start($info)
}

function Save-Package($release) {
    $manifest = $release.Manifest
    $archive = Join-Path $work $manifest.archive
    Invoke-WebRequest -UseBasicParsing -TimeoutSec 90 -Uri $release.Uri -OutFile $archive
    if ((Get-Item -LiteralPath $archive).Length -ne $manifest.size -or
        (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ine $manifest.sha256) {
        throw 'The update package failed its SHA-256 integrity check.'
    }
    return $archive
}

function Wait-ForHandoff($parent) {
    $go = Join-Path $work 'go'
    [IO.File]::WriteAllText((Join-Path $work 'prepared'), '')
    $wait = [Diagnostics.Stopwatch]::StartNew()
    while (![IO.File]::Exists($go)) {
        if ($parent.HasExited) { return $false }
        if ($wait.Elapsed.TotalMinutes -gt 15) { throw 'The program did not confirm the restart.' }
        Start-Sleep -Milliseconds 100
    }
    if (!$parent.WaitForExit(30000)) { throw 'DisplayWizard did not close in time.' }
    return $true
}

function Confirm-Startup($process, $ready, $version) {
    $wait = [Diagnostics.Stopwatch]::StartNew()
    while (!$process.HasExited -and $wait.Elapsed.TotalSeconds -lt 30) {
        if ([IO.File]::Exists($ready) -and [IO.File]::ReadAllText($ready) -ceq $version) { return }
        Start-Sleep -Milliseconds 100
    }
    throw 'The updated DisplayWizard did not confirm startup.'
}

function Stop-Replacement($process) {
    if ($process -and !$process.HasExited) {
        $process.Kill()
        if (!$process.WaitForExit(10000)) { throw 'The new process did not stop.' }
    }
}

function Install-PortableRelease($feed, $release, $parent) {
    $archive = Save-Package $release

    $stage = Join-Path $root ('.displaywizard-update-' + [guid]::NewGuid().ToString('N'))
    $payload = Join-Path $stage 'payload'
    $backup = Join-Path $stage 'backup'
    $lockPath = Join-Path $root '.displaywizard-update.lock'
    $lock = $null
    $replacement = $null
    $preserveBackup = $false
    $changed = [Collections.Generic.List[string]]::new()
    try {
        [IO.Directory]::CreateDirectory($stage) | Out-Null
        $files = Expand-Package $archive $payload
        $nextFeed = Get-Feed $payload
        if ($nextFeed.repository -cne $feed.repository -or $nextFeed.publicKey -cne $feed.publicKey) {
            throw 'The portable update is configured for a different update source.'
        }
        $destinations = @{}
        foreach ($file in $files) {
            $destinations[$file] = Get-SafeDestination $file
        }
        # Refuse to restart until both staging and backup have succeeded on the destination drive.
        Get-SafeItem $lockPath | Out-Null
        $lock = [IO.File]::Open($lockPath, 'OpenOrCreate', 'ReadWrite', 'None')
        foreach ($file in $files) {
            $destination = $destinations[$file]
            if ([IO.File]::Exists($destination)) {
                $original = Join-Path $backup $file
                [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($original)) | Out-Null
                [IO.File]::Copy($destination, $original)
            }
        }
        if (!(Wait-ForHandoff $parent)) { return }

        try {
            foreach ($file in $files) {
                Move-IntoPlace (Join-Path $payload $file) $destinations[$file]
                $changed.Add($file)
            }
            $ready = Join-Path $work 'ready'
            $replacement = Start-DisplayWizard $ready $null
            Confirm-Startup $replacement $ready $release.Manifest.version
        }
        catch {
            $reason = $_.Exception.Message
            try {
                Stop-Replacement $replacement
                for ($i = $changed.Count - 1; $i -ge 0; $i--) {
                    $file = $changed[$i]
                    $original = Join-Path $backup $file
                    if ([IO.File]::Exists($original)) {
                        # Keep the backup intact if restoring a later file fails.
                        $restore = Join-Path $stage 'restore.tmp'
                        [IO.File]::Copy($original, $restore, $true)
                        Move-IntoPlace $restore $destinations[$file]
                    } else {
                        [IO.File]::Delete($destinations[$file])
                    }
                }
                (Start-DisplayWizard $null $reason).Dispose()
            }
            catch {
                $preserveBackup = $true
                throw "Update failed: $reason. Recovery failed: $($_.Exception.Message). Backup: $backup"
            }
        }
    }
    finally {
        if ($replacement) { $replacement.Dispose() }
        if ($lock) {
            $lock.Dispose()
            Remove-Item -LiteralPath $lockPath -Force -ErrorAction SilentlyContinue
        }
        if (!$preserveBackup) {
            Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
}

function Get-RegisteredInstallScope {
    $uninstallKey = 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{7C6F1E4A-9C2D-4E6B-9A4F-3A2B5D8E1F07}_is1'
    $directory = [IO.Path]::GetFullPath($root).TrimEnd('\')
    $scopes = @(
        foreach ($hive in 'CurrentUser', 'LocalMachine') {
            $base = [Microsoft.Win32.RegistryKey]::OpenBaseKey($hive, 'Registry64')
            try {
                $entry = $base.OpenSubKey($uninstallKey)
                if ($entry) {
                    try {
                        $location = $entry.GetValue('InstallLocation', '')
                        if ($location -and [IO.Path]::GetFullPath($location).TrimEnd('\') -ieq $directory) {
                            if ($hive -eq 'LocalMachine') { '/ALLUSERS' } else { '/CURRENTUSER' }
                        }
                    }
                    finally { $entry.Dispose() }
                }
            }
            finally { $base.Dispose() }
        }
    )
    if ($scopes.Count -ne 1) { throw 'Could not identify the registered DisplayWizard installation.' }
    return $scopes[0]
}

function Invoke-VerifiedSetup($path, $manifest, $scope) {
    # Keep the verified file locked against writes/deletion until Setup exits, including elevation.
    $handle = [IO.File]::Open($path, 'Open', 'Read', 'Read')
    try {
        if ($handle.Length -ne $manifest.size -or
            (Get-FileHash -InputStream $handle -Algorithm SHA256).Hash -ine $manifest.sha256) {
            throw 'The verified Setup file changed before launch.'
        }
        # Double any trailing slashes before the closing quote in the Windows command line.
        $directory = $root -replace '(\\+)$', '$1$1'
        $arguments = "/VERYSILENT /SUPPRESSMSGBOXES /SP- /NORESTART /RESTARTEXITCODE=20 /NOCLOSEAPPLICATIONS /NORESTARTAPPLICATIONS /DWUPDATE $scope /DIR=`"$directory`""
        $info = [Diagnostics.ProcessStartInfo]::new($path, $arguments)
        $info.WorkingDirectory = $work
        $info.UseShellExecute = $true
        $info.WindowStyle = [Diagnostics.ProcessWindowStyle]::Hidden
        if ($scope -eq '/ALLUSERS') { $info.Verb = 'runas' }
        $setup = [Diagnostics.Process]::Start($info)
        try {
            $setup.WaitForExit()
            return $setup.ExitCode
        }
        finally { $setup.Dispose() }
    }
    finally { $handle.Dispose() }
}

function Install-SetupRelease($feed, $release, $parent) {
    $scope = Get-RegisteredInstallScope
    $archive = Save-Package $release
    # Have the signed installer for this version on hand before closing the running app.
    $previous = Get-Release $feed $env:DWU_VERSION -AllowCurrent
    $previousArchive = Save-Package $previous
    $lockPath = $env:DWU_LOCK
    [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($lockPath)) | Out-Null
    $lock = [IO.File]::Open($lockPath, 'OpenOrCreate', 'ReadWrite', 'None')
    $replacement = $null
    $restored = $null
    $setupChangedFiles = $false
    try {
        if (!(Wait-ForHandoff $parent)) { return }
        try {
            $exitCode = Invoke-VerifiedSetup $archive $release.Manifest $scope
            # These Inno Setup exit codes stop before setup starts modifying the installation.
            $setupChangedFiles = $exitCode -notin 1, 2, 7, 8
            if ($exitCode -ne 0) { throw "Setup exited with code $exitCode." }
            $ready = Join-Path $work 'ready'
            $replacement = Start-DisplayWizard $ready $null
            Confirm-Startup $replacement $ready $release.Manifest.version
        }
        catch {
            $reason = $_.Exception.Message
            try {
                Stop-Replacement $replacement
                if ($setupChangedFiles) {
                    $rollbackCode = Invoke-VerifiedSetup $previousArchive $previous.Manifest $scope
                    if ($rollbackCode -ne 0) { throw "Previous Setup exited with code $rollbackCode." }
                }
                $ready = Join-Path $work 'restored'
                $restored = Start-DisplayWizard $ready $reason
                Confirm-Startup $restored $ready $previous.Manifest.version
            }
            catch { throw "Update failed: $reason. Recovery failed: $($_.Exception.Message)" }
        }
    }
    finally {
        if ($replacement) { $replacement.Dispose() }
        if ($restored) { $restored.Dispose() }
        $lock.Dispose()
    }
}

if ($MyInvocation.InvocationName -eq '.') { return }

$parent = $null
try {
    $feed = Get-Feed $root
    if ($env:DWU_MODE -eq 'Check') {
        $release = Get-Release $feed ''
        if ($release) {
            [Console]::WriteLine($release.Manifest.version)
            [Console]::WriteLine([string]$release.Manifest.notes)
        }
    } elseif ($env:DWU_MODE -eq 'Install') {
        if ($env:DWU_TARGET -cnotmatch '^\d+\.\d+\.\d+$') { throw 'Invalid target version.' }
        $parent = [Diagnostics.Process]::GetProcessById([int]$env:DWU_PID)
        $null = $parent.Handle
        $release = Get-Release $feed $env:DWU_TARGET
        if ($installed) {
            Install-SetupRelease $feed $release $parent
        } else {
            Install-PortableRelease $feed $release $parent
        }
    } else {
        throw 'Unknown updater mode.'
    }
}
catch {
    [Console]::Error.WriteLine($_.Exception.Message)
    if ($parent -and $parent.HasExited -and [IO.File]::Exists((Join-Path $work 'go'))) {
        Add-Type -AssemblyName System.Windows.Forms
        [Windows.Forms.MessageBox]::Show($_.Exception.Message, 'DisplayWizard') | Out-Null
    }
    exit 1
}
finally {
    if ($parent) { $parent.Dispose() }
    if ($work) { Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue }
}
