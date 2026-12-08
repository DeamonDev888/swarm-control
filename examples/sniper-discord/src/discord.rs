use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serenity::all::{
    ChannelId, Colour, Context, CreateEmbed, CreateEmbedFooter, CreateMessage, EditMessage,
    EventHandler, Message, Ready, Timestamp,
};
use serenity::async_trait;
use tokio::sync::Mutex;
use tracing::{error, info, warn};

use crate::chunk::{DISCORD_MAX_LEN, looks_like_mcp_discord_sent, split_discord_message};
use crate::config::{AppConfig, OutputMode, RouteConfig};
use crate::swarm::SwarmClient;

type ChannelLockMap = HashMap<(String, u64), Arc<Mutex<()>>>;

/// Serenity event handler routing Discord prefix commands to `swarm-control`.
pub struct DiscordHandler {
    config: Arc<AppConfig>,
    swarm: Arc<SwarmClient>,
    /// Per `(agent_name, channel_id)` lock to serialize concurrent requests without races.
    channel_locks: Mutex<ChannelLockMap>,
    /// Agents scheduled to start a fresh session (`autoResume: false`) on their next turn.
    reset_pending: Mutex<HashSet<String>>,
}

impl DiscordHandler {
    pub fn new(config: Arc<AppConfig>, swarm: Arc<SwarmClient>) -> Self {
        Self {
            config,
            swarm,
            channel_locks: Mutex::new(HashMap::new()),
            reset_pending: Mutex::new(HashSet::new()),
        }
    }

    async fn lock_for(&self, agent_name: &str, channel_id: u64) -> Arc<Mutex<()>> {
        let mut map = self.channel_locks.lock().await;
        Arc::clone(
            map.entry((agent_name.to_owned(), channel_id))
                .or_insert_with(|| Arc::new(Mutex::new(()))),
        )
    }

    async fn take_auto_resume(&self, agent_name: &str) -> bool {
        let mut pending = self.reset_pending.lock().await;
        !pending.remove(agent_name)
    }

    async fn handle_status(&self, ctx: &Context, msg: &Message, route: &RouteConfig) {
        let embed = match self.swarm.list_agents().await {
            Ok(agents) => {
                if let Some(agent) = agents.iter().find(|a| a.name == route.agent_name) {
                    let resident_str = match &agent.resident {
                        Some(r) => format!(
                            "ON (`{}`)",
                            r.url.as_deref().unwrap_or("actif")
                        ),
                        None => "OFF (dormant)".to_owned(),
                    };
                    let model_str = agent.model.as_deref().unwrap_or("inconnu");
                    let session_str = agent.session_id.as_deref().unwrap_or("aucune");
                    let output_str = match route.output_mode {
                        OutputMode::McpOnly => "mcp_only (serveur_discord)",
                        OutputMode::Hybrid => "hybrid",
                        OutputMode::Direct => "direct",
                    };
                    CreateEmbed::new()
                        .title(format!("{} — Statut", route.label()))
                        .colour(Colour::new(route.embed_color))
                        .field("Agent", format!("`{}`", agent.name), true)
                        .field("Runner", format!("`{}`", agent.runner), true)
                        .field("Modèle", format!("`{model_str}`"), true)
                        .field("Résident", resident_str, true)
                        .field("Sortie", output_str, true)
                        .field("Session", format!("`{session_str}`"), true)
                        .footer(CreateEmbedFooter::new("sniper-discord • swarm-control"))
                        .timestamp(Timestamp::now())
                } else {
                    CreateEmbed::new()
                        .title(format!("{} — Introuvable", route.label()))
                        .colour(Colour::new(0x00FF_AA00))
                        .description(format!(
                            "L'agent `{}` n'est pas enregistré dans `swarm-control`.",
                            route.agent_name
                        ))
                        .timestamp(Timestamp::now())
                }
            }
            Err(err) => CreateEmbed::new()
                .title(format!("{} — Erreur swarm-control", route.label()))
                .colour(Colour::new(0x00FF_0055))
                .description(truncate_chars(&err.to_string(), 400))
                .timestamp(Timestamp::now()),
        };

        if let Err(err) = msg
            .channel_id
            .send_message(
                &ctx.http,
                CreateMessage::new().embed(embed).reference_message(msg),
            )
            .await
        {
            warn!(error = %err, "impossible d'envoyer l'embed status");
        }
    }

