use crate::surec::{sessiz, topla};
use std::path::{Path, PathBuf};
use std::time::Duration;

const GIT_SURESI: Duration = Duration::from_secs(600);

pub fn git(klasor: &Path, argumanlar: &[&str]) -> Result<String, String> {
    let mut komut = sessiz("git");
    komut
        .args([
            "-c",
            "core.longpaths=true",
            "-c",
            "core.quotepath=false",
            "-C",
        ])
        .arg(klasor)
        .args(argumanlar)
        .env("GIT_TERMINAL_PROMPT", "0");
    let c =
        topla(&mut komut, GIT_SURESI).map_err(|e| format!("git {}: {e}", argumanlar.join(" ")))?;
    if !c.status.success() {
        return Err(format!(
            "git {}: {}",
            argumanlar.join(" "),
            String::from_utf8_lossy(&c.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&c.stdout).trim_end().to_string())
}

pub fn satirlar(metin: &str) -> Vec<String> {
    metin
        .lines()
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

pub fn bas(klasor: &Path) -> Result<String, String> {
    git(klasor, &["rev-parse", "HEAD"])
}

pub fn worktree_ac(proje: &Path, hedef: &Path, dal: &str, taban: &str) -> Result<(), String> {
    if let Some(ust) = hedef.parent() {
        std::fs::create_dir_all(ust).map_err(|e| format!("{}: {e}", ust.display()))?;
    }
    let hedef = hedef
        .to_str()
        .ok_or("The worktree path is not valid text")?;
    git(proje, &["worktree", "add", "-b", dal, hedef, taban]).map(drop)
}

pub fn commit_coz(klasor: &Path, ad: &str) -> Result<String, String> {
    git(
        klasor,
        &["rev-parse", "--verify", &format!("{ad}^{{commit}}")],
    )
}

/// Only for a worktree that Santral created itself and in which no worker has started yet.
pub fn yarim_worktree_sil(proje: &Path, hedef: &Path, dal: &str) {
    let yol = hedef.to_string_lossy();
    let _ = git(proje, &["worktree", "unlock", &yol]);
    let _ = git(proje, &["worktree", "remove", "--force", &yol]);
    let _ = git(proje, &["worktree", "prune"]);
    let _ = git(proje, &["branch", "-D", dal]);
}

fn node_modules_bul(kok: &Path, goreli: &Path, derinlik: usize, bulunan: &mut Vec<PathBuf>) {
    let Ok(liste) = std::fs::read_dir(kok.join(goreli)) else {
        return;
    };
    for oge in liste.flatten() {
        let ad = oge.file_name();
        if ad == ".git" || !oge.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let yol = goreli.join(&ad);
        if ad == "node_modules" {
            bulunan.push(yol);
        } else if derinlik > 1 {
            node_modules_bul(kok, &yol, derinlik - 1, bulunan);
        }
    }
}

/// NEDEN: worktree, .gitignore'daki node_modules'u taşımaz; junction kopyasız ve yönetici izni istemeden bağlar.
pub fn bagimlilik_bagla(proje: &Path, worktree: &Path) -> Vec<PathBuf> {
    let mut bulunan = Vec::new();
    node_modules_bul(proje, Path::new(""), 3, &mut bulunan);
    bulunan.retain(|goreli| {
        let hedef = worktree.join(goreli);
        hedef.symlink_metadata().is_err()
            && hedef.parent().is_some_and(Path::exists)
            && sessiz("cmd")
                .args(["/c", "mklink", "/J"])
                .arg(ters_bolu(&hedef))
                .arg(ters_bolu(&proje.join(goreli)))
                .output()
                .is_ok_and(|c| c.status.success())
    });
    bulunan
}

fn ters_bolu(yol: &Path) -> String {
    yol.display().to_string().replace('/', "\\")
}

fn baglanti_mi(yol: &Path) -> bool {
    yol.symlink_metadata()
        .is_ok_and(|m| m.file_type().is_symlink())
}

pub fn bagimlilik_coz(worktree: &Path, bagli: &[PathBuf]) {
    for goreli in bagli {
        let yol = worktree.join(goreli);
        if baglanti_mi(&yol) {
            let _ = std::fs::remove_dir(&yol);
        }
    }
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::test_araclari::GeciciKlasor;

    #[test]
    fn baglanan_node_modules_cozulunce_asil_dosyalar_kalir() {
        let k = GeciciKlasor::yeni();
        let (proje, wt) = (k.yol().join("proje"), k.yol().join("wt"));
        std::fs::create_dir_all(proje.join("app/node_modules/x")).unwrap();
        std::fs::write(proje.join("app/node_modules/x/a.js"), "1").unwrap();
        std::fs::create_dir_all(wt.join("app")).unwrap();
        let bagli = bagimlilik_bagla(&proje, &wt);
        assert_eq!(bagli, [PathBuf::from("app").join("node_modules")]);
        assert!(wt.join("app/node_modules/x/a.js").exists());
        assert!(bagimlilik_bagla(&proje, &wt).is_empty());
        bagimlilik_coz(&wt, &bagli);
        assert!(!wt.join("app/node_modules").exists());
        assert!(proje.join("app/node_modules/x/a.js").exists());
    }

    #[test]
    fn worktreenin_kendi_node_modules_klasorune_dokunulmaz() {
        let k = GeciciKlasor::yeni();
        let (proje, wt) = (k.yol().join("proje"), k.yol().join("wt"));
        for kok in [&proje, &wt] {
            std::fs::create_dir_all(kok.join("node_modules")).unwrap();
        }
        assert!(bagimlilik_bagla(&proje, &wt).is_empty());
        bagimlilik_coz(&wt, &["node_modules".into()]);
        assert!(wt.join("node_modules").exists());
    }
}
