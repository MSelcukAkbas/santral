mod ortak;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::get;
use axum::{Json, Router};
use ortak::{Klasor, Sunucu, kimlik};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const COK_ILERI: i64 = 4_000_000_000_000;
const SINIR: Duration = Duration::from_secs(40);

type Kotalar = Arc<Mutex<HashMap<String, (u16, f64)>>>;

struct Ortam {
    kok: Klasor,
    kotalar: Kotalar,
}

async fn kullanim(State(k): State<Kotalar>, b: HeaderMap) -> (StatusCode, Json<Value>) {
    let anahtar = b["authorization"].to_str().unwrap().replace("Bearer ", "");
    let (kod, yuzde) = *k.lock().unwrap().get(&anahtar).unwrap_or(&(401, 0.0));
    let p = json!({"utilization": yuzde, "resets_at": "2090-01-01T00:00:00+00:00"});
    (
        StatusCode::from_u16(kod).unwrap(),
        Json(json!({"five_hour": p, "seven_day": p})),
    )
}

fn kullanim_sunucusu(kotalar: Kotalar) -> String {
    let (gonder, al) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let d = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            gonder.send(d.local_addr().unwrap()).unwrap();
            let r = Router::new().route("/", get(kullanim)).with_state(kotalar);
            axum::serve(d, r).await.unwrap();
        })
    });
    format!("http://{}/", al.recv().unwrap())
}

fn sahte_claude() -> PathBuf {
    let yol = Path::new(env!("CARGO_BIN_EXE_santral"))
        .parent()
        .unwrap()
        .join("examples/sahte_claude.exe");
    assert!(yol.exists(), "run `cargo build --examples` first");
    yol
}

fn git(klasor: &Path, argumanlar: &[&str]) -> String {
    let c = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t", "-C"])
        .arg(klasor)
        .args(argumanlar)
        .output()
        .unwrap();
    assert!(c.status.success(), "{c:?}");
    String::from_utf8(c.stdout).unwrap().trim().to_string()
}

fn giris(anahtar: &str, kimlik: &str, bitis: i64) -> String {
    json!({"claudeAiOauth": {"accessToken": anahtar, "expiresAt": bitis, "accountUuid": kimlik}})
        .to_string()
}

impl Ortam {
    fn yeni(hesaplar: &[(&str, f64)]) -> Self {
        let o = Self {
            kok: Klasor::yeni(),
            kotalar: Kotalar::default(),
        };
        let adres = kullanim_sunucusu(o.kotalar.clone());
        for (ad, yuzde) in hesaplar {
            std::fs::create_dir_all(o.yol(ad)).unwrap();
            std::fs::write(
                o.yol(ad).join(".credentials.json"),
                giris(ad, &format!("kimlik-{ad}"), COK_ILERI),
            )
            .unwrap();
            o.kota(ad, 200, *yuzde);
        }
        let liste: Vec<Value> = hesaplar
            .iter()
            .map(|(ad, _)| json!({"name": ad, "config_dir": o.yol(ad)}))
            .collect();
        std::fs::create_dir_all(o.yol("ev")).unwrap();
        std::fs::write(
            o.yol("ev/config.json"),
            json!({
                "accounts": liste, "claude": sahte_claude(), "usage_url": adres,
                "worktree_root": o.yol("wt")
            })
            .to_string(),
        )
        .unwrap();
        let p = o.yol("proje");
        std::fs::create_dir_all(p.join("node_modules/x")).unwrap();
        std::fs::write(p.join("node_modules/x/a.js"), "1").unwrap();
        std::fs::write(p.join(".gitignore"), "node_modules/\n").unwrap();
        git(&p, &["init", "-q"]);
        git(&p, &["add", "-A"]);
        git(&p, &["commit", "-qm", "ilk"]);
        o
    }

    fn yol(&self, ad: &str) -> PathBuf {
        self.kok.yol().join(ad)
    }

    fn kota(&self, ad: &str, kod: u16, yuzde: f64) {
        self.kotalar.lock().unwrap().insert(ad.into(), (kod, yuzde));
    }

    fn davranis(&self, ad: &str, metin: &str) {
        std::fs::write(self.yol(ad).join("behavior.txt"), metin).unwrap();
    }

    fn cagrilar(&self, ad: &str) -> Vec<Value> {
        std::fs::read_to_string(self.yol(ad).join("calls.jsonl"))
            .unwrap_or_default()
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect()
    }

