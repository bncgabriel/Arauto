//! Filtro do grafo: esconder branches ou mostrar só algumas. Aplicado nas
//! pontas do rev-walk, antes do motor de lanes: os commits que sobram são
//! sempre fechados para baixo (todo pai de um commit visível também é visível),
//! então as lanes continuam contínuas sem código novo no motor.

use std::collections::HashSet;

use arauto_git::read::RefTip;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Branches escondidas ou isoladas. Os nomes são os curtos (`main`,
/// `origin/main`); tags não entram.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct GraphFilter {
    /// Branches que somem do grafo (com os commits que só elas alcançam).
    #[serde(default)]
    pub hidden: Vec<String>,
    /// Se houver alguma, o grafo mostra só o que elas alcançam.
    #[serde(default)]
    pub isolated: Vec<String>,
}

/// Nome curto de uma branch (local ou remota); `None` para HEAD e tags.
fn branch_name(full: &str) -> Option<&str> {
    ["refs/heads/", "refs/remotes/"]
        .iter()
        .find_map(|p| full.strip_prefix(p))
}

/// O filtro resolvido contra as refs de um repositório.
#[derive(Debug)]
pub(crate) struct Selection {
    /// Há algo a filtrar; senão vale o comportamento de sempre (todas as pontas).
    active: bool,
    /// Só as branches em `shown` entram.
    isolating: bool,
    shown: HashSet<String>,
    hidden: HashSet<String>,
}

impl Selection {
    /// Resolve o filtro contra as pontas: ignora nomes que não existem como
    /// branch e nunca esconde `current` (a branch atual).
    pub(crate) fn new(filter: &GraphFilter, tips: &[RefTip], current: Option<&str>) -> Self {
        let existing: HashSet<&str> = tips.iter().filter_map(|t| branch_name(&t.name)).collect();
        let keep = |names: &[String]| -> HashSet<String> {
            names
                .iter()
                .filter(|n| existing.contains(n.as_str()))
                .cloned()
                .collect()
        };
        let shown = keep(&filter.isolated);
        let mut hidden = keep(&filter.hidden);
        if let Some(current) = current {
            hidden.remove(current);
        }
        let isolating = !shown.is_empty();
        Self {
            active: isolating || !hidden.is_empty(),
            isolating,
            shown,
            hidden,
        }
    }

    fn selected(&self, branch: &str) -> bool {
        (!self.isolating || self.shown.contains(branch)) && !self.hidden.contains(branch)
    }

    /// A ponta serve de raiz do walk? Com filtro ativo, tags não servem (senão
    /// segurariam commits de branch oculta) e `HEAD` só serve fora do isolamento.
    pub(crate) fn walks(&self, tip: &RefTip) -> bool {
        if !self.active {
            return true;
        }
        match branch_name(&tip.name) {
            Some(branch) => self.selected(branch),
            None => tip.name == "HEAD" && !self.isolating,
        }
    }

