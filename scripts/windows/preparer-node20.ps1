# Prepare le Node 20 portable fourni avec NOVA.
#
# - Verifie la somme SHA-256 de node20\node-v20.20.2-win-x64.zip
#   avec node20\SHASUMS256.txt AVANT toute utilisation.
# - Extrait l'archive dans .tools\node20\ (dossier ignore par git),
#   jamais dans %TEMP%.
# - Ne modifie ni le PATH systeme, ni le PATH utilisateur.
# - Idempotent : si l'extraction deja verifiee existe, ne refait rien.
#
# Sortie : code 0 = Node 20 pret dans .tools\node20\node-v20.20.2-win-x64,
#          code 1 = echec (message [erreur] sur la sortie d'erreur).

param(
    [string]$RacineNova = (Split-Path -Parent (Split-Path -Parent $PSScriptRoot))
)

$ErrorActionPreference = 'Stop'

$NomZip = 'node-v20.20.2-win-x64.zip'
$DossierZip = 'node-v20.20.2-win-x64'
$Racine = [System.IO.Path]::GetFullPath((Resolve-Path -LiteralPath $RacineNova).Path)
$Zip = Join-Path $Racine "node20\$NomZip"
$Shasums = Join-Path $Racine 'node20\SHASUMS256.txt'
$Outils = Join-Path $Racine '.tools\node20'
$Cible = Join-Path $Outils $DossierZip
$NodeExe = Join-Path $Cible 'node.exe'
$Marqueur = Join-Path $Outils '.verifie'

function Echec([string]$Message) {
    [Console]::Error.WriteLine("[erreur] $Message")
    exit 1
}

function Sha256([string]$Chemin) {
    (Get-FileHash -LiteralPath $Chemin -Algorithm SHA256).Hash.ToLowerInvariant()
}

# Empreinte attendue lue dans SHASUMS256.txt (pas de valeur codee en dur).
function EmpreinteAttendue([string]$NomFichier) {
    if (-not (Test-Path -LiteralPath $Shasums)) {
        Echec "Fichier des sommes introuvable : $Shasums"
    }
    foreach ($Ligne in Get-Content -LiteralPath $Shasums) {
        $Ligne = $Ligne.Trim()
        if ($Ligne -match '^([0-9a-f]{64})\s+\*?(.+)$') {
            if ($Matches[2].Trim() -eq $NomFichier) { return $Matches[1] }
        }
    }
    Echec "Aucune somme SHA-256 pour $NomFichier dans SHASUMS256.txt"
}

if (-not (Test-Path -LiteralPath $Zip)) {
    Echec "Archive introuvable : $Zip"
}

$HashZip = EmpreinteAttendue $NomZip
$HashNode = EmpreinteAttendue "win-x64/node.exe"

# 1) Reutilisation si l'extraction a deja ete verifiee.
if ((Test-Path -LiteralPath $NodeExe) -and (Test-Path -LiteralPath $Marqueur)) {
    $DejaVu = (Get-Content -LiteralPath $Marqueur -Raw).Trim()
    if ($DejaVu -eq $HashZip) {
        Write-Output "Node 20 deja prepare : $NodeExe"
        exit 0
    }
}

# 2) Verification de l'archive avant extraction.
$HashReel = Sha256 $Zip
if ($HashReel -ne $HashZip) {
    Echec "Archive Node.js invalide : SHA-256 $HashReel au lieu de $HashZip. Telechargez a nouveau $NomZip."
}
Write-Output "Archive verifiee (SHA-256 $HashZip)."

# 3) Extraction dans .tools\node20 (ignore par git).
New-Item -ItemType Directory -Force -Path $Outils | Out-Null
if (Test-Path -LiteralPath $Cible) {
    Remove-Item -LiteralPath $Cible -Recurse -Force
}
Write-Output "Extraction vers $Cible ..."
Expand-Archive -LiteralPath $Zip -DestinationPath $Outils -Force

if (-not (Test-Path -LiteralPath $NodeExe)) {
    Echec "node.exe introuvable apres extraction : $NodeExe"
}

# 4) Verification du binaire extrait.
$HashNodeReel = Sha256 $NodeExe
if ($HashNodeReel -ne $HashNode) {
    Echec "node.exe extrait invalide : SHA-256 $HashNodeReel au lieu de $HashNode."
}

Set-Content -LiteralPath $Marqueur -Value $HashZip -NoNewline
Write-Output "Node 20 pret : $NodeExe"
exit 0
