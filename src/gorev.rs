use rmcp::schemars;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;

const TALIMAT: &str = include_str!("isci-talimati.md");
const OKUMA_ARACLARI: [&str; 4] = ["Read", "Grep", "Glob", "Bash"];

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum Rol {
    Researcher,
    Tester,
    Coder,
    Reviewer,
}

#[derive(
    Clone, Copy, Debug, PartialEq, PartialOrd, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum Efor {
    Low,
    Medium,
    High,
}

impl Efor {
    pub fn ad(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

impl Rol {
    pub fn ad(self) -> &'static str {
        match self {
            Self::Researcher => "researcher",
            Self::Tester => "tester",
            Self::Coder => "coder",
            Self::Reviewer => "reviewer",
        }
    }

    pub fn model(self) -> &'static str {
        match self {
            Self::Researcher => "haiku",
            Self::Coder => "sonnet",
            Self::Tester | Self::Reviewer => "opus",
        }
    }

    pub fn yazar(self) -> bool {
        matches!(self, Self::Tester | Self::Coder)
    }

    /// Opus roles always run on low effort: higher levels cost much more without better results.
    pub fn efor(self, istenen: Option<Efor>) -> Efor {
        match self {
            Self::Tester | Self::Reviewer => Efor::Low,
            Self::Researcher | Self::Coder => istenen.unwrap_or(Efor::Medium),
        }
    }

