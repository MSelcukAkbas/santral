use crate::ayar::{self, Ayar, Hesap};
use crate::cikti::{self, Engel};
use crate::depo::Oturum;
use crate::git::{self, git};
use crate::gorev::{self, Gorev, Rol};
use crate::gorev_depo::{GorevDurumu, GorevKaydi};
use crate::hesap::{self, Aday, CagiranHesap, Secim, isci_hesaplari};
use crate::sunucu::Ortak;
use crate::surec::{self, Bitis};
use crate::zaman::{DAKIKA, simdi};
use crate::{koruma, metin};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

const TUR: Duration = Duration::from_secs(5);
const BEKLEME_ARASI_MS: i64 = 5 * DAKIKA;
const DOGRULAMA_SURESI: Duration = Duration::from_secs(600);
const EN_COK_GIRIS_DEVRI: i64 = 5;
const EN_COK_KESINTI: i64 = 3;
const DEVAM: &str = "You were interrupted. Continue from where you stopped and finish the task.";

const CALIS: u8 = 0;
const IPTAL: u8 = 1;
const KAPAN: u8 = 2;

#[derive(Default)]
pub struct Isciler {
    bayraklar: Mutex<HashMap<String, Arc<AtomicU8>>>,
    uyar: Mutex<bool>,
    uyari: Condvar,
    kapaniyor: std::sync::atomic::AtomicBool,
}

impl Isciler {
    pub fn uyandir(&self) {
        *self.uyar.lock().unwrap() = true;
        self.uyari.notify_all();
    }

    fn bekle(&self) {
        let (mut uyar, _) = self
            .uyari
            .wait_timeout_while(self.uyar.lock().unwrap(), TUR, |u| !*u)
            .unwrap();
        *uyar = false;
    }

    fn kapaniyor(&self) -> bool {
        self.kapaniyor.load(Ordering::SeqCst)
    }

