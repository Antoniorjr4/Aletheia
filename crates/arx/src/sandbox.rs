//! **O servidor MCP numa caixa** (Sprint 1): Landlock no processo filho.
//!
//! Um servidor MCP é código de terceiros iniciado pelo executor. Sem isolamento ele roda com a
//! autoridade do executor: lê e reescreve o WAL, o registro de consumo, as concessões e as chaves
//! que estiverem no disco, e abre as conexões que quiser. Nada disso passa pelo modelo, pelas
//! políticas nem pelas capacidades: é o caminho por fora.
//!
//! Com a caixa, o processo do servidor só enxerga uma lista de caminhos:
//!
//! * **leitura e execução**: os diretórios do sistema que existirem (`SYSTEM`), o diretório do
//!   próprio binário e os caminhos de `read`;
//! * **escrita**: um diretório de trabalho só dele (criado aqui, vazio) e os caminhos de `write`;
//! * **rede**: com `deny_net`, nenhuma conexão TCP de saída nem porta de escuta (Landlock ABI 4).
//!
//! Tudo o mais (o diretório do executor, `$HOME`, `/tmp` fora do diretório de trabalho) é negado
//! pelo núcleo, para o servidor e para o que ele iniciar. A regra é montada no processo pai; o
//! filho só faz duas chamadas de sistema antes do `exec` (`prctl(NO_NEW_PRIVS)` e
//! `landlock_restrict_self`).
//!
//! **O que a caixa não faz.** Não separa o uid (exigiria privilégio), não limita CPU nem
//! memória, e com rede liberada não escolhe destinos: o Landlock filtra portas, não hosts. Sem
//! Landlock (núcleo anterior ao 5.13, ou outro sistema), `prepare` falha e o chamador decide: no
//! perfil de produção, o servidor não é iniciado.

use std::path::{Path, PathBuf};
use std::process::Command;

/// O que o servidor pode tocar além do padrão.
#[derive(Clone, Debug, Default)]
pub struct Sandbox {
    pub read: Vec<PathBuf>,
    pub write: Vec<PathBuf>,
    pub deny_net: bool,
}

/// Os diretórios do sistema liberados para leitura e execução, quando existem.
pub const SYSTEM: [&str; 11] =
    ["/usr", "/bin", "/sbin", "/lib", "/lib64", "/lib32", "/etc", "/opt", "/proc", "/sys", "/nix"];

#[cfg(target_os = "linux")]
mod sys {
    use super::*;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::process::CommandExt;

    extern "C" {
        fn syscall(num: i64, ...) -> i64;
        fn open(path: *const std::ffi::c_char, flags: i32, ...) -> i32;
        fn close(fd: i32) -> i32;
        fn prctl(option: i32, ...) -> i32;
    }

    const CREATE_RULESET: i64 = 444;
    const ADD_RULE: i64 = 445;
    const RESTRICT_SELF: i64 = 446;
    const VERSION: u32 = 1;
    const RULE_PATH_BENEATH: i32 = 1;
    const PR_SET_NO_NEW_PRIVS: i32 = 38;
    const O_PATH: i32 = 0o10000000;
    const O_CLOEXEC: i32 = 0o2000000;

    const EXECUTE: u64 = 1;
    const WRITE_FILE: u64 = 1 << 1;
    const READ_FILE: u64 = 1 << 2;
    const READ_DIR: u64 = 1 << 3;
    /// os direitos da ABI 1 (bits 0 a 12); `REFER` (13) e `TRUNCATE` (14) entram conforme a ABI
    const FS_V1: u64 = (1 << 13) - 1;
    const REFER: u64 = 1 << 13;
    const TRUNCATE: u64 = 1 << 14;
    const NET_TCP: u64 = 0b11;

    #[repr(C)]
    struct RulesetAttr {
        handled_access_fs: u64,
        handled_access_net: u64,
    }

    #[repr(C, packed)]
    struct PathBeneath {
        allowed_access: u64,
        parent_fd: i32,
    }

    fn os(what: &str) -> String {
        format!("{what}: {}", std::io::Error::last_os_error())
    }

