//! Spécification JSON d'un runner générique et validation stricte au chargement.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

/// Noms réservés aux runners natifs à profils (jamais surchargeables en JSON).
const NATIVE_RUNNERS: [&str; 6] =
    ["claude", "hermes", "antigravity", "autoclaw", "opencode", "grokbot"];

/// Spécification complète d'un runner CLI générique, sérialisée en `camelCase`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RunnerSpec {
    /// Identifiant du runner (`[a-z0-9][a-z0-9_-]*`).
    pub name: String,
    /// Description lisible en français.
    pub description: String,
    /// Exécutable par défaut (nom sur le `PATH` ou chemin explicite).
    pub command: String,
    /// Variable d'environnement optionnelle surchargeant le binaire (ex. `GEMINI_BIN`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_env: Option<String>,
    /// Arguments fixes passés avant les drapeaux dynamiques.
    #[serde(default)]
    pub args: Vec<String>,
    /// Mode de livraison du prompt au CLI.
    pub prompt: PromptSpec,
    /// Reprise d'une session existante (drapeau ou modèle d'arguments).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume: Option<ResumeSpec>,
    /// Sélection du modèle (drapeau, défaut optionnel, exigence).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelSpec>,
    /// Format de la sortie pour extraire réponse, session et erreur.
    pub response: ResponseSpec,
    /// Variables d'environnement supplémentaires non secrètes.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub env: HashMap<String, String>,
}

/// Livraison du prompt au processus du runner.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "camelCase", deny_unknown_fields)]
pub enum PromptSpec {
    /// Prompt passé en argument positionnel en fin de commande.
    Arg,
    /// Prompt passé après un drapeau (ex. `-p <prompt>`).
    Flag { flag: String },
    /// Prompt écrit sur l'entrée standard (`stdin`).
    Stdin,
}

/// Passage de l'identifiant de session lors d'une reprise.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "ResumeRaw", untagged)]
pub enum ResumeSpec {
    /// Paire `<flag> <session>` (ex. `--resume <id>`).
    Flag { flag: String },
    /// Gabarit d'arguments contenant `{session}` (ex. `["--resume", "{session}"]`).
    Args { args: Vec<String> },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ResumeRaw {
    flag: Option<String>,
    args: Option<Vec<String>>,
}

impl TryFrom<ResumeRaw> for ResumeSpec {
    type Error = String;

    fn try_from(raw: ResumeRaw) -> Result<Self, Self::Error> {
        match (raw.flag, raw.args) {
            (Some(flag), None) => Ok(ResumeSpec::Flag { flag }),
            (None, Some(args)) => Ok(ResumeSpec::Args { args }),
            (Some(_), Some(_)) => {
                Err("`resume` ne peut pas définir à la fois `flag` et `args`".into())
            }
            (None, None) => Err("`resume` doit définir `flag` ou `args`".into()),
        }
    }
}

/// Paramétrage du modèle passé au CLI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelSpec {
    /// Drapeau précédant le nom du modèle (ex. `--model`).
    pub flag: String,
    /// Modèle par défaut si la demande n'en précise pas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
    /// Refuse l'exécution avant lancement si aucun modèle ni défaut n'est fourni.
    #[serde(default)]
    pub required: bool,
}

/// Flux observé pour extraire la session en mode texte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum SessionStream {
    Stdout,
    Stderr,
    #[default]
    Any,
}

/// Format de sortie du CLI pour extraire réponse, session et erreur.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "camelCase", deny_unknown_fields)]
pub enum ResponseSpec {
    /// Sortie texte brute, avec détection éventuelle de session par préfixe de ligne.
    #[serde(rename_all = "camelCase")]
    Text {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session_prefix: Option<String>,
        #[serde(default)]
        session_stream: SessionStream,
    },
    /// Sortie JSON (objet unique ou JSONL) lue par pointeurs RFC 6901 (`Value::pointer`).
    #[serde(rename_all = "camelCase")]
    Json {
        result_path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session_path: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error_path: Option<String>,
    },
}

/// Vérifie qu'un nom de runner respecte `[a-z0-9][a-z0-9_-]*` et n'est pas vide.
pub fn is_valid_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return false;
    }
    bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