    /// NEDEN: web yalnızca araştırmacıda; dış sayfadaki istem enjeksiyonu yazan role ulaşmasın.
    pub fn araclar(self) -> Vec<&'static str> {
        let ek: &[&str] = match self {
            Self::Researcher => &["WebSearch", "WebFetch"],
            Self::Tester | Self::Coder => &["Edit", "Write"],
            Self::Reviewer => &[],
        };
        [&OKUMA_ARACLARI, ek].concat()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Amac {
    #[serde(rename = "what")]
    pub ne: String,
    #[serde(rename = "why")]
    pub neden: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Bilinen {
    /// `file:line` or another exact place.
    #[serde(rename = "where")]
    pub yer: String,
    #[serde(rename = "note")]
    pub not: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Kapsam {
    /// Files or folders the worker may change, relative to the project.
    #[serde(rename = "touch")]
    pub dokun: Vec<String>,
    /// Files or folders it must leave alone.
    #[serde(rename = "avoid")]
    pub dokunma: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Girdiler {
    /// Commit that holds the tests the coder must pass.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub test_commit: Option<String>,
    /// Test files the coder may not change.
    #[serde(rename = "test_paths", skip_serializing_if = "Vec::is_empty")]
    pub test_yollari: Vec<String>,
    /// Start of the range to review, or the commit a new worktree starts from.
    #[serde(rename = "base_commit", skip_serializing_if = "Option::is_none")]
    pub taban: Option<String>,
    /// Existing worktree to work in. Without it a writing role gets a new one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Adim {
    /// coder or reviewer
    #[serde(rename = "role")]
    pub rol: Rol,
    #[serde(rename = "scope", default)]
    pub kapsam: Kapsam,
    #[serde(rename = "effort", default)]
    pub efor: Option<Efor>,
    #[serde(rename = "known", default)]
    pub bilinenler: Vec<Bilinen>,
    #[serde(rename = "dont", default)]
    pub yapma: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Gorev {
    #[serde(rename = "role")]
    pub rol: Rol,
    /// Absolute path of the project. A Git repository, except for a researcher.
    #[serde(rename = "project", default, skip_serializing_if = "Option::is_none")]
    pub proje: Option<String>,
    #[serde(rename = "goal", default, skip_serializing_if = "Option::is_none")]
    pub amac: Option<Amac>,
    /// What you already know, so the worker does not search again.
    #[serde(rename = "known", default, skip_serializing_if = "Vec::is_empty")]
    pub bilinenler: Vec<Bilinen>,
    #[serde(rename = "scope", default)]
    pub kapsam: Kapsam,
    /// Things the worker must not do.
    #[serde(rename = "dont", default, skip_serializing_if = "Vec::is_empty")]
    pub yapma: Vec<String>,
    /// Measurable acceptance items. Required except for a researcher.
    #[serde(rename = "accept", default, skip_serializing_if = "Vec::is_empty")]
    pub kabul: Vec<String>,
    /// Bash command that proves the work. Santral runs it itself: it must fail after a tester and pass after a coder.
    #[serde(rename = "verify", default, skip_serializing_if = "Option::is_none")]
    pub dogrulama: Option<String>,
    #[serde(rename = "inputs", default)]
    pub girdiler: Girdiler,
    /// Only for researcher and coder; testers and reviewers always run on low.
    #[serde(rename = "effort", default, skip_serializing_if = "Option::is_none")]
    pub efor: Option<Efor>,
    /// Ordered steps of the whole work; every worker in the chain sees them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plan: Vec<String>,
    /// Steps that start on their own once this job is accepted, in the order tester, coder, reviewer. They inherit project, goal, accept, verify and inputs. You get one notice, when the chain ends or stops.
    #[serde(rename = "chain", default, skip_serializing_if = "Vec::is_empty")]
    pub zincir: Vec<Adim>,
    /// Id of an accepted job to build on: project, goal, accept, verify and inputs come from it.
    #[serde(rename = "after", default, skip_serializing_if = "Option::is_none")]
    pub onceki: Option<String>,
    /// Id of a finished job to continue in the same worker session and worktree, for example after a rejection. Needs the same role and an instruction; the rest comes from that job.
    #[serde(rename = "resume", default, skip_serializing_if = "Option::is_none")]
    pub devam: Option<String>,
    /// Only with resume: what to fix or do next.
    #[serde(
        rename = "instruction",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub talimat: Option<String>,
}

fn dolu(metin: &Option<String>) -> bool {
    metin.as_ref().is_some_and(|m| !m.trim().is_empty())
}

impl Gorev {
    pub fn denetle(&self) -> Vec<String> {
        let mut h = Vec::new();
        let mut ekle = |kosul: bool, metin: &str| {
            if kosul {
                h.push(metin.to_string());
            }
        };
        let g = &self.girdiler;
        ekle(!dolu(&self.proje), "project: missing");
        ekle(
            self.proje
                .as_ref()
                .is_some_and(|p| !Path::new(p).is_absolute()),
            "project: must be an absolute path",
        );
        ekle(
            self.amac
                .as_ref()
                .is_none_or(|a| a.ne.trim().is_empty() || a.neden.trim().is_empty()),
            "goal: what and why are required",
        );
        ekle(
            self.rol != Rol::Researcher && !self.kabul.iter().any(|k| !k.trim().is_empty()),
            "accept: at least one item",
        );
        ekle(
            self.rol.yazar() && self.kapsam.dokun.is_empty(),
            "scope.touch: at least one path",
        );
        ekle(
            self.rol.yazar() && !dolu(&self.dogrulama),
            "verify: missing",
        );
        ekle(
            self.rol == Rol::Coder && g.test_commit.is_some() == g.test_yollari.is_empty(),
            "inputs: test_commit and test_paths go together",
        );
        ekle(
            self.rol == Rol::Coder && g.test_commit.is_some() && g.worktree.is_none(),
            "inputs.worktree: give the tester's worktree",
        );
        ekle(
            self.rol == Rol::Reviewer && !dolu(&g.taban),
            "inputs.base_commit: missing",
        );
        ekle(
            [&g.test_commit, &g.taban]
                .into_iter()
                .flatten()
                .any(|c| !commit_mi(c)),
            "inputs: a commit must be a hash, branch or tag name",
        );
        ekle(
            !self.zincir.is_empty() && !self.rol.yazar(),
            "chain: only a tester or coder job can start one",
        );
        let mut onceki = self.rol;
        for a in &self.zincir {
            ekle(
                a.rol <= onceki,
                "chain: the order is tester, coder, reviewer",
            );
            ekle(
                a.rol == Rol::Coder && a.kapsam.dokun.is_empty(),
                "chain: the coder step needs scope.touch",
            );
            onceki = a.rol;
        }
        h
    }

    pub fn proje(&self) -> &Path {
        Path::new(self.proje.as_deref().unwrap_or_default())
    }

    pub fn devral(mut self, onceki: &Self, sonuc: &Value) -> Self {
        self.proje = self.proje.or_else(|| onceki.proje.clone());
        self.amac = self.amac.or_else(|| onceki.amac.clone());
        self.dogrulama = self.dogrulama.or_else(|| onceki.dogrulama.clone());
        if self.kabul.is_empty() {
            self.kabul.clone_from(&onceki.kabul);
        }
        let metin = |ad: &str| sonuc[ad].as_str().map(str::to_string);
        let (yeni, eski) = (&mut self.girdiler, &onceki.girdiler);
        yeni.worktree = yeni.worktree.take().or_else(|| metin("worktree"));
        yeni.taban = yeni
            .taban
            .take()
            .or_else(|| eski.taban.clone())
            .or_else(|| metin("base_commit"));
        if yeni.test_commit.is_none() && yeni.test_yollari.is_empty() {
            yeni.test_commit = metin("test_commit").or_else(|| eski.test_commit.clone());
            yeni.test_yollari = sonuc["test_paths"].as_array().map_or_else(
                || eski.test_yollari.clone(),
                |l| {
                    l.iter()
                        .filter_map(|y| y.as_str().map(str::to_string))
                        .collect()
                },
            );
        }
        self
    }

    pub fn sonraki(&self, sonuc: &Value) -> Option<Self> {
        let (adim, kalan) = self.zincir.split_first()?;
        let yeni = Self {
            rol: adim.rol,
            proje: None,
            amac: None,
            bilinenler: adim.bilinenler.clone(),
            kapsam: adim.kapsam.clone(),
            yapma: adim.yapma.clone(),
            kabul: Vec::new(),
            dogrulama: None,
            girdiler: Girdiler::default(),
            efor: adim.efor,
            plan: self.plan.clone(),
            zincir: kalan.to_vec(),
            onceki: None,
            devam: None,
            talimat: None,
        };
        Some(yeni.devral(self, sonuc))
    }

    pub fn mesaj(&self, notlar: &[String]) -> String {
        let mut m = String::new();
        let mut bolum = |ad: &str, satirlar: Vec<String>| {
            if !satirlar.is_empty() {
                m.push_str(&format!("<{ad}>\n{}\n</{ad}>\n", satirlar.join("\n")));
            }
        };
        let madde = |l: &[String]| l.iter().map(|x| format!("- {x}")).collect::<Vec<_>>();
        let sirali = |l: &[String]| {
            l.iter()
                .enumerate()
                .map(|(i, x)| format!("{}. {x}", i + 1))
                .collect::<Vec<_>>()
        };
        bolum(
            "known",
            self.bilinenler
                .iter()
                .map(|b| format!("- {}: {}", b.yer, b.not))
                .chain(madde(notlar))
                .collect(),
        );
        let mut kapsam = Vec::new();
        if !self.kapsam.dokun.is_empty() {
            kapsam.push(format!("Touch: {}", self.kapsam.dokun.join(", ")));
        }
        if !self.kapsam.dokunma.is_empty() {
            kapsam.push(format!("Leave alone: {}", self.kapsam.dokunma.join(", ")));
        }
        bolum("scope", kapsam);
        bolum("dont", madde(&self.yapma));
        bolum("verify", self.dogrulama.iter().cloned().collect());
        bolum("plan", sirali(&self.plan));
        if let Some(a) = &self.amac {
            bolum(
                "goal",
                vec![format!("What: {}", a.ne), format!("Why: {}", a.neden)],
            );
        }
        bolum("accept", sirali(&self.kabul));
        m
    }
}

fn commit_mi(ad: &str) -> bool {
    !ad.is_empty()
        && !ad.starts_with('-')
        && ad
            .chars()
            .all(|c| c.is_alphanumeric() || "/._-~^@".contains(c))
}

fn talimat_bolumu(ad: &str) -> &'static str {
    TALIMAT
        .split("## ")
        .find_map(|b| b.strip_prefix(ad)?.strip_prefix(['\n', '\r']))
        .map(str::trim)
        .unwrap_or_default()
}

pub fn sistem_talimati(rol: Rol, proje_kurallari: Option<&str>) -> String {
    let mut s = format!(
        "{}\n\nYour role is {}. {}",
        talimat_bolumu("common"),
        rol.ad(),
        talimat_bolumu(rol.ad())
    );
    if let Some(k) = proje_kurallari.map(str::trim).filter(|k| !k.is_empty()) {
        s.push_str(&format!("\n\nProject rules (its CLAUDE.md):\n{k}"));
    }
    s
}

pub fn cikti_semasi(rol: Rol) -> Value {
    let metin = json!({"type": "string"});
    let nesne = |alanlar: Value| {
        let zorunlu: Vec<String> = alanlar.as_object().unwrap().keys().cloned().collect();
        json!({"type": "object", "properties": alanlar, "required": zorunlu})
    };
    let liste = |oge: Value| json!({"type": "array", "items": oge});
    let mut alanlar = json!({
        "status": {"type": "string", "enum": ["done", "partial", "blocked", "failed"]},
        "summary": metin,
        "problems": liste(metin.clone()),
    });
    let ek = match rol {
        Rol::Researcher => json!({"findings": liste(nesne(json!({
            "where": metin, "kind": {"type": "string", "enum": ["observation", "inference"]}, "note": metin
        })))}),
        Rol::Tester => json!({
            "tests": liste(nesne(json!({"accept_item": {"type": "integer"}, "path": metin, "name": metin}))),
            "failing_for_the_right_reason": nesne(json!({"confirmed": {"type": "boolean"}, "why": metin})),
        }),
        Rol::Coder => {
            json!({"verification": nesne(json!({"passed": {"type": "boolean"}, "note": metin}))})
        }
        Rol::Reviewer => json!({
            "decision": {"type": "string", "enum": ["approve", "request_changes"]},
            "findings": liste(nesne(json!({
                "severity": {"type": "string", "enum": ["high", "medium", "low"]},
                "where": metin, "problem": metin, "scenario": metin
            }))),
        }),
    };
    alanlar
        .as_object_mut()
        .unwrap()
        .extend(ek.as_object().unwrap().clone());
    nesne(alanlar)
}

#[derive(Deserialize)]
struct TesterCiktisi {
    tests: Vec<TestKaydi>,
    failing_for_the_right_reason: Kirmizi,
}

#[derive(Deserialize)]
struct TestKaydi {
    accept_item: usize,
}

#[derive(Deserialize)]
struct Kirmizi {
    confirmed: bool,
}

#[derive(Deserialize)]
struct ReviewerCiktisi {
    decision: String,
    findings: Vec<Bulgu>,
}

#[derive(Deserialize)]
struct Bulgu {
    severity: String,
}

pub fn cikti_denetle(g: &Gorev, cikti: &Value) -> Vec<String> {
    let mut ret = Vec::new();
    let bozuk = |e: serde_json::Error| vec![format!("the output has the wrong shape: {e}")];
    match g.rol {
        Rol::Tester => {
            let c = match serde_json::from_value::<TesterCiktisi>(cikti.clone()) {
                Ok(c) => c,
                Err(e) => return bozuk(e),
            };
            let eksik: Vec<String> = (1..=g.kabul.len())
                .filter(|i| !c.tests.iter().any(|t| t.accept_item == *i))
                .map(|i| i.to_string())
                .collect();
            if !eksik.is_empty() {
                ret.push(format!("accept items without a test: {}", eksik.join(", ")));
            }
            if !c.failing_for_the_right_reason.confirmed {
                ret.push(
                    "the worker did not confirm that the tests fail for the right reason".into(),
                );
            }
        }
        Rol::Reviewer => {
            let c = match serde_json::from_value::<ReviewerCiktisi>(cikti.clone()) {
                Ok(c) => c,
                Err(e) => return bozuk(e),
            };
            if c.decision != "approve" {
                ret.push("the reviewer asks for changes".into());
            } else if c.findings.iter().any(|b| b.severity == "high") {
                ret.push("the reviewer approved in spite of a high severity finding".into());
            }
        }
        Rol::Researcher | Rol::Coder => {}
    }
    ret
}

pub fn test_ayari_mi(yol: &str) -> bool {
    let ad = yol.rsplit('/').next().unwrap_or(yol);
    ["conftest.py", "pytest.ini"].contains(&ad)
        || ["jest.config.", "vitest.config.", "playwright.config."]
            .iter()
            .any(|b| ad.starts_with(b))
}

pub fn kapsam_disi(g: &Gorev, degisen: &[String]) -> Vec<String> {
    let kok = duzle(&g.proje().to_string_lossy());
    let izinli: Vec<String> = g
        .kapsam
        .dokun
        .iter()
        .map(|y| {
            let y = duzle(y);
            y.strip_prefix(&format!("{kok}/"))
                .map(str::to_string)
                .unwrap_or(y)
        })
        .collect();
    degisen
        .iter()
        .filter(|d| {
            let d = d.to_lowercase();
            !izinli
                .iter()
                .any(|y| y.is_empty() || y == "." || d == *y || d.starts_with(&format!("{y}/")))
        })
        .cloned()
        .collect()
}

fn duzle(yol: &str) -> String {
    let y = yol.trim().replace('\\', "/").to_lowercase();
    y.trim_start_matches("./").trim_end_matches('/').to_string()
}

#[cfg(test)]
mod testler {
    use super::*;

    fn gorev(ek: Value) -> Gorev {
        let mut v = json!({
            "role": "tester", "project": "C:/p", "goal": {"what": "w", "why": "y"},
            "accept": ["bir", "iki"], "verify": "true", "scope": {"touch": ["tests"]}
        });
        v.as_object_mut()
            .unwrap()
            .extend(ek.as_object().unwrap().clone());
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn eksik_alanlar_adiyla_bildirilir() {
        assert!(gorev(json!({})).denetle().is_empty());
        let bos: Gorev = serde_json::from_value(json!({"role": "coder"})).unwrap();
        let h = bos.denetle().join("\n");
        for alan in ["project", "goal", "accept", "scope.touch", "verify"] {
            assert!(h.contains(alan), "{alan}: {h}");
        }
        let arastirma =
            json!({"role": "researcher", "project": "C:/p", "goal": {"what": "w", "why": "y"}});
        let arastirma: Gorev = serde_json::from_value(arastirma).unwrap();
        assert!(arastirma.denetle().is_empty());
        assert!(serde_json::from_value::<Gorev>(json!({"role": "tester", "xx": 1})).is_err());
    }

    #[test]
    fn commit_yerine_git_secenegi_verilemez() {
        let g = gorev(json!({"role": "reviewer", "inputs": {"base_commit": "--output=x"}}));
        assert!(!g.denetle().is_empty());
        let g = gorev(json!({"role": "reviewer", "inputs": {"base_commit": "HEAD~2"}}));
        assert!(g.denetle().is_empty());
    }

    #[test]
    fn zincir_sirasi_denetlenir() {
        let g = gorev(
            json!({"chain": [{"role": "coder", "scope": {"touch": ["src"]}}, {"role": "reviewer"}]}),
        );
        assert!(g.denetle().is_empty());
        for bozuk in [
            json!([{"role": "reviewer"}, {"role": "coder", "scope": {"touch": ["src"]}}]),
            json!([{"role": "coder"}]),
            json!([{"role": "tester"}]),
        ] {
            assert!(!gorev(json!({"chain": bozuk})).denetle().is_empty());
        }
    }

    #[test]
    fn zincir_adimi_onceki_isin_sonucunu_devralir() {
        let g = gorev(
            json!({"plan": ["a"], "chain": [{"role": "coder", "scope": {"touch": ["src"]}}, {"role": "reviewer"}]}),
        );
        let sonuc = json!({"worktree": "C:/wt", "base_commit": "b0", "test_commit": "t1", "test_paths": ["tests/a.rs"]});
        let c = g.sonraki(&sonuc).unwrap();
        assert!(c.denetle().is_empty(), "{:?}", c.denetle());
        assert_eq!(c.girdiler.worktree.as_deref(), Some("C:/wt"));
        assert_eq!(c.girdiler.test_yollari, ["tests/a.rs"]);
        assert_eq!((c.kabul.len(), c.plan.len(), c.zincir.len()), (2, 1, 1));
        let r = c
            .sonraki(&json!({"worktree": "C:/wt", "base_commit": "t1"}))
            .unwrap();
        assert_eq!(r.girdiler.taban.as_deref(), Some("b0"));
        assert!(r.denetle().is_empty() && r.sonraki(&json!({})).is_none());
    }

    #[test]
    fn opus_rolleri_dusuk_eforda_kalir_web_yalniz_arastirmacida() {
        assert_eq!(Rol::Reviewer.efor(Some(Efor::High)), Efor::Low);
        assert_eq!(Rol::Coder.efor(Some(Efor::High)), Efor::High);
        assert_eq!(Rol::Coder.efor(None), Efor::Medium);
        assert!(Rol::Researcher.araclar().contains(&"WebFetch"));
        for r in [Rol::Tester, Rol::Coder, Rol::Reviewer] {
            assert!(!r.araclar().contains(&"WebFetch"));
        }
        assert!(!Rol::Reviewer.araclar().contains(&"Write"));
    }

    #[test]
    fn talimat_yalniz_kendi_rolunu_ve_proje_kurallarini_tasir() {
        for rol in [Rol::Researcher, Rol::Tester, Rol::Coder, Rol::Reviewer] {
            assert!(talimat_bolumu(rol.ad()).len() > 100, "{rol:?}");
        }
        let s = sistem_talimati(Rol::Coder, Some("proje kuralı"));
        assert!(s.contains("Conventional Commits") && s.contains("proje kuralı"));
        assert!(!s.contains("Arrange, act") && !s.contains("## "));
    }

    #[test]
    fn mesajda_amac_ve_kabul_sonda_durur() {
        let m = gorev(json!({"known": [{"where": "a:1", "note": "n"}], "plan": ["p"]}))
            .mesaj(&["ek".into()]);
        assert!(m.starts_with("<known>\n- a:1: n\n- ek\n</known>"));
        assert!(m.trim_end().ends_with("1. bir\n2. iki\n</accept>"));
    }

    #[test]
    fn cikti_kurallari_rol_basina_uygulanir() {
        let g = gorev(json!({}));
        let c = |ogeler: Value, onay: bool| json!({"tests": ogeler, "failing_for_the_right_reason": {"confirmed": onay, "why": ""}});
        let test = |i| json!({"accept_item": i, "path": "a", "name": "b"});
        assert!(cikti_denetle(&g, &c(json!([test(1), test(2)]), true)).is_empty());
        assert_eq!(cikti_denetle(&g, &c(json!([test(1)]), false)).len(), 2);
        assert_eq!(cikti_denetle(&g, &json!({})).len(), 1);
        let r = gorev(json!({"role": "reviewer"}));
        let c =
            |karar: &str, onem: &str| json!({"decision": karar, "findings": [{"severity": onem}]});
        assert!(cikti_denetle(&r, &c("approve", "low")).is_empty());
        assert_eq!(cikti_denetle(&r, &c("approve", "high")).len(), 1);
        assert_eq!(cikti_denetle(&r, &c("request_changes", "low")).len(), 1);
    }

    #[test]
    fn kapsam_disi_dosya_ve_test_ayari_bulunur() {
        let g = gorev(json!({"scope": {"touch": ["C:\\p\\Src\\", "./a.txt"]}}));
        let d = ["src/x.rs", "a.txt", "srcx/y.rs"].map(String::from);
        assert_eq!(kapsam_disi(&g, &d), ["srcx/y.rs"]);
        assert!(test_ayari_mi("a/jest.config.ts") && test_ayari_mi("conftest.py"));
        assert!(!test_ayari_mi("a/config.ts"));
    }
}