    async fn handle_reset(&self, ctx: &Context, msg: &Message, route: &RouteConfig) {
        self.reset_pending
            .lock()
            .await
            .insert(route.agent_name.clone());
        info!(agent = %route.agent_name, user = %msg.author.name, "reset de session programmé");

        let reply = format!(
            "**{}** : nouvelle session programmée pour le prochain message (`autoResume: false`).",
            route.label()
        );
        if let Err(err) = msg.reply(&ctx.http, reply).await {
            warn!(error = %err, "impossible d'envoyer la confirmation de reset");
        }
    }

    async fn handle_stop(&self, ctx: &Context, msg: &Message, route: &RouteConfig) {
        let reply = match self.swarm.kill_running_for(&route.agent_name).await {
            Ok(0) => format!("**{}** : aucun tour en cours.", route.label()),
            Ok(n) => format!("**{}** : {n} tour(s) en cours interrompu(s).", route.label()),
            Err(err) => format!(
                "**{}** : impossible d'arrêter le tour (`{}`).",
                route.label(),
                truncate_chars(&err.to_string(), 160)
            ),
        };
        if let Err(err) = msg.reply(&ctx.http, reply).await {
            warn!(error = %err, "impossible d'envoyer la confirmation de stop");
        }
    }

    async fn handle_agent_turn(
        &self,
        ctx: &Context,
        msg: &Message,
        route: &RouteConfig,
        command_text: &str,
    ) {
        let lock = self.lock_for(&route.agent_name, msg.channel_id.get()).await;
        let _guard = lock.lock().await;

        let started = Instant::now();
        let typing = msg.channel_id.start_typing(&ctx.http);

        let mut progress_msg = if self.config.discord.show_progress_embed {
            let embed = build_progress_embed(route, command_text);
            msg.channel_id
                .send_message(
                    &ctx.http,
                    CreateMessage::new().embed(embed).reference_message(msg),
                )
                .await
                .ok()
        } else {
            None
        };

        let inline_files = fetch_inline_text_attachments(msg).await;
        let prompt = build_discord_prompt(msg, route, command_text, &inline_files);
        let auto_resume = self.take_auto_resume(&route.agent_name).await;

        info!(
            prefix = %route.prefix,
            agent = %route.agent_name,
            channel_id = %msg.channel_id,
            user = %msg.author.name,
            auto_resume,
            "dispatching command to swarm-control"
        );

        let mut outcome = self
            .swarm
            .run_agent(&route.runner, &route.agent_name, &prompt, auto_resume)
            .await;
        if let Err(err) = &outcome
            && err.is_retryable()
        {
            warn!(
                agent = %route.agent_name,
                error = %err,
                "échec transitoire — nouvel essai unique dans {}s",
                RETRY_DELAY.as_secs()
            );
            tokio::time::sleep(RETRY_DELAY).await;
            // Same session: the failed prompt was already persisted by the runner.
            outcome = self
                .swarm
                .run_agent(&route.runner, &route.agent_name, &prompt, auto_resume)
                .await;
        }

        drop(typing);
        let elapsed_secs = started.elapsed().as_secs();

        match outcome {
            Ok(reply) => {
                info!(
                    agent = %route.agent_name,
                    elapsed_secs,
                    reply_len = reply.len(),
                    mode = ?route.output_mode,
                    "agent turn completed"
                );
                self.deliver_success(ctx, msg, route, &mut progress_msg, &reply, elapsed_secs)
                    .await;
            }
            Err(err) => {
                error!(
                    agent = %route.agent_name,
                    elapsed_secs,
                    error = %err,
                    "agent turn failed"
                );
                // Only the sanitized message reaches Discord; the raw error stays in the journal.
                let err_embed = build_error_embed(route, &err.user_message(), elapsed_secs);
                if let Some(pmsg) = progress_msg.as_mut() {
                    if let Err(edit_err) = pmsg
                        .edit(&ctx.http, EditMessage::new().embed(err_embed))
                        .await
                    {
                        warn!(error = %edit_err, "échec mise à jour embed erreur");
                    }
                } else if let Err(send_err) = msg
                    .channel_id
                    .send_message(
                        &ctx.http,
                        CreateMessage::new().embed(err_embed).reference_message(msg),
                    )
                    .await
                {
                    warn!(error = %send_err, "échec envoi embed erreur");
                }
            }
        }
    }

