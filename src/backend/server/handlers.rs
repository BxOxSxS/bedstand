use crate::backend::app_state::config::{Config, config_path};
use crate::backend::app_state::global_app_state;
use crate::backend::server::ServerState;
use crate::error::*;
use axum::{
    Form,
    body::{Body, Bytes},
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, Response, StatusCode, header},
    response::{Html, IntoResponse, Redirect},
};
use axum_extra::extract::cookie::{Cookie, SameSite};
use nix::{
    sys::reboot::{RebootMode, reboot},
    unistd::execv,
};
use std::{env::current_exe, ffi::CString, os::unix::ffi::OsStrExt};
use tokio::io::AsyncReadExt;
use tokio_stream::{StreamExt, wrappers::ReceiverStream};
use tracing::{info, warn};

pub async fn update_handler(body: Bytes) -> HttpResult<()> {
    let json = match std::str::from_utf8(&body) {
        Ok(json) => json,
        Err(_) => {
            let e = Error::new("Invalid UTF-8 in request body");
            return Err(e).map_err(|e| e.into_http_error(StatusCode::BAD_REQUEST));
        }
    };

    match global_app_state().data.update(json) {
        Ok(()) => Ok(()),
        Err(err) => {
            let e = Error::new(format!("Data update failed: {err}"));
            Err(e).map_err(|e| e.into_http_error(StatusCode::BAD_REQUEST))
        }
    }
}

pub async fn restart() -> HttpResult<()> {
    let exe = current_exe()?;
    let exe = CString::new(exe.as_os_str().as_bytes())?;
    let args: Vec<CString> = std::env::args_os()
        .map(|x| CString::new(x.as_bytes()).unwrap())
        .collect();

    // Use spawn and wait to avoid restart before response
    tokio::spawn(async move {
        info!("Restarting application...\n");
        tokio::time::sleep(tokio::time::Duration::from_secs(1)).await;
        match execv(&exe, &args) {
            Ok(_) => (),
            Err(err) => {
                let _ = Error::new(format!("Failed to restart: {err}"));
            }
        }
    });

    Ok(())
}

pub async fn poweroff() -> HttpResult<()> {
    tokio::spawn(async move {
        info!("Powering off system...\n");
        tokio::time::sleep(tokio::time::Duration::from_secs(1)).await;
        match reboot(RebootMode::RB_POWER_OFF) {
            Ok(_) => (),
            Err(err) => {
                let _ = Error::new(format!("Failed to power off: {err}"));
            }
        }
    });
    Ok(())
}

pub async fn reboot_handler() -> HttpResult<()> {
    tokio::spawn(async move {
        info!("Rebooting system...\n");
        tokio::time::sleep(tokio::time::Duration::from_secs(1)).await;
        match reboot(RebootMode::RB_AUTOBOOT) {
            Ok(_) => (),
            Err(err) => {
                let _ = Error::new(format!("Failed to reboot: {err}"));
            }
        }
    });
    Ok(())
}

pub async fn get_runtime_config() -> HttpResult<String> {
    let config = global_app_state().config.read().await;
    let config_json = toml::to_string_pretty(&*config)?;
    Ok(config_json)
}

pub async fn set_runtime_config(body: Bytes) -> HttpResult<()> {
    let new_config: Config = toml::from_str(&String::from_utf8_lossy(&body)).map_err(|e| {
        Error::new(format!("Failed to parse runtime config: {e}"))
            .into_http_error(StatusCode::BAD_REQUEST)
    })?;

    info!("Setting runtime config:\n{new_config:#?}");

    let mut config = global_app_state().config.write().await;
    *config = new_config;

    Ok(())
}

pub async fn get_config() -> HttpResult<String> {
    let config_str = std::fs::read_to_string(config_path()).map_err(|e| {
        Error::new(format!("Failed to read config file: {e}"))
            .into_http_error(StatusCode::INTERNAL_SERVER_ERROR)
    })?;

    Ok(config_str)
}

pub async fn set_config(body: Bytes) -> HttpResult<()> {
    let raw_string = String::from_utf8(Vec::from(body))?;
    
    let new_config: Config = toml::from_str(&raw_string).map_err(|e| {
        Error::new(format!("Failed to parse config: {e}")).into_http_error(StatusCode::BAD_REQUEST)
    })?;

    Config::save(&raw_string).map_err(|e| {
        Error::new(format!("Failed to save config: {e}"))
            .into_http_error(StatusCode::INTERNAL_SERVER_ERROR)
    })?;

    info!("Setting config:\n{new_config:#?}");

    let mut config = global_app_state().config.write().await;
    *config = new_config;

    Ok(())
}

