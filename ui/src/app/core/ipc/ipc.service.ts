import { Injectable } from '@angular/core';
import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

import type { AppError } from './bindings/AppError';
import type { AppInfo } from './bindings/AppInfo';
import type { JobEvent } from './bindings/JobEvent';

/**
 * Comandos do núcleo Rust: nome → argumentos e retorno. Toda chamada passa por
 * aqui; nenhum componente usa `invoke` direto.
 */
interface Commands {
  app_info: { args: Record<string, never>; result: AppInfo };
}

/** Eventos emitidos pelo núcleo Rust: nome → carga. */
interface Events {
  'job://event': JobEvent;
}

export class IpcError extends Error {
  constructor(readonly error: AppError) {
    super(error.message);
  }
}

@Injectable({ providedIn: 'root' })
export class IpcService {
  /** `false` quando a interface roda num navegador comum (ng serve sem o Tauri). */
  readonly available = isTauri();

  async call<C extends keyof Commands>(
    command: C,
    args?: Commands[C]['args'],
  ): Promise<Commands[C]['result']> {
    try {
      return await invoke<Commands[C]['result']>(command, args);
    } catch (e) {
      throw isAppError(e) ? new IpcError(e) : e;
    }
  }

  on<E extends keyof Events>(event: E, handler: (payload: Events[E]) => void): Promise<UnlistenFn> {
    return listen<Events[E]>(event, (e) => handler(e.payload));
  }
}

function isAppError(e: unknown): e is AppError {
  return typeof e === 'object' && e !== null && 'code' in e && 'message' in e;
}
