use santral::depo::Depo;
use santral::sunucu::{self, ANAHTAR_BASLIGI};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::thread;

pub const ANAHTAR: &str = "deneme-anahtari";

pub struct Klasor(PathBuf);

impl Klasor {
    pub fn yeni() -> Self {
        let yol =
            std::env::temp_dir().join(format!("santral-ent-{}", santral::rastgele::onaltilik(8)));
        std::fs::create_dir_all(&yol).unwrap();
        Self(yol)
    }

    pub fn yol(&self) -> &Path {
        &self.0
    }
}

impl Drop for Klasor {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub struct Sunucu {
    pub kok: String,
}

impl Sunucu {
    pub fn baslat(ev: &Path) -> Self {
        let (gonder, al) = std::sync::mpsc::channel();
        let ev = ev.to_path_buf();
        thread::spawn(move || {
            tokio::runtime::Runtime::new().unwrap().block_on(async {
                let dinleyici = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                gonder.send(dinleyici.local_addr().unwrap()).unwrap();
                let depo = Depo::ac(&ev.join("santral.db").to_string_lossy()).unwrap();
                sunucu::sun(dinleyici, depo, ev, ANAHTAR.into())
                    .await
                    .unwrap();
            })
        });
        Self {
            kok: format!("http://{}", al.recv().unwrap()),
        }
    }

    pub fn post_basliklarla(
        &self,
        yol: &str,
        govde: Value,
        basliklar: &[(&str, &str)],
    ) -> (u16, Value) {
        let mut istek = ureq::post(format!("{}{yol}", self.kok));
        for (ad, deger) in basliklar {
            istek = istek.header(*ad, *deger);
        }
        let mut y = istek
            .config()
            .http_status_as_error(false)
            .build()
            .send_json(govde)
            .unwrap();
        (y.status().as_u16(), y.body_mut().read_json().unwrap())
    }

    pub fn post(&self, yol: &str, govde: Value) -> (u16, Value) {
        self.post_basliklarla(yol, govde, &[(ANAHTAR_BASLIGI, ANAHTAR)])
    }

    pub fn get(&self, yol: &str) -> Value {
        ureq::get(format!("{}{yol}", self.kok))
            .header(ANAHTAR_BASLIGI, ANAHTAR)
            .config()
            .http_status_as_error(false)
            .build()
            .call()
            .unwrap()
            .body_mut()
            .read_json()
            .unwrap()
    }
}

pub fn kimlik(oturum: &str, proje: &str) -> Value {
    json!({ "oturum": oturum, "proje": proje, "klasor": "x" })
}
