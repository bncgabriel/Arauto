//! Tipos neutros de provedor que atravessam o IPC.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Provedor de hospedagem de um repositório.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum Provider {
    GitHub,
    GitLab,
}

impl Provider {
    /// Provedor de um host, sem rede: github.com, `SUB.ghe.com` (um rótulo só) e
    /// gitlab.com. GHES e GitLab auto-hospedado só se descobrem pela sondagem
    /// (`detect`).
    pub fn from_host(host: &str) -> Option<Self> {
        match host {
            "github.com" => Some(Self::GitHub),
            "gitlab.com" => Some(Self::GitLab),
            _ => host
                .strip_suffix(".ghe.com")
                .filter(|sub| !sub.is_empty() && !sub.contains('.'))
                .map(|_| Self::GitHub),
        }
    }

    /// O que o provedor sabe fazer, sem precisar de um cliente conectado.
    pub fn capabilities(self) -> Capabilities {
        match self {
            Self::GitHub => Capabilities {
                draft: true,
                auto_merge: true,
                merge_after: false,
                reviewers_teams: true,
                device_flow: true,
            },
            // Sem adaptador ainda (S19 a S21); nada é prometido à interface.
            Self::GitLab => Capabilities {
                draft: false,
                auto_merge: false,
                merge_after: false,
                reviewers_teams: false,
                device_flow: false,
            },
        }
    }
}

/// O que o provedor sabe fazer, para a interface esconder o que não existe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Capabilities {
    /// Pull request em rascunho.
    pub draft: bool,
    /// Merge automático quando as verificações passam.
    pub auto_merge: bool,
    /// Merge agendado para depois que o pipeline termina.
    pub merge_after: bool,
    /// Pedir revisão a times, não só a pessoas.
    pub reviewers_teams: bool,
    /// Login pelo navegador com código.
    pub device_flow: bool,
}

/// Repositório no provedor, detectado a partir de um remoto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct ForgeRepo {
    pub host: String,
    pub owner: String,
    pub name: String,
    /// Remoto local que aponta para ele (ex.: `origin`).
    pub remote: String,
    pub web_url: String,
}

/// Conta conectada a um host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct ForgeAccount {
    pub host: String,
    pub login: String,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// Repositório da conta no provedor, para clonar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct AccountRepo {
    /// `dono/nome`.
    pub full_name: String,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// `public`, `private` ou `internal`.
    pub visibility: String,
    pub clone_url: String,
    pub ssh_url: String,
    /// Último push ou atualização, em ISO 8601.
    pub updated_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum PrState {
    Open,
    Closed,
    Merged,
}

/// Estado do CI de um commit, já combinado: falha > pendente > sucesso.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum CiState {
    Success,
    Failure,
    Pending,
    /// Sem status nem check runs.
    None,
}

/// PR aberto e o CI do commit de topo da branch dele.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct PrHead {
    pub number: u32,
    /// SHA completo do commit de topo, em minúsculas.
    pub head_sha: String,
    /// Endereço do PR no navegador.
    pub url: String,
    pub draft: bool,
    pub ci_state: CiState,
}

/// Linha da lista de pull requests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct PullRequest {
    pub number: u32,
    pub title: String,
    pub author: String,
    /// Branch de origem.
    pub head: String,
    /// Branch de destino.
    pub base: String,
    /// A branch de origem está neste mesmo repositório (não é de um fork).
    pub same_repo: bool,
    pub draft: bool,
    pub state: PrState,
    pub url: String,
    /// ISO 8601, como a API devolve.
    pub updated_at: String,
    /// Pessoas a quem a revisão foi pedida e ainda não revisaram.
    pub requested_reviewers: Vec<String>,
    /// Merge automático ligado: acontece sozinho quando os checks passarem.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_merge: Option<AutoMerge>,
}

