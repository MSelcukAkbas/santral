use crate::depo::{Mesaj, Oturum, YeniMesaj};
use crate::istemci::{arac_gonder, arac_oku, oturum_kur};
use crate::metin;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{ServerCapabilities, ServerConfig};
use rmcp::{ServerHandler, ServiceExt, schemars, tool, tool_handler, tool_router};
use serde::Deserialize;
use serde_json::json;
use std::time::Duration;

const NABIZ_ARALIGI: Duration = Duration::from_secs(20);

pub struct Santral {
    oturum: Oturum,
}

#[derive(Deserialize, schemars::JsonSchema)]
pub struct GonderParametreleri {
    /// Mesajın gideceği proje; listele aracının döndürdüğü ad.
    hedef_proje: String,
    /// İşin tek satırlık adı (en çok 200 karakter).
    baslik: String,
    /// Karşı projeden tam olarak ne istendiği ve gereken bağlam (en çok 4000 karakter).
    istenen: String,
    /// İşin bittiğinin nasıl anlaşılacağı (en çok 1000 karakter).
    bitti_olcutu: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
pub struct AlParametreleri {
    /// Üstlenilecek mesajın numarası.
    id: i64,
}

#[derive(Deserialize, schemars::JsonSchema)]
pub struct BitirParametreleri {
    /// Bu oturumun üstlendiği mesajın numarası.
    id: i64,
    /// Yapılanın ve sonucun kısa özeti; işi isteyen oturuma iletilir (en çok 4000 karakter).
    sonuc: String,
}

#[derive(Deserialize)]
struct Liste {
    projeler: Vec<String>,
    mesajlar: Vec<Mesaj>,
}

#[tool_router]
impl Santral {
    #[tool(
        description = "Başka bir projede çalışan Claude oturumlarına şablonlu mesaj gönderir. Yalnız kullanıcı istediğinde kullan; üstlenilen işin sonucu için bitir aracını kullan. Parola, anahtar gibi gizli bilgi yazma."
    )]
    fn gonder(&self, Parameters(p): Parameters<GonderParametreleri>) -> Result<String, String> {
        let mesaj = YeniMesaj {
            hedef_proje: p.hedef_proje,
            baslik: p.baslik,
            istenen: p.istenen,
            bitti_olcutu: p.bitti_olcutu,
        };
        let mut istek = json!(mesaj);
        istek["gonderen"] = json!(self.oturum);
        let govde = arac_gonder("/api/mesaj", &istek)?.sonuc()?;
        Ok(format!(
            "Mesaj #{} \"{}\" projesine gönderildi.",
            govde["id"],
            govde["hedef_proje"].as_str().unwrap_or_default()
        ))
    }

    #[tool(
        description = "Mesaj gönderilebilecek projeleri ve bu projeye gelip henüz alınmamış mesajları listeler."
    )]
    fn listele(&self) -> Result<String, String> {
        let govde = arac_oku("/api/liste", &[("proje", &self.oturum.proje)])?.sonuc()?;
        let liste: Liste = serde_json::from_value(govde).map_err(|e| e.to_string())?;
        let mesajlar = if liste.mesajlar.is_empty() {
            "Bekleyen mesaj yok.".into()
        } else {
            liste
                .mesajlar
                .iter()
                .map(metin::ozet)
                .collect::<Vec<_>>()
                .join("\n\n---\n\n")
        };
        Ok(format!(
            "Bu oturumun projesi: {}\nBilinen projeler: {}\n\n{mesajlar}",
            self.oturum.proje,
            liste.projeler.join(", ")
        ))
    }

    #[tool(
        description = "Projeye gelen bir mesajı üstlenir. İlk çağıran oturum işi kilitler; sonrakiler \"alınmış\" cevabını görür ve işe başlamaz."
    )]
    fn al(&self, Parameters(p): Parameters<AlParametreleri>) -> Result<String, String> {
        let govde = arac_gonder(&format!("/api/mesaj/{}/al", p.id), &self.oturum)?.sonuc()?;
        let mesaj: Mesaj =
            serde_json::from_value(govde["mesaj"].clone()).map_err(|e| e.to_string())?;
        Ok(format!(
            "Mesaj #{} artık bu oturumda.\n\n{}",
            p.id,
            metin::ozet(&mesaj)
        ))
    }

    #[tool(
        description = "Bu oturumun üstlendiği işi bitti olarak işaretler ve sonucu işi isteyen oturuma iletir. Bitti ölçütü sağlanınca ya da iş yapılamayacağı kesinleşince çağır."
    )]
    fn bitir(&self, Parameters(p): Parameters<BitirParametreleri>) -> Result<String, String> {
        let mut istek = json!(self.oturum);
        istek["sonuc"] = json!(p.sonuc);
        arac_gonder(&format!("/api/mesaj/{}/bitir", p.id), &istek)?.sonuc()?;
        Ok(format!(
            "Mesaj #{} bitti, sonuç gönderene iletilecek.",
            p.id
        ))
    }
}

#[tool_handler]
impl ServerHandler for Santral {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_instructions(
            "Claude oturumları arasında proje bazlı mesajlaşma. Mesaj yalnız kullanıcı istediğinde gönderilir. \
             Gelen mesajla ilgilenmeden önce al çağrılır; \"alınmış\" dönerse işe başlanmaz. İş bitince bitir çağrılır.",
        )
    }
}

pub fn calistir() -> Result<(), String> {
    let kimlik = std::env::var("CLAUDE_CODE_SESSION_ID")
        .map_err(|_| "CLAUDE_CODE_SESSION_ID yok; MCP'yi Claude Code başlatmalı.")?;
    let klasor = match std::env::var("CLAUDE_PROJECT_DIR") {
        Ok(k) => k,
        Err(_) => std::env::current_dir()
            .map_err(|e| e.to_string())?
            .display()
            .to_string(),
    };
    let santral = Santral {
        oturum: oturum_kur(&kimlik, &klasor),
    };
    let nabiz_kimligi = santral.oturum.clone();
    std::thread::spawn(move || {
        loop {
            let _ = arac_gonder("/api/nabiz", &nabiz_kimligi);
            std::thread::sleep(NABIZ_ARALIGI);
        }
    });
    let calisma = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    calisma.block_on(async {
        let servis = santral
            .serve(rmcp::transport::stdio())
            .await
            .map_err(|e| e.to_string())?;
        servis
            .waiting()
            .await
            .map(|_| ())
            .map_err(|e| e.to_string())
    })
}
