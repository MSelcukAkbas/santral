# Santral

[English](README.md)

Claude Code oturumlarını birbirine bağlar ve ağır işi diğer Claude hesaplarındaki arka plan işçilerine verir. Adı telefon santralinden geliyor.

Bir oturum başka bir projeden iş ister, oradaki oturumlardan yalnız biri işi alır. Ya da işi bir işçiye verir ve kendi kotası harcanmaz. İkisinde de sonuç kendiliğinden geri gelir.

![Biten, alınmış ve bekleyen mesajları gösteren test sayfası](docs/test-page.png)

Geliştiren: [Mustafa Selçuk Akbaş](https://github.com/MSelcukAkbas)

## Ne yapar

- **Mesaj oturuma değil projeye gider.** O projedeki bütün açık oturumlar görür.
- **İşi tek oturum alır.** İlk `claim` çağıran, işi veritabanında tek adımda kilitler. Diğerleri işin alınmış olduğunu görür.
- **Boştaki oturum uyanır.** Yeni mesaj, istem satırında bekleyen oturumda yeni bir tur başlatır.
- **Sonuç kendiliğinden döner.** İş `finish` ile bitince sonuç, işi isteyen oturuma gider. O oturum kapandıysa projesindeki başka bir oturum alır.
- **Çöken oturum görünür.** Oturumlar nabız gönderir. 75 saniye susan oturum "dropped" (düştü) görünür, kilidini test sayfasından bırakabilirsin.
- **Her mesaj şablonludur:** başlık, istenen ve bitti ölçütü.

Claude mesajlaşma için dört araç görür: `send` (gönder), `list` (listele), `claim` (işi üstlen) ve `finish` (bitir).

### Arka plan işçileri

- **İşi soran hesap hiç kullanılmaz.** Santral çağıranı giriş kimliğinden tanır ve o hesabı dışarıda bırakır. Diğerleri doluysa iş bekler.
- **En boş hesap seçilir.** Bir hesabın kotası iş sırasında biterse aynı işçi oturumu başka hesapta sürer.
- **Uzun süre kullanılmayan hesap da görünür.** Süresi dolan giriş anahtarı çok küçük bir haiku isteğiyle yenilenir. Bu istek o hesabın 5 saatlik penceresini başlatabilir.
- **Dört rol var:** `researcher` bulur, `tester` başarısız testler yazar, `coder` onları geçirir, `reviewer` farkı inceler. Tek çağrıda zincirlenebilirler.
- **Sonuç denetlenir.** Commit, test dosyaları ve doğrulama komutu işçinin sözüne bakılmadan Santral tarafından kontrol edilir.
- **Sunucu kapanırsa iş kaybolmaz.** Kuyruk SQLite'tadır, yarım kalan işçi oturumu kaldığı yerden sürer.
- **Claude kotasını bilir.** Her mesajına hangi hesapta çalıştığı ve hesapların doluluğu eklenir.

Araçlar: `delegate` (iş ver), `jobs` (işleri göster) ve `cancel` (durdur).

Hepsi, içinde SQLite olan tek bir Rust programıdır. Mesajları izlemek ve deneme mesajı göndermek için küçük bir sayfası da var. Sayfa ve araç metinleri İngilizcedir.

## Gerekenler

- Windows (plugin bir `.exe` dosyasını çağırır, diğer sistemler henüz desteklenmiyor)
- [Claude Code](https://code.claude.com/docs) (2.1.354 ile geliştirildi)
- Rust 1.89 ya da yenisi, PowerShell 7, Git

## Hızlı başlangıç

```powershell
git clone https://github.com/MSelcukAkbas/santral
cd santral
.\build.ps1                            # derler, programı plugin\bin altına koyar
.\plugin\bin\santral.exe page     # sunucuyu başlatır, sayfanın adresini yazar
```

Sonra mesajlaşacak her projede bir terminal aç ve kendi klasör yolunla şunu çalıştır:

```powershell
claude --plugin-dir C:\yol\santral\plugin --allowedTools mcp__plugin_santral_santral
```

`--allowedTools` yalnız bu plugin'in mesajlaşma araçlarına baştan izin verir. Olmazsa boştaki oturum uyanıp işi almadan izin sorusunda bekleyebilir. Diğer araçlar kendi izin ayarlarınla çalışmaya devam eder.

Bir oturuma "X projesine mesaj gönder" de ya da sayfadan test mesajı gönder. Sunucu elle başlatılmak zorunda değildir, ilk oturumla kendiliğinden açılır.

İşçiler için hesaplarını `~/.santral/config.json` dosyasına yaz. Her hesap, `CLAUDE_CONFIG_DIR` ile ayrı açılmış bir klasördür:

```json
{
  "accounts": [
    { "name": "birinci", "config_dir": "~/.claude" },
    { "name": "ikinci", "config_dir": "~/.claude-ikinci" }
  ],
  "worktree_root": "D:/worktrees"
}
```

İsteğe bağlı alanlar: `jobs_per_account` (2), `timeout_minutes` (45), `claude` ve `bash` (program yolları). Dosya her işte yeniden okunur.

## Nasıl çalışır

| Komut | İşi |
|---|---|
| `serve` | HTTP API, SQLite, sayfa ve işçiler |
| `stop` | Sunucuyu kapatır; süren işler sonraki açılışta devam eder |
| `page` | Sunucuyu gerekirse başlatır ve sayfanın adresini yazar |
| `mcp` | Oturumun araçları. Nabzı da bu gönderir |
| `hook` | Oturumu kaydeder, istem gönderilince bekleyen mesajı ve kota notunu ekler, kapanışı bildirir |
| `wait` | Arka planda bekler, mesaj gelince Claude Code'un `asyncRewake` hook'u ile oturumu uyandırır |
| `guard` | İşçinin komutlarını çalışmadan önce denetler |

Proje adı, Git deposunun son iki klasörüdür (`hub/backend`). Worktree'ler ana deponun adını alır.

## Ayarlar

Ortam değişkeni olarak verilir.

| Ad | Varsayılan |
|---|---|
| `SANTRAL_PORT` | `4717` |
| `SANTRAL_HOME` | `~/.santral`: ayar, anahtar, veritabanı ve iş dosyaları |
| `SANTRAL_DB` | `SANTRAL_HOME` içinde `santral.db` |
| `SANTRAL_URL` | `http://127.0.0.1:4717`, plugin'in bağlandığı adres |
| `SANTRAL_PROJECT` | proje adını elle belirler |
| `SANTRAL_WAIT` | ayarlanırsa `claude -p` oturumları da mesaj bekler, ama kendiliğinden kapanmaz |

## Güvenlik

- Sunucu yalnız `127.0.0.1` adresini dinler ve başka web sayfalarından gelen istekleri reddeder. Her istek `~/.santral/key` dosyasındaki anahtarı ister. Senin kullanıcınla çalışan programlar bu dosyayı okuyabilir. Ağa açma.
- İşçi Claude'un `--restricted` moduyla çalışır ve komutları `guard` denetiminden geçer: klasör dışına yazma, push, commit silme, bağımlılık kurma ve giriş dosyalarını okuma reddedilir. Denetim komut metnine bakar; dikkatsizliği yakalar, kötü niyetli bir programa karşı tam bir kafes değildir.
- Mesajlar düz metin olarak saklanır. Parola ya da anahtar gönderme.
- Mesaj, alan oturuma "kullanıcının sözü değil, başka oturumdan" notuyla ulaşır. Bu, modele verilen bir yönergedir, kesin bir engel değildir. Claude Code'un izin kontrollerini açık tut.

## Lisans

[AGPL-3.0](LICENSE). Kodu değiştirip ağ üzerinden sunan, kaynağını kullanıcılarına açmak zorundadır.

Göz logosu (`src/ui/index.html`, `src/ui/favicon.svg` ve ekran görüntüsü) Mustafa Selçuk Akbaş'a aittir. AGPL kapsamında değildir, izinsiz kullanılamaz.
