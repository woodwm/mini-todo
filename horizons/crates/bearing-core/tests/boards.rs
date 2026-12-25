//! Deleting and ordering tasks, and changing boards, as opt-in operations.
mod support;

use bearing_core::{
    domain::{Item, Project},
    mutation::*,
    service::{ColumnId, ProjectId, TaskId},
    store, sync,
};
use support::Fixture;

fn policy() -> MutationPolicy {
    MutationPolicy {
        allow_delete: true,
        allow_order: true,
        allow_boards: true,
        ..MutationPolicy::full()
    }
}

fn items(f: &Fixture) -> Vec<Item> {
    store::load(&f.db).unwrap()
}

fn order(f: &Fixture) -> Vec<String> {
    items(f).into_iter().map(|i| i.title).collect()
}

fn boards(f: &Fixture) -> Vec<Project> {
    store::load_projects(&f.db).unwrap()
}

fn apply(f: &Fixture, nonce: &str, op: Operation) -> OperationResult {
    let mut result = f.writer.apply(f.request(nonce, vec![op])).unwrap();
    result.change_set.operations.remove(0)
}

fn create(f: &Fixture, title: &str, parent: Option<TaskId>) -> TaskId {
    let op = Operation::CreateTask {
        title: title.into(),
        reference: None,
        schedule: None,
        parent: parent.map(|id| f.target(id)),
        project: None,
    };
    apply(f, title, op).task_id.unwrap()
}

fn lane(id: i64, name: &str) -> Lane {
    Lane {
        id: ColumnId(id),
        name: name.into(),
        color: id as u8,
    }
}

fn new_board(name: &str) -> Operation {
    Operation::CreateProject {
        name: name.into(),
        style: 2,
        columns: vec![lane(0, "To do"), lane(1, "Done")],
    }
}

fn board(id: ProjectId, revision: &str) -> Board {
    Board {
        id,
        expected_revision: revision.into(),
        column_id: None,
    }
}

fn code(f: &Fixture, nonce: &str, ops: Vec<Operation>) -> Code {
    f.writer.apply(f.request(nonce, ops)).unwrap_err().code
}

#[test]
fn a_deleted_task_leaves_its_steps_and_comes_back_with_undo() {
    let (_dir, f) = Fixture::open(policy());
    let parent = create(&f, "Parent", None);
    let step = create(&f, "Step", Some(parent));
    let target = f.target(parent);
    let request = f.request("delete", vec![Operation::DeleteTask { target }]);
    let result = f.writer.apply(request.clone()).unwrap();
    assert_eq!(order(&f), ["Step"]);
    assert_eq!(items(&f)[0].parent, None);
    // A lost answer is given again, although the task cannot be seen any more.
    let again = f.writer.apply(request).unwrap();
    assert_eq!(again.status, Status::AlreadyApplied);

    f.writer.undo(&result.change_set.id).unwrap();
    assert_eq!(order(&f), ["Parent", "Step"]);
    assert_eq!(items(&f)[1].parent, Some(parent.0));
    assert_eq!(items(&f)[1].id, step.0);
}

#[test]
fn ordered_tasks_share_their_places_and_leave_the_others() {
    let (_dir, f) = Fixture::open(policy());
    let ids = ["a", "b", "c", "d"].map(|title| create(&f, title, None));
    let place = |tasks: Vec<TaskId>| Operation::OrderTasks {
        target: f.target(ids[3]),
        tasks,
    };
    let result = apply(&f, "first", place(vec![ids[3], ids[0], ids[2]]));
    assert!(result.changed);
    assert_eq!(result.task_id, Some(ids[3]));
    assert_eq!(order(&f), ["d", "b", "a", "c"]);
    assert!(!apply(&f, "same", place(vec![ids[3], ids[0], ids[2]])).changed);

    for (nonce, tasks, expected) in [
        (
            "twice",
            vec![ids[3], ids[0], ids[0]],
            Code::InvalidOperation,
        ),
        ("without", vec![ids[0], ids[1]], Code::InvalidOperation),
        ("unknown", vec![ids[3], TaskId(5)], Code::TaskNotFound),
    ] {
        assert_eq!(code(&f, nonce, vec![place(tasks)]), expected);
    }
}

#[test]
fn a_card_moves_to_a_place_in_another_column_in_one_step() {
    let (_dir, f) = Fixture::open(policy());
    let ids = ["a", "b", "c"].map(|title| create(&f, title, None));
    let made = apply(&f, "board", new_board("Trip"));
    let id = made.project_id.unwrap();
    let mut revision = made.after_revision;
    let to = |revision: &str, column| Board {
        column_id: Some(ColumnId(column)),
        ..board(id, revision)
    };
    for (task, column) in [(ids[0], 1), (ids[1], 1), (ids[2], 0)] {
        let op = Operation::AssignTask {
            target: f.target(task),
            project: Some(to(&revision, column)),
        };
        apply(&f, &format!("assign{}", task.0), op);
        revision = f.reader.versioned_project(id).unwrap().revision;
    }
    let target = f.target(ids[2]);
    let ops = vec![
        Operation::AssignTask {
            target: target.clone(),
            project: Some(to(&revision, 1)),
        },
        Operation::OrderTasks {
            target,
            tasks: vec![ids[0], ids[2], ids[1]],
        },
    ];
    let result = f.writer.apply(f.request("move", ops)).unwrap();
    assert_eq!(order(&f), ["a", "c", "b"]);
    assert_eq!(items(&f)[1].column, Some(1));
    f.writer.undo(&result.change_set.id).unwrap();
    assert_eq!(order(&f), ["a", "b", "c"]);
    assert_eq!(items(&f)[2].column, Some(0));
}

