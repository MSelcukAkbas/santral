use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const VARSAYILAN_PORT: u16 = 4717;
const AYAR_DOSYASI: &str = "config.json";

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hesap {
    #[serde(rename = "name")]
    pub ad: String,
    #[serde(rename = "config_dir")]
    pub klasor: PathBuf,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Ayar {
    #[serde(rename = "accounts")]
    pub hesaplar: Vec<Hesap>,
    #[serde(rename = "worktree_root")]
    pub worktree_koku: PathBuf,
    #[serde(rename = "jobs_per_account")]
    pub hesap_basina: usize,
    #[serde(rename = "timeout_minutes")]
    pub sure_dk: u64,
    pub claude: PathBuf,
    pub bash: PathBuf,
    #[serde(rename = "usage_url")]
    pub kullanim_adresi: String,
}

impl Default for Ayar {
    fn default() -> Self {
        Self {
            hesaplar: Vec::new(),
            worktree_koku: profil().join("santral-worktrees"),
            hesap_basina: 2,
            sure_dk: 45,
            claude: "claude".into(),
            bash: git_bash(),
            kullanim_adresi: "https://api.anthropic.com/api/oauth/usage".into(),
        }
    }
}

fn git_bash() -> PathBuf {
    let kok = std::env::var_os("ProgramFiles").unwrap_or_else(|| "C:/Program Files".into());
    PathBuf::from(kok).join("Git/bin/bash.exe")
}

pub fn profil() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_default()
}

pub fn ev() -> PathBuf {
    std::env::var_os("SANTRAL_HOME").map_or_else(|| profil().join(".santral"), PathBuf::from)
}

pub fn port() -> Result<u16, String> {
    match std::env::var("SANTRAL_PORT") {
        Ok(p) => p.parse().map_err(|_| format!("Invalid SANTRAL_PORT: {p}")),
        Err(_) => Ok(VARSAYILAN_PORT),
    }
}

fn genislet(yol: &Path) -> PathBuf {
    match yol.strip_prefix("~") {
        Ok(kalan) => profil().join(kalan),
        Err(_) => yol.to_path_buf(),
    }
}

impl Ayar {
    pub fn oku(ev: &Path) -> Result<Self, String> {
        let yol = ev.join(AYAR_DOSYASI);
        let mut ayar: Self = match std::fs::read_to_string(&yol) {
            Ok(metin) => serde_json::from_str(metin.trim_start_matches('\u{feff}'))
                .map_err(|e| format!("Could not read {}: {e}", yol.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(e) => return Err(format!("Could not read {}: {e}", yol.display())),
        };
        for h in &mut ayar.hesaplar {
            h.klasor = genislet(&h.klasor);
        }
        ayar.worktree_koku = genislet(&ayar.worktree_koku);
        let mut adlar: Vec<&str> = ayar.hesaplar.iter().map(|h| h.ad.as_str()).collect();
        adlar.sort_unstable();
        if adlar.windows(2).any(|c| c[0] == c[1]) {
            return Err(format!("{}: account names must be unique", yol.display()));
        }
        if ayar.hesap_basina == 0 || ayar.sure_dk == 0 {
            return Err(format!(
                "{}: jobs_per_account and timeout_minutes must be at least 1",
                yol.display()
            ));
        }
        Ok(ayar)
    }

    pub fn sure_siniri(&self) -> Duration {
        Duration::from_secs(self.sure_dk * 60)
    }
}

pub fn ornek(ev: &Path) -> String {
    format!(
        "Add your accounts to {}, for example: \
         {{\"accounts\": [{{\"name\": \"first\", \"config_dir\": \"~/.claude\"}}, {{\"name\": \"second\", \"config_dir\": \"~/.claude-second\"}}]}}",
        ev.join(AYAR_DOSYASI).display()
    )
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::test_araclari::GeciciKlasor;

    #[test]
    fn dosya_yoksa_varsayilan_bozuksa_hata() {
        let k = GeciciKlasor::yeni();
        assert!(Ayar::oku(k.yol()).unwrap().hesaplar.is_empty());
        for bozuk in [
            "{",
            r#"{"acounts": []}"#,
            r#"{"jobs_per_account": 0}"#,
            r#"{"accounts":[{"name":"a","config_dir":"x"},{"name":"a","config_dir":"y"}]}"#,
        ] {
            std::fs::write(k.yol().join(AYAR_DOSYASI), bozuk).unwrap();
            assert!(Ayar::oku(k.yol()).is_err(), "{bozuk}");
        }
    }

    #[test]
    fn dalga_isareti_kullanici_klasorune_acilir() {
        let k = GeciciKlasor::yeni();
        std::fs::write(
            k.yol().join(AYAR_DOSYASI),
            "\u{feff}{\"accounts\":[{\"name\":\"a\",\"config_dir\":\"~/.claude\"}]}",
        )
        .unwrap();
        let ayar = Ayar::oku(k.yol()).unwrap();
        assert_eq!(ayar.hesaplar[0].klasor, profil().join(".claude"));
        assert_eq!(ayar.hesap_basina, 2);
    }
}
