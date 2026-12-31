# Installs Rustifly for the current user. Run it again to update.
param(
    [ValidatePattern('^[0-9a-f]{32}$')][string]$CleanupId,
    [ValidatePattern('^[0-9a-f]{64}$')][string]$PreviousHash,
    [int]$WaitId,
    [long]$Started
)
$ErrorActionPreference = 'Stop'
$target = Join-Path $env:LOCALAPPDATA 'Programs\Rustifly'
$exe = Join-Path $target 'rustifly.exe'
# A running copy can be renamed while Windows still holds its image open.
# Only remove the exact backup from this update, after the old session exits.
if ($PSBoundParameters.Count -gt 0) {
    if (!$CleanupId -or !$PreviousHash -or !$WaitId -or !$Started) { throw 'Unvollstaendige Parameter' }
    $old = Join-Path $target "restore-$CleanupId.exe"
    $owner = Get-Process -Id $WaitId -ErrorAction SilentlyContinue
    if ($owner -and $owner.StartTime.ToUniversalTime().Ticks -eq $Started -and $owner.Path -in @($exe, $old)) {
        $owner.WaitForExit()
    }
    for ($i = 0; $i -lt 12; $i++) {
        if (!(Test-Path -LiteralPath $old -PathType Leaf)) { return }
        foreach ($path in @($target, $old)) {
            if ((Get-Item -LiteralPath $path -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Unerwartete Verknuepfung' }
        }
        if ((Get-FileHash -LiteralPath $old).Hash -ne $PreviousHash) { throw 'Datei wurde ersetzt' }
        try {
            Remove-Item -LiteralPath $old -Force
            return
        } catch {
            if ($i -eq 11) { throw }
            Start-Sleep -Seconds 1
        }
    }
    return
}

function Test-RustiflyPayload([IO.Stream]$stream, [long]$available, [string]$architecture) {
    $reader=[IO.BinaryReader]::new($stream,[Text.Encoding]::ASCII,$true)
    try {
        if ($stream.Length -lt 64 -or $reader.ReadUInt16() -ne 0x5A4D) { throw 'EXE unvollstaendig' }
        $stream.Position=60
        $pos=$reader.ReadUInt32()
        if ($pos -lt 64 -or $pos -gt $stream.Length - 24) { throw 'PE-Kopf unvollstaendig' }
        $stream.Position=$pos
        if ($reader.ReadUInt32() -ne 0x4550) { throw 'PE-Kopf ungueltig' }
        $machine=$reader.ReadUInt16()
        if (!(($machine -eq 34404 -and $architecture -in @('AMD64','ARM64')) -or
              ($machine -eq 43620 -and $architecture -eq 'ARM64'))) { throw 'Das Paket passt nicht zu diesem Prozessor.' }
        if ($available -lt ($stream.Length + 4MB)) { throw 'Zu wenig freier Speicherplatz.' }
    } finally { $reader.Dispose() }
}

New-Item -ItemType Directory -Force $target | Out-Null
$id = [Guid]::NewGuid().ToString('N')
$stage = Join-Path $target "update-$id.exe"
$previous = Join-Path $target "restore-$id.exe"
$source = Join-Path $PSScriptRoot 'rustifly.exe'
$hadVersion = Test-Path -LiteralPath $exe
$running = Get-Process -Name rustifly -ErrorAction SilentlyContinue |
    Where-Object { $_.Path -eq $exe } | Select-Object -First 1
if ($running) {
    $startedAt = $running.StartTime.ToUniversalTime().Ticks
    $previousDigest = (Get-FileHash -LiteralPath $exe).Hash
}
$replaced = $false
try {
    $architecture = if ($env:PROCESSOR_ARCHITEW6432) { $env:PROCESSOR_ARCHITEW6432 } else { $env:PROCESSOR_ARCHITECTURE }
    $drive = [IO.DriveInfo]::new([IO.Path]::GetPathRoot($target))
    $stream=[IO.File]::OpenRead($source)
    try {
        Test-RustiflyPayload $stream $drive.AvailableFreeSpace $architecture
        $expected = (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash
        $digest = "$source.sha256"
        if ((Test-Path -LiteralPath $digest) -and ((Get-Content -LiteralPath $digest -Raw).Trim() -ne $expected)) {
            throw 'Die Pruefsumme der EXE stimmt nicht mit dem Paket ueberein.'
        }
        Copy-Item -LiteralPath $source -Destination $stage
    } finally { $stream.Dispose() }
    if ((Get-FileHash -LiteralPath $stage).Hash -ne $expected) { throw 'Dateipruefung fehlgeschlagen' }
    if ($hadVersion) {
        [System.IO.File]::Replace($stage, $exe, $previous)
    } else {
        [System.IO.File]::Move($stage, $exe)
    }
    $replaced = $true
    $check = Start-Process -FilePath $exe -ArgumentList '--version' -WindowStyle Hidden -Wait -PassThru
    if ($check.ExitCode -ne 0) { throw 'Starttest fehlgeschlagen' }
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'LICENSE') -Destination $target -Force
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'THIRD-PARTY-NOTICES.txt') -Destination $target -Force
} catch {
    if ($replaced -and $hadVersion -and (Test-Path -LiteralPath $previous)) {
        [System.IO.File]::Replace($previous, $exe, $stage)
    } elseif ($replaced -and !$hadVersion) {
        Remove-Item -LiteralPath $exe -Force
    }
    throw "Installation fehlgeschlagen. $($_.Exception.Message) Lade das Paket erneut und starte es zur Reparatur. Deine Profildaten bleiben erhalten."
} finally {
    if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Force }
}
if (Test-Path -LiteralPath $previous) {
    try {
        Remove-Item -LiteralPath $previous -Force
    } catch {
        if (!$running -or (Get-FileHash -LiteralPath $previous).Hash -ne $previousDigest) { throw }
        $hostExe = if ($PSVersionTable.PSEdition -eq 'Core') { 'pwsh.exe' } else { 'powershell.exe' }
        $params = @('-NoProfile', '-NonInteractive', '-File', ('"' + $PSCommandPath + '"'),
            '-CleanupId', $id, '-PreviousHash', $previousDigest, '-WaitId', $running.Id, '-Started', $startedAt)
        $worker = Start-Process -FilePath (Join-Path $PSHOME $hostExe) -ArgumentList $params -WindowStyle Hidden -PassThru
        if ($worker.WaitForExit(1200) -and $worker.ExitCode -ne 0) {
            Write-Warning 'Die alte Datei konnte nicht automatisch entfernt werden.'
        } else {
            'Das Update ist ab dem naechsten Start aktiv.'
        }
    }
}

