use argon2::password_hash::{rand_core::OsRng, PasswordHasher, SaltString};
use argon2::{Argon2, PasswordHash, PasswordVerifier};
use axum::{
    extract::{ConnectInfo, FromRequestParts, State},
    http::{request::Parts, StatusCode},
    Json,
};
use std::net::SocketAddr;
use chrono::{Duration, Utc};
use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::{AppError, AppResult};
use crate::AppState;

const ACCESS_MINUTES: i64 = 60;
const REFRESH_DAYS: i64 = 30;

#[derive(Debug, Serialize, Deserialize)]
pub struct Claims {
    pub sub: Uuid,
    pub store_id: Uuid,
    pub role: String,
    pub name: String,
    pub kind: String, // "access" | "refresh"
    pub exp: i64,
}

impl Claims {
    /// Role gate. Sensitive actions (price changes, voids, stock adjustments) go through here.
    pub fn require(&self, roles: &[&str]) -> AppResult<()> {
        if roles.contains(&self.role.as_str()) {
            Ok(())
        } else {
            Err(AppError::forbidden(format!(
                "Peran '{}' tidak boleh melakukan aksi ini",
                self.role
            )))
        }
    }
    pub fn is_owner(&self) -> bool {
        self.role == "owner"
    }
}

pub fn hash_secret(plain: &str) -> AppResult<String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(plain.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| AppError::new(StatusCode::INTERNAL_SERVER_ERROR, "HASH_ERROR", e.to_string()))
}

fn verify(plain: &str, hash: &str) -> bool {
    PasswordHash::new(hash)
        .map(|parsed| Argon2::default().verify_password(plain.as_bytes(), &parsed).is_ok())
        .unwrap_or(false)
}

fn issue(secret: &str, user: &UserRow, kind: &str, ttl: Duration) -> AppResult<String> {
    let claims = Claims {
        sub: user.id,
        store_id: user.store_id,
        role: user.role.clone(),
        name: user.name.clone(),
        kind: kind.to_string(),
        exp: (Utc::now() + ttl).timestamp(),
    };
    encode(&Header::default(), &claims, &EncodingKey::from_secret(secret.as_bytes()))
        .map_err(|e| AppError::new(StatusCode::INTERNAL_SERVER_ERROR, "JWT_ERROR", e.to_string()))
}

#[async_trait::async_trait]
impl FromRequestParts<AppState> for Claims {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let token = parts
            .headers
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .ok_or_else(|| AppError::unauthorized("Token tidak ada"))?;

        let data = decode::<Claims>(
            token,
            &DecodingKey::from_secret(state.jwt_secret.as_bytes()),
            &Validation::default(),
        )
        .map_err(|_| AppError::unauthorized("Token tidak valid atau kedaluwarsa"))?;

        if data.claims.kind != "access" {
            return Err(AppError::unauthorized("Butuh access token"));
        }
        Ok(data.claims)
    }
}

#[derive(sqlx::FromRow)]
pub struct UserRow {
    pub id: Uuid,
    pub store_id: Uuid,
    pub name: String,
    pub role: String,
    pub password_hash: Option<String>,
    pub pin_hash: Option<String>,
}

#[derive(Deserialize)]
pub struct LoginReq {
    pub username: String,
    /// Owner signs in with a password, cashiers with a PIN. Fill in one of them.
    pub password: Option<String>,
    pub pin: Option<String>,
}

#[derive(Serialize)]
pub struct LoginRes {
    pub access_token: String,
    pub refresh_token: String,
    pub user: UserInfo,
}

#[derive(Serialize)]
pub struct UserInfo {
    pub id: Uuid,
    pub name: String,
    pub role: String,
    pub store_id: Uuid,
}

pub async fn login(
    State(st): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(req): Json<LoginReq>,
) -> AppResult<Json<LoginRes>> {
    // Two budgets: per username and per address. The per-username one holds
    // back PIN guessing against a single cashier; the per-address one holds
    // back an attacker sweeping many usernames from one place.
    let by_user = format!("user:{}", req.username.to_lowercase());
    let by_ip = format!("ip:{}", addr.ip());
    let budgets = [
        (&by_user, crate::LOGIN_FAILS_PER_USER),
        (&by_ip, crate::LOGIN_FAILS_PER_IP),
    ];
    for (key, max) in budgets {
        if let Some(secs) = st.login_limiter.blocked_for(key, max) {
            return Err(AppError::too_many(
                secs,
                format!("Terlalu banyak percobaan masuk. Coba lagi dalam {secs} detik."),
            ));
        }
    }

    let user: Option<UserRow> = sqlx::query_as(
        "SELECT id, store_id, name, role, password_hash, pin_hash FROM users \
         WHERE lower(username) = lower($1) AND is_active",
    )
    .bind(&req.username)
    .fetch_optional(&st.pool)
    .await?;

    let user = match user {
        Some(u) => u,
        None => {
            // Unknown usernames are counted too: without this an attacker
            // could sweep the username list without limit.
            st.login_limiter.record_failure(&by_ip);
            return Err(AppError::unauthorized("Username atau kata sandi salah"));
        }
    };

    let ok = match (&req.password, &req.pin) {
        (Some(p), _) => user.password_hash.as_deref().map(|h| verify(p, h)).unwrap_or(false),
        (_, Some(p)) => user.pin_hash.as_deref().map(|h| verify(p, h)).unwrap_or(false),
        _ => false,
    };
    if !ok {
        st.login_limiter.record_failure(&by_user);
        st.login_limiter.record_failure(&by_ip);
        tracing::warn!(username = %req.username, ip = %addr.ip(), "login gagal");
        return Err(AppError::unauthorized("Username atau kata sandi salah"));
    }
    // Success clears the failure count, so an earlier typo is not carried
    // over into the next attempt.
    st.login_limiter.reset(&by_user);
    st.login_limiter.reset(&by_ip);

    Ok(Json(LoginRes {
        access_token: issue(&st.jwt_secret, &user, "access", Duration::minutes(ACCESS_MINUTES))?,
        refresh_token: issue(&st.jwt_secret, &user, "refresh", Duration::days(REFRESH_DAYS))?,
        user: UserInfo { id: user.id, name: user.name.clone(), role: user.role.clone(), store_id: user.store_id },
    }))
}

#[derive(Deserialize)]
pub struct RefreshReq {
    pub refresh_token: String,
}

pub async fn refresh(State(st): State<AppState>, Json(req): Json<RefreshReq>) -> AppResult<Json<serde_json::Value>> {
    let data = decode::<Claims>(
        &req.refresh_token,
        &DecodingKey::from_secret(st.jwt_secret.as_bytes()),
        &Validation::default(),
    )
    .map_err(|_| AppError::unauthorized("Refresh token tidak valid"))?;

    if data.claims.kind != "refresh" {
        return Err(AppError::unauthorized("Butuh refresh token"));
    }
    let user: UserRow = sqlx::query_as(
        "SELECT id, store_id, name, role, password_hash, pin_hash FROM users WHERE id = $1 AND is_active",
    )
    .bind(data.claims.sub)
    .fetch_one(&st.pool)
    .await?;

    Ok(Json(serde_json::json!({
        "access_token": issue(&st.jwt_secret, &user, "access", Duration::minutes(ACCESS_MINUTES))?
    })))
}

pub async fn me(claims: Claims) -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "id": claims.sub, "name": claims.name, "role": claims.role, "store_id": claims.store_id
    }))
}
