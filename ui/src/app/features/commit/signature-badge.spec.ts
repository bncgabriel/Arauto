import type { SignatureInfo } from '../../core/ipc/bindings/SignatureInfo';
import { signatureBadge } from './signature-badge';

const sig = (over: Partial<SignatureInfo>): SignatureInfo => ({
  status: 'valid',
  kind: 'ssh',
  signer: null,
  key: null,
  ...over,
});

describe('signatureBadge', () => {
  it('não mostra selo sem assinatura', () => {
    expect(signatureBadge(null)).toBeNull();
    expect(signatureBadge(undefined)).toBeNull();
  });

  it('assinatura válida mostra quem assinou', () => {
    const b = signatureBadge(sig({ signer: 'ana@example.com', key: 'SHA256:abc' }));
    expect(b?.label).toBe('Assinado por ana@example.com');
    expect(b?.tone).toBe('ok');
    expect(b?.tooltip).toContain('SSH');
    expect(b?.tooltip).toContain('SHA256:abc');
  });

  it('válida sem nome do assinante usa a chave, e sem nada fica genérica', () => {
    expect(signatureBadge(sig({ key: 'SHA256:abc' }))?.label).toBe('Assinado por chave SHA256:abc');
    expect(signatureBadge(sig({}))?.label).toBe('Assinatura válida');
  });

  it('o tooltip diz o tipo da assinatura', () => {
    expect(signatureBadge(sig({ kind: 'gpg' }))?.tooltip).toContain('GPG');
    expect(signatureBadge(sig({ kind: 'x509' }))?.tooltip).toContain('X.509');
  });

  it('chave desconhecida é não verificada, em aviso, e explica o que fazer', () => {
    const ssh = signatureBadge(sig({ status: 'unknown_key', kind: 'ssh' }));
    expect(ssh?.label).toBe('Assinatura não verificada');
    expect(ssh?.tone).toBe('warn');
    expect(ssh?.tooltip).toContain('allowedSignersFile');
    const gpg = signatureBadge(sig({ status: 'unknown_key', kind: 'gpg' }));
    expect(gpg?.tooltip).toContain('chave pública');
    expect(gpg?.tooltip).not.toContain('allowedSignersFile');
  });

  it('assinatura inválida é perigo e avisa que o commit pode ter sido alterado', () => {
    const b = signatureBadge(sig({ status: 'invalid', signer: 'ana@example.com' }));
    expect(b?.label).toBe('Assinatura não verificada');
    expect(b?.tone).toBe('danger');
    expect(b?.tooltip).toContain('não confere');
  });

  it('expirada e revogada ficam em aviso, com a razão no tooltip', () => {
    const expired = signatureBadge(sig({ status: 'expired' }));
    expect(expired?.label).toBe('Assinatura não verificada');
    expect(expired?.tone).toBe('warn');
    expect(expired?.tooltip).toContain('expirou');
    const revoked = signatureBadge(sig({ status: 'revoked' }));
    expect(revoked?.tone).toBe('warn');
    expect(revoked?.tooltip).toContain('revogada');
  });

  it('o tooltip de não verificada também mostra a chave quando existe', () => {
    const b = signatureBadge(sig({ status: 'unknown_key', key: 'SHA256:zzz' }));
    expect(b?.tooltip).toContain('SHA256:zzz');
  });
});
