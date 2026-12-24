mod ortak;

use ortak::{ANAHTAR, Klasor, kimlik};
use santral::sunucu::ANAHTAR_BASLIGI;
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::ops::Deref;
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant};

struct Sunucu {
    ic: ortak::Sunucu,
    _ev: Klasor,
}

impl Deref for Sunucu {
    type Target = ortak::Sunucu;

    fn deref(&self) -> &Self::Target {
        &self.ic
    }
}

fn baslat() -> Sunucu {
    let ev = Klasor::yeni();
    Sunucu {
        ic: ortak::Sunucu::baslat(ev.yol()),
        _ev: ev,
    }
}

impl Sunucu {
    fn kaydet(&self, oturum: &str, proje: &str) {
        assert_eq!(self.post("/api/oturum", kimlik(oturum, proje)).0, 200);
    }

    fn mesaj(&self, hedef: &str, gonderen: Option<Value>) -> i64 {
        let (kod, y) = self.post("/api/mesaj", sablon(hedef, gonderen));
        assert_eq!(kod, 200, "{y}");
        y["id"].as_i64().unwrap()
    }

    fn teslim(&self, oturum: &str, proje: &str) -> Option<i64> {
        self.post("/api/teslim", kimlik(oturum, proje)).1["mesaj"]["id"].as_i64()
    }

    fn bekle(&self, oturum: &str, jeton: &str) -> Value {
        let mut istek = kimlik(oturum, "p");
        istek["jeton"] = json!(jeton);
        istek["ilk"] = json!(true);
        self.post("/api/bekle", istek).1
    }
}

fn sablon(hedef: &str, gonderen: Option<Value>) -> Value {
    json!({ "hedef_proje": hedef, "baslik": "b", "istenen": "i", "bitti_olcutu": "o", "gonderen": gonderen })
}

#[test]
fn ayni_anda_alan_oturumlardan_yalniz_biri_kazanir() {
    const OTURUM: usize = 24;
    let s = Arc::new(baslat());
    s.kaydet("ilk", "p");
    for _ in 0..10 {
        let id = s.mesaj("p", None);
        let engel = Arc::new(Barrier::new(OTURUM));
        let isler: Vec<_> = (0..OTURUM)
            .map(|n| {
                let (s, engel) = (s.clone(), engel.clone());
                thread::spawn(move || {
                    engel.wait();
                    s.post(
                        &format!("/api/mesaj/{id}/al"),
                        kimlik(&format!("o{n}"), "p"),
                    )
                })
            })
            .collect();
        let yanitlar: Vec<_> = isler.into_iter().map(|i| i.join().unwrap()).collect();
        let kazanan: Vec<_> = yanitlar.iter().filter(|y| y.0 == 200).collect();
        assert_eq!(kazanan.len(), 1);
        let alan = &kazanan[0].1["mesaj"]["alan_oturum"];
        for (_, y) in yanitlar.iter().filter(|y| y.0 != 200) {
            assert_eq!(y["sonuc"], "alinmis");
            assert_eq!(&y["alan_oturum"], alan);
        }
    }
}

#[test]
fn kilidi_alan_oturum_tekrar_isterse_yine_basarili_olur() {
    let s = baslat();
    s.kaydet("a", "p");
    let id = s.mesaj("p", None);
    for _ in 0..2 {
        assert_eq!(
            s.post(&format!("/api/mesaj/{id}/al"), kimlik("a", "p")).0,
            200
        );
    }
}

#[test]
fn baska_projenin_oturumu_mesaji_alamaz() {
    let s = baslat();
    s.kaydet("a", "p");
    let id = s.mesaj("p", None);
    assert_eq!(
        s.post(&format!("/api/mesaj/{id}/al"), kimlik("b", "q")).0,
        403
    );
    assert_eq!(
        s.post(&format!("/api/mesaj/{id}/al"), kimlik("a", "p")).0,
        200
    );
    assert_eq!(s.post("/api/mesaj/999/al", kimlik("a", "p")).0, 404);
}

#[test]
fn mesaj_her_oturuma_bir_kez_gonderene_hic_teslim_edilmez() {
    let s = baslat();
    for o in ["gonderen", "b", "c"] {
        s.kaydet(o, "p");
    }
    let id = s.mesaj("p", Some(kimlik("gonderen", "p")));
    assert_eq!(s.teslim("gonderen", "p"), None);
    assert_eq!(s.teslim("b", "p"), Some(id));
    assert_eq!(s.teslim("b", "p"), None);
    assert_eq!(s.teslim("c", "p"), Some(id));
    assert_eq!(s.teslim("d", "q"), None);
}

#[test]
fn alinmis_mesaj_artik_teslim_edilmez() {
    let s = baslat();
    s.kaydet("a", "p");
    let id = s.mesaj("p", None);
    s.post(&format!("/api/mesaj/{id}/al"), kimlik("a", "p"));
    assert_eq!(s.teslim("b", "p"), None);
}

