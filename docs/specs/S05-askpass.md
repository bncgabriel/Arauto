# S05: Perguntas de credencial e SSH na interface

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F2 | 1 | Sonnet | nenhuma |

Branch: `etapa/askpass`. Regras e definição de pronto em [README](README.md).

## Objetivo

Quando o git pedir senha, passphrase de chave SSH ou confirmação de host, a pergunta aparece num diálogo do app em vez de falhar.

## Estado atual

- `crates/arauto-git/src/cli.rs:4` menciona o helper, mas não define `GIT_ASKPASS` nem `SSH_ASKPASS`.
- Credencial do GitHub já sai do cofre em `src-tauri/src/credential.rs`.

## Escopo

- O próprio binário do app em modo helper (`arauto --askpass "<prompt>"`): conecta num socket local (Unix) ou named pipe (Windows) aberto pelo app, envia o prompt e imprime a resposta.
- Variáveis no runner: `GIT_ASKPASS`, `SSH_ASKPASS`, `SSH_ASKPASS_REQUIRE=force`, `GIT_TERMINAL_PROMPT=0`.
- Diálogo com o texto do prompt, campo mascarado para senhas, "Cancelar" (o helper sai com código 1) e tempo limite de 2 min.
- Token aleatório por sessão no handshake, para outro processo não responder.

**Fora do escopo:**

- Guardar a senha digitada.
- Gerenciar chaves SSH.

## Contrato

Evento `askpass://request { id, prompt, secret }` e comando `askpass_reply(id, answer | null)`.

## Critérios de aceite

- Push para remoto HTTPS sem credencial abre o diálogo; responder conclui o push.
- Cancelar faz o job falhar com mensagem "Cancelado", sem travar a fila.
- Prompt de fingerprint do SSH (`yes/no`) mostra botões Sim/Não.

## Testes que vêm primeiro

- Teste de integração do helper: processo filho com `GIT_ASKPASS` aponta para o binário de teste, servidor de socket responde, git lê a resposta (usar `git credential fill` ou um remoto `file://` com `credential.helper` para forçar o prompt).
- Handshake com token errado é recusado.
- Tempo limite devolve código de saída 1.

## Arquivos

- crates/arauto-git/src/cli.rs
- src-tauri/src/ (novo askpass.rs, main.rs para o modo helper, lib.rs)
- ui/src/app/core/ui/dialog-host/ ou novo features/askpass/

## Detalhamento do agente

### Estado atual (conferido em 2026-12-17)

- `crates/arauto-git/src/cli.rs:150` (`run_job`) é o único caminho de rede (fetch, pull, push, clone); `base_command` (`cli.rs:~330`) já fixa `GIT_TERMINAL_PROMPT=0` e `stdin` nulo. Nada define `GIT_ASKPASS`/`SSH_ASKPASS`.
- O ajudante de credencial do GitHub entra por `GIT_CONFIG_*` em `run_job` e vem de `src-tauri/src/credential.rs:12`. O `main.rs` já despacha `--git-credential` antes de abrir a janela; o modo askpass segue o mesmo desenho.
- `GitCli` é montado em `src-tauri/src/lib.rs` (`setup`) com `with_credential_helper`. Cancelar job mata o processo (`ctx.cancel`), então o helper perde a conexão.
- A interface: `DialogService` só permite um diálogo e não tem botões Sim/Não; por isso o diálogo do askpass é um componente próprio (`ui/src/app/features/askpass/`), montado em `app.html` ao lado de `<app-dialog-host />`, reaproveitando o CSS do `dialog-host`.
- `ipc.service.ts` tem o mapa `Commands` e o mapa `Events`; recebem um item cada.

### Contrato final

