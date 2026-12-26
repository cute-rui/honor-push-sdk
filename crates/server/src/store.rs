use super::{Failure, StatusCode, unauthorized};
use sqlx::{
    SqlitePool,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
};
use std::time::Duration;

pub struct Store(SqlitePool);

impl Store {
    pub async fn open(path: &str) -> Result<Self, sqlx::Error> {
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .busy_timeout(Duration::from_secs(5));
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(options)
            .await?;
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS devices (
            id TEXT PRIMARY KEY NOT NULL,
            credential BLOB NOT NULL UNIQUE,
            token TEXT UNIQUE
        )",
        )
        .execute(&pool)
        .await?;
        Ok(Self(pool))
    }

    pub async fn provision(&self, id: &str, credential: [u8; 32]) -> Result<(), Failure> {
        sqlx::query(
            "INSERT INTO devices(id, credential) VALUES (?, ?)
                     ON CONFLICT(id) DO UPDATE SET credential=excluded.credential, token=NULL",
        )
        .bind(id)
        .bind(credential.to_vec())
        .execute(&self.0)
        .await?;
        Ok(())
    }

    pub async fn register(&self, credential: [u8; 32], token: &str) -> Result<(), Failure> {
        let result = sqlx::query("UPDATE devices SET token=? WHERE credential=?")
            .bind(token)
            .bind(credential.to_vec())
            .execute(&self.0)
            .await;
        match result {
            Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
                Err(Failure(StatusCode::CONFLICT, "token_in_use", None))
            }
            Ok(r) if r.rows_affected() == 0 => Err(unauthorized()),
            other => {
                other?;
                Ok(())
            }
        }
    }

    pub async fn unregister(&self, credential: [u8; 32]) -> Result<(), Failure> {
        let result = sqlx::query("DELETE FROM devices WHERE credential=?")
            .bind(credential.to_vec())
            .execute(&self.0)
            .await?;
        if result.rows_affected() == 0 {
            return Err(unauthorized());
        }
        Ok(())
    }

    pub async fn revoke(&self, id: &str) -> Result<(), Failure> {
        sqlx::query("DELETE FROM devices WHERE id=?")
            .bind(id)
            .execute(&self.0)
            .await?;
        Ok(())
    }

    pub async fn token(&self, id: &str) -> Result<String, Failure> {
        sqlx::query_scalar("SELECT token FROM devices WHERE id=? AND token IS NOT NULL")
            .bind(id)
            .fetch_optional(&self.0)
            .await?
            .ok_or(Failure(StatusCode::NOT_FOUND, "unregistered", None))
    }

    pub async fn expire(&self, id: &str, token: &str) -> Result<(), Failure> {
        sqlx::query("UPDATE devices SET token=NULL WHERE id=? AND token=?")
            .bind(id)
            .bind(token)
            .execute(&self.0)
            .await?;
        Ok(())
    }
}
