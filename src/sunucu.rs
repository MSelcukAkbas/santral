use crate::depo::{AlmaSonucu, BitirmeSonucu, Depo, Mesaj, Oturum, YeniMesaj};
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::time::{Instant, timeout_at};

pub const VARSAYILAN_PORT: u16 = 4717;
const BEKLEME_SURESI: Duration = Duration::from_secs(25);
const ARAYUZ_PROJESI: &str = "test page";

struct Ic {
    depo: Depo,
    bekleyenler: HashMap<String, String>,
}

struct Durum {
    ic: Mutex<Ic>,
    degisim: watch::Sender<()>,
    port: u16,
}

type Ortak = Arc<Durum>;

struct Hata(StatusCode, Value);

impl Hata {
    fn yeni(kod: StatusCode, metin: impl Into<String>) -> Self {
        Self(kod, json!({ "hata": metin.into() }))
    }
}

impl From<rusqlite::Error> for Hata {
    fn from(e: rusqlite::Error) -> Self {
        Self::yeni(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Database error: {e}"),
        )
    }
}

impl IntoResponse for Hata {
    fn into_response(self) -> Response {
        (self.0, Json(self.1)).into_response()
    }
}

type Sonuc = Result<Json<Value>, Hata>;

pub fn calistir() -> Result<(), String> {
    let port = match std::env::var("SANTRAL_PORT") {
        Ok(p) => p
            .parse()
            .map_err(|_| format!("Invalid SANTRAL_PORT: {p}"))?,
        Err(_) => VARSAYILAN_PORT,
    };
    let yol = std::env::var("SANTRAL_DB").unwrap_or_else(|_| "santral.db".into());
    let depo = Depo::ac(&yol).map_err(|e| format!("Could not open {yol}: {e}"))?;
    let calisma = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    calisma.block_on(async {
        let dinleyici = TcpListener::bind(("127.0.0.1", port))
            .await
            .map_err(|e| format!("Could not listen on 127.0.0.1:{port}: {e}"))?;
        println!("Santral is ready: http://127.0.0.1:{port}  (data: {yol})");
        sun(dinleyici, depo).await.map_err(|e| e.to_string())
    })
}

pub async fn sun(dinleyici: TcpListener, depo: Depo) -> std::io::Result<()> {
    let durum = Arc::new(Durum {
        ic: Mutex::new(Ic {
            depo,
            bekleyenler: HashMap::new(),
        }),
        degisim: watch::Sender::new(()),
        port: dinleyici.local_addr()?.port(),
    });
    let uygulama = Router::new()
        .route("/", get(|| async { Html(include_str!("ui/index.html")) }))
        .route(
            "/tokens.css",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
                    include_str!("ui/tokens.css"),
                )
            }),
        )
        .route(
            "/favicon.svg",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "image/svg+xml")],
                    include_str!("ui/favicon.svg"),
                )
            }),
        )
        .route("/api/durum", get(durum_ver))
        .route("/api/liste", get(listele))
        .route("/api/oturum", post(oturum_kaydet))
        .route("/api/ayril", post(ayril))
        .route("/api/mesaj", post(mesaj_gonder))
        .route("/api/mesaj/{id}/al", post(mesaj_al))
        .route("/api/mesaj/{id}/bitir", post(mesaj_bitir))
        .route("/api/mesaj/{id}/birak", post(kilidi_birak))
        .route("/api/nabiz", post(nabiz))
        .route("/api/teslim", post(teslim))
        .route("/api/bekle", post(bekle))
        .layer(middleware::from_fn_with_state(durum.clone(), yalniz_yerel))
        .with_state(durum);
    axum::serve(dinleyici, uygulama).await
}

async fn yalniz_yerel(State(d): State<Ortak>, istek: Request, sonraki: Next) -> Response {
    if yerel_mi(istek.headers(), d.port) {
        sonraki.run(istek).await
    } else {
        Hata::yeni(
            StatusCode::FORBIDDEN,
            "Only clients on this computer can connect.",
        )
        .into_response()
    }
}

fn yerel_mi(basliklar: &HeaderMap, port: u16) -> bool {
    let adresler = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    let oku = |ad| basliklar.get(ad).map(|v| v.to_str().unwrap_or_default());
    let host_yerel = oku(header::HOST).is_some_and(|h| adresler.iter().any(|a| a == h));
    let kaynak_yerel = oku(header::ORIGIN).is_none_or(|k| {
        k.strip_prefix("http://")
            .is_some_and(|k| adresler.iter().any(|a| a == k))
    });
    host_yerel && kaynak_yerel
}

