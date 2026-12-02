param([Parameter(Mandatory = $true)][string]$Binary)
$ErrorActionPreference = 'Stop'
$originalLocation = Get-Location
$oldProfile = $env:USERPROFILE
$oldHome = $env:HOP_HOME
$oldPath = $env:Path
$oldEncoding = [Console]::OutputEncoding
$utf8 = [System.Text.UTF8Encoding]::new($false)
$root = Join-Path ([IO.Path]::GetTempPath()) ('hop-test-' + [guid]::NewGuid())
$junction = $null
try {
    $source = (Resolve-Path -LiteralPath $Binary).Path
    $env:USERPROFILE = $root
    Remove-Item Env:\HOP_HOME -ErrorAction SilentlyContinue
    [Console]::OutputEncoding = $utf8
    $kit = Join-Path $root "owner's kit"
    $bin = Join-Path $kit 'bin'
    $exe = Join-Path $bin 'hop.exe'
    $work = Join-Path $root 'workspace'
    # Build Unicode without relying on BOM handling by Windows PowerShell 5.1.
    $name = "alex's " + (-join ([char[]](0x043F,0x0440,0x043E,0x0435,0x043A,0x0442))) + ' [1]'
    $project = Join-Path $work $name
    New-Item -ItemType Directory -Path $bin, (Join-Path $project '.git') -Force | Out-Null
    Copy-Item -LiteralPath $source -Destination $exe
    [IO.File]::WriteAllText((Join-Path $kit '.hop-install'), '', $utf8)
    $config = Join-Path $kit 'config.toml'
    $workToml = $work.Replace('\','/')
    $content = @"
version = 6
[[sections]]
scope = "work"
root = "$workToml"
jump_root = true
items = ["$name", "offline"]
"@
    [IO.File]::WriteAllText($config,$content,$utf8)
    $junction = Join-Path $work 'junction'
    New-Item -ItemType Junction -Path $junction -Target $work | Out-Null
    & $exe --shell-init | Out-String | Invoke-Expression
    & $exe --shell-init | Out-String | Invoke-Expression
    if ((@($env:Path -split ';' | Where-Object { $_ -eq $bin })).Count -ne 1) { throw 'Duplicate or missing PATH entry' }
    $start = (Get-Location).Path
    $result = hop path $name
    if ($LASTEXITCODE -ne 0 -or [IO.Path]::GetFullPath($result) -ne $project -or (Get-Location).Path -ne $start) { throw 'Literal Unicode path lookup failed' }
    $rows = hop list --all-scopes --json | ConvertFrom-Json
    if (@($rows).Count -ne 3 -or ($rows | Where-Object name -eq 'offline').available) { throw 'Invalid registry JSON' }
    hop index
    hop index
    $index = Join-Path $kit 'index.json'
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $index -PathType Leaf)) { throw 'Index regeneration failed' }
    $writable = $false
    try { $f = [IO.File]::OpenWrite($index); $f.Dispose(); $writable = $true } catch {
        if ($_.Exception.GetBaseException() -isnot [UnauthorizedAccessException]) { throw }
    }
    if ($writable) { throw 'Generated index allowed in-place editing' }
    hop --scope=work A1
    if ($LASTEXITCODE -ne 0 -or (Get-Location).Path -ne $project) { throw 'Shell jump failed' }
    hop $name
    $historyFile = Join-Path $kit 'history.toml'
    $history = [IO.File]::ReadAllText($historyFile)
    $acl = Get-Acl -LiteralPath $historyFile
    $currentSid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
    $rules = @($acl.GetAccessRules($true, $true, [Security.Principal.SecurityIdentifier]))
    if (-not $acl.AreAccessRulesProtected -or $rules.Count -ne 1 -or $rules[0].IdentityReference.Value -ne $currentSid) {
        throw 'History is not restricted to the current user'
    }
    if ($history -notmatch 'jumps = 2') { throw 'History count failed' }
    $output = hop list --scope work --frequent --no-color
    if ($null -ne $output -or (Get-Location).Path -ne $project) { throw 'Human list changed stdout or location' }
    $ErrorActionPreference = 'Continue'
    hop Z999
    $badStatus = $LASTEXITCODE
    $scan = (& $exe scan --root $work 2>&1 | Out-String)
    $scanStatus = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    if ($badStatus -eq 0 -or (Get-Location).Path -ne $project) { throw 'Invalid jump succeeded' }
    if ($scanStatus -ne 0 -or $scan -notmatch '1 repositories' -or $scan -match 'junction') { throw "Scan followed junction: $scan" }
    hop $root
    if ((Get-Location).Path -ne $kit) { throw 'Expanded home shortcut failed' }
    if ([IO.File]::ReadAllText($historyFile) -ne $history) { throw 'Non-project action changed history' }
    if ([IO.File]::ReadAllText($config) -ne $content) { throw 'Navigation edited config' }
    $env:HOP_HOME = Join-Path $root 'override'
    New-Item -ItemType Directory -Path $env:HOP_HOME | Out-Null
    hop $root
    if ((Get-Location).Path -ne $env:HOP_HOME) { throw 'HOP_HOME did not take precedence' }
    $global:LASTEXITCODE = 0
} finally {
    Set-Location -LiteralPath $originalLocation.Path
    [Console]::OutputEncoding = $oldEncoding
    $env:USERPROFILE = $oldProfile
    $env:HOP_HOME = $oldHome
    $env:Path = $oldPath
    if ($junction -and (Test-Path -LiteralPath $junction)) { [IO.Directory]::Delete($junction) }
    Remove-Item Function:\hop -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $root -Recurse -Force -ErrorAction SilentlyContinue
}