/// Parse et valide strictement une spécification depuis une chaîne JSON.
pub fn parse_str(raw: &str) -> Result<RunnerSpec, String> {
    let spec: RunnerSpec =
        serde_json::from_str(raw).map_err(|e| format!("JSON de runner invalide : {e}"))?;
    spec.validate()?;
    Ok(spec)
}

/// Charge et valide strictement une spécification depuis un fichier JSON sur disque.
pub fn load(path: &Path) -> Result<RunnerSpec, String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| format!("lecture impossible de {}: {e}", path.display()))?;
    parse_str(&raw).map_err(|e| format!("runner invalide ({}): {e}", path.display()))
}

impl RunnerSpec {
    /// Valide l'ensemble des contraintes structurelles de la spécification.
    pub fn validate(&self) -> Result<(), String> {
        if !is_valid_name(&self.name) {
            return Err(format!(
                "nom de runner invalide '{}' (attendu : [a-z0-9][a-z0-9_-]*)",
                self.name
            ));
        }
        if NATIVE_RUNNERS.contains(&self.name.as_str()) {
            return Err(format!("le nom '{}' est réservé aux runners natifs à profils", self.name));
        }
        if self.description.trim().is_empty() {
            return Err("`description` ne peut pas être vide".into());
        }
        if self.command.trim().is_empty() {
            return Err("`command` ne peut pas être vide".into());
        }
        if let Some(env_var) = &self.command_env {
            validate_env_name(env_var, "commandEnv")?;
        }
        for key in self.env.keys() {
            validate_env_name(key, "env")?;
        }
        validate_prompt(&self.prompt)?;
        if let Some(resume) = &self.resume {
            validate_resume(resume)?;
        }
        if let Some(model) = &self.model {
            validate_model(model)?;
        }
        validate_response(&self.response)?;
        Ok(())
    }
}

fn validate_env_name(name: &str, field: &str) -> Result<(), String> {
    let mut bytes = name.bytes();
    let Some(first) = bytes.next() else {
        return Err(format!("`{field}` contient un nom de variable vide"));
    };
    let valid_first = first.is_ascii_alphabetic() || first == b'_';
    let valid_rest = bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_');
    if !valid_first || !valid_rest {
        return Err(format!("nom de variable d'environnement invalide dans `{field}` : '{name}'"));
    }
    if name.starts_with("SWARM_") {
        return Err(format!(
            "`{field}` ne peut pas utiliser le préfixe réservé `SWARM_` ('{name}')"
        ));
    }
    Ok(())
}

fn validate_prompt(prompt: &PromptSpec) -> Result<(), String> {
    if let PromptSpec::Flag { flag } = prompt {
        if flag.trim().is_empty() {
            return Err("`prompt.flag` ne peut pas être vide".into());
        }
    }
    Ok(())
}

fn validate_resume(resume: &ResumeSpec) -> Result<(), String> {
    match resume {
        ResumeSpec::Flag { flag } => {
            if flag.trim().is_empty() {
                return Err("`resume.flag` ne peut pas être vide".into());
            }
        }
        ResumeSpec::Args { args } => {
            if args.is_empty() {
                return Err("`resume.args` ne peut pas être vide".into());
            }
            if !args.iter().any(|a| a.contains("{session}")) {
                return Err("`resume.args` doit contenir le jeton `{session}`".into());
            }
        }
    }
    Ok(())
}

fn validate_model(model: &ModelSpec) -> Result<(), String> {
    if model.flag.trim().is_empty() {
        return Err("`model.flag` ne peut pas être vide".into());
    }
    if let Some(def) = &model.default {
        if def.trim().is_empty() {
            return Err("`model.default` ne peut pas être vide".into());
        }
    }
    Ok(())
}

fn validate_response(response: &ResponseSpec) -> Result<(), String> {
    match response {
        ResponseSpec::Text { session_prefix, .. } => {
            if let Some(prefix) = session_prefix {
                if prefix.trim().is_empty() {
                    return Err("`response.sessionPrefix` ne peut pas être vide".into());
                }
            }
        }
        ResponseSpec::Json { result_path, session_path, error_path } => {
            validate_pointer(result_path, "response.resultPath")?;
            if let Some(p) = session_path {
                validate_pointer(p, "response.sessionPath")?;
            }
            if let Some(p) = error_path {
                validate_pointer(p, "response.errorPath")?;
            }
        }
    }
    Ok(())
}