/// Merge automático ligado num PR.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct AutoMerge {
    /// Login de quem ligou (vazio se a conta foi apagada).
    pub enabled_by: String,
    pub method: MergeMethod,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct PrReview {
    pub author: String,
    /// APPROVED, CHANGES_REQUESTED, COMMENTED, DISMISSED.
    pub state: String,
    pub body: String,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub submitted_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct PrComment {
    pub author: String,
    pub body: String,
    pub created_at: String,
}

/// Arquivo alterado com o patch como a API devolve (só os hunks).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrFile {
    pub filename: String,
    pub previous_filename: Option<String>,
    pub status: String,
    pub patch: Option<String>,
}

/// Commit de um pull request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct PrCommit {
    pub sha: String,
    /// Primeira linha da mensagem.
    pub summary: String,
    pub author: String,
}

/// Check (GitHub Actions e afins) do último commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct Check {
    pub name: String,
    /// queued, in_progress, completed.
    pub status: String,
    /// success, failure, neutral, cancelled, skipped, timed_out… quando terminou.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conclusion: Option<String>,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// Detalhes de um pull request. Os arquivos vêm à parte (`PrFile`), para a
/// camada de cima convertê-los no mesmo formato de diff do resto do app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrDetails {
    pub pr: PullRequest,
    pub body: String,
    pub head_sha: String,
    /// `None` enquanto o GitHub ainda calcula.
    pub mergeable: Option<bool>,
    /// clean, dirty (conflito), blocked, behind, unstable, unknown, draft.
    pub mergeable_state: String,
    pub additions: u32,
    pub deletions: u32,
    pub labels: Vec<Label>,
    pub assignees: Vec<String>,
    pub milestone: Option<Milestone>,
    pub requested_reviewers: Vec<String>,
    pub reviews: Vec<PrReview>,
    pub comments: Vec<PrComment>,
    pub commits: Vec<PrCommit>,
    pub checks: Vec<Check>,
    pub files: Vec<PrFile>,
}

/// Dados de um pull request novo.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, TS)]
#[ts(export)]
pub struct NewPull {
    pub title: String,
    pub body: String,
    /// Branch de origem (já no remoto).
    pub head: String,
    /// Branch de destino.
    pub base: String,
    pub draft: bool,
    pub labels: Vec<String>,
    pub assignees: Vec<String>,
    pub reviewers: Vec<String>,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub milestone: Option<u32>,
}

/// PR criado; `failed` lista o que não foi aplicado depois (labels,
/// revisores…), para a tela avisar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct CreatedPull {
    pub pr: PullRequest,
    pub failed: Vec<String>,
}

/// Comparação entre duas branches no provedor, para o formulário de PR.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct Comparison {
    pub ahead_by: u32,
    pub behind_by: u32,
    pub commits: Vec<PrCommit>,
    pub files: u32,
}

/// Pessoa que pode revisar ou ser responsável.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct Collaborator {
    pub login: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ReviewEvent {
    Approve,
    RequestChanges,
    Comment,
}

/// Lado do diff em que um comentário na linha se apoia.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum DiffSide {
    /// Versão antiga (linha removida).
    Left,
    /// Versão nova (linha adicionada ou de contexto).
    Right,
}

/// Comentário numa conversa de revisão do PR.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct ReviewComment {
    /// Identificador usado para responder.
    #[ts(type = "number")]
    pub id: u64,
    /// Vazio quando a conta foi removida.
    pub author: String,
    pub body: String,
    pub created_at: String,
    pub url: String,
    /// Trecho de código a que o comentário se refere.
    pub diff_hunk: String,
}

/// Conversa de revisão ancorada numa linha do diff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct ReviewThread {
    /// Identificador da conversa, usado para resolver.
    pub id: String,
    pub path: String,
    pub side: DiffSide,
    /// `None` quando o comentário saiu do diff (desatualizado).
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    /// Linha de quando o comentário foi escrito.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original_line: Option<u32>,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_line: Option<u32>,
    pub resolved: bool,
    pub outdated: bool,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolved_by: Option<String>,
    /// A conta pode resolver ou reabrir esta conversa.
    pub can_resolve: bool,
    /// A primeira é a raiz; ordem cronológica.
    pub comments: Vec<ReviewComment>,
}