    pub fn kapat(&self, sure: Duration) {
        self.kapaniyor.store(true, Ordering::SeqCst);
        for b in self.bayraklar.lock().unwrap().values() {
            let _ = b.compare_exchange(CALIS, KAPAN, Ordering::SeqCst, Ordering::SeqCst);
        }
        self.uyandir();
        let son = Instant::now() + sure;
        while !self.bayraklar.lock().unwrap().is_empty() && Instant::now() < son {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

fn duz_yol(yol: &str) -> String {
    yol.replace('\\', "/").trim_end_matches('/').to_string()
}

fn ayni_yol(a: &str, b: &str) -> bool {
    duz_yol(a).eq_ignore_ascii_case(&duz_yol(b))
}

fn vt(e: rusqlite::Error) -> String {
    format!("Database error: {e}")
}

pub fn olustur(
    d: &Ortak,
    veren: Oturum,
    hesap: CagiranHesap,
    istek: Gorev,
) -> Result<GorevKaydi, String> {
    let ayar = Ayar::oku(&d.ev)?;
    if ayar.hesaplar.is_empty() {
        return Err(format!(
            "No worker accounts are set up. {}",
            ayar::ornek(&d.ev)
        ));
    }
    if isci_hesaplari(&ayar, &hesap).is_empty() {
        return Err(format!(
            "The only worker account is the one this session runs on, and Santral never spends the asker's own quota. {}",
            ayar::ornek(&d.ev)
        ));
    }
    let ic = d.ic.lock().unwrap();
    let veren = ic.depo.surecteki_guncel_oturum(veren).map_err(vt)?;
    let bitmis = |id: &str| -> Result<(GorevKaydi, Value), String> {
        let k = ic.depo.gorev(id).map_err(vt)?;
        let k = k.ok_or_else(|| format!("There is no job {id}."))?;
        let sonuc = k
            .sonuc
            .clone()
            .ok_or_else(|| format!("Job {id} is not finished yet."))?;
        Ok((k, sonuc))
    };
    let mut kayit = match (&istek.onceki, &istek.devam) {
        (Some(_), Some(_)) => return Err("after and resume cannot be used together.".into()),
        (Some(id), None) => {
            let (onceki, sonuc) = bitmis(id)?;
            if sonuc["accepted"] != true {
                return Err(format!(
                    "Job {id} was not accepted; continue it with resume and an instruction."
                ));
            }
            GorevKaydi::yeni(istek.clone().devral(&onceki.istek, &sonuc), &veren, hesap)
        }
        (None, Some(id)) => devam_kaydi(&istek, bitmis(id)?.0, &veren, hesap)?,
        (None, None) => GorevKaydi::yeni(istek.clone(), &veren, hesap),
    };
    if istek.devam.is_none() && istek.talimat.is_some() {
        return Err("instruction can only be used with resume.".into());
    }
    let g = &mut kayit.istek;
    (g.onceki, g.devam, g.talimat) = (None, None, None);
    g.proje = g.proje.as_deref().map(duz_yol);
    g.girdiler.worktree = g.girdiler.worktree.as_deref().map(duz_yol);
    let mut sorunlar = g.denetle();
    if sorunlar.is_empty() {
        sorunlar = klasorleri_denetle(g);
    }
    if sorunlar.is_empty() {
        sorunlar = commitleri_coz(g);
    }
    if !sorunlar.is_empty() {
        return Err(format!(
            "The task was not accepted:\n- {}",
            sorunlar.join("\n- ")
        ));
    }
    for suren in ic.depo.suren_gorevler().map_err(vt)? {
        let hedef = kayit.worktree.as_ref().or(g_worktree(&kayit));
        let mesgul = suren.worktree.as_ref().or(g_worktree(&suren));
        let ayni_klasor = matches!((hedef, mesgul), (Some(a), Some(b)) if ayni_yol(a, b));
        let ayni_oturum =
            kayit.claude_oturum.is_some() && kayit.claude_oturum == suren.claude_oturum;
        if ayni_klasor || ayni_oturum {
            return Err(format!(
                "Job {} is still working in that worktree or session.",
                suren.id
            ));
        }
    }
    ic.depo.gorev_ekle(&kayit).map_err(vt)?;
    drop(ic);
    d.isciler.uyandir();
    Ok(kayit)
}

fn g_worktree(k: &GorevKaydi) -> Option<&String> {
    k.istek.girdiler.worktree.as_ref()
}

fn devam_kaydi(
    istek: &Gorev,
    onceki: GorevKaydi,
    veren: &Oturum,
    hesap: CagiranHesap,
) -> Result<GorevKaydi, String> {
    if istek.rol != onceki.istek.rol {
        return Err(format!(
            "Job {} is a {} job; resume needs the same role.",
            onceki.id,
            onceki.istek.rol.ad()
        ));
    }
    let talimat = istek
        .talimat
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .ok_or("resume needs an instruction.")?;
    if onceki.claude_oturum.is_none() {
        return Err(format!(
            "Job {} never started a worker session, so it cannot be resumed.",
            onceki.id
        ));
    }
    let mut g = onceki.istek;
    if !istek.kabul.is_empty() {
        g.kabul.clone_from(&istek.kabul);
    }
    if !istek.kapsam.dokun.is_empty() {
        g.kapsam = istek.kapsam.clone();
    }
    if istek.dogrulama.is_some() {
        g.dogrulama.clone_from(&istek.dogrulama);
    }
    if istek.efor.is_some() {
        g.efor = istek.efor;
    }
    Ok(GorevKaydi {
        claude_oturum: onceki.claude_oturum,
        oturum_hesabi: onceki.oturum_hesabi,
        worktree: onceki.worktree,
        taban: onceki.taban,
        gecmis: onceki.gecmis,
        talimat: Some(talimat.to_string()),
        ..GorevKaydi::yeni(g, veren, hesap)
    })
}

fn klasorleri_denetle(g: &Gorev) -> Vec<String> {
    let mut h = Vec::new();
    if !g.proje().is_dir() {
        h.push("project: the folder does not exist".into());
    } else if g.rol != Rol::Researcher && !g.proje().join(".git").exists() {
        h.push(
            "project: not the root of a Git repository (only a researcher works without one)"
                .into(),
        );
    }
    if let Some(w) = &g.girdiler.worktree
        && !Path::new(w).is_dir()
    {
        h.push("inputs.worktree: the folder does not exist".into());
    }
    h
}

/// NEDEN: HEAD ya da dal adı işçi commit attıkça başka yeri gösterir; zincirin sonraki adımı yanlış farkı incelerdi.
fn commitleri_coz(g: &mut Gorev) -> Vec<String> {
    let klasor = g
        .girdiler
        .worktree
        .as_deref()
        .map_or_else(|| g.proje().to_path_buf(), PathBuf::from);
    let mut h = Vec::new();
    for (ad, deger) in [
        ("base_commit", &mut g.girdiler.taban),
        ("test_commit", &mut g.girdiler.test_commit),
    ] {
        if let Some(d) = deger {
            match git::commit_coz(&klasor, d) {
                Ok(c) => *d = c,
                Err(_) => h.push(format!("inputs.{ad}: there is no such commit: {d}")),
            }
        }
    }
    h
}

pub fn iptal(d: &Ortak, id: &str) -> Result<&'static str, String> {
    let mut ic = d.ic.lock().unwrap();
    let k = ic.depo.gorev(id).map_err(vt)?;
    let k = k.ok_or_else(|| format!("There is no job {id}."))?;
    if !k.durum.suruyor() {
        return Err(format!("Job {id} is already finished ({}).", k.durum.ad()));
    }
    if let Some(b) = d.isciler.bayraklar.lock().unwrap().get(id) {
        b.store(IPTAL, Ordering::SeqCst);
        return Ok("is being stopped");
    }
    let sonuc = sonuc_govdesi(&k, GorevDurumu::Cancelled, json!({"accepted": false}));
    ic.depo
        .gorev_bitir(&k, GorevDurumu::Cancelled, "cancelled", &sonuc, None, None)
        .map_err(vt)?;
    Ok("was cancelled before it started")
}

pub fn baslat(d: Ortak) -> Result<(), String> {
    toparla(&d)?;
    std::thread::spawn(move || {
        while !d.isciler.kapaniyor() {
            if let Err(e) = tur(&d) {
                eprintln!("scheduler: {e}");
            }
            d.isciler.bekle();
        }
    });
    Ok(())
}

/// Jobs that ran when the server stopped are queued again; their worker sessions are continued, not restarted.
fn toparla(d: &Ortak) -> Result<(), String> {
    let mut ic = d.ic.lock().unwrap();
    for k in ic.depo.suren_gorevler().map_err(vt)? {
        if !k.durum.calisiyor() {
            continue;
        }
        if k.kesinti >= EN_COK_KESINTI {
            let hata = "the server stopped too many times while this job ran";
            let sonuc = sonuc_govdesi(
                &k,
                GorevDurumu::Failed,
                json!({"accepted": false, "error": hata}),
            );
            let bildirim = metin::gorev_bitti(&k, &sonuc);
            ic.depo
                .gorev_bitir(&k, GorevDurumu::Failed, hata, &sonuc, None, Some(&bildirim))
                .map_err(vt)?;
            continue;
        }
        ic.depo
            .gorev_yaz(&k.id, &[("kesinti", &(k.kesinti + 1))])
            .and_then(|()| {
                ic.depo.gorev_durumu(
                    &k.id,
                    GorevDurumu::Queued,
                    "the server restarted; the job continues",
                )
            })
            .map_err(vt)?;
    }
    Ok(())
}

fn tur(d: &Ortak) -> Result<(), String> {
    let bekleyenler: Vec<GorevKaydi> = {
        let ic = d.ic.lock().unwrap();
        ic.depo
            .suren_gorevler()
            .map_err(vt)?
            .into_iter()
            .filter(|k| !k.durum.calisiyor() && k.sonraki_deneme <= simdi())
            .collect()
    };
    if bekleyenler.is_empty() {
        return Ok(());
    }
    let ayar = match Ayar::oku(&d.ev) {
        Ok(a) => a,
        Err(e) => {
            let ic = d.ic.lock().unwrap();
            for k in &bekleyenler {
                ic.depo.gorev_durumu(&k.id, k.durum, &e).map_err(vt)?;
            }
            return Err(e);
        }
    };
    for k in bekleyenler {
        if d.isciler.kapaniyor() {
            break;
        }
        planla(d, &ayar, &k)?;
    }
    Ok(())
}

fn planla(d: &Ortak, ayar: &Ayar, k: &GorevKaydi) -> Result<(), String> {
    let hesaplar: Vec<(&Hesap, hesap::Doluluk)> = isci_hesaplari(ayar, &k.veren_hesap)
        .into_iter()
        .map(|h| (h, d.defter.oku(ayar, h, &d.ev)))
        .collect();
    let ic = d.ic.lock().unwrap();
    let guncel = ic.depo.gorev(&k.id).map_err(vt)?;
    if !guncel.is_some_and(|g| g.durum.suruyor() && !g.durum.calisiyor()) {
        return Ok(());
    }
    let yukler = ic.depo.hesap_yukleri().map_err(vt)?;
    let adaylar: Vec<Aday> = hesaplar
        .into_iter()
        .map(|(h, doluluk)| Aday {
            ad: h.ad.clone(),
            doluluk,
            yuk: yukler.get(&h.ad).copied().unwrap_or(0),
        })
        .collect();
    match hesap::sec(&adaylar, k.oturum_hesabi.as_deref(), ayar.hesap_basina) {
        Secim::Hesap { ad, neden } => {
            ic.depo
                .gorev_yaz(&k.id, &[("hesap", &ad), ("sonraki_deneme", &0)])
                .and_then(|()| {
                    ic.depo.gorev_durumu(
                        &k.id,
                        GorevDurumu::Running,
                        &format!("on account {ad}: {neden}"),
                    )
                })
                .map_err(vt)?;
            let bayrak = Arc::new(AtomicU8::new(CALIS));
            d.isciler
                .bayraklar
                .lock()
                .unwrap()
                .insert(k.id.clone(), bayrak.clone());
            drop(ic);
            let (d, id, ayar) = (d.clone(), k.id.clone(), ayar.clone());
            std::thread::spawn(move || yurut(&d, &ayar, &id, &bayrak));
        }
        Secim::Dolu => ic
            .depo
            .gorev_durumu(
                &k.id,
                GorevDurumu::Queued,
                "every worker account is busy; it starts when one is free",
            )
            .map_err(vt)?,
        Secim::Bekle { neden, sifirlama } => {
            let en_gec = simdi() + BEKLEME_ARASI_MS;
            let sonraki = sifirlama.map_or(en_gec, |s| s.clamp(simdi() + 1000, en_gec));
            ic.depo
                .gorev_yaz(&k.id, &[("sonraki_deneme", &sonraki)])
                .and_then(|()| {
                    ic.depo.gorev_durumu(
                        &k.id,
                        GorevDurumu::Waiting,
                        "no worker account can take it now",
                    )
                })
                .map_err(vt)?;
            if !k.bekleme_bildirildi {
                ic.depo
                    .gorev_yaz(&k.id, &[("bekleme_bildirildi", &true)])
                    .and_then(|()| ic.depo.bildirim_ekle(k, &metin::gorev_bekliyor(k, &neden)))
                    .map_err(vt)?;
                drop(ic);
                d.degisim.send_replace(());
            }
        }
    }
    Ok(())
}

enum Son {
    Bitti(GorevDurumu, Value),
    Siraya { olay: String, devir: bool },
    Kapandi,
}

fn yurut(d: &Ortak, ayar: &Ayar, id: &str, bayrak: &AtomicU8) {
    let sonuc = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        kaydi_oku(d, id).and_then(|k| calistir(d, ayar, k, bayrak))
    }))
    .unwrap_or_else(|_| Err("internal error while running the job".into()));
    let son = sonuc.unwrap_or_else(|e| {
        Son::Bitti(GorevDurumu::Failed, json!({"accepted": false, "error": e}))
    });
    let mut bekleme = Duration::from_secs(1);
    while let Err(e) = kapanis(d, id, &son) {
        eprintln!("job {id}: {e}");
        if d.isciler.kapaniyor() {
            d.isciler.bayraklar.lock().unwrap().remove(id);
            break;
        }
        std::thread::sleep(bekleme);
        bekleme = (bekleme * 2).min(Duration::from_secs(60));
    }
    d.isciler.uyandir();
    d.degisim.send_replace(());
}

