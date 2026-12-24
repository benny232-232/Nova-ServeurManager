# ============================================================================
# NOVA Server Manager - installation de l'application Windows depuis GitHub
#
# Cherche la derniere release publiee sur GitHub, telecharge l'installateur
# Windows (NOVA-Server-Manager-Setup-*.exe) et le lance.
#
# Usage :
#   powershell -NoProfile -ExecutionPolicy Bypass -File installer-github.ps1
#   ... -File installer-github.ps1 -Check          # version disponible
#   ... -File installer-github.ps1 -Ref v1.1.0     # release precise
#   ... -File installer-github.ps1 -Repo owner/depot
#
# Depot prive : definissez GITHUB_TOKEN (lecture seule) avant de lancer.
# ============================================================================
[CmdletBinding()]
param(
  [string]$Repo = $(if ($env:NOVA_INSTALL_REPO) { $env:NOVA_INSTALL_REPO } else { 'benny232-232/Nova-ServeurManager' }),
  [string]$Ref = '',
  [string]$Token = $(if ($env:GITHUB_TOKEN) { $env:GITHUB_TOKEN } else { $env:GH_TOKEN }),
  [switch]$Check
)

$ErrorActionPreference = 'Stop'
try { [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12 } catch { }

function Ecrire-Etape($texte) { Write-Host "`n==> $texte" -ForegroundColor Cyan }
function Ecrire-Ok($texte)    { Write-Host "[ok] $texte" -ForegroundColor Green }
function Ecrire-Alerte($texte){ Write-Host "[attention] $texte" -ForegroundColor Yellow }
function Arreter($texte)      { Write-Host "[erreur] $texte" -ForegroundColor Red; exit 1 }

function Entetes {
  $h = @{
    'Accept'     = 'application/vnd.github+json'
    'User-Agent' = 'nova-install'
  }
  if ($Token) { $h['Authorization'] = "Bearer $Token" }
  return $h
}

function Telecharger($url, $destination) {
  $parametres = @{
    Uri                = $url
    OutFile            = $destination
    Headers            = (Entetes)
    UseBasicParsing    = $true
    MaximumRedirection = 5
  }
  Invoke-WebRequest @parametres | Out-Null
}

if ($Repo -notmatch '^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$') {
  Arreter "Depot GitHub invalide : $Repo (format owner/depot)."
}

# --- Resolution de la release ----------------------------------------------
Ecrire-Etape "Recherche de la version sur GitHub ($Repo)"
$version = ''
$apiUrl = "https://api.github.com/repos/$Repo/releases/latest"
if ($Ref) {
  $apiUrl = "https://api.github.com/repos/$Repo/releases/tags/$Ref"
}

try {
  $release = Invoke-RestMethod -Uri $apiUrl -Headers (Entetes) -UseBasicParsing -TimeoutSec 60
  $version = $release.tag_name
} catch {
  Arreter "Aucune release accessible pour $Repo.
Publiez une release (tag vX.Y.Z) ou indiquez une version : -Ref v1.1.0
Depot prive : definissez GITHUB_TOKEN (lecture seule) puis relancez.
Detail : $($_.Exception.Message)"
}

$asset = $release.assets | Where-Object { $_.name -like '*Setup*.exe' } | Select-Object -First 1
if (-not $asset) {
  Arreter "La release $version ne contient aucun installateur Windows (*Setup*.exe).
Verifiez la page Releases du depot."
}

Write-Host "Depot    : $Repo"
Write-Host "Version  : $version"
Write-Host "Fichier  : $($asset.name) ($([math]::Round($asset.size / 1MB, 1)) Mo)"

if ($Check) {
  Ecrire-Ok "Installateur disponible : $version. Rien n'a ete telecharge (option -Check)."
  exit 0
}

# --- Telechargement ---------------------------------------------------------
$cible = Join-Path $env:TEMP $asset.name
Ecrire-Etape "Telechargement de l'installateur"
try {
  Telecharger $asset.browser_download_url $cible
} catch {
  Arreter "Telechargement impossible : $($_.Exception.Message)
Depot prive : verifiez GITHUB_TOKEN, puis relancez."
}

if (-not (Test-Path $cible) -or (Get-Item $cible).Length -lt 1MB) {
  Arreter "Fichier telecharge invalide : $cible"
}

$hash = (Get-FileHash -Path $cible -Algorithm SHA256).Hash
Write-Host "SHA256 : $hash"
Ecrire-Ok "Installateur telecharge : $cible"

# --- Installation -----------------------------------------------------------
Ecrire-Etape "Lancement de l'installateur Windows"
Write-Host "Suivez les etapes de l'installateur (dossier d'installation, raccourcis)."
Write-Host "L'installateur n'est pas signe : SmartScreen peut afficher un avertissement."
Start-Process -FilePath $cible

Ecrire-Ok "Installation de NOVA $version lancee."
Write-Host "Apres l'installation, ouvrez NOVA Server Manager depuis le menu Demarrer."
