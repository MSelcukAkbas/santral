use crate::ayar::{self, Ayar};
use crate::depo::{AlmaSonucu, BitirmeSonucu, Depo, Oturum, Teslim, YeniMesaj};
use crate::gorev::Gorev;
use crate::hesap::{CagiranHesap, Defter, ayni_mi, kota_notu};
use crate::isci::{self, Isciler};
use crate::{metin, rastgele};
use axum::body::{Body, to_bytes};
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path as Yol, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::time::{Instant, timeout_at};

const BEKLEME_SURESI: Duration = Duration::from_secs(25);
const EN_BUYUK_GOVDE: usize = 2 * 1024 * 1024;
const KAPANMA_SURESI: Duration = Duration::from_secs(10);
const ARAYUZ_PROJESI: &str = "test page";
pub const ANAHTAR_BASLIGI: &str = "x-santral-key";
const ANAHTAR_DOSYASI: &str = "key";

pub struct Ic {
    pub depo: Depo,
    bekleyenler: HashMap<String, String>,
}

pub struct Durum {
    pub ic: Mutex<Ic>,
    pub degisim: watch::Sender<()>,
    pub defter: Defter,
    pub isciler: Isciler,
    pub ev: PathBuf,
    anahtar: String,
    kota_okunuyor: AtomicBool,
    port: u16,
}

pub type Ortak = Arc<Durum>;

pub fn anahtar_oku(ev: &Yol) -> Option<String> {
    let a = std::fs::read_to_string(ev.join(ANAHTAR_DOSYASI)).ok()?;
    Some(a.trim().to_string()).filter(|a| !a.is_empty())
}

fn anahtar_kur(ev: &Yol) -> Result<String, String> {
    if let Some(a) = anahtar_oku(ev) {
        return Ok(a);
    }
    let a = rastgele::onaltilik(64);
    std::fs::write(ev.join(ANAHTAR_DOSYASI), &a)
        .map_err(|e| format!("Could not write the key file: {e}"))?;
    Ok(a)
}

pub fn sayfa_adresi(port: u16, anahtar: &str) -> String {
    format!("http://127.0.0.1:{port}/#{anahtar}")
}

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
    let mut arg = std::env::args_os().skip(2);
    let ev = arg.next().map_or_else(ayar::ev, PathBuf::from);
    let port = match arg.next().and_then(|p| p.into_string().ok()) {
        Some(p) => p.parse().map_err(|_| format!("Invalid port: {p}"))?,
        None => ayar::port()?,
    };
    std::fs::create_dir_all(&ev).map_err(|e| format!("{}: {e}", ev.display()))?;
    let calisma = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    calisma.block_on(async {
        let dinleyici = TcpListener::bind(("127.0.0.1", port))
            .await
            .map_err(|e| format!("Could not listen on 127.0.0.1:{port}: {e}"))?;
        let yol =
            std::env::var_os("SANTRAL_DB").map_or_else(|| ev.join("santral.db"), PathBuf::from);
        let depo = Depo::ac(&yol.to_string_lossy())
            .map_err(|e| format!("Could not open {}: {e}", yol.display()))?;
        let anahtar = anahtar_kur(&ev)?;
        println!(
            "Santral is ready: {}  (data: {})",
            sayfa_adresi(port, &anahtar),
            yol.display()
        );
        sun(dinleyici, depo, ev, anahtar).await
    })
}