fn validate_pointer(ptr: &str, field: &str) -> Result<(), String> {
    if !ptr.starts_with('/') || ptr.len() < 2 {
        return Err(format!(
            "`{field}` doit être un pointeur JSON non vide commençant par `/` (reçu '{ptr}')"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn minimal_json() -> serde_json::Value {
        json!({
            "name": "mon-runner",
            "description": "Runner de test",
            "command": "mon-cli",
            "prompt": { "mode": "stdin" },
            "response": { "mode": "text" }
        })
    }

    #[test]
    fn valide_un_spec_minimal_et_un_spec_complet_en_camel_case() {
        let min = parse_str(&minimal_json().to_string()).expect("minimal valide");
        assert_eq!(min.name, "mon-runner");
        assert!(min.args.is_empty());
        assert!(min.env.is_empty());

        let complet = json!({
            "name": "custom_2",
            "description": "Complet",
            "command": "custom-cli",
            "commandEnv": "CUSTOM_CLI_BIN",
            "args": ["run", "--headless"],
            "prompt": { "mode": "flag", "flag": "-p" },
            "resume": { "args": ["--resume", "{session}"] },
            "model": { "flag": "--model", "default": "fast", "required": true },
            "response": {
                "mode": "json",
                "resultPath": "/data/text",
                "sessionPath": "/session_id",
                "errorPath": "/error"
            },
            "env": { "NO_COLOR": "1" }
        });
        let spec = parse_str(&complet.to_string()).expect("complet valide");
        assert_eq!(spec.command_env.as_deref(), Some("CUSTOM_CLI_BIN"));
        assert_eq!(
            spec.resume,
            Some(ResumeSpec::Args { args: vec!["--resume".into(), "{session}".into()] })
        );
        assert!(spec.model.as_ref().is_some_and(|m| m.required));
        // Aller-retour JSON préservé.
        let roundtrip = serde_json::to_string(&spec).unwrap();
        assert_eq!(parse_str(&roundtrip).unwrap(), spec);
    }

    #[test]
    fn rejette_les_noms_invalides_et_les_runners_natifs() {
        for bad in
            ["", "Majuscule", "-tiret", "_souligne", "a/b", "claude", "hermes", "antigravity"]
        {
            let mut v = minimal_json();
            v["name"] = json!(bad);
            assert!(parse_str(&v.to_string()).is_err(), "{bad} aurait dû être rejeté");
        }
    }

    #[test]
    fn rejette_les_champs_inconnus_et_les_valeurs_vides() {
        let mut extra = minimal_json();
        extra["inconnu"] = json!(true);
        assert!(parse_str(&extra.to_string()).is_err());

        for field in ["description", "command"] {
            let mut v = minimal_json();
            v[field] = json!("   ");
            assert!(parse_str(&v.to_string()).is_err(), "{field} vide");
        }

        let mut bad_ptr = minimal_json();
        bad_ptr["response"] = json!({ "mode": "json", "resultPath": "sans_slash" });
        assert!(parse_str(&bad_ptr.to_string()).is_err());

        let mut bad_resume = minimal_json();
        bad_resume["resume"] = json!({ "args": ["--resume"] });
        assert!(parse_str(&bad_resume.to_string()).is_err());

        let mut bad_flag = minimal_json();
        bad_flag["prompt"] = json!({ "mode": "flag", "flag": "" });
        assert!(parse_str(&bad_flag.to_string()).is_err());

        let mut bad_env = minimal_json();
        bad_env["commandEnv"] = json!(["SWARM", "_CUSTOM"].concat());
        assert!(parse_str(&bad_env.to_string()).is_err());
    }

    #[test]
    fn load_echoue_proprement_sur_fichier_absent_ou_invalide() {
        let absent = std::env::temp_dir().join("runner-inexistant-ut.json");
        let err = load(&absent).unwrap_err();
        assert!(err.contains("lecture impossible"), "{err}");

        let path = std::env::temp_dir().join(format!("runner-bad-ut-{}.json", std::process::id()));
        std::fs::write(&path, "{pas du json").unwrap();
        let err = load(&path).unwrap_err();
        assert!(
            err.contains("runner invalide") && err.contains("JSON de runner invalide"),
            "{err}"
        );
        let _ = std::fs::remove_file(&path);
    }
}
