use std::path::{Path, PathBuf};
use std::process::Command;

pub fn bul(klasor: &Path) -> String {
    match std::env::var("SANTRAL_PROJECT") {
        Ok(ad) if !ad.trim().is_empty() => ad.trim().to_lowercase(),
        _ => ad_uret(&git_koku(klasor).unwrap_or_else(|| klasor.to_path_buf())),
    }
}

fn git_koku(klasor: &Path) -> Option<PathBuf> {
    let cikti = Command::new("git")
        .arg("-C")
        .arg(klasor)
        .args(["rev-parse", "--path-format=absolute", "--git-common-dir"])
        .output()
        .ok()
        .filter(|c| c.status.success())?;
    let ortak = PathBuf::from(String::from_utf8(cikti.stdout).ok()?.trim());
    if ortak.file_name()? == ".git" {
        ortak.parent().map(Path::to_path_buf)
    } else {
        Some(ortak)
    }
}

fn ad_uret(kok: &Path) -> String {
    let parcalar: Vec<String> = kok
        .components()
        .filter_map(|p| match p {
            std::path::Component::Normal(ad) => Some(ad.to_string_lossy().to_lowercase()),
            _ => None,
        })
        .collect();
    parcalar[parcalar.len().saturating_sub(2)..].join("/")
}

#[cfg(test)]
mod testler {
    use super::*;

    fn git(klasor: &Path, args: &[&str]) {
        let cikti = Command::new("git")
            .arg("-C")
            .arg(klasor)
            .args(args)
            .output()
            .unwrap();
        assert!(
            cikti.status.success(),
            "{}",
            String::from_utf8_lossy(&cikti.stderr)
        );
    }

    #[test]
    fn ayni_adli_depolar_ust_klasorle_ayrilir() {
        assert_eq!(ad_uret(Path::new("/x/Hub/Backend")), "hub/backend");
        assert_eq!(
            ad_uret(Path::new("/x/dnax-infra/backend")),
            "dnax-infra/backend"
        );
    }

    #[test]
    fn worktree_ve_alt_klasor_ana_deponun_adini_alir() {
        let kok = std::env::temp_dir().join(format!("santral-{}", std::process::id()));
        let depo = kok.join("Grup").join("Depo");
        let dal = kok.join("worktrees").join("dal");
        std::fs::create_dir_all(depo.join("alt")).unwrap();
        git(&depo, &["init", "-q"]);
        git(
            &depo,
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "ilk",
            ],
        );
        git(&depo, &["worktree", "add", "-q", dal.to_str().unwrap()]);
        let adlar = [bul(&depo), bul(&depo.join("alt")), bul(&dal)];
        std::fs::remove_dir_all(&kok).unwrap();
        assert_eq!(adlar, ["grup/depo", "grup/depo", "grup/depo"]);
    }
}
