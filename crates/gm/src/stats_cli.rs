//! `gm stats`: whether gittem helps, and turning the count on and off.

use anyhow::{Result, bail};
use serde_json::{Value, json};

use crate::team_cli::Hub;
use crate::text::urlencode;

#[derive(clap::Args, Default)]
pub struct Show {
    /// Only this project's agents.
    #[arg(long)]
    project: Option<String>,
    /// Every project's (what a person sees anyway; an agent sees its own project's).
    #[arg(long, conflicts_with = "project")]
    all: bool,
    /// Agents of the last so many days.
    #[arg(long, default_value_t = 60)]
    days: u32,
    #[arg(long)]
    json: bool,
}

#[derive(clap::Subcommand)]
pub enum Cmd {
    /// Count from now on, and what agents still have files of (people only).
    On {
        /// Percent of agents for which the hooks stay silent, for a fair comparison. 50 at most.
        #[arg(long, value_name = "PERCENT")]
        hold_back: Option<u8>,
    },
    /// Stop counting (people only). What was counted stays.
    Off,
}

pub async fn run(cmd: Option<Cmd>, show: Show, hub: String, token: Option<String>) -> Result<()> {
    let agent = crate::secrets::detect_agent();
    let h = Hub::for_caller(hub, token, agent.as_deref())?;
    let v: Value = match cmd {
        Some(cmd) => {
            if let Some(a) = &agent {
                bail!("whether agents' work is counted is a person's choice ({a} asked)");
            }
            let body = match cmd {
                Cmd::On { hold_back } => json!({ "collect": true, "hold_back": hold_back }),
                Cmd::Off => json!({ "collect": false }),
            };
            h.put("/stats", body).await?
        }
        None => {
            let mut path = format!("/stats?days={}", show.days);
            if let Some(p) = &show.project {
                path.push_str(&format!("&project={}", urlencode(p)));
            } else if agent.is_some() && !show.all {
                path.push_str(&format!("&cwd={}", urlencode(&std::env::current_dir()?.display().to_string())));
            }
            h.get(&path).await?
        }
    };
    if show.json {
        println!("{}", serde_json::to_string_pretty(&v)?);
    } else {
        println!("{}", v["text"].as_str().unwrap_or("").trim_end());
    }
    Ok(())
}