fn kaydi_oku(d: &Ortak, id: &str) -> Result<GorevKaydi, String> {
    let k = d.ic.lock().unwrap().depo.gorev(id).map_err(vt)?;
    k.ok_or_else(|| format!("There is no job {id}."))
}

fn kapanis(d: &Ortak, id: &str, son: &Son) -> Result<(), String> {
    let mut ic = d.ic.lock().unwrap();
    let bayrak = d.isciler.bayraklar.lock().unwrap().get(id).cloned();
    let iptal = bayrak.is_some_and(|b| b.load(Ordering::SeqCst) == IPTAL);
    let iptal_sonu = Son::Bitti(GorevDurumu::Cancelled, json!({"accepted": false}));
    let son = match son {
        Son::Siraya { .. } if iptal => &iptal_sonu,
        son => son,
    };
    let k = ic
        .depo
        .gorev(id)
        .map_err(vt)?
        .ok_or_else(|| format!("There is no job {id}."))?;
    let yazildi = match son {
        Son::Kapandi => ic
            .depo
            .gorev_durumu(
                id,
                GorevDurumu::Queued,
                "the server was stopped; the job continues",
            )
            .map_err(vt),
        Son::Siraya { olay, devir } => ic
            .depo
            .gorev_yaz(id, &[("devir", &(k.devir + i64::from(*devir)))])
            .and_then(|()| ic.depo.gorev_durumu(id, GorevDurumu::Queued, olay))
            .map_err(vt),
        Son::Bitti(durum, ek) => {
            let sonuc = sonuc_govdesi(&k, *durum, ek.clone());
            let olay = sonuc["error"].as_str().unwrap_or("finished").to_string();
            let sonraki = (sonuc["accepted"] == true)
                .then(|| k.istek.sonraki(&sonuc))
                .flatten()
                .map(|g| sonraki_kayit(&k, g, &sonuc));
            let bildirim = sonraki.is_none().then(|| metin::gorev_bitti(&k, &sonuc));
            ic.depo
                .gorev_bitir(
                    &k,
                    *durum,
                    &olay,
                    &sonuc,
                    sonraki.as_ref(),
                    bildirim.as_deref(),
                )
                .map_err(vt)
        }
    };
    if yazildi.is_ok() {
        d.isciler.bayraklar.lock().unwrap().remove(id);
    }
    yazildi
}

