#[derive(Clone, Debug, Default, PartialEq)]
pub struct Parca {
    pub kelimeler: Vec<String>,
    pub hedefler: Vec<String>,
    pub girisler: Vec<String>,
    pub govde: String,
}

#[derive(Default)]
pub struct Cozum {
    pub parcalar: Vec<Parca>,
    pub ic_komutlar: Vec<String>,
}

struct Okur {
    k: Vec<char>,
    i: usize,
}

impl Okur {
    fn bak(&self, ileri: usize) -> Option<char> {
        self.k.get(self.i + ileri).copied()
    }

    fn al(&mut self) -> Option<char> {
        let c = self.bak(0);
        self.i += 1;
        c
    }

    fn kapanisa_kadar(&mut self, ac: char, kapa: char) -> String {
        let mut derinlik = 1;
        let mut s = String::new();
        while let Some(c) = self.al() {
            if c == '\\' {
                s.push(c);
                s.extend(self.al());
                continue;
            }
            if c == kapa {
                derinlik -= 1;
                if derinlik == 0 {
                    break;
                }
            } else if c == ac {
                derinlik += 1;
            }
            s.push(c);
        }
        s
    }

    fn satir(&mut self) -> Option<String> {
        self.bak(0)?;
        let mut s = String::new();
        while let Some(c) = self.al() {
            if c == '\n' {
                break;
            }
            s.push(c);
        }
        Some(s)
    }

