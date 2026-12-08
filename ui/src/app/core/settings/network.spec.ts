import { TestBed } from '@angular/core/testing';

import { IpcService } from '../ipc/ipc.service';
import { NetworkSettings, validProxyUrl } from './network';
import { SettingsStore } from './settings.store';

describe('validProxyUrl', () => {
  it('aceita http, https e socks com host', () => {
    expect(validProxyUrl('http://proxy.empresa.dev:3128')).toBe(true);
    expect(validProxyUrl('socks5h://127.0.0.1:1080')).toBe(true);
    expect(validProxyUrl('proxy:3128')).toBe(false);
    expect(validProxyUrl('http://')).toBe(false);
  });
});

describe('NetworkSettings', () => {
  beforeEach(() => localStorage.clear());

  function setup() {
    const calls: [string, Record<string, unknown>][] = [];
    TestBed.configureTestingModule({
      providers: [
        {
          provide: IpcService,
          useValue: {
            available: true,
            on: () => Promise.resolve(() => undefined),
            call: (cmd: string, args: Record<string, unknown>) => {
              calls.push([cmd, args]);
              return Promise.resolve({ system_certs: 140, custom: [], git_uses_custom: false });
            },
          },
        },
      ],
    });
    const net = TestBed.inject(NetworkSettings);
    const settings = TestBed.inject(SettingsStore);
    return { net, settings, calls };
  }

  it('envia a configuração ao iniciar e quando muda', async () => {
    const { net, settings, calls } = setup();
    TestBed.tick();
    await Promise.resolve();
    expect(calls.at(-1)).toEqual([
      'network_configure',
      { mode: 'system', url: '', noProxy: 'localhost,127.0.0.1', timeoutSecs: 30 },
    ]);
    expect(net.info()?.system_certs).toBe(140);

    settings.update({ proxyMode: 'off', timeoutSecs: 60 });
    TestBed.tick();
    expect(calls.at(-1)?.[1]).toMatchObject({ mode: 'off', timeoutSecs: 60 });
  });

  it('não envia proxy manual incompleto', () => {
    const { net, settings, calls } = setup();
    TestBed.tick();
    const before = calls.length;
    settings.update({ proxyMode: 'manual', proxyUrl: 'proxy' });
    TestBed.tick();
    expect(calls.length).toBe(before);
    expect(net.error()).toContain('inválido');
  });
});
