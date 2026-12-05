//! Linhas sob demanda. Guardar todas as linhas de um histórico grande custa
//! centenas de MB; guardar só o [`LaneState`] a cada `every` linhas custa
//! pouco, e qualquer janela visível é recalculada a partir do checkpoint
//! anterior a ela (no máximo `every - 1` linhas de trabalho extra).

use crate::{LaneState, Row};

#[derive(Debug, Clone)]
pub struct Checkpoints<Id> {
    every: usize,
    /// `states[k]` é o estado antes da linha `k * every`.
    states: Vec<LaneState<Id>>,
    len: usize,
}

impl<Id: Copy + Eq> Checkpoints<Id> {
    pub fn new(every: usize) -> Self {
        assert!(every > 0);
        Self {
            every,
            states: Vec::new(),
            len: 0,
        }
    }

    /// Calcula o layout inteiro guardando os checkpoints. `commits` é o histórico
    /// em ordem topológica.
    pub fn build<'a>(every: usize, commits: impl IntoIterator<Item = (Id, &'a [Id])>) -> Self
    where
        Id: 'a,
    {
        let mut cp = Self::new(every);
        let mut state = LaneState::new();
        for (id, parents) in commits {
            cp.observe(&state);
            state.push(id, parents);
        }
        cp
    }

    /// Chamado antes de cada linha, para quem já calcula as linhas por conta própria.
    pub fn observe(&mut self, state_before_row: &LaneState<Id>) {
        if self.len % self.every == 0 {
            self.states.push(state_before_row.clone());
        }
        self.len += 1;
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Linhas `start..start + count` (cortadas no fim do histórico). `commit(i)`
    /// devolve o commit da linha `i` e seus pais.
    pub fn rows<'a>(
        &self,
        start: usize,
        count: usize,
        mut commit: impl FnMut(usize) -> (Id, &'a [Id]),
    ) -> Vec<Row>
    where
        Id: 'a,
    {
        let end = (start + count).min(self.len);
        if start >= end {
            return Vec::new();
        }
        let k = start / self.every;
        let mut state = self.states[k].clone();
        let mut rows = Vec::with_capacity(end - start);
        for i in k * self.every..end {
            let (id, parents) = commit(i);
            let row = state.push(id, parents);
            if i >= start {
                rows.push(row);
            }
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout;

    fn history(n: u32) -> Vec<(u32, Vec<u32>)> {
        (0..n)
            .map(|i| {
                let p = match i % 5 {
                    0 if i + 7 < n => vec![i + 1, i + 7],
                    _ if i + 1 < n => vec![i + 1],
                    _ => vec![],
                };
                (i, p)
            })
            .collect()
    }

    #[test]
    fn any_window_matches_the_full_layout() {
        let h = history(1000);
        let full = layout(h.iter().map(|(i, p)| (*i, p.as_slice())));
        let cp = Checkpoints::build(64, h.iter().map(|(i, p)| (*i, p.as_slice())));
        assert_eq!(cp.len(), 1000);
        for (start, count) in [(0, 10), (63, 2), (64, 64), (500, 37), (990, 50), (1000, 5)] {
            let rows = cp.rows(start, count, |i| (h[i].0, h[i].1.as_slice()));
            let end = (start + count).min(1000);
            assert_eq!(rows, full[start.min(1000)..end], "janela {start}+{count}");
        }
    }
}
