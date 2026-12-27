# Packaging script for FortenLog deployment
$ErrorActionPreference = "Stop"
$RootDir = $PSScriptRoot
$DistDir = Join-Path -Path $RootDir -ChildPath "dist"

Write-Host "Packaging FortenLog deployment files..." -ForegroundColor Cyan

# Clean dist directory if it exists
if (Test-Path -Path $DistDir) {
    Remove-Item -Path $DistDir -Recurse -Force
}

# Create directories
New-Item -Path $DistDir -ItemType Directory -Force | Out-Null
$DistDeployment = Join-Path -Path $DistDir -ChildPath "deployment"
New-Item -Path $DistDeployment -ItemType Directory -Force | Out-Null

# Copy only explicit build/deployment inputs; never copy .env, data, nginx.conf
# or other generated secrets/state that may exist in the working tree.
$rootFiles = @(
    "Dockerfile",
    ".dockerignore",
    "Cargo.toml",
    "Cargo.lock",
    "build.rs"
)
foreach ($file in $rootFiles) {
    $src = Join-Path -Path $RootDir -ChildPath $file
    if (-not (Test-Path -LiteralPath $src)) {
        throw "Required file missing: $file"
    }
    Copy-Item -LiteralPath $src -Destination $DistDir
}

# Copy source trees (rust-embed requires ui/ at build time)
Copy-Item -LiteralPath (Join-Path -Path $RootDir -ChildPath "src") -Destination $DistDir -Recurse
Copy-Item -LiteralPath (Join-Path -Path $RootDir -ChildPath "ui") -Destination $DistDir -Recurse

# Copy only the deployment inputs/scripts; excludes .env, generated nginx.conf,
# nginx-admin.d, backups and certbot webroot.
$deploymentFiles = @(
    "docker-compose.prod.yml",
    "nginx.conf.template",
    "prod_deploy.sh",
    "prod_update.sh",
    "backup.sh"
)
foreach ($file in $deploymentFiles) {
    $src = Join-Path -Path (Join-Path -Path $RootDir -ChildPath "deployment") -ChildPath $file
    if (-not (Test-Path -LiteralPath $src)) {
        throw "Required deployment file missing: deployment/$file"
    }
    Copy-Item -LiteralPath $src -Destination $DistDeployment
}

# Ensure all shell scripts in the dist directory use LF line endings for Linux execution compatibility
Write-Host "Normalizing line endings for Linux compatibility..." -ForegroundColor Cyan
Get-ChildItem -Path $DistDir -Filter *.sh -Recurse | ForEach-Object {
    $content = [System.IO.File]::ReadAllText($_.FullName)
    $content = $content -replace "`r`n", "`n"
    [System.IO.File]::WriteAllText($_.FullName, $content, [System.Text.UTF8Encoding]::new($false))
}

Write-Host "Deployment package successfully created in: $DistDir" -ForegroundColor Green
Write-Host "To deploy on your server:" -ForegroundColor Yellow
Write-Host "1. Upload the 'dist' folder to the server" -ForegroundColor Yellow
Write-Host "2. Run the following commands on the server:" -ForegroundColor Yellow
Write-Host "   cd dist/deployment" -ForegroundColor Yellow
Write-Host "   chmod +x prod_deploy.sh prod_update.sh backup.sh" -ForegroundColor Yellow
Write-Host "   ./prod_deploy.sh" -ForegroundColor Yellow