#[test]
fn eksik_ya_da_bilinmeyen_hedefli_mesaj_reddedilir() {
    let s = baslat();
    s.kaydet("a", "grup/p");
    let (kod, y) = s.post("/api/mesaj", sablon("yok", None));
    assert_eq!(kod, 404);
    assert!(y["hata"].as_str().unwrap().contains("grup/p"));
    for alan in ["baslik", "istenen", "bitti_olcutu"] {
        let mut m = sablon("grup/p", None);
        m[alan] = json!("  ");
        assert_eq!(s.post("/api/mesaj", m.clone()).0, 422);
        m[alan] = json!("x".repeat(4001));
        assert_eq!(s.post("/api/mesaj", m).0, 422);
    }
}

#[test]
fn bekleyen_oturum_mesaj_gelince_hemen_uyanir() {
    let s = Arc::new(baslat());
    s.kaydet("a", "p");
    let bekleyen = {
        let s = s.clone();
        thread::spawn(move || (s.bekle("a", "1"), Instant::now()))
    };
    thread::sleep(Duration::from_millis(300));
    let gonderim = Instant::now();
    let id = s.mesaj("p", None);
    let (yanit, an) = bekleyen.join().unwrap();
    assert_eq!(yanit["mesaj"]["id"], id);
    assert!(an - gonderim < Duration::from_secs(2));
}

#[test]
fn yeni_bekleyen_ve_ayrilma_eski_bekleyeni_mesaj_tuketmeden_bitirir() {
    let s = Arc::new(baslat());
    let bekle = |jeton: &'static str| {
        let s = s.clone();
        let is = thread::spawn(move || s.bekle("a", jeton));
        thread::sleep(Duration::from_millis(300));
        is
    };
    let eski = bekle("1");
    let yeni = bekle("2");
    assert_eq!(eski.join().unwrap()["durum"], "devredildi");
    s.post("/api/ayril", kimlik("a", "p"));
    assert_eq!(yeni.join().unwrap()["durum"], "devredildi");
    let id = s.mesaj("p", None);
    assert_eq!(s.teslim("a", "p"), Some(id));
}

#[test]
fn yabanci_web_sayfasi_ve_yabanci_host_reddedilir() {
    let s = baslat();
    let istek = || kimlik("a", "p");
    assert_eq!(
        s.post_basliklarla(
            "/api/oturum",
            istek(),
            &[("Origin", "https://kotu.example")]
        )
        .0,
        403
    );
    assert_eq!(
        s.post_basliklarla("/api/oturum", istek(), &[("Host", "kotu.example")])
            .0,
        403
    );
    let yerel = s.kok.clone();
    assert_eq!(
        s.post_basliklarla(
            "/api/oturum",
            istek(),
            &[("Origin", &yerel), (ANAHTAR_BASLIGI, ANAHTAR)]
        )
        .0,
        200
    );
}

#[test]
fn clear_sonrasi_eski_kimlikli_mcp_yeni_oturum_sayilir() {
    let s = baslat();
    let surecli = |oturum: &str| {
        let mut k = kimlik(oturum, "p");
        k["surec"] = json!("surec-1");
        k
    };
    s.post("/api/oturum", surecli("eski"));
    s.post("/api/ayril", surecli("eski"));
    s.post("/api/oturum", surecli("yeni"));
    let id = s.mesaj("p", Some(kimlik("eski", "p")));
    assert_eq!(s.teslim("yeni", "p"), None);
    assert_eq!(s.teslim("diger", "p"), Some(id));
    let (_, y) = s.post(&format!("/api/mesaj/{id}/al"), kimlik("eski", "p"));
    assert_eq!(y["mesaj"]["alan_oturum"], "yeni");
}

fn sonuclu(oturum: &str, proje: &str) -> Value {
    let mut k = kimlik(oturum, proje);
    k["sonuc"] = json!("42");
    k
}

#[test]
fn isi_yalniz_alan_bitirir_ve_sonuc_bekleyen_sorana_kendiliginden_gider() {
    let s = Arc::new(baslat());
    s.kaydet("isci", "q");
    let id = s.mesaj("q", Some(kimlik("soran", "p")));
    let bitir = format!("/api/mesaj/{id}/bitir");
    assert_eq!(s.post(&bitir, sonuclu("isci", "q")).0, 409);
    s.post(&format!("/api/mesaj/{id}/al"), kimlik("isci", "q"));
    assert_eq!(s.post(&bitir, sonuclu("diger", "q")).0, 409);
    let soran = {
        let s = s.clone();
        thread::spawn(move || s.bekle("soran", "1"))
    };
    thread::sleep(Duration::from_millis(300));
    assert_eq!(s.post(&bitir, sonuclu("isci", "q")).0, 200);
    let yanit = soran.join().unwrap();
    assert_eq!(
        (&yanit["mesaj"]["id"], &yanit["mesaj"]["sonuc"]),
        (&json!(id), &json!("42"))
    );
    assert_eq!(s.teslim("soran", "p"), None);
    assert_eq!(s.post(&bitir, sonuclu("isci", "q")).0, 409);
    assert_eq!(s.post("/api/mesaj/999/bitir", sonuclu("isci", "q")).0, 404);
}

