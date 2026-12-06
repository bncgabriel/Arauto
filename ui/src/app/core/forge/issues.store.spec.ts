import type { Issue } from '../ipc/bindings/Issue';
import { labelColor, matchesIssue } from './issues.store';

const issue: Issue = {
  number: 31,
  title: 'Suporte a milestone de grupo',
  body: '',
  author: 'ana',
  state: 'open',
  labels: [{ name: 'forge', color: '1d76db' }],
  assignees: [],
  milestone: { number: 3, title: 'v0.3' },
  comments: 0,
  url: 'https://github.com/o/r/issues/31',
  created_at: '2026-12-01T10:00:00Z',
};

describe('filtro de issues', () => {
  it('busca por título, número e autor', () => {
    expect(matchesIssue(issue, { text: 'milestone' })).toBe(true);
    expect(matchesIssue(issue, { text: '#31' })).toBe(true);
    expect(matchesIssue(issue, { text: 'ana' })).toBe(true);
    expect(matchesIssue(issue, { text: 'outra' })).toBe(false);
  });

  it('filtra por label e milestone', () => {
    expect(matchesIssue(issue, { text: '', label: 'forge', milestone: 'v0.3' })).toBe(true);
    expect(matchesIssue(issue, { text: '', label: 'bug' })).toBe(false);
    expect(matchesIssue(issue, { text: '', milestone: 'v0.4' })).toBe(false);
  });

  it('aceita só cores hexadecimais', () => {
    expect(labelColor('1d76db')).toBe('#1d76db');
    expect(labelColor('red;x')).toBe('#8b95a5');
  });
});
