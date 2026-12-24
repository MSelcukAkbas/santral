use crate::ayar;
use crate::depo::Oturum;
use crate::sunucu::{ANAHTAR_BASLIGI, anahtar_oku, sayfa_adresi};
use crate::surec::sessiz;
use crate::{hesap, metin, proje};
use serde::Serialize;
use serde_json::{Value, json};
use std::io::Read;
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

const HOOK_SURESI: Duration = Duration::from_millis(2500);
const BAGLANMA_SURESI: Duration = Duration::from_millis(500);
const ARAC_SURESI: Duration = Duration::from_secs(5);
const BEKLEME_SURESI: Duration = Duration::from_secs(40);
const YENIDEN_DENEME: Duration = Duration::from_secs(5);
const BASLAMA_SURESI: Duration = Duration::from_secs(15);
const UYANDIR: u8 = 2;
/// NEDEN: `/clear` oturum kimliğini değiştirir ama MCP süreci eski kimlikle yaşamaya devam eder; süreç boyunca aynı kalan değer budur.
const SUREC_DEGISKENI: &str = "CLAUDE_CODE_MESSAGING_SOCKET";
/// NEDEN: `claude -p`, asyncRewake hook'u bitene kadar kapanmıyor; bekleyici onu süresiz asılı bırakır.
const TEK_SEFERLIK_GIRIS: &str = "sdk-cli";

pub struct Yanit {
    pub basarili: bool,
    pub govde: Value,
}

impl Yanit {
    pub fn sonuc(self) -> Result<Value, String> {
        if self.basarili {
            Ok(self.govde)
        } else {
            Err(self.govde["hata"]
                .as_str()
                .unwrap_or("The server returned an unknown error.")
                .to_string())
        }
    }
}

fn dis_adres() -> Option<String> {
    std::env::var("SANTRAL_URL").ok()
}

fn adres(yol: &str) -> String {
    let kok = dis_adres().unwrap_or_else(|| {
        format!(
            "http://127.0.0.1:{}",
            ayar::port().unwrap_or(ayar::VARSAYILAN_PORT)
        )
    });
    format!("{}{yol}", kok.trim_end_matches('/'))
}

fn anahtar() -> String {
    anahtar_oku(&ayar::ev()).unwrap_or_default()
}

