import type { SignatureInfo } from '../../core/ipc/bindings/SignatureInfo';
import type { SignatureKind } from '../../core/ipc/bindings/SignatureKind';

export interface SignatureBadge {
  label: string;
  tone: 'ok' | 'warn' | 'danger';
  tooltip: string;
}

const KIND_LABEL: Record<SignatureKind, string> = {
  ssh: 'SSH',
  gpg: 'GPG',
  x509: 'X.509',
};

/** Selo do painel do commit; `null` quando o commit não tem assinatura. */
export function signatureBadge(sig: SignatureInfo | null | undefined): SignatureBadge | null {
  if (!sig) return null;

  const kind = KIND_LABEL[sig.kind];
  const keyPart = sig.key ? ` · Chave: ${sig.key}` : '';

  if (sig.status === 'valid') {
    const label = sig.signer
      ? `Assinado por ${sig.signer}`
      : sig.key
        ? `Assinado por chave ${sig.key}`
        : 'Assinatura válida';
    return {
      label,
      tone: 'ok',
      tooltip: `Assinatura ${kind} válida${keyPart}`,
    };
  }

  let reason: string;
  let tone: 'warn' | 'danger' = 'warn';
  switch (sig.status) {
    case 'invalid':
      tone = 'danger';
      reason = 'A assinatura não confere com o commit (o conteúdo pode ter sido alterado).';
      break;
    case 'expired':
      reason = 'A chave usada na assinatura expirou.';
      break;
    case 'revoked':
      reason = 'A chave usada na assinatura foi revogada.';
      break;
    case 'unknown_key':
      reason =
        sig.kind === 'ssh'
          ? 'Chave SSH desconhecida ou sem confiança (configure gpg.ssh.allowedSignersFile).'
          : 'A chave pública não foi encontrada ou não é de confiança.';
      break;
  }

  return {
    label: 'Assinatura não verificada',
    tone,
    tooltip: `Assinatura ${kind}: ${reason}${keyPart}`,
  };
}
