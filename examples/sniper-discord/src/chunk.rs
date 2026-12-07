/// Maximum length of a single Discord message.
pub const DISCORD_MAX_LEN: usize = 2000;

/// Splits a long response into Discord-safe chunks (`<= max_len` chars),
/// preserving fenced code blocks (` ```lang ... ``` `) across chunk boundaries
/// and preferring paragraph or line breaks.
pub fn split_discord_message(input: &str, max_len: usize) -> Vec<String> {
    let text = input.trim();
    if text.is_empty() {
        return Vec::new();
    }
    let limit = max_len.max(64);
    if text.chars().count() <= limit {
        return vec![text.to_owned()];
    }

    let mut chunks = Vec::new();
    let mut current = String::new();
    let mut open_fence: Option<String> = None;

    for line in text.lines() {
        // Track fenced code blocks (``` or ```lang).
        let trimmed = line.trim_start();
        let line_toggles_fence = trimmed.starts_with("```");

        // Reserve room for closing a code fence if we are inside one.
        let closing_reserve = if open_fence.is_some() { 4 } else { 0 };
        let candidate_extra = usize::from(!current.is_empty()) + line.chars().count();

        if !current.is_empty() && current.chars().count() + candidate_extra + closing_reserve > limit
        {
            if open_fence.is_some() {
                current.push_str("\n```");
            }
            chunks.push(current.trim_end().to_owned());
            current.clear();
            if let Some(fence_header) = &open_fence {
                current.push_str(fence_header);
                current.push('\n');
            }
        }

        // If a single line itself exceeds the limit, hard-split it by character boundaries.
        let usable = limit.saturating_sub(if open_fence.is_some() { 8 } else { 0 });
        if line.chars().count() > usable {
            let mut slice = line;
            while !slice.is_empty() {
                let avail = limit
                    .saturating_sub(current.chars().count())
                    .saturating_sub(usize::from(!current.is_empty()))
                    .saturating_sub(if open_fence.is_some() { 4 } else { 0 });

                if avail < 16 && !current.is_empty() {
                    if open_fence.is_some() {
                        current.push_str("\n```");
                    }
                    chunks.push(current.trim_end().to_owned());
                    current.clear();
                    if let Some(fence_header) = &open_fence {
                        current.push_str(fence_header);
                        current.push('\n');
                    }
                    continue;
                }

                let take_chars = avail.max(16);
                let byte_idx = slice
                    .char_indices()
                    .nth(take_chars)
                    .map_or(slice.len(), |(i, _)| i);
                if !current.is_empty() && !current.ends_with('\n') {
                    current.push('\n');
                }
                current.push_str(&slice[..byte_idx]);
                slice = &slice[byte_idx..];

                if !slice.is_empty() {
                    if open_fence.is_some() {
                        current.push_str("\n```");
                    }
                    chunks.push(current.trim_end().to_owned());
                    current.clear();
                    if let Some(fence_header) = &open_fence {
                        current.push_str(fence_header);
                        current.push('\n');
                    }
                }
            }
        } else {
            if !current.is_empty() && !current.ends_with('\n') {
                current.push('\n');
            }
            current.push_str(line);
        }

        if line_toggles_fence {
            if open_fence.is_some() {
                open_fence = None;
            } else {
                open_fence = Some(trimmed.to_owned());
            }
        }
    }

    if !current.trim().is_empty() {
        chunks.push(current.trim_end().to_owned());
    }

    chunks
}

/// Heuristic used in `hybrid` mode to detect whether the agent already delivered
/// its message directly via the Discord MCP server (`serveur_discord`).
pub fn looks_like_mcp_discord_sent(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    if lower.contains("discord.com/channels/") {
        return true;
    }
    let has_confirm = lower.contains("message envoy")
        || lower.contains("embed publi")
        || lower.contains("embed envoy");
    has_confirm && contains_snowflake_id(text)
}

fn contains_snowflake_id(text: &str) -> bool {
    let mut digits = 0usize;
    for ch in text.chars() {
        if ch.is_ascii_digit() {
            digits += 1;
        } else {
            if (17..=20).contains(&digits) {
                return true;
            }
            digits = 0;
        }
    }
    (17..=20).contains(&digits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_message_is_untouched() {
        let chunks = split_discord_message("Salut Discord !", DISCORD_MAX_LEN);
        assert_eq!(chunks, vec!["Salut Discord !"]);
    }

    #[test]
    fn splits_preserving_code_fences() {
        use std::fmt::Write as _;
        let mut body = String::from("Intro\n```rust\n");
        for i in 0..30 {
            let _ = writeln!(body, "let line_{i} = \"abcdef0123456789\";");
        }
        body.push_str("```\nOutro");

        let chunks = split_discord_message(&body, 180);
        assert!(chunks.len() >= 3);
        for chunk in &chunks {
            assert!(
                chunk.chars().count() <= 180,
                "chunk too long ({} chars): {chunk}",
                chunk.chars().count()
            );
            // Every chunk must have balanced ``` fences.
            let fence_count = chunk.matches("```").count();
            assert_eq!(
                fence_count % 2,
                0,
                "unbalanced code fence in chunk:\n{chunk}"
            );
        }
    }

    #[test]
    fn detects_mcp_discord_delivery() {
        assert!(looks_like_mcp_discord_sent(
            "Embed publié sur Discord (ID: 1442317829998383235)"
        ));
        assert!(looks_like_mcp_discord_sent(
            "Voir https://discord.com/channels/123/456/1442317829998383235"
        ));
        assert!(!looks_like_mcp_discord_sent(
            "Analyse AAPL: tendance haussière, RSI 61."
        ));
    }
}
