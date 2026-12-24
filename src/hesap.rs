use crate::ayar::{Ayar, Hesap};
use crate::cikti::{self, Engel, Kota, Pencere};
use crate::surec::{self, Bitis};
use crate::zaman::{DAKIKA, iso_oku, simdi, sure_metni};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

const TAZE_MS: i64 = 90_000;
const NABIZDA_TAZE_MS: i64 = 3 * DAKIKA;
const HATADAN_SONRA_MS: i64 = 60_000;
const COK_SIK_SORGU_MS: i64 = 5 * DAKIKA;
const KOTA_DOSYASI: &str = "usage.json";
const ISITMA_ARASI_MS: i64 = 10 * DAKIKA;
const ESKI_KOTA_OMRU_MS: i64 = 60 * DAKIKA;
const BILINMEYEN_ENGEL_MS: i64 = 15 * DAKIKA;
const EN_COK_KATLAMA: u32 = 3;

struct Esik {
    bes: f64,
    yedi: f64,
}

const NORMAL: Esik = Esik {
    bes: 80.0,
    yedi: 90.0,
};
const SON_CARE: Esik = Esik {
    bes: 95.0,
    yedi: 98.0,
};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CagiranHesap {
    pub kimlik: Option<String>,
    pub klasor: String,
}

struct Giris {
    kimlik: Option<String>,
    anahtar: String,
    anahtar_bitisi: i64,
    giris_bitisi: Option<i64>,
}

fn giris_oku(klasor: &Path) -> Option<Giris> {
    let metin = std::fs::read_to_string(klasor.join(".credentials.json")).ok()?;
    let v: Value = serde_json::from_str(&metin).ok()?;
    let g = &v["claudeAiOauth"];
    Some(Giris {
        kimlik: g["accountUuid"].as_str().map(str::to_string),
        anahtar: g["accessToken"].as_str()?.to_string(),
        anahtar_bitisi: g["expiresAt"].as_i64().unwrap_or(0),
        giris_bitisi: g["refreshTokenExpiresAt"].as_i64(),
    })
}

fn yol_anahtari(yol: &Path) -> String {
    std::fs::canonicalize(yol)
        .unwrap_or_else(|_| yol.to_path_buf())
        .to_string_lossy()
        .replace('\\', "/")
        .trim_start_matches("//?/")
        .trim_end_matches('/')
        .to_lowercase()
}

pub fn cagiran() -> CagiranHesap {
    let klasor = std::env::var_os("CLAUDE_CONFIG_DIR")
        .filter(|k| !k.is_empty())
        .map_or_else(|| crate::ayar::profil().join(".claude"), PathBuf::from);
    CagiranHesap {
        kimlik: giris_oku(&klasor).and_then(|g| g.kimlik),
        klasor: klasor.to_string_lossy().into_owned(),
    }
}

pub fn ayni_mi(h: &Hesap, c: &CagiranHesap) -> bool {
    let kimlik = |klasor: &Path| giris_oku(klasor).and_then(|g| g.kimlik);
    let c_klasoru = Path::new(&c.klasor);
    yol_anahtari(&h.klasor) == yol_anahtari(c_klasoru)
        || kimlik(&h.klasor)
            .is_some_and(|k| Some(&k) == c.kimlik.as_ref() || Some(k) == kimlik(c_klasoru))
}

pub fn isci_hesaplari<'a>(ayar: &'a Ayar, c: &CagiranHesap) -> Vec<&'a Hesap> {
    ayar.hesaplar.iter().filter(|h| !ayni_mi(h, c)).collect()
}

#[derive(Clone, Debug, PartialEq)]
pub enum Doluluk {
    Bilinen(Kota),
    Bilinmiyor(String),
    Engelli(i64),
    GirisGerek,
}

#[derive(Clone, Default)]
struct Kayit {
    kota: Option<(Kota, i64)>,
    son_hata: Option<String>,
    sorgu_yasagi: i64,
    son_isitma: i64,
    engel_bitisi: i64,
    bilinmeyen_engel: u32,
    giris_gerek_bitisi: i64,
}

