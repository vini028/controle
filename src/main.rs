use axum::{extract::State, routing::post, Json, Router};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::HashMap, env, sync::Arc, time::Duration};
use tokio::sync::RwLock;

/// Payloads do iDFace

#[derive(Serialize)]
struct LoginRequest<'a> {
    login: &'a str,
    password: &'a str,
}

#[derive(Deserialize)]
struct LoginResponse {
    session: String,
}

#[derive(Deserialize, Debug, Clone)]
struct DeviceUser {
    id: i64,
    name: String,
    #[serde(default)]
    registration: String,
}

#[derive(Deserialize)]
struct LoadUsersResponse {
    users: Vec<DeviceUser>,
}

// Payload enviado pelo iDFace no Modo Monitor (Notificações DAO)
#[derive(Deserialize, Debug)]
struct DaoNotification {
    object_changes: Option<Vec<Value>>,
    _device_id: Option<i64>,
}

type UserCache = Arc<RwLock<HashMap<i64, DeviceUser>>>;

// --- Helpers de Usuários e Formatação ---

async fn refresh_users_cache(client: &Client, base_url: &str, session: &str, cache: &UserCache) {
    let body = json!({
        "object": "users"
    });

    match client
        .post(format!("{}/load_objects.fcgi?session={}", base_url, session))
        .json(&body)
        .send()
        .await
    {
        Ok(resp) => match resp.json::<LoadUsersResponse>().await {
            Ok(data) => {
                let total = data.users.len();
                let mut map = cache.write().await;
                map.clear();
                for user in data.users {
                    map.insert(user.id, user);
                }
                println!("[USERS] Cache atualizado com {} usuário(s).", total);
            }
            Err(err) => eprintln!("[USERS] Erro ao desserializar usuários: {}", err),
        },
        Err(err) => eprintln!("[USERS] Falha ao buscar usuários no iDFace: {}", err),
    }
}

fn parse_i64_field(values: &serde_json::Map<String, Value>, key: &str) -> i64 {
    match values.get(key) {
        Some(Value::String(s)) => s.parse::<i64>().unwrap_or(0),
        Some(Value::Number(n)) => n.as_i64().unwrap_or(0),
        _ => 0,
    }
}

async fn resolve_user_label(cache: &UserCache, user_id: i64) -> String {
    if user_id <= 0 {
        return "Usuário não identificado (user_id=0)".to_string();
    }

    let map = cache.read().await;
    match map.get(&user_id) {
        Some(user) => {
            if user.registration.is_empty() {
                format!("{} (id={})", user.name, user.id)
            } else {
                format!("{} (id={}, mat={})", user.name, user.id, user.registration)
            }
        }
        None => format!("ID {} não encontrado no cache", user_id),
    }
}

fn format_unix_timestamp_br(unix_secs: i64) -> String {
    if unix_secs <= 0 {
        return "sem data/hora".to_string();
    }

    // Fuso horário de São Paulo (UTC-3)
    let local_secs = unix_secs;
    let secs_per_day = 86_400;

    let days = local_secs.div_euclid(secs_per_day);
    let rem_secs = local_secs.rem_euclid(secs_per_day);

    let hour = rem_secs / 3600;
    let minute = (rem_secs % 3600) / 60;
    let second = rem_secs % 60;

    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let mut year = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        year += 1;
    }

    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        year, month, day, hour, minute, second
    )
}

fn format_access_line(prefix: &str, user_label: &str, event: i64, unix_secs: i64) -> String {
    let formatted_time = format_unix_timestamp_br(unix_secs);
    format!(
        "{} {} | event={} | data_hora={}",
        prefix, user_label, event, formatted_time
    )
}

// --- 1. Endpoint Tempo Real (Recebe eventos do iDFace) ---

async fn handle_dao_notification(
    State(cache): State<UserCache>,
    Json(payload): Json<DaoNotification>,
) {
    if let Some(changes) = &payload.object_changes {
        for change in changes {
            let obj = change.get("object").and_then(|v| v.as_str()).unwrap_or("");
            let change_type = change.get("type").and_then(|v| v.as_str()).unwrap_or("");

            if obj == "access_logs" && change_type == "inserted" {
                if let Some(values) = change.get("values").and_then(|v| v.as_object()) {
                    let user_id = parse_i64_field(values, "user_id");
                    let event = parse_i64_field(values, "event");
                    let time = parse_i64_field(values, "time");
                    let user_label = resolve_user_label(&cache, user_id).await;

                    println!(
                        "{}",
                        format_access_line("[TEMPO REAL]", &user_label, event, time)
                    );
                }
            }
        }
    }
}

