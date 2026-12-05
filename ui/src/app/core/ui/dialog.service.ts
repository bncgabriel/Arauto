import { Injectable, signal } from '@angular/core';

export interface DialogField {
  label: string;
  value?: string;
  placeholder?: string;
  multiline?: boolean;
  /** Campo de senha ou token: não mostra o que é digitado. */
  secret?: boolean;
}

export interface DialogRequest {
  title: string;
  message?: string;
  /** Campos de texto; vazio = só confirmação. */
  fields: DialogField[];
  confirmText: string;
  /** Ação destrutiva: botão em vermelho. */
  danger?: boolean;
  /** Link de ajuda exibido abaixo da mensagem (abre no navegador do sistema). */
  help?: string;
  /** Caixas de seleção opcionais (ex.: "incluir não rastreados"). */
  checks?: { label: string; value: boolean }[];
}

export interface DialogResult {
  values: string[];
  checks: boolean[];
}

interface Open extends DialogRequest {
  resolve: (r: DialogResult | undefined) => void;
}

/** Diálogos modais simples. Só um aberto por vez. */
@Injectable({ providedIn: 'root' })
export class DialogService {
  readonly current = signal<Open | undefined>(undefined);

  open(req: DialogRequest): Promise<DialogResult | undefined> {
    this.current()?.resolve(undefined);
    return new Promise((resolve) => this.current.set({ ...req, resolve }));
  }

  async prompt(title: string, field: DialogField, confirmText = 'OK'): Promise<string | undefined> {
    const r = await this.open({ title, fields: [field], confirmText });
    const v = r?.values[0]?.trim();
    return v ? v : undefined;
  }

  async confirm(
    title: string,
    message: string,
    confirmText: string,
    danger = false,
  ): Promise<boolean> {
    return !!(await this.open({ title, message, fields: [], confirmText, danger }));
  }

  close(result: DialogResult | undefined): void {
    const c = this.current();
    this.current.set(undefined);
    c?.resolve(result);
  }
}
