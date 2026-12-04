# Publier une version

Pipeline : **lint → compile → test → publication crates.io → release GitHub → binaires.**

```
 cargo xtask release X.Y.Z         (local)   bump + CHANGELOG daté + verify + commit + tag
        │  git push origin main && git push origin vX.Y.Z
        ▼
 .github/workflows/release.yml     (tag v*)
   1. verify          cohérence (tag ↔ Cargo.toml ↔ Cargo.lock ↔ CHANGELOG)
                      + fmt · clippy -D warnings · tests · doc stricte · paquet · cargo-deny
   2. publish         crates.io, idempotent (200 déjà publié · 404 publier · autre = échec)
   3. github-release  notes = section « ## [X.Y.Z] » du CHANGELOG
   4. binaries        Linux x86_64/aarch64 · macOS arm64/x86_64 · Windows x86_64,
                      archives + SHA-256 joints à la release
```

La release GitHub n'existe **que si** le crate est publié : une publication crates.io est
irréversible (on ne peut que `yank`), une release GitHub se corrige.

## Au quotidien

| Besoin | Commande |
|---|---|
| Vérifier comme la CI | `cargo xtask verify` (`--allow-dirty` ou `ALLOW_DIRTY=1` si l'arbre n'est pas commité) |
| Cohérence des versions | `cargo xtask release-check [X.Y.Z]` |
| Simuler la publication | `cargo xtask publish X.Y.Z --dry-run` |
| Préparer une release | `cargo xtask release X.Y.Z` (arbre propre, branche `main`) |

CI (`ci.yml`, sur chaque push et PR) : `lint`, `test` (Linux, macOS, Windows), `msrv` (1.85),
`package`, `deny`, `release-scripts`, `attribution` (aucun trailer `Co-Authored-By: Claude`).

## Mise en place unique

