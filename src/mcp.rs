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
    /// Project that receives the message; a name returned by the list tool.
    #[serde(rename = "target_project")]
    hedef_proje: String,
    /// One-line name of the job (at most 200 characters).
    #[serde(rename = "title")]
    baslik: String,
    /// Exactly what the other project should do, with the context it needs (at most 4000 characters).
    #[serde(rename = "request")]
    istenen: String,
    /// How to tell that the job is done (at most 1000 characters).
    #[serde(rename = "done_when")]
    bitti_olcutu: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
pub struct AlParametreleri {
    /// Number of the message to claim.
    id: i64,
}

#[derive(Deserialize, schemars::JsonSchema)]
pub struct BitirParametreleri {
    /// Number of the message this session claimed.
    id: i64,
    /// Short summary of what was done and the outcome; delivered to the session that asked (at most 4000 characters).
    #[serde(rename = "result")]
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
        name = "send",
        description = "Sends a job message to the Claude sessions working in another project. Use it only when the user asks; to report the result of a claimed job, use the finish tool instead. Never include secrets such as passwords or keys."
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
            "Message #{} was sent to project \"{}\".",
            govde["id"],
            govde["hedef_proje"].as_str().unwrap_or_default()
        ))
    }

    #[tool(
        name = "list",
        description = "Lists the projects that can receive messages and the unclaimed messages sent to this project."
    )]
    fn listele(&self) -> Result<String, String> {
        let govde = arac_oku("/api/liste", &[("proje", &self.oturum.proje)])?.sonuc()?;
        let liste: Liste = serde_json::from_value(govde).map_err(|e| e.to_string())?;
        let mesajlar = if liste.mesajlar.is_empty() {
            "No waiting messages.".into()
        } else {
            liste
                .mesajlar
                .iter()
                .map(metin::ozet)
                .collect::<Vec<_>>()
                .join("\n\n---\n\n")
        };
        Ok(format!(
            "Project of this session: {}\nKnown projects: {}\n\n{mesajlar}",
            self.oturum.proje,
            liste.projeler.join(", ")
        ))
    }

    #[tool(
        name = "claim",
        description = "Claims a message sent to this project. The first session to call it locks the job; later callers are told it is already claimed and must not start the job."
    )]
    fn al(&self, Parameters(p): Parameters<AlParametreleri>) -> Result<String, String> {
        let govde = arac_gonder(&format!("/api/mesaj/{}/al", p.id), &self.oturum)?.sonuc()?;
        let mesaj: Mesaj =
            serde_json::from_value(govde["mesaj"].clone()).map_err(|e| e.to_string())?;
        Ok(format!(
            "Message #{} is now claimed by this session.\n\n{}",
            p.id,
            metin::ozet(&mesaj)
        ))
    }

    #[tool(
        name = "finish",
        description = "Marks the job this session claimed as finished and delivers the result to the session that asked. Call it when the done_when condition is met, or when it is certain that the job cannot be done."
    )]
    fn bitir(&self, Parameters(p): Parameters<BitirParametreleri>) -> Result<String, String> {
        let mut istek = json!(self.oturum);
        istek["sonuc"] = json!(p.sonuc);
        arac_gonder(&format!("/api/mesaj/{}/bitir", p.id), &istek)?.sonuc()?;
        Ok(format!(
            "Message #{} is finished; the result will be delivered to the sender.",
            p.id
        ))
    }
}

#[tool_handler]
impl ServerHandler for Santral {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_instructions(
            "Messaging between Claude sessions, addressed by project. Send a message only when the user asks. \
             Call claim before working on an incoming message; if it is already claimed, do not start. Call finish when the job is done.",
        )
    }
}

pub fn calistir() -> Result<(), String> {
    let kimlik = std::env::var("CLAUDE_CODE_SESSION_ID").map_err(
        |_| "CLAUDE_CODE_SESSION_ID is missing; Claude Code must start this MCP server.",
    )?;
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