    fn sunucu(&self) -> Sunucu {
        let s = Sunucu::baslat(&self.yol("ev"));
        assert_eq!(s.post("/api/oturum", kimlik("ana", "p")).0, 200);
        s
    }

    fn arastirma(&self) -> Value {
        json!({"role": "researcher", "project": self.yol("proje"), "goal": {"what": "bul", "why": "gerek"}})
    }

    fn yazma(&self, rol: &str, zincir: Value) -> Value {
        json!({
            "role": rol, "project": self.yol("proje"), "goal": {"what": "yaz", "why": "gerek"},
            "accept": ["x dosyası olur"], "verify": "test -f src/x.txt",
            "scope": {"touch": ["tests", "src"]}, "chain": zincir
        })
    }
}

fn zincir() -> Value {
    json!([{"role": "coder", "scope": {"touch": ["src"]}}, {"role": "reviewer"}])
}

fn ver(s: &Sunucu, cagiran: &str, gorev: Value) -> (u16, Value) {
    s.post(
        "/api/gorev",
        json!({
            "oturum": kimlik("ana", "p"),
            "hesap": {"kimlik": format!("kimlik-{cagiran}"), "klasor": "Z:/yok"},
            "gorev": gorev
        }),
    )
}

fn kabul(s: &Sunucu, cagiran: &str, gorev: Value) -> String {
    let (kod, y) = ver(s, cagiran, gorev);
    assert_eq!(kod, 200, "{y}");
    y["id"].as_str().unwrap().to_string()
}