fn sonraki_kayit(k: &GorevKaydi, g: Gorev, sonuc: &Value) -> GorevKaydi {
    let veren = Oturum {
        oturum: k.veren_oturum.clone(),
        proje: k.veren_proje.clone(),
        klasor: String::new(),
        surec: None,
    };
    GorevKaydi {
        gecmis: sonuc["chain_history"]
            .as_array()
            .cloned()
            .unwrap_or_default(),
        ..GorevKaydi::yeni(g, &veren, k.veren_hesap.clone())
    }
}

fn sonuc_govdesi(k: &GorevKaydi, durum: GorevDurumu, ek: Value) -> Value {
    let mut s = json!({
        "job": k.id,
        "role": k.istek.rol.ad(),
        "status": durum.ad(),
        "account": k.hesap,
        "seconds": k.calisma_ms / 1000,
        "cost_usd": k.maliyet,
        "worktree": k.worktree,
        "base_commit": k.taban,
    });
    let nesne = s.as_object_mut().unwrap();
    if let Value::Object(ek) = ek {
        nesne.extend(ek);
    }
    if !k.gecmis.is_empty() || !k.istek.zincir.is_empty() {
        let mut gecmis = k.gecmis.clone();
        gecmis.push(json!({
            "job": k.id, "role": k.istek.rol.ad(), "status": durum.ad(),
            "accepted": nesne.get("accepted"), "cost_usd": k.maliyet
        }));
        nesne.insert("chain_history".into(), json!(gecmis));
        let kalan: Vec<&str> = k.istek.zincir.iter().map(|a| a.rol.ad()).collect();
        nesne.insert("chain_left".into(), json!(kalan));
    }
    nesne.retain(|_, v| !v.is_null());
    s
}

struct Yer {
    klasor: PathBuf,
    taban: String,
}

