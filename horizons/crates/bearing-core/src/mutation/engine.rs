//! The caller owns the transaction, including replay checks and the final receipt.
use super::*;
use crate::{
    application::{Commands, PreparedCommand},
    domain::{Change, Horizon, Item, Project, Repeat},
    service::{ProjectId, TaskId},
    store::{Given, queries, revisions},
};
use chrono::{Datelike, NaiveDate};
use mini_todo_core::ids::{MAX_SAFE_ID, new_id};
use rusqlite::Transaction;
use std::collections::{HashMap, HashSet};

pub(super) struct Execution {
    pub results: Vec<OperationResult>,
    pub inverse: Option<Change>,
}

// A request is based on one initial snapshot. Never compare a later operation
// against a revision produced by an earlier edit in this same batch.
fn preflight(
    tx: &Transaction<'_>,
    ops: &[Operation],
    policy: &MutationPolicy,
    items: &[Item],
    projects: &[Project],
) -> Result<()> {
    let mut names = HashSet::new();
    for (index, op) in ops.iter().enumerate() {
        for (field, target) in [("target", op.target()), ("parent", op.parent())] {
            let fail = |code| Error::new(code).field(field).at(index);
            match target {
                Some(Target::Existing {
                    id,
                    expected_revision,
                }) => {
                    if id.0 <= 0 {
                        return Err(fail(Code::InvalidId));
                    }
                    if !items
                        .iter()
                        .any(|i| i.id == id.0 && policy.visible(i, projects))
                    {
                        return Err(fail(Code::TaskNotFound));
                    }
                    let revision =
                        revisions::task(tx, id.0).map_err(|e| Error::from(e).at(index))?;
                    if revision.to_string() != *expected_revision {
                        return Err(fail(Code::RevisionConflict));
                    }
                }
                Some(Target::Created { temp_ref }) if !names.contains(temp_ref.as_str()) => {
                    return Err(fail(Code::InvalidReference));
                }
                _ => {}
            }
        }
        if let Some(board) = op.board() {
            let fail = |code| Error::new(code).field("project").at(index);
            if board.id.0 <= 0 || board.column_id.is_some_and(|id| id.0 < 0) {
                return Err(fail(Code::InvalidId));
            }
            let project = projects
                .iter()
                .find(|p| p.id == board.id.0 && policy.can_see(p))
                .ok_or_else(|| fail(Code::ProjectNotFound))?;
            let revision =
                revisions::project(tx, board.id.0).map_err(|e| Error::from(e).at(index))?;
            if revision.to_string() != board.expected_revision {
                return Err(fail(Code::RevisionConflict));
            }
            if board
                .column_id
                .is_some_and(|id| !project.columns.iter().any(|c| c.id == id.0))
            {
                return Err(fail(Code::ProjectNotFound));
            }
        }
        if let Operation::OrderTasks { tasks, .. } = op {
            let mut seen = HashSet::new();
            let fail = |code| Error::new(code).field("tasks").at(index);
            let places_target =
                matches!(op.target(), Some(Target::Existing { id, .. }) if tasks.contains(id));
            if !places_target || !tasks.iter().all(|id| seen.insert(id.0)) {
                return Err(fail(Code::InvalidOperation));
            }
            let visible: HashSet<_> = items
                .iter()
                .filter(|i| policy.visible(i, projects))
                .map(|i| i.id)
                .collect();
            if !tasks.iter().all(|id| visible.contains(&id.0)) {
                return Err(fail(Code::TaskNotFound));
            }
        }
        if let Operation::CreateTask {
            reference: Some(name),
            ..
        } = op
            && (name.trim().is_empty() || name.len() > 128 || !names.insert(name.as_str()))
        {
            return Err(Error::new(Code::InvalidReference).field("ref").at(index));
        }
    }
    Ok(())
}

