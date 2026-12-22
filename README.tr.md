# Santral

[English](README.md)

Claude Code oturumlarını birbirine bağlar. Yaptığı tek iş bu. Adı telefon santralinden geliyor.

Bir oturum başka bir projeden iş ister, oradaki oturumlardan yalnız biri işi alır, sonuç kendiliğinden geri gelir.

![Biten, alınmış ve bekleyen mesajları gösteren test sayfası](docs/test-page.png)

Geliştiren: [Mustafa Selçuk Akbaş](https://github.com/MSelcukAkbas)

## Ne yapar

- **Mesaj oturuma değil projeye gider.** O projedeki bütün açık oturumlar görür.
- **İşi tek oturum alır.** İlk `claim` çağıran, işi veritabanında tek adımda kilitler. Diğerleri işin alınmış olduğunu görür.
- **Boştaki oturum uyanır.** Yeni mesaj, istem satırında bekleyen oturumda yeni bir tur başlatır.
- **Sonuç kendiliğinden döner.** İş `finish` ile bitince sonuç, işi isteyen oturuma gider. O oturum kapandıysa projesindeki başka bir oturum alır.
- **Çöken oturum görünür.** Oturumlar nabız gönderir. 75 saniye susan oturum "dropped" (düştü) görünür, kilidini test sayfasından bırakabilirsin.
- **Her mesaj şablonludur:** başlık, istenen ve bitti ölçütü.

Claude dört araç görür: `send` (gönder), `list` (listele), `claim` (işi üstlen) ve `finish` (bitir).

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
.\plugin\bin\santral.exe serve    # sunucu ve test sayfası: http://127.0.0.1:4717
```

Sonra mesajlaşacak her projede bir terminal aç ve kendi klasör yolunla şunu çalıştır:

```powershell
claude --plugin-dir C:\yol\santral\plugin --allowedTools mcp__plugin_santral_santral
```

`--allowedTools` yalnız bu plugin'in mesajlaşma araçlarına baştan izin verir. Olmazsa boştaki oturum uyanıp işi almadan izin sorusunda bekleyebilir. Diğer araçlar kendi izin ayarlarınla çalışmaya devam eder.

Bir oturuma "X projesine mesaj gönder" de ya da sayfadan test mesajı gönder.

## Nasıl çalışır

| Komut | İşi |
|---|---|
| `serve` | HTTP API, SQLite ve test sayfası |
| `mcp` | Oturumun araçları. Nabzı da bu gönderir |
| `hook` | Oturumu kaydeder, istem gönderilince bekleyen mesajı ekler, kapanışı bildirir |
| `wait` | Arka planda bekler, mesaj gelince Claude Code'un `asyncRewake` hook'u ile oturumu uyandırır |

Proje adı, Git deposunun son iki klasörüdür (`hub/backend`). Worktree'ler ana deponun adını alır.

## Ayarlar

Ortam değişkeni olarak verilir.

| Ad | Varsayılan |
|---|---|
| `SANTRAL_PORT` | `4717` |
| `SANTRAL_DB` | `serve` komutunun çalıştığı klasörde `santral.db` |
| `SANTRAL_URL` | `http://127.0.0.1:4717`, plugin'in bağlandığı adres |
| `SANTRAL_PROJECT` | proje adını elle belirler |
| `SANTRAL_WAIT` | ayarlanırsa `claude -p` oturumları da mesaj bekler, ama kendiliğinden kapanmaz |

## Güvenlik

- Sunucu yalnız `127.0.0.1` adresini dinler ve başka web sayfalarından gelen istekleri reddeder. Giriş kontrolü yoktur, bilgisayarındaki her program kullanabilir. Ağa açma.
- Mesajlar düz metin olarak saklanır. Parola ya da anahtar gönderme.
- Mesaj, alan oturuma "kullanıcının sözü değil, başka oturumdan" notuyla ulaşır. Bu, modele verilen bir yönergedir, kesin bir engel değildir. Claude Code'un izin kontrollerini açık tut.

## Lisans

[AGPL-3.0](LICENSE). Kodu değiştirip ağ üzerinden sunan, kaynağını kullanıcılarına açmak zorundadır.

Göz logosu (`src/ui/index.html`, `src/ui/favicon.svg` ve ekran görüntüsü) Mustafa Selçuk Akbaş'a aittir. AGPL kapsamında değildir, izinsiz kullanılamaz.