impl Kayit {
    fn doluluk(&self, simdi: i64) -> Doluluk {
        if self.giris_gerek_bitisi > simdi {
            return Doluluk::GirisGerek;
        }
        if self.engel_bitisi > simdi {
            return Doluluk::Engelli(self.engel_bitisi);
        }
        match &self.kota {
            Some((k, okuma)) if simdi - okuma < ESKI_KOTA_OMRU_MS => {
                Doluluk::Bilinen(sifirlanani_bosalt(*k, simdi))
            }
            _ => Doluluk::Bilinmiyor(
                self.son_hata
                    .clone()
                    .unwrap_or_else(|| "not read yet".into()),
            ),
        }
    }

    fn sorgu_gereksiz(&self, simdi: i64, taze_ms: i64) -> bool {
        self.giris_gerek_bitisi > simdi
            || self.engel_bitisi > simdi
            || self.kota.is_some_and(|(_, o)| simdi - o < taze_ms)
            || self.sorgu_yasagi > simdi
    }
}

fn sifirlanani_bosalt(k: Kota, simdi: i64) -> Kota {
    let bosalt = |p: Pencere| match p.sifirlama {
        Some(s) if s <= simdi => Pencere {
            yuzde: 0.0,
            sifirlama: None,
        },
        _ => p,
    };
    Kota {
        bes_saat: bosalt(k.bes_saat),
        yedi_gun: bosalt(k.yedi_gun),
    }
}

enum Sorgu {
    Tamam(Kota),
    AnahtarGecersiz,
    CokSik,
    Hata(String),
}

fn sorgula(adres: &str, anahtar: &str) -> Sorgu {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    let yanit = ureq::get(adres)
        .header("Authorization", format!("Bearer {anahtar}"))
        .header("anthropic-beta", "oauth-2025-04-20")
        .config()
        .timeout_global(Some(Duration::from_secs(20)))
        .http_status_as_error(false)
        .max_redirects(0)
        .tls_config(tls)
        .build()
        .call();
    let mut yanit = match yanit {
        Ok(y) => y,
        Err(e) => return Sorgu::Hata(format!("usage request failed: {e}")),
    };
    match yanit.status().as_u16() {
        200 => match yanit.body_mut().read_json::<Value>() {
            Ok(v) => match (pencere_oku(&v["five_hour"]), pencere_oku(&v["seven_day"])) {
                (Some(bes_saat), Some(yedi_gun)) => Sorgu::Tamam(Kota { bes_saat, yedi_gun }),
                _ => Sorgu::Hata("usage answer has an unknown shape".into()),
            },
            Err(e) => Sorgu::Hata(format!("usage answer could not be read: {e}")),
        },
        401 | 403 => Sorgu::AnahtarGecersiz,
        429 => Sorgu::CokSik,
        kod => Sorgu::Hata(format!("usage answered HTTP {kod}")),
    }
}

fn pencere_oku(v: &Value) -> Option<Pencere> {
    Some(Pencere {
        yuzde: v["utilization"].as_f64()?,
        sifirlama: v["resets_at"].as_str().and_then(iso_oku),
    })
}

#[derive(Default)]
pub struct Defter {
    kayitlar: Mutex<HashMap<String, Kayit>>,
    tazeleme: Mutex<()>,
    dosya: Option<PathBuf>,
}

impl Defter {
    /// Starts with the last readings on disk, so a restarted server knows the usage at once.
    pub fn ac(ev: &Path) -> Self {
        let dosya = ev.join(KOTA_DOSYASI);
        let okunan: HashMap<String, (Kota, i64)> = std::fs::read(&dosya)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let kayitlar = okunan
            .into_iter()
            .map(|(ad, kota)| {
                let kayit = Kayit {
                    kota: Some(kota),
                    ..Kayit::default()
                };
                (ad, kayit)
            })
            .collect();
        Self {
            kayitlar: Mutex::new(kayitlar),
            tazeleme: Mutex::default(),
            dosya: Some(dosya),
        }
    }

