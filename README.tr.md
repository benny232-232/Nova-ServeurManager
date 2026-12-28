# NOVA Server Manager

> [Français](README.md) · [English](README.en.md) · [Español](README.es.md) · [Deutsch](README.de.md) · [Italiano](README.it.md) · [Português](README.pt.md) · [Nederlands](README.nl.md) · [Polski](README.pl.md) · **Türkçe** · [Русский](README.ru.md) · [Українська](README.uk.md) · [日本語](README.ja.md) · [中文](README.zh.md)

**Bir Fedora sunucusunu tarayıcıdan veya Windows'tan yönetmek için eksiksiz panel.**

systemd servisleri, gerçek terminal, Minecraft konsolu, Discord botu, Playit tüneli, dosyalar, ağ, güncellemeler, yedekler, yerel yapay zekâ: hepsi tek, modern ve güvenli bir arayüzde.

[![MIT Lisansı](https://img.shields.io/badge/licence-MIT-blue.svg)](LICENSE)
[![Sürüm 1.1.0 NEON](https://img.shields.io/badge/version-1.1.0%20NEON-7c5cff.svg)](CHANGELOG.md)
[![Rust arka ucu](https://img.shields.io/badge/backend-Rust%20%2B%20Axum-orange.svg)](rust/)
[![React ön yüzü](https://img.shields.io/badge/frontend-React%20%2B%20TypeScript-61dafb.svg)](frontend/)
[![Windows Electron](https://img.shields.io/badge/windows-Electron%20%2B%20NSIS-2b2e3a.svg)](desktop/)

---

## Neden NOVA?

- **Tek araç** on tane SSH penceresi, YAML dosyası ve sistem komutu yerine.
- **Sıfır maket**: her düğme arka ucun gerçek bir API'sini çağırır.
- **Varsayılan olarak güvenli**: HTTPS, Argon2id, CSRF, roller, denetim günlüğü, sınırlı root yardımcıları.
- **Fedora Server için tasarlandı**: arayüz sunucu tarafından sunulur, yerel ağdan veya Tailscale'den HTTPS ile erişilir.
- **Windows ve Linux'ta da**: SSH bağlantısı ve şifreli tünel içeren bir Electron uygulaması, hiçbir port açmadan.

---

## İçindekiler

- [Özellikler](#özellikler)
- [Mimari](#mimari)
- [GitHub'dan kurulum](#githubdan-kurulum)
- [Fedora Server'a kurulum](#fedora-servera-kurulum)
- [Windows uygulaması](#windows-uygulaması)
- [Linux uygulaması](#linux-uygulaması)
- [Müzik](#müzik)
- [NOVA AI Studio (yapım aşamasında)](#nova-ai-studio-yapım-aşamasında)
- [AI yardımı](#ai-yardımı)
- [Bakım modu](#bakım-modu)
- [Herkese açık durum, günlük ve onarım](#herkese-açık-durum-günlük-ve-onarım)
- [Donanım](#donanım)
- [Yerel geliştirme](#yerel-geliştirme)
- [Testler](#testler)
- [Güvenlik](#güvenlik)
- [Belgeler](#belgeler)
- [Lisans](#lisans)

---

## Özellikler

| Alan | NOVA ne yapar |
| --- | --- |
| **Panel** | Yönetilen servislerin durumu, gerçek zamanlı CPU / RAM / disk / ağ, son etkinlik, uyarılar. |
| **systemd servisleri** | Listeleme, arama, ayrıntı (PID, çalışma süresi, bellek, parça), başlatma / durdurma / yeniden başlatma **yalnızca izin verilen birimler için**, canlı günlükler. |
| **Terminal** | Gerçek PTY terminali (bash, sh, zsh, fish), çok sekme, yeniden boyutlandırma, geçmiş, tam ekran, izinli rollere. |
| **Minecraft** | Sunucu durumu, gerçek RCON konsolu, hızlı komutlar, `server.properties` düzenleme, dosyalar, günlükler, systemd eylemleri. |
| **Müzik** | Sunucunun ses kitaplığı, çevrimiçi kaynaklar (YouTube, Spotify, SoundCloud… `yt-dlp` ile), kalıcı kuyruk, arayüz kapalıyken bile ayrı bir servisle devam eden oynatma, dosya içe aktarma. |
| **Ses** | Sunucunun ses çıkışları listesi (ALSA ses kartları: jak, HDMI…) ve müziğin kullandığı çıkışın seçimi. |
| **Discord** | Bot durumu, günlükler, yeniden başlatma, yedekleme / geri yükleme **`.env` veya jetonları asla okumadan ve kopyalamadan**. |
| **Playit** | Tünel durumu, genel adres, günlükler, systemd eylemleri. |
| **İzleme** | Gerçek zamanlı ve geçmiş grafikler, süreçler, sıcaklıklar, ağ, RAM / disk uyarı eşikleri. |
| **Dosyalar** | Güvenli çok köklü tarayıcı: okuma, düzenleme, yükleme, indirme, yeniden adlandırma, kopyalama, taşıma, silme, arama. |
| **NOVA AI Studio** | **Yapım aşamasında (alfa)**: Python düzenleyici, yalıtılmış projeler, veri kümeleri, NumPy sinir ağları, eğitim, modeller, yerel asistan. Varsayılan olarak kapalı: bkz. [NOVA AI Studio](#nova-ai-studio-yapım-aşamasında). |
| **Ağ** | Arayüzler, dinlenen portlar, Tailscale, firewalld, tanılama (ip, route, DNS, ss, nmcli). |
| **NOVA tanılaması** | Tek rapor: sağlık notu (0-100), öneriler, kaynaklar, servisler, ağ ve sürüm. Markdown olarak kopyalama veya indirme. |
| **Güncellemeler** | `dnf check-update`, paket listesi, geçmiş, izlemeli güncelleme başlatma. |
| **Yedekler** | Minecraft dünyası, yapılandırma, modlar, NOVA yapılandırması, Discord botu, seçilen dosyalar. Güçlü onayla geri yükleme. |
| **Güç** | Gecikmeli veya anında kapatma ve yeniden başlatma. Güçlü onay: tam metin + parola + gecikme. |
| **Bildirimler** | Kalıcı merkez (SQLite), gerçek zamanlı akış, tarayıcı ve Windows. |
| **Ayarlar** | Temalar Dark, Light, Midnight, `neon` (varsayılan), özel; **Dil** sekmesi (13 dil: FR, EN, ES, DE, IT, PT, NL, PL, TR, RU, UK, JA, ZH; menüler, sayfa başlıkları ve ortak düğmeler her yerde çevrildi; sayfa içeriği yalnızca FR ve EN'de tamamen çevrildi) ; **Alfa modu** (yapım aşamasındaki işlevler) ; kullanıcılar, oturumlar, denetim ; NOVA'yı git deposundan güncellemek için **Güncelleme** sekmesi. |

### NEON (sürüm 1.1.0)

- Varsayılan `neon` teması ve `neon-light` varyantı, kontrast bir komut dosyasıyla doğrulanır.
- **PAM ile root broker**: `nova-broker` arka plan programı, `nova-admin`, `nova-operator`, `nova-viewer` grupları.
- **Yerel Ollama yapay zekâsı** ve komut paleti (Ctrl+K).
- Linux kullanıcısının kimliği altında terminal.

Ayrıntılar: [CHANGELOG.md](CHANGELOG.md), [docs/NEON-DESIGN.md](docs/NEON-DESIGN.md), [docs/AUTH-FEDORA.md](docs/AUTH-FEDORA.md), [docs/LOCAL-AI.md](docs/LOCAL-AI.md).

---

## Mimari

```
┌─────────────────────────┐        HTTP(S) + WebSocket      ┌──────────────────────────────┐
│  Application Windows    │  ───────────────────────────▶   │  Fedora Server               │
│  Electron (interface    │                                 │  nova.service (utilisateur   │
│  Web + pont sécurisé)   │  ◀───────────────────────────   │  système "nova")             │
└─────────────────────────┘                                 │  Rust + Axum (nova-server)   │
┌─────────────────────────┐                                 │   ├─ API REST /api/*         │
│  Navigateur (Web)       │  ───────────────────────────▶   │   ├─ WebSocket /ws/*         │
└─────────────────────────┘                                 │   ├─ Frontend React compilé  │
                                                            │   └─ SQLite /var/lib/nova    │
                                                            └──────────────┬───────────────┘
                                                                           │ sudo -n limité
                                                            ┌──────────────▼───────────────┐
                                                            │ Helpers root contrôlés       │
                                                            │ /usr/local/sbin/nova-*       │
                                                            │ • nova-ctl    (systemd)      │
                                                            │ • nova-power  (extinction)   │
                                                            │ • nova-dnf    (mises à jour) │
                                                            │ • nova-backup-discord        │
                                                            │ • nova-restore-discord       │
                                                            └──────────────────────────────┘
```

- **Tek arka uç** API'yi, WebSocket'leri, terminali ve derlenmiş arayüzü sunar: Rust çalıştırılabilir dosyası `nova-server` (Axum, `rust/` klasörü). Python FastAPI arka ucu (`backend/`) referans ve kurulum yedeği olarak kalır.
- Servis, root kabuğu ve parolası olmayan **`nova`** sistem kullanıcısıyla çalışır.
- Ayrıcalıklı eylemler, doğrulanmış argümanlara sahip **5 root yardımcısı** ve kesinlikle sınırlı bir `sudoers` listesi üzerinden geçer.
- Discord botu klasörü dosya yöneticisinin kökleri arasında **asla** bulunmaz.

### Dizin yapısı

```
nova/
├── rust/                    # Backend Rust (Axum) — binaire nova-server
│   ├── src/                 # API, WebSocket, auth, services, monitoring, IA, fichiers, terminal
│   ├── templates/nova/      # Modèles de projets NOVA AI Studio
│   └── tests/smoke_rust.py  # Test de fumée HTTP/WebSocket
├── backend/                 # Backend Python FastAPI (référence et repli)
│   ├── app/                 # API, IA, sécurité, services, terminal
│   └── tests/               # Tests pytest
├── frontend/                # React 18 + TypeScript + Tailwind + Vite
│   └── src/                 # 16 pages réelles, composants, thèmes, i18n
├── desktop/                 # Application Electron (Windows NSIS, Linux AppImage / deb)
├── music-engine/            # Moteur audio autonome (nova-music.service, FFmpeg, yt-dlp)
├── broker/                  # Démon root nova-broker (PAM, socket SO_PEERCRED)
├── scripts/                 # install.sh, update.sh, uninstall.sh, nova.service, helpers root
├── .github/workflows/       # Release : installateur Windows + paquets Linux
├── installer-nova-github.sh  # Installation directe depuis GitHub (serveur)
├── installer-nova-github.bat # Installation directe depuis GitHub (Windows)
├── docs/                    # Installation, Windows, sécurité, IA, NEON
├── .env.example             # Toutes les variables NOVA_*
└── README.md
```

---

## GitHub'dan kurulum

İki program NOVA'yı doğrudan GitHub sürümlerinden, depoyu klonlamadan kurar:

| Sistem | Program | Ne yapar |
| --- | --- | --- |
| **Fedora Server** | `installer-nova-github.sh` | En son sürümü (veya `main` dalını) indirir, arşivi doğrular, ardından `scripts/install.sh` dosyasını çalıştırır. |
| **Windows** | `installer-nova-github.bat` | En son sürümdeki `NOVA-Server-Manager-Setup-*.exe` yükleyicisini indirir ve çalıştırır. |

```bash
# Fedora Server (les options de install.sh sont transmises : --admin-user, --with-ai...)
curl -fsSL -o installer-nova-github.sh \
  https://raw.githubusercontent.com/benny232-232/Nova-ServeurManager/main/installer-nova-github.sh
chmod +x installer-nova-github.sh
sudo ./installer-nova-github.sh --admin-user nova-admin

# Voir la version disponible sans rien installer
./installer-nova-github.sh --check
```

```bat
:: Windows : double-cliquez sur installer-nova-github.bat
:: ou en ligne de commande :
installer-nova-github.bat -Check
installer-nova-github.bat -Ref v1.1.0
```

- **Özel depo**: programı çalıştırmadan önce `GITHUB_TOKEN` ortam değişkenini dışa aktarın (salt okunur jeton, kapsam „Contents: read”).
- Linux seçenekleri: `--repo owner/depot`, `--ref <tag|branche>`, `--keep`, `-h`. Windows seçenekleri: `-Repo`, `-Ref`, `-Check`.
- Mevcut yapılandırma (/etc/nova) ve veriler (/var/lib/nova) korunur.

---

## Fedora Server'a kurulum

> Tam kılavuz: [docs/INSTALL_FEDORA.md](docs/INSTALL_FEDORA.md)

```bash
# 1. Copier le dossier du projet sur le serveur Fedora, puis :
cd nova

# 2. Prérequis
sudo dnf install -y python3 python3-pip python3-virtualenv openssl sudo policycoreutils acl

# 3. Installation (ouvre le port 8443/tcp dans firewalld)
sudo ./scripts/install.sh --admin-user nova-admin
#   Mode non interactif : NOVA_ADMIN_PASSWORD='...' sudo -E ./scripts/install.sh
```

Sonunda komut dosyası erişim adresini (örneğin `https://192.0.2.10:8443`), yönetici hesabını ve önerilen adımları gösterir.

Ayrıca doldurulacak bir özet yazar: `/etc/nova/nova-installation.txt`. Bu dosya IP adresini, portu, yönetici hesabını, klasörleri (Minecraft, Discord, müzik, dosyalar) ve elle doldurulması gereken her şeyi listeler. Kurulum bittiğinde komut dosyası „INSTALLATION TERMINÉE SUR FEDORA” yazdırır ve sonra bu dosyayı otomatik olarak açar (terminalde `less` ile). Hiçbir parola içermez.

```bash
sudo less /etc/nova/nova-installation.txt
```

- **Varsayılan olarak HTTPS**: kendinden imzalı sertifika otomatik oluşturulur. Windows uygulaması yapılandırılmış sunucunun sertifikasını kabul eder: onaylanacak bir şey yok.
- **Sertifikasız HTTP** (isteğe bağlı): `sudo ./scripts/install.sh --no-tls`. Yalnızca güvenilen yerel ağ veya Tailscale için.
- **Idempotent**: `install.sh` yeniden çalıştırıldığında kodu günceller, `/etc/nova/nova.env`, yönetilen birimler ve veritabanı üzerine yazılmaz.
- **Kişiselleştirme**: `--minecraft-dir`, `--discord-dir`, `--managed-units`, `--file-roots`, `--port`, `--terminal-cwd`, `--terminal-runas`, `--ai-dir`. Bkz. `sudo ./scripts/install.sh --help`.

### Güncelleme ve kaldırma

```bash
sudo ./scripts/update.sh                # code + dépendances + helpers, configuration conservée
sudo ./scripts/update-github.sh         # même mise à jour, téléchargée depuis GitHub (release latest)
sudo ./scripts/update-github.sh --check # compare seulement la version locale et celle de GitHub

# Dépôt privé : exportez un jeton GitHub en lecture seule avant la mise à jour
export GITHUB_TOKEN=ghp_...   # portée « Contents: read » ; jamais affiché par le script
sudo ./scripts/uninstall.sh --dry-run   # affiche ce qui serait supprimé, ne modifie rien
sudo ./scripts/uninstall.sh             # retire service, code, helpers, sudoers, ACL ; garde les données
sudo ./scripts/uninstall.sh --purge     # suppression totale (données, configuration, compte nova)
```

Seçenekler: `--backup <klasör>`, `--deploy-dir`, `--remove-ollama`, `--yes`. Kaldırıcı Minecraft, Discord, Playit ve Tailscale'e asla dokunmaz.

Fedora üzerinde doğrulama: `bash scripts/verify-fedora.sh`.

---

## Windows uygulaması

> Tam kılavuz: [docs/WINDOWS.md](docs/WINDOWS.md)

Windows uygulaması NOVA arayüzünü yerel bir pencerede barındırır. İki bağlantı modu:

- **SSH (önerilen)**: adres, 22 numaralı port, `nova-admin` kullanıcısı, parola veya özel anahtar. Uygulama sunucu anahtarını doğrular, NOVA portuna yerel bir tünel açar ve değiştirilmiş bir anahtarı reddeder. Açılacak port yok.
- **Doğrudan HTTPS / HTTP adresi**: sunucu sertifikası otomatik kabul edilir.

```powershell
cd desktop
npm install
npm run dist:win        # génère release\NOVA-Server-Manager-Setup-1.1.1.exe (NSIS x64)
```

Yönetici hakları olmadan: kök dizindeki **`construire-installateur.bat`** dosyasına çift tıklayın. Uygulamayı başlatmak için: **`installer-nova.bat`** (gerekirse taşınabilir Node.js 20'yi kurar), sonraki başlatmalarda **`lancer-nova.bat`**.

- İlk başlatma: **„Sunucuya bağlanma”** yerel ekranı, **SSH bağlantısı** (adres `192.0.2.10`, port `22`, kullanıcı `nova-admin`) ve **HTTPS / HTTP adresi** sekmeleriyle. Bu değerler örnektir: sunucunuzun değerleriyle değiştirin.
- Windows ile otomatik başlama, sistem bildirimleri, F11 tam ekran, `electron-updater` ile deponun GitHub sürümlerinden otomatik güncellemeler (menü **Dosya → Güncellemeleri ara…**).
- Yükleyici varsayılan olarak imzalı değildir: SmartScreen ilk başlatmada bir uyarı gösterebilir.

---

## Linux uygulaması

Aynı Electron uygulaması Linux için derlenir: **AppImage** (tek çalıştırılabilir dosya) ve **`.deb`** paketi, x64.

```bash
# Sur le serveur ou le poste Linux (Node.js 20+, dpkg et fakeroot pour le .deb)
sudo dnf install -y nodejs npm dpkg fakeroot    # Fedora
./construire-installateur-linux.sh
```

Sonuç `desktop/release/` klasöründe: `NOVA-Server-Manager-1.1.1-linux-x86_64.AppImage` ve `nova-desktop_1.1.1_amd64.deb`, ayrıca `linux-unpacked/` klasörü.

```bash
chmod +x desktop/release/NOVA-Server-Manager-*-linux-x86_64.AppImage
./desktop/release/NOVA-Server-Manager-*-linux-x86_64.AppImage
# ou
sudo dpkg -i desktop/release/nova-desktop_*_amd64.deb
```

- Linux derlemesi **mutlaka** Linux üzerinde yapılmalıdır: AppImage araçları ve `dpkg` Windows'ta yoktur. Windows'ta yalnızca `.exe` yükleyicisi mümkündür.
- Uygulama sunucuya aynı şekilde bağlanır: SSH (şifreli tünel) veya HTTPS / HTTP adresi.
- Masaüstü uygulaması olmadan arayüz tarayıcıda erişilebilir kalır: bu, sunucunun varsayılan erişim modudur, bkz. [Kurulum](#fedora-servera-kurulum).

---

## Müzik

**Müzik** sekmesi sunucunun ses dosyalarını **ve çevrimiçi kaynakları** (YouTube, Spotify, SoundCloud… `yt-dlp` ile) okur; kalıcı bir kuyruk ve arayüz kapandığında bile devam eden bir oynatmayla. Tam kılavuz: [docs/MUSIQUE.md](docs/MUSIQUE.md).

```bash
sudo ./scripts/install.sh --music-dir /srv/musique   # défaut : /home/nova-admin/Musique
```

- **Bağımsız motor** `nova-music.service` (Python + FFmpeg): yalnızca **127.0.0.1:8787** adresini dinler, paylaşılan jeton `NOVA_MUSIC_ENGINE_TOKEN`.
- **Çevrimiçi kaynaklar**: „Çevrimiçi müzikler” bölümüne bir bağlantı veya şarkı adı yapıştırın. `yt-dlp` akışı çözer; Spotify başlık ve kapak sağlar, ardından karşılık gelen ses YouTube'da bulunur (DRM). Çalma listeleri 25 parçayla sınırlıdır. Parçalar `/var/lib/nova/music/online.json` içinde saklanır.
- **Arka uç**: kimlik doğrulama, CSRF ve izinlerden sonra `/api/music/*` isteklerini iletir. `music.view` okur, `music.manage` eylem yapar (kuyruk, oynatma, içe aktarma, çevrimiçi kaynaklar).
- **Ses çıkışı**: varsa sunucunun ses kartı, yoksa boş bir çıkışa kod çözme (durum ve ilerleme gerçek kalır). **Ses** sekmesi algılanan çıkışları (`/proc/asound/pcm`) listeler ve müziği çalan çıkışı seçmeye izin verir; seçim saklanır ve servis yeniden başlatılmadan uygulanır.
- **Kurulum**: `install.sh` ffmpeg/ffprobe ve `yt-dlp` ekler, müzik klasörünün ACL'sini ayarlar ve servisi etkinleştirir. `yt-dlp` olmadan yerel oynatma kullanılabilir kalır ve çevrimiçi kaynaklar devre dışı kalır. `uninstall.sh` ses dosyalarınızı asla silmez.

---

## NOVA AI Studio (yapım aşamasında)

Ana menüye entegre AI modülü, **hâlâ yapım aşamasında**. **Varsayılan olarak kapalıdır** ve „IA en cours de fabrication” adını taşır.

**Görmek için:** Ayarlar → Arayüz → **Alfa modu**. Alfa modu bitmemiş işlevleri herkesten önce gösterir.

> **Dikkat:** alfa sürümünde hâlâ hatalar olabilir. Üretimde kullanmayın. AI sayfalarında bir şerit bunu hatırlatır.

Alfa modu etkinken:

- Monaco **Python düzenleyici**, yalıtılmış projeler, kontrollü Python terminali (kabuk yok, proje başına venv, CPU / RAM sınırları).
- **Veri kümeleri**: CSV / JSON / TXT içe aktarma, düzenleme, bölme.
- NumPy **çok katmanlı sinir ağları**: sınıflandırma, regresyon, arka planda eğitim (duraklat / sürdür / durdur), SVG görselleştirme.
- **Modeller**: değerlendirme, karşılaştırma, dışa aktarma.
- **Yerel asistan** deterministik: önerir, asla otomatik uygulamaz.
- **Arıza yalıtımı**: bir panelde veya sayfada hata yerel bir mesaj gösterir. Menü ve NOVA'nın geri kalanı kullanılabilir kalır (artık beyaz ekran yok).
- **Yerel Ollama yapay zekâsı**: bkz. [docs/LOCAL-AI.md](docs/LOCAL-AI.md).

Rust arka ucunda sinir ağı motoru yerel Rust ile yazılmıştır. `python3` projelerin betiklerini çalıştırmaya yarar. Tam kılavuz: [docs/AI_STUDIO.md](docs/AI_STUDIO.md).

Sunucu tarafında modül `NOVA_AI_ENABLED` ile yönetilir (`.env.example` içinde varsayılan olarak etkin). Alfa modu her kullanıcıya özel bir görüntüleme tercihidir.

Hiçbir proje otomatik olarak oluşturulmaz: stüdyo projesiz başlar ve kendi projenizi oluşturursunuz. Önceki davranışı geri almak için `NOVA_AI_SEED_DEFAULT_PROJECT=true` ayarlayın.

---

## AI yardımı

NOVA'da bir **Yardım** düğmesi vardır (sol altta). AI, NOVA'nın içinde yaşamaz ve uygulamaya hiçbir model eklemez: ayrı bir serviste çalışır, **https://github.com/benny232-232/nova-help-ai**.

- **Ajan sürüsü**: bir yönlendirici yararlı ajanı seçer (`services`, `network`, `ai`, `files`, `diagnostic`, `general`), ardından her ajan `knowledge/` kılavuzunda arar.
- **Yerel model olmadan**: servis GitHub Models ile yazabilir (servis tarafında `GITHUB_TOKEN`). Jeton yoksa kılavuzdan bölümleri döndürür.
- **NOVA tarafında**: arayüz `POST /api/help/ask` çağırır; arka uç (Python ve Rust) isteği servisin `POST /v1/chat` adresine iletir. Gerekli izin: `system.view`.

Sunucuda, `/etc/nova/nova.env` içinde yapılandırma:

```bash
NOVA_HELP_AI_URL=http://127.0.0.1:8090
NOVA_HELP_AI_KEY=une-cle-longue-et-aleatoire   # même valeur que NOVA_HELP_API_KEY du service
# NOVA_HELP_AI_TIMEOUT_SECONDS=30
```

`NOVA_HELP_AI_URL` olmadan yol `503` döndürür ve düğme „Yardım kullanılamıyor” gösterir.

---

## Bakım modu

**Tanılama** sayfasındaki **Bakım modu** kartında genel bir anahtar (`settings.manage` izni, yani yönetici):

- tüm sayfaların üstünde tüm kullanıcılar için bir **şerit** görünür, mesaj ve planlanan bitiş ile;
- servislerin ve kaynakların **otomatik uyarıları** **duraklatılır** (durumlar izlenmeye devam eder, bildirim yok);
- **tanılama** bakımı hatırlatan bir öneri ekler.

**Otomatik bitiş** (30 dk, 1 sa, 2 sa veya yok) modu kapatmayı unutmayı önler.

Durum, iki arka ucun (Python ve Rust) aynı şeyi okuması için `$NOVA_DATA_DIR/maintenance.json` içinde saklanır. Yollar: `GET /api/maintenance` (`system.view`) ve `POST /api/maintenance` (`settings.manage`).

---

## Herkese açık durum, günlük ve onarım

- **Herkese açık durum**: `/statut` sayfası **giriş yapmadan** açılır ve yönetilen servislerin etkin durumunu, sürümü ve olası bir bakımı gösterir. Hiçbir yol, IP veya hesap açığa çıkarmayan `GET /api/public/status` adresini okur. **Varsayılan olarak devre dışı**: `/etc/nova/nova.env` içinde `NOVA_PUBLIC_STATUS=true` ayarlayın ve `nova.service` servisini yeniden başlatın. Bu değişken olmadan yol `404` döndürür ve sayfa „herkese açık durum devre dışı” gösterir.
- **Günlük**: `/journal` sayfası son olayları güne göre gruplar (bugün, dün, daha eski). Zaten kaydedilmiş bildirimlere dayanır.
- **Tek tıkla tanılama**: **Tanılama** sayfasında *Tek tıkla tanılama* kartı durmuş veya hatalı yönetilen servisleri listeler ve onayla **Başlat** veya **Yeniden başlat** önerir. `services.manage` izni ister ve mevcut `POST /api/services/{unit}/action` yolunu kullanır.

---

## Donanım

**Donanım** sekmesi (`/hardware` sayfası, `GET /api/hardware` yolu, `system.view` izni) sunucunun bileşenlerini gösterir:

- **İşlemci**: model, fiziksel çekirdekler, iş parçacıkları, frekans, önbellek, mimari, sıcaklık;
- **Bellek**: toplam, kullanılan, kullanılabilir, takas;
- **Anakart ve BIOS**: makine, kart, BIOS sürümü ve tarihi, sistem, çekirdek, ana makine adı;
- **Diskler**: model, boyut, SSD veya HDD;
- **Grafik kartları**: `lspci` ve `nvidia-smi`;
- **Ağ kartları**: ad, MAC adresi, durum.

Okuma **salt okunurdur** ve özel ayrıcalık istemez: `/proc`, `/sys/class/dmi/id`, ardından kuruluysa `lsblk`, `lspci` ve `nvidia-smi`. Eksik olan „—” olarak gösterilir.

---

## Yerel geliştirme

```bash
# Backend Rust (recommandé) — rustc / cargo 1.80+
cd rust
cargo build --release --locked
NOVA_DATA_DIR=/tmp/nova-dev NOVA_USE_SUDO=false NOVA_COOKIE_SECURE=false \
NOVA_METRICS_ENABLED=false NOVA_NOTIFICATIONS_ENABLED=false \
NOVA_FILE_ROOTS_RAW=/tmp NOVA_FRONTEND_DIST="$PWD/../frontend/dist" \
NOVA_ADMIN_PASSWORD='MotDePasseSolide!2026' \
  ./target/release/nova-server               # http://127.0.0.1:8443

# Backend Python (référence / repli)
python3 -m venv .venv
.venv/bin/pip install -r backend/requirements.txt
cd backend && ../.venv/bin/python -m app.server

# Frontend (proxy /api → http://127.0.0.1:8000)
cd frontend
npm ci
npm run dev                                    # http://localhost:5173
npm run build                                  # dist/ servi par le backend

# Application Windows en développement
cd desktop && npm install && npm start
```

Hesaplar:

```bash
cd rust && NOVA_ADMIN_PASSWORD='...' ./target/release/nova-server create-admin --username admin
./target/release/nova-server list-users
```

---

## Testler

GitHub Actions CI (`.github/workflows/ci.yml`) bu doğrulamaları her `main` push'unda ve her pull request'te çalıştırır: ön yüz (tipler + derleme), Python arka ucu (pytest), broker, müzik motoru ve Rust arka ucu (Ubuntu üzerinde `cargo check` + `cargo test`). Hiçbir gizli bilgi gerekmez.

```bash
# Backend Python : 80 tests (auth, permissions, fichiers, terminal PTY, RCON, backups, notifications, IA…)
cd backend && ../.venv/bin/python -m pytest

# Frontend : vérification TypeScript + build de production
cd frontend && npx tsc --noEmit && npm run build

# Broker : 43 tests avec doubles
python3 -m pytest broker/tests

# Moteur musical : tests de fumée (sans ffmpeg ni yt-dlp, avec doubles)
python3 music-engine/test_engine.py

# Backend Rust : compilation + test de fumée HTTP/WebSocket
cd rust && cargo build --release --locked
python ../rust/tests/smoke_rust.py http://127.0.0.1:18080
```

Testler systemd ve DNF için benzetilmiş bağdaştırıcılar, ayrıca **gerçek** RCON / TCP / HTTP sunucuları, gerçek PTY'ler ve gerçek arşivler kullanır.

---

## Güvenlik

> Tam model: [docs/SECURITY.md](docs/SECURITY.md)

- **Parolalar**: Argon2id, karmaşıklık politikası, 5 başarısızlıktan sonra geçici kilitleme.
- **Oturumlar**: SQLite içinde karma hesaplanmış 256 bitlik jetonlar, `nova_session` çerezi HttpOnly / Secure / SameSite=Strict, iptal.
- **CSRF**: her değişiklik için `X-CSRF-Token` içinde geri gönderilecek oturum başına jeton.
- **Roller**: `viewer` (okuma), `operator` (eylemler), `admin` (kullanıcılar, denetim, ayarlar). Her yolda sunucu tarafında kontrol.
- **Kontrollü root**: 5 yardımcı, systemd birimlerinin izin listesi, doğrulanmış argümanlar, hiçbir `NOPASSWD: ALL` yok.
- **Gizli bilgiler**: `.env` ve jetonlar asla sunulmaz veya açık metin olarak yedeklenmez, `rcon.password` maskelenir, `/etc/nova/nova.env` `0640 root:nova` olarak korunur.
- **Ağ**: varsayılan olarak HTTPS, katı CSP, TLS etkinken HSTS, arayüz tarafından yüklenen hiçbir dış kaynak yok.
- **NOVA AI Studio**: `ai.view` ve `ai.use` izinleri, asla root değil, kabuksuz terminal, proje başına yalıtılmış venv, tüm `NOVA_*` gizli değişkenlerinden temizlenmiş ortam.

---

## Belgeler

| Belge | İçerik |
| --- | --- |
| [docs/INSTALL_FEDORA.md](docs/INSTALL_FEDORA.md) | Kurulum, TLS / Tailscale, firewalld, SELinux, servis, sorun giderme |
| [docs/WINDOWS.md](docs/WINDOWS.md) | `.exe` yükleyici, SSH veya doğrudan bağlantı, otomatik güncellemeler |
| [docs/AI_STUDIO.md](docs/AI_STUDIO.md) | NOVA AI Studio tam kılavuzu |
| [docs/MUSIQUE.md](docs/MUSIQUE.md) | Müzik modülü: motor, servis, API, sorun giderme |
| [docs/LOCAL-AI.md](docs/LOCAL-AI.md) | Yerel Ollama yapay zekâsı |
| [docs/SECURITY.md](docs/SECURITY.md) | Tehdit modeli, izinler, yardımcılar, gizli bilgiler |
| [docs/NEON-DESIGN.md](docs/NEON-DESIGN.md) | NEON teması, paleti ve bileşenleri |
| [docs/AUTH-FEDORA.md](docs/AUTH-FEDORA.md) | Root broker ve PAM |
| [docs/AGENT.md](docs/AGENT.md) | Ajan ve komut paleti |

---

## Lisans

[MIT](LICENSE) — Benjamin Cailliez. Kişisel ve mesleki kullanım.