/// Comentário novo na linha, enviado junto da revisão.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, TS)]
#[ts(export)]
pub struct NewReviewComment {
    pub path: String,
    pub line: u32,
    pub side: DiffSide,
    pub body: String,
}

/// Revisão a enviar: o veredito, o texto e os comentários na linha.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, TS)]
#[ts(export)]
pub struct NewReview {
    /// Commit do PR que o revisor viu; os comentários nascem ancorados nele.
    pub head_sha: String,
    pub event: ReviewEvent,
    pub body: String,
    pub comments: Vec<NewReviewComment>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum MergeMethod {
    /// Merge commit: o histórico mostra a branch saindo e voltando.
    Merge,
    Squash,
    Rebase,
}

/// Etiqueta de issue ou PR.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct Label {
    pub name: String,
    /// Cor em hexadecimal, sem `#`.
    pub color: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct Milestone {
    pub number: u32,
    pub title: String,
}

/// Issue do repositório.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct Issue {
    pub number: u32,
    pub title: String,
    pub body: String,
    pub author: String,
    /// `open` ou `closed`.
    pub state: String,
    pub labels: Vec<Label>,
    pub assignees: Vec<String>,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub milestone: Option<Milestone>,
    pub comments: u32,
    pub url: String,
    /// ISO 8601, como a API devolve.
    pub created_at: String,
}

/// Filtro da lista de issues.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum IssueState {
    Open,
    Closed,
}

/// Dados de uma issue nova.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, TS)]
#[ts(export)]
pub struct NewIssue {
    pub title: String,
    pub body: String,
    pub labels: Vec<String>,
    pub assignees: Vec<String>,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub milestone: Option<u32>,
}

/// Opções para o formulário de nova issue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct IssueOptions {
    pub labels: Vec<Label>,
    pub milestones: Vec<Milestone>,
}

/// Item de "Meu trabalho": PR ou issue de qualquer repositório da conta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct WorkItem {
    pub is_pull: bool,
    /// `dono/nome`.
    pub repo: String,
    pub number: u32,
    pub title: String,
    pub author: String,
    pub draft: bool,
    pub url: String,
    pub updated_at: String,
}

/// O que precisa da pessoa em todos os repositórios da conta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct MyWork {
    pub host: String,
    /// PRs que pedem a revisão da pessoa.
    pub review: Vec<WorkItem>,
    /// PRs abertos pela pessoa.
    pub authored: Vec<WorkItem>,
    /// Issues abertas atribuídas à pessoa.
    pub assigned: Vec<WorkItem>,
}

/// Execução de um workflow (GitHub Actions).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct PipelineRun {
    #[ts(type = "number")]
    pub id: u64,
    /// Número da execução dentro do workflow (`#413`).
    pub number: u32,
    /// Nome do workflow (ex.: `CI`).
    pub workflow: String,
    /// Título mostrado pelo provedor (em geral, a mensagem do commit).
    pub title: String,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    pub sha: String,
    /// push, pull_request, workflow_dispatch…
    pub event: String,
    /// queued, in_progress, completed, waiting…
    pub status: String,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conclusion: Option<String>,
    pub actor: String,
    /// Pull request ligado à execução, se houver.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pull: Option<u32>,
    pub created_at: String,
    pub updated_at: String,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
    pub url: String,
}

/// Passo de um job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct PipelineStep {
    pub number: u32,
    pub name: String,
    pub status: String,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conclusion: Option<String>,
}

/// Job de uma execução.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct PipelineJob {
    #[ts(type = "number")]
    pub id: u64,
    pub name: String,
    pub status: String,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conclusion: Option<String>,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<String>,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runner: Option<String>,
    pub url: String,
    pub steps: Vec<PipelineStep>,
}

/// Fim do log de um job. `available` é falso enquanto o provedor ainda não o
/// publicou (o GitHub só entrega o log quando o job termina).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct JobLog {
    pub available: bool,
    /// Número da primeira linha de `lines` no log inteiro.
    pub first_line: u32,
    pub lines: Vec<String>,
}
