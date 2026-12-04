//! Indices actionnables pour les échecs Hermes les plus courants.

pub fn hint_for(text: &str, agent: Option<&str>) -> Option<String> {
    let lower = text.to_lowercase();
    if lower.contains("no usable credentials found") {
        let who = agent.unwrap_or("<agent>");
        return Some(format!(
            "les credentials Hermes sont par profil : `hermes -p {who} auth add <provider>` \
             (ou `swarm-control hermes --agent {who} login <provider>`, ou recrée l'agent avec cloneFrom)."
        ));
    }
    if lower.contains("token expired")
        || lower.contains("invalid_grant")
        || lower.contains("refresh failed")
        || lower.contains("unauthorized")
        || lower.contains("http 401")
    {
        let who = agent.unwrap_or("<agent>");
        return Some(format!(
            "session OAuth ou clé expirée : rafraîchis ou reconnecte via \
             `swarm-control hermes --agent {who} auth refresh` ou \
             `swarm-control hermes --agent {who} login <provider>`."
        ));
    }
    if lower.contains("billing or credits exhausted") || lower.contains("insufficient balance") {
        return Some(
            "crédits du fournisseur épuisés : change de modèle/provider \
             (agent_config(set) model) ou recharge."
                .into(),
        );
    }
    None
}

#[cfg(test)]
mod tests {
    use super::hint_for;

    #[test]
    fn explains_missing_credentials() {
        let hint = hint_for("No usable credentials found for provider 'x'", Some("hugo")).unwrap();
        assert!(hint.contains("hermes -p hugo auth add"));
        assert!(hint.contains("swarm-control hermes --agent hugo login"));
    }

    #[test]
    fn explains_expired_oauth_and_401() {
        let hint = hint_for("OAuth token expired (invalid_grant)", Some("hera")).unwrap();
        assert!(hint.contains("swarm-control hermes --agent hera auth refresh"));
    }

    #[test]
    fn explains_exhausted_credits() {
        assert!(
            hint_for("Billing or credits exhausted: HTTP 429", None).unwrap().contains("crédits")
        );
        assert!(hint_for("autre erreur", None).is_none());
    }
}