fn yaz(
    d: &Ortak,
    id: &str,
    alanlar: &[(&'static str, &dyn rusqlite::ToSql)],
) -> Result<(), String> {
    d.ic.lock().unwrap().depo.gorev_yaz(id, alanlar).map_err(vt)
}

fn hazirla(d: &Ortak, ayar: &Ayar, k: &GorevKaydi) -> Result<Yer, String> {
    let g = &k.istek;
    let proje = g.proje();
    let kayitli = k.worktree.as_ref().map(PathBuf::from);
    if g.rol == Rol::Researcher {
        let taban = k
            .taban
            .clone()
            .unwrap_or_else(|| git::bas(proje).unwrap_or_default());
        yaz(d, &k.id, &[("taban", &taban)])?;
        return Ok(Yer {
            klasor: proje.into(),
            taban,
        });
    }
    let hazir_isareti = d.ev.join("jobs").join(&k.id).join("worktree-ready");
    let dal = format!("santral/{}", k.id);
    let kendi_actigi = g.girdiler.worktree.is_none() && k.talimat.is_none();
    if let Some(yarim) = &kayitli
        && g.rol.yazar()
        && kendi_actigi
        && k.claude_oturum.is_none()
        && !hazir_isareti.exists()
    {
        git::yarim_worktree_sil(proje, yarim, &dal);
    }
    let verilen = kayitli.or_else(|| g.girdiler.worktree.as_ref().map(PathBuf::from));
    if g.rol == Rol::Reviewer {
        let klasor = verilen.unwrap_or_else(|| proje.into());
        let istenen = g.girdiler.taban.as_deref().unwrap_or("HEAD");
        let taban = git::commit_coz(&klasor, istenen)?;
        let worktree = g.girdiler.worktree.clone();
        yaz(d, &k.id, &[("taban", &taban), ("worktree", &worktree)])?;
        return Ok(Yer { klasor, taban });
    }
    if let Some(klasor) = verilen.filter(|y| y.is_dir()) {
        let taban = match &k.taban {
            Some(t) => t.clone(),
            None => git::bas(&klasor)?,
        };
        let worktree = duz_yol(&klasor.to_string_lossy());
        yaz(d, &k.id, &[("taban", &taban), ("worktree", &worktree)])?;
        return Ok(Yer { klasor, taban });
    }
    if k.talimat.is_some() {
        return Err("The worktree of the resumed job no longer exists.".into());
    }
    let ad = proje.file_name().unwrap_or_default();
    let klasor = ayar
        .worktree_koku
        .join(ad)
        .join(format!("santral-{}", k.id));
    let istenen = g.girdiler.taban.as_deref().unwrap_or("HEAD");
    let taban = git::commit_coz(proje, istenen)?;
    let worktree = duz_yol(&klasor.to_string_lossy());
    yaz(d, &k.id, &[("taban", &taban), ("worktree", &worktree)])?;
    git::worktree_ac(proje, &klasor, &dal, &taban)?;
    dosya_yaz(&hazir_isareti, "")?;
    Ok(Yer { klasor, taban })
}

fn dokum_bul(hesap_klasoru: &Path, oturum: &str) -> Option<PathBuf> {
    std::fs::read_dir(hesap_klasoru.join("projects"))
        .ok()?
        .flatten()
        .map(|p| p.path().join(format!("{oturum}.jsonl")))
        .find(|y| y.is_file())
}

/// NEDEN: --resume dökümü çalıştığı hesabın klasöründe arar; hesaplar projects klasörünü paylaşıyorsa dosya zaten oradadır.
fn dokumu_tasi(kaynak: &Path, hedef_hesap: &Path, oturum: &str) -> Result<(), String> {
    let proje = kaynak
        .parent()
        .and_then(Path::file_name)
        .unwrap_or_default();
    let klasor = hedef_hesap.join("projects").join(proje);
    let hedef = klasor.join(format!("{oturum}.jsonl"));
    let ayni = std::fs::canonicalize(kaynak)
        .ok()
        .zip(std::fs::canonicalize(&hedef).ok())
        .is_some_and(|(a, b)| a == b);
    if ayni {
        return Ok(());
    }
    std::fs::create_dir_all(&klasor)
        .and_then(|()| std::fs::copy(kaynak, &hedef))
        .map(drop)
        .map_err(|e| format!("Could not move the worker session: {e}"))
}

struct Bagliliklar<'a> {
    worktree: &'a Path,
    dosya: PathBuf,
    liste: Vec<PathBuf>,
}

impl<'a> Bagliliklar<'a> {
    fn kur(proje: &Path, worktree: &'a Path, is_klasoru: &Path) -> Self {
        let dosya = is_klasoru.join("links.json");
        let mut liste: Vec<PathBuf> = std::fs::read(&dosya)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        if !ayni_yol(&proje.to_string_lossy(), &worktree.to_string_lossy()) {
            liste.extend(git::bagimlilik_bagla(proje, worktree));
        }
        let _ = std::fs::write(&dosya, json!(liste).to_string());
        Self {
            worktree,
            dosya,
            liste,
        }
    }
}

impl Drop for Bagliliklar<'_> {
    fn drop(&mut self) {
        git::bagimlilik_coz(self.worktree, &self.liste);
        let _ = std::fs::remove_file(&self.dosya);
    }
}

fn anlik(klasor: &Path) -> Option<String> {
    let bas = git::bas(klasor).ok()?;
    let durum = git(klasor, &["status", "--porcelain"]).ok()?;
    let satirlar: Vec<&str> = durum
        .lines()
        .filter(|s| !s.contains("__pycache__/") && !s.ends_with(".pyc"))
        .collect();
    Some(format!("{bas}\n{}", satirlar.join("\n")))
}

