# Controle - Integração iDFace

## Visão Geral

Este é um projeto Rust que fornece integração entre um servidor Axum e o sistema iDFace (Control iD). O aplicativo recebe eventos em tempo real de dispositivos iDFace e sincroniza logs de acesso.

## Funcionalidades

- **Recebimento de notificações em tempo real**: Endpoint `/api/notifications/dao` que processa eventos de acesso do iDFace
- **Sincronização de usuários**: Consulta e cache de usuários cadastrados no iDFace
- **Configuração de monitor**: Configuração do iDFace para enviar eventos para o servidor Rust
- **Listener TCP**: Servidor que escuta em porta configurável (padrão: 3000)

## Configuração

O aplicativo usa variáveis de ambiente definidas no arquivo `.env`. Veja o arquivo `.env` para os parâmetros disponíveis.

### Variáveis de Ambiente

| Variável | Descrição | Padrão |
|----------|-----------|--------|
| `SERVER_HOST` | Host do servidor Rust | `0.0.0.0` |
| `SERVER_PORT` | Porta do servidor Rust | `3000` |
| `IDFACE_IP` | IP do dispositivo iDFace | `192.168.31.89` |
| `IDFACE_PASSWORD` | Senha de login do iDFace | `admin` |
| `MONITOR_HOSTNAME` | IP onde o Rust está rodando | `192.168.31.101` |
| `MONITOR_PORT` | Porta do monitor iDFace | `3000` |
| `MONITOR_PATH` | Caminho do webhook no iDFace | `api/notifications` |

### Executando

```bash
# Instale as dependências
cargo build --release

# Execute o aplicativo
cargo run
```

O servidor será iniciado e exibirá uma mensagem confirmando que está ouvindo o iDFace na porta configurada.

## Estrutura do Projeto

- `src/main.rs` - Lógica principal do aplicativo
- `Cargo.toml` - Dependências do projeto
- `.env` - Configuração de ambiente (nÃ£o commitado)
- `.gitignore` - Ignora pastas `target/` e `.env`

## Tecnologias

- **Axum**: Framework HTTP async para endpoints
- **Reqwest**: Cliente HTTP para comunicação com iDFace
- **Tokio**: Runtime async
- **Serde**: Serialization/deserialization de JSON