$links = @(
    (Join-Path ([Environment]::GetFolderPath('Programs')) 'Rustifly.lnk'),
    (Join-Path ([Environment]::GetFolderPath('Desktop')) 'Rustifly.lnk')
)
$shell = New-Object -ComObject WScript.Shell
foreach ($path in $links) {
    $link = $shell.CreateShortcut($path)
    $link.TargetPath = $exe
    $link.WorkingDirectory = $target
    $link.IconLocation = "$exe,0"
    $link.Description = 'Rustifly'
    $link.Save()
}

$uninstall = Join-Path $target 'deinstallieren.ps1'
@'
# Removes the program and its shortcuts. Settings and sign-in stay.
$target = Join-Path $env:LOCALAPPDATA 'Programs\Rustifly'
$exe = Join-Path $target 'rustifly.exe'
Get-Process rustifly -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe } | Stop-Process -Force
Start-Sleep -Seconds 1
foreach ($folder in 'Programs', 'Desktop') {
    Remove-Item (Join-Path ([Environment]::GetFolderPath($folder)) 'Rustifly.lnk') -ErrorAction SilentlyContinue
}
Remove-Item 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Rustifly' -ErrorAction SilentlyContinue
foreach ($file in 'rustifly.exe', 'LICENSE', 'THIRD-PARTY-NOTICES.txt', 'deinstallieren.ps1') {
    Remove-Item (Join-Path $target $file) -ErrorAction SilentlyContinue
}
if (-not (Get-ChildItem $target -Force)) { Remove-Item $target }
'@ | Set-Content $uninstall -Encoding utf8

$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Rustifly'
New-Item $key -Force | Out-Null
$values = @{
    DisplayName = 'Rustifly'; DisplayVersion = (Get-Item -LiteralPath $exe).VersionInfo.ProductVersion; Publisher = 'zekovdev'
    DisplayIcon = $exe; InstallLocation = $target
    UninstallString = "powershell.exe -NoProfile -ExecutionPolicy Bypass -File `"$uninstall`""
}
foreach ($name in $values.Keys) { Set-ItemProperty $key $name $values[$name] }
Set-ItemProperty $key EstimatedSize ([int]((Get-Item $exe).Length / 1KB)) -Type DWord
Set-ItemProperty $key NoModify 1 -Type DWord
Set-ItemProperty $key NoRepair 1 -Type DWord

Get-Item $exe, $links[0], $links[1] | Select-Object FullName, Length
"Registriert: $((Get-ItemProperty $key).DisplayName) $((Get-ItemProperty $key).DisplayVersion)"
& $exe --version
"Installation fertig"