    async fn deliver_success(
        &self,
        ctx: &Context,
        msg: &Message,
        route: &RouteConfig,
        progress_msg: &mut Option<Message>,
        reply: &str,
        elapsed_secs: u64,
    ) {
        let should_post_text = match route.output_mode {
            OutputMode::McpOnly => false,
            OutputMode::Hybrid => !reply.trim().is_empty() && !looks_like_mcp_discord_sent(reply),
            OutputMode::Direct => !reply.trim().is_empty(),
        };

        if should_post_text {
            if let Some(pmsg) = progress_msg.take() {
                let _ = pmsg.delete(&ctx.http).await;
            }
            send_chunked_reply(ctx, msg, reply).await;
            return;
        }

        // MCP-delivered response: mark progress embed complete and optionally auto-delete.
        if let Some(mut pmsg) = progress_msg.take() {
            let done_embed = build_complete_embed(route, elapsed_secs);
            let _ = pmsg
                .edit(&ctx.http, EditMessage::new().embed(done_embed))
                .await;

            let delete_after = self.config.discord.status_auto_delete_secs;
            if delete_after > 0 {
                let http = Arc::clone(&ctx.http);
                let channel_id = pmsg.channel_id;
                let message_id = pmsg.id;
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_secs(delete_after)).await;
                    let _ = channel_id.delete_message(&http, message_id).await;
                });
            }
        }
    }
}

#[async_trait]
impl EventHandler for DiscordHandler {
    async fn ready(&self, _ctx: Context, ready: Ready) {
        let prefixes: Vec<&str> = self
            .config
            .routes
            .iter()
            .map(|r| r.prefix.as_str())
            .collect();
        info!(
            bot = %ready.user.name,
            routes = ?prefixes,
            swarm_url = %self.swarm.url(),
            "Discord client ready"
        );
    }

    async fn message(&self, ctx: Context, msg: Message) {
        if msg.author.bot {
            return;
        }

        if !self.config.discord.allowed_channel_ids.is_empty()
            && !self
                .config
                .discord
                .allowed_channel_ids
                .contains(&msg.channel_id.get())
        {
            return;
        }

        let Some((route, arg)) = self.config.match_route(&msg.content) else {
            return;
        };
        let route = route.clone();

        if arg.is_empty() {
            let usage = format!(
                "Usage : `{0} <demande>` • `{0} status` • `{0} reset` • `{0} stop`",
                route.prefix
            );
            let _ = msg.reply(&ctx.http, usage).await;
            return;
        }

        match arg.to_ascii_lowercase().as_str() {
            "status" => self.handle_status(&ctx, &msg, &route).await,
            "reset" => self.handle_reset(&ctx, &msg, &route).await,
            "stop" => self.handle_stop(&ctx, &msg, &route).await,
            _ => self.handle_agent_turn(&ctx, &msg, &route, arg).await,
        }
    }
}

/// Pause before the single automatic retry of a transient `run_agent` failure.
const RETRY_DELAY: Duration = Duration::from_secs(3);

/// Maximum size (bytes) for inlining a text/code attachment into the prompt.
const MAX_INLINE_ATTACHMENT_BYTES: u32 = 16_384;
/// Maximum number of attachments inlined per Discord message.
const MAX_INLINE_ATTACHMENTS: usize = 2;

fn is_inline_text_filename(filename: &str) -> bool {
    let lower = filename.to_ascii_lowercase();
    [
        ".rs", ".ts", ".tsx", ".js", ".jsx", ".py", ".md", ".txt", ".log", ".json", ".toml",
        ".yaml", ".yml", ".sql", ".sh", ".go", ".c", ".h", ".cpp", ".java", ".css", ".html",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
}

async fn fetch_inline_text_attachments(msg: &Message) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for att in &msg.attachments {
        if out.len() >= MAX_INLINE_ATTACHMENTS {
            break;
        }
        if att.size == 0
            || att.size > MAX_INLINE_ATTACHMENT_BYTES
            || !is_inline_text_filename(&att.filename)
        {
            continue;
        }
        if let Ok(bytes) = att.download().await
            && let Ok(text) = String::from_utf8(bytes)
        {
            out.push((att.filename.clone(), text));
        }
    }
    out
}