async fn durum_ver(State(d): State<Ortak>) -> Sonuc {
    let ic = d.ic.lock().unwrap();
    Ok(Json(json!({
        "projeler": ic.depo.projeler()?,
        "oturumlar": ic.depo.oturumlar()?,
        "mesajlar": ic.depo.mesajlar()?,
    })))
}

async fn oturum_kaydet(State(d): State<Ortak>, Json(o): Json<Oturum>) -> Sonuc {
    d.ic.lock().unwrap().depo.oturum_kaydet(&o)?;
    Ok(Json(json!({ "proje": o.proje })))
}

async fn ayril(State(d): State<Ortak>, Json(o): Json<Oturum>) -> Sonuc {
    {
        let mut ic = d.ic.lock().unwrap();
        ic.bekleyenler.remove(&o.oturum);
        ic.depo.oturum_kapat(&o.oturum)?;
    }
    d.degisim.send_replace(());
    Ok(Json(json!({})))
}

#[derive(Deserialize)]
struct GonderIstegi {
    #[serde(flatten)]
    mesaj: YeniMesaj,
    gonderen: Option<Oturum>,
}

fn alan_duzelt(ad: &str, deger: &mut String, sinir: usize) -> Result<(), Hata> {
    *deger = deger.trim().to_string();
    let uzunluk = deger.chars().count();
    if uzunluk == 0 {
        return Err(Hata::yeni(
            StatusCode::UNPROCESSABLE_ENTITY,
            format!("{ad} cannot be empty."),
        ));
    }
    if uzunluk > sinir {
        return Err(Hata::yeni(
            StatusCode::UNPROCESSABLE_ENTITY,
            format!("{ad} can have at most {sinir} characters, got {uzunluk}."),
        ));
    }
    Ok(())
}

async fn mesaj_gonder(State(d): State<Ortak>, Json(mut istek): Json<GonderIstegi>) -> Sonuc {
    let m = &mut istek.mesaj;
    m.hedef_proje = m.hedef_proje.trim().to_lowercase();
    alan_duzelt("Title", &mut m.baslik, 200)?;
    alan_duzelt("Request", &mut m.istenen, 4000)?;
    alan_duzelt("Done when", &mut m.bitti_olcutu, 1000)?;

    let id = {
        let ic = d.ic.lock().unwrap();
        let gonderen = istek
            .gonderen
            .map(|o| ic.depo.surecteki_guncel_oturum(o))
            .transpose()?;
        if let Some(o) = &gonderen {
            ic.depo.oturum_kaydet(o)?;
        }
        let bilinen = ic.depo.projeler()?;
        if !bilinen.contains(&m.hedef_proje) {
            return Err(Hata(
                StatusCode::NOT_FOUND,
                json!({ "hata": format!("Unknown project \"{}\". Known projects: {}", m.hedef_proje, bilinen.join(", ")) }),
            ));
        }
        let (proje, oturum) = match &gonderen {
            Some(o) => (o.proje.as_str(), Some(o.oturum.as_str())),
            None => (ARAYUZ_PROJESI, None),
        };
        ic.depo.mesaj_ekle(m, proje, oturum)?
    };
    d.degisim.send_replace(());
    Ok(Json(json!({ "id": id, "hedef_proje": m.hedef_proje })))
}

#[derive(Deserialize)]
struct ProjeSorgusu {
    proje: String,
}

async fn listele(State(d): State<Ortak>, Query(s): Query<ProjeSorgusu>) -> Sonuc {
    let ic = d.ic.lock().unwrap();
    Ok(Json(json!({
        "projeler": ic.depo.projeler()?,
        "mesajlar": ic.depo.acik_mesajlar(&s.proje)?,
    })))
}

async fn mesaj_al(State(d): State<Ortak>, Path(id): Path<i64>, Json(o): Json<Oturum>) -> Sonuc {
    let ic = d.ic.lock().unwrap();
    let o = ic.depo.surecteki_guncel_oturum(o)?;
    ic.depo.oturum_kaydet(&o)?;
    match ic.depo.al(id, &o)? {
        AlmaSonucu::Alindi(m) => Ok(Json(json!({ "sonuc": "alindi", "mesaj": m }))),
        AlmaSonucu::Alinmis(m) => Err(Hata(
            StatusCode::CONFLICT,
            json!({ "sonuc": "alinmis", "alan_oturum": m.alan_oturum, "hata": format!("Message #{id} is already claimed: another session is working on it.") }),
        )),
        AlmaSonucu::BaskaProjenin(m) => Err(Hata::yeni(
            StatusCode::FORBIDDEN,
            format!(
                "Message #{id} belongs to project \"{}\"; this session is in project \"{}\".",
                m.icerik.hedef_proje, o.proje
            ),
        )),
        AlmaSonucu::Yok => Err(Hata::yeni(
            StatusCode::NOT_FOUND,
            format!("Message #{id} was not found."),
        )),
    }
}