// --- 2. Cliente de Sincronização (Consulta e envia dados) ---

async fn sync_worker(device_ip: String, cache: UserCache) {
    let client = Client::new();
    let base_url = format!("http://{}", device_ip);

    loop {
        // Passo A: Autenticar e obter token de sessão
        let login_res = client
            .post(format!("{}/login.fcgi", base_url))
            .json(&LoginRequest {
                login: "admin",
                password: env::var("IDFACE_PASSWORD")
                    .expect("IDFACE_PASSWORD must be set in .env")
                    .as_str(),
            })
            .send()
            .await;

        if let Ok(resp) = login_res {
            if let Ok(auth) = resp.json::<LoginResponse>().await {
                // Passo B: Atualizar cache de usuários cadastrados
                refresh_users_cache(&client, &base_url, &auth.session, &cache).await;

                // Passo C: Configurar o iDFace para enviar eventos em tempo real para este servidor Rust
                let config_body = json!({
                    "monitor": {
                        "request_timeout": "5000",
                        "hostname": env::var("MONITOR_HOSTNAME")
                            .expect("MONITOR_HOSTNAME must be set in .env"),
                        "port": env::var("MONITOR_PORT").expect("MONITOR_PORT must be set in .env"),
                        "path": env::var("MONITOR_PATH").expect("MONITOR_PATH must be set in .env")
                    }
                });

                let _ = client
                    .post(format!(
                        "{}/set_configuration.fcgi?session={}",
                        base_url, auth.session
                    ))
                    .json(&config_body)
                    .send()
                    .await;

                // Passo D: Sincronizar logs de acesso (ex: últimos registros)
                let load_body = json!({
                    "object": "access_logs",
                    "limit": 50
                });

                if let Ok(logs_resp) = client
                    .post(format!(
                        "{}/load_objects.fcgi?session={}",
                        base_url, auth.session
                    ))
                    .json(&load_body)
                    .send()
                    .await
                {
                    if let Ok(logs_json) = logs_resp.json::<Value>().await {
                        if let Some(logs) = logs_json.get("access_logs").and_then(|v| v.as_array()) {
                            for log in logs {
                                if let Some(obj) = log.as_object() {
                                    let uid = parse_i64_field(obj, "user_id");
                                    let ev = parse_i64_field(obj, "event");
                                    let ts = parse_i64_field(obj, "time");
                                    let label = resolve_user_label(&cache, uid).await;

                                    println!(
                                        "{}",
                                        format_access_line("[SYNC LOG]", &label, ev, ts)
                                    );
                                }
                            }
                        }
                    }
                }
            }
        } else {
            eprintln!("[SYNC] Falha ao conectar no iDFace em {}", device_ip);
        }

        // Aguarda 60 segundos antes da próxima sincronização
        tokio::time::sleep(Duration::from_secs(60)).await;
    }
}

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();

    let idface_ip = env::var("IDFACE_IP").expect("IDFACE_IP must be set in .env");
    let user_cache: UserCache = Arc::new(RwLock::new(HashMap::new()));

    // Inicia o worker de sincronização em paralelo
    tokio::spawn(sync_worker(idface_ip, Arc::clone(&user_cache)));

    // O iDFace adiciona "/dao" automaticamente ao "path" configurado no monitor
    let app = Router::new()
        .route("/api/notifications/dao", post(handle_dao_notification))
        .with_state(user_cache);

    let listener = tokio::net::TcpListener::bind(format!(
        "{}:{}",
        env::var("SERVER_HOST").expect("SERVER_HOST must be set in .env"),
        env::var("SERVER_PORT").expect("SERVER_PORT must be set in .env")
    ))
    .await
    .unwrap();
    println!(
        "Servidor Rust escutando o iDFace na porta {}...",
        env::var("SERVER_PORT").expect("SERVER_PORT must be set in .env")
    );
    axum::serve(listener, app).await.unwrap();
}