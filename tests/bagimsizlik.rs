use std::path::{Path, PathBuf};

fn dosyalar(yol: PathBuf, hepsi: &mut Vec<PathBuf>) {
    if yol.is_dir() {
        for d in std::fs::read_dir(yol).unwrap() {
            dosyalar(d.unwrap().path(), hepsi);
        }
    } else {
        hepsi.push(yol);
    }
}

#[test]
fn baska_eklentilerin_adi_kaynakta_gecmez() {
    let kok = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut hepsi = Vec::new();
    for klasor in [
        "src",
        "plugin/hooks",
        "plugin/skills",
        "plugin/.claude-plugin",
    ] {
        dosyalar(kok.join(klasor), &mut hepsi);
    }
    assert!(hepsi.len() > 15);
    for yol in hepsi {
        let metin = std::fs::read_to_string(&yol).unwrap().to_lowercase();
        for ad in [["bek", "ci"].concat(), ["bek", "çi"].concat()] {
            assert!(!metin.contains(&ad), "{}: {ad}", yol.display());
        }
    }
}
