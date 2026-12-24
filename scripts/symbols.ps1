# symbols.ps1 - keep the debug symbols (PDBs) of every released Type3arabi binary (docs/07 §6, docs/06).
#
# PDBs are never shipped. The release workflow collects them next to the exact binaries that went into the
# MSI and uploads them as the workflow artifact "symbols-<version>". GitHub deletes artifacts after at most
# 90 days, so after each release the Owner fetches them into a private folder that is kept for good.
#
#   Collect (release.yml, after build-installer.ps1):
#     ./scripts/symbols.ps1 -Collect -Out target/symbols
#   Fetch a release's symbols (any time within 90 days of the tag):
#     powershell -ExecutionPolicy Bypass -File .\scripts\symbols.ps1 -Fetch v1.1.6 [-Out <folder>] [-RunId <release.yml run>]
#   Check a folder, or that a folder matches installed (or other) binaries:
#     powershell -ExecutionPolicy Bypass -File .\scripts\symbols.ps1 -Verify <folder> [-Against "C:\Program Files\Type3arabi"]
#
# A PDB matches a binary when its GUID and age equal the binary's CodeView record (RSDS). Signing does not
# change that record, so symbols collected from the unsigned build also match the signed release.
# Layout: <version>\x64\t3a_tip.{dll,pdb}, t3a-hotkey.exe + t3a_hotkey.pdb, Type3arabi Settings.exe +
# type3arabi_settings.pdb; <version>\x86\t3a_tip.{dll,pdb}; manifest.txt. A symbol path for the
# imm32_harness: T3A_SYMPATH=<version>\x64.
[CmdletBinding(DefaultParameterSetName = "Verify")]
param(
    [Parameter(ParameterSetName = "Collect", Mandatory)][switch]$Collect,
    [Parameter(ParameterSetName = "Fetch", Mandatory)][string]$Fetch,
    [Parameter(ParameterSetName = "Verify", Mandatory)][string]$Verify,
    [Parameter(ParameterSetName = "Verify")][string]$Against,
    [Parameter(ParameterSetName = "Collect")][Parameter(ParameterSetName = "Fetch")][string]$Out,
    [Parameter(ParameterSetName = "Fetch")][string]$RunId,
    [string]$Repo = "ArabSeven/type3arabi"
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot

# Binary (payload-relative) -> its PDB (build-relative), per architecture folder.
$Map = @(
    @{ Arch = "x64"; Bin = "x64\t3a_tip.dll"; Pdb = "target\tip\x86_64-pc-windows-msvc\release\t3a_tip.pdb" },
    @{ Arch = "x86"; Bin = "x86\t3a_tip.dll"; Pdb = "target\tip\i686-pc-windows-msvc\release\t3a_tip.pdb" },
    @{ Arch = "x64"; Bin = "t3a-hotkey.exe"; Pdb = "target\tip\x86_64-pc-windows-msvc\release\t3a_hotkey.pdb" },
    @{ Arch = "x64"; Bin = "Type3arabi Settings.exe"; Pdb = "target\settings\release\type3arabi_settings.pdb" }
)

function Get-PeDebugId([string]$Path) {
    # The CodeView record of a PE file: "RSDS", GUID (16), age (4), PDB path. Read from the debug directory.
    $b = [System.IO.File]::ReadAllBytes($Path)
    $pe = [BitConverter]::ToInt32($b, 0x3C)
    $magic = [BitConverter]::ToUInt16($b, $pe + 24)
    $dirs = $pe + 24 + $(if ($magic -eq 0x20B) { 112 } else { 96 })
    $dbgRva = [BitConverter]::ToUInt32($b, $dirs + 6 * 8)
    $dbgSize = [BitConverter]::ToUInt32($b, $dirs + 6 * 8 + 4)
    $nSec = [BitConverter]::ToUInt16($b, $pe + 6)
    $secs = $pe + 24 + [BitConverter]::ToUInt16($b, $pe + 20)
    function RvaToOffset([uint32]$rva) {
        for ($i = 0; $i -lt $nSec; $i++) {
            $s = $secs + 40 * $i
            $va = [BitConverter]::ToUInt32($b, $s + 12); $raw = [BitConverter]::ToUInt32($b, $s + 16)
            $ptr = [BitConverter]::ToUInt32($b, $s + 20)
            if ($rva -ge $va -and $rva -lt $va + [Math]::Max($raw, [BitConverter]::ToUInt32($b, $s + 8))) { return $ptr + $rva - $va }
        }
        throw "RVA $rva outside every section of $Path"
    }
    $off = RvaToOffset $dbgRva
    for ($e = 0; $e -lt $dbgSize / 28; $e++) {
        $d = $off + 28 * $e
        if ([BitConverter]::ToUInt32($b, $d + 12) -ne 2) { continue }   # IMAGE_DEBUG_TYPE_CODEVIEW
        $p = [BitConverter]::ToUInt32($b, $d + 24)
        if ([Text.Encoding]::ASCII.GetString($b, $p, 4) -ne "RSDS") { continue }
        $g = [byte[]]$b[($p + 4)..($p + 19)]
        return "{0}-{1}" -f ([Guid]::new($g)).ToString("N").ToUpper(), [BitConverter]::ToUInt32($b, $p + 20)
    }
    throw "no CodeView record in $Path"
}

function Get-PdbDebugId([string]$Path) {
    # MSF 7.00 superblock -> stream directory -> stream 1 (PDB info): version, signature, age, GUID.
    $b = [System.IO.File]::ReadAllBytes($Path)
    $magic = "Microsoft C/C++ MSF 7.00`r`n" + [char]0x1A + "DS"
    if ([Text.Encoding]::ASCII.GetString($b, 0, $magic.Length) -ne $magic) { throw "$Path is not an MSF 7.00 PDB" }
    $bs = [BitConverter]::ToUInt32($b, 32)
    $dirBytes = [BitConverter]::ToUInt32($b, 44)
    $mapAddr = [BitConverter]::ToUInt32($b, 52)
    $dirBlocks = [Math]::Ceiling($dirBytes / $bs)
    $dir = New-Object byte[] ($dirBlocks * $bs)
    for ($i = 0; $i -lt $dirBlocks; $i++) {
        $blk = [BitConverter]::ToUInt32($b, $mapAddr * $bs + 4 * $i)
        [Array]::Copy($b, $blk * $bs, $dir, $i * $bs, $bs)
    }
    $nStreams = [BitConverter]::ToUInt32($dir, 0)
    if ($nStreams -lt 2) { throw "$Path has no PDB info stream" }
    $size0 = [BitConverter]::ToUInt32($dir, 4)
    $blocks0 = if ($size0 -eq 0xFFFFFFFF) { 0 } else { [Math]::Ceiling($size0 / $bs) }
    # Stream 1's first block follows the sizes and stream 0's block list.
    $first = [BitConverter]::ToUInt32($dir, 4 + 4 * $nStreams + 4 * $blocks0)
    $info = $first * $bs
    $age = [BitConverter]::ToUInt32($b, $info + 8)
    $g = [byte[]]$b[($info + 12)..($info + 27)]
    return "{0}-{1}" -f ([Guid]::new($g)).ToString("N").ToUpper(), $age
}

function Test-SymbolFolder([string]$Dir, [string]$BinRoot) {
    # Every binary in $Dir (or in $BinRoot, when given) must have its matching PDB in $Dir.
    $bad = 0
    foreach ($m in $Map) {
        $pdb = Join-Path $Dir (Join-Path $m.Arch (Split-Path $m.Pdb -Leaf))
        $bin = if ($BinRoot) { Join-Path $BinRoot $m.Bin } else { Join-Path $Dir (Join-Path $m.Arch (Split-Path $m.Bin -Leaf)) }
        if (-not (Test-Path $pdb) -or -not (Test-Path $bin)) { Write-Host "MISSING  $bin / $pdb" -ForegroundColor Red; $bad++; continue }
        $pe = Get-PeDebugId $bin; $pd = Get-PdbDebugId $pdb
        if ($pe -eq $pd) { Write-Host ("match    {0,-26} {1}" -f $m.Bin, $pe) }
        else { Write-Host ("MISMATCH {0,-26} binary {1} pdb {2}" -f $m.Bin, $pe, $pd) -ForegroundColor Red; $bad++ }
    }
    return $bad
}

switch ($PSCmdlet.ParameterSetName) {
    "Collect" {
        $Version = (Select-String -Path (Join-Path $RepoRoot "Cargo.toml") -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
        $root = if ($Out) { $Out } else { Join-Path $RepoRoot "target\symbols" }
        $dest = Join-Path $root "v$Version"
        if (Test-Path $dest) { Remove-Item $dest -Recurse -Force }
        $payload = Join-Path $RepoRoot "target\installer\payload"
        $lines = @("Type3arabi $Version symbols. Commit $(git -C $RepoRoot rev-parse HEAD). PDB id = GUID-age.")
        foreach ($m in $Map) {
            $d = New-Item -ItemType Directory -Force (Join-Path $dest $m.Arch)
            Copy-Item (Join-Path $payload $m.Bin) $d
            Copy-Item (Join-Path $RepoRoot $m.Pdb) $d
            $lines += "{0}`t{1}`t{2}" -f $m.Bin, (Get-PeDebugId (Join-Path $payload $m.Bin)), (Get-FileHash (Join-Path $payload $m.Bin) -Algorithm SHA256).Hash.ToLower()
        }
        Set-Content -Path (Join-Path $dest "manifest.txt") -Value $lines -Encoding utf8
        if ((Test-SymbolFolder $dest) -ne 0) { throw "collected symbols do not match the payload binaries" }
        Write-Host "Symbols: $dest"
    }
    "Fetch" {
        $tag = $Fetch
        $root = if ($Out) { $Out } else { Join-Path $env:USERPROFILE "Type3arabi-symbols" }
        $dest = Join-Path $root $tag
        if (Test-Path $dest) { throw "$dest already exists; symbols are fetched once and kept" }
        # The release run of the tag: the latest successful release.yml run on that ref.
        $run = if ($RunId) { $RunId } else {
            gh run list -R $Repo --workflow release.yml --branch $tag --status success --limit 1 --json databaseId --jq ".[0].databaseId"
        }
        if (-not $run) { throw "no successful release.yml run for $tag" }
        $tmp = Join-Path $root ".fetch-$tag"
        if (Test-Path $tmp) { Remove-Item $tmp -Recurse -Force }
        gh run download $run -R $Repo -n "symbols-$($tag.TrimStart('v'))" -D $tmp
        if ($LASTEXITCODE -ne 0) { throw "download failed (artifacts expire 90 days after the run)" }
        $inner = Join-Path $tmp $tag
        if (-not (Test-Path $inner)) { $inner = $tmp }
        if ((Test-SymbolFolder $inner) -ne 0) { throw "downloaded symbols do not match their binaries" }
        Move-Item $inner $dest
        if (Test-Path $tmp) { Remove-Item $tmp -Recurse -Force }
        Write-Host "Kept: $dest (run $run)"
    }
    "Verify" {
        $bad = Test-SymbolFolder $Verify $Against
        if ($bad -ne 0) { exit 1 }
    }
}