pub async fn get_data() -> HttpResult<String> {
    let data = &global_app_state().data;
    let data_str = format!("{:#?}", data);
    Ok(data_str)
}

pub async fn logs() -> Result<Response<Body>> {
    let logs = global_app_state().logs.clone();
    let (mut live, history_size) = logs.subscribe_snapshot().add()?;

    let (tx, rx) = tokio::sync::mpsc::channel::<std::result::Result<Bytes, std::io::Error>>(64);

    tokio::spawn(async move {
        let mut file = tokio::fs::File::open(crate::log::LOG_FILE).await?;

        let mut remaining = history_size;
        let mut buffer = vec![0u8; 16 * 1024]; // 16 KB buffer

        while remaining > 0 {
            let read_size = remaining.min(buffer.len() as u64) as usize;
            let read = file.read(&mut buffer[..read_size]).await?;

            if read == 0 {
                break;
            }

            if tx
                .send(Ok(Bytes::copy_from_slice(&buffer[..read])))
                .await
                .is_err()
            {
                return Ok(());
            }

            remaining -= read as u64;
        }

        loop {
            match live.recv().await {
                Ok(bytes) => {
                    if tx.send(Ok(bytes)).await.is_err() {
                        break;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(count)) => {
                    let bytes = Bytes::from(format!("[skipped {count} log messages]\n"));

                    if tx.send(Ok(bytes)).await.is_err() {
                        break;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                    break;
                }
            }
        }

        Ok::<(), Error>(())
    });

    Ok(Response::builder()
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Body::from_stream(ReceiverStream::new(rx)))?)
}

pub async fn ambient() -> Result<Response<Body>> {
    let stream = global_app_state()
        .hardware
        .read()
        .await
        .ambient
        .stream_raw()
        .map(|v| {
            if let Some(value) = v {
                Ok::<_, std::convert::Infallible>(Bytes::from(format!("{}\n", value)))
            } else {
                Ok(Bytes::from("N/A\n"))
            }
        });

    Ok(Response::builder()
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Body::from_stream(stream))?)
}

pub async fn proximity() -> Result<Response<Body>> {
    let stream = global_app_state()
        .hardware
        .read()
        .await
        .proximity
        .stream_raw()
        .map(|v| {
            if let Some(value) = v {
                match value {
                    crate::backend::hardware::proximity::ProximityState::Near => {
                        Ok::<_, std::convert::Infallible>(Bytes::from("Near\n"))
                    }
                    crate::backend::hardware::proximity::ProximityState::Far => {
                        Ok(Bytes::from("Far\n"))
                    }
                }
            } else {
                Ok(Bytes::from("N/A\n"))
            }
        });

    Ok(Response::builder()
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Body::from_stream(stream))?)
}

pub async fn panel() -> Result<Response<Body>> {
    let stream = global_app_state()
        .hardware
        .read()
        .await
        .panel
        .stream_raw()
        .map(|v| {
            if let Some(value) = v {
                Ok::<_, std::convert::Infallible>(Bytes::from(format!("{}\n", value)))
            } else {
                Ok(Bytes::from("N/A\n"))
            }
        });

    Ok(Response::builder()
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Body::from_stream(stream))?)
}

pub async fn ui_alpha() -> Result<Response<Body>> {
    let stream = global_app_state()
        .runtime
        .ui_alpha
        .stream_raw()
        .map(|v| Ok::<_, std::convert::Infallible>(Bytes::from(format!("{:.3}\n", v))));

    Ok(Response::builder()
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Body::from_stream(stream))?)
}

pub async fn set_panel(body: Bytes) -> HttpResult<()> {
    let value: u32 = std::str::from_utf8(&body)
        .map_err(|e| {
            Error::new(format!("Failed to parse brightness: {e}"))
                .into_http_error(StatusCode::BAD_REQUEST)
        })?
        .parse()
        .map_err(|e| {
            Error::new(format!("Failed to parse brightness: {e}"))
                .into_http_error(StatusCode::BAD_REQUEST)
        })?;

    let res = global_app_state()
        .hardware
        .read()
        .await
        .panel
        .set_force(Some(value))
        .await
        .add();
    match res {
        Ok(_) => Ok(()),
        Err(e) => Err(e).map_err(|e| e.into_http_error(StatusCode::BAD_REQUEST)),
    }
}

pub async fn battery() -> Result<Response<Body>> {
    let stream = global_app_state()
        .hardware
        .read()
        .await
        .battery
        .stream_raw()
        .map(|v| {
            if let Some(value) = v {
                Ok::<_, std::convert::Infallible>(Bytes::from(format!("{}\n", value)))
            } else {
                Ok(Bytes::from("N/A\n"))
            }
        });

    Ok(Response::builder()
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Body::from_stream(stream))?)
}

