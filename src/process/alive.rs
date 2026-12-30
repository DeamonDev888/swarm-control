//! Un PID désigne-t-il un process vivant, et est-ce toujours **le même** process ?
//!
//! Trois réponses, jamais deux ([`Liveness`]) : « inconnu » n'est pas « mort ». Seul un
//! [`Liveness::Dead`] établi autorise à reprendre un bail ou à classer un run orphelin ; seul
//! un [`Liveness::Alive`] établi autorise à tuer un process relu sur disque.
//!
//! Un PID se recycle : là où il est écrit sur disque, l'heure de démarrage du process
//! ([`start_of`]) l'accompagne. C'est un texte opaque, comparé par égalité seulement. Un
//! fichier d'une version antérieure n'en a pas : son PID est alors jugé seul.
//!
//! Le système est interrogé directement (quelques microsecondes, sans lancer de commande),
//! par des enveloppes sûres — la crate interdit `unsafe` — : `winsafe` sous Windows, `rustix`
//! sous Unix. Il n'y a donc plus de cache : un verdict n'est jamais périmé.

use std::sync::OnceLock;

/// Ce qu'on sait d'un process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Liveness {
    Alive,
    /// Établi : aucun process sous ce PID, ou un autre process l'a repris.
    Dead,
    /// Le système n'a pas permis de trancher : ne rien reprendre, tuer ni nettoyer.
    Unknown,
}

/// Réponse brute du système pour un PID.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Probe {
    /// Un process porte ce PID ; son heure de démarrage, si elle est lisible.
    Alive(Option<String>),
    Dead,
    Unknown,
}

/// PID que les tests unitaires voient « inconnu » (impair et au-delà de `i32::MAX` : jamais
/// allouable), pour éprouver les appelants.
#[cfg(test)]
pub const PID_INCONNU: u32 = 3_000_000_301;

/// État du process `pid`, démarré à `start` si l'heure en a été gardée ([`start_of`]).
pub fn liveness(pid: u32, start: Option<&str>) -> Liveness {
    #[cfg(test)]
    if pid == PID_INCONNU {
        return Liveness::Unknown;
    }
    if pid == 0 {
        return Liveness::Dead;
    }
    if pid == std::process::id() {
        // Vivant par définition ; reste à savoir si c'est bien nous que le fichier désigne
        // (dans un conteneur, chaque redémarrage reprend le même PID).
        return judge(Probe::Alive(start.and_then(|_| own_start())), start);
    }
    judge(sys::probe(pid, start.is_some()), start)
}

/// Confronte la réponse du système à l'heure de démarrage gardée.
fn judge(probe: Probe, start: Option<&str>) -> Liveness {
    match (probe, start) {
        (Probe::Dead, _) => Liveness::Dead,
        (Probe::Unknown, _) => Liveness::Unknown,
        // Ancien fichier, sans heure : le PID seul fait foi, comme avant.
        (Probe::Alive(_), None) => Liveness::Alive,
        (Probe::Alive(Some(now)), Some(kept)) if now == kept => Liveness::Alive,
        (Probe::Alive(Some(_)), Some(_)) => Liveness::Dead,
        // Un process porte ce PID, sans qu'on puisse dire lequel.
        (Probe::Alive(None), Some(_)) => Liveness::Unknown,
    }
}

/// `pid` est-il réputé vivant ? Le doute compte pour vivant : réservé à l'affichage et à la
/// découverte, jamais à la décision de tuer.
pub fn pid_alive(pid: u32) -> bool {
    liveness(pid, None) != Liveness::Dead
}

/// Heure de démarrage du process `pid`, à écrire à côté de son PID ; `None` si illisible.
pub fn start_of(pid: u32) -> Option<String> {
    if pid == std::process::id() { own_start() } else { sys::start(pid) }
}

