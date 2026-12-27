#requires -Version 5.1
# FortenLog Interactive Setup Script (Windows PowerShell)

$ErrorActionPreference = "Stop"
Set-Location -LiteralPath $PSScriptRoot

function ConvertTo-DotenvQuoted {
    param([string]$Value)
    if ($null -eq $Value) { $Value = "" }
    # Backticks are literal in Compose dotenv; single quotes keep them literal
    # (and shell-safe) when the value has no apostrophe to escape.
    if ($Value.Contains('`') -and -not $Value.Contains("'")) {
        return "'" + $Value + "'"
    }
    $escaped = $Value.Replace('\', '\\').Replace('"', '\"').Replace('$', '\$')
    return '"' + $escaped + '"'
}

function Get-DotenvRawLine {
    param([string]$Path, [string]$Key)
    if (-not (Test-Path -LiteralPath $Path)) { return $null }
    $pattern = '^' + [regex]::Escape($Key) + '='
    return (Get-Content -LiteralPath $Path -Encoding UTF8 | Where-Object { $_ -match $pattern } | Select-Object -First 1)
}

function Test-DotenvKeyHasValue {
    param([string]$Path, [string]$Key)
    $line = Get-DotenvRawLine -Path $Path -Key $Key
    if (-not $line) { return $false }
    $val = $line.Substring($line.IndexOf('=') + 1)
    if ($val.Length -ge 2 -and (($val.StartsWith('"') -and $val.EndsWith('"')) -or ($val.StartsWith("'") -and $val.EndsWith("'")))) {
        $val = $val.Substring(1, $val.Length - 2)
    }
    return $val.Length -gt 0
}

function Get-DotenvSimple {
    param([string]$Path, [string]$Key)
    $line = Get-DotenvRawLine -Path $Path -Key $Key
    if (-not $line) { return "" }
    $val = $line.Substring($line.IndexOf('=') + 1)
    if ($val.Length -ge 2 -and $val.StartsWith('"') -and $val.EndsWith('"')) {
        $val = $val.Substring(1, $val.Length - 2)
        $val = $val.Replace('\"', '"').Replace('\\', '\').Replace('\$', '$')
    } elseif ($val.Length -ge 2 -and $val.StartsWith("'") -and $val.EndsWith("'")) {
        $val = $val.Substring(1, $val.Length - 2)
    }
    return $val
}

function New-RandomPassword {
    $bytes = New-Object byte[] 24
    $rng = [System.Security.Cryptography.RandomNumberGenerator]::Create()
    try {
        $rng.GetBytes($bytes)
    } finally {
        $rng.Dispose()
    }
    return [Convert]::ToBase64String($bytes)
}

function Test-ValidPort {
    param([string]$Value)
    if ($Value -notmatch '^[0-9]{1,5}$') { return $false }
    $n = [int]$Value
    return ($n -ge 1 -and $n -le 65535)
}

function Test-ValidDomain {
    param([string]$Value)
    if ([string]::IsNullOrWhiteSpace($Value) -or $Value.Length -gt 253) { return $false }
    if ($Value -match '\.\.' -or $Value -match '^[.-]' -or $Value -match '[.-]$') { return $false }
    return ($Value -match '^[A-Za-z0-9.-]+$')
}

Write-Host "--------------------------------------------------" -ForegroundColor Cyan
Write-Host "   FortenLog Infrastructure Setup Engine v1.0" -ForegroundColor Cyan
Write-Host "--------------------------------------------------" -ForegroundColor Cyan

$DEFAULT_PORT = "3000"
$DEFAULT_DOMAIN = "localhost"
$DEFAULT_ADMIN = "admin"
$generatedPass = $false
$adminPass = ""

$interactive = -not ([Console]::IsInputRedirected -or [Console]::IsOutputRedirected -or $env:CI)
function Read-SetupValue {
    param([string]$Prompt, [string]$Default)
    $value = ""
    if ($interactive) { $value = Read-Host $Prompt }
    if ([string]::IsNullOrWhiteSpace($value)) { $value = $Default }
    return $value
}

# Fresh install vs update: existing data, an existing data volume, or an .env
# with an admin account means this is an update. Never regenerate/overwrite
# credentials on an update.
$isFresh = $true
$dotenvPath = Join-Path $PSScriptRoot ".env"
if ((Test-Path -LiteralPath $dotenvPath) -and ((Test-DotenvKeyHasValue -Path $dotenvPath -Key "FORTENLOG_ADMIN_PASS") -or (Test-DotenvKeyHasValue -Path $dotenvPath -Key "FORTENLOG_ADMIN_USER") -or (Test-DotenvKeyHasValue -Path $dotenvPath -Key "ADMIN_PASS") -or (Test-DotenvKeyHasValue -Path $dotenvPath -Key "ADMIN_USER"))) {
    $isFresh = $false
}
if ((Test-Path -LiteralPath (Join-Path $PSScriptRoot "data\system.db")) -or (Test-Path -LiteralPath (Join-Path $PSScriptRoot "data\fortenlog.db"))) {
    $isFresh = $false
}
if ($isFresh -and (Get-Command docker -ErrorAction SilentlyContinue)) {
    try {
        $existingMount = & docker inspect -f '{{range .Mounts}}{{if eq .Destination "/app/data"}}{{.Name}}{{end}}{{end}}' fortenlog_server 2>$null
        if ($LASTEXITCODE -eq 0 -and -not [string]::IsNullOrWhiteSpace($existingMount)) {
            & docker volume inspect $existingMount *> $null
            if ($LASTEXITCODE -eq 0) { $isFresh = $false }
        } else {
            $envProjectName = Get-DotenvSimple -Path $dotenvPath -Key "COMPOSE_PROJECT_NAME"
            $projectName = if ($env:COMPOSE_PROJECT_NAME) { $env:COMPOSE_PROJECT_NAME } elseif (-not [string]::IsNullOrWhiteSpace($envProjectName)) { $envProjectName } else { Split-Path -Leaf $PSScriptRoot }
            $projectName = $projectName.ToLowerInvariant() -replace '[^a-z0-9_-]', ''
            if ($projectName) {
                & docker volume inspect "${projectName}_fortenlog_data" *> $null
                if ($LASTEXITCODE -eq 0) { $isFresh = $false }
            }
        }
    } catch { }
}

if ($isFresh) {
    $PORT = Read-SetupValue "Enter Deployment Port [$DEFAULT_PORT]" $DEFAULT_PORT
    if (-not (Test-ValidPort $PORT)) { throw "Invalid port: $PORT" }

    $DOMAIN = Read-SetupValue "Enter Domain/Hostname [$DEFAULT_DOMAIN]" $DEFAULT_DOMAIN
    if (-not (Test-ValidDomain $DOMAIN)) { throw "Invalid domain: $DOMAIN" }

    $ADMIN = Read-SetupValue "Enter Initial Admin Username [$DEFAULT_ADMIN]" $DEFAULT_ADMIN

    if ($interactive) {
        $securePass = Read-Host "Enter Initial Admin Password (leave blank to generate)" -AsSecureString
        $bstr = [System.Runtime.InteropServices.Marshal]::SecureStringToBSTR($securePass)
        try {
            $adminPass = [System.Runtime.InteropServices.Marshal]::PtrToStringBSTR($bstr)
        } finally {
            [System.Runtime.InteropServices.Marshal]::ZeroFreeBSTR($bstr)
            $securePass.Dispose()
        }
    } elseif ($env:FORTENLOG_ADMIN_PASS) {
        $adminPass = $env:FORTENLOG_ADMIN_PASS
    }
    if ([string]::IsNullOrEmpty($adminPass)) {
        $generatedPass = $true
        $adminPass = New-RandomPassword
    }
    if (($DOMAIN + $ADMIN + $adminPass) -match "[`r`n]") {
        throw "Credentials must not contain newlines."
    }

    $content = @(
        "PORT=$PORT",
        "DOMAIN=$(ConvertTo-DotenvQuoted $DOMAIN)",
        "FORTENLOG_ADMIN_USER=$(ConvertTo-DotenvQuoted $ADMIN)",
        "FORTENLOG_ADMIN_PASS=$(ConvertTo-DotenvQuoted $adminPass)",
        "RUST_LOG=info"
    ) -join "`n"
    $content += "`n"

    $tmp = Join-Path $PSScriptRoot (".env.tmp." + [Guid]::NewGuid().ToString("N"))
    # Create the empty temporary file first, restrict its ACL, and only then write
    # the credential material so the secret is never exposed under inherited ACLs.
    $fs = [System.IO.File]::Open($tmp, [System.IO.FileMode]::CreateNew, [System.IO.FileAccess]::Write, [System.IO.FileShare]::None)
    $fs.Dispose()
    try {
        $acl = Get-Acl -LiteralPath $tmp
        $acl.SetAccessRuleProtection($true, $false)
        $identity = [System.Security.Principal.WindowsIdentity]::GetCurrent()
        $rule = New-Object System.Security.AccessControl.FileSystemAccessRule(
            $identity.User,
            [System.Security.AccessControl.FileSystemRights]::FullControl,
            [System.Security.AccessControl.AccessControlType]::Allow
        )
        $acl.AddAccessRule($rule)
        Set-Acl -LiteralPath $tmp -AclObject $acl
    } catch {
        Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue
        throw "Could not restrict ACL on temporary .env file; refusing to write credentials."
    }
    [System.IO.File]::WriteAllText($tmp, $content, (New-Object System.Text.UTF8Encoding($false)))
    Move-Item -LiteralPath $tmp -Destination $dotenvPath -Force
    Write-Host "Configuration saved to .env."

    # Keep the plaintext only in memory for the one-time generated display.
    # Manually supplied passwords are never retained or displayed.
    $content = $null
    if (-not $generatedPass) { $adminPass = "" }
} else {
    Write-Host "Existing installation detected; preserving .env and data." -ForegroundColor Yellow
    $generatedPass = $false
    $adminPass = ""
    $PORT = Get-DotenvSimple -Path $dotenvPath -Key "PORT"
    if ([string]::IsNullOrWhiteSpace($PORT)) { $PORT = $DEFAULT_PORT }
    $DOMAIN = Get-DotenvSimple -Path $dotenvPath -Key "DOMAIN"
    if ([string]::IsNullOrWhiteSpace($DOMAIN)) { $DOMAIN = $DEFAULT_DOMAIN }
    $ADMIN = Get-DotenvSimple -Path $dotenvPath -Key "FORTENLOG_ADMIN_USER"
    if ([string]::IsNullOrWhiteSpace($ADMIN)) { $ADMIN = $DEFAULT_ADMIN }
}

Write-Host "--------------------------------------------------"
Write-Host "Deploying via Docker Compose..."
Write-Host "--------------------------------------------------"

$composeMode = $null
try {
    & docker compose version *> $null
    if ($LASTEXITCODE -eq 0) { $composeMode = "v2" }
} catch { }
if (-not $composeMode -and (Get-Command docker-compose -ErrorAction SilentlyContinue)) {
    $composeMode = "v1"
}
if (-not $composeMode) {
    throw "Docker Compose is not available (install Docker Compose plugin)."
}

function Invoke-FortenlogCompose {
    param([string[]]$ComposeArguments)
    if ($composeMode -eq "v2") {
        & docker compose @ComposeArguments
    } else {
        & docker-compose @ComposeArguments
    }
}

function Get-FortenlogProjectName {
    $pn = $env:COMPOSE_PROJECT_NAME
    if ([string]::IsNullOrWhiteSpace($pn)) {
        $pn = Get-DotenvSimple -Path $dotenvPath -Key "COMPOSE_PROJECT_NAME"
    }
    if ([string]::IsNullOrWhiteSpace($pn)) {
        $pn = Split-Path -Leaf $PSScriptRoot
    }
    return (($pn.ToLowerInvariant()) -replace '[^a-z0-9_-]', '')
}

function Resolve-FortenlogDataVolume {
    try {
        $existing = & docker inspect -f '{{range .Mounts}}{{if eq .Destination "/app/data"}}{{.Name}}{{end}}{{end}}' fortenlog_server 2>$null
        if ($LASTEXITCODE -eq 0 -and -not [string]::IsNullOrWhiteSpace($existing)) {
            & docker volume inspect $existing *> $null
            if ($LASTEXITCODE -eq 0) { return $existing }
        }
    } catch { }
    $pn = Get-FortenlogProjectName
    if (-not [string]::IsNullOrWhiteSpace($pn)) {
        $expected = "${pn}_fortenlog_data"
        & docker volume inspect $expected *> $null
        if ($LASTEXITCODE -eq 0) { return $expected }
    }
    return $null
}

# Dev compose now uses a named volume for the non-root runtime user. Preserve
# existing host ./data by copying it only into an empty volume, then chown the
# volume to 65534. The one-shot helper uses only CHOWN and DAC_OVERRIDE.
function Repair-FortenlogDataVolume {
    $hasHostData = (Test-Path -LiteralPath (Join-Path $PSScriptRoot "data\system.db")) -or (Test-Path -LiteralPath (Join-Path $PSScriptRoot "data\fortenlog.db"))
    $volume = Resolve-FortenlogDataVolume
    if (-not $volume -and -not $hasHostData) { return }
    Write-Host "Ensuring the named FortenLog data volume is writable by runtime UID 65534..." -ForegroundColor Yellow
    $runArgs = @("run", "--rm", "--no-deps", "--user", "0:0", "--cap-add", "CHOWN", "--cap-add", "DAC_OVERRIDE", "--entrypoint", "sh")
    if ($hasHostData) {
        $hostDataPath = Join-Path $PSScriptRoot "data"
        $runArgs += @("-v", "${hostDataPath}:/host-data:ro")
        $migrateCmd = 'if [ ! -e /app/data/system.db ] && [ ! -e /app/data/fortenlog.db ]; then cp -a /host-data/. /app/data/; else echo "Existing named volume already has data; host ./data was not copied." >&2; fi; chown -R 65534:65534 /app/data'
    } else {
        $migrateCmd = 'chown -R 65534:65534 /app/data'
    }
    $runArgs += @("fortenlog", "-c", $migrateCmd)
    Invoke-FortenlogCompose -ComposeArguments $runArgs
    if ($LASTEXITCODE -ne 0) {
        throw "Failed to prepare the FortenLog data volume for runtime UID 65534."
    }
}

Invoke-FortenlogCompose -ComposeArguments @("build", "fortenlog")
if ($LASTEXITCODE -ne 0) {
    throw "Build failed."
}
Repair-FortenlogDataVolume
Invoke-FortenlogCompose -ComposeArguments @("up", "-d", "--no-build")
if ($LASTEXITCODE -ne 0) {
    throw "Deployment failed."
}

Write-Host ""
Write-Host "Deployment Successful!" -ForegroundColor Green
Write-Host "--------------------------------------------------"
if (-not $isFresh) {
    Write-Host "Access Platform at: http://${DOMAIN}:${PORT}"
    Write-Host "Admin username: $ADMIN"
    Write-Host "Existing credentials were preserved (not displayed)."
} elseif ($generatedPass -and -not [Console]::IsOutputRedirected -and -not [Console]::IsInputRedirected -and -not $env:CI) {
    Write-Host "A random initial admin password was generated and stored in .env."
    Write-Host "It is shown once below; save it now."
    Write-Host "Access Platform at: http://${DOMAIN}:${PORT}"
    Write-Host "Admin username: $ADMIN"
    Write-Host "Generated initial admin password (shown once): $adminPass"
} else {
    Write-Host "Access Platform at: http://${DOMAIN}:${PORT}"
    Write-Host "Admin username: $ADMIN"
    if ($generatedPass) {
        Write-Host "A random admin password was generated and stored in .env; not displayed in a non-interactive session."
    } else {
        Write-Host "Admin password was stored in .env; it is not displayed."
    }
}
$adminPass = ""