fn notlar(k: &GorevKaydi, yer: &Yer, bagli: &[PathBuf]) -> Vec<String> {
    let g = &k.istek;
    let mut n = Vec::new();
    if g.rol.yazar() {
        n.push(format!(
            "Working folder: {}. Write only here and commit your work.",
            duz_yol(&yer.klasor.to_string_lossy())
        ));
    }
    if !bagli.is_empty() {
        let liste: Vec<String> = bagli
            .iter()
            .map(|b| duz_yol(&b.to_string_lossy()))
            .collect();
        n.push(format!(
            "Dependencies are linked from the main project ({}): use them, do not install anything or write into them.",
            liste.join(", ")
        ));
    }
    if let (Rol::Coder, Some(c)) = (g.rol, &g.girdiler.test_commit) {
        n.push(format!(
            "The tests were written in commit {c}: {}. Do not change these files.",
            g.girdiler.test_yollari.join(", ")
        ));
    }
    if g.rol == Rol::Reviewer {
        n.push(format!(
            "The change to review: `git diff {}..HEAD` in the working folder.",
            yer.taban
        ));
    }
    if !k.gecmis.is_empty() || !g.zincir.is_empty() {
        let onceki = k
            .gecmis
            .iter()
            .map(|a| format!("{} (done)", a["role"].as_str().unwrap_or_default()));
        let adimlar: Vec<String> = onceki
            .chain([format!("{} (you)", g.rol.ad())])
            .chain(g.zincir.iter().map(|a| a.rol.ad().to_string()))
            .collect();
        n.push(format!(
            "Chain: {}. Do only your own step; other workers do the rest.",
            adimlar.join(" -> ")
        ));
    }
    n
}

fn argumanlar(k: &GorevKaydi, klasor: &Path, surdur: bool, oturum: &str) -> Vec<String> {
    let g = &k.istek;
    let araclar = g.rol.araclar();
    let dosya = |ad: &str| klasor.join(ad).to_string_lossy().into_owned();
    let mut a: Vec<String> = vec!["-p".into()];
    let mut ekle = |ad: &str, deger: String| a.extend([ad.to_string(), deger]);
    ekle("--model", g.rol.model().into());
    ekle("--effort", g.rol.efor(g.efor).ad().into());
    ekle("--tools", araclar.join(","));
    ekle("--append-system-prompt-file", dosya("system.md"));
    ekle("--setting-sources", String::new());
    ekle("--settings", dosya("settings.json"));
    ekle("--permission-mode", "dontAsk".into());
    ekle("--permission-prompts", "none".into());
    ekle("--output-format", "stream-json".into());
    ekle("--json-schema", gorev::cikti_semasi(g.rol).to_string());
    if surdur {
        ekle("--resume", oturum.into());
    } else {
        ekle("--session-id", oturum.into());
    }
    a.push("--allowedTools".into());
    a.extend(araclar.iter().map(|x| x.to_string()));
    a.extend(
        [
            "--verbose",
            "--restricted",
            "--strict-mcp-config",
            "--disable-slash-commands",
        ]
        .map(String::from),
    );
    if surdur {
        a.push("--allow-account-switch".into());
    }
    a
}

fn gizli_klasorler(d: &Ortak, ayar: &Ayar) -> String {
    let mut l: Vec<String> = ayar
        .hesaplar
        .iter()
        .map(|h| h.klasor.to_string_lossy().into_owned())
        .collect();
    l.push(d.ev.to_string_lossy().into_owned());
    l.join(";")
}

fn dosya_yaz(yol: &Path, icerik: &str) -> Result<(), String> {
    std::fs::write(yol, icerik).map_err(|e| format!("{}: {e}", yol.display()))
}

fn ayarlari_yaz(k: &GorevKaydi, klasor: &Path) -> Result<(), String> {
    let kurallar = std::fs::read_to_string(k.istek.proje().join("CLAUDE.md")).ok();
    dosya_yaz(
        &klasor.join("system.md"),
        &gorev::sistem_talimati(k.istek.rol, kurallar.as_deref()),
    )?;
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let kanca = json!({"hooks": {"PreToolUse": [{
        "matcher": "Edit|Write|Bash|PowerShell|Read|Grep|Glob",
        "hooks": [{"type": "command", "command": program, "args": ["guard"], "timeout": 20}]
    }]}});
    dosya_yaz(&klasor.join("settings.json"), &kanca.to_string())
}

