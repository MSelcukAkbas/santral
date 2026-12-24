use crate::depo::{Mesaj, Oturum, YeniMesaj};
use crate::gorev::Gorev;
use crate::istemci::{arac_gonder, arac_oku, nabiz_gonder, oturum_kur, sunucuyu_hazirla};
use crate::{hesap, metin};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{ServerCapabilities, ServerConfig};
use rmcp::{ServerHandler, ServiceExt, schemars, tool, tool_handler, tool_router};
use serde::Deserialize;
use serde_json::{Value, json};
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

#[derive(Deserialize, schemars::JsonSchema)]
pub struct IsParametreleri {
    /// Job id. Leave it out to list the recent jobs of this project.
    #[serde(default)]
    id: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
pub struct IptalParametreleri {
    /// Id of the queued or running job.
    id: String,
}

fn is_satiri(g: &Value) -> String {
    let yaz = |ad: &str| g[ad].as_str().unwrap_or("-").to_string();
    format!(
        "{} {} {} (account {}): {}",
        yaz("id"),
        g["istek"]["role"].as_str().unwrap_or("-"),
        yaz("durum"),
        yaz("hesap"),
        yaz("olay")
    )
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

    #[tool(
        name = "delegate",
        description = "Gives a job to a background Claude worker on another account and returns a job id at once. The result arrives on its own as a notice; do not wait or poll. \
            Your own account's quota is never used: if the other accounts are full, the job waits. \
            Roles: researcher (haiku; finds, changes nothing, the only one with web access), tester (opus; writes failing tests from the accept items and commits), coder (sonnet; makes them pass, may not change test files), reviewer (opus; checks a diff against the accept items). \
            Every job needs role, project and goal. tester, coder and reviewer need accept; tester and coder also need scope.touch and verify; reviewer needs inputs.base_commit. \
            Prefer one call with a chain (tester, then coder, then reviewer). Put the file:line places you already know into known. \
            A writing role gets its own worktree and branch santral/<id>; Santral never deletes it, so remove it with git worktree remove after merging."
    )]
    fn isci_ver(&self, Parameters(g): Parameters<Gorev>) -> Result<String, String> {
        let istek = json!({ "oturum": self.oturum, "hesap": hesap::cagiran(), "gorev": g });
        let govde = arac_gonder("/api/gorev", &istek)?.sonuc()?;
        Ok(format!(
            "Job {} is in the queue. Its result arrives on its own; go on with other work.",
            govde["id"].as_str().unwrap_or_default()
        ))
    }

    #[tool(
        name = "jobs",
        description = "Shows background jobs: with id everything about one job, including its full result; without id the recent jobs of this project. Not needed to receive results."
    )]
    fn isler(&self, Parameters(p): Parameters<IsParametreleri>) -> Result<String, String> {
        if let Some(id) = p.id {
            let g = arac_oku(&format!("/api/gorev/{}", id.trim()), &[])?.sonuc()?;
            let govde = if g["sonuc"].is_null() {
                String::new()
            } else {
                format!("\n{:#}", g["sonuc"])
            };
            return Ok(format!("{}{govde}", is_satiri(&g)));
        }
        let durum = arac_oku("/api/durum", &[])?.sonuc()?;
        let satirlar: Vec<String> = durum["gorevler"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|g| g["veren_proje"] == self.oturum.proje.as_str())
            .take(15)
            .map(is_satiri)
            .collect();
        Ok(if satirlar.is_empty() {
            "No jobs in this project yet.".into()
        } else {
            satirlar.join("\n")
        })
    }

    #[tool(
        name = "cancel",
        description = "Stops a queued or running background job. Do not cancel a waiting job unless the user asks."
    )]
    fn iptal(&self, Parameters(p): Parameters<IptalParametreleri>) -> Result<String, String> {
        let g = arac_gonder(&format!("/api/gorev/{}/iptal", p.id.trim()), &json!({}))?.sonuc()?;
        Ok(g["sonuc"].as_str().unwrap_or("Cancelled.").to_string())
    }
}

#[tool_handler]
impl ServerHandler for Santral {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_instructions(
            "Messaging between Claude sessions, addressed by project, and background workers on the user's other Claude accounts. \
             Use delegate for heavy reading, tests, coding or reviews that would cost this session much quota. Send a message only when the user asks. \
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
        let _ = sunucuyu_hazirla();
        loop {
            nabiz_gonder(&nabiz_kimligi);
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