pub async fn led_power() -> Result<Response<Body>> {
    let power = match &global_app_state().hardware.read().await.led {
        Some(led) => led.power.clone(),
        None => return Err(Error::new("LED not found")),
    };

    let stream = power.stream_raw().map(|v| {
        Ok::<_, std::convert::Infallible>(Bytes::from(format!(
            "{}\n",
            if v { "On" } else { "Off" }
        )))
    });

    Ok(Response::builder()
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Body::from_stream(stream))?)
}
pub async fn led_power_set(body: Bytes) -> HttpResult<()> {
    let power = match std::str::from_utf8(&body) {
        Ok(b) => match b.trim().to_lowercase().as_str() {
            "on" => true,
            "off" => false,
            _ => {
                return Err(
                    Error::new("Invalid LED power value").into_http_error(StatusCode::BAD_REQUEST)
                );
            }
        },
        _ => {
            return Err(
                Error::new("Invalid LED power value").into_http_error(StatusCode::BAD_REQUEST)
            );
        }
    };

    let res = match &global_app_state().hardware.read().await.led {
        Some(led) => led.power.set_force(power).await.add(),
        None => {
            return Err(Error::new("LED not found").into_http_error(StatusCode::BAD_REQUEST));
        }
    };

    match res {
        Ok(_) => Ok(()),
        Err(e) => Err(e.into_http_error(StatusCode::BAD_REQUEST)),
    }
}
pub async fn led_reconnect() -> HttpResult<()> {
    if let Some(led) = &global_app_state().hardware.read().await.led {
        led.reconnect().await;
        Ok(())
    } else {
        Err(Error::new("LED not found").into_http_error(StatusCode::BAD_REQUEST))
    }
}
pub async fn led_commands() -> HttpResult<String> {
    let commands = {
        let config = global_app_state().config.read().await;
        config.led.commands.clone()
    };

    let commands_json = serde_json::to_string_pretty(&commands).map_err(|e| {
        Error::new(format!("Failed to serialize LED commands: {e}"))
            .into_http_error(StatusCode::INTERNAL_SERVER_ERROR)
    })?;

    Ok(commands_json)
}
pub async fn led_command(body: Bytes) -> HttpResult<()> {
    let command_name = std::str::from_utf8(&body).map_err(|e| {
        Error::new(format!("Failed to parse LED command: {e}"))
            .into_http_error(StatusCode::BAD_REQUEST)
    })?;

    let preset = {
        let config = global_app_state().config.read().await;
        let commands = &config.led.commands;
        let mut command = None;
        for cmd in commands {
            if cmd.name == command_name {
                command = Some(cmd.clone())
            }
        }
        command
    };

    if let Some(preset) = preset {
        if let Some(led) = &global_app_state().hardware.read().await.led {
            for c in preset.commands {
                led.run(c)
                    .await
                    .add()
                    .map_err(|e| e.into_http_error(StatusCode::INTERNAL_SERVER_ERROR))?;
            }
            Ok(())
        } else {
            Err(Error::new("LED not found").into_http_error(StatusCode::BAD_REQUEST))
        }
    } else {
        Err(Error::new("LED command not found").into_http_error(StatusCode::BAD_REQUEST))
    }
}

pub async fn settings() -> Html<&'static str> {
    Html::from(include_str!("../../../assets/settings.html"))
}

pub async fn login(State(state): State<ServerState>, request: Request) -> Response<Body> {
    if crate::backend::server::is_authorized(&request, &state.auth_tokens) {
        return Redirect::temporary("/settings").into_response();
    }

    Html::from(include_str!("../../../assets/login.html")).into_response()
}

#[derive(serde::Deserialize)]
pub struct LoginForm {
    token: String,
}

pub async fn login_post(
    State(state): State<ServerState>,
    Form(form): Form<LoginForm>,
) -> Response<Body> {
    let valid = state.auth_tokens.iter().any(|token| token == &form.token);

    if !valid {
        warn!("Invalid login attempt with token: {}", form.token);
        return (StatusCode::UNAUTHORIZED, "Invalid token").into_response();
    }

    let cookie_name = if state.https { "__Host-auth" } else { "auth" };

    let cookie = Cookie::build((cookie_name, form.token))
        .path("/")
        .secure(state.https)
        .http_only(true)
        .same_site(SameSite::Strict)
        .build();

    let mut set_cookie = cookie.to_string();
    set_cookie.push_str("; Max-Age=31536000");

    let mut headers = HeaderMap::new();

    headers.insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&set_cookie).expect("valid Set-Cookie header"),
    );

    (headers, Redirect::to("/settings")).into_response()
}