fn creates_occurrence(tx: &Transaction<'_>, op: &Operation, item: Option<&Item>) -> Result<bool> {
    let (
        Operation::SetCompletion {
            completed: true, ..
        },
        Some(task),
    ) = (op, item)
    else {
        return Ok(false);
    };
    if task.done || task.lane != Horizon::Today || task.schedule.repeat == Repeat::Off {
        return Ok(false);
    }
    if tx
        .prepare("SELECT 1 FROM placements WHERE previous=?1")?
        .exists([task.id])?
    {
        return Ok(false);
    }
    let date = task.period.ok_or(Code::InvalidSchedule)?;
    let anchor = task.schedule.anchor.unwrap_or(date.day());
    task.schedule
        .repeat
        .next(date, anchor)
        .ok_or(Code::InvalidSchedule)?;
    Ok(true)
}

pub(super) fn run(
    tx: &Transaction<'_>,
    ops: &[Operation],
    policy: &MutationPolicy,
    day: NaiveDate,
) -> Result<Execution> {
    run_as(tx, ops, policy, day, None)
}

/// `created` is the ID for the only task or board that the request creates.
pub(super) fn run_as(
    tx: &Transaction<'_>,
    ops: &[Operation],
    policy: &MutationPolicy,
    day: NaiveDate,
    created: Option<TaskId>,
) -> Result<Execution> {
    policy.authorize(ops)?;
    if let Some(TaskId(id)) = created {
        // A deleted board keeps its row, so its ID stays in use.
        let used = match ops {
            [Operation::CreateTask { .. }] => "SELECT 1 FROM todos WHERE id=?1",
            [Operation::CreateProject { .. }] => "SELECT 1 FROM projects WHERE id=?1",
            _ => return Err(Code::InvalidId.into()),
        };
        if !(1..=MAX_SAFE_ID).contains(&id) || tx.prepare(used)?.exists([id])? {
            return Err(Code::InvalidId.into());
        }
    }
    let details: Vec<_> = ops
        .iter()
        .filter_map(|op| match op {
            Operation::UpdateTask {
                target: Target::Existing { id, .. },
                ..
            } => Some(id.0),
            _ => None,
        })
        .collect();
    let mut items = queries::mutation_items(tx, &details)?;
    let mut projects = queries::projects(tx)?;
    preflight(tx, ops, policy, &items, &projects)?;
    let mut commands = Commands::default();
    let mut refs = HashMap::new();
    let mut results = Vec::with_capacity(ops.len());
    for (index, op) in ops.iter().enumerate() {
        let resolve = |target: &Target| -> Result<&Item> {
            let id = match target {
                Target::Existing { id, .. } => id.0,
                Target::Created { temp_ref } => {
                    *refs.get(temp_ref).ok_or(Code::InvalidReference)?
                }
            };
            items
                .iter()
                .find(|item| item.id == id && policy.visible(item, &projects))
                .ok_or_else(|| Code::TaskNotFound.into())
        };
        let at = |e: Error| e.at(index);
        let item = op.target().map(resolve).transpose().map_err(at)?;
        let parent = op
            .parent()
            .map(resolve)
            .transpose()
            .map_err(at)?
            .map(|p| p.id);
        let occurrence = creates_occurrence(tx, op, item).map_err(at)?;
        policy
            .check_relationships(op, item, &items, &projects, occurrence)
            .map_err(at)?;
        // The board that the operation is about, not one that a task moves to.
        let board = match op {
            Operation::CreateProject { .. } => Some(created.map_or_else(new_id, |id| id.0)),
            Operation::RenameProject { project, .. }
            | Operation::SetColumns { project, .. }
            | Operation::DeleteProject { project } => Some(project.id.0),
            _ => None,
        };
        let change = match board {
            Some(id) => {
                let current = projects.iter().find(|p| p.id == id);
                validation::translate_board(op, current, id, day)
            }
            None => validation::translate(op, item, parent, day),
        }
        .map_err(at)?;
        let revision = |id| {
            revisions::task(tx, id)
                .map(|v| v.to_string())
                .map_err(|e| Error::from(e).at(index))
        };
        let board_revision = |id| {
            revisions::project(tx, id)
                .map(|v| v.to_string())
                .map_err(|e| Error::from(e).at(index))
        };
        let creates_board = matches!(op, Operation::CreateProject { .. });
        let before_revision = match board {
            Some(_) if creates_board => None,
            Some(id) => Some(board_revision(id)?),
            None => item.map(|i| revision(i.id)).transpose()?,
        };
        let committed = PreparedCommand::new(change, &items, &projects, day)
            .execute_in_as(
                tx,
                Given {
                    completion_day: Some(day),
                    created: created.map(|id| id.0),
                },
            )
            .map_err(|e| match (op, e) {
                (Operation::SetParent { .. }, rusqlite::Error::InvalidQuery) => {
                    Error::new(Code::InvalidParent).field("parent").at(index)
                }
                (_, e) => Error::from(e).at(index),
            })?;
        let [outcome] = committed.outcomes() else {
            return Err(Error::new(Code::StorageError).at(index));
        };
        let id = outcome.created.or_else(|| item.map(|i| i.id));
        let after_revision = match (board, id) {
            (Some(id), _) => board_revision(id)?,
            (None, Some(id)) => revision(id)?,
            (None, None) => return Err(Error::new(Code::StorageError).at(index)),
        };
        let reference = match op {
            Operation::CreateTask {
                reference: Some(name),
                ..
            } => {
                refs.extend(id.map(|id| (name.clone(), id)));
                Some(name.clone())
            }
            _ => None,
        };
        results.push(OperationResult {
            operation_index: index,
            changed: outcome.changed,
            task_id: id.map(TaskId),
            project_id: board.map(ProjectId),
            before_revision,
            after_revision,
            occurrence_revision: outcome.occurrence.map(revision).transpose()?,
            created: outcome.created.is_some() || creates_board,
            occurrence: outcome.occurrence.map(TaskId),
            reference,
        });
        commands.apply(committed, &mut items, &mut projects);
    }
    let inverse = commands
        .undo_count(commands.labels().len())
        .map(|undo| undo.change().clone());
    Ok(Execution { results, inverse })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store;

    #[test]
    fn read_work_is_bounded_for_detail_and_batch() -> Result<()> {
        // Count completed top-level SQLite statements, never their text.
        thread_local! {
            static SQL: std::cell::Cell<usize> = const {std::cell::Cell::new(0)};
        }
        let dir = tempfile::tempdir().unwrap();
        let day = "2028-02-29".parse().unwrap();
        let db = store::open(dir.path(), false, day).unwrap();
        db.with_connection(|c| {
            c.execute_batch(
                "WITH RECURSIVE ids(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM ids WHERE i<1000)
             INSERT INTO todos(id,title,sort_order) SELECT i,'Task',i FROM ids;
             INSERT INTO placements(item,lane,notes) SELECT id,5,printf('%04096d',id) FROM todos;",
            )
        })?;
        drop(db);
        let mut c = rusqlite::Connection::open(dir.path().join("data.db"))?;
        c.execute_batch("PRAGMA foreign_keys=ON")?;
        c.profile(Some(|_, _| SQL.set(SQL.get() + 1)));
        let counts = |case: &str| {
            let work = queries::DECODED.take();
            eprintln!(
                "{case} statements={} task_rows={} note_bytes={}",
                SQL.take(),
                work.0,
                work.1
            );
            work
        };
        queries::DECODED.take();
        for notes in [false, true] {
            let tx = c.transaction()?;
            queries::task_snapshot(&tx, 1, notes)?;
            revisions::generation(&tx)?;
            revisions::task(&tx, 1)?;
            tx.commit()?;
            assert_eq!(counts("detail"), (1, if notes { 4096 } else { 0 }));
        }
        let tx = c.transaction()?;
        queries::query_items(&tx, None, false)?;
        queries::projects(&tx)?;
        tx.commit()?;
        assert_eq!(counts("list/search"), (1000, 0));
        let ops = (0..100)
            .map(|i| create(&format!("new{i}"), None))
            .collect::<Vec<_>>();
        let tx = c.transaction()?;
        run(&tx, &ops, &MutationPolicy::full(), day)?;
        tx.rollback()?;
        assert_eq!(counts("100 creates"), (1100, 0));
        let edit = Operation::UpdateTask {
            target: Target::Existing {
                id: TaskId(3),
                expected_revision: revisions::task(&c, 3)?.to_string(),
            },
            title: Patch::Set("Updated".into()),
            notes: Patch::Unchanged,
            add_tags: vec![],
            remove_tags: vec![],
        };
        SQL.take();
        let tx = c.transaction()?;
        let edit = run(&tx, &[edit], &MutationPolicy::full(), day)?;
        // One existing body for undo, one refreshed row after the write.
        assert_eq!(counts("update"), (1001, 8192));
        let outcomes = store::apply_inverse(&tx, edit.inverse.unwrap())?;
        assert!(outcomes[0].changed);
        tx.rollback()?;
        assert_eq!(counts("inverse"), (0, 0));
        Ok(())
    }

    fn create(name: &str, parent: Option<Target>) -> Operation {
        Operation::CreateTask {
            title: name.into(),
            reference: Some(name.into()),
            parent,
            schedule: None,
            project: None,
        }
    }

    fn reference(name: &str) -> Target {
        Target::Created {
            temp_ref: name.into(),
        }
    }

    #[test]
    fn generated_ids_and_completion_dates_are_resolved_before_undo() -> Result<()> {
        let dir = tempfile::tempdir().unwrap();
        let day = "2040-02-29".parse().unwrap();
        let db = store::open(dir.path(), false, day).unwrap();
        let ops = [
            create("parent", None),
            create("child", Some(reference("parent"))),
            Operation::SetCompletion {
                target: reference("child"),
                completed: true,
            },
        ];
        let execution = db.with_transaction(|tx| run(tx, &ops, &MutationPolicy::full(), day))?;
        let items = store::load(&db)?;
        assert_eq!(items[1].completed_on, Some(day));
        assert_eq!(items[1].parent, execution.results[0].task_id.map(|id| id.0));
        assert_eq!(items[0].progress, (1, 1));
        store::commit(&db, execution.inverse.unwrap())?;
        assert!(store::load(&db)?.is_empty());
        Ok(())
    }

    #[test]
    fn invalid_batch_references_and_cycles_leave_no_rows() -> Result<()> {
        let dir = tempfile::tempdir().unwrap();
        let day = "2040-02-29".parse().unwrap();
        let db = store::open(dir.path(), false, day).unwrap();
        for (ops, code, index) in [
            (
                vec![create("one", Some(reference("two"))), create("two", None)],
                Code::InvalidReference,
                0,
            ),
            (
                vec![create("one", None), create("one", None)],
                Code::InvalidReference,
                1,
            ),
            (
                vec![
                    create("one", None),
                    create("two", Some(reference("one"))),
                    Operation::SetParent {
                        target: reference("one"),
                        parent: Some(reference("two")),
                    },
                ],
                Code::InvalidParent,
                2,
            ),
        ] {
            let err = db
                .with_transaction(|tx| run(tx, &ops, &MutationPolicy::full(), day))
                .err()
                .unwrap();
            assert_eq!((err.code, err.operation_index), (code, Some(index)));
            assert!(store::load(&db)?.is_empty());
        }
        Ok(())
    }

    #[test]
    fn same_task_batch_uses_initial_revision_and_latest_row() -> Result<()> {
        let dir = tempfile::tempdir().unwrap();
        let day = "2040-02-29".parse().unwrap();
        let db = store::open(dir.path(), false, day).unwrap();
        let policy = MutationPolicy::full();
        let created = db.with_transaction(|tx| run(tx, &[create("task", None)], &policy, day))?;
        let id = created.results[0].task_id.unwrap();
        let target = Target::Existing {
            id,
            expected_revision: db
                .with_connection(|c| revisions::task(c, id.0))?
                .to_string(),
        };
        let ops = [true, true, false].map(|priority| Operation::SetPriority {
            target: target.clone(),
            priority,
        });
        let result = db.with_transaction(|tx| run(tx, &ops, &policy, day))?;
        assert_eq!(
            result.results.iter().map(|r| r.changed).collect::<Vec<_>>(),
            [true, false, true]
        );
        let err = db
            .with_transaction(|tx| run(tx, &ops, &policy, day))
            .err()
            .unwrap();
        assert_eq!(err.code, Code::RevisionConflict);
        Ok(())
    }
}
