use crate::depo::{Mesaj, Oturum};
use crate::sunucu::VARSAYILAN_PORT;
use crate::{metin, proje};
use serde::Serialize;
use serde_json::{Value, json};
use std::io::Read;
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const HOOK_SURESI: Duration = Duration::from_millis(800);
const ARAC_SURESI: Duration = Duration::from_secs(5);
const BEKLEME_SURESI: Duration = Duration::from_secs(40);
const YENIDEN_DENEME: Duration = Duration::from_secs(5);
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
                .unwrap_or("Sunucu bilinmeyen bir hata döndürdü.")
                .to_string())
        }
    }
}

fn adres(yol: &str) -> String {
    let kok = std::env::var("SANTRAL_URL")
        .unwrap_or_else(|_| format!("http://127.0.0.1:{VARSAYILAN_PORT}"));
    format!("{}{yol}", kok.trim_end_matches('/'))
}

fn coz(yanit: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Yanit, String> {
    let mut yanit =
        yanit.map_err(|e| format!("Santral sunucusuna ulaşılamıyor ({}): {e}", adres("")))?;
    let basarili = yanit.status().is_success();
    let govde = yanit
        .body_mut()
        .read_json()
        .map_err(|e| format!("Sunucu yanıtı okunamadı: {e}"))?;
    Ok(Yanit { basarili, govde })
}

fn gonder(yol: &str, govde: &impl Serialize, sure: Duration) -> Result<Yanit, String> {
    coz(ureq::post(adres(yol))
        .config()
        .timeout_global(Some(sure))
        .http_status_as_error(false)
        .build()
        .send_json(govde))
}

pub fn arac_gonder(yol: &str, govde: &impl Serialize) -> Result<Yanit, String> {
    gonder(yol, govde, ARAC_SURESI)
}

pub fn arac_oku(yol: &str, sorgu: &[(&str, &str)]) -> Result<Yanit, String> {
    coz(ureq::get(adres(yol))
        .query_pairs(sorgu.iter().copied())
        .config()
        .timeout_global(Some(ARAC_SURESI))
        .http_status_as_error(false)
        .build()
        .call())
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
        serde_json::from_str(&ham).map_err(|e| format!("Hook girdisi okunamadı: {e}"))?;
    let alan = |ad: &str| {
        girdi[ad]
            .as_str()
            .map(str::to_string)
            .ok_or(format!("Hook girdisinde {ad} yok."))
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

fn mesaj_coz(govde: &Value) -> Option<Mesaj> {
    serde_json::from_value(govde["mesaj"].clone()).ok()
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
        _ => return Err(format!("Desteklenmeyen hook olayı: {olay}")),
    };
    let Ok(govde) = gonder(yol, &govde_kur(&oturum), HOOK_SURESI).and_then(Yanit::sonuc) else {
        return Ok(());
    };
    if olay == "SessionStart" {
        baglam_ekle(&olay, metin::oturum_acilisi(&oturum.proje));
    } else if let Some(m) = mesaj_coz(&govde) {
        baglam_ekle(&olay, metin::bildirim(&m));
    }
    Ok(())
}

fn beklenebilir_mi(giris: Option<&str>, zorla: bool) -> bool {
    zorla || giris != Some(TEK_SEFERLIK_GIRIS)
}

pub fn bekle() -> ExitCode {
    let giris = std::env::var("CLAUDE_CODE_ENTRYPOINT").ok();
    if !beklenebilir_mi(
        giris.as_deref(),
        std::env::var_os("SANTRAL_BEKLE").is_some(),
    ) {
        return ExitCode::SUCCESS;
    }
    let oturum = match hook_girdisi() {
        Ok((_, o)) => o,
        Err(hata) => {
            eprintln!("{hata}");
            return ExitCode::FAILURE;
        }
    };
    let an = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let mut istek = govde_kur(&oturum);
    istek["jeton"] = json!(format!("{}-{an}", std::process::id()));
    istek["ilk"] = json!(true);
    loop {
        match gonder("/api/bekle", &istek, BEKLEME_SURESI).and_then(Yanit::sonuc) {
            Ok(govde) => {
                istek["ilk"] = json!(false);
                if govde["durum"] == "devredildi" {
                    return ExitCode::SUCCESS;
                }
                if let Some(m) = mesaj_coz(&govde) {
                    eprintln!("{}", metin::bildirim(&m));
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
    fn tek_seferlik_oturumda_beklenmez() {
        assert!(!beklenebilir_mi(Some("sdk-cli"), false));
        assert!(beklenebilir_mi(Some("sdk-cli"), true));
        assert!(beklenebilir_mi(Some("cli"), false));
        assert!(beklenebilir_mi(None, false));
    }
}