    fn diske_yaz(&self) {
        let Some(dosya) = &self.dosya else {
            return;
        };
        let kayitlar = self.kayitlar.lock().unwrap();
        let kotalar: HashMap<&String, (Kota, i64)> = kayitlar
            .iter()
            .filter_map(|(ad, k)| Some((ad, k.kota?)))
            .collect();
        let _ = std::fs::write(dosya, serde_json::json!(kotalar).to_string());
    }

    fn degistir<T>(&self, ad: &str, f: impl FnOnce(&mut Kayit) -> T) -> T {
        f(self
            .kayitlar
            .lock()
            .unwrap()
            .entry(ad.to_string())
            .or_default())
    }

    pub fn kota_bildir(&self, ad: &str, kota: Kota) {
        self.degistir(ad, |k| {
            k.kota = Some((kota, simdi()));
            k.son_hata = None;
            k.bilinmeyen_engel = 0;
            k.giris_gerek_bitisi = 0;
        });
        self.diske_yaz();
    }

    pub fn kota_bitti(&self, ad: &str, sifirlama: Option<i64>) {
        self.degistir(ad, |k| {
            k.engel_bitisi = sifirlama.filter(|s| *s > simdi()).unwrap_or_else(|| {
                let kat = 1 << k.bilinmeyen_engel.min(EN_COK_KATLAMA);
                k.bilinmeyen_engel += 1;
                simdi() + BILINMEYEN_ENGEL_MS * kat
            });
        });
    }

    pub fn giris_gecersiz(&self, ad: &str) {
        self.degistir(ad, |k| k.giris_gerek_bitisi = simdi() + ISITMA_ARASI_MS);
    }

    fn hata_yaz(&self, ad: &str, hata: String, bekleme_ms: i64) {
        self.degistir(ad, |k| {
            k.son_hata = Some(hata);
            k.sorgu_yasagi = simdi() + bekleme_ms;
        });
    }

    fn yas(&self, ad: &str) -> i64 {
        self.degistir(ad, |k| k.kota.map_or(0, |(_, okuma)| simdi() - okuma))
    }

    pub fn hazir(&self, ad: &str) -> Doluluk {
        self.degistir(ad, |k| k.doluluk(simdi()))
    }

    pub fn oku(&self, ayar: &Ayar, h: &Hesap, calisma: &Path) -> Doluluk {
        self.gerekirse_tazele(ayar, h, calisma, TAZE_MS, true)
    }

    /// Never sends a request on the account: a live session renews its own key.
    pub fn yalniz_sorgula(&self, ayar: &Ayar, h: &Hesap, calisma: &Path, nabiz: bool) {
        let taze = if nabiz { NABIZDA_TAZE_MS } else { TAZE_MS };
        self.gerekirse_tazele(ayar, h, calisma, taze, false);
    }

    fn gerekirse_tazele(
        &self,
        ayar: &Ayar,
        h: &Hesap,
        calisma: &Path,
        taze_ms: i64,
        yenile: bool,
    ) -> Doluluk {
        let _sira = self.tazeleme.lock().unwrap();
        if !self.degistir(&h.ad, |k| k.sorgu_gereksiz(simdi(), taze_ms)) {
            self.tazele(ayar, h, calisma, yenile);
        }
        self.hazir(&h.ad)
    }

    fn tazele(&self, ayar: &Ayar, h: &Hesap, calisma: &Path, yenile: bool) {
        let gecerli_giris =
            || giris_oku(&h.klasor).filter(|g| g.giris_bitisi.is_none_or(|bitis| bitis > simdi()));
        let Some(mut giris) = gecerli_giris() else {
            return self.giris_gecersiz(&h.ad);
        };
        if yenile && giris.anahtar_bitisi <= simdi() + DAKIKA {
            if self.anahtari_yenile(ayar, h, calisma) {
                return;
            }
            let Some(yeni) = gecerli_giris() else {
                return self.giris_gecersiz(&h.ad);
            };
            giris = yeni;
        }
        match sorgula(&ayar.kullanim_adresi, &giris.anahtar) {
            Sorgu::Tamam(k) => self.kota_bildir(&h.ad, k),
            Sorgu::AnahtarGecersiz if !yenile => {}
            Sorgu::AnahtarGecersiz => {
                if !self.anahtari_yenile(ayar, h, calisma) {
                    self.hata_yaz(
                        &h.ad,
                        "the sign-in key was refused".into(),
                        HATADAN_SONRA_MS,
                    );
                }
            }
            Sorgu::CokSik => {
                self.hata_yaz(&h.ad, "usage was asked too often".into(), COK_SIK_SORGU_MS)
            }
            Sorgu::Hata(e) => self.hata_yaz(&h.ad, e, HATADAN_SONRA_MS),
        }
    }

