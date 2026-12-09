//! Eclética Connect: o analista volta sozinho depois de "Reiniciar o dispositivo remoto".
//!
//! A senha temporária só existe na memória e é sorteada de novo quando o computador liga,
//! então a reconexão automática do analista chegava com a senha antiga e era recusada.
//! Antes de reiniciar, a sessão que pediu o reinício é gravada num arquivo da pasta de
//! configuração do serviço. Depois que o computador liga, só essa sessão (mesmo ID,
//! mesmo nome e mesmo session_id de quem controla), com a mesma senha, entra de novo.
//! Isso vale uma vez só e por até `VALIDADE_SEGUNDOS`; depois o arquivo é apagado.

use hbb_common::{
    config::Config,
    log,
    password_security::{decrypt_str_or_original, encrypt_str_or_original},
};
use serde_derive::{Deserialize, Serialize};

/// Por quanto tempo depois do pedido de reinício a sessão ainda pode voltar.
pub const VALIDADE_SEGUNDOS: i64 = 60 * 60;
const ARQUIVO: &str = "ecletica_reconexao_reinicio.json";
const VERSAO_CIFRA: &str = "00";
const TAMANHO_MAX_CIFRA: usize = 128;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct SessaoGravada {
    pub peer_id: String,
    pub name: String,
    pub session_id: u64,
    senha: String,
    pub tfa: bool,
    /// Segundos Unix até quando a sessão pode voltar.
    pub ate: i64,
}

fn agora() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn caminho() -> std::path::PathBuf {
    Config::path(ARQUIVO)
}

impl SessaoGravada {
    pub fn nova(peer_id: &str, name: &str, session_id: u64, senha: &str, tfa: bool, agora: i64) -> Self {
        Self {
            peer_id: peer_id.to_owned(),
            name: name.to_owned(),
            session_id,
            senha: encrypt_str_or_original(senha, VERSAO_CIFRA, TAMANHO_MAX_CIFRA),
            tfa,
            ate: agora + VALIDADE_SEGUNDOS,
        }
    }

    pub fn senha(&self) -> String {
        decrypt_str_or_original(&self.senha, VERSAO_CIFRA).0
    }

    pub fn valida_em(&self, agora: i64) -> bool {
        agora <= self.ate && self.ate - agora <= VALIDADE_SEGUNDOS
    }

    /// O computador ja religou depois do pedido de reinicio? Enquanto o Windows ainda esta
    /// desligando, o servico do Connect reabre e o analista reconecta em segundos: essa volta
    /// nao pode gastar o uso unico (bug: a sessao era apagada antes do reinicio de verdade e,
    /// quando o computador voltava, pedia senha de novo).
    pub fn ja_reiniciou(&self, ligado_desde: i64) -> bool {
        ligado_desde > self.ate - VALIDADE_SEGUNDOS
    }

    pub fn mesma_sessao(&self, peer_id: &str, name: &str, session_id: u64) -> bool {
        self.peer_id == peer_id && self.name == name && self.session_id == session_id
    }
}

/// Grava a sessão que pediu o reinício. Sessões sem senha temporária (senha permanente,
/// clique para aceitar) não precisam: a senha permanente continua valendo depois de ligar.
pub fn gravar(peer_id: &str, name: &str, session_id: u64, senha: &str, tfa: bool) {
    if senha.is_empty() || session_id == 0 {
        return;
    }
    let sessao = SessaoGravada::nova(peer_id, name, session_id, senha, tfa, agora());
    let texto = match serde_json::to_string(&sessao) {
        Ok(t) => t,
        Err(e) => {
            log::error!("reconexao apos reinicio: nao consegui montar o arquivo: {e}");
            return;
        }
    };
    let caminho = caminho();
    if let Some(pasta) = caminho.parent() {
        let _ = std::fs::create_dir_all(pasta);
    }
    match std::fs::write(&caminho, texto) {
        Ok(()) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&caminho, std::fs::Permissions::from_mode(0o600));
            }
            log::info!("reconexao apos reinicio: sessao gravada por {VALIDADE_SEGUNDOS}s");
        }
        Err(e) => log::error!("reconexao apos reinicio: nao consegui gravar {caminho:?}: {e}"),
    }
}

/// A sessão gravada, se ainda estiver no prazo. Um arquivo vencido ou ilegível é apagado.
pub fn ler() -> Option<SessaoGravada> {
    let caminho = caminho();
    let texto = std::fs::read_to_string(&caminho).ok()?;
    match serde_json::from_str::<SessaoGravada>(&texto) {
        Ok(sessao) if sessao.valida_em(agora()) => Some(sessao),
        _ => {
            apagar();
            None
        }
    }
}

/// Segundos Unix de quando o computador ligou pela ultima vez.
pub fn ligado_desde() -> i64 {
    hbb_common::sysinfo::System::new().boot_time() as i64
}

/// Apaga o arquivo: a sessão já voltou (uso único) ou venceu.
pub fn apagar() {
    let caminho = caminho();
    if caminho.exists() {
        match std::fs::remove_file(&caminho) {
            Ok(()) => log::info!("reconexao apos reinicio: arquivo apagado"),
            Err(e) => log::error!("reconexao apos reinicio: nao consegui apagar {caminho:?}: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vale_por_uma_hora_e_so_para_a_mesma_sessao() {
        let s = SessaoGravada::nova("123", "Analista", 42, "abc123", false, 1_000);
        assert_eq!(s.senha(), "abc123");
        assert!(s.valida_em(1_000));
        assert!(s.valida_em(1_000 + 60 * 60));
        assert!(!s.valida_em(1_000 + 60 * 60 + 1));
        // Relógio voltando muito para trás não estica o prazo.
        assert!(!s.valida_em(1_000 - 60 * 60 - 1));
        assert!(s.mesma_sessao("123", "Analista", 42));
        assert!(!s.mesma_sessao("123", "Analista", 43));
        assert!(!s.mesma_sessao("999", "Analista", 42));
    }

    #[test]
    fn so_gasta_depois_que_o_computador_religou() {
        // Gravada as 1_000 (ate = 1_000 + 1h). Ligado desde antes do pedido: ainda desligando.
        let s = SessaoGravada::nova("123", "Analista", 42, "abc123", false, 1_000);
        assert!(!s.ja_reiniciou(500));
        assert!(!s.ja_reiniciou(1_000));
        // Ligou depois do pedido: reiniciou de verdade.
        assert!(s.ja_reiniciou(1_040));
    }
}