/// La nôtre ne change pas : lue une fois (un échec, lui, n'est pas retenu).
fn own_start() -> Option<String> {
    static OWN: OnceLock<String> = OnceLock::new();
    if OWN.get().is_none()
        && let Some(start) = sys::start(std::process::id())
    {
        let _ = OWN.set(start);
    }
    OWN.get().cloned()
}

#[cfg(windows)]
mod sys {
    use super::Probe;
    use winsafe::guard::CloseHandleGuard;
    use winsafe::{HPROCESS, SysResult, co};

    /// Code de sortie d'un process qui n'est pas sorti… ou qui est sorti avec 259.
    const STILL_ACTIVE: u32 = 259;

    fn open(pid: u32) -> SysResult<CloseHandleGuard<HPROCESS>> {
        let access = co::PROCESS::QUERY_LIMITED_INFORMATION | co::PROCESS::SYNCHRONIZE;
        let process = HPROCESS::OpenProcess(access, false, pid)?;
        // `OpenProcess` ignore les deux bits bas : 4243 ouvrirait le process 4240.
        if process.GetProcessId()? == pid { Ok(process) } else { Err(co::ERROR::INVALID_PARAMETER) }
    }

    pub(super) fn probe(pid: u32, _with_start: bool) -> Probe {
        match open(pid) {
            Ok(process) => match exited(&process) {
                Ok(true) => Probe::Dead,
                Ok(false) => Probe::Alive(created(&process)),
                Err(_) => Probe::Unknown,
            },
            Err(e) => refused(e),
        }
    }

    /// Ce que dit un refus d'ouverture. Seul « paramètre incorrect » établit l'absence.
    pub(super) fn refused(error: co::ERROR) -> Probe {
        match error {
            co::ERROR::INVALID_PARAMETER => Probe::Dead,
            // Il existe, mais appartient à un autre utilisateur ou au système.
            co::ERROR::ACCESS_DENIED => Probe::Alive(None),
            _ => Probe::Unknown,
        }
    }

    /// Un process terminé garde son PID tant qu'un descripteur reste ouvert sur lui.
    fn exited(process: &HPROCESS) -> SysResult<bool> {
        if process.GetExitCodeProcess()? != STILL_ACTIVE {
            return Ok(true);
        }
        Ok(process.WaitForSingleObject(Some(0))? == co::WAIT::OBJECT_0)
    }

    fn created(process: &HPROCESS) -> Option<String> {
        let (creation, ..) = process.GetProcessTimes().ok()?;
        Some(u64::from(creation).to_string())
    }

    pub(super) fn start(pid: u32) -> Option<String> {
        created(&*open(pid).ok()?)
    }
}

#[cfg(unix)]
mod sys {
    use super::Probe;
    use rustix::io::Errno;
    use rustix::process::{Pid, test_kill_process};

    pub(super) fn probe(pid: u32, with_start: bool) -> Probe {
        if !super::valid_unix_pid(pid) {
            return Probe::Dead;
        }
        let Some(target) = i32::try_from(pid).ok().and_then(Pid::from_raw) else {
            return Probe::Dead;
        };
        match test_kill_process(target) {
            // `EPERM` : il existe, chez un autre utilisateur.
            Ok(()) | Err(Errno::PERM) => Probe::Alive(if with_start { start(pid) } else { None }),
            Err(Errno::SRCH) => Probe::Dead,
            Err(_) => Probe::Unknown,
        }
    }

    /// Champ 22 de `/proc/<pid>/stat` : tops d'horloge depuis le démarrage du système
    /// (insensible aux changements d'heure).
    #[cfg(target_os = "linux")]
    pub(super) fn start(pid: u32) -> Option<String> {
        super::stat_start(&std::fs::read(format!("/proc/{pid}/stat")).ok()?)
    }