- **Evento `askpass://request`** `{ id: u32, prompt: string, secret: boolean, confirm: boolean }`. `confirm` é acréscimo ao contrato original: é `true` quando o prompt é pergunta de sim/não (`(yes/no` no texto, ou `SSH_ASKPASS_PROMPT=confirm`), para a interface mostrar Sim/Não. `secret` é `false` só para "Username for …"; todo o resto é mascarado (padrão seguro).
- **Evento `askpass://close`** `{ id }`: o app fecha o diálogo quando o pedido morreu sem resposta do usuário (tempo limite de 2 min ou o git foi encerrado). Acréscimo ao contrato original, necessário para não deixar diálogo órfão.
- **Comando `askpass_reply(id, answer: string | null)`** → `bool` (`false` se o pedido já não existe). `null` = Cancelar.
- **Transporte:** socket Unix (diretório `0700` em `$XDG_RUNTIME_DIR` ou no temp) / named pipe no Windows (`first_pipe_instance`, sem clientes remotos). Protocolo de uma linha JSON em cada sentido: `{"token","run","prompt","confirm"}` → `{"answer": string|null}`. Token errado: conexão fechada sem resposta e sem evento.
- **Helper:** o git chama `GIT_ASKPASS <prompt>`; não dá para acrescentar `--askpass` antes do prompt, então o modo helper é ativado por `ARAUTO_ASKPASS_ENDPOINT` no ambiente (só o runner define; o app em si nunca tem). A forma `arauto --askpass "<prompt>"` também funciona (o prompt é o último argumento). Resposta impressa com `\n` no stdout, saída 0; cancelar, tempo limite, token recusado ou servidor ausente: saída 1, sem imprimir nada. Em `SSH_ASKPASS_PROMPT=confirm` a resposta é o código de saída (0 = sim). `SSH_ASKPASS_PROMPT=none` (aviso sem pergunta) sai 0 sem abrir diálogo.
- **Runner (`run_job`)** acrescenta `GIT_ASKPASS`, `SSH_ASKPASS`, `SSH_ASKPASS_REQUIRE=force` e `ARAUTO_ASKPASS_{ENDPOINT,TOKEN,RUN}`; `GIT_TERMINAL_PROMPT=0` continua. `RUN` identifica a execução: se o usuário clicou em Cancelar num pedido dessa execução e o git falhou, o erro é `Cancelled` com a mensagem "Cancelado" (e o job termina, a fila segue). Tempo limite não vira "Cancelado": o git falha com o erro normal de autenticação.
- Token aleatório de 128 bits por sessão do app (getrandom). Nada da resposta é guardado nem logado.

### Casos de borda

- Vários pedidos ao mesmo tempo (fetch em dois repositórios): fila na interface, um diálogo por vez, na ordem de chegada.
- Interface fecha/recarrega com pedido aberto: o pedido expira em 2 min e o helper sai 1.
- Job cancelado (mata o git): o helper morre, a conexão cai, o servidor larga o pedido e emite `askpass://close`.
- Prompt gigante ou linha sem fim no socket: leitura limitada a 64 KiB.
- Resposta com `\n` embutido: a interface usa `<input>` (uma linha), então não ocorre; o servidor remove `\r\n` finais mesmo assim.
- OpenSSH anterior ao 8.4 ignora `SSH_ASKPASS_REQUIRE`; nesse caso o SSH falha como hoje (risco aceito, registrado no relatório).

### Lista final de testes

Rust, `src-tauri/src/askpass.rs` (unitários): classificação de prompt (usuário, senha, passphrase, yes/no, `confirm`); token errado é recusado sem evento; resposta chega ao cliente; `null` vira saída 1 e marca a execução como cancelada; tempo limite devolve saída 1 e emite `close`; conexão que cai libera o pedido e emite `close`; servidor ausente → saída 1.
Rust, `src-tauri/tests/askpass.rs` (integração com o binário e o git de verdade): `git credential fill` com `GIT_ASKPASS` apontando para o binário recebe usuário e senha respondidos pelo servidor; cancelar faz o git falhar.
Rust, `crates/arauto-git/src/cli.rs`: `run_job` entrega as variáveis de ambiente; falha após cancelamento do usuário vira `Cancelled`/"Cancelado"; sem cancelamento, vira o erro normal.
Interface, `askpass.spec.ts`: fila na ordem de chegada, `close` remove o pedido, responder/cancelar chama `askpass_reply` com o valor certo, Sim/Não responde `yes`/`no`.
