//! Deterministic client test seams. Never expose a connection or SQL callback.
use super::*;

impl Workspace {
    pub fn execute_at(&self, command: PreparedCommand, day: NaiveDate) -> Result<Committed> {
        Ok(self.db.with_transaction(|tx| {
            command.execute_in_as(
                tx,
                store::Given {
                    completion_day: Some(day),
                    created: None,
                },
            )
        })?)
    }

    pub fn total_changes(&self) -> Result<i64> {
        Ok(self
            .db
            .with_connection(|c| c.query_row("SELECT total_changes()", [], |r| r.get(0)))?)
    }

    pub fn hold_connection(&self, wait: impl FnOnce()) -> Result<()> {
        Ok(self.db.with_connection(|_| {
            wait();
            Ok(())
        })?)
    }

    pub fn seed_completed_repeat(
        &self,
        id: i64,
        day: NaiveDate,
        previous: Option<NaiveDate>,
    ) -> Result<()> {
        Ok(self.db.with_transaction(|c| -> rusqlite::Result<()> {
            c.execute("DELETE FROM completion_days WHERE task=?1", [id])?;
            if let Some(date) = previous {
                c.execute(
                    "INSERT INTO completion_days VALUES(?1,?2)",
                    (id, date.to_string()),
                )?;
            }
            c.execute(
                "UPDATE placements SET lane=0,period=?1,cadence=1 WHERE item=?2",
                (day.to_string(), id),
            )?;
            Ok(())
        })?)
    }

    /// Seed the CLI timing fixture and return at most one batch of targets.
    pub fn seed_context_tasks(&self, count: usize) -> Result<Vec<(i64, i64)>> {
        Ok(self.db.with_transaction(|tx| {
            let mut add =
                tx.prepare("INSERT INTO todos(id,title,sort_order) VALUES(?1,'Task '||?1,?1)")?;
            let mut place =
                tx.prepare("INSERT INTO placements(item,lane,notes) VALUES(?1,5,?2)")?;
            let notes = "x".repeat(4096);
            for id in 1..=count {
                add.execute([id])?;
                place.execute((id, &notes))?;
            }
            let mut tasks = tx.prepare(
                "SELECT task_id,revision FROM task_revisions ORDER BY task_id LIMIT 100",
            )?;
            tasks
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()
        })?)
    }
}