#[derive(Deserialize)]
struct BitirmeIstegi {
    #[serde(flatten)]
    oturum: Oturum,
    sonuc: String,
}

async fn mesaj_bitir(
    State(d): State<Ortak>,
    Path(id): Path<i64>,
    Json(mut istek): Json<BitirmeIstegi>,
) -> Sonuc {
    alan_duzelt("Result", &mut istek.sonuc, 4000)?;
    let bitirme = {
        let ic = d.ic.lock().unwrap();
        let o = ic.depo.surecteki_guncel_oturum(istek.oturum)?;
        ic.depo.oturum_kaydet(&o)?;
        ic.depo.bitir(id, &o, &istek.sonuc)?
    };
    match bitirme {
        BitirmeSonucu::Bitti => {
            d.degisim.send_replace(());
            Ok(Json(json!({ "id": id })))
        }
        BitirmeSonucu::ZatenBitmis => Err(Hata::yeni(
            StatusCode::CONFLICT,
            format!("Message #{id} is already finished."),
        )),
        BitirmeSonucu::SendeDegil => Err(Hata::yeni(
            StatusCode::CONFLICT,
            format!(
                "Message #{id} is not claimed by this session; only the session that claimed it can finish it."
            ),
        )),
        BitirmeSonucu::Yok => Err(Hata::yeni(
            StatusCode::NOT_FOUND,
            format!("Message #{id} was not found."),
        )),
    }
}

async fn kilidi_birak(State(d): State<Ortak>, Path(id): Path<i64>) -> Sonuc {
    if !d.ic.lock().unwrap().depo.kilidi_birak(id)? {
        return Err(Hata::yeni(
            StatusCode::CONFLICT,
            format!("Message #{id} is not locked or is already finished."),
        ));
    }
    d.degisim.send_replace(());
    Ok(Json(json!({ "id": id })))
}

async fn nabiz(State(d): State<Ortak>, Json(o): Json<Oturum>) -> Sonuc {
    let ic = d.ic.lock().unwrap();
    let o = ic.depo.surecteki_guncel_oturum(o)?;
    ic.depo.nabiz(&o.oturum)?;
    Ok(Json(json!({})))
}

async fn teslim(State(d): State<Ortak>, Json(o): Json<Oturum>) -> Sonuc {
    let mut ic = d.ic.lock().unwrap();
    ic.depo.oturum_kaydet(&o)?;
    let mesaj = ic.depo.siradakini_teslim_et(&o)?;
    Ok(Json(json!({ "mesaj": mesaj })))
}

#[derive(Deserialize)]
struct BekleIstegi {
    #[serde(flatten)]
    oturum: Oturum,
    jeton: String,
    ilk: bool,
}

enum Yoklama {
    Mesaj(Box<Mesaj>),
    Devredildi,
    Bos,
}

impl Durum {
    fn yokla(&self, istek: &BekleIstegi) -> rusqlite::Result<Yoklama> {
        let mut ic = self.ic.lock().unwrap();
        if ic.bekleyenler.get(&istek.oturum.oturum) != Some(&istek.jeton) {
            return Ok(Yoklama::Devredildi);
        }
        Ok(match ic.depo.siradakini_teslim_et(&istek.oturum)? {
            Some(m) => Yoklama::Mesaj(Box::new(m)),
            None => Yoklama::Bos,
        })
    }
}

async fn bekle(State(d): State<Ortak>, Json(istek): Json<BekleIstegi>) -> Sonuc {
    let mut degisim = d.degisim.subscribe();
    {
        let mut ic = d.ic.lock().unwrap();
        let anahtar = istek.oturum.oturum.clone();
        if istek.ilk {
            ic.bekleyenler.insert(anahtar, istek.jeton.clone());
        } else {
            ic.bekleyenler
                .entry(anahtar)
                .or_insert_with(|| istek.jeton.clone());
        }
        ic.depo.oturum_kaydet(&istek.oturum)?;
    }
    d.degisim.send_replace(());
    let son = Instant::now() + BEKLEME_SURESI;
    loop {
        degisim.borrow_and_update();
        match d.yokla(&istek)? {
            Yoklama::Mesaj(m) => return Ok(Json(json!({ "durum": "mesaj", "mesaj": m }))),
            Yoklama::Devredildi => return Ok(Json(json!({ "durum": "devredildi" }))),
            Yoklama::Bos => {}
        }
        if timeout_at(son, degisim.changed()).await.is_err() {
            return Ok(Json(json!({ "durum": "bos" })));
        }
    }
}