    /// O nome da ponta aparece como rótulo nos commits visíveis? Tags e `HEAD`
    /// sempre; branches só se estiverem selecionadas.
    pub(crate) fn labels(&self, tip: &RefTip) -> bool {
        !self.active || branch_name(&tip.name).is_none_or(|b| self.selected(b))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gix::ObjectId;

    fn tip(name: &str, n: u8) -> RefTip {
        RefTip {
            name: name.into(),
            commit: ObjectId::from_hex(format!("{n:02x}").repeat(20).as_bytes()).unwrap(),
        }
    }

    fn tips() -> Vec<RefTip> {
        vec![
            tip("HEAD", 1),
            tip("refs/heads/main", 1),
            tip("refs/heads/feature", 2),
            tip("refs/remotes/origin/main", 1),
            tip("refs/remotes/origin/feature", 2),
            tip("refs/tags/v1", 3),
        ]
    }

    fn names(tips: &[RefTip], pick: impl Fn(&RefTip) -> bool) -> Vec<&str> {
        tips.iter()
            .filter(|t| pick(t))
            .map(|t| t.name.as_str())
            .collect()
    }

    fn filter(hidden: &[&str], isolated: &[&str]) -> GraphFilter {
        GraphFilter {
            hidden: hidden.iter().map(|s| (*s).to_owned()).collect(),
            isolated: isolated.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    #[test]
    fn empty_filter_walks_and_labels_everything() {
        let tips = tips();
        let sel = Selection::new(&GraphFilter::default(), &tips, Some("main"));
        assert_eq!(names(&tips, |t| sel.walks(t)).len(), tips.len());
        assert_eq!(names(&tips, |t| sel.labels(t)).len(), tips.len());
    }

    #[test]
    fn hidden_drops_only_that_branch_tip_and_label() {
        let tips = tips();
        let sel = Selection::new(&filter(&["feature"], &[]), &tips, Some("main"));
        let walked = names(&tips, |t| sel.walks(t));
        assert_eq!(
            walked,
            [
                "HEAD",
                "refs/heads/main",
                "refs/remotes/origin/main",
                "refs/remotes/origin/feature",
            ]
        );
        let labeled = names(&tips, |t| sel.labels(t));
        assert!(!labeled.contains(&"refs/heads/feature"));
        assert!(
            labeled.contains(&"refs/remotes/origin/feature"),
            "remota é outra ref"
        );
        assert!(labeled.contains(&"refs/tags/v1"), "tag segue como rótulo");
        assert!(labeled.contains(&"HEAD"));
    }

    #[test]
    fn with_a_filter_active_tags_are_not_walk_roots() {
        let tips = tips();
        let sel = Selection::new(&filter(&["feature"], &[]), &tips, Some("main"));
        assert!(!names(&tips, |t| sel.walks(t)).contains(&"refs/tags/v1"));
    }

    #[test]
    fn isolated_walks_only_the_chosen_branches() {
        let tips = tips();
        let sel = Selection::new(&filter(&[], &["main"]), &tips, Some("feature"));
        assert_eq!(names(&tips, |t| sel.walks(t)), ["refs/heads/main"]);
        let labeled = names(&tips, |t| sel.labels(t));
        assert!(labeled.contains(&"refs/heads/main"));
        assert!(!labeled.contains(&"refs/heads/feature"));
        assert!(!labeled.contains(&"refs/remotes/origin/main"));
        assert!(labeled.contains(&"HEAD"));
        assert!(labeled.contains(&"refs/tags/v1"));
    }

    #[test]
    fn current_branch_is_never_hidden() {
        let tips = tips();
        let sel = Selection::new(&filter(&["main", "feature"], &[]), &tips, Some("main"));
        let walked = names(&tips, |t| sel.walks(t));
        assert!(walked.contains(&"HEAD"));
        assert!(walked.contains(&"refs/heads/main"));
        assert!(!walked.contains(&"refs/heads/feature"));
    }

    #[test]
    fn unknown_names_are_ignored() {
        let tips = tips();
        let sel = Selection::new(&filter(&["apagada"], &["sumiu"]), &tips, Some("main"));
        assert_eq!(names(&tips, |t| sel.walks(t)).len(), tips.len());
        assert_eq!(names(&tips, |t| sel.labels(t)).len(), tips.len());
        // Isolamento só com nomes que não existem: mostra tudo, como sem filtro.
        let sel = Selection::new(&filter(&[], &["sumiu"]), &tips, Some("main"));
        assert_eq!(names(&tips, |t| sel.walks(t)).len(), tips.len());
    }

    #[test]
    fn hidden_wins_over_isolated_and_can_empty_the_graph() {
        let tips = tips();
        let sel = Selection::new(&filter(&["feature"], &["feature"]), &tips, Some("main"));
        assert!(names(&tips, |t| sel.walks(t)).is_empty());
    }

    #[test]
    fn detached_head_still_roots_the_walk_when_hiding() {
        let tips = tips();
        let sel = Selection::new(&filter(&["feature"], &[]), &tips, None);
        assert!(names(&tips, |t| sel.walks(t)).contains(&"HEAD"));
    }

    #[test]
    fn filter_serde_tolerates_missing_fields() {
        let f: GraphFilter = serde_json::from_str(r#"{"hidden":["a"]}"#).unwrap();
        assert_eq!(f, filter(&["a"], &[]));
    }
}