    /// Ailleurs (macOS, BSD), pas de `/proc` : `ps`, dans une langue et un fuseau fixes pour
    /// que deux lectures du même process rendent le même texte. Lancé seulement quand une
    /// heure est à comparer ou à écrire.
    #[cfg(not(target_os = "linux"))]
    pub(super) fn start(pid: u32) -> Option<String> {
        let out = std::process::Command::new("ps")
            .args(["-o", "lstart=", "-p", &pid.to_string()])
            .env("LC_ALL", "C")
            .env("TZ", "UTC")
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success())?;
        super::ps_start(&String::from_utf8_lossy(&out.stdout))
    }
}

/// Le nom du programme (champ 2, entre parenthèses) peut contenir espaces et parenthèses :
/// on compte les champs après la dernière.
#[cfg(any(target_os = "linux", test))]
fn stat_start(stat: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(stat);
    let (_, fields) = text.rsplit_once(')')?;
    let ticks: u64 = fields.split_whitespace().nth(19)?.parse().ok()?;
    Some(ticks.to_string())
}

/// `Mon Jan  5 09:08:07 2026` : espaces ramenés à un seul ; rien d'écrit = rien de su.
#[cfg(any(all(unix, not(target_os = "linux")), test))]
fn ps_start(out: &str) -> Option<String> {
    let text = out.split_whitespace().collect::<Vec<_>>().join(" ");
    (!text.is_empty()).then_some(text)
}