fn olana_dek<T>(mut f: impl FnMut() -> Option<T>, ne: impl Fn() -> String) -> T {
    let son = Instant::now() + SINIR;
    loop {
        if let Some(t) = f() {
            return t;
        }
        assert!(Instant::now() < son, "süre doldu: {}", ne());
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn durumda(s: &Sunucu, id: &str, durumlar: &[&str]) -> Value {
    let yol = format!("/api/gorev/{id}");
    olana_dek(
        || {
            let g = s.get(&yol);
            durumlar
                .contains(&g["durum"].as_str().unwrap_or_default())
                .then_some(g)
        },
        || format!("{durumlar:?} beklendi: {}", s.get(&yol)),
    )
}

fn sonuc(s: &Sunucu, id: &str) -> Value {
    let son = [
        "done",
        "partial",
        "blocked",
        "failed",
        "cancelled",
        "timeout",
    ];
    durumda(s, id, &son)["sonuc"].clone()
}

fn bildirimler(s: &Sunucu) -> Vec<String> {
    let mut hepsi = Vec::new();
    loop {
        let y = s.post("/api/teslim", kimlik("ana", "p")).1;
        let Some(metin) = y["metin"].as_str() else {
            return hepsi;
        };
        hepsi.push(metin.to_string());
        let onay = json!({"oturum": "ana", "onay": y["onay"]});
        assert_eq!(s.post("/api/onay", onay).1["onaylandi"], true);
    }
}

#[test]
fn cagiranin_hesabi_en_bos_olsa_da_kullanilmaz() {
    let o = Ortam::yeni(&[("a", 0.0), ("b", 70.0)]);
    let s = o.sunucu();
    let r = sonuc(&s, &kabul(&s, "a", o.arastirma()));
    assert_eq!(
        (&r["accepted"], &r["account"]),
        (&json!(true), &json!("b")),
        "{r}"
    );
    assert!(o.cagrilar("a").is_empty());
    let cagri = &o.cagrilar("b")[0];
    assert_eq!(cagri["leaked"], json!([]));
    assert!(cagri["message"].as_str().unwrap().contains("What: bul"));
    assert_eq!(bildirimler(&s).len(), 1);
}

#[test]
fn diger_hesaplar_dolunca_is_bekler_cagirana_dusmez() {
    let o = Ortam::yeni(&[("a", 0.0), ("b", 99.0)]);
    let s = o.sunucu();
    let id = kabul(&s, "a", o.arastirma());
    durumda(&s, &id, &["waiting"]);
    let b = olana_dek(|| bildirimler(&s).pop(), || "bekleme bildirimi".into());
    assert!(
        b.contains("is waiting") && b.contains("b 5-hour 99%"),
        "{b}"
    );
    assert!(o.cagrilar("a").is_empty() && o.cagrilar("b").is_empty());
    let (kod, _) = s.post(&format!("/api/gorev/{id}/iptal"), json!({}));
    assert_eq!(kod, 200);
    assert_eq!(sonuc(&s, &id)["status"], "cancelled");
}

#[test]
fn baska_hesap_yoksa_is_hic_alinmaz() {
    let o = Ortam::yeni(&[("a", 0.0)]);
    let s = o.sunucu();
    let (kod, y) = ver(&s, "a", o.arastirma());
    assert_eq!(kod, 422);
    assert!(y["hata"].as_str().unwrap().contains("never spends"), "{y}");
    std::fs::remove_file(o.yol("ev/config.json")).unwrap();
    let (_, y) = ver(&s, "a", o.arastirma());
    assert!(y["hata"].as_str().unwrap().contains("config.json"), "{y}");
}

#[test]
fn zincir_tek_bildirimle_biter_ve_worktree_temiz_kalir() {
    let o = Ortam::yeni(&[("a", 0.0), ("b", 0.0)]);
    let s = o.sunucu();
    let mut gorev = o.yazma("tester", zincir());
    gorev["inputs"] = json!({"base_commit": "HEAD"});
    let ilk = git(&o.yol("proje"), &["rev-parse", "HEAD"]);
    let id = kabul(&s, "a", gorev);
    let b = olana_dek(
        || bildirimler(&s).pop(),
        || format!("{}", s.get("/api/durum")["gorevler"]),
    );
    assert!(b.contains("(reviewer) ended: accepted"), "{b}");
    assert!(bildirimler(&s).is_empty());
    let test = sonuc(&s, &id);
    assert_eq!(test["test_paths"], json!(["tests/t.txt"]));
    let wt = PathBuf::from(test["worktree"].as_str().unwrap());
    assert!(
        wt.starts_with(o.yol("wt")) || test["worktree"].as_str().unwrap().contains("/wt/proje/")
    );
    assert_eq!(git(&wt, &["rev-list", "--count", "HEAD"]), "3");
    assert!(!wt.join("node_modules").exists());
    assert!(o.yol("proje/node_modules/x/a.js").exists());
    assert_eq!(git(&o.yol("proje"), &["status", "--porcelain"]), "");
    let cagrilar = o.cagrilar("b");
    let coder = cagrilar[1]["message"].as_str().unwrap();
    assert!(coder.contains("tester (done) -> coder (you) -> reviewer"));
    assert!(coder.contains("Dependencies are linked"));
    let reviewer = cagrilar[2]["message"].as_str().unwrap();
    assert!(
        reviewer.contains(&format!("git diff {ilk}..HEAD")),
        "{reviewer}"
    );
}

#[test]
fn test_dosyasini_degistiren_coder_reddedilir_resume_ile_duzeltir() {
    let o = Ortam::yeni(&[("a", 0.0), ("b", 0.0)]);
    let s = o.sunucu();
    let t = kabul(&s, "a", o.yazma("tester", json!([])));
    assert_eq!(sonuc(&s, &t)["accepted"], true);
    o.davranis("b", "cheat");
    let id = kabul(
        &s,
        "a",
        json!({"role": "coder", "after": t, "scope": {"touch": ["src"]}}),
    );
    let r = sonuc(&s, &id);
    assert_eq!(r["accepted"], false);
    assert!(
        r["rejections"]
            .to_string()
            .contains("test files were changed")
    );
    assert_eq!(r["out_of_scope"], json!(["tests/t.txt"]));
    let (kod, _) = ver(&s, "a", json!({"role": "reviewer", "after": id}));
    assert_eq!(kod, 422);
    let (kod, _) = ver(&s, "a", json!({"role": "coder", "resume": id}));
    assert_eq!(kod, 422);
    let devam = json!({"role": "coder", "resume": id, "instruction": "testi geri al"});
    let r = sonuc(&s, &kabul(&s, "a", devam));
    assert_eq!(r["accepted"], true, "{r}");
    let son = o.cagrilar("b").pop().unwrap();
    assert_eq!(son["message"], "testi geri al");
    assert!(son["args"].to_string().contains("--resume"));
}

#[test]
fn kotasi_biten_hesaptan_ayni_oturumla_digerine_devredilir() {
    let o = Ortam::yeni(&[("a", 0.0), ("b", 1.0), ("c", 50.0)]);
    o.davranis("b", "limit");
    let s = o.sunucu();
    let r = sonuc(&s, &kabul(&s, "a", o.arastirma()));
    assert_eq!((&r["accepted"], &r["account"]), (&json!(true), &json!("c")));
    let (b, c) = (o.cagrilar("b"), o.cagrilar("c"));
    assert_eq!((b.len(), c.len()), (1, 1));
    let args = c[0]["args"].to_string();
    assert!(args.contains("--resume") && args.contains("--allow-account-switch"));
    assert!(
        c[0]["message"]
            .as_str()
            .unwrap()
            .starts_with("You were interrupted")
    );
    assert!(o.cagrilar("a").is_empty());
}

#[test]
fn girisi_gecersiz_hesaptan_digerine_gecilir() {
    let o = Ortam::yeni(&[("a", 0.0), ("b", 1.0), ("c", 50.0)]);
    o.davranis("b", "signin");
    let s = o.sunucu();
    let r = sonuc(&s, &kabul(&s, "a", o.arastirma()));
    assert_eq!(r["account"], "c", "{r}");
}

#[test]
fn suresi_dolmus_anahtar_kucuk_istekle_yenilenir() {
    let o = Ortam::yeni(&[("a", 0.0), ("b", 0.0)]);
    std::fs::write(o.yol("b/.credentials.json"), giris("eski", "kimlik-b", 1)).unwrap();
    std::fs::write(o.yol("b/renewed.json"), giris("b", "kimlik-b", COK_ILERI)).unwrap();
    let s = o.sunucu();
    let r = sonuc(&s, &kabul(&s, "a", o.arastirma()));
    assert_eq!(r["account"], "b", "{r}");
    let c = o.cagrilar("b");
    assert_eq!(c.len(), 2);
    assert!(
        c[0]["args"]
            .to_string()
            .contains("--no-session-persistence")
    );
}

#[test]
fn kotasi_okunamayan_hesapta_is_yine_calisir() {
    let o = Ortam::yeni(&[("a", 0.0), ("b", 0.0)]);
    o.kota("b", 429, 0.0);
    let s = o.sunucu();
    let r = sonuc(&s, &kabul(&s, "a", o.arastirma()));
    assert_eq!((&r["accepted"], &r["account"]), (&json!(true), &json!("b")));
}

#[test]
fn calisan_is_iptal_edilir_cokme_nedeniyle_bildirilir() {
    let o = Ortam::yeni(&[("a", 0.0), ("b", 0.0)]);
    o.davranis("b", "sleep");
    let s = o.sunucu();
    let id = kabul(&s, "a", o.arastirma());
    olana_dek(
        || (!o.cagrilar("b").is_empty()).then_some(()),
        || "başlamadı".into(),
    );
    let bas = Instant::now();
    s.post(&format!("/api/gorev/{id}/iptal"), json!({}));
    assert_eq!(sonuc(&s, &id)["status"], "cancelled");
    assert!(bas.elapsed() < Duration::from_secs(10));
    assert_eq!(s.post(&format!("/api/gorev/{id}/iptal"), json!({})).0, 409);
    o.davranis("b", "crash");
    let r = sonuc(&s, &kabul(&s, "a", o.arastirma()));
    assert_eq!(r["status"], "failed");
    assert!(r["error"].as_str().unwrap().contains("something broke"));
}

#[test]
fn sunucu_kapanip_acilinca_is_ayni_oturumla_surer() {
    let o = Ortam::yeni(&[("a", 0.0), ("b", 0.0)]);
    o.davranis("b", "sleep");
    let s = o.sunucu();
    let id = kabul(&s, "a", o.yazma("tester", json!([])));
    olana_dek(
        || (!o.cagrilar("b").is_empty()).then_some(()),
        || "başlamadı".into(),
    );
    let mut s = s;
    for acilis in 2..=5 {
        assert_eq!(s.post("/api/dur", json!({})).0, 200);
        s = o.sunucu();
        olana_dek(
            || (o.cagrilar("b").len() == acilis).then_some(()),
            || s.get(&format!("/api/gorev/{id}")).to_string(),
        );
    }
    assert_eq!(s.post("/api/dur", json!({})).0, 200);
    o.davranis("b", "");
    let s = o.sunucu();
    let r = sonuc(&s, &id);
    assert_eq!(r["accepted"], true, "{r}");
    let c = o.cagrilar("b");
    assert_eq!(c.len(), 6);
    assert!(c[5]["args"].to_string().contains("--resume"));
    assert_eq!(bildirimler(&s).len(), 1);
}

#[test]
fn hesap_basina_sinir_asilmaz_ve_ayni_worktree_iki_ise_verilmez() {
    let o = Ortam::yeni(&[("a", 0.0), ("b", 0.0)]);
    let s = o.sunucu();
    let t = sonuc(&s, &kabul(&s, "a", o.yazma("tester", json!([]))));
    o.davranis("b", "sleep");
    let coder = json!({"role": "coder", "after": t["job"], "scope": {"touch": ["src"]}});
    let ilk = kabul(&s, "a", coder.clone());
    let (kod, y) = ver(&s, "a", coder);
    assert_eq!(kod, 422, "{y}");
    let ikinci = kabul(&s, "a", o.arastirma());
    let ucuncu = kabul(&s, "a", o.arastirma());
    durumda(&s, &ikinci, &["running"]);
    let g = olana_dek(
        || {
            let g = s.get(&format!("/api/gorev/{ucuncu}"));
            g["olay"].as_str().unwrap().contains("busy").then_some(g)
        },
        || s.get(&format!("/api/gorev/{ucuncu}")).to_string(),
    );
    assert_eq!(g["durum"], "queued");
    for id in [ilk, ikinci, ucuncu] {
        s.post(&format!("/api/gorev/{id}/iptal"), json!({}));
        assert_eq!(sonuc(&s, &id)["status"], "cancelled");
    }
}

#[test]
fn her_mesajda_kendi_hesabin_ve_kotalar_modele_verilir() {
    let o = Ortam::yeni(&[("a", 43.0), ("b", 7.0)]);
    let s = o.sunucu();
    let mut istek = kimlik("ana", "p");
    istek["hesap"] = json!({"kimlik": "kimlik-a", "klasor": "Z:/yok"});
    let not = olana_dek(
        || {
            let y = s.post("/api/teslim", istek.clone()).1;
            y["kota"]
                .as_str()
                .filter(|n| !n.contains("unknown"))
                .map(str::to_string)
        },
        || "kota notu".into(),
    );
    assert!(not.contains("runs on account a: 5-hour 43%"), "{not}");
    assert!(not.contains("Worker accounts: b: 5-hour 7%"), "{not}");
}

#[test]
fn soranin_kendi_hesabina_yenileme_istegi_bile_gitmez() {
    let o = Ortam::yeni(&[("a", 0.0), ("b", 0.0)]);
    for ad in ["a", "b"] {
        let kimlik = format!("kimlik-{ad}");
        std::fs::write(
            o.yol(ad).join(".credentials.json"),
            giris("eski", &kimlik, 1),
        )
        .unwrap();
        std::fs::write(
            o.yol(ad).join("renewed.json"),
            giris(ad, &kimlik, COK_ILERI),
        )
        .unwrap();
    }
    let s = Sunucu::baslat(&o.yol("ev"));
    let mut istek = kimlik("ana", "p");
    istek["hesap"] = json!({"kimlik": "kimlik-a", "klasor": "Z:/yok"});
    olana_dek(
        || {
            s.post("/api/teslim", istek.clone());
            (!o.cagrilar("b").is_empty()).then_some(())
        },
        || "b yenilenmedi".into(),
    );
    std::thread::sleep(Duration::from_millis(500));
    assert!(o.cagrilar("a").is_empty());
}

#[test]
fn bozuk_ayar_acikca_bildirilir_duzelince_is_alinir() {
    let o = Ortam::yeni(&[("a", 0.0), ("b", 99.0)]);
    let s = o.sunucu();
    let id = kabul(&s, "a", o.arastirma());
    durumda(&s, &id, &["waiting"]);
    s.post(&format!("/api/gorev/{id}/iptal"), json!({}));
    let ayar = std::fs::read_to_string(o.yol("ev/config.json")).unwrap();
    std::fs::write(o.yol("ev/config.json"), "{").unwrap();
    let (kod, y) = ver(&s, "a", o.arastirma());
    assert_eq!(kod, 422);
    assert!(y["hata"].as_str().unwrap().contains("Could not read"));
    std::fs::write(o.yol("ev/config.json"), ayar).unwrap();
    assert_eq!(ver(&s, "a", o.arastirma()).0, 200);
}