/// Builds the structured prompt passed to `swarm-control` `run_agent`.
pub fn build_discord_prompt(
    msg: &Message,
    route: &RouteConfig,
    command_text: &str,
    inline_files: &[(String, String)],
) -> String {
    let channel_id = msg.channel_id.get().to_string();
    let user_id = msg.author.id.get().to_string();
    let message_id = msg.id.get().to_string();
    let guild_line = msg
        .guild_id
        .map(|g| format!("guildId: \"{}\"\n", g.get()))
        .unwrap_or_default();

    let replied_block = msg
        .referenced_message
        .as_deref()
        .map(|ref_msg| {
            let excerpt = truncate_chars(ref_msg.content.trim(), 2000);
            format!(
                "[REPLIED MESSAGE]\nauthor: \"{}\"\nmessageId: \"{}\"\ncontent: |\n{}\n[/REPLIED MESSAGE]\n",
                ref_msg.author.name,
                ref_msg.id.get(),
                excerpt
            )
        })
        .unwrap_or_default();

    let attachments_block = if msg.attachments.is_empty() {
        String::new()
    } else {
        let list: Vec<String> = msg
            .attachments
            .iter()
            .map(|a| format!("- {} ({} bytes, {})", a.filename, a.size, a.url))
            .collect();
        format!("attachments:\n{}\n", list.join("\n"))
    };

    let inline_block = if inline_files.is_empty() {
        String::new()
    } else {
        let mut buf = String::new();
        for (name, content) in inline_files {
            use std::fmt::Write as _;
            let _ = write!(
                buf,
                "\n[ATTACHED FILE: {name}]\n{}\n[/ATTACHED FILE]\n",
                truncate_chars(content, 8000)
            );
        }
        buf
    };

    let output_rule = match route.output_mode {
        OutputMode::McpOnly => format!(
            "\n[RÈGLE DE SORTIE OBLIGATOIRE]\n\
             Réponds EXCLUSIVEMENT via les outils MCP `serveur_discord` avec channelId: \"{channel_id}\" (string entre guillemets). \
             Interdiction stricte de créer ou d'exécuter des scripts pour contourner le MCP Discord.\n"
        ),
        OutputMode::Hybrid | OutputMode::Direct => String::new(),
    };

    format!(
        "[DISCORD CONTEXT]\n\
         channelId: \"{channel_id}\"\n\
         userId: \"{user_id}\"\n\
         username: \"{}\"\n\
         messageId: \"{message_id}\"\n\
         {guild_line}{attachments_block}\
         [/DISCORD CONTEXT]\n\
         {replied_block}{inline_block}{output_rule}\n\
         {command_text}",
        msg.author.name
    )
}

async fn send_chunked_reply(ctx: &Context, msg: &Message, reply: &str) {
    let chunks = split_discord_message(reply, DISCORD_MAX_LEN);
    for (idx, chunk) in chunks.iter().enumerate() {
        let mut builder = CreateMessage::new().content(chunk);
        if idx == 0 {
            builder = builder.reference_message(msg);
        }
        if let Err(err) = send_in_channel(ctx, msg.channel_id, builder).await {
            warn!(chunk_idx = idx, error = %err, "échec envoi chunk Discord");
            break;
        }
    }
}

async fn send_in_channel(
    ctx: &Context,
    channel_id: ChannelId,
    msg: CreateMessage,
) -> serenity::Result<Message> {
    channel_id.send_message(&ctx.http, msg).await
}

fn build_progress_embed(route: &RouteConfig, command_text: &str) -> CreateEmbed {
    let preview = truncate_chars(command_text, 160);
    CreateEmbed::new()
        .title(format!("⏳ {} — Traitement en cours", route.label()))
        .colour(Colour::new(route.embed_color))
        .description(format!("```{preview}```"))
        .footer(CreateEmbedFooter::new(format!(
            "swarm-control • {}",
            route.agent_name
        )))
        .timestamp(Timestamp::now())
}

fn build_complete_embed(route: &RouteConfig, elapsed_secs: u64) -> CreateEmbed {
    CreateEmbed::new()
        .title(format!("✅ {} — Terminé", route.label()))
        .colour(Colour::new(route.embed_color))
        .description(format!(
            "Réponse livrée via MCP Discord en **{elapsed_secs}s**."
        ))
        .footer(CreateEmbedFooter::new("sniper-discord • swarm-control"))
        .timestamp(Timestamp::now())
}

fn build_error_embed(route: &RouteConfig, err_msg: &str, elapsed_secs: u64) -> CreateEmbed {
    CreateEmbed::new()
        .title(format!("❌ {} — Erreur", route.label()))
        .colour(Colour::new(0x00FF_0055))
        .description(format!("```{}```", truncate_chars(err_msg, 350)))
        .footer(CreateEmbedFooter::new(format!(
            "Échec après {elapsed_secs}s • swarm-control"
        )))
        .timestamp(Timestamp::now())
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut out: String = text.chars().take(max_chars).collect();
    if text.chars().count() > max_chars {
        out.push('…');
    }
    out
}