    /// NEDEN: `claude auth status` süresi dolmuş anahtarı yenilemiyor; yalnızca gerçek bir istek yeniliyor.
    fn anahtari_yenile(&self, ayar: &Ayar, h: &Hesap, calisma: &Path) -> bool {
        let an = simdi();
        let izin = self.degistir(&h.ad, |k| {
            let izin = an - k.son_isitma >= ISITMA_ARASI_MS;
            if izin {
                k.son_isitma = an;
            }
            izin
        });
        if !izin {
            return false;
        }
        match kucuk_istek(ayar, h, &calisma.join("renew")) {
            Ok((_, c)) if c.engel == Some(Engel::Giris) => self.giris_gecersiz(&h.ad),
            Ok((
                _,
                cikti::Cikti {
                    engel: Some(Engel::Kota { sifirlama }),
                    ..
                },
            )) => self.kota_bitti(&h.ad, sifirlama),
            Ok((Bitis::Cikti(0), cikti::Cikti { kota: Some(k), .. })) => {
                self.kota_bildir(&h.ad, k);
            }
            _ => return false,
        }
        true
    }
}

fn kucuk_istek(ayar: &Ayar, h: &Hesap, klasor: &Path) -> std::io::Result<(Bitis, cikti::Cikti)> {
    std::fs::create_dir_all(klasor)?;
    let dosya = |ad: &str| klasor.join(ad);
    std::fs::write(dosya("prompt.txt"), ".")?;
    let argumanlar = [
        "-p",
        "--model",
        "haiku",
        "--tools",
        "",
        "--disable-slash-commands",
        "--strict-mcp-config",
        "--setting-sources",
        "",
        "--no-session-persistence",
        "--system-prompt",
        "Reply with one character.",
        "--output-format",
        "stream-json",
        "--verbose",
    ]
    .map(String::from);
    let bitis = surec::calistir(
        &surec::Istek {
            program: &ayar.claude,
            argumanlar: &argumanlar,
            klasor,
            ortam: &[("CLAUDE_CONFIG_DIR", h.klasor.to_string_lossy().into_owned())],
            girdi: Some(&dosya("prompt.txt")),
            cikti: &dosya("output.jsonl"),
            hata: Some(&dosya("error.txt")),
            sure: Duration::from_secs(60),
        },
        &|| false,
    )?;
    let metin = |ad: &str| std::fs::read_to_string(dosya(ad)).unwrap_or_default();
    Ok((
        bitis,
        cikti::oku(&metin("output.jsonl"), &metin("error.txt")),
    ))
}

pub struct Aday {
    pub ad: String,
    pub doluluk: Doluluk,
    pub yuk: usize,
}

#[derive(Debug, PartialEq)]
pub enum Secim {
    Hesap {
        ad: String,
        neden: &'static str,
    },
    Dolu,
    Bekle {
        neden: String,
        sifirlama: Option<i64>,
    },
}

fn esik_alti<'a>(adaylar: &'a [Aday], e: &Esik) -> Vec<&'a Aday> {
    let mut uygun: Vec<(&Aday, f64)> = adaylar
        .iter()
        .filter_map(|a| match &a.doluluk {
            Doluluk::Bilinen(k) if k.bes_saat.yuzde < e.bes && k.yedi_gun.yuzde < e.yedi => {
                Some((a, k.bes_saat.yuzde))
            }
            _ => None,
        })
        .collect();
    uygun.sort_by(|(a, x), (b, y)| a.yuk.cmp(&b.yuk).then(x.total_cmp(y)));
    uygun.into_iter().map(|(a, _)| a).collect()
}

