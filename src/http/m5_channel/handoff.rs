//! Serialize on the final handoff into the authenticated TLS stream. A ready
//! response can sit in Hyper while the network or executor is stalled.
use super::{Guard, Release};
use chrono::{DateTime, Utc};
use sqlx::{Postgres, Transaction};
use std::{
    future::Future,
    io,
    pin::Pin,
    task::{ready, Context, Poll},
};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use uuid::Uuid;

pub(super) struct Publication {
    tx: Transaction<'static, Postgres>,
    domain: Uuid,
    release: Release,
}

impl Publication {
    pub(super) fn new(tx: Transaction<'static, Postgres>, domain: Uuid, release: Release) -> Self {
        Self {
            tx,
            domain,
            release,
        }
    }

    pub(super) async fn current(&mut self) -> bool {
        // This must be the same transaction. Never reacquire a lost lock or
        // replace a failed backend with a connection from the pool.
        let tick = sqlx::query_scalar::<_, DateTime<Utc>>(
            "SELECT clock_timestamp() FROM workflow_m5_epochs
             WHERE domain_id=$1 AND NOT pg_is_in_recovery() AND authority_epoch=$2
                AND 2=(
                   SELECT count(*) FROM pg_locks WHERE pid=pg_backend_pid()
                    AND locktype='advisory' AND granted AND mode='ShareLock' AND objsubid=2
                    AND ((classid=51303 AND objid=1)
                       OR (classid=51304 AND objid=hashtext($1::uuid::text)::oid)))",
        )
        .bind(self.domain)
        .bind(self.release.epoch)
        .fetch_one(&mut *self.tx)
        .await;
        tick.is_ok_and(|now| self.release.window.contains(&now))
            && self.release.window.contains(&Utc::now())
    }
}

type Check = Pin<Box<dyn Future<Output = bool> + Send>>;

pub(super) struct FencedIo<T> {
    stream: T,
    guard: Guard,
    checking: Option<Check>,
}

impl<T> FencedIo<T> {
    pub(super) fn new(stream: T, guard: Guard) -> Self {
        Self {
            stream,
            guard,
            checking: None,
        }
    }
}

impl<T: AsyncRead + Unpin> AsyncRead for FencedIo<T> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_read(cx, buf)
    }
}

impl<T: AsyncWrite + Unpin> AsyncWrite for FencedIo<T> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        // Only protocol errors and unprotected responses can leave without a
        // Release. No yield between a positive check and handing bytes to TLS.
        // A partial or pending write cannot reuse that positive check.
        if self.guard.get().is_some() {
            let guard = self.guard.clone();
            let check = self.checking.get_or_insert_with(|| {
                Box::pin(async move {
                    let Some(entry) = guard.get() else {
                        return false;
                    };
                    entry.lock().await.current().await
                })
            });
            let live = ready!(check.as_mut().poll(cx));
            self.checking = None;
            if !live {
                return Poll::Ready(Err(io::ErrorKind::PermissionDenied.into()));
            }
        }
        Pin::new(&mut self.stream).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::{postgres::PgConnectOptions, PgPool};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::sync::Mutex;

    #[tokio::test]
    async fn delivery_rechecks_the_original_backend_after_backpressure() {
        let socket = std::path::PathBuf::from(std::env::var_os("PGHOST").expect("private socket"));
        let connection: PgConnectOptions =
            std::env::var("TEST_DATABASE_URL").unwrap().parse().unwrap();
        assert!(socket.is_absolute() && std::env::var_os("M503B_TLS_DIR").is_some());
        assert_eq!(connection.get_socket(), Some(&socket));
        let pool = PgPool::connect_with(connection).await.unwrap();
        sqlx::migrate::Migrator::new(std::path::Path::new("migrations"))
            .await
            .unwrap()
            .run(&pool)
            .await
            .unwrap();
        for failure in ["lost_lock", "expired", "before_issue"] {
            let domain = Uuid::new_v4();
            sqlx::query("INSERT INTO domains(domain_id, domain_key, display_name) VALUES ($1,$1::uuid::text,'fixture')")
                .bind(domain).execute(&pool).await.unwrap();
            let mut tx = pool.begin().await.unwrap();
            sqlx::query(
                "SELECT pg_advisory_xact_lock_shared(51303,1),
                  pg_advisory_xact_lock_shared(51304,hashtext($1::uuid::text))",
            )
            .bind(domain)
            .execute(&mut *tx)
            .await
            .unwrap();
            let now = Utc::now();
            let mut release = Release::new(now..now + chrono::Duration::seconds(30), 1);
            let future = now + chrono::Duration::seconds(20);
            release.window.start = future;
            assert!(!release.current_at_commit(&mut tx, domain).await.unwrap());
            release.window.start = now;
            assert!(release.current_at_commit(&mut tx, domain).await.unwrap());
            let mut permit = Publication::new(tx, domain, release);
            assert!(permit.current().await);
            let guard = Guard::default();
            assert!(guard.set(Mutex::new(permit)).is_ok());
            let (writer, mut reader) = tokio::io::duplex(1);
            let mut channel = FencedIo::new(writer, guard.clone());
            channel.write_all(b"a").await.unwrap();
            // Wait specifically for backpressure, not for a timer that might
            // fire while the in-flight database check still owns its lock.
            std::future::poll_fn(|cx| {
                assert!(Pin::new(&mut channel).poll_write(cx, b"b").is_pending());
                if channel.checking.is_none() {
                    Poll::Ready(())
                } else {
                    Poll::Pending
                }
            })
            .await;
            {
                let mut permit = guard.get().unwrap().lock().await;
                if failure == "lost_lock" {
                    // Abort only this fixture transaction; no other backend is signalled.
                    assert!(sqlx::query("SELECT 1/0")
                        .execute(&mut *permit.tx)
                        .await
                        .is_err());
                } else if failure == "expired" {
                    permit.release.window.end = Utc::now();
                } else {
                    // Simulate a clock rollback relative to issuance, without
                    // changing either the host clock or the PostgreSQL clock.
                    permit.release.window.start = future;
                }
            }
            assert_eq!(reader.read_u8().await.unwrap(), b'a');
            assert_eq!(
                channel.write_all(b"b").await.unwrap_err().kind(),
                io::ErrorKind::PermissionDenied
            );
            drop(channel);
            assert_eq!(
                reader.read_u8().await.unwrap_err().kind(),
                io::ErrorKind::UnexpectedEof
            );
        }
    }
}