fn coz(yanit: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Yanit, String> {
    let mut yanit =
        yanit.map_err(|e| format!("Cannot reach the Santral server ({}): {e}", adres("")))?;
    let basarili = yanit.status().is_success();
    let govde = yanit
        .body_mut()
        .read_json()
        .map_err(|e| format!("Could not read the server response: {e}"))?;
    Ok(Yanit { basarili, govde })
}

fn gonder(yol: &str, govde: &impl Serialize, sure: Duration) -> Result<Yanit, String> {
    coz(ureq::post(adres(yol))
        .header(ANAHTAR_BASLIGI, anahtar())
        .config()
        .timeout_connect(Some(BAGLANMA_SURESI))
        .timeout_global(Some(sure))
        .http_status_as_error(false)
        .build()
        .send_json(govde))
}

fn oku(yol: &str, sorgu: &[(&str, &str)], sure: Duration) -> Result<Yanit, String> {
    coz(ureq::get(adres(yol))
        .header(ANAHTAR_BASLIGI, anahtar())
        .query_pairs(sorgu.iter().copied())
        .config()
        .timeout_connect(Some(BAGLANMA_SURESI))
        .timeout_global(Some(sure))
        .http_status_as_error(false)
        .build()
        .call())
}

pub fn nabiz_gonder(o: &Oturum) {
    let _ = gonder("/api/nabiz", o, ARAC_SURESI);
}

pub fn arac_gonder(yol: &str, govde: &impl Serialize) -> Result<Yanit, String> {
    sunucuyu_hazirla()?;
    gonder(yol, govde, ARAC_SURESI)
}

pub fn arac_oku(yol: &str, sorgu: &[(&str, &str)]) -> Result<Yanit, String> {
    sunucuyu_hazirla()?;
    oku(yol, sorgu, ARAC_SURESI)
}

enum Sunucu {
    Yok,
    Yabanci,
    Surum(String),
}

fn sunucu_sor() -> Sunucu {
    let yanit = ureq::get(adres("/api/surum"))
        .config()
        .timeout_connect(Some(BAGLANMA_SURESI))
        .timeout_global(Some(HOOK_SURESI))
        .http_status_as_error(false)
        .build()
        .call();
    let Ok(mut yanit) = yanit else {
        return Sunucu::Yok;
    };
    let govde: Value = yanit.body_mut().read_json().unwrap_or_default();
    govde["surum"]
        .as_str()
        .map_or(Sunucu::Yabanci, |s| Sunucu::Surum(s.to_string()))
}

fn yabanci_hatasi() -> String {
    format!(
        "Another program answers on {}. It is probably a Santral server older than 0.2: close it once \
         (Get-Process santral | Stop-Process), then try again.",
        adres("")
    )
}

fn surum_sayilari(s: &str) -> Vec<u32> {
    s.split('.').filter_map(|p| p.parse().ok()).collect()
}

pub fn sunucuyu_hazirla() -> Result<(), String> {
    if dis_adres().is_some() {
        return Ok(());
    }
    let benim = env!("CARGO_PKG_VERSION");
    match sunucu_sor() {
        Sunucu::Surum(s) if surum_sayilari(&s) >= surum_sayilari(benim) => return Ok(()),
        Sunucu::Surum(_) => sunucuyu_durdur()?,
        Sunucu::Yabanci => return Err(yabanci_hatasi()),
        Sunucu::Yok => {}
    }
    sunucuyu_baslat()?;
    let son = Instant::now() + BASLAMA_SURESI;
    while Instant::now() < son {
        if matches!(sunucu_sor(), Sunucu::Surum(_)) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Err(format!(
        "The Santral server did not start; run `santral serve` to see why ({}).",
        adres("")
    ))
}

pub fn sunucuyu_durdur() -> Result<(), String> {
    gonder("/api/dur", &json!({}), Duration::from_secs(15))?.sonuc()?;
    let son = Instant::now() + ARAC_SURESI;
    while !matches!(sunucu_sor(), Sunucu::Yok) && Instant::now() < son {
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

/// NEDEN: Claude Code kapanırken kendi süreç ağacını da kapatır; WMI ile başlatılan süreç o ağacın dışında kalır.
fn sunucuyu_baslat() -> Result<(), String> {
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let port = ayar::port()?.to_string();
    let komut = format!(
        "\"{}\" serve \"{}\" {port}",
        program.display(),
        ayar::ev().display()
    );
    let betik = format!(
        "$ErrorActionPreference = 'Stop'; \
         $s = New-CimInstance -ClassName Win32_ProcessStartup -ClientOnly -Property @{{ ShowWindow = [uint16]0 }}; \
         $r = Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{{ CommandLine = '{}'; ProcessStartupInformation = $s }}; \
         exit $r.ReturnValue",
        komut.replace('\'', "''")
    );
    let c = sessiz("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &betik])
        .output()
        .map_err(|e| format!("Could not start the Santral server: {e}"))?;
    if !c.status.success() {
        return Err(format!(
            "Could not start the Santral server: {}",
            String::from_utf8_lossy(&c.stderr).trim()
        ));
    }
    Ok(())
}

pub fn sayfa() -> Result<(), String> {
    sunucuyu_hazirla()?;
    println!("{}", sayfa_adresi(ayar::port()?, &anahtar()));
    Ok(())
}

pub fn dur() -> Result<(), String> {
    match sunucu_sor() {
        Sunucu::Yok => {
            println!("The Santral server is not running.");
            return Ok(());
        }
        Sunucu::Yabanci => return Err(yabanci_hatasi()),
        Sunucu::Surum(_) => {}
    }
    sunucuyu_durdur()?;
    println!("Stopped. Running jobs continue when the server starts again.");
    Ok(())
}

pub fn oturum_kur(kimlik: &str, klasor: &str) -> Oturum {
    Oturum {
        oturum: kimlik.into(),
        proje: proje::bul(Path::new(klasor)),
        klasor: klasor.into(),
        surec: None,
    }
}

fn hook_girdisi() -> Result<(String, Oturum), String> {
    let mut ham = String::new();
    std::io::stdin()
        .read_to_string(&mut ham)
        .map_err(|e| e.to_string())?;
    let girdi: Value =
        serde_json::from_str(&ham).map_err(|e| format!("Could not read the hook input: {e}"))?;
    let alan = |ad: &str| {
        girdi[ad]
            .as_str()
            .map(str::to_string)
            .ok_or(format!("The hook input has no {ad}."))
    };
    let klasor = match std::env::var("CLAUDE_PROJECT_DIR") {
        Ok(k) => k,
        Err(_) => alan("cwd")?,
    };
    let mut oturum = oturum_kur(&alan("session_id")?, &klasor);
    oturum.surec = std::env::var(SUREC_DEGISKENI).ok();
    Ok((alan("hook_event_name")?, oturum))
}

fn govde_kur(o: &Oturum) -> Value {
    json!({ "oturum": o.oturum, "proje": o.proje, "klasor": o.klasor, "surec": o.surec })
}

fn onayla(oturum: &str, govde: &Value) {
    if let Some(kod) = govde["onay"].as_str() {
        let istek = json!({ "oturum": oturum, "onay": kod });
        let _ = gonder("/api/onay", &istek, HOOK_SURESI);
    }
}

fn baglam_ekle(olay: &str, metin: String) {
    println!(
        "{}",
        json!({ "hookSpecificOutput": { "hookEventName": olay, "additionalContext": metin } })
    );
}

pub fn hook() -> Result<(), String> {
    let (olay, oturum) = hook_girdisi()?;
    let yol = match olay.as_str() {
        "SessionStart" => "/api/oturum",
        "UserPromptSubmit" => "/api/teslim",
        "SessionEnd" => "/api/ayril",
        _ => return Err(format!("Unsupported hook event: {olay}")),
    };
    let mut istek = govde_kur(&oturum);
    istek["hesap"] = json!(hesap::cagiran());
    let govde = gonder(yol, &istek, HOOK_SURESI).and_then(Yanit::sonuc);
    if olay == "SessionStart" {
        baglam_ekle(&olay, metin::oturum_acilisi(&oturum.proje));
    }
    let Ok(govde) = govde else {
        return Ok(());
    };
    let parcalar: Vec<&str> = [&govde["kota"], &govde["metin"]]
        .into_iter()
        .filter_map(Value::as_str)
        .collect();
    if !parcalar.is_empty() {
        baglam_ekle(&olay, parcalar.join("\n\n"));
        onayla(&oturum.oturum, &govde);
    }
    Ok(())
}

fn beklenebilir_mi(giris: Option<&str>, zorla: bool) -> bool {
    zorla || giris != Some(TEK_SEFERLIK_GIRIS)
}

pub fn bekle() -> ExitCode {
    let giris = std::env::var("CLAUDE_CODE_ENTRYPOINT").ok();
    if !beklenebilir_mi(giris.as_deref(), std::env::var_os("SANTRAL_WAIT").is_some()) {
        return ExitCode::SUCCESS;
    }
    let oturum = match hook_girdisi() {
        Ok((_, o)) => o,
        Err(hata) => {
            eprintln!("{hata}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(hata) = sunucuyu_hazirla() {
        eprintln!("{hata}");
    }
    let mut istek = govde_kur(&oturum);
    istek["jeton"] = json!(crate::rastgele::onaltilik(16));
    istek["ilk"] = json!(true);
    loop {
        match gonder("/api/bekle", &istek, BEKLEME_SURESI).and_then(Yanit::sonuc) {
            Ok(govde) => {
                istek["ilk"] = json!(false);
                if govde["durum"] == "devredildi" {
                    return ExitCode::SUCCESS;
                }
                if let Some(metin) = govde["metin"].as_str() {
                    eprintln!("{metin}");
                    onayla(&oturum.oturum, &govde);
                    return ExitCode::from(UYANDIR);
                }
            }
            Err(_) => std::thread::sleep(YENIDEN_DENEME),
        }
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn surumler_sayi_olarak_karsilastirilir() {
        assert!(surum_sayilari("0.10.0") > surum_sayilari("0.9.3"));
        assert!(surum_sayilari("0.2.0") >= surum_sayilari("0.2.0"));
    }

    #[test]
    fn tek_seferlik_oturumda_beklenmez() {
        assert!(!beklenebilir_mi(Some("sdk-cli"), false));
        assert!(beklenebilir_mi(Some("sdk-cli"), true));
        assert!(beklenebilir_mi(Some("cli"), false));
        assert!(beklenebilir_mi(None, false));
    }
}
