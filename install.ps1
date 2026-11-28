[CmdletBinding()]
param(
    [switch]$Global,
    [switch]$BuildRust,
    [switch]$InstallWatch,
    [string]$Profile,
    [string]$Target = "."
)
$ErrorActionPreference = 'Stop'
$Root = $PSScriptRoot
$Stamp = Get-Date -Format 'yyyy-MM-dd-HHmm'
$BinDir = Join-Path $env:USERPROFILE '.local\bin'
$Exe = Join-Path $BinDir 'agy-kit.exe'
$Profiles = 'fullstack-mobile-web', 'gamedev-systems', 'multiagent-orchestrator', 'minimal-study'
if (-not $Global -and -not $Profile -and -not $InstallWatch) {
    Write-Host 'Uso: .\install.ps1 -Global [-BuildRust] [-InstallWatch] | -Profile <nome> -Target <caminho>'; exit 1
}

function Write-NoBom($path, $text) { [IO.File]::WriteAllText($path, $text, (New-Object Text.UTF8Encoding $false)) }

if ($Global) {
    $cfg = Join-Path $env:USERPROFILE '.gemini\config'
    New-Item -ItemType Directory -Force $cfg | Out-Null
    $bk = Join-Path $env:USERPROFILE ".gemini\backup-$Stamp"
    if (-not (Test-Path $bk)) {
        New-Item -ItemType Directory -Force $bk | Out-Null
        Get-ChildItem $cfg -Force | Where-Object { $_.Name -ne 'node_modules' } | Copy-Item -Destination $bk -Recurse -Force
        Write-NoBom (Join-Path $bk 'ROLLBACK.md') "# Rollback`n`nBackup de ~/.gemini/config em $Stamp.`n`n``````powershell`nCopy-Item `"$bk\*`" `"$cfg`" -Recurse -Force`n``````"
        Write-Host "backup: $bk"
    }
    $built = Join-Path $Root 'rust\agy-kit\target\release\agy-kit.exe'
    if ($BuildRust -or -not (Test-Path $Exe)) {
        if ($BuildRust -or -not (Test-Path $built)) {
            if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { throw 'cargo ausente. Instale: winget install Rustlang.Rustup' }
            Push-Location (Join-Path $Root 'rust\agy-kit')
            try { cargo build --release; if ($LASTEXITCODE -ne 0) { throw 'cargo build falhou' } } finally { Pop-Location }
        }
        New-Item -ItemType Directory -Force $BinDir | Out-Null
        Copy-Item $built $Exe -Force
    }
    $up = [Environment]::GetEnvironmentVariable('Path', 'User')
    if (($up -split ';') -notcontains $BinDir) {
        [Environment]::SetEnvironmentVariable('Path', ($up.TrimEnd(';') + ';' + $BinDir), 'User')
        Write-Host "PATH atualizado (reabra o terminal): $BinDir"
    }
    if (($env:Path -split ';') -notcontains $BinDir) { $env:Path += ";$BinDir" }
    Copy-Item (Join-Path $Root 'global\*') $cfg -Recurse -Force
    Write-Host "global instalado em $cfg"
}

if ($InstallWatch) {
    if (-not (Test-Path $Exe)) { throw 'agy-kit.exe ausente; rode -Global primeiro.' }
    $startup = [Environment]::GetFolderPath('Startup')
    $vbs = Join-Path $startup 'agy-watch.vbs'
    Write-NoBom $vbs "CreateObject(`"Wscript.Shell`").Run `"`"`"$Exe`"`" watch`", 0, False`r`n"
    Start-Process -FilePath $Exe -ArgumentList 'watch' -WindowStyle Hidden
    Write-Host "watch instalado no Startup ($vbs) e iniciado."
}

if ($Profile) {
    if ($Profiles -notcontains $Profile) { throw "perfil invalido: $Profile ($($Profiles -join ', '))" }
    $src = Join-Path $Root "profiles\$Profile"
    New-Item -ItemType Directory -Force $Target | Out-Null
    $tgt = (Resolve-Path $Target).Path
    New-Item -ItemType Directory -Force (Join-Path $tgt '.agents') | Out-Null
    foreach ($pair in @(@('AGENTS.md', 'AGENTS.md'), @('.agents\mcp_config.json', '.agents\mcp_config.json'))) {
        $s = Join-Path $src $pair[0]; $d = Join-Path $tgt $pair[1]
        if ((Test-Path $d) -and ((Get-FileHash $s).Hash -ne (Get-FileHash $d).Hash)) {
            Copy-Item $d "$d.bak-$Stamp" -Force
        }
        Copy-Item $s $d -Force
    }
    $gi = Join-Path $tgt '.gitignore'
    $lines = @(); if (Test-Path $gi) { $lines = @(Get-Content $gi) }
    foreach ($e in '.agents/memory.db', '.agents/last-cmd.log') {
        if ($lines -notcontains $e) { Add-Content $gi $e }
    }
    if (Test-Path $Exe) { & $Exe mem index --root $tgt } else { Write-Warning 'agy-kit.exe ausente; rode -Global primeiro.' }
    Write-Host "perfil $Profile aplicado em $tgt"
}

if (Test-Path $Exe) {
    $env:AGY_NO_HUD_SPAWN = '1'
    $deny = '{"tool_name":"read_file","tool_input":{"Path":"C:\\x\\.env"}}' | & $Exe guard
    $allow = '{malformado' | & $Exe guard
    Remove-Item Env:AGY_NO_HUD_SPAWN -ErrorAction SilentlyContinue
    if ($deny -match '"deny"' -and $allow -match '"allow"') { Write-Host 'guard: OK' } else { throw "guard: FALHOU ($deny | $allow)" }
}