1. **Dépôt GitHub** : `DeamonDev888/swarm-control` (l'URL est déjà dans `Cargo.toml`).
2. **Jeton crates.io** : créer un jeton limité à la publication de `swarm-control`, puis le
   stocker dans *Settings → Secrets → Actions* sous le nom `CARGO_REGISTRY_TOKEN`.
   Sans secret, le job `publish` tente le *trusted publishing* (OIDC) : à configurer côté
   crates.io, et à ma connaissance possible seulement une fois le crate créé — la toute
   première publication passe donc par le jeton (à vérifier sur crates.io).
3. **Protection** : protéger la branche `main` (CI requise) et le motif de tag `v*`.
4. **Dependabot** est déjà configuré (`.github/dependabot.yml`) : crates et actions.

## Windows : ressources de version, signature et faux positifs Defender

La 0.4.0 — exécutable sans ressource de version, non signé — a été classée `Trojan:Win32/Bearfoos.A!ml`
par Microsoft Defender 40 minutes après sa première exécution (heuristique par apprentissage
automatique, faux positif), puis mise en quarantaine sur chaque machine qui la lançait. Trois
étages empêchent que cela se reproduise.

1. **Ressources embarquées (en place, automatique)** : `build.rs` compile dans chaque
   `swarm-control.exe` le `VERSIONINFO` (`ProductName`, `CompanyName` = `DeamonDev888`,
   `FileVersion`/`ProductVersion` = version du crate, `OriginalFilename`, description, copyright),
   l'icône `assets/windows/swarm-control.ico` et le manifeste (`asInvoker`, DPI par moniteur).
   Le job `binaries` **échoue** si `VERSIONINFO` manque. Un exécutable qui dit qui il est est
   bien moins souvent classé malveillant par les heuristiques.
2. **Signature Authenticode (une seule fois à activer)** — Azure Trusted Signing (abonnement
   mensuel, validation d'identité individuelle ou organisation, pas de jeton matériel) :
   1. Azure : compte *Trusted Signing* + profil de certificat (validation d'identité) ;
   2. Microsoft Entra : inscription d'application + *federated identity credential* pour
      `repo: DeamonDev888/swarm-control`, `ref: refs/tags/v*` (OIDC : aucun secret de client) ;
   3. rôle `Trusted Signing Certificate Profile Signer` du profil accordé à cette application ;
   4. secrets du dépôt : `AZURE_CLIENT_ID`, `AZURE_TENANT_ID`, `AZURE_SUBSCRIPTION_ID`,
      `AZURE_TRUSTED_SIGNING_ENDPOINT`, `AZURE_TRUSTED_SIGNING_ACCOUNT_NAME`,
      `AZURE_TRUSTED_SIGNING_CERTIFICATE_PROFILE_NAME` ;
   5. variable de dépôt `WINDOWS_CODE_SIGNING=azure-trusted-signing` : chaque release Windows est
      alors signée (horodatage inclus) et le job vérifie `Status = Valid`. Sans la variable,
      l'étape est ignorée.

   Contrôle après une release : `Get-AuthenticodeSignature swarm-control-windows-x86_64.exe`.
3. **Après chaque release Windows (deux minutes)** : soumettre l'empreinte SHA-256 de
   `swarm-control-windows-x86_64.exe` sur <https://www.microsoft.com/en-us/wdsi/filesubmission>
   en *Software developer* → « Incorrectly detected as malware/malicious ». Le verdict cloud est
   corrigé pour toutes les machines, sans rien installer. `cargo xtask release` le rappelle.

Si une version est malgré tout classée : *Sécurité Windows → Protection contre les virus →
Historique de protection → Autoriser* sur le poste de développement, soumission (ci-dessus), et
ne republier une version que si le verdict ne vient pas — chaque build est une empreinte neuve,
à soumettre à son tour.

## Publier `0.2.0`, pas à pas

```bash
# 1. Remplir « ## [Unreleased] » dans CHANGELOG.md, committer.
# 2. Préparer (bump, CHANGELOG daté, verify, commit « release: v0.2.0 », tag annoté) :
cargo xtask release 0.2.0
# 3. Relire (git show), puis pousser — le tag déclenche release.yml :
git push origin main
git push origin v0.2.0
```

## Binaires et logo docs.rs

Chaque release joint cinq archives (`.tar.gz`, ou `.zip` sous Windows) et leur `.sha256`,
nommées `swarm-control-vX.Y.Z-<cible>`, plus les cinq **exécutables nus** —
`swarm-control-vX.Y.Z-<cible>[.exe]` — et leur `.sha256` : téléchargement direct,
sans extraction.

Chaque cible recopie aussi son exécutable sous un **nom fixe sans version** —
`swarm-control-linux-x86_64`, `swarm-control-linux-aarch64`, `swarm-control-macos-aarch64`,
`swarm-control-macos-x86_64`, `swarm-control-windows-x86_64.exe` : le permalien
`releases/latest/download/<nom>` pointe toujours sur la dernière version (posts
Discord, scripts d'installation).

| Cible | Runner | Note |
|---|---|---|
| `x86_64-unknown-linux-gnu` | `ubuntu-latest` | |
| `aarch64-unknown-linux-gnu` | `ubuntu-24.04-arm` | runner ARM natif, pas de croisement (serveurs ARM, Raspberry Pi) |
| `aarch64-apple-darwin` | `macos-latest` | |
| `x86_64-apple-darwin` | `macos-latest` | compilé depuis le runner ARM64 (SDK universel, pas de runner Intel dédié) |
| `x86_64-pc-windows-msvc` | `windows-latest` | `VERSIONINFO` + icône par `build.rs` ; signé si `WINDOWS_CODE_SIGNING` est posé |

**Logo docs.rs figé sur le tag de version** : docs.rs construit la documentation et rend le
README depuis le tag publié — les images relatives (`assets/…`) sont résolues à la révision de
cette version. Une refonte des images sur `main` ne change donc **pas** les versions déjà
publiées ; elle n'apparaît sur docs.rs qu'à la prochaine publication, qui la fige à son tour.

## Incidents

| Situation | Que faire |
|---|---|
| `verify` échoue | rien n'a été publié : corriger, puis supprimer et recréer le tag |
| `publish` OK, `binaries` échoue | relancer le job (idempotent) ; ou publier à la main les binaires |
| Version cassée déjà publiée | `cargo yank --version X.Y.Z`, corriger, publier `X.Y.(Z+1)` |
| Republier sans nouveau tag | *Actions → Release → Run workflow* (champ `version`) : vérifie et publie, sans créer de release |
| Windows : Defender classe l'exécutable (`…!ml`) | soumission *Software developer* (section Windows) ; sur le poste : *Historique de protection → Autoriser* ; ne republier que si le verdict ne vient pas |