#[test]
fn a_board_can_be_made_changed_and_deleted() {
    let (_dir, f) = Fixture::open(policy());
    let chosen = Origin {
        at: 0,
        day: "2028-02-28".parse().unwrap(),
        id: Some(TaskId(77)),
    };
    let request = f.request("make", vec![new_board("  Trip ")]);
    let made = f.writer.apply_from(request, chosen).unwrap();
    let made = &made.change_set.operations[0];
    let id = made.project_id.unwrap();
    assert_eq!(
        (id, made.created, made.task_id),
        (ProjectId(77), true, None)
    );
    assert_eq!(
        (boards(&f)[0].name.as_str(), boards(&f)[0].style),
        ("Trip", 2)
    );

    let revision = made.after_revision.clone();
    let rename = |revision: &str, name: &str| Operation::RenameProject {
        project: board(id, revision),
        name: name.into(),
    };
    let revision = apply(&f, "name", rename(&revision, "Kyoto")).after_revision;
    assert_eq!(
        code(&f, "stale", vec![rename("1", "No")]),
        Code::RevisionConflict
    );
    assert_eq!(
        code(&f, "blank", vec![rename(&revision, " ")]),
        Code::InvalidPatch
    );

    let task = create(&f, "Card", None);
    let op = Operation::AssignTask {
        target: f.target(task),
        project: Some(Board {
            column_id: Some(ColumnId(1)),
            ..board(id, &revision)
        }),
    };
    apply(&f, "assign", op);
    let revision = f.reader.versioned_project(id).unwrap().revision;
    let columns = |revision: &str, columns| Operation::SetColumns {
        project: board(id, revision),
        columns,
    };
    for (nonce, lanes, expected) in [
        ("none", vec![], Code::InvalidPatch),
        ("same", vec![lane(3, "a"), lane(3, "b")], Code::InvalidId),
        ("unnamed", vec![lane(3, "")], Code::InvalidPatch),
    ] {
        assert_eq!(code(&f, nonce, vec![columns(&revision, lanes)]), expected);
    }
    let lanes = vec![lane(9, "Ideas"), lane(0, "To do")];
    let request = f.request("columns", vec![columns(&revision, lanes)]);
    let result = f.writer.apply(request).unwrap();
    let names: Vec<_> = boards(&f)[0]
        .columns
        .iter()
        .map(|c| c.name.clone())
        .collect();
    assert_eq!(names, ["Ideas", "To do"]);
    assert_eq!(items(&f)[0].column, Some(9));
    f.writer.undo(&result.change_set.id).unwrap();
    assert_eq!(items(&f)[0].column, Some(1));

    let revision = f.reader.versioned_project(id).unwrap().revision;
    let project = board(id, &revision);
    let request = f.request("delete", vec![Operation::DeleteProject { project }]);
    let result = f.writer.apply(request.clone()).unwrap();
    assert!(boards(&f).is_empty());
    assert_eq!(order(&f), ["Card"]);
    let again = f.writer.apply(request).unwrap();
    assert_eq!(again.status, Status::AlreadyApplied);
    let request = f.request("reuse", vec![new_board("Trip")]);
    let error = f.writer.apply_from(request, chosen).unwrap_err();
    assert_eq!(error.code, Code::InvalidId);
    f.writer.undo(&result.change_set.id).unwrap();
    assert_eq!(boards(&f)[0].name, "Kyoto");
}

#[test]
fn a_board_remembers_when_it_was_edited() {
    let (_dir, f) = Fixture::open(policy());
    sync::enable(&f.db).unwrap();
    let origin = |at, id| Origin {
        at,
        day: "2028-02-28".parse().unwrap(),
        id,
    };
    let request = f.request("make", vec![new_board("Trip")]);
    let made = f.writer.apply_from(request, origin(5000, Some(TaskId(77))));
    let revision = made.unwrap().change_set.operations.remove(0).after_revision;
    let op = Operation::RenameProject {
        project: board(ProjectId(77), &revision),
        name: "Kyoto".into(),
    };
    let request = f.request("name", vec![op]);
    f.writer.apply_from(request, origin(9000, None)).unwrap();
    let times = sync::edited(&f.db, sync::Kind::Board, 77).unwrap();
    assert_eq!((times["name"], times["columns"]), (9000, 5000));
}

#[test]
fn these_operations_need_their_own_permission() {
    let (_dir, f) = Fixture::open(MutationPolicy::full());
    let id = create(&f, "Kept", None);
    let target = f.target(id);
    for (nonce, op) in [
        (
            "a",
            Operation::DeleteTask {
                target: target.clone(),
            },
        ),
        (
            "b",
            Operation::OrderTasks {
                target,
                tasks: vec![id],
            },
        ),
        ("c", new_board("Trip")),
    ] {
        assert_eq!(code(&f, nonce, vec![op.clone()]), Code::PermissionDenied);
        let preview = f.writer.preview(f.request(nonce, vec![op]));
        assert_eq!(preview.err().unwrap().code, Code::InvalidOperation);
    }
    assert_eq!(order(&f), ["Kept"]);
}
