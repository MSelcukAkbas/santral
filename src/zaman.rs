use std::time::{SystemTime, UNIX_EPOCH};

pub const DAKIKA: i64 = 60_000;

pub fn simdi() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

fn gun_sayisi(yil: i64, ay: i64, gun: i64) -> i64 {
    let y = if ay <= 2 { yil - 1 } else { yil };
    let cag = y.div_euclid(400);
    let cag_yili = y - cag * 400;
    let yil_gunu = (153 * (ay + if ay > 2 { -3 } else { 9 }) + 2) / 5 + gun - 1;
    cag * 146_097 + cag_yili * 365 + cag_yili / 4 - cag_yili / 100 + yil_gunu - 719_468
}

pub fn iso_oku(metin: &str) -> Option<i64> {
    let sayi = |bas: usize, son: usize| metin.get(bas..son)?.parse::<i64>().ok();
    let gun = gun_sayisi(sayi(0, 4)?, sayi(5, 7)?, sayi(8, 10)?);
    let saniye = gun * 86_400 + sayi(11, 13)? * 3600 + sayi(14, 16)? * 60 + sayi(17, 19)?;
    let kuyruk = metin
        .get(19..)?
        .trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    let kayma = match kuyruk.chars().next() {
        None | Some('Z') => 0,
        Some(isaret @ ('+' | '-')) => {
            let deger = kuyruk.get(1..3)?.parse::<i64>().ok()? * 3600
                + kuyruk.get(4..6)?.parse::<i64>().ok()? * 60;
            if isaret == '+' { deger } else { -deger }
        }
        Some(_) => return None,
    };
    Some((saniye - kayma) * 1000)
}

pub fn sure_metni(ms: i64) -> String {
    let dk = (ms.max(0) + DAKIKA - 1) / DAKIKA;
    match (dk / 1440, dk % 1440 / 60, dk % 60) {
        (0, 0, d) => format!("{d}m"),
        (0, s, d) => format!("{s}h {d}m"),
        (g, s, _) => format!("{g}d {s}h"),
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn iso_zamani_saat_dilimiyle_okunur() {
        assert_eq!(iso_oku("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            iso_oku("2026-12-25T05:50:00+03:00"),
            iso_oku("2026-12-25T02:50:00.943648+00:00")
        );
        assert_eq!(iso_oku("2026-12-25T02:50:00Z"), Some(1_798_167_000_000));
        assert_eq!(iso_oku("2024-02-29T00:00:00Z"), Some(1_709_164_800_000));
        assert_eq!(iso_oku("yarın"), None);
    }

    #[test]
    fn sure_kisa_yazilir() {
        assert_eq!(sure_metni(1), "1m");
        assert_eq!(sure_metni(130 * DAKIKA), "2h 10m");
        assert_eq!(sure_metni(3000 * DAKIKA), "2d 2h");
        assert_eq!(sure_metni(-5), "0m");
    }
}