/// PID utilisable avec `kill` : `0` vise notre propre groupe, et au-delà de
/// `i32::MAX` la valeur repasse en négatif (`u32::MAX` devient `-1` : tous les process).
#[cfg(unix)]
pub(super) fn valid_unix_pid(pid: u32) -> bool {
    pid != 0 && i32::try_from(pid).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::process::{Child, Command, Stdio};

    fn shell(windows: &str, unix: &str) -> Child {
        let (bin, flag, script) =
            if cfg!(windows) { ("cmd", "/C", windows) } else { ("sh", "-c", unix) };
        let mut cmd: Command = crate::process::command(Path::new(bin));
        cmd.args([flag, script]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        cmd.spawn().unwrap()
    }

    fn dort() -> Child {
        shell("ping -n 60 127.0.0.1 >nul", "exec sleep 60")
    }

    #[test]
    fn le_verdict_distingue_vivant_mort_recycle_et_inconnu() {
        let vu = |s: &str| Probe::Alive(Some(s.to_string()));
        assert_eq!(judge(vu("100"), Some("100")), Liveness::Alive);
        assert_eq!(judge(vu("200"), Some("100")), Liveness::Dead, "PID recyclé");
        assert_eq!(judge(Probe::Dead, Some("100")), Liveness::Dead);
        assert_eq!(judge(Probe::Dead, None), Liveness::Dead);
        // Heure illisible, ou système muet : on ne conclut rien.
        assert_eq!(judge(Probe::Alive(None), Some("100")), Liveness::Unknown);
        assert_eq!(judge(Probe::Unknown, Some("100")), Liveness::Unknown);
        assert_eq!(judge(Probe::Unknown, None), Liveness::Unknown);
        // Ancien fichier, sans heure : le PID seul.
        assert_eq!(judge(vu("200"), None), Liveness::Alive);
        assert_eq!(judge(Probe::Alive(None), None), Liveness::Alive);
    }

    #[test]
    fn notre_pid_est_vivant_sauf_si_le_fichier_designe_un_predecesseur() {
        let moi = std::process::id();
        let start = start_of(moi).expect("notre heure de démarrage est lisible");
        assert_eq!(sys::start(moi).as_ref(), Some(&start), "stable d'une lecture à l'autre");
        assert_eq!(liveness(moi, None), Liveness::Alive);
        assert_eq!(liveness(moi, Some(&start)), Liveness::Alive);
        assert_eq!(liveness(moi, Some("un autre départ")), Liveness::Dead);
    }

    #[test]
    fn les_pid_impossibles_sont_morts_et_le_doute_vaut_vivant() {
        for pid in [0, 2_000_000_001, u32::MAX] {
            assert_eq!(liveness(pid, None), Liveness::Dead, "{pid}");
            assert!(!pid_alive(pid));
            assert_eq!(start_of(pid), None);
        }
        assert_eq!(liveness(PID_INCONNU, None), Liveness::Unknown);
        assert!(pid_alive(PID_INCONNU));
    }

    #[test]
    fn un_enfant_est_vivant_puis_mort_des_sa_fin() {
        let mut enfant = dort();
        let pid = enfant.id();
        let start = start_of(pid).expect("heure de l'enfant lisible");
        let vivant = (liveness(pid, None), liveness(pid, Some(&start)), liveness(pid, Some("1")));
        enfant.kill().unwrap();
        enfant.wait().unwrap();
        assert_eq!(vivant, (Liveness::Alive, Liveness::Alive, Liveness::Dead));
        // `enfant` garde son descripteur ouvert : sous Windows, le PID s'ouvre encore. Aucun
        // cache : la mort se voit tout de suite.
        assert_eq!(liveness(pid, Some(&start)), Liveness::Dead);
        #[cfg(windows)]
        assert_eq!(liveness(pid, None), Liveness::Dead);
        drop(enfant);
    }

    #[cfg(windows)]
    #[test]
    fn un_process_sorti_avec_le_code_259_est_mort() {
        let mut enfant = shell("exit 259", "");
        assert_eq!(enfant.wait().unwrap().code(), Some(259));
        assert_eq!(liveness(enfant.id(), None), Liveness::Dead);
    }

    #[cfg(windows)]
    #[test]
    fn un_pid_voisin_n_est_pas_confondu() {
        // Les PID Windows sont des multiples de 4 ; `OpenProcess` arrondit.
        let mut enfant = dort();
        let voisin = liveness(enfant.id() + 1, None);
        enfant.kill().unwrap();
        enfant.wait().unwrap();
        assert_eq!(voisin, Liveness::Dead);
    }

    #[cfg(windows)]
    #[test]
    fn seul_parametre_incorrect_etablit_la_mort() {
        use winsafe::co::ERROR;
        assert_eq!(sys::refused(ERROR::INVALID_PARAMETER), Probe::Dead);
        assert_eq!(sys::refused(ERROR::ACCESS_DENIED), Probe::Alive(None));
        assert_eq!(sys::refused(ERROR::NOT_ENOUGH_MEMORY), Probe::Unknown);
        // Le process « System » : vivant, que son ouverture soit permise ou refusée.
        assert_eq!(liveness(4, None), Liveness::Alive);
    }

    #[cfg(unix)]
    #[test]
    fn valid_unix_pid_bornes() {
        assert!(!valid_unix_pid(0));
        assert!(valid_unix_pid(1));
        assert!(valid_unix_pid(i32::MAX as u32));
        assert!(!valid_unix_pid(i32::MAX as u32 + 1));
        assert!(!valid_unix_pid(u32::MAX));
    }

    #[cfg(unix)]
    #[test]
    fn init_est_vivant_meme_s_il_appartient_a_root() {
        assert_eq!(liveness(1, None), Liveness::Alive);
    }

    #[test]
    fn l_heure_se_lit_dans_proc_stat_malgre_un_nom_piege() {
        let suite = "S 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 987654 20 21";
        let stat = format!("42 (a) b (c) {suite}");
        assert_eq!(stat_start(stat.as_bytes()).as_deref(), Some("987654"));
        assert_eq!(stat_start(b"42 (court) S 1"), None);
        assert_eq!(stat_start(b""), None);
    }

    #[test]
    fn l_heure_de_ps_est_normalisee() {
        assert_eq!(
            ps_start("Mon Jan  5 09:08:07 2026    \n").as_deref(),
            Some("Mon Jan 5 09:08:07 2026")
        );
        assert_eq!(ps_start("\n"), None);
    }
}
