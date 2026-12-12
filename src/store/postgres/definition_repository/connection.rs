//! Governance commands own one backend from receipt acquisition through
//! completion. A repository handling such a command has no pool to re-enter.
use std::ops::{Deref, DerefMut};

use sqlx::{pool::PoolConnection, PgConnection, PgPool, Postgres, Transaction};
use tokio::sync::{Mutex, MutexGuard};

use super::error_mapping::map_db_error;
use crate::domain::definition::error::DefinitionError;

type Receipt = Transaction<'static, Postgres>;

/// PostgreSQL-backed implementation of the Definition repository.
pub struct PgDefinitionRepository(Source);

enum Source {
    Pool(PgPool),
    Receipt(Mutex<Receipt>),
}

impl PgDefinitionRepository {
    pub fn new(pool: PgPool) -> Self {
        Self(Source::Pool(pool))
    }

    pub(crate) fn for_receipt(tx: Receipt) -> Self {
        Self(Source::Receipt(Mutex::new(tx)))
    }

    pub(crate) fn into_receipt(self) -> Result<Receipt, DefinitionError> {
        match self.0 {
            Source::Receipt(tx) => Ok(tx.into_inner()),
            Source::Pool(_) => Err(DefinitionError::StorageError(
                "missing definition receipt transaction".into(),
            )),
        }
    }

    // Independent lifecycle transactions and the read-only snapshot cannot
    // run inside governance. Never silently move them to another backend.
    pub(super) fn pool(&self) -> Result<&PgPool, DefinitionError> {
        match &self.0 {
            Source::Pool(pool) => Ok(pool),
            Source::Receipt(_) => Err(DefinitionError::StorageError(
                "nested definition pool request".into(),
            )),
        }
    }

    pub(super) async fn connection(&self) -> Result<Lease<'_>, DefinitionError> {
        match &self.0 {
            Source::Pool(pool) => Ok(Lease::Pool(pool.acquire().await.map_err(map_db_error)?)),
            // The service uses &self, but the transaction has one owner and
            // sequential calls only. Fail on re-entry instead of self-waiting.
            Source::Receipt(tx) => Ok(Lease::Receipt(tx.try_lock().map_err(|_| {
                DefinitionError::StorageError("overlapping definition receipt calls".into())
            })?)),
        }
    }
}

pub(super) enum Lease<'a> {
    Pool(PoolConnection<Postgres>),
    Receipt(MutexGuard<'a, Receipt>),
}

impl Deref for Lease<'_> {
    type Target = PgConnection;
    fn deref(&self) -> &PgConnection {
        match self {
            Self::Pool(c) => c,
            Self::Receipt(tx) => tx,
        }
    }
}

impl DerefMut for Lease<'_> {
    fn deref_mut(&mut self) -> &mut PgConnection {
        match self {
            Self::Pool(c) => c,
            Self::Receipt(tx) => tx,
        }
    }
}
