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

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