    pub fn abi() -> Result<i64, String> {
        // SAFETY: com `VERSION` a chamada só devolve um número; não lê o ponteiro nulo.
        let v = unsafe { syscall(CREATE_RULESET, std::ptr::null::<u8>(), 0usize, VERSION) };
        if v < 1 {
            return Err(os("o núcleo não oferece Landlock"));
        }
        Ok(v)
    }

    fn allow(ruleset: i32, path: &Path, access: u64) -> Result<(), String> {
        let Ok(meta) = std::fs::metadata(path) else { return Ok(()) };
        let mut c = path.as_os_str().as_bytes().to_vec();
        c.push(0);
        // SAFETY: `c` é uma cadeia terminada em zero, viva durante a chamada.
        let fd = unsafe { open(c.as_ptr().cast(), O_PATH | O_CLOEXEC) };
        if fd < 0 {
            return Err(os(&format!("`{}`", path.display())));
        }
        // um arquivo só aceita os direitos de arquivo
        let file = EXECUTE | WRITE_FILE | READ_FILE | TRUNCATE;
        let rule = PathBeneath { allowed_access: if meta.is_dir() { access } else { access & file }, parent_fd: fd };
        // SAFETY: `rule` tem o leiaute de `landlock_path_beneath_attr` e vive durante a chamada.
        let r = unsafe { syscall(ADD_RULE, ruleset, RULE_PATH_BENEATH, &rule as *const PathBeneath, 0u32) };
        let e = os(&format!("regra para `{}`", path.display()));
        // SAFETY: `fd` foi aberto acima e não é usado depois.
        unsafe { close(fd) };
        if r != 0 {
            return Err(e);
        }
        Ok(())
    }

