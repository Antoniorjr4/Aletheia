//! **ath-cee** — Confinamento de Efeitos Externos (E7.2b).
//!
//! Componentes puros, sem rede, sem ambiente e sem estado próprio:
//!
//! * [`modelo`]: padrões de recurso, escopos, átomos, contenção e contenção residual;
//! * [`canonico`]: JSON canônico restrito (RFC 8785, subconjunto) e hash com rótulo de domínio;
//! * [`catalogo`]: o catálogo `K`, a tabela `Π` e a resolução única de operação;
//! * [`manifesto`]: o manifesto do operador (Ed25519), a revogação encadeada e as regras de
//!   admissão sobre o estado (a persistência é da E7.2c);
//! * [`juizo`]: o juízo estático CEE-S sobre um módulo já aceito pelo verificador convencional;
//! * [`matcher`]: o decisor de uma requisição concreta.
//!
//! O monitor que usa o decisor em cada requisição do ARX **não** faz parte desta etapa: nenhuma
//! execução pode alegar certificação CEE com o que está aqui.

pub mod canonico;
pub mod catalogo;
pub mod juizo;
pub mod manifesto;
pub mod matcher;
pub mod modelo;

/// A versão do decisor, gravada no registro de decisão `D`.
pub const VERSAO: &str = concat!("ath-cee/", env!("CARGO_PKG_VERSION"));