#[test]
fn clear_yapan_oturum_onceden_aldigi_isi_bitirebilir() {
    let s = baslat();
    let surecli = |oturum: &str| {
        let mut k = kimlik(oturum, "p");
        k["surec"] = json!("surec-1");
        k
    };
    s.post("/api/oturum", surecli("eski"));
    let id = s.mesaj("p", None);
    s.post(&format!("/api/mesaj/{id}/al"), kimlik("eski", "p"));
    s.post("/api/ayril", surecli("eski"));
    s.post("/api/oturum", surecli("yeni"));
    assert_eq!(
        s.post(&format!("/api/mesaj/{id}/bitir"), sonuclu("eski", "p"))
            .0,
        200
    );
}

#[test]
fn birakilan_kilit_yeniden_dagitilir_eski_sahibi_bitiremez() {
    let s = baslat();
    s.kaydet("a", "p");
    let id = s.mesaj("p", None);
    let birak = format!("/api/mesaj/{id}/birak");
    assert_eq!(s.post(&birak, json!({})).0, 409);
    assert_eq!(s.teslim("a", "p"), Some(id));
    assert_eq!(s.teslim("b", "p"), Some(id));
    s.post(&format!("/api/mesaj/{id}/al"), kimlik("a", "p"));
    assert_eq!(s.post(&birak, json!({})).0, 200);
    assert_eq!(s.teslim("b", "p"), Some(id));
    assert_eq!(
        s.post(&format!("/api/mesaj/{id}/bitir"), sonuclu("a", "p"))
            .0,
        409
    );
    assert_eq!(
        s.post(&format!("/api/mesaj/{id}/al"), kimlik("b", "p")).0,
        200
    );
    assert_eq!(
        s.post(&format!("/api/mesaj/{id}/bitir"), sonuclu("b", "p"))
            .0,
        200
    );
    assert_eq!(s.post(&birak, json!({})).0, 409);
}

#[test]
fn anahtarsiz_ya_da_yanlis_anahtarli_istek_reddedilir() {
    let s = baslat();
    for basliklar in [&[][..], &[(ANAHTAR_BASLIGI, "yanlis")][..]] {
        for yol in ["/api/oturum", "/api/gorev", "/api/dur"] {
            assert_eq!(s.post_basliklarla(yol, kimlik("a", "p"), basliklar).0, 401);
        }
    }
    assert_eq!(s.get("/api/surum")["surum"], env!("CARGO_PKG_VERSION"));
}

#[test]
fn liste_projeleri_ve_yalniz_bu_projenin_acik_mesajlarini_verir() {
    let s = baslat();
    s.kaydet("a", "p");
    s.kaydet("b", "q");
    let alinan = s.mesaj("p", None);
    let bekleyen = s.mesaj("p", None);
    s.mesaj("q", None);
    s.post(&format!("/api/mesaj/{alinan}/al"), kimlik("a", "p"));
    let liste = s.get("/api/liste?proje=p");
    assert_eq!(liste["projeler"], json!(["p", "q"]));
    let idler: Vec<_> = liste["mesajlar"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].clone())
        .collect();
    assert_eq!(idler, [json!(bekleyen)]);
}

#[test]
fn govdesi_gec_gelen_istek_baglanti_kopmadan_yanitlanir() {
    let s = baslat();
    let adres = s.kok.trim_start_matches("http://").to_string();
    for (yol, beklenen) in [("/api/gorev/yok/iptal", "409"), ("/api/yok", "404")] {
        let mut b = TcpStream::connect(&adres).unwrap();
        let bas = format!(
            "POST {yol} HTTP/1.1\r\nHost: {adres}\r\n{ANAHTAR_BASLIGI}: {ANAHTAR}\r\nContent-Length: 2\r\n\r\n"
        );
        b.write_all(bas.as_bytes()).unwrap();
        thread::sleep(Duration::from_millis(100));
        b.write_all(b"{}").unwrap();
        thread::sleep(Duration::from_millis(100));
        let ikinci =
            format!("GET /api/surum HTTP/1.1\r\nHost: {adres}\r\nConnection: close\r\n\r\n");
        b.write_all(ikinci.as_bytes()).unwrap();
        let mut yanit = String::new();
        b.read_to_string(&mut yanit).unwrap();
        assert!(
            yanit.starts_with(&format!("HTTP/1.1 {beklenen}")),
            "{yanit}"
        );
        assert!(yanit.contains("surum"), "{yanit}");
    }
}