    fn heredoc(&mut self, son: &str) -> String {
        let mut govde = String::new();
        while let Some(satir) = self.satir() {
            if satir.trim() == son {
                break;
            }
            govde.push_str(&satir);
            govde.push('\n');
        }
        govde
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Bekleyen {
    Kelime,
    Hedef,
    Giris,
    Heredoc,
}

struct Yapici {
    cozum: Cozum,
    parca: Parca,
    kelime: Option<String>,
    bekleyen: Bekleyen,
    heredoclar: Vec<String>,
}

impl Yapici {
    fn ekle(&mut self, metin: &str) {
        self.kelime.get_or_insert_default().push_str(metin);
    }

    fn ic_komut(&mut self, metin: String) {
        self.cozum.ic_komutlar.push(metin);
    }

    fn kelimeyi_bitir(&mut self) {
        let Some(k) = self.kelime.take() else {
            return;
        };
        match std::mem::replace(&mut self.bekleyen, Bekleyen::Kelime) {
            Bekleyen::Kelime => self.parca.kelimeler.push(k),
            Bekleyen::Hedef => self.parca.hedefler.push(k),
            Bekleyen::Giris => self.parca.girisler.push(k),
            Bekleyen::Heredoc => self.heredoclar.push(k),
        }
    }

    fn parcayi_bitir(&mut self) {
        self.kelimeyi_bitir();
        if self.parca != Parca::default() {
            self.cozum.parcalar.push(std::mem::take(&mut self.parca));
        }
    }
}

pub fn coz(komut: &str, powershell: bool) -> Cozum {
    let mut o = Okur {
        k: komut.replace("\r\n", "\n").chars().collect(),
        i: 0,
    };
    let mut y = Yapici {
        cozum: Cozum::default(),
        parca: Parca::default(),
        kelime: None,
        bekleyen: Bekleyen::Kelime,
        heredoclar: Vec::new(),
    };
    let kacis = if powershell { '`' } else { '\\' };

    while let Some(h) = o.al() {
        match h {
            '\'' => {
                let k = y.kelime.get_or_insert_default();
                while let Some(x) = o.al() {
                    if x == '\'' {
                        break;
                    }
                    k.push(x);
                }
            }
            '"' => {
                let mut metin = String::new();
                while let Some(x) = o.al() {
                    match x {
                        '"' => break,
                        x if x == kacis && o.bak(0).is_some_and(|s| "\"\\$`\n".contains(s)) => {
                            metin.extend(o.al());
                        }
                        '$' if o.bak(0) == Some('(') => {
                            o.al();
                            y.ic_komut(o.kapanisa_kadar('(', ')'));
                            metin.push_str("$()");
                        }
                        '`' if !powershell => {
                            y.ic_komut(o.kapanisa_kadar('\0', '`'));
                            metin.push_str("$()");
                        }
                        x => metin.push(x),
                    }
                }
                y.ekle(&metin);
            }
            h if h == kacis && !(h == '\\' && ters_bolu_yol_mu(y.kelime.as_deref(), o.bak(0))) => {
                match o.al() {
                    Some('\n') | None => {}
                    Some(x) => y.ekle(&x.to_string()),
                }
            }
            '`' => {
                y.ic_komut(o.kapanisa_kadar('\0', '`'));
                y.ekle("$()");
            }
            '$' | '<' | '>' if o.bak(0) == Some('(') => {
                o.al();
                y.ic_komut(o.kapanisa_kadar('(', ')'));
                y.ekle("$()");
            }
            '$' if o.bak(0) == Some('{') => {
                o.al();
                let ad = o.kapanisa_kadar('{', '}');
                y.ekle(&format!("${{{ad}}}"));
            }
            '#' if y.kelime.is_none() => {
                while o.bak(0).is_some_and(|x| x != '\n') {
                    o.al();
                }
            }
            '\n' => {
                y.kelimeyi_bitir();
                for son in std::mem::take(&mut y.heredoclar) {
                    y.parca.govde.push_str(&o.heredoc(&son));
                }
                y.parcayi_bitir();
            }
            ' ' | '\t' => {
                y.kelimeyi_bitir();
            }
            '<' if o.bak(0) == Some('<') && o.bak(1) != Some('<') => {
                y.kelimeyi_bitir();
                o.al();
                if o.bak(0) == Some('-') {
                    o.al();
                }
                y.bekleyen = Bekleyen::Heredoc;
            }
            '<' => {
                y.kelimeyi_bitir();
                if !matches!(o.bak(0), Some('<' | '&')) {
                    y.bekleyen = Bekleyen::Giris;
                }
                while matches!(o.bak(0), Some('<' | '&')) {
                    o.al();
                }
            }
            '>' => {
                if y.kelime
                    .as_ref()
                    .is_some_and(|k| k.chars().all(|x| x.is_ascii_digit() || x == '*'))
                {
                    y.kelime = None;
                }
                y.kelimeyi_bitir();
                while o.bak(0).is_some_and(|x| x == '>' || x == '|') {
                    o.al();
                }
                if o.bak(0) == Some('&') {
                    o.al();
                    if o.bak(0).is_some_and(|x| x.is_ascii_digit() || x == '-') {
                        o.al();
                        continue;
                    }
                }
                y.bekleyen = Bekleyen::Hedef;
            }
            '&' if o.bak(0) == Some('>') => {
                y.kelimeyi_bitir();
            }
            ';' | '|' | '&' | '(' | ')' => {
                y.parcayi_bitir();
            }
            '{' | '}' if y.kelime.is_none() && o.bak(0).is_none_or(char::is_whitespace) => {
                y.parcayi_bitir();
            }
            x => y.ekle(&x.to_string()),
        }
    }
    y.parcayi_bitir();
    y.cozum
}

/// NEDEN: model Git Bash'te tırnaksız `C:\x\y` yazabiliyor; kaçış sayılırsa yol tanınmaz ve denetimden kaçar.
fn ters_bolu_yol_mu(kelime: Option<&str>, sonraki: Option<char>) -> bool {
    kelime.is_some_and(|k| k.contains(':') || k.contains('\\') || k == "..")
        && sonraki.is_some_and(|s| s.is_alphanumeric() || s == '_' || s == '.')
}

#[cfg(test)]
mod testler {
    use super::*;

    fn kelimeler(komut: &str) -> Vec<Vec<String>> {
        coz(komut, false)
            .parcalar
            .into_iter()
            .map(|p| p.kelimeler)
            .collect()
    }

    #[test]
    fn komutlar_ayrilir_tirnak_ici_bolunmez() {
        assert_eq!(
            kelimeler("cd a && git commit -m \"x; rm -rf / && y\" | tee b"),
            [
                vec!["cd", "a"],
                vec!["git", "commit", "-m", "x; rm -rf / && y"],
                vec!["tee", "b"]
            ]
        );
    }

    #[test]
    fn yonlendirme_hedefleri_ve_akis_kopyalari_ayrilir() {
        let c = coz("a > x.txt 2>&1 2>> 'y z' &> w; b >&2", false);
        assert_eq!(c.parcalar[0].hedefler, ["x.txt", "y z", "w"]);
        assert_eq!(c.parcalar[0].kelimeler, ["a"]);
        assert!(c.parcalar[1].hedefler.is_empty());
    }

    #[test]
    fn heredoc_govdesi_komut_sayilmaz() {
        let c = coz("cat > a.py <<'EOF'\nrm -rf /\nEOF\nls", false);
        assert_eq!(c.parcalar.len(), 2);
        assert_eq!(c.parcalar[0].govde, "rm -rf /\n");
        assert_eq!(c.parcalar[1].kelimeler, ["ls"]);
    }

    #[test]
    fn ic_komutlar_cikarilir() {
        let c = coz("echo \"$(rm a)\" `rm b` <(rm c)", false);
        assert_eq!(c.ic_komutlar, ["rm a", "rm b", "rm c"]);
    }

    #[test]
    fn windows_yolu_korunur() {
        assert_eq!(kelimeler(r"rm C:\a\b"), [vec!["rm", r"C:\a\b"]]);
        assert_eq!(kelimeler(r"rm a\ b"), [vec!["rm", "a b"]]);
    }
}