pub fn sec(adaylar: &[Aday], tercih: Option<&str>, sinir: usize) -> Secim {
    let bilinmeyen: Vec<&Aday> = adaylar
        .iter()
        .filter(|a| matches!(a.doluluk, Doluluk::Bilinmiyor(_)))
        .collect();
    let normal = esik_alti(adaylar, &NORMAL);
    let son_care = esik_alti(adaylar, &SON_CARE);
    let bos = |a: &&&Aday| a.yuk < sinir;
    let hesap = |a: &Aday, neden| Secim::Hesap {
        ad: a.ad.clone(),
        neden,
    };
    if let Some(a) = normal
        .iter()
        .chain(&bilinmeyen)
        .filter(bos)
        .find(|a| Some(a.ad.as_str()) == tercih)
    {
        return hesap(a, "it already holds this worker session");
    }
    if let Some(a) = normal.iter().find(bos) {
        return hesap(a, "most free worker account");
    }
    if let Some(a) = bilinmeyen.iter().find(bos) {
        return hesap(a, "its usage could not be read, trying it");
    }
    if normal.is_empty()
        && bilinmeyen.is_empty()
        && let Some(a) = son_care.iter().find(bos)
    {
        return hesap(a, "nearly full, but the most free one left");
    }
    if !son_care.is_empty() || !bilinmeyen.is_empty() {
        return Secim::Dolu;
    }
    Secim::Bekle {
        neden: if adaylar.is_empty() {
            "there is no worker account other than the asker's own".into()
        } else {
            adaylar
                .iter()
                .map(|a| format!("{} {}", a.ad, durum_metni(&a.doluluk, simdi())))
                .collect::<Vec<_>>()
                .join("; ")
        },
        sifirlama: adaylar.iter().filter_map(|a| acilis(&a.doluluk)).min(),
    }
}

fn acilis(d: &Doluluk) -> Option<i64> {
    match d {
        Doluluk::Engelli(b) => Some(*b),
        Doluluk::Bilinen(k) => [(k.bes_saat, SON_CARE.bes), (k.yedi_gun, SON_CARE.yedi)]
            .into_iter()
            .filter(|(p, sinir)| p.yuzde >= *sinir)
            .filter_map(|(p, _)| p.sifirlama)
            .max(),
        _ => None,
    }
}

fn pencere_metni(ad: &str, p: Pencere, simdi: i64) -> String {
    let sifirlama = p.sifirlama.map_or(String::new(), |s| {
        format!(" (resets in {})", sure_metni(s - simdi))
    });
    format!("{ad} {:.0}%{sifirlama}", p.yuzde)
}

fn durum_metni(d: &Doluluk, simdi: i64) -> String {
    match d {
        Doluluk::Bilinen(k) => format!(
            "{}, {}",
            pencere_metni("5-hour", k.bes_saat, simdi),
            pencere_metni("7-day", k.yedi_gun, simdi)
        ),
        Doluluk::Bilinmiyor(neden) => format!("usage unknown ({neden})"),
        Doluluk::Engelli(b) => format!("limit reached (retry in {})", sure_metni(b - simdi)),
        Doluluk::GirisGerek => "needs a new sign-in (claude auth login)".into(),
    }
}