pub async fn sun(
    dinleyici: TcpListener,
    depo: Depo,
    ev: PathBuf,
    anahtar: String,
) -> Result<(), String> {
    let port = dinleyici.local_addr().map_err(|e| e.to_string())?.port();
    let durum = Arc::new(Durum {
        ic: Mutex::new(Ic {
            depo,
            bekleyenler: HashMap::new(),
        }),
        degisim: watch::Sender::new(()),
        defter: Defter::ac(&ev),
        isciler: Isciler::default(),
        ev,
        anahtar,
        kota_okunuyor: AtomicBool::new(false),
        port,
    });
    isci::baslat(durum.clone())?;
    let (dur, mut durdu) = watch::channel(false);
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
        .route("/api/onay", post(onayla))
        .route("/api/gorev", post(gorev_ver))
        .route("/api/gorev/{id}", get(gorev_oku))
        .route("/api/gorev/{id}/iptal", post(gorev_iptal))
        .route("/api/surum", get(surum))
        .route("/api/dur", post(move |d| kapan(d, dur)))
        .layer(middleware::from_fn_with_state(durum.clone(), yalniz_yerel))
        .with_state(durum);
    tokio::select! {
        s = axum::serve(dinleyici, uygulama) => s.map_err(|e| e.to_string()),
        _ = durdu.wait_for(|d| *d) => {
            tokio::time::sleep(Duration::from_millis(200)).await;
            Ok(())
        }
    }
}

async fn surum() -> Json<Value> {
    Json(json!({ "surum": env!("CARGO_PKG_VERSION") }))
}

async fn kapan(State(d): State<Ortak>, dur: watch::Sender<bool>) -> Sonuc {
    let _ = tokio::task::spawn_blocking(move || d.isciler.kapat(KAPANMA_SURESI)).await;
    dur.send_replace(true);
    Ok(Json(json!({})))
}

/// NEDEN: gövdesi okunmadan yanıtlanan bağlantıyı Windows koparabiliyor; istemci yanıt yerine bağlantı hatası görür.
async fn govdeyi_oku(istek: Request) -> Request {
    let (bas, govde) = istek.into_parts();
    let govde = to_bytes(govde, EN_BUYUK_GOVDE).await.unwrap_or_default();
    Request::from_parts(bas, Body::from(govde))
}

async fn yalniz_yerel(State(d): State<Ortak>, istek: Request, sonraki: Next) -> Response {
    let istek = govdeyi_oku(istek).await;
    if !yerel_mi(istek.headers(), d.port) {
        return Hata::yeni(
            StatusCode::FORBIDDEN,
            "Only clients on this computer can connect.",
        )
        .into_response();
    }
    let yol = istek.uri().path();
    let korunan = yol.starts_with("/api/") && yol != "/api/surum";
    let anahtar = istek.headers().get(ANAHTAR_BASLIGI);
    if korunan && anahtar.is_none_or(|a| a.as_bytes() != d.anahtar.as_bytes()) {
        return Hata::yeni(
            StatusCode::UNAUTHORIZED,
            "The key is missing or wrong. Open the page with the address that `santral page` prints.",
        )
        .into_response();
    }
    sonraki.run(istek).await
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
        "gorevler": ic.depo.son_gorevler()?,
    })))
}

#[derive(Deserialize)]
struct HesapliIstek {
    #[serde(flatten)]
    oturum: Oturum,
    #[serde(default)]
    hesap: Option<CagiranHesap>,
}

async fn oturum_kaydet(State(d): State<Ortak>, Json(istek): Json<HesapliIstek>) -> Sonuc {
    d.ic.lock().unwrap().depo.oturum_kaydet(&istek.oturum)?;
    kotalari_tazele(&d, istek.hesap);
    Ok(Json(json!({ "proje": istek.oturum.proje })))
}

/// Without a known asker (a heartbeat) no account gets a renewal request, only usage is read.
fn kotalari_tazele(d: &Ortak, cagiran: Option<CagiranHesap>) {
    if d.kota_okunuyor.swap(true, Ordering::SeqCst) {
        return;
    }
    let d = d.clone();
    std::thread::spawn(move || {
        if let Ok(ayar) = Ayar::oku(&d.ev) {
            for h in &ayar.hesaplar {
                match &cagiran {
                    Some(c) if !ayni_mi(h, c) => {
                        d.defter.oku(&ayar, h, &d.ev);
                    }
                    c => d.defter.yalniz_sorgula(&ayar, h, &d.ev, c.is_none()),
                }
            }
        }
        d.kota_okunuyor.store(false, Ordering::SeqCst);
    });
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
    kotalari_tazele(&d, None);
    let ic = d.ic.lock().unwrap();
    let o = ic.depo.surecteki_guncel_oturum(o)?;
    ic.depo.nabiz(&o.oturum)?;
    Ok(Json(json!({})))
}