fn calistir(d: &Ortak, ayar: &Ayar, k: GorevKaydi, bayrak: &AtomicU8) -> Result<Son, String> {
    let durdur = || bayrak.load(Ordering::SeqCst) != CALIS;
    let kesildi = || {
        if bayrak.load(Ordering::SeqCst) == KAPAN {
            Son::Kapandi
        } else {
            Son::Bitti(GorevDurumu::Cancelled, json!({"accepted": false}))
        }
    };
    let g = &k.istek;
    let hesap = k
        .hesap
        .as_ref()
        .and_then(|ad| ayar.hesaplar.iter().find(|h| h.ad == *ad))
        .ok_or("The chosen account is no longer in the settings.")?;
    let klasor = d.ev.join("jobs").join(&k.id);
    std::fs::create_dir_all(&klasor).map_err(|e| format!("{}: {e}", klasor.display()))?;
    let yer = hazirla(d, ayar, &k)?;
    let baglar = g
        .rol
        .yazar()
        .then(|| Bagliliklar::kur(g.proje(), &yer.klasor, &klasor));
    let anlik_dosyasi = klasor.join("before.txt");
    if !g.rol.yazar() && !anlik_dosyasi.exists() {
        dosya_yaz(&anlik_dosyasi, &anlik(&yer.klasor).unwrap_or_default())?;
    }

    let cikti_yolu = |n: i64| klasor.join(format!("output-{n}.jsonl"));
    let oku = |n: i64| {
        let metin = |y: PathBuf| {
            std::fs::read(y)
                .map(|b| String::from_utf8_lossy(&b).into_owned())
                .unwrap_or_default()
        };
        cikti::oku(
            &metin(cikti_yolu(n)),
            &metin(klasor.join(format!("error-{n}.txt"))),
        )
    };
    let mut c = oku(k.deneme);
    if c.sonuc.is_none() {
        let hesap_klasoru = |ad: &String| {
            ayar.hesaplar
                .iter()
                .find(|h| h.ad == *ad)
                .map(|h| h.klasor.clone())
        };
        let dokum = k.claude_oturum.as_ref().and_then(|o| {
            let eski = k.oturum_hesabi.as_ref().and_then(hesap_klasoru);
            eski.iter()
                .chain([&hesap.klasor])
                .find_map(|y| dokum_bul(y, o))
        });
        if k.talimat.is_some() && dokum.is_none() {
            return Err("The worker session to resume no longer exists.".into());
        }
        let oturum = match (&dokum, &k.claude_oturum) {
            (Some(yol), Some(o)) => {
                dokumu_tasi(yol, &hesap.klasor, o)?;
                o.clone()
            }
            _ => crate::rastgele::uuid(),
        };
        let mesaj = match (&dokum, &k.talimat, k.deneme) {
            (Some(_), Some(t), 0) => t.clone(),
            (Some(_), Some(t), _) => format!("{DEVAM}\nThe last instruction was:\n{t}"),
            (Some(_), None, _) => DEVAM.to_string(),
            (None, ..) => {
                let bagli = baglar.as_ref().map_or(&[][..], |b| b.liste.as_slice());
                g.mesaj(&notlar(&k, &yer, bagli))
            }
        };
        let n = k.deneme + 1;
        ayarlari_yaz(&k, &klasor)?;
        let girdi = klasor.join(format!("prompt-{n}.txt"));
        dosya_yaz(&girdi, &mesaj)?;
        yaz(
            d,
            &k.id,
            &[
                ("deneme", &n),
                ("claude_oturum", &oturum),
                ("oturum_hesabi", &hesap.ad),
            ],
        )?;
        let mut ortam = vec![
            (
                "CLAUDE_CONFIG_DIR",
                hesap.klasor.to_string_lossy().into_owned(),
            ),
            (koruma::KOK, yer.klasor.to_string_lossy().into_owned()),
            (koruma::GIZLI, gizli_klasorler(d, ayar)),
        ];
        if !g.rol.yazar() {
            ortam.push((koruma::SALT_OKUNUR, "1".into()));
        }
        let bas = Instant::now();
        let bitis = surec::calistir(
            &surec::Istek {
                program: &ayar.claude,
                argumanlar: &argumanlar(&k, &klasor, dokum.is_some(), &oturum),
                klasor: &yer.klasor,
                ortam: &ortam,
                girdi: Some(&girdi),
                cikti: &cikti_yolu(n),
                hata: Some(&klasor.join(format!("error-{n}.txt"))),
                sure: ayar.sure_siniri(),
            },
            &durdur,
        )
        .map_err(|e| format!("Could not start the worker: {e}"))?;
        c = oku(n);
        if let Some(kota) = c.kota {
            d.defter.kota_bildir(&hesap.ad, kota);
        }
        let calisma = k.calisma_ms + bas.elapsed().as_millis() as i64;
        let maliyet = k.maliyet + c.maliyet.unwrap_or(0.0);
        yaz(d, &k.id, &[("calisma_ms", &calisma), ("maliyet", &maliyet)])?;
        match bitis {
            Bitis::Durduruldu => return Ok(kesildi()),
            Bitis::SureDoldu if c.sonuc.is_none() => {
                let hata = format!("the worker ran longer than {} minutes", ayar.sure_dk);
                return Ok(Son::Bitti(
                    GorevDurumu::Timeout,
                    json!({"accepted": false, "error": hata}),
                ));
            }
            _ => {}
        }
    }
    let Some(cikti) = c.sonuc else {
        match &c.engel {
            Some(Engel::Kota { sifirlama }) => d.defter.kota_bitti(&hesap.ad, *sifirlama),
            Some(Engel::Giris) => d.defter.giris_gecersiz(&hesap.ad),
            None => {}
        }
        let giris = c.engel == Some(Engel::Giris);
        if c.engel.is_some() && !(giris && k.devir >= EN_COK_GIRIS_DEVRI) {
            let neden = if giris {
                "needs a new sign-in"
            } else {
                "reached its limit"
            };
            return Ok(Son::Siraya {
                olay: format!(
                    "account {} {neden}; the job continues on another one",
                    hesap.ad
                ),
                devir: giris,
            });
        }
        return Err(c.hata.unwrap_or_default());
    };
    d.ic.lock()
        .unwrap()
        .depo
        .gorev_durumu(&k.id, GorevDurumu::Verifying, "checking the result")
        .map_err(vt)?;
    let mut ret = gorev::cikti_denetle(g, &cikti);
    let mut uyari = Vec::new();
    let mut ek = json!({});
    if g.rol.yazar() {
        match yazani_denetle(ayar, &k, &yer, &klasor, &mut ret, &durdur)? {
            Some(bulgu) => ek = bulgu,
            None => return Ok(kesildi()),
        }
    } else if std::fs::read_to_string(&anlik_dosyasi).unwrap_or_default()
        != anlik(&yer.klasor).unwrap_or_default()
    {
        let metin = "files or commits in the working folder changed while this read-only job ran";
        if g.girdiler.worktree.is_some() {
            ret.push(metin.into());
        } else {
            uyari.push(format!("{metin}; it may have been someone else"));
        }
    }
    let durum = match cikti["status"].as_str() {
        Some("done") => GorevDurumu::Done,
        Some("partial") => GorevDurumu::Partial,
        Some("blocked") => GorevDurumu::Blocked,
        _ => GorevDurumu::Failed,
    };
    let nesne = ek.as_object_mut().unwrap();
    nesne.insert(
        "accepted".into(),
        json!(durum == GorevDurumu::Done && ret.is_empty()),
    );
    for (ad, liste) in [("rejections", ret), ("warnings", uyari)] {
        if !liste.is_empty() {
            nesne.insert(ad.into(), json!(liste));
        }
    }
    nesne.insert("output".into(), cikti);
    Ok(Son::Bitti(durum, ek))
}

