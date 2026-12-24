use crate::depo::{Depo, Oturum};
use crate::gorev::Gorev;
use crate::hesap::CagiranHesap;
use crate::zaman::simdi;
use rusqlite::{OptionalExtension, Result, Row, ToSql, params};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum GorevDurumu {
    Queued,
    Waiting,
    Running,
    Verifying,
    Done,
    Partial,
    Blocked,
    Failed,
    Cancelled,
    Timeout,
}

const DURUMLAR: [(GorevDurumu, &str); 10] = [
    (GorevDurumu::Queued, "queued"),
    (GorevDurumu::Waiting, "waiting"),
    (GorevDurumu::Running, "running"),
    (GorevDurumu::Verifying, "verifying"),
    (GorevDurumu::Done, "done"),
    (GorevDurumu::Partial, "partial"),
    (GorevDurumu::Blocked, "blocked"),
    (GorevDurumu::Failed, "failed"),
    (GorevDurumu::Cancelled, "cancelled"),
    (GorevDurumu::Timeout, "timeout"),
];

impl GorevDurumu {
    pub fn ad(self) -> &'static str {
        DURUMLAR.iter().find(|(d, _)| *d == self).unwrap().1
    }

    pub fn oku(ad: &str) -> Self {
        DURUMLAR
            .iter()
            .find(|(_, a)| *a == ad)
            .map_or(Self::Failed, |(d, _)| *d)
    }

    pub fn suruyor(self) -> bool {
        matches!(
            self,
            Self::Queued | Self::Waiting | Self::Running | Self::Verifying
        )
    }

    pub fn calisiyor(self) -> bool {
        matches!(self, Self::Running | Self::Verifying)
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct GorevKaydi {
    pub id: String,
    pub istek: Gorev,
    pub durum: GorevDurumu,
    pub olay: String,
    pub hesap: Option<String>,
    pub oturum_hesabi: Option<String>,
    pub claude_oturum: Option<String>,
    pub worktree: Option<String>,
    pub taban: Option<String>,
    pub talimat: Option<String>,
    pub deneme: i64,
    pub devir: i64,
    pub kesinti: i64,
    pub sonraki_deneme: i64,
    pub veren_oturum: String,
    pub veren_proje: String,
    #[serde(skip)]
    pub veren_hesap: CagiranHesap,
    pub gecmis: Vec<Value>,
    pub olusturma: i64,
    pub calisma_ms: i64,
    pub bitis: Option<i64>,
    pub maliyet: f64,
    pub bekleme_bildirildi: bool,
    pub sonuc: Option<Value>,
}

const SUTUNLAR: &str = "id, istek, durum, olay, hesap, oturum_hesabi, claude_oturum, worktree, taban, talimat,
    deneme, devir, kesinti, sonraki_deneme, veren_oturum, veren_proje, veren_hesap, gecmis, olusturma, calisma_ms,
    bitis, maliyet, bekleme_bildirildi, sonuc";

fn json_sutunu<T: serde::de::DeserializeOwned>(r: &Row, i: usize) -> Result<T> {
    serde_json::from_str(&r.get::<_, String>(i)?).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn kayit_oku(r: &Row) -> Result<GorevKaydi> {
    Ok(GorevKaydi {
        id: r.get(0)?,
        istek: json_sutunu(r, 1)?,
        durum: GorevDurumu::oku(&r.get::<_, String>(2)?),
        olay: r.get(3)?,
        hesap: r.get(4)?,
        oturum_hesabi: r.get(5)?,
        claude_oturum: r.get(6)?,
        worktree: r.get(7)?,
        taban: r.get(8)?,
        talimat: r.get(9)?,
        deneme: r.get(10)?,
        devir: r.get(11)?,
        kesinti: r.get(12)?,
        sonraki_deneme: r.get(13)?,
        veren_oturum: r.get(14)?,
        veren_proje: r.get(15)?,
        veren_hesap: json_sutunu(r, 16)?,
        gecmis: json_sutunu(r, 17)?,
        olusturma: r.get(18)?,
        calisma_ms: r.get(19)?,
        bitis: r.get(20)?,
        maliyet: r.get(21)?,
        bekleme_bildirildi: r.get(22)?,
        sonuc: r
            .get::<_, Option<String>>(23)?
            .and_then(|s| serde_json::from_str(&s).ok()),
    })
}

impl GorevKaydi {
    pub fn yeni(istek: Gorev, veren: &Oturum, hesap: CagiranHesap) -> Self {
        Self {
            id: crate::rastgele::onaltilik(10),
            istek,
            durum: GorevDurumu::Queued,
            olay: "in the queue".into(),
            hesap: None,
            oturum_hesabi: None,
            claude_oturum: None,
            worktree: None,
            taban: None,
            talimat: None,
            deneme: 0,
            devir: 0,
            kesinti: 0,
            sonraki_deneme: 0,
            veren_oturum: veren.oturum.clone(),
            veren_proje: veren.proje.clone(),
            veren_hesap: hesap,
            gecmis: Vec::new(),
            olusturma: simdi(),
            calisma_ms: 0,
            bitis: None,
            maliyet: 0.0,
            bekleme_bildirildi: false,
            sonuc: None,
        }
    }
}

impl Depo {
    pub fn gorev_ekle(&self, k: &GorevKaydi) -> Result<()> {
        self.baglanti.execute(
            "INSERT INTO gorev (id, istek, durum, olay, oturum_hesabi, claude_oturum, worktree, taban, talimat,
                veren_oturum, veren_proje, veren_hesap, gecmis, olusturma)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                k.id,
                serde_json::json!(k.istek).to_string(),
                k.durum.ad(),
                k.olay,
                k.oturum_hesabi,
                k.claude_oturum,
                k.worktree,
                k.taban,
                k.talimat,
                k.veren_oturum,
                k.veren_proje,
                serde_json::json!(k.veren_hesap).to_string(),
                serde_json::json!(k.gecmis).to_string(),
                k.olusturma
            ],
        )?;
        self.olay_yaz(&k.id)
    }

    fn olay_yaz(&self, id: &str) -> Result<()> {
        self.baglanti.execute(
            "INSERT INTO gorev_olayi SELECT id, ?2, durum, olay, hesap FROM gorev WHERE id = ?1",
            params![id, simdi()],
        )?;
        Ok(())
    }

    pub fn gorev(&self, id: &str) -> Result<Option<GorevKaydi>> {
        self.baglanti
            .query_row(
                &format!("SELECT {SUTUNLAR} FROM gorev WHERE id = ?1"),
                [id],
                kayit_oku,
            )
            .optional()
    }

    fn gorev_sec(&self, kosul: &str) -> Result<Vec<GorevKaydi>> {
        self.baglanti
            .prepare(&format!("SELECT {SUTUNLAR} FROM gorev {kosul}"))?
            .query_map([], kayit_oku)?
            .collect()
    }

    pub fn son_gorevler(&self) -> Result<Vec<GorevKaydi>> {
        self.gorev_sec("ORDER BY bitis IS NULL DESC, olusturma DESC LIMIT 50")
    }

    pub fn suren_gorevler(&self) -> Result<Vec<GorevKaydi>> {
        self.gorev_sec("WHERE bitis IS NULL ORDER BY olusturma, rowid")
    }

    pub fn gorev_yaz(&self, id: &str, alanlar: &[(&'static str, &dyn ToSql)]) -> Result<()> {
        let atamalar: Vec<String> = alanlar
            .iter()
            .enumerate()
            .map(|(i, (ad, _))| format!("{ad} = ?{}", i + 2))
            .collect();
        let mut degerler: Vec<&dyn ToSql> = vec![&id];
        degerler.extend(alanlar.iter().map(|(_, d)| *d));
        self.baglanti.execute(
            &format!("UPDATE gorev SET {} WHERE id = ?1", atamalar.join(", ")),
            degerler.as_slice(),
        )?;
        Ok(())
    }

    pub fn gorev_durumu(&self, id: &str, durum: GorevDurumu, olay: &str) -> Result<()> {
        let ayni: bool = self.baglanti.query_row(
            "SELECT durum = ?2 AND olay = ?3 FROM gorev WHERE id = ?1",
            params![id, durum.ad(), olay],
            |r| r.get(0),
        )?;
        if ayni {
            return Ok(());
        }
        self.gorev_yaz(id, &[("durum", &durum.ad()), ("olay", &olay)])?;
        self.olay_yaz(id)
    }

    pub fn hesap_yukleri(&self) -> Result<HashMap<String, usize>> {
        self.baglanti
            .prepare(
                "SELECT hesap, count(*) FROM gorev WHERE durum IN ('running', 'verifying') AND hesap IS NOT NULL GROUP BY hesap",
            )?
            .query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as usize)))?
            .collect()
    }

    pub fn bildirim_ekle(&self, k: &GorevKaydi, metin: &str) -> Result<()> {
        self.baglanti.execute(
            "INSERT INTO bildirim (gorev, oturum, proje, metin, olusturma) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![k.id, k.veren_oturum, k.veren_proje, metin, simdi()],
        )?;
        Ok(())
    }

    /// The end of a job, its notice and the next step of its chain are stored together or not at all.
    pub fn gorev_bitir(
        &mut self,
        k: &GorevKaydi,
        durum: GorevDurumu,
        olay: &str,
        sonuc: &Value,
        sonraki: Option<&GorevKaydi>,
        bildirim: Option<&str>,
    ) -> Result<()> {
        self.baglanti.execute_batch("BEGIN IMMEDIATE")?;
        let yaz = || -> Result<()> {
            self.gorev_yaz(
                &k.id,
                &[
                    ("durum", &durum.ad()),
                    ("olay", &olay),
                    ("bitis", &simdi()),
                    ("sonuc", &sonuc.to_string()),
                ],
            )?;
            self.olay_yaz(&k.id)?;
            if let Some(s) = sonraki {
                self.gorev_ekle(s)?;
            }
            if let Some(metin) = bildirim {
                self.bildirim_ekle(k, metin)?;
            }
            Ok(())
        };
        let yazildi = yaz();
        self.baglanti.execute_batch(if yazildi.is_ok() {
            "COMMIT"
        } else {
            "ROLLBACK"
        })?;
        yazildi
    }
}
