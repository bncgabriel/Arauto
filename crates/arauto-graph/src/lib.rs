//! Motor de lanes do grafo de commits.
//!
//! Recebe os commits em ordem topológica (filho antes do pai) e devolve, para
//! cada um, uma [`Row`]: a lane do nó e os segmentos que a interface desenha.
//! Puro e sem IO; o tipo do id é genérico (no app, o `ObjectId` do gix).
//!
//! O estado entre linhas ([`LaneState`]) é pequeno e clonável: guardar uma cópia
//! a cada N linhas permite recalcular só o topo quando chegam commits novos.

/// Um trecho a desenhar numa linha do grafo. A linha vai do topo (y = 0) à
/// base (y = 1); o nó fica no meio, na lane [`Row::lane`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Segment {
    /// A lane atravessa a linha sem tocar no nó.
    Pass { lane: u16, color: u16 },
    /// Do topo da lane `from` até o nó (filhos chegando ao commit).
    In { from: u16, color: u16 },
    /// Do nó até a base da lane `to` (caminho para um pai).
    Out { to: u16, color: u16 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// Lane onde o nó é desenhado.
    pub lane: u16,
    /// Cor do nó (índice estável enquanto a lane existir; a interface aplica a paleta).
    pub color: u16,
    /// Segmentos ordenados de forma determinística.
    pub segments: Vec<Segment>,
}

impl Row {
    /// Maior índice de lane usado nesta linha, para calcular a largura.
    pub fn max_lane(&self) -> u16 {
        self.segments
            .iter()
            .map(|s| match *s {
                Segment::Pass { lane, .. } => lane,
                Segment::In { from, .. } => from,
                Segment::Out { to, .. } => to,
            })
            .chain(std::iter::once(self.lane))
            .max()
            .unwrap_or(0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Lane<Id> {
    /// Commit que esta lane está esperando (o pai do último nó dela).
    target: Id,
    color: u16,
}

/// Lanes ativas entre uma linha e a próxima.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaneState<Id> {
    lanes: Vec<Option<Lane<Id>>>,
    next_color: u16,
}

impl<Id: Copy + Eq> Default for LaneState<Id> {
    fn default() -> Self {
        Self {
            lanes: Vec::new(),
            next_color: 0,
        }
    }
}

impl<Id: Copy + Eq> LaneState<Id> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Quantidade de lanes ativas (largura atual do grafo).
    pub fn width(&self) -> usize {
        self.lanes.len()
    }

    /// Processa o próximo commit da ordem topológica.
    pub fn push(&mut self, id: Id, parents: &[Id]) -> Row {
        let mut segments = Vec::with_capacity(self.lanes.len() + parents.len() + 1);

        // Lanes que esperavam este commit: chegam ao nó e, exceto a do nó, terminam.
        let mut node: Option<(usize, u16)> = None;
        for (i, slot) in self.lanes.iter_mut().enumerate() {
            let Some(lane) = *slot else { continue };
            if lane.target != id {
                continue;
            }
            segments.push(Segment::In {
                from: i as u16,
                color: lane.color,
            });
            if node.is_none() {
                node = Some((i, lane.color));
            } else {
                *slot = None;
            }
        }
        // Nenhuma lane esperava: é a ponta de uma branch, abre lane nova.
        let (node_lane, color) = match node {
            Some(n) => n,
            None => {
                let color = self.new_color();
                (self.free_slot(), color)
            }
        };
        // Ocupa o slot do nó até decidir o que segue dele, para não ser reaproveitado.
        self.lanes[node_lane] = Some(Lane { target: id, color });

        for (i, slot) in self.lanes.iter().enumerate() {
            if let Some(lane) = slot
                && i != node_lane
            {
                segments.push(Segment::Pass {
                    lane: i as u16,
                    color: lane.color,
                });
            }
        }

        match parents.split_first() {
            None => self.lanes[node_lane] = None, // commit raiz
            Some((&first, rest)) => {
                // O primeiro pai continua na lane do nó.
                self.lanes[node_lane] = Some(Lane {
                    target: first,
                    color,
                });
                segments.push(Segment::Out {
                    to: node_lane as u16,
                    color,
                });
                for (k, &p) in rest.iter().enumerate() {
                    if p == first || rest[..k].contains(&p) {
                        continue; // pai repetido
                    }
                    // Outro pai já esperado por uma lane: liga nela; senão abre uma nova.
                    let existing = self.lanes.iter().enumerate().find_map(|(i, s)| match s {
                        Some(l) if i != node_lane && l.target == p => Some((i, l.color)),
                        _ => None,
                    });
                    let (to, c) = match existing {
                        Some(e) => e,
                        None => {
                            let c = self.new_color();
                            let slot = self.free_slot();
                            self.lanes[slot] = Some(Lane {
                                target: p,
                                color: c,
                            });
                            (slot, c)
                        }
                    };
                    segments.push(Segment::Out {
                        to: to as u16,
                        color: c,
                    });
                }
            }
        }

        while matches!(self.lanes.last(), Some(None)) {
            self.lanes.pop();
        }
        segments.sort_unstable();
        Row {
            lane: node_lane as u16,
            color,
            segments,
        }
    }

    fn free_slot(&mut self) -> usize {
        match self.lanes.iter().position(Option::is_none) {
            Some(i) => i,
            None => {
                self.lanes.push(None);
                self.lanes.len() - 1
            }
        }
    }

    fn new_color(&mut self) -> u16 {
        let c = self.next_color;
        self.next_color = self.next_color.wrapping_add(1);
        c
    }
}

/// Calcula todas as linhas de uma vez.
pub fn layout<'a, Id: Copy + Eq + 'a>(
    commits: impl IntoIterator<Item = (Id, &'a [Id])>,
) -> Vec<Row> {
    let mut state = LaneState::new();
    commits
        .into_iter()
        .map(|(id, parents)| state.push(id, parents))
        .collect()
}

pub mod encoding;
mod window;

pub use window::Checkpoints;

#[cfg(test)]
mod tests;
