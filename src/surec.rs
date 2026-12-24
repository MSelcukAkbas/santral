use std::ffi::c_void;
use std::fs::File;
use std::io::Read;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::Threading::{CREATE_NO_WINDOW, CREATE_SUSPENDED};

const YOKLAMA: Duration = Duration::from_millis(100);
const EN_UZUN_ADIM: Duration = Duration::from_secs(1);

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtResumeProcess(surec: HANDLE) -> i32;
}

struct Kafes(HANDLE);

impl Kafes {
    fn yeni() -> std::io::Result<Self> {
        let tutamac = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if tutamac.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        let kafes = Self(tutamac);
        let mut sinir = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        sinir.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let oldu = unsafe {
            SetInformationJobObject(
                kafes.0,
                JobObjectExtendedLimitInformation,
                (&raw const sinir).cast::<c_void>(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if oldu == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(kafes)
    }

    fn al(&self, cocuk: &Child) -> std::io::Result<()> {
        if unsafe { AssignProcessToJobObject(self.0, cocuk.as_raw_handle()) } == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }

    fn kapat(&self) {
        unsafe { TerminateJobObject(self.0, 1) };
    }
}

impl Drop for Kafes {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

pub struct Istek<'a> {
    pub program: &'a Path,
    pub argumanlar: &'a [String],
    pub klasor: &'a Path,
    pub ortam: &'a [(&'a str, String)],
    pub girdi: Option<&'a Path>,
    pub cikti: &'a Path,
    pub hata: Option<&'a Path>,
    pub sure: Duration,
}

#[derive(Debug, PartialEq)]
pub enum Bitis {
    Cikti(i32),
    Durduruldu,
    SureDoldu,
}

pub fn sessiz(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut k = Command::new(program);
    k.creation_flags(CREATE_NO_WINDOW);
    k
}

/// NEDEN: sunucu bir Claude oturumundan başlatılmışsa o oturumun değişkenleri işçiye geçer ve onu çağıranın hesabına bağlar.
fn oturum_izlerini_sil(k: &mut Command) {
    for (ad, _) in std::env::vars_os() {
        let buyuk = ad.to_string_lossy().to_uppercase();
        if ["CLAUDE", "ANTHROPIC_", "SANTRAL_"]
            .iter()
            .any(|e| buyuk.starts_with(e))
        {
            k.env_remove(&ad);
        }
    }
}

pub fn calistir(istek: &Istek, durdur: &dyn Fn() -> bool) -> std::io::Result<Bitis> {
    let cikti = File::create(istek.cikti)?;
    let hata = match istek.hata {
        Some(yol) => File::create(yol)?,
        None => cikti.try_clone()?,
    };
    let mut komut = Command::new(istek.program);
    oturum_izlerini_sil(&mut komut);
    komut
        .args(istek.argumanlar)
        .current_dir(istek.klasor)
        .envs(istek.ortam.iter().map(|(a, d)| (a, d)))
        .stdin(match istek.girdi {
            Some(yol) => Stdio::from(File::open(yol)?),
            None => Stdio::null(),
        })
        .stdout(cikti)
        .stderr(hata)
        .creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED);
    let kafes = Kafes::yeni()?;
    let mut cocuk = komut.spawn()?;
    if let Err(e) = kafes.al(&cocuk) {
        let _ = cocuk.kill();
        return Err(e);
    }
    if unsafe { NtResumeProcess(cocuk.as_raw_handle()) } < 0 {
        kafes.kapat();
        return Err(std::io::Error::other("could not resume the process"));
    }
    let mut sayac = Sayac::yeni(istek.sure);
    let bitis = loop {
        if let Some(durum) = cocuk.try_wait()? {
            break Bitis::Cikti(durum.code().unwrap_or(-1));
        }
        if durdur() {
            break Bitis::Durduruldu;
        }
        if sayac.doldu() {
            break Bitis::SureDoldu;
        }
        std::thread::sleep(YOKLAMA);
    };
    kafes.kapat();
    cocuk.wait()?;
    Ok(bitis)
}

/// NEDEN: Windows'ta Instant uykuda da ilerler; bilgisayar uyuyup uyanınca sağlam süreç süresi dolmuş görünürdü.
struct Sayac {
    kalan: Duration,
    son: Instant,
}

impl Sayac {
    fn yeni(sure: Duration) -> Self {
        Self {
            kalan: sure,
            son: Instant::now(),
        }
    }

    fn ilerlet(&mut self, gecen: Duration) {
        self.kalan = self.kalan.saturating_sub(gecen.min(EN_UZUN_ADIM));
    }

