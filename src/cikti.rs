use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pencere {
    pub yuzde: f64,
    pub sifirlama: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Kota {
    pub bes_saat: Pencere,
    pub yedi_gun: Pencere,
}

#[derive(Debug, PartialEq)]
pub enum Engel {
    Kota { sifirlama: Option<i64> },
    Giris,
}

#[derive(Debug, Default)]
pub struct Cikti {
    pub sonuc: Option<Value>,
    pub hata: Option<String>,
    pub maliyet: Option<f64>,
    pub kota: Option<Kota>,
    pub engel: Option<Engel>,
    pub tamamlandi: bool,
}

const KOTA_KALIPLARI: [&str; 6] = [
    "usage limit",
    "limit reached",
    "limit will reset",
    "rate limit",
    "rate_limit",
    "status code 429",
];
const GIRIS_KALIPLARI: [&str; 5] = [
    "authentication_error",
    "re-authenticate",
    "/login",
    "claude auth login",
    "invalid authentication",
];

fn pencere(v: &Value) -> Option<Pencere> {
    Some(Pencere {
        yuzde: v["utilization"].as_f64()? * 100.0,
        sifirlama: v["resetsAt"].as_i64().map(|s| s * 1000),
    })
}

fn engel_bul(hata: &str) -> Option<Engel> {
    let m = hata.to_lowercase();
    if GIRIS_KALIPLARI.iter().any(|k| m.contains(k)) {
        Some(Engel::Giris)
    } else if KOTA_KALIPLARI.iter().any(|k| m.contains(k))
        || (m.contains("hit your") && m.contains("limit"))
    {
        Some(Engel::Kota { sifirlama: None })
    } else {
        None
    }
}

pub fn oku(stdout: &str, stderr: &str) -> Cikti {
    let mut c = Cikti::default();
    let mut reddedildi = None;
    let mut hata_metni = String::new();
    for satir in stdout.lines() {
        let Ok(v) = serde_json::from_str::<Value>(satir) else {
            continue;
        };
        match v["type"].as_str() {
            Some("rate_limit_event") => {
                let bilgi = &v["rate_limit_info"];
                let w = &bilgi["unifiedWindows"];
                if let (Some(bes_saat), Some(yedi_gun)) =
                    (pencere(&w["five_hour"]), pencere(&w["seven_day"]))
                {
                    c.kota = Some(Kota { bes_saat, yedi_gun });
                }
                reddedildi = (bilgi["status"] == "rejected")
                    .then(|| bilgi["resetsAt"].as_i64().map(|s| s * 1000));
            }
            Some("result") => {
                c.tamamlandi = true;
                c.maliyet = v["total_cost_usd"].as_f64();
                c.sonuc = v
                    .get("structured_output")
                    .filter(|s| s.is_object())
                    .cloned();
                let hatali = v["is_error"] == true || v["subtype"] != "success";
                if c.sonuc.is_none() && hatali {
                    let ayrinti = v["result"]
                        .as_str()
                        .map_or_else(|| v["errors"].to_string(), str::to_string);
                    hata_metni = format!("{}: {ayrinti}", v["subtype"].as_str().unwrap_or("error"));
                }
            }
            _ => {}
        }
    }
    if c.sonuc.is_some() {
        return c;
    }
    let tumu = format!("{hata_metni}\n{stderr}");
    c.engel = match reddedildi {
        Some(sifirlama) => Some(Engel::Kota { sifirlama }),
        None => engel_bul(&tumu),
    };
    let hata = tumu.trim();
    c.hata = Some(if hata.is_empty() {
        "The worker ended without a result.".into()
    } else {
        hata.chars().take(500).collect()
    });
    c
}

#[cfg(test)]
mod testler {
    use super::*;

    const KOTA: &str = r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","resetsAt":10,"unifiedWindows":{"five_hour":{"utilization":0.25,"resetsAt":10},"seven_day":{"utilization":0.5,"resetsAt":20}}}}"#;

    #[test]
    fn basarili_sonuc_ve_kota_okunur() {
        let sonuc = r#"{"type":"result","subtype":"success","total_cost_usd":0.5,"structured_output":{"summary":"usage limit reached"}}"#;
        let c = oku(&format!("{KOTA}\nbozuk satır\n{sonuc}"), "");
        assert!(c.tamamlandi && c.engel.is_none() && c.hata.is_none());
        assert_eq!(c.maliyet, Some(0.5));
        let k = c.kota.unwrap();
        assert_eq!((k.bes_saat.yuzde, k.yedi_gun.yuzde), (25.0, 50.0));
        assert_eq!(k.bes_saat.sifirlama, Some(10_000));
    }

    #[test]
    fn kota_ve_giris_engeli_ayrilir() {
        let red = KOTA.replace("allowed", "rejected");
        assert_eq!(
            oku(&red, "").engel,
            Some(Engel::Kota {
                sifirlama: Some(10_000)
            })
        );
        let sinir = r#"{"type":"result","subtype":"error","is_error":true,"result":"You've hit your session limit"}"#;
        assert_eq!(oku(sinir, "").engel, Some(Engel::Kota { sifirlama: None }));
        assert_eq!(
            oku("", "OAuth token has expired. Please run /login").engel,
            Some(Engel::Giris)
        );
        let sohbet = r#"{"type":"result","subtype":"success","is_error":false,"result":"Fixed the redirect to /login and the rate limit"}"#;
        assert_eq!(oku(sohbet, "").engel, None);
        let duz = oku("", "başka hata");
        assert_eq!(duz.engel, None);
        assert!(!duz.tamamlandi && duz.hata.unwrap().contains("başka hata"));
    }
}
