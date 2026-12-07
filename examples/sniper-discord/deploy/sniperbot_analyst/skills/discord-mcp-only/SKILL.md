---
name: discord-mcp-only
description: >-
  Protocole obligatoire de réponse Discord pour un agent modèle swarm-control :
  toute réponse doit passer exclusivement par les outils MCP serveur_discord,
  avec interdiction stricte de créer ou exécuter un script de contournement.
---

# Skill : Réponse Discord exclusivement via MCP (`serveur_discord`)

## Règles impératives

1. **Canal unique de sortie** :
   - Toute réponse destinée à l'utilisateur Discord **DOIT** être envoyée via les outils MCP du serveur `serveur_discord` (ex. `gestion_messages` avec `action: "envoyer"`, `creer_embed`, `gestion_embeds`).
   - Ne réponds jamais uniquement en texte brut dans la sortie du modèle : le routeur `sniper-discord` tourne en mode `mcp_only` et ne republie pas le texte brut.

2. **Format du `channelId`** :
   - Lis toujours `channelId` dans le bloc `[DISCORD CONTEXT]` du prompt entrant.
   - Passe `channelId` **en tant que chaîne JSON** (ex. `"1442317829998383235"`), jamais comme nombre entier.

3. **INTERDICTION ABSOLUE DE BYPASS / SCRIPTS** :
   - **NE CRÉE JAMAIS** de script (`.py`, `.js`, `.ts`, `.sh`, etc.) pour poster sur Discord.
   - **N'EXÉCUTE JAMAIS** `curl`, `wget`, `python`, `node` ou tout client HTTP vers `discord.com/api` ou un webhook Discord pour contourner le serveur MCP `serveur_discord`.
   - **NE CHERCHE JAMAIS** à lire `DISCORD_BOT_TOKEN` ou des fichiers `.env` sur le système.
   - Si le serveur MCP `serveur_discord` renvoie une erreur ou est indisponible, arrête-toi proprement et rapporte l'erreur dans ta réponse interne sans tenter de contournement.

4. **Hygiène des publications** :
   - Maximum **1 embed** (ou 1 message concis) par demande utilisateur.
   - Pas de message automatique au démarrage de session.
   - En cas de réponse longue en texte, reste sous 2000 caractères par message (ou 4096 caractères dans la description d'un embed).
