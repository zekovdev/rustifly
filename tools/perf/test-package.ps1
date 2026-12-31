# Static + in-memory checks only. The installer and the updater never run.
$ErrorActionPreference='Stop'
$root = Join-Path $PSScriptRoot '../../packaging/windows'
$script=Join-Path $root 'installieren.ps1'
$errors=$null
$ast=[System.Management.Automation.Language.Parser]::ParseFile((Resolve-Path $script).Path,[ref]$null,[ref]$errors)
if ($errors.Count) { throw $errors[0] }
$check=$ast.Find({param($item)
    $item -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $item.Name -eq 'Test-RustiflyPayload'
}, $false)
if (!$check) { throw 'Missing preflight' }
. ([scriptblock]::Create($check.Extent.Text))
function Confirm-PayloadCase([int]$machine,[string]$platform,[long]$space,[bool]$expected,[bool]$damaged=$false) {
    $stream=[IO.MemoryStream]::new()
    $writer=[IO.BinaryWriter]::new($stream)
    try {
        $writer.Write([uint16]0x5A4D)
        $stream.Position=60
        $writer.Write([uint32]64)
        $writer.Write([uint32]0x4550)
        $writer.Write([uint16]$machine)
        if (!$damaged) { $stream.SetLength(1024) }
        $stream.Position=0
        $pass=$true
        try { Test-RustiflyPayload $stream $space $platform } catch { $pass=$false }
        if ($pass -ne $expected) { throw "Unexpected result for $machine on $platform, $space bytes" }
    } finally { $writer.Dispose();$stream.Dispose() }
}
Confirm-PayloadCase 34404 AMD64 8MB $true
Confirm-PayloadCase 43620 ARM64 8MB $true
Confirm-PayloadCase 43620 AMD64 8MB $false
Confirm-PayloadCase 34404 x86 8MB $false
Confirm-PayloadCase 34404 AMD64 1MB $false
Confirm-PayloadCase 34404 AMD64 8MB $false $true
[xml]$wix=Get-Content -Raw -Encoding utf8 -LiteralPath (Join-Path $root 'rustifly.wxs')
if (!$wix.SelectSingleNode("//*[@Id='RustiflyNeedsSpace']") -or $wix.SelectSingleNode("//*[@Id='ARPNOREPAIR']")) { throw 'Missing MSI repair or storage check' }
$spaceCheck = $wix.SelectSingleNode("//*[local-name()='InstallExecuteSequence']/*[@Action='RustiflyNeedsSpace']")
if (!$spaceCheck -or $spaceCheck.After -ne 'CostFinalize' -or
    $spaceCheck.Condition -ne 'OutOfDiskSpace = 1 AND NOT (REMOVE = "ALL")') {
    throw 'MSI must allow OutOfDiskSpace=0 and uninstall even when space is low'
}
'Passed six in-memory payload checks and MSI XML checks.'