fn yazani_denetle(
    ayar: &Ayar,
    k: &GorevKaydi,
    yer: &Yer,
    klasor: &Path,
    ret: &mut Vec<String>,
    durdur: &dyn Fn() -> bool,
) -> Result<Option<Value>, String> {
    let g = &k.istek;
    let bas = git::bas(&yer.klasor)?;
    let aralik = format!("{}..HEAD", yer.taban);
    let degisen = git::satirlar(&git(&yer.klasor, &["diff", "--name-only", &aralik])?);
    if bas == yer.taban {
        ret.push("nothing was committed".into());
    }
    if !git(
        &yer.klasor,
        &["status", "--porcelain", "--untracked-files=no"],
    )?
    .is_empty()
    {
        ret.push("there are uncommitted changes".into());
    }
    if g.rol == Rol::Coder {
        if let Some(t) = &g.girdiler.test_commit {
            let aralik = format!("{t}..HEAD");
            let mut a = vec!["diff", "--name-only", &aralik, "--"];
            a.extend(g.girdiler.test_yollari.iter().map(String::as_str));
            let testler = git::satirlar(&git(&yer.klasor, &a)?);
            if !testler.is_empty() {
                ret.push(format!("test files were changed: {}", testler.join(", ")));
            }
        }
        let ayarlar: Vec<&str> = degisen
            .iter()
            .map(String::as_str)
            .filter(|y| gorev::test_ayari_mi(y))
            .collect();
        if !ayarlar.is_empty() {
            ret.push(format!(
                "test settings were changed: {}",
                ayarlar.join(", ")
            ));
        }
    }
    let cikti = klasor.join("verify.txt");
    let komut = format!(
        "set -o pipefail\n{}",
        g.dogrulama.as_deref().unwrap_or("true")
    );
    let bitis = surec::calistir(
        &surec::Istek {
            program: &ayar.bash,
            argumanlar: &["-c".into(), komut],
            klasor: &yer.klasor,
            ortam: &[],
            girdi: None,
            cikti: &cikti,
            hata: None,
            sure: DOGRULAMA_SURESI,
        },
        durdur,
    )
    .map_err(|e| format!("Could not run the verify command: {e}"))?;
    let metin = std::fs::read(&cikti)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    let kod = match bitis {
        Bitis::Durduruldu => return Ok(None),
        Bitis::SureDoldu => {
            ret.push("the verify command ran longer than 10 minutes".into());
            None
        }
        Bitis::Cikti(kod) => Some(kod),
    };
    match (g.rol, kod) {
        (Rol::Coder, Some(kod)) if kod != 0 => {
            ret.push(format!("the verify command failed (exit code {kod})"));
        }
        (Rol::Tester, Some(0)) => {
            ret.push("the new tests do not fail: the verify command passed".into());
        }
        (Rol::Tester, Some(kod))
            if [126, 127].contains(&kod) || metin.contains("command not found") =>
        {
            ret.push(format!(
                "the verify command itself could not run (exit code {kod}), so nothing is proven"
            ));
        }
        _ => {}
    }
    let mut ek = json!({
        "commit": bas,
        "changed_files": degisen,
        "verify_exit_code": kod,
    });
    let nesne = ek.as_object_mut().unwrap();
    if !ret.is_empty() {
        let satirlar: Vec<&str> = metin.lines().collect();
        let son = satirlar[satirlar.len().saturating_sub(15)..].join("\n");
        nesne.insert("verify_output_tail".into(), json!(son));
    }
    let disari = gorev::kapsam_disi(g, &degisen);
    if !disari.is_empty() {
        nesne.insert("out_of_scope".into(), json!(disari));
    }
    if g.rol == Rol::Tester {
        nesne.insert("test_commit".into(), json!(bas));
        nesne.insert("test_paths".into(), json!(degisen));
    }
    Ok(Some(ek))
}