    fn doldu(&mut self) -> bool {
        let an = Instant::now();
        self.ilerlet(an - self.son);
        self.son = an;
        self.kalan.is_zero()
    }
}

/// Runs a short command and collects its output; the whole process tree is closed when the time is up.
pub fn topla(komut: &mut Command, sure: Duration) -> std::io::Result<Output> {
    let kafes = Kafes::yeni()?;
    let mut cocuk = komut
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED)
        .spawn()?;
    if let Err(e) = kafes.al(&cocuk) {
        let _ = cocuk.kill();
        return Err(e);
    }
    unsafe { NtResumeProcess(cocuk.as_raw_handle()) };
    let okuyucu = |mut kaynak: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = kaynak.read_to_end(&mut b);
            b
        })
    };
    let cikti = okuyucu(Box::new(cocuk.stdout.take().unwrap()));
    let hata = okuyucu(Box::new(cocuk.stderr.take().unwrap()));
    let mut sayac = Sayac::yeni(sure);
    let bitti = loop {
        if cocuk.try_wait()?.is_some() {
            break true;
        }
        if sayac.doldu() {
            break false;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    kafes.kapat();
    let status = cocuk.wait()?;
    let stdout = cikti.join().unwrap_or_default();
    let stderr = hata.join().unwrap_or_default();
    if !bitti {
        return Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            format!("it did not finish in {} seconds", sure.as_secs()),
        ));
    }
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::test_araclari::GeciciKlasor;

    fn kos(k: &Path, betik: &str, sure: Duration, durdur: &dyn Fn() -> bool) -> Bitis {
        calistir(
            &Istek {
                program: Path::new("powershell"),
                argumanlar: &["-NoProfile".into(), "-Command".into(), betik.into()],
                klasor: k,
                ortam: &[("DENEME", "deger".into())],
                girdi: None,
                cikti: &k.join("cikti.txt"),
                hata: None,
                sure,
            },
            durdur,
        )
        .unwrap()
    }

    #[test]
    fn cikis_kodu_ve_ortam_gecer() {
        let k = GeciciKlasor::yeni();
        let b = kos(
            k.yol(),
            "$env:DENEME; exit 7",
            Duration::from_secs(60),
            &|| false,
        );
        assert_eq!(b, Bitis::Cikti(7));
        assert!(
            std::fs::read_to_string(k.yol().join("cikti.txt"))
                .unwrap()
                .contains("deger")
        );
    }

    #[test]
    fn durdurulunca_torun_surec_de_kapanir() {
        let k = GeciciKlasor::yeni();
        let iz = k.yol().join("iz.txt");
        let betik = format!(
            "Start-Process powershell -WindowStyle Hidden -ArgumentList '-NoProfile','-Command','while(1){{Add-Content ''{}'' x; Start-Sleep -Milliseconds 100}}'; Start-Sleep 60",
            iz.display()
        );
        let b = kos(k.yol(), &betik, Duration::from_secs(60), &|| iz.exists());
        assert_eq!(b, Bitis::Durduruldu);
        std::thread::sleep(Duration::from_millis(300));
        let once = std::fs::metadata(&iz).unwrap().len();
        std::thread::sleep(Duration::from_millis(700));
        assert_eq!(std::fs::metadata(&iz).unwrap().len(), once);
    }

    #[test]
    fn uykuda_gecen_sure_sayilmaz() {
        let mut s = Sayac::yeni(Duration::from_secs(5));
        s.ilerlet(Duration::from_secs(3600));
        assert_eq!(s.kalan, Duration::from_secs(4));
        for _ in 0..4 {
            s.ilerlet(Duration::from_secs(1));
        }
        assert!(s.doldu());
    }

    #[test]
    fn toplanan_komut_ciktisini_verir_ve_asili_kalmaz() {
        let sure = Duration::from_secs(30);
        let c = topla(sessiz("cmd").args(["/c", "echo merhaba& exit 4"]), sure).unwrap();
        assert_eq!(c.status.code(), Some(4));
        assert!(String::from_utf8_lossy(&c.stdout).contains("merhaba"));
        let mut uyuyan = sessiz("powershell");
        uyuyan.args(["-NoProfile", "-Command", "Start-Sleep 60"]);
        let e = topla(&mut uyuyan, Duration::from_millis(500)).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::TimedOut);
    }

    #[test]
    fn sure_dolunca_biter() {
        let k = GeciciKlasor::yeni();
        let b = kos(
            k.yol(),
            "Start-Sleep 60",
            Duration::from_millis(500),
            &|| false,
        );
        assert_eq!(b, Bitis::SureDoldu);
    }
}