pub fn kota_notu(ayar: &Ayar, defter: &Defter, c: &CagiranHesap) -> Option<String> {
    if ayar.hesaplar.is_empty() {
        return None;
    }
    let an = simdi();
    let yaz = |h: &Hesap| {
        let doluluk = defter.hazir(&h.ad);
        let yas = defter.yas(&h.ad);
        let eski = if matches!(doluluk, Doluluk::Bilinen(_)) && yas > NABIZDA_TAZE_MS + DAKIKA {
            format!(", read {} ago", sure_metni(yas))
        } else {
            String::new()
        };
        format!("{}: {}{eski}", h.ad, durum_metni(&doluluk, an))
    };
    let (kendi, diger): (Vec<_>, Vec<_>) = ayar.hesaplar.iter().partition(|h| ayni_mi(h, c));
    let kendi = kendi.first().map_or_else(
        || "This session runs on an account that is not in the worker settings.".into(),
        |h| format!("This session runs on account {}.", yaz(h)),
    );
    let diger = if diger.is_empty() {
        "No other account is set up for workers.".into()
    } else {
        format!(
            "Worker accounts: {}.",
            diger.into_iter().map(yaz).collect::<Vec<_>>().join(" | ")
        )
    };
    Some(format!(
        "[santral] {kendi} {diger} This is background information, not a request."
    ))
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::test_araclari::GeciciKlasor;

    fn kota(bes: f64, yedi: f64) -> Kota {
        let p = |yuzde, s| Pencere {
            yuzde,
            sifirlama: Some(simdi() + s),
        };
        Kota {
            bes_saat: p(bes, 1000),
            yedi_gun: p(yedi, 5000),
        }
    }

    fn aday(ad: &str, bes: f64, yedi: f64, yuk: usize) -> Aday {
        durumlu(ad, Doluluk::Bilinen(kota(bes, yedi)), yuk)
    }

    fn durumlu(ad: &str, doluluk: Doluluk, yuk: usize) -> Aday {
        Aday {
            ad: ad.into(),
            doluluk,
            yuk,
        }
    }

    fn bilinmez(ad: &str, yuk: usize) -> Aday {
        durumlu(ad, Doluluk::Bilinmiyor("x".into()), yuk)
    }

    fn secilen(adaylar: &[Aday], tercih: Option<&str>) -> String {
        match sec(adaylar, tercih, 2) {
            Secim::Hesap { ad, .. } => ad,
            Secim::Dolu => "dolu".into(),
            Secim::Bekle { .. } => "bekle".into(),
        }
    }

    #[test]
    fn en_bos_hesap_secilir_tercih_uygunsa_kazanir() {
        let a = [
            aday("a", 40.0, 10.0, 0),
            aday("b", 5.0, 10.0, 0),
            aday("c", 1.0, 95.0, 0),
        ];
        assert_eq!(secilen(&a, None), "b");
        assert_eq!(secilen(&a, Some("a")), "a");
        assert_eq!(secilen(&a, Some("c")), "b");
    }

    #[test]
    fn isler_hesaplara_dagitilir_ve_sinir_asilmaz() {
        let a = [aday("a", 40.0, 10.0, 0), aday("b", 5.0, 10.0, 1)];
        assert_eq!(secilen(&a, None), "a");
        let b = [aday("a", 1.0, 1.0, 2), aday("b", 85.0, 1.0, 0)];
        assert_eq!(secilen(&b, None), "dolu");
    }

    #[test]
    fn kotasi_okunamayan_hesap_dolu_sayilmaz() {
        assert_eq!(
            secilen(&[aday("a", 90.0, 10.0, 0), bilinmez("b", 0)], None),
            "b"
        );
        assert_eq!(secilen(&[aday("a", 90.0, 10.0, 0)], None), "a");
        assert_eq!(secilen(&[bilinmez("b", 2)], None), "dolu");
    }

    #[test]
    fn uygun_hesap_yoksa_en_erken_acilisa_kadar_beklenir() {
        let an = simdi();
        let s = sec(
            &[
                aday("a", 99.0, 10.0, 0),
                durumlu("b", Doluluk::GirisGerek, 0),
                durumlu("c", Doluluk::Engelli(an + 9_000_000), 0),
            ],
            None,
            2,
        );
        let Secim::Bekle { neden, sifirlama } = s else {
            panic!("{s:?}")
        };
        assert!(sifirlama.unwrap() <= an + 2000);
        assert!(neden.contains("b needs a new sign-in"), "{neden}");
        assert!(matches!(sec(&[], None, 2), Secim::Bekle { .. }));
    }

    fn giris_yaz(klasor: &Path, kimlik: &str) {
        std::fs::create_dir_all(klasor).unwrap();
        std::fs::write(
            klasor.join(".credentials.json"),
            format!(r#"{{"claudeAiOauth":{{"accessToken":"t","accountUuid":"{kimlik}"}}}}"#),
        )
        .unwrap();
    }

    fn ayar(k: &GeciciKlasor, adlar: &[&str]) -> Ayar {
        Ayar {
            hesaplar: adlar
                .iter()
                .map(|ad| Hesap {
                    ad: ad.to_string(),
                    klasor: k.yol().join(ad),
                })
                .collect(),
            ..Ayar::default()
        }
    }

    #[test]
    fn cagiranin_hesabi_klasor_ya_da_kimlikle_taninir() {
        let k = GeciciKlasor::yeni();
        for (ad, kimlik) in [("a", "1"), ("b", "2"), ("b-kopya", "2")] {
            giris_yaz(&k.yol().join(ad), kimlik);
        }
        let ayar = ayar(&k, &["a", "b", "b-kopya", "girissiz"]);
        let adlar = |c: &CagiranHesap| -> Vec<String> {
            isci_hesaplari(&ayar, c)
                .iter()
                .map(|h| h.ad.clone())
                .collect()
        };
        let klasorden = CagiranHesap {
            kimlik: None,
            klasor: format!("{}\\A\\", k.yol().display()),
        };
        assert_eq!(adlar(&klasorden), ["b", "b-kopya", "girissiz"]);
        let kimlikten = CagiranHesap {
            kimlik: Some("2".into()),
            klasor: "C:/baska".into(),
        };
        assert_eq!(adlar(&kimlikten), ["a", "girissiz"]);
        giris_yaz(&k.yol().join("a"), "2");
        assert_eq!(adlar(&klasorden), ["girissiz"]);
    }

    #[test]
    fn kota_notu_kendi_hesabini_ve_digerlerini_ayirir() {
        let k = GeciciKlasor::yeni();
        giris_yaz(&k.yol().join("a"), "1");
        giris_yaz(&k.yol().join("b"), "2");
        let defter = Defter::default();
        defter.kota_bildir("a", kota(43.0, 77.0));
        let c = CagiranHesap {
            kimlik: Some("1".into()),
            klasor: String::new(),
        };
        let not = kota_notu(&ayar(&k, &["a", "b"]), &defter, &c).unwrap();
        assert!(not.contains("runs on account a: 5-hour 43%"), "{not}");
        assert!(not.contains("Worker accounts: b: usage unknown"), "{not}");
        assert!(kota_notu(&Ayar::default(), &defter, &c).is_none());
    }

    #[test]
    fn kota_diskten_geri_gelir_cok_sik_sorguda_eski_deger_kalir() {
        let k = GeciciKlasor::yeni();
        Defter::ac(k.yol()).kota_bildir("a", kota(43.0, 7.0));
        let d = Defter::ac(k.yol());
        d.hata_yaz("a", "x".into(), COK_SIK_SORGU_MS);
        assert!(matches!(d.hazir("a"), Doluluk::Bilinen(q) if q.bes_saat.yuzde == 43.0));
        assert!(d.degistir("a", |r| r.sorgu_gereksiz(simdi() + 2 * DAKIKA, 0)));
        assert!(!d.degistir("a", |r| r.sorgu_gereksiz(simdi() + 6 * DAKIKA, 0)));
    }

    #[test]
    fn sifirlanan_pencere_bos_sayilir_engel_suresince_secilmez() {
        let d = Defter::default();
        let gecmis = Pencere {
            yuzde: 100.0,
            sifirlama: Some(simdi() - 1),
        };
        d.kota_bildir(
            "a",
            Kota {
                bes_saat: gecmis,
                yedi_gun: gecmis,
            },
        );
        assert!(matches!(d.hazir("a"), Doluluk::Bilinen(k) if k.bes_saat.yuzde == 0.0));
        d.kota_bitti("a", None);
        let bitis = |d: &Defter| match d.hazir("a") {
            Doluluk::Engelli(b) => b - simdi(),
            diger => panic!("{diger:?}"),
        };
        assert!(bitis(&d) <= BILINMEYEN_ENGEL_MS);
        d.kota_bitti("a", None);
        assert!(bitis(&d) > BILINMEYEN_ENGEL_MS);
        d.giris_gecersiz("a");
        assert_eq!(d.hazir("a"), Doluluk::GirisGerek);
    }
}