fn teslim_govdesi(t: Option<&Teslim>) -> Value {
    let Some(t) = t else {
        return json!({ "durum": "bos" });
    };
    let (ad, icerik) = match t {
        Teslim::Sonuc(m) | Teslim::Mesaj(m) => ("mesaj", json!(m)),
        Teslim::Bildirim(b) => ("bildirim", json!(b)),
    };
    json!({ "durum": "mesaj", ad: icerik, "metin": metin::teslim(t), "onay": t.onay_kodu() })
}

async fn teslim(State(d): State<Ortak>, Json(istek): Json<HesapliIstek>) -> Sonuc {
    let teslim = {
        let mut ic = d.ic.lock().unwrap();
        ic.depo.oturum_kaydet(&istek.oturum)?;
        ic.depo.siradakini_teslim_et(&istek.oturum)?
    };
    let mut govde = teslim_govdesi(teslim.as_ref());
    if let Some(hesap) = &istek.hesap {
        let not = Ayar::oku(&d.ev)
            .ok()
            .and_then(|a| kota_notu(&a, &d.defter, hesap));
        govde["kota"] = json!(not);
        kotalari_tazele(&d, istek.hesap);
    }
    Ok(Json(govde))
}

#[derive(Deserialize)]
struct OnayIstegi {
    oturum: String,
    onay: String,
}

async fn onayla(State(d): State<Ortak>, Json(istek): Json<OnayIstegi>) -> Sonuc {
    let oldu =
        d.ic.lock()
            .unwrap()
            .depo
            .teslimi_onayla(&istek.oturum, &istek.onay)?;
    Ok(Json(json!({ "onaylandi": oldu })))
}

#[derive(Deserialize)]
struct GorevIstegi {
    oturum: Oturum,
    hesap: CagiranHesap,
    gorev: Gorev,
}

async fn gorev_ver(State(d): State<Ortak>, Json(istek): Json<GorevIstegi>) -> Sonuc {
    let k = isci::olustur(&d, istek.oturum, istek.hesap, istek.gorev)
        .map_err(|e| Hata::yeni(StatusCode::UNPROCESSABLE_ENTITY, e))?;
    Ok(Json(json!({ "id": k.id })))
}

async fn gorev_oku(State(d): State<Ortak>, Path(id): Path<String>) -> Sonuc {
    let k = d.ic.lock().unwrap().depo.gorev(&id)?;
    k.map(|k| Json(json!(k)))
        .ok_or_else(|| Hata::yeni(StatusCode::NOT_FOUND, format!("There is no job {id}.")))
}

async fn gorev_iptal(State(d): State<Ortak>, Path(id): Path<String>) -> Sonuc {
    let ne = isci::iptal(&d, &id).map_err(|e| Hata::yeni(StatusCode::CONFLICT, e))?;
    d.degisim.send_replace(());
    Ok(Json(json!({ "sonuc": format!("Job {id} {ne}.") })))
}

#[derive(Deserialize)]
struct BekleIstegi {
    #[serde(flatten)]
    oturum: Oturum,
    jeton: String,
    ilk: bool,
}

enum Yoklama {
    Teslim(Box<Teslim>),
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
            Some(t) => Yoklama::Teslim(Box::new(t)),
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
            Yoklama::Teslim(t) => return Ok(Json(teslim_govdesi(Some(&t)))),
            Yoklama::Devredildi => return Ok(Json(json!({ "durum": "devredildi" }))),
            Yoklama::Bos => {}
        }
        if timeout_at(son, degisim.changed()).await.is_err() {
            return Ok(Json(teslim_govdesi(None)));
        }
    }
}
