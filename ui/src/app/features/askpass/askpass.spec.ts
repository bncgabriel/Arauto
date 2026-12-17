import { TestBed } from '@angular/core/testing';

import { IpcService } from '../../core/ipc/ipc.service';
import { AskpassDialog } from './askpass-dialog';
import { AskpassService } from './askpass.service';

describe('AskpassService e AskpassDialog', () => {
  let calls: { cmd: string; args: unknown }[];
  let listeners: Map<string, ((payload: unknown) => void)[]>;

  beforeEach(async () => {
    calls = [];
    listeners = new Map();
    const ipcStub = {
      call: async (cmd: string, args: unknown) => {
        calls.push({ cmd, args });
        return true;
      },
      on: async (event: string, handler: (payload: unknown) => void) => {
        const list = listeners.get(event) ?? [];
        list.push(handler);
        listeners.set(event, list);
        return () => undefined;
      },
    };

    await TestBed.configureTestingModule({
      imports: [AskpassDialog],
      providers: [{ provide: IpcService, useValue: ipcStub }],
    }).compileComponents();
  });

  it('enfileira pedidos na ordem de chegada e remove ao fechar', async () => {
    const svc = TestBed.inject(AskpassService);
    svc.enqueue({ id: 1, prompt: 'Senha 1', secret: true, confirm: false });
    svc.enqueue({ id: 2, prompt: 'Senha 2', secret: true, confirm: false });
    expect(svc.current()?.id).toBe(1);

    svc.close(1);
    expect(svc.current()?.id).toBe(2);

    await svc.reply('segredo');
    expect(svc.current()).toBeNull();
    expect(calls).toEqual([{ cmd: 'askpass_reply', args: { id: 2, answer: 'segredo' } }]);
  });

  it('envia null ao cancelar e yes/no ao confirmar', async () => {
    const svc = TestBed.inject(AskpassService);
    svc.enqueue({ id: 10, prompt: 'Continuar?', secret: false, confirm: true });
    await svc.reply('yes');
    expect(calls[0]).toEqual({ cmd: 'askpass_reply', args: { id: 10, answer: 'yes' } });

    svc.enqueue({ id: 11, prompt: 'Continuar?', secret: false, confirm: true });
    await svc.reply('no');
    expect(calls[1]).toEqual({ cmd: 'askpass_reply', args: { id: 11, answer: 'no' } });

    svc.enqueue({ id: 12, prompt: 'Senha', secret: true, confirm: false });
    await svc.reply(null);
    expect(calls[2]).toEqual({ cmd: 'askpass_reply', args: { id: 12, answer: null } });
  });
});
