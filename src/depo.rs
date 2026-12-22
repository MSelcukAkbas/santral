use rusqlite::{Connection, OptionalExtension, Result, Row, params};
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Oturum {
    pub oturum: String,
    pub proje: String,
    pub klasor: String,
    #[serde(default, skip_serializing)]
    pub surec: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct OturumDurumu {
    #[serde(flatten)]
    pub kimlik: Oturum,
    pub durum: Canlilik,
    pub son_gorulme: i64,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Canlilik {
    Acik,
    Dustu,
    Kapandi,
}

impl Canlilik {
    fn belirle(acik: bool, son_gorulme: i64) -> Self {
        match (acik, son_gorulme > dusme_esigi()) {
            (false, _) => Self::Kapandi,
            (true, false) => Self::Dustu,
            (true, true) => Self::Acik,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct YeniMesaj {
    pub hedef_proje: String,
    pub baslik: String,
    pub istenen: String,
    pub bitti_olcutu: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Mesaj {
    pub id: i64,
    #[serde(flatten)]
    pub icerik: YeniMesaj,
    pub gonderen_proje: String,
    pub gonderen_oturum: Option<String>,
    pub olusturma: i64,
    pub alan_oturum: Option<String>,
    pub alma_zamani: Option<i64>,
    pub sonuc: Option<String>,
    pub bitis_zamani: Option<i64>,
}

#[derive(Debug)]
pub enum AlmaSonucu {
    Alindi(Mesaj),
    Alinmis(Mesaj),
    BaskaProjenin(Mesaj),
    Yok,
}

#[derive(Debug)]
pub enum BitirmeSonucu {
    Bitti,
    ZatenBitmis,
    SendeDegil,
    Yok,
}

pub struct Depo {
    baglanti: Connection,
}

const DUSME_SURESI_MS: i64 = 75_000;

const SEMA_ADIMLARI: [&str; 3] = [
    "
CREATE TABLE IF NOT EXISTS oturum (
    kimlik TEXT PRIMARY KEY,
    proje TEXT NOT NULL,
    klasor TEXT NOT NULL,
    acik INTEGER NOT NULL,
    son_gorulme INTEGER NOT NULL,
    surec TEXT
);
CREATE TABLE IF NOT EXISTS mesaj (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    hedef_proje TEXT NOT NULL,
    baslik TEXT NOT NULL,
    istenen TEXT NOT NULL,
    bitti_olcutu TEXT NOT NULL,
    yanit_id INTEGER REFERENCES mesaj(id),
    gonderen_proje TEXT NOT NULL,
    gonderen_oturum TEXT,
    olusturma INTEGER NOT NULL,
    alan_oturum TEXT,
    alma_zamani INTEGER
);
CREATE INDEX IF NOT EXISTS mesaj_hedef ON mesaj(hedef_proje, alan_oturum);
CREATE TABLE IF NOT EXISTS teslim (
    mesaj_id INTEGER NOT NULL REFERENCES mesaj(id),
    oturum TEXT NOT NULL,
    zaman INTEGER NOT NULL,
    PRIMARY KEY (mesaj_id, oturum)
);",
    "
ALTER TABLE mesaj ADD COLUMN sonuc TEXT;
ALTER TABLE mesaj ADD COLUMN bitis_zamani INTEGER;
ALTER TABLE mesaj ADD COLUMN sonuc_teslimi INTEGER;",
    "ALTER TABLE mesaj DROP COLUMN yanit_id;",
];

const MESAJ_SEC: &str = "SELECT id, hedef_proje, baslik, istenen, bitti_olcutu,
    gonderen_proje, gonderen_oturum, olusturma, alan_oturum, alma_zamani, sonuc, bitis_zamani FROM mesaj";

fn mesaj_oku(r: &Row) -> Result<Mesaj> {
    Ok(Mesaj {
        id: r.get(0)?,
        icerik: YeniMesaj {
            hedef_proje: r.get(1)?,
            baslik: r.get(2)?,
            istenen: r.get(3)?,
            bitti_olcutu: r.get(4)?,
        },
        gonderen_proje: r.get(5)?,
        gonderen_oturum: r.get(6)?,
        olusturma: r.get(7)?,
        alan_oturum: r.get(8)?,
        alma_zamani: r.get(9)?,
        sonuc: r.get(10)?,
        bitis_zamani: r.get(11)?,
    })
}

fn simdi() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

fn dusme_esigi() -> i64 {
    simdi() - DUSME_SURESI_MS
}

impl Depo {
    pub fn ac(yol: &str) -> Result<Self> {
        let baglanti = Connection::open(yol)?;
        baglanti.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")?;
        let surum: u32 = baglanti.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        for (sira, adim) in SEMA_ADIMLARI.iter().enumerate().skip(surum as usize) {
            baglanti.execute_batch(&format!(
                "BEGIN; {adim} PRAGMA user_version = {}; COMMIT;",
                sira + 1
            ))?;
        }
        Ok(Self { baglanti })
    }

    pub fn oturum_kaydet(&self, o: &Oturum) -> Result<()> {
        self.baglanti.execute(
            "INSERT INTO oturum VALUES (?1, ?2, ?3, 1, ?4, ?5)
             ON CONFLICT(kimlik) DO UPDATE SET proje = ?2, klasor = ?3, acik = 1, son_gorulme = ?4, surec = coalesce(?5, surec)",
            params![o.oturum, o.proje, o.klasor, simdi(), o.surec],
        )?;
        Ok(())
    }

    pub fn surecteki_guncel_oturum(&self, o: Oturum) -> Result<Oturum> {
        let guncel = self
            .baglanti
            .query_row(
                "SELECT yeni.kimlik FROM oturum eski JOIN oturum yeni ON yeni.surec = eski.surec
                 WHERE eski.kimlik = ?1 AND yeni.acik = 1 ORDER BY yeni.son_gorulme DESC LIMIT 1",
                [&o.oturum],
                |r| r.get(0),
            )
            .optional()?;
        Ok(Oturum {
            oturum: guncel.unwrap_or(o.oturum),
            ..o
        })
    }

    pub fn nabiz(&self, oturum: &str) -> Result<()> {
        self.baglanti.execute(
            "UPDATE oturum SET son_gorulme = ?2 WHERE kimlik = ?1 AND acik = 1",
            params![oturum, simdi()],
        )?;
        Ok(())
    }

    pub fn oturum_kapat(&self, oturum: &str) -> Result<()> {
        self.baglanti
            .execute("UPDATE oturum SET acik = 0 WHERE kimlik = ?1", [oturum])?;
        Ok(())
    }

    pub fn oturumlar(&self) -> Result<Vec<OturumDurumu>> {
        self.baglanti
            .prepare("SELECT kimlik, proje, klasor, acik, son_gorulme FROM oturum ORDER BY acik DESC, son_gorulme DESC LIMIT 100")?
            .query_map([], |r| {
                Ok(OturumDurumu {
                    kimlik: Oturum { oturum: r.get(0)?, proje: r.get(1)?, klasor: r.get(2)?, surec: None },
                    durum: Canlilik::belirle(r.get(3)?, r.get(4)?),
                    son_gorulme: r.get(4)?,
                })
            })?
            .collect()
    }

    pub fn projeler(&self) -> Result<Vec<String>> {
        self.baglanti
            .prepare("SELECT DISTINCT proje FROM oturum ORDER BY proje")?
            .query_map([], |r| r.get(0))?
            .collect()
    }

    pub fn mesaj(&self, id: i64) -> Result<Option<Mesaj>> {
        self.baglanti
            .query_row(&format!("{MESAJ_SEC} WHERE id = ?1"), [id], mesaj_oku)
            .optional()
    }

    pub fn mesajlar(&self) -> Result<Vec<Mesaj>> {
        self.baglanti
            .prepare(&format!("{MESAJ_SEC} ORDER BY id DESC LIMIT 200"))?
            .query_map([], mesaj_oku)?
            .collect()
    }

    pub fn acik_mesajlar(&self, proje: &str) -> Result<Vec<Mesaj>> {
        self.baglanti
            .prepare(&format!(
                "{MESAJ_SEC} WHERE hedef_proje = ?1 AND alan_oturum IS NULL ORDER BY id LIMIT 50"
            ))?
            .query_map([proje], mesaj_oku)?
            .collect()
    }

    pub fn mesaj_ekle(
        &self,
        m: &YeniMesaj,
        gonderen_proje: &str,
        gonderen_oturum: Option<&str>,
    ) -> Result<i64> {
        self.baglanti.execute(
            "INSERT INTO mesaj (hedef_proje, baslik, istenen, bitti_olcutu, gonderen_proje, gonderen_oturum, olusturma)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![m.hedef_proje, m.baslik, m.istenen, m.bitti_olcutu, gonderen_proje, gonderen_oturum, simdi()],
        )?;
        Ok(self.baglanti.last_insert_rowid())
    }

    pub fn siradakini_teslim_et(&mut self, o: &Oturum) -> Result<Option<Mesaj>> {
        let islem = self.baglanti.transaction()?;
        let biten = islem
            .query_row(
                &format!(
                    "{MESAJ_SEC} WHERE bitis_zamani IS NOT NULL AND sonuc_teslimi IS NULL AND (
                         gonderen_oturum = ?2
                         OR (gonderen_oturum IS NOT NULL AND gonderen_proje = ?1 AND alan_oturum IS NOT ?2
                             AND NOT EXISTS (SELECT 1 FROM oturum g WHERE g.kimlik = gonderen_oturum
                                             AND g.acik = 1 AND g.son_gorulme > ?3)))
                     ORDER BY bitis_zamani LIMIT 1"
                ),
                params![o.proje, o.oturum, dusme_esigi()],
                mesaj_oku,
            )
            .optional()?;
        if let Some(m) = biten {
            islem.execute(
                "UPDATE mesaj SET sonuc_teslimi = ?2 WHERE id = ?1",
                params![m.id, simdi()],
            )?;
            islem.commit()?;
            return Ok(Some(m));
        }
        let mesaj = islem
            .query_row(
                &format!(
                    "{MESAJ_SEC} WHERE hedef_proje = ?1 AND alan_oturum IS NULL AND gonderen_oturum IS NOT ?2
                     AND NOT EXISTS (SELECT 1 FROM teslim t WHERE t.mesaj_id = mesaj.id AND t.oturum = ?2)
                     ORDER BY id LIMIT 1"
                ),
                params![o.proje, o.oturum],
                mesaj_oku,
            )
            .optional()?;
        if let Some(m) = &mesaj {
            islem.execute(
                "INSERT INTO teslim VALUES (?1, ?2, ?3)",
                params![m.id, o.oturum, simdi()],
            )?;
        }
        islem.commit()?;
        Ok(mesaj)
    }

    pub fn al(&self, id: i64, o: &Oturum) -> Result<AlmaSonucu> {
        let degisen = self.baglanti.execute(
            "UPDATE mesaj SET alan_oturum = ?2, alma_zamani = ?3
             WHERE id = ?1 AND alan_oturum IS NULL AND hedef_proje = ?4",
            params![id, o.oturum, simdi(), o.proje],
        )?;
        let Some(m) = self.mesaj(id)? else {
            return Ok(AlmaSonucu::Yok);
        };
        Ok(
            if degisen == 1 || m.alan_oturum.as_deref() == Some(&o.oturum) {
                AlmaSonucu::Alindi(m)
            } else if m.icerik.hedef_proje != o.proje {
                AlmaSonucu::BaskaProjenin(m)
            } else {
                AlmaSonucu::Alinmis(m)
            },
        )
    }

    pub fn bitir(&self, id: i64, o: &Oturum, sonuc: &str) -> Result<BitirmeSonucu> {
        let degisen = self.baglanti.execute(
            "UPDATE mesaj SET sonuc = ?3, bitis_zamani = ?4
             WHERE id = ?1 AND bitis_zamani IS NULL AND alan_oturum IN (
                 SELECT ?2 UNION
                 SELECT eski.kimlik FROM oturum ben JOIN oturum eski ON eski.surec = ben.surec WHERE ben.kimlik = ?2)",
            params![id, o.oturum, sonuc, simdi()],
        )?;
        Ok(match self.mesaj(id)? {
            None => BitirmeSonucu::Yok,
            Some(_) if degisen == 1 => BitirmeSonucu::Bitti,
            Some(m) if m.bitis_zamani.is_some() => BitirmeSonucu::ZatenBitmis,
            Some(_) => BitirmeSonucu::SendeDegil,
        })
    }

    pub fn kilidi_birak(&mut self, id: i64) -> Result<bool> {
        let islem = self.baglanti.transaction()?;
        let degisen = islem.execute(
            "UPDATE mesaj SET alan_oturum = NULL, alma_zamani = NULL
             WHERE id = ?1 AND alan_oturum IS NOT NULL AND bitis_zamani IS NULL",
            [id],
        )?;
        if degisen == 1 {
            islem.execute("DELETE FROM teslim WHERE mesaj_id = ?1", [id])?;
        }
        islem.commit()?;
        Ok(degisen == 1)
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    fn oturum(kimlik: &str, proje: &str) -> Oturum {
        Oturum {
            oturum: kimlik.into(),
            proje: proje.into(),
            klasor: "x".into(),
            surec: None,
        }
    }

    fn sustur(d: &Depo, kimlik: &str) {
        d.baglanti
            .execute(
                "UPDATE oturum SET son_gorulme = ?2 WHERE kimlik = ?1",
                params![kimlik, dusme_esigi() - 1],
            )
            .unwrap();
    }

    fn durum(d: &Depo, kimlik: &str) -> Canlilik {
        d.oturumlar()
            .unwrap()
            .into_iter()
            .find(|o| o.kimlik.oturum == kimlik)
            .unwrap()
            .durum
    }

    #[test]
    fn susan_oturum_dusmus_sayilir_nabizla_geri_gelir_kapanan_gelmez() {
        let d = Depo::ac(":memory:").unwrap();
        d.oturum_kaydet(&oturum("a", "p")).unwrap();
        assert_eq!(durum(&d, "a"), Canlilik::Acik);
        sustur(&d, "a");
        assert_eq!(durum(&d, "a"), Canlilik::Dustu);
        d.nabiz("a").unwrap();
        assert_eq!(durum(&d, "a"), Canlilik::Acik);
        d.oturum_kapat("a").unwrap();
        d.nabiz("a").unwrap();
        assert_eq!(durum(&d, "a"), Canlilik::Kapandi);
    }

    #[test]
    fn soran_oturum_dustuyse_sonuc_ayni_projedeki_baska_oturuma_bir_kez_gider() {
        let mut d = Depo::ac(":memory:").unwrap();
        let (soran, komsu, isci) = (
            oturum("soran", "q"),
            oturum("komsu", "q"),
            oturum("isci", "p"),
        );
        for o in [&soran, &komsu, &isci] {
            d.oturum_kaydet(o).unwrap();
        }
        let yeni = YeniMesaj {
            hedef_proje: "p".into(),
            baslik: "b".into(),
            istenen: "i".into(),
            bitti_olcutu: "o".into(),
        };
        let id = d.mesaj_ekle(&yeni, "q", Some("soran")).unwrap();
        d.al(id, &isci).unwrap();
        assert!(matches!(
            d.bitir(id, &isci, "42").unwrap(),
            BitirmeSonucu::Bitti
        ));
        assert!(d.siradakini_teslim_et(&komsu).unwrap().is_none());
        sustur(&d, "soran");
        assert_eq!(
            d.siradakini_teslim_et(&komsu)
                .unwrap()
                .unwrap()
                .sonuc
                .as_deref(),
            Some("42")
        );
        assert!(d.siradakini_teslim_et(&soran).unwrap().is_none());
    }

    #[test]
    fn ilk_surumun_veritabani_veri_kaybetmeden_yukselir() {
        let yol = std::env::temp_dir().join(format!("santral-{}.db", std::process::id()));
        let eski = Connection::open(&yol).unwrap();
        eski.execute_batch(SEMA_ADIMLARI[0]).unwrap();
        eski.execute_batch(
            "INSERT INTO mesaj VALUES (1, 'p', 'b', 'i', 'o', NULL, 'q', NULL, 1, NULL, NULL)",
        )
        .unwrap();
        drop(eski);
        let yol_metni = yol.to_str().unwrap();
        let ilk = Depo::ac(yol_metni).unwrap().mesajlar().unwrap().len();
        let ikinci = Depo::ac(yol_metni).unwrap().mesajlar().unwrap().len();
        std::fs::remove_file(&yol).unwrap();
        assert_eq!((ilk, ikinci), (1, 1));
    }
}