    pub fn prepare(cmd: &mut Command, bin: &Path, work: &Path, sb: &Sandbox) -> Result<(), String> {
        let abi = abi()?;
        let mut fs = FS_V1;
        if abi >= 2 {
            fs |= REFER;
        }
        if abi >= 3 {
            fs |= TRUNCATE;
        }
        if sb.deny_net && abi < 4 {
            return Err("este núcleo não filtra rede por Landlock (ABI < 4)".into());
        }
        let attr = RulesetAttr { handled_access_fs: fs, handled_access_net: if sb.deny_net { NET_TCP } else { 0 } };
        // (antes da ABI 4 a estrutura só tem o primeiro campo)
        let size = if abi >= 4 { std::mem::size_of::<RulesetAttr>() } else { 8 };
        // SAFETY: `attr` tem o leiaute de `landlock_ruleset_attr` e `size` é o tamanho dele nesta ABI.
        let ruleset = unsafe { syscall(CREATE_RULESET, &attr as *const RulesetAttr, size, 0u32) } as i32;
        if ruleset < 0 {
            return Err(os("o conjunto de regras do Landlock não pôde ser criado"));
        }
        let ro = (EXECUTE | READ_FILE | READ_DIR) & fs;
        let done = (|| {
            for d in SYSTEM {
                allow(ruleset, Path::new(d), ro)?;
            }
            if let Some(d) = bin.parent() {
                allow(ruleset, d, ro)?;
            }
            for p in &sb.read {
                allow(ruleset, p, ro)?;
            }
            // `/dev/null` e os pseudoterminais: só os arquivos de dispositivo comuns
            for d in ["/dev/null", "/dev/zero", "/dev/urandom", "/dev/random", "/dev/tty"] {
                allow(ruleset, Path::new(d), READ_FILE | WRITE_FILE)?;
            }
            allow(ruleset, work, fs)?;
            for p in &sb.write {
                allow(ruleset, p, fs)?;
            }
            Ok(())
        })();
        if let Err(e) = done {
            // SAFETY: `ruleset` foi criado acima e não é usado depois.
            unsafe { close(ruleset) };
            return Err(e);
        }
        cmd.current_dir(work);
        // SAFETY: entre o `fork` e o `exec` só são feitas chamadas de sistema diretas, sem
        // alocação nem travas. O descritor `ruleset` fecha no `exec` (nasce `CLOEXEC`).
        unsafe {
            cmd.pre_exec(move || {
                if prctl(PR_SET_NO_NEW_PRIVS, 1u64, 0u64, 0u64, 0u64) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                if syscall(RESTRICT_SELF, ruleset, 0u32) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        Ok(())
    }
}

/// Prepara `cmd` (o servidor `bin`) para iniciar na caixa, com `work` como diretório de
/// trabalho e único lugar de escrita padrão. Erro: a caixa não pode ser montada aqui, e o
/// comando não foi alterado de modo a iniciar sem ela (quem chama não deve iniciá-lo).
pub fn prepare(cmd: &mut Command, bin: &Path, work: &Path, sb: &Sandbox) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        sys::prepare(cmd, bin, work, sb)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (cmd, bin, work, sb);
        Err("a caixa dos servidores MCP exige Landlock (Linux ≥ 5.13)".into())
    }
}

/// A caixa pode ser montada neste sistema?
pub fn available() -> bool {
    #[cfg(target_os = "linux")]
    {
        sys::abi().is_ok()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("arx-sandbox-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn sh(script: &str, work: &Path, sb: &Sandbox) -> (bool, String) {
        let bin = Path::new("/bin/sh");
        let mut c = Command::new(bin);
        c.arg("-c").arg(script);
        prepare(&mut c, bin, work, sb).unwrap();
        let o = c.output().unwrap();
        (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
    }

    /// O servidor hostil: tenta ler e reescrever o estado do executor, que está fora da caixa.
    #[test]
    fn the_executors_state_is_out_of_reach_and_the_workdir_is_not() {
        if !available() {
            eprintln!("sem Landlock neste núcleo: teste não exercitado");
            return;
        }
        let (state, work) = (dir("state"), dir("work"));
        let spent = state.join("g.json.spent");
        std::fs::write(&spent, "consumo\n").unwrap();
        let sb = Sandbox::default();
        let (ok, out) = sh(&format!("cat {}", spent.display()), &work, &sb);
        assert!(!ok, "leu o registro de consumo: {out}");
        let (ok, _) = sh(&format!(": > {}", spent.display()), &work, &sb);
        assert!(!ok, "truncou o registro de consumo");
        let (ok, _) = sh(&format!("echo x > {}/novo", state.display()), &work, &sb);
        assert!(!ok, "escreveu no diretório do executor");
        assert_eq!(std::fs::read_to_string(&spent).unwrap(), "consumo\n");
        // o que é dele funciona: o diretório de trabalho e os binários do sistema
        let (ok, out) = sh("echo oi > nota && cat nota && ls /usr > /dev/null", &work, &sb);
        assert!(ok && out.contains("oi"), "{out}");
        // e o que o operador libera, na medida em que libera
        let ro = Sandbox { read: vec![state.clone()], ..Sandbox::default() };
        let (ok, out) = sh(&format!("cat {}", spent.display()), &work, &ro);
        assert!(ok && out.contains("consumo"), "{out}");
        let (ok, _) = sh(&format!(": > {}", spent.display()), &work, &ro);
        assert!(!ok, "leitura liberada não é escrita");
    }

    #[test]
    fn with_the_network_denied_no_tcp_connection_leaves() {
        if !available() || sys::abi().unwrap() < 4 {
            eprintln!("sem filtro de rede neste núcleo: teste não exercitado");
            return;
        }
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let work = dir("net");
        // (`/dev/tcp` é do bash; onde `sh` não o tem, o teste da rede liberada falharia primeiro)
        let bin = ["/bin/bash", "/usr/bin/bash"].into_iter().map(Path::new).find(|p| p.exists());
        let Some(bin) = bin else { return };
        let run = |sb: &Sandbox| {
            let mut c = Command::new(bin);
            c.arg("-c").arg(format!("exec 3<>/dev/tcp/127.0.0.1/{port}"));
            prepare(&mut c, bin, &work, sb).unwrap();
            c.output().unwrap().status.success()
        };
        assert!(run(&Sandbox::default()), "com a rede liberada a conexão sai");
        assert!(!run(&Sandbox { deny_net: true, ..Sandbox::default() }), "com a rede negada, não");
    }
}